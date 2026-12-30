//! Authored loot table entries. Rolling them belongs to gameplay.

use crate::ItemKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum LootReward {
    Item(ItemKind),
    Scrip,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootEntry {
    pub reward: LootReward,
    pub min: u32,
    pub max: u32,
    pub chance: f32,
}
