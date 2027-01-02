//! The moving gate, the Listening Flats, and the crossing families.
mod caravan;
mod crossing;
mod overlook;
pub mod village;
mod waystones;
pub use caravan::VILLAGER_BODY_SIZE;
pub(crate) use caravan::villager_collider;
pub use crossing::*;
pub(crate) use overlook::{STRANGE_LIGHT_INTENSITY, strange_light_visuals};
pub use plutonian_asset_contracts::crossing::{
    DEAD_GLASS_PREFIX, REPAIRABLE_WAYSTONES, SPENT_CELL_PREFIX,
};
pub(crate) use waystones::INTERACTION_OFFSET_M as WAYSTONE_INTERACTION_OFFSET_M;
pub use waystones::{RepairWaystone, RepairableWaystone, WaystoneRepairs, WaystoneState};
