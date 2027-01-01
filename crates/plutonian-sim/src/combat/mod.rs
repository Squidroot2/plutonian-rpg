//! Combat calculations and the balance tables rendered from them.
//!
//! `model` owns enemy and weapon construction, attack cadence, and
//! hit/time calculations, using the shared melee timing from
//! `plutonian-asset-contracts` and the gameplay APIs for speed, loadouts,
//! and mitigation.
//! `tables` owns the Markdown rendering: damage and cadence labels, armor
//! combinations, and the combat and configured-XP table writers.
//! `report` owns options, validation, catalog loading, rank selection,
//! and section order; route rewards stay in `progression` and travel
//! formulas stay in gameplay.

mod model;
mod tables;

pub(crate) use model::enemy_stats;
pub(crate) use tables::{
    armor_defense_table, offense_table, starting_defense_table, write_configured_xp,
    write_enemy_summary, write_starting_offense,
};
