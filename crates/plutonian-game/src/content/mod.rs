//! Loads and validates the authored gameplay catalogs used to build a session.
//!
//! Items, enemies, NPCs, and world placements are defined as RON assets and
//! loaded together during boot. The catalogs are validated as a group before
//! becoming resources; failures or timeouts send boot to the failed state.
//! This module also defines the compact IDs shared by catalog references and
//! save data.
mod appearance_swatches;
mod areas;
mod backgrounds;
pub(crate) mod composition;
mod content;
mod enemies;
mod ids;
mod items;
mod locations;
mod npcs;
mod placements;
mod plutonian_appearance;
mod powers;
mod recipes;
mod shops;
mod skills;
mod statuses;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
pub(crate) mod tests;
mod validation;
pub use content::*;
#[cfg(test)]
pub(crate) use placements::spawn_encounters as spawn_encounters_for_test;
pub use validation::*;
