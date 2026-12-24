//! Navigation meshes for each Area and the path queries they answer.
//!
//! The mesh generation and query crates stay inside this module:
//! callers see game types only.
//! See `docs/design/navigation.md`.

mod follow;
mod mesh;
mod query;
#[cfg(test)]
mod shared;
mod size;

#[cfg(test)]
mod tests;

#[allow(
    unused_imports,
    reason = "actors adopt path following and size classes in #973 and #975"
)]
pub(crate) use follow::{PathFollower, REPLAN_INTERVAL_SECONDS};
#[cfg(test)]
pub(crate) use mesh::NavigationMeshes;
pub(crate) use mesh::{NavigationPlugin, NavigationReadiness};
#[allow(unused_imports, reason = "actors adopt paths in #973 and #975")]
pub(crate) use query::{Navigation, PathError};
#[allow(
    unused_imports,
    reason = "#975 adds classes and assigns them to species"
)]
pub(crate) use size::AgentSize;
