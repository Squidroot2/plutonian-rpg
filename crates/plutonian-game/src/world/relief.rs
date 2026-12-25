//! Mipmaps for relief-mapped scenery.
//!
//! glTF images arrive with a single level. Without smaller levels,
//! normal detail on ground seen at a grazing angle aliases into sparkle
//! as the camera moves.

use az::CheckedAs;
use bevy::{
    image::ImageSampler, platform::collections::HashSet, prelude::*,
    render::render_resource::TextureFormat,
};

const ANISOTROPY_SAMPLES: u16 = 8;
const RGBA_BYTES: usize = 4;

/// Give each newly spawned relief-mapped material filtered texture levels.
///
/// Scenes share their images, so an image that already has levels is left alone.
pub fn filter_relief_maps(
    spawned: Query<&MeshMaterial3d<StandardMaterial>, Added<MeshMaterial3d<StandardMaterial>>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    images: Option<ResMut<Assets<Image>>>,
) {
    let Some(mut images) = images else {
        return;
    };
    let mut filtered = HashSet::new();
    for handle in &spawned {
        let Some(material) = materials.get(handle) else {
            continue;
        };
        if material.normal_map_texture.is_none() {
            continue;
        }
        let maps = [
            &material.base_color_texture,
            &material.normal_map_texture,
            &material.metallic_roughness_texture,
        ];
        // Checked per slot, because one image can fill several.
        for map in maps.into_iter().flatten() {
            if images.get(map).is_some_and(can_add_levels)
                && let Some(image) = images.get_mut(map)
            {
                add_levels(image.into_inner());
                filtered.insert(map.id());
            }
        }
    }
    if !filtered.is_empty() {
        refresh_materials(&mut materials, &filtered);
    }
}

/// Mark every material that shows one of `images` as modified.
/// Until then its bind group keeps the single-level texture,
/// even if another material caused the image to change.
fn refresh_materials(materials: &mut Assets<StandardMaterial>, images: &HashSet<AssetId<Image>>) {
    let stale: Vec<_> = materials
        .iter()
        .filter(|(_, material)| {
            [
                &material.base_color_texture,
                &material.normal_map_texture,
                &material.metallic_roughness_texture,
                &material.occlusion_texture,
                &material.emissive_texture,
            ]
            .into_iter()
            .flatten()
            .any(|map| images.contains(&map.id()))
        })
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(material) = materials.get_mut(id) {
            material.into_inner();
        }
    }
}

fn can_add_levels(image: &Image) -> bool {
    let descriptor = &image.texture_descriptor;
    descriptor.mip_level_count == 1
        && descriptor.size.depth_or_array_layers == 1
        && descriptor.format.remove_srgb_suffix() == TextureFormat::Rgba8Unorm
        && image.data.is_some()
}

