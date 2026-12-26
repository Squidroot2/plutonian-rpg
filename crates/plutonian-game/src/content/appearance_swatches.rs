//! The heights and colours a player may choose at character creation.
//!
//! Every colour set starts with the authored colour, so a chosen colour can
//! always be given up. NPC catalog scales and tints are not limited to these.
use super::plutonian_appearance::{AppearanceChoices, SurfaceRole};

/// One named height a player may choose, as a uniform visual scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Height {
    /// Stable semantic key.
    pub key: &'static str,
    /// The name shown to players.
    pub name: &'static str,
    pub scale: f32,
}

const fn height(key: &'static str, name: &'static str, scale: f32) -> Height {
    Height { key, name, scale }
}

/// The heights offered to players, shortest first. They reach both ends of
/// the player's scale range, so the difference between them stays visible,
/// and the middle one is the native scale.
pub const PLAYER_HEIGHTS: &[Height] = &[
    height("short", "Short", 0.88),
    height("below_average", "Below Average", 0.94),
    height("average", "Average", 1.0),
    height("above_average", "Above Average", 1.06),
    height("tall", "Tall", 1.12),
];

/// One named colour a player may give a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swatch {
    /// Stable semantic key, unique within its role.
    pub key: &'static str,
    /// The name shown to players.
    pub name: &'static str,
    /// sRGB channels, or `None` to keep the authored material.
    pub tint: Option<[f32; 3]>,
}

const fn original(key: &'static str, name: &'static str) -> Swatch {
    Swatch {
        key,
        name,
        tint: None,
    }
}

const fn swatch(key: &'static str, name: &'static str, tint: [f32; 3]) -> Swatch {
    Swatch {
        key,
        name,
        tint: Some(tint),
    }
}

const SKIN: &[Swatch] = &[
    original("obsidian_blue", "Obsidian Blue"),
    swatch("basalt_gray", "Basalt Gray", [0.50, 0.50, 0.53]),
    swatch("dusk_violet", "Dusk Violet", [0.54, 0.42, 0.66]),
    swatch("tarn_green", "Tarn Green", [0.36, 0.60, 0.50]),
    swatch("rime", "Rime", [0.70, 0.79, 0.84]),
];

const PHOSPHOR: &[Swatch] = &[
    original("cyan", "Cyan"),
    swatch("ice_blue", "Ice Blue", [0.40, 0.62, 1.0]),
    swatch("sea_green", "Sea Green", [0.28, 1.0, 0.62]),
    swatch("violet", "Violet", [0.74, 0.48, 1.0]),
    swatch("amber", "Amber", [1.0, 0.66, 0.26]),
];

const EYES: &[Swatch] = &[
    original("pale_ice", "Pale Ice"),
    swatch("amber", "Amber", [1.0, 0.65, 0.26]),
    swatch("violet", "Violet", [0.76, 0.52, 1.0]),
    swatch("sea_green", "Sea Green", [0.28, 1.0, 0.58]),
];

const NACRE: &[Swatch] = &[
    original("sea_glass", "Sea Glass"),
    swatch("amethyst", "Amethyst", [0.66, 0.42, 0.80]),
    swatch("honey", "Honey", [0.86, 0.57, 0.28]),
    swatch("frost", "Frost", [0.62, 0.80, 1.0]),
];

const CLOAK: &[Swatch] = &[
    original("woven_basalt", "Woven Basalt"),
    swatch("mineral_gray", "Mineral Gray", [0.56, 0.58, 0.60]),
    swatch("muted_violet", "Muted Violet", [0.54, 0.40, 0.62]),
    swatch("cold_sea", "Cold Sea", [0.30, 0.56, 0.52]),
    swatch("lamp_amber", "Lamp Amber", [0.62, 0.42, 0.24]),
];

const GROWTH: &[Swatch] = &[
    original("pale_quartz", "Pale Quartz"),
    swatch("deep_ice", "Deep Ice", [0.40, 0.55, 0.86]),
    swatch("amethyst", "Amethyst", [0.62, 0.46, 0.76]),
    swatch("sea_glass", "Sea Glass", [0.38, 0.70, 0.60]),
    swatch("honey", "Honey", [0.80, 0.60, 0.34]),
];

const MARKING: &[Swatch] = &[
    original("bone", "Bone"),
    swatch("slate", "Slate", [0.48, 0.52, 0.58]),
    swatch("heather", "Heather", [0.60, 0.46, 0.70]),
    swatch("verdigris", "Verdigris", [0.34, 0.62, 0.55]),
    swatch("ochre", "Ochre", [0.76, 0.52, 0.26]),
];

impl SurfaceRole {
    /// The colours offered to players for this surface, authored colour first.
    pub const fn swatches(self) -> &'static [Swatch] {
        match self {
            Self::Skin => SKIN,
            Self::Phosphor => PHOSPHOR,
            Self::Eyes => EYES,
            Self::Nacre => NACRE,
            Self::Cloak => CLOAK,
            Self::Growth => GROWTH,
            Self::Marking => MARKING,
        }
    }
}

impl AppearanceChoices {
    /// Colour one surface, or give it back its authored material.
    pub fn paint(&mut self, role: SurfaceRole, swatch: &Swatch) {
        match swatch.tint {
            Some(tint) => self.tints.insert(role, tint),
            None => self.tints.remove(&role),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{PLAYER_APPEARANCE_SCALE, PlayerAppearance};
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
