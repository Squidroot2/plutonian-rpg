//! Navigation meshes for each Area and the path queries they answer.
//!
//! The mesh generation and query crates stay inside this module:
//! callers see game types only.
//! See `docs/design/navigation.md`.

mod disk;
mod follow;
mod mesh;
mod query;
mod queue;
#[cfg(any(test, feature = "test-support"))]
mod shared;
mod size;

#[cfg(test)]
mod tests;

pub use disk::{
    FINGERPRINT_OFFSET, file_name, file_path, header_fingerprint, player_cache_dir, shipped_dir,
};
pub(crate) use follow::{FollowOutcome, PathFollower};
pub use mesh::{CachedNavigation, NavigationMeshes};
pub(crate) use mesh::{NavigationPlugin, NavigationReadiness};
pub use query::{Navigation, PathError};
#[cfg(test)]
pub(crate) use queue::PathQueuePlugin;
pub use queue::{DEFAULT_SEARCHES_PER_TICK, PathPriority, PathQueue, PathQueueStats};
pub(crate) use queue::{PathKey, PathSlot, cancel_slot_on_remove};
pub use size::AgentSize;