/// Append every smaller level. Color averages in linear light;
/// normals and gloss are already linear.
fn add_levels(image: &mut Image) {
    let size = image.texture_descriptor.size;
    let srgb = image.texture_descriptor.format.is_srgb();
    let decode: Vec<f32> = (0..=u8::MAX)
        .map(|byte| {
            let value = f32::from(byte) / 255.0;
            if srgb {
                Srgba::gamma_function(value)
            } else {
                value
            }
        })
        .collect();
    let Some(data) = &mut image.data else {
        return;
    };
    let mut width = usize::try_from(size.width).expect("texture widths fit in memory");
    let mut height = usize::try_from(size.height).expect("texture heights fit in memory");
    let mut start = 0;
    let mut levels = 1;
    while width > 1 || height > 1 {
        let smaller = halve(&data[start..], width, height, &decode, srgb);
        start = data.len();
        data.extend(smaller);
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
    let mut sampler = match &image.sampler {
        ImageSampler::Descriptor(descriptor) => descriptor.clone(),
        ImageSampler::Default => default(),
    };
    sampler.set_anisotropic_filter(ANISOTROPY_SAMPLES);
    image.sampler = ImageSampler::Descriptor(sampler);
}

/// Average each 2x2 block of RGBA texels. `decode` maps stored bytes to linear values.
fn halve(texels: &[u8], width: usize, height: usize, decode: &[f32], srgb: bool) -> Vec<u8> {
    let (columns, rows) = ((width / 2).max(1), (height / 2).max(1));
    let mut smaller = Vec::with_capacity(columns * rows * RGBA_BYTES);
    for row in 0..rows {
        let ys = [2 * row, (2 * row + 1).min(height - 1)];
        for column in 0..columns {
            let xs = [2 * column, (2 * column + 1).min(width - 1)];
            for channel in 0..RGBA_BYTES {
                let sum: f32 = ys
                    .iter()
                    .flat_map(|y| xs.map(|x| (y * width + x) * RGBA_BYTES + channel))
                    .map(|index| decode[usize::from(texels[index])])
                    .sum();
                let mean = sum / 4.0;
                let stored = if srgb {
                    Srgba::gamma_function_inverse(mean)
                } else {
                    mean
                };
                smaller.push(
                    (stored * 255.0)
                        .round()
                        .checked_as::<u8>()
                        .expect("averages stay within the byte range"),
                );
            }
        }
    }
    smaller
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        asset::RenderAssetUsages,
        render::render_resource::{Extent3d, TextureDimension},
    };

    fn checkerboard(format: TextureFormat) -> Image {
        let data = [0, u8::MAX, u8::MAX, 0]
            .into_iter()
            .flat_map(|value| [value, value, value, u8::MAX])
            .collect();
        Image::new(
            Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            format,
            RenderAssetUsages::default(),
        )
    }

    #[test]
    fn relief_materials_gain_filtered_levels_once_and_plain_materials_do_not() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, filter_relief_maps);
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let color = images.add(checkerboard(TextureFormat::Rgba8UnormSrgb));
        let normal = images.add(checkerboard(TextureFormat::Rgba8Unorm));
        let plain = images.add(checkerboard(TextureFormat::Rgba8UnormSrgb));
        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let relief = materials.add(StandardMaterial {
            base_color_texture: Some(color.clone()),
            normal_map_texture: Some(normal.clone()),
            ..default()
        });
        let flat = materials.add(StandardMaterial {
            base_color_texture: Some(plain.clone()),
            ..default()
        });
        // Two scenes can share one material, on the same frame or a later one.
        app.world_mut().spawn(MeshMaterial3d(relief.clone()));
        app.world_mut().spawn(MeshMaterial3d(relief.clone()));
        app.world_mut().spawn(MeshMaterial3d(flat));
        app.update();
        app.world_mut().spawn(MeshMaterial3d(relief));
        app.update();

        let images = app.world().resource::<Assets<Image>>();
        let level_one = |handle: &Handle<Image>| {
            let image = images.get(handle).expect("the image stays loaded");
            let data = image.data.as_ref().expect("the image keeps its texels");
            (
                image.texture_descriptor.mip_level_count,
                data.len(),
                data[data.len() - RGBA_BYTES],
            )
        };
        let (color_levels, color_bytes, color_mean) = level_one(&color);
        let (normal_levels, normal_bytes, normal_mean) = level_one(&normal);
        assert_eq!((color_levels, normal_levels), (2, 2));
        assert_eq!(
            (color_bytes, normal_bytes),
            (5 * RGBA_BYTES, 5 * RGBA_BYTES)
        );
        assert!(
            color_mean > normal_mean,
            "color averages in linear light, so its stored mean is brighter"
        );
        assert_eq!(level_one(&plain).0, 1, "plain materials keep one level");
    }

    #[test]
    fn a_shared_image_is_filtered_once_and_refreshes_every_material_using_it() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .add_systems(Update, filter_relief_maps);
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let shared = images.add(checkerboard(TextureFormat::Rgba8Unorm));
        let other = images.add(checkerboard(TextureFormat::Rgba8Unorm));
        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let relief = |normal: &Handle<Image>| StandardMaterial {
            normal_map_texture: Some(normal.clone()),
            metallic_roughness_texture: Some(normal.clone()),
            ..default()
        };
        let spawned = materials.add(relief(&shared));
        let waiting = materials.add(relief(&shared));
        let _unrelated = materials.add(relief(&other));
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<StandardMaterial>>>()
            .clear();

        app.world_mut().spawn(MeshMaterial3d(spawned.clone()));
        app.update();

        let image = app
            .world()
            .resource::<Assets<Image>>()
            .get(&shared)
            .expect("the image stays loaded");
        assert_eq!(image.texture_descriptor.mip_level_count, 2);
        assert_eq!(
            image.data.as_ref().map(Vec::len),
            Some(5 * RGBA_BYTES),
            "filling two slots must not append the levels twice"
        );
        let mut events = app
            .world_mut()
            .resource_mut::<Messages<AssetEvent<StandardMaterial>>>();
        let refreshed: HashSet<_> = events
            .drain()
            .filter_map(|event| match event {
                AssetEvent::Modified { id } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(
            refreshed,
            HashSet::from_iter([spawned.id(), waiting.id()]),
            "materials showing other images keep their bind groups"
        );
    }
}
