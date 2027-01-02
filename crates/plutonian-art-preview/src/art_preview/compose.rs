use image::{Rgb, RgbImage, imageops};
use std::path::Path;

pub(super) const DIVIDER_PX: u32 = 8;
pub(super) const SHEET_TILE_WIDTH: u32 = 640;
pub(super) const SHEET_TILE_HEIGHT: u32 = 368;
pub(super) const STRIP_TILE_WIDTH: u32 = 480;
pub(super) const STRIP_TILE_HEIGHT: u32 = 276;
const CANVAS_BG: Rgb<u8> = Rgb([18, 21, 28]);

/// Load a PNG concept or reference image from disk.
pub(super) fn load_reference_png(path: &Path) -> Result<RgbImage, String> {
    let image = image::open(path)
        .map_err(|error| format!("Could not load reference image {}: {error}", path.display()))?;
    Ok(image.into_rgb8())
}

/// Arrange captured frames into a contact-sheet grid with uniform tiles and dark dividers.
pub(super) fn compose_grid(frames: &[RgbImage], columns: Option<u32>) -> Result<RgbImage, String> {
    if frames.is_empty() {
        return Err("Cannot compose an empty contact sheet".into());
    }
    let count =
        u32::try_from(frames.len()).map_err(|_| "Too many frames for contact sheet".to_owned())?;
    let cols = match columns {
        Some(0) => return Err("Contact sheet column count must be at least 1".into()),
        Some(explicit) => explicit.min(count),
        None => auto_columns(count),
    };
    let rows = count.div_ceil(cols);
    let width = checked_grid_extent(cols, SHEET_TILE_WIDTH)?;
    let height = checked_grid_extent(rows, SHEET_TILE_HEIGHT)?;
    let mut canvas = RgbImage::from_pixel(width, height, CANVAS_BG);
    for (index, frame) in frames.iter().enumerate() {
        let index = u32::try_from(index).expect("frame index fits within checked frame count");
        let col = index % cols;
        let row = index / cols;
        let x = DIVIDER_PX + col * (SHEET_TILE_WIDTH + DIVIDER_PX);
        let y = DIVIDER_PX + row * (SHEET_TILE_HEIGHT + DIVIDER_PX);
        let tile = imageops::resize(
            frame,
            SHEET_TILE_WIDTH,
            SHEET_TILE_HEIGHT,
            imageops::FilterType::Lanczos3,
        );
        imageops::replace(&mut canvas, &tile, i64::from(x), i64::from(y));
    }
    Ok(canvas)
}

/// Arrange sampled animation frames into a single horizontal filmstrip.
pub(super) fn compose_filmstrip(frames: &[RgbImage]) -> Result<RgbImage, String> {
    if frames.is_empty() {
        return Err("Cannot compose an empty filmstrip".into());
    }
    let count =
        u32::try_from(frames.len()).map_err(|_| "Too many frames for filmstrip".to_owned())?;
    let width = checked_grid_extent(count, STRIP_TILE_WIDTH)?;
    let height = checked_grid_extent(1, STRIP_TILE_HEIGHT)?;
    let mut canvas = RgbImage::from_pixel(width, height, CANVAS_BG);
    for (index, frame) in frames.iter().enumerate() {
        let index = u32::try_from(index).expect("frame index fits within checked frame count");
        let x = DIVIDER_PX + index * (STRIP_TILE_WIDTH + DIVIDER_PX);
        let tile = imageops::resize(
            frame,
            STRIP_TILE_WIDTH,
            STRIP_TILE_HEIGHT,
            imageops::FilterType::Lanczos3,
        );
        imageops::replace(&mut canvas, &tile, i64::from(x), i64::from(DIVIDER_PX));
    }
    Ok(canvas)
}

/// Composite a reference image on the left beside the rendered preview on the right,
/// scaling the reference proportionally to match the rendered height.
pub(super) fn compose_with_reference(
    rendered: &RgbImage,
    reference: &RgbImage,
) -> Result<RgbImage, String> {
    if rendered.width() == 0 || rendered.height() == 0 {
        return Err("Rendered preview image is empty".into());
    }
    if reference.width() == 0 || reference.height() == 0 {
        return Err("Reference image is empty".into());
    }
    let target_height = rendered.height();
    let numerator =
        u64::from(reference.width()) * u64::from(target_height) + u64::from(reference.height()) / 2;
    let scaled_width_u64 = (numerator / u64::from(reference.height())).max(1);
    let scaled_width = u32::try_from(scaled_width_u64)
        .map_err(|_| "Reference image scaled width overflowed".to_owned())?;
    let total_width = scaled_width
        .checked_add(DIVIDER_PX)
        .and_then(|value| value.checked_add(rendered.width()))
        .ok_or_else(|| "Side-by-side comparison width overflowed".to_owned())?;

    let scaled_ref = if reference.width() == scaled_width && reference.height() == target_height {
        reference.clone()
    } else {
        imageops::resize(
            reference,
            scaled_width,
            target_height,
            imageops::FilterType::Lanczos3,
        )
    };
    let mut canvas = RgbImage::from_pixel(total_width, target_height, CANVAS_BG);
    imageops::replace(&mut canvas, &scaled_ref, 0, 0);
    imageops::replace(
        &mut canvas,
        rendered,
        i64::from(scaled_width + DIVIDER_PX),
        0,
    );
    Ok(canvas)
}

