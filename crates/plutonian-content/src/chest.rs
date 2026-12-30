//! The outpost chests that starter stock and saves name.

use strum::VariantArray;

#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    VariantArray,
    bitcode::Encode,
    bitcode::Decode,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
pub enum ChestId {
    Lamp,
    Supply,
    Gear,
}

impl ChestId {
    pub fn name(self) -> &'static str {
        match self {
            Self::Lamp => "Lamp chest",
            Self::Supply => "Supply chest",
            Self::Gear => "Gear chest",
        }
    }
}
