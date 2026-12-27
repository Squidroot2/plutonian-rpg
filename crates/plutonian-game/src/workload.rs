//! Opt-in counts of the work actor simulation does, for the population benchmark.
//!
//! [`count`] does nothing unless the `workload-counters` feature is on,
//! so ordinary builds pay nothing for it.
//! Counts belong to the calling thread,
//! so run every schedule single-threaded to see all of them,
//! and run one app in the process:
//! a thread waiting on the shared task pool runs other apps' systems too.
//!
//! Only the work the shipped population workloads exercise is counted.
//! Player, camera and the other enemy species probe without being counted.
//!
//! To report more work, add a [`Counter`] and call [`count`] where it happens.

use strum::{IntoStaticStr, VariantArray};

/// One kind of work. The benchmark reports each under its snake-case name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, IntoStaticStr, VariantArray)]
#[strum(serialize_all = "snake_case")]
pub enum Counter {
    /// Bodies a pursuer looked at to decide whether to pass one.
    PursuitCandidates,
    /// Blockers a civilian route looked at to decide whether to pass one.
    RouteCandidates,
    /// Targets examined for the player's interaction prompt.
    InteractionCandidates,
    /// Downward rays looking for walkable ground.
    GroundProbes,
    /// Rays testing sight, a clear corridor or an unobstructed target.
    LineProbes,
    /// Collider sweeps and overlap tests that move a ground actor.
    MovementProbes,
    /// Navigation path queries.
    RouteAttempts,
    RoutesFound,
    /// Queries with an end too far from walkable ground.
    RoutesOffMesh,
    /// Queries whose ends no walkable ground connects.
    RoutesUnconnected,
}

/// Counts of every [`Counter`], in [`Counter::VARIANTS`] order.
pub type Counts = [u64; Counter::VARIANTS.len()];

#[cfg(feature = "workload-counters")]
thread_local! {
    static COUNTS: std::cell::Cell<Counts> =
        const { std::cell::Cell::new([0; Counter::VARIANTS.len()]) };
}

/// Record one piece of work.
#[inline]
pub fn count(counter: Counter) {
    #[cfg(feature = "workload-counters")]
    COUNTS.with(|cell| {
        let mut counts = cell.get();
        for (total, &known) in counts.iter_mut().zip(Counter::VARIANTS) {
            *total += u64::from(known == counter);
        }
        cell.set(counts);
    });
    #[cfg(not(feature = "workload-counters"))]
    let _ = counter;
}

/// This thread's counts since the last call, which are reset.
/// All zero without the `workload-counters` feature.
pub fn take() -> Counts {
    #[cfg(feature = "workload-counters")]
    return COUNTS.with(|cell| cell.replace([0; Counter::VARIANTS.len()]));
    #[cfg(not(feature = "workload-counters"))]
    [0; Counter::VARIANTS.len()]
}
