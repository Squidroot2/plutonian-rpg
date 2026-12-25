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
pub(crate) use mesh::NavigationMeshes;
pub(crate) use mesh::{NavigationPlugin, NavigationReadiness};
pub(crate) use query::Navigation;
#[cfg(test)]
pub(crate) use query::PathError;
pub(crate) use size::AgentSize;
