use crate::{
    crossing::WaystoneState,
    dungeon::DungeonProgress,
    save::types::{SavedPickup, SavedWorld},
    trading::SavedMerchant,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredWorld {
    pub(in crate::save) dungeons: BTreeMap<String, DungeonProgress>,
    pub(in crate::save) waystones: BTreeMap<String, WaystoneState>,
    pub(in crate::save) pickups: Vec<SavedPickup<String>>,
    pub(in crate::save) collected_pickups: BTreeSet<String>,
    pub(in crate::save) merchants: BTreeMap<String, SavedMerchant<String>>,
    pub(in crate::save) world: SavedWorld<String, String>,
}
