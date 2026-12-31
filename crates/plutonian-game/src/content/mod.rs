//! Acquires the authored gameplay catalogs used to build a session through Bevy
//! and materializes runtime state from them.
//! `plutonian-content` owns their definitions and validation stages.
//!
//! Items, enemies, NPCs, and world placements are defined as RON assets and
//! loaded together during boot. The catalogs are validated as a group before
//! becoming resources; failures or timeouts send boot to the failed state.
//! The compact IDs shared by catalog references and save data come from
//! `plutonian-content`.
mod appearance_swatches;
mod backgrounds;
pub(crate) mod composition;
mod content;
mod enemies;
mod loadout;
mod locations;
mod npcs;
mod placements;
mod shops;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
pub(crate) mod tests;
pub use content::*;
#[cfg(test)]
pub(crate) use placements::spawn_encounters as spawn_encounters_for_test;
