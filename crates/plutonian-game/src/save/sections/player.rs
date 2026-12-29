use crate::{
    content::{AreaId, BackgroundId},
    food::Meal,
    order::OrderRank,
    player::SavedProgress,
    powers::KnownPowers,
    quest::SavedJournal,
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
pub(in crate::save) struct StoredPlayer {
    pub(in crate::save) player_name: String,
    pub(in crate::save) checkpoint_bed: String,
    pub(in crate::save) background: Option<BackgroundId>,
    pub(in crate::save) appearance: WireAppearance,
    pub(in crate::save) order_rank: OrderRank,
    pub(in crate::save) journal: SavedJournal,
    pub(in crate::save) progression: SavedProgress<String>,
    pub(in crate::save) powers: KnownPowers<String>,
    pub(in crate::save) recipes: BTreeSet<String>,
    pub(in crate::save) meal: Meal,
    pub(in crate::save) discovered_locations: BTreeSet<String>,
    pub(in crate::save) visited_areas: BTreeSet<AreaId>,
}

/// The player's look under its semantic keys.
#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub(in crate::save) struct WireAppearance {
    pub(in crate::save) scale: f32,
    pub(in crate::save) build: String,
    pub(in crate::save) growth: Option<String>,
    pub(in crate::save) marking: Option<String>,
    pub(in crate::save) tints: BTreeMap<String, [f32; 3]>,
}