fn auto_columns(count: u32) -> u32 {
    match count {
        0 | 1 => 1,
        2..=4 => 2,
        5..=9 => 3,
        _ => 4,
    }
}

fn checked_grid_extent(cells: u32, tile_size: u32) -> Result<u32, String> {
    let tiles = cells
        .checked_mul(tile_size)
        .ok_or_else(|| "Composite image dimensions overflowed".to_owned())?;
    let gutters = cells
        .checked_add(1)
        .and_then(|count| count.checked_mul(DIVIDER_PX))
        .ok_or_else(|| "Composite image divider dimensions overflowed".to_owned())?;
    tiles
        .checked_add(gutters)
        .ok_or_else(|| "Composite image dimensions overflowed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, rgb: [u8; 3]) -> RgbImage {
        RgbImage::from_pixel(width, height, Rgb(rgb))
    }

    #[test]
    fn contact_sheet_grid_places_each_panel_in_row_major_order_with_dividers() {
        let frames = [
            solid(64, 32, [200, 10, 10]),
            solid(64, 32, [10, 200, 10]),
            solid(64, 32, [10, 10, 200]),
            solid(64, 32, [200, 200, 10]),
        ];
        let sheet = compose_grid(&frames, None).expect("4-frame sheet composes");
        assert_eq!(sheet.width(), 2 * SHEET_TILE_WIDTH + 3 * DIVIDER_PX);
        assert_eq!(sheet.height(), 2 * SHEET_TILE_HEIGHT + 3 * DIVIDER_PX);

        // Top-left border is background, each quadrant center matches its input frame.
        assert_eq!(*sheet.get_pixel(0, 0), CANVAS_BG);
        let samples = [
            (DIVIDER_PX + 10, DIVIDER_PX + 10, [200, 10, 10]),
            (
                2 * DIVIDER_PX + SHEET_TILE_WIDTH + 10,
                DIVIDER_PX + 10,
                [10, 200, 10],
            ),
            (
                DIVIDER_PX + 10,
                2 * DIVIDER_PX + SHEET_TILE_HEIGHT + 10,
                [10, 10, 200],
            ),
            (
                2 * DIVIDER_PX + SHEET_TILE_WIDTH + 10,
                2 * DIVIDER_PX + SHEET_TILE_HEIGHT + 10,
                [200, 200, 10],
            ),
        ];
        for (x, y, expected) in samples {
            assert_eq!(*sheet.get_pixel(x, y), Rgb(expected));
        }

        let single_column = compose_grid(&frames, Some(1)).expect("explicit columns compose");
        assert_eq!(single_column.width(), SHEET_TILE_WIDTH + 2 * DIVIDER_PX);
        assert_eq!(
            single_column.height(),
            4 * SHEET_TILE_HEIGHT + 5 * DIVIDER_PX
        );
        assert!(compose_grid(&[], None).is_err());
        assert!(compose_grid(&frames, Some(0)).is_err());
    }

    #[test]
    fn filmstrip_lays_frames_horizontally_in_sequence() {
        let frames = [
            solid(40, 23, [180, 20, 20]),
            solid(40, 23, [20, 180, 20]),
            solid(40, 23, [20, 20, 180]),
        ];
        let strip = compose_filmstrip(&frames).expect("filmstrip composes");
        assert_eq!(strip.width(), 3 * STRIP_TILE_WIDTH + 4 * DIVIDER_PX);
        assert_eq!(strip.height(), STRIP_TILE_HEIGHT + 2 * DIVIDER_PX);
        assert_eq!(
            *strip.get_pixel(DIVIDER_PX + 10, DIVIDER_PX + 10),
            Rgb([180, 20, 20])
        );
        assert_eq!(
            *strip.get_pixel(2 * DIVIDER_PX + STRIP_TILE_WIDTH + 10, DIVIDER_PX + 10),
            Rgb([20, 180, 20])
        );
        assert_eq!(
            *strip.get_pixel(3 * DIVIDER_PX + 2 * STRIP_TILE_WIDTH + 10, DIVIDER_PX + 10),
            Rgb([20, 20, 180])
        );
    }

    #[test]
    fn reference_comparison_scales_concept_art_to_render_height_on_left() {
        let rendered = solid(400, 200, [30, 60, 210]);
        let reference = solid(100, 50, [220, 180, 40]);
        let combined =
            compose_with_reference(&rendered, &reference).expect("side-by-side composes");
        // 100x50 scaled to height 200 becomes 400x200.
        assert_eq!(combined.width(), 400 + DIVIDER_PX + 400);
        assert_eq!(combined.height(), 200);
        assert_eq!(*combined.get_pixel(20, 100), Rgb([220, 180, 40]));
        assert_eq!(*combined.get_pixel(400 + DIVIDER_PX / 2, 100), CANVAS_BG);
        assert_eq!(
            *combined.get_pixel(400 + DIVIDER_PX + 20, 100),
            Rgb([30, 60, 210])
        );
    }
}
