//! The appearance profile shared by every Plutonian, player and NPC alike.
//!
//! Styles are named by stable semantic keys. The asset paths, material names
//! and morph targets behind them stay private to these registries.

use serde::Deserialize;
use std::{collections::BTreeMap, ops::RangeInclusive};
use strum::VariantArray;

/// Canonical exported material name for the primary tintable facets on
/// every crystalline head growth. Catalog entries and saves never name a
/// material directly.
pub const GROWTH_FACET_MATERIAL: &str = "Crystalline growth";

/// The main weave of the worn robes, which covers the body's cloak and so
/// takes the cloak tint too.
pub const ROBE_WEAVE_MATERIAL: &str = "Nocturnal indigo weave";

/// Stable semantic key for a reusable crystalline head growth mounted on
/// the shared Plutonian `head` bone. Paths and mesh details stay private
/// to this registry.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray)]
#[serde(rename_all = "snake_case")]
pub enum GrowthStyle {
    LowCluster,
    SweptFan,
    TallCrest,
    SplitCrown,
    AsymmetricRidge,
    NarrowFan,
    BroadFan,
}

impl GrowthStyle {
    pub const ALL: &'static [Self] = Self::VARIANTS;

    pub const fn key(self) -> &'static str {
        match self {
            Self::LowCluster => "low_cluster",
            Self::SweptFan => "swept_fan",
            Self::TallCrest => "tall_crest",
            Self::SplitCrown => "split_crown",
            Self::AsymmetricRidge => "asymmetric_ridge",
            Self::NarrowFan => "narrow_fan",
            Self::BroadFan => "broad_fan",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|style| style.key() == key)
    }

    /// The name shown to players.
    pub const fn name(self) -> &'static str {
        match self {
            Self::LowCluster => "Low Cluster",
            Self::SweptFan => "Swept Fan",
            Self::TallCrest => "Tall Crest",
            Self::SplitCrown => "Split Crown",
            Self::AsymmetricRidge => "Asymmetric Ridge",
            Self::NarrowFan => "Narrow Fan",
            Self::BroadFan => "Broad Fan",
        }
    }

    pub const fn model_path(self) -> &'static str {
        match self {
            Self::LowCluster => "models/growth_low_cluster.glb",
            Self::SweptFan => "models/growth_swept_fan.glb",
            Self::TallCrest => "models/growth_tall_crest.glb",
            Self::SplitCrown => "models/growth_split_crown.glb",
            Self::AsymmetricRidge => "models/growth_asymmetric_ridge.glb",
            Self::NarrowFan => "models/growth_narrow_fan.glb",
            Self::BroadFan => "models/growth_broad_fan.glb",
        }
    }
}

/// Canonical exported material name for the primary tintable surface on
/// every body marking.
pub const MARKING_MATERIAL: &str = "Identity marking";

/// The fit a draped marking shows while no body item is worn.
pub const BARE_MARKING_FIT: &str = "bare";

/// The fit a marking's node holds, if it holds one. A marking that hangs
/// close to the body carries one node per body garment, named after the item
/// key, and only the one matching the wearer's kit shows.
pub fn marking_fit(node: &str) -> Option<&str> {
    node.strip_prefix("Fit ")
}

/// Stable semantic key for a reusable piece of identifying dress on the
/// shared `spine` bone, worn over body armour. It tells people apart when
/// a helmet hides their growth, and has no slot, stats or loot.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray)]
#[serde(rename_all = "snake_case")]
pub enum MarkingStyle {
    ShoulderBand,
    CentreStripe,
    HighCollar,
    TorsoWrap,
}

impl MarkingStyle {
    pub const ALL: &'static [Self] = Self::VARIANTS;

    pub const fn key(self) -> &'static str {
        match self {
            Self::ShoulderBand => "shoulder_band",
            Self::CentreStripe => "centre_stripe",
            Self::HighCollar => "high_collar",
            Self::TorsoWrap => "torso_wrap",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|style| style.key() == key)
    }

    /// The name shown to players.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ShoulderBand => "Shoulder Band",
            Self::CentreStripe => "Centre Stripe",
            Self::HighCollar => "High Collar",
            Self::TorsoWrap => "Torso Wrap",
        }
    }

    pub const fn model_path(self) -> &'static str {
        match self {
            Self::ShoulderBand => "models/marking_shoulder_band.glb",
            Self::CentreStripe => "models/marking_centre_stripe.glb",
            Self::HighCollar => "models/marking_high_collar.glb",
            Self::TorsoWrap => "models/marking_torso_wrap.glb",
        }
    }
}

/// One rigid model a profile mounts on the shared rig.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AppearancePiece {
    Growth(GrowthStyle),
    Marking(MarkingStyle),
}

impl AppearancePiece {
    pub fn all() -> impl Iterator<Item = Self> {
        GrowthStyle::ALL
            .iter()
            .copied()
            .map(Self::Growth)
            .chain(MarkingStyle::ALL.iter().copied().map(Self::Marking))
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Growth(style) => style.key(),
            Self::Marking(style) => style.key(),
        }
    }

    pub const fn model_path(self) -> &'static str {
        match self {
            Self::Growth(style) => style.model_path(),
            Self::Marking(style) => style.model_path(),
        }
    }
}

/// Stable semantic key for the volume of one person's body. The recipe
/// behind a key is private to the build registry, so replacing morph
/// targets with another method leaves catalog entries alone.
#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray,
)]
#[serde(rename_all = "snake_case")]
pub enum BodyBuild {
    /// The authored body, worn by any profile that omits a build.
    #[default]
    Neutral,
    Broad,
    Slim,
}

