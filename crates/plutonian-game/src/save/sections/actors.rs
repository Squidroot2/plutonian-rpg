use crate::save::types::{SavedCorpseLoot, SavedEncounter, SavedExperience, SavedNpc};
use std::collections::BTreeMap;

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredActors {
    pub(in crate::save) encounters: BTreeMap<String, SavedEncounter>,
    pub(in crate::save) corpse_loot: BTreeMap<String, SavedCorpseLoot<String>>,
    pub(in crate::save) npcs: BTreeMap<String, SavedNpc<String>>,
    pub(in crate::save) experience: SavedExperience<String, String>,
}
