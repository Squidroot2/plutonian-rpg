//! Navigation meshes for each Area and the path queries they answer.
//!
//! The mesh generation and query crates stay inside this module:
//! callers see game types only.
//! See `docs/design/navigation.md`.

mod disk;
mod follow;
mod mesh;
mod query;
#[cfg(test)]
mod shared;
mod size;

#[cfg(test)]
mod tests;

pub(crate) use disk::player_cache_dir;
pub(crate) use follow::PathFollower;
#[allow(unused_imports, reason = "#975 times pursuit against the replan rate")]
pub(crate) use follow::REPLAN_INTERVAL_SECONDS;
pub(crate) use mesh::NavigationMeshes;
pub(crate) use mesh::{NavigationPlugin, NavigationReadiness};
pub(crate) use query::Navigation;
#[allow(unused_imports, reason = "#975 handles failed pursuit paths")]
pub(crate) use query::PathError;
pub(crate) use size::AgentSize;
