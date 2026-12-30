//! Mechanical keys that authored definitions and the runtime both name.

use serde::{Deserialize, Serialize};
use strum::VariantArray;

/// Lowest permanent attribute rank an actor or requirement may name.
pub const MIN_RANK: u8 = 1;
/// Baseline permanent attribute rank when an entry omits a rank.
pub const DEFAULT_RANK: u8 = 10;
/// Highest permanent attribute rank an actor or requirement may name.
pub const MAX_RANK: u8 = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq, VariantArray, Deserialize)]
pub enum AttributeId {
    Vitality,
    Endurance,
    Agility,
    Strength,
    Marksmanship,
    Focus,
    Charm,
}

impl From<AttributeId> for usize {
    fn from(id: AttributeId) -> Self {
        match id {
            AttributeId::Vitality => 0,
            AttributeId::Endurance => 1,
            AttributeId::Agility => 2,
            AttributeId::Strength => 3,
            AttributeId::Marksmanship => 4,
            AttributeId::Focus => 5,
            AttributeId::Charm => 6,
        }
    }
}

impl AttributeId {
    /// Return the stable lowercase key used to save and restore this rank.
    pub fn key(self) -> &'static str {
        match self {
            Self::Vitality => "vitality",
            Self::Endurance => "endurance",
            Self::Agility => "agility",
            Self::Strength => "strength",
            Self::Marksmanship => "marksmanship",
            Self::Focus => "focus",
            Self::Charm => "charm",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Vitality => "Vitality",
            Self::Endurance => "Endurance",
            Self::Agility => "Agility",
            Self::Strength => "Strength",
            Self::Marksmanship => "Marksmanship",
            Self::Focus => "Focus",
            Self::Charm => "Charm",
        }
    }

    /// Plain-language summary of what this attribute governs, shown on the
    /// sleep allocation screen and future character inspection panels.
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Vitality => "Maximum health and passive healing",
            Self::Endurance => "Maximum stamina, stamina recovery, and carry capacity",
            Self::Agility => "Action speed and lower jump and dodge stamina costs",
            Self::Strength => "Melee damage, cheaper shield blocks, and heavy gear",
            Self::Marksmanship => "Ranged weapon damage",
            Self::Focus => "Maximum Uumma, Uumma recovery, and Power strength",
            Self::Charm => "Merchant prices and dialogue options",
        }
    }
}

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
    Deserialize,
    Serialize,
    schemars::JsonSchema,
)]
pub enum EquipmentSlot {
    Body,
    Helmet,
    MainHand,
    OffHand,
}
impl EquipmentSlot {
    pub const HANDS: [Self; 2] = [Self::MainHand, Self::OffHand];

    pub fn name(self) -> &'static str {
        match self {
            Self::Body => "Body armor",
            Self::Helmet => "Helmet",
            Self::MainHand => "Main hand",
            Self::OffHand => "Off hand",
        }
    }

    pub fn is_hand(self) -> bool {
        Self::HANDS.contains(&self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum Handedness {
    OneHanded,
    TwoHanded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum WeaponKind {
    Spear,
    Staff,
    Shortsword,
    Musket,
    Pistol,
}

impl WeaponKind {
    pub fn handedness(self) -> Handedness {
        match self {
            Self::Spear | Self::Staff | Self::Musket => Handedness::TwoHanded,
            Self::Shortsword | Self::Pistol => Handedness::OneHanded,
        }
    }
}
