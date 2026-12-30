#[cfg(test)]
mod tests {
    use crate::{
        content::{AppearanceChoices, Height, PLAYER_HEIGHTS, SurfaceRole, Swatch},
        player::{PLAYER_APPEARANCE_SCALE, PlayerAppearance},
    };
    use std::collections::BTreeSet;

    #[test]
    fn heights_rise_across_the_whole_player_range_through_the_native_scale() {
        let scales: Vec<f32> = PLAYER_HEIGHTS.iter().map(|height| height.scale).collect();
        assert!(scales.is_sorted_by(|a, b| a < b), "{scales:?} rise");
        assert_eq!(scales.first(), Some(PLAYER_APPEARANCE_SCALE.start()));
        assert_eq!(scales.last(), Some(PLAYER_APPEARANCE_SCALE.end()));
        assert!(scales.contains(&AppearanceChoices::default().scale));
        for unique in [|height: &Height| height.key, |height: &Height| height.name] {
            let labels: BTreeSet<_> = PLAYER_HEIGHTS.iter().map(unique).collect();
            assert_eq!(
                labels.len(),
                PLAYER_HEIGHTS.len(),
                "height labels are unique"
            );
        }
        for height in PLAYER_HEIGHTS {
            let choices = AppearanceChoices {
                scale: height.scale,
                ..AppearanceChoices::default()
            };
            PlayerAppearance::new(choices).expect("a player may be every height");
        }
    }

    #[test]
    fn every_role_offers_its_original_and_distinct_valid_colours() {
        for role in SurfaceRole::ALL {
            let swatches = role.swatches();
            let originals = swatches.iter().filter(|swatch| swatch.tint.is_none());
            assert_eq!(originals.count(), 1, "{role:?} offers one original");
            for unique in [|swatch: &Swatch| swatch.key, |swatch: &Swatch| swatch.name] {
                let labels: BTreeSet<_> = swatches.iter().map(unique).collect();
                assert_eq!(labels.len(), swatches.len(), "{role:?} labels are unique");
            }
            for (index, swatch) in swatches.iter().enumerate() {
                assert!(
                    swatches[..index]
                        .iter()
                        .all(|other| other.tint != swatch.tint),
                    "{role:?} repeats the colour of {}",
                    swatch.key
                );
                let mut choices = AppearanceChoices::default();
                choices.paint(role, swatch);
                PlayerAppearance::new(choices).expect("a player may wear every swatch");
            }
        }
    }
}