impl BodyBuild {
    pub const ALL: &'static [Self] = Self::VARIANTS;

    pub const fn key(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Broad => "broad",
            Self::Slim => "slim",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|build| build.key() == key)
    }

    /// The name shown to players.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Neutral => "Average",
            Self::Broad => "Broad",
            Self::Slim => "Slim",
        }
    }

    /// Exported morph targets on the shared body, with their weights.
    pub const fn morph_recipe(self) -> &'static [(&'static str, f32)] {
        match self {
            Self::Neutral => &[],
            Self::Broad => &[("Broad", 1.0)],
            Self::Slim => &[("Slim", 1.0)],
        }
    }

    /// This build's weight for one exported target; unlisted targets rest.
    pub fn morph_weight(self, target: &str) -> f32 {
        self.morph_recipe()
            .iter()
            .find(|(name, _)| *name == target)
            .map_or(0.0, |&(_, weight)| weight)
    }
}

/// A stable semantic surface role a profile may tint. The registry mapping
/// from role to exported material name is private to this module; catalog
/// entries and saves never name a material directly.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceRole {
    Skin,
    /// The bright luminous parts of the body.
    Phosphor,
    Eyes,
    /// Bands on the sensory horns and scales on the back of the crown.
    Nacre,
    Cloak,
    /// The primary facets of a head growth.
    Growth,
    /// The primary surface of a body marking.
    Marking,
}

impl SurfaceRole {
    pub const ALL: [Self; 7] = [
        Self::Skin,
        Self::Phosphor,
        Self::Eyes,
        Self::Nacre,
        Self::Cloak,
        Self::Growth,
        Self::Marking,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::Phosphor => "phosphor",
            Self::Eyes => "eyes",
            Self::Nacre => "nacre",
            Self::Cloak => "cloak",
            Self::Growth => "growth",
            Self::Marking => "marking",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|role| role.key() == key)
    }

    /// Whether the surface is part of the character export,
    /// rather than of a separately mounted model.
    pub const fn on_character(self) -> bool {
        matches!(
            self,
            Self::Skin | Self::Phosphor | Self::Eyes | Self::Nacre | Self::Cloak
        )
    }

    pub const fn material_name(self) -> &'static str {
        match self {
            Self::Skin => "Obsidian blue skin",
            Self::Phosphor => "Living phosphor",
            Self::Eyes => "Pale eyes",
            Self::Nacre => "Nacre ridge",
            Self::Cloak => "Woven basalt cloak",
            Self::Growth => GROWTH_FACET_MATERIAL,
            Self::Marking => MARKING_MATERIAL,
        }
    }

    pub fn from_material_name(name: &str) -> Option<Self> {
        if name == ROBE_WEAVE_MATERIAL {
            return Some(Self::Cloak);
        }
        Self::ALL
            .into_iter()
            .find(|role| role.material_name() == name)
    }
}

/// The traits that make up one look, not yet validated. The default is
/// neutral: native scale, the authored body, no growth or marking, and the
/// original materials.
#[derive(Clone, Debug, PartialEq)]
pub struct AppearanceChoices {
    /// Uniform visual scale. It never reaches the collider.
    pub scale: f32,
    pub build: BodyBuild,
    pub growth: Option<GrowthStyle>,
    pub marking: Option<MarkingStyle>,
    /// sRGB channels in `0.0..=1.0`. An omitted role keeps its material.
    pub tints: BTreeMap<SurfaceRole, [f32; 3]>,
}

impl Default for AppearanceChoices {
    fn default() -> Self {
        Self {
            scale: 1.0,
            build: BodyBuild::default(),
            growth: None,
            marking: None,
            tints: BTreeMap::new(),
        }
    }
}

/// The validated presentation bound to one actor's visual child. The shared
/// appearance binder applies it when the scene becomes ready, and again
/// whenever it changes. Actors also spawn that child at the profile's scale.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlutonianAppearance(AppearanceChoices);

impl PlutonianAppearance {
    /// Validate `choices`, holding the scale to the range its author allows.
    pub fn new(choices: AppearanceChoices, scales: RangeInclusive<f32>) -> Result<Self, String> {
        // A range never contains NaN, so this also rejects non-finite values.
        if !scales.contains(&choices.scale) {
            return Err(format!(
                "appearance scale {} must be in {scales:?}",
                choices.scale
            ));
        }
        for (role, color) in &choices.tints {
            if let Some(channel) = color.iter().find(|c| !(0.0..=1.0).contains(*c)) {
                return Err(format!(
                    "appearance tint {} colour channel {channel} must be in 0.0..=1.0",
                    role.key()
                ));
            }
        }
        Ok(Self(choices))
    }

    pub fn choices(&self) -> &AppearanceChoices {
        &self.0
    }

    pub fn scale(&self) -> f32 {
        self.0.scale
    }

    pub fn growth(&self) -> Option<AppearancePiece> {
        self.0.growth.map(AppearancePiece::Growth)
    }

    pub fn marking(&self) -> Option<AppearancePiece> {
        self.0.marking.map(AppearancePiece::Marking)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_tint(&mut self, role: SurfaceRole, color: [f32; 3]) {
        self.0.tints.insert(role, color);
    }

    pub fn build(&self) -> BodyBuild {
        self.0.build
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_build(build: BodyBuild) -> Self {
        Self(AppearanceChoices {
            build,
            ..AppearanceChoices::default()
        })
    }

    pub fn tint(&self, role: SurfaceRole) -> Option<[f32; 3]> {
        self.0.tints.get(&role).copied()
    }
}
