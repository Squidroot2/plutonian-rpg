//! Navigation meshes for each Area and the path queries they answer.
//!
//! The mesh generation and query crates stay inside this module:
//! callers see game types only.
//! See `docs/design/navigation.md`.

mod disk;
mod follow;
mod mesh;
mod query;
#[cfg(any(test, feature = "test-support"))]
mod shared;
mod size;

#[cfg(test)]
mod tests;

pub use disk::player_cache_dir;
pub(crate) use follow::PathFollower;
pub use mesh::{CachedNavigation, NavigationMeshes};
pub(crate) use mesh::{NavigationPlugin, NavigationReadiness};
pub use query::{Navigation, PathError};
pub use size::AgentSize;
