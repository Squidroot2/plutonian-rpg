//! Generated meshes shared between test Apps.
//!
//! The game builds one App per process, so its cache never generates a mesh twice.
//! The headless tests build hundreds,
//! which would otherwise queue a generation each on the one task pool.

use super::size::AgentSize;
use crate::world::AreaId;
use bevy_rerecast::Navmesh;
use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Campaign terrain only, which every test loads from the same assets.
static MESHES: Mutex<Vec<(AreaId, AgentSize, Navmesh)>> = Mutex::new(Vec::new());

/// How long one App may hold a generation claim before another may take over.
/// A claim outlives its App if a test ends mid-generation,
/// and the waiters must not wait on it forever.
const CLAIM_STALE_AFTER: Duration = Duration::from_secs(60);

/// The Area generations currently claimed by some test App, with their token and start.
static GENERATING: Mutex<Vec<(AreaId, u64, Instant)>> = Mutex::new(Vec::new());
static NEXT_CLAIM: AtomicU64 = AtomicU64::new(1);

/// Whether one size class of an Area is already in the shared cache.
pub(super) fn has(area: AreaId, size: AgentSize) -> bool {
    MESHES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|(a, s, _)| (*a, *s) == (area, size))
}

/// Claim the generation of an Area's meshes for one App.
/// `None` while another App's claim is fresh: that App shares its result,
/// so parallel tests queue one generation per Area on the task pool, not one per App.
/// A stale claim may be taken over; its owner's late release is then a no-op.
pub(super) fn claim(area: AreaId) -> Option<u64> {
    let mut claims = GENERATING.lock().unwrap_or_else(PoisonError::into_inner);
    if claims
        .iter()
        .any(|(a, _, started)| *a == area && started.elapsed() < CLAIM_STALE_AFTER)
    {
        return None;
    }
    let token = NEXT_CLAIM.fetch_add(1, Ordering::Relaxed);
    claims.retain(|(a, _, _)| *a != area);
    claims.push((area, token, Instant::now()));
    Some(token)
}

/// Give up a claim. A claim that was taken over keeps its new owner's token.
pub(super) fn release(area: AreaId, token: u64) {
    GENERATING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(a, held, _)| !(*a == area && *held == token));
}

pub(super) fn find(area: AreaId, size: AgentSize) -> Option<Navmesh> {
    MESHES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(a, s, _)| (*a, *s) == (area, size))
        .map(|(.., navmesh)| navmesh.clone())
}

pub(super) fn keep(area: AreaId, size: AgentSize, navmesh: &Navmesh) {
    let mut meshes = MESHES.lock().unwrap_or_else(PoisonError::into_inner);
    if meshes.iter().all(|(a, s, _)| (*a, *s) != (area, size)) {
        meshes.push((area, size, navmesh.clone()));
    }
}
