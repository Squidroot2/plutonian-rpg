//! Generated meshes shared between test Apps.
//!
//! The game builds one App per process, so its cache never generates a mesh twice.
//! The headless tests build hundreds,
//! which would otherwise queue a generation each on the one task pool.

use super::size::AgentSize;
use crate::world::Area;
use bevy_rerecast::Navmesh;
use std::sync::{Mutex, PoisonError};

/// Campaign terrain only, which every test loads from the same assets.
static MESHES: Mutex<Vec<(Area, AgentSize, Navmesh)>> = Mutex::new(Vec::new());

pub(super) fn find(area: Area, size: AgentSize) -> Option<Navmesh> {
    MESHES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(a, s, _)| (*a, *s) == (area, size))
        .map(|(.., navmesh)| navmesh.clone())
}

pub(super) fn keep(area: Area, size: AgentSize, navmesh: &Navmesh) {
    let mut meshes = MESHES.lock().unwrap_or_else(PoisonError::into_inner);
    if meshes.iter().all(|(a, s, _)| (*a, *s) != (area, size)) {
        meshes.push((area, size, navmesh.clone()));
    }
}
