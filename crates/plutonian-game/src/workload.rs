//! Opt-in counts of the work actor simulation does, for the population benchmark.
//!
//! [`count`] does nothing unless the `workload-counters` feature is on,
//! so ordinary builds pay nothing for it.
//! With the feature, a thread counts only once it asks to with [`record`],
//! so timing runs from the same build only test a flag.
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
    /// Prompt candidates whose eligibility was evaluated after the
    /// distance pre-check in `find_target` (#1170).
    InteractionEligibilityChecks,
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
    /// Queued path requests cancelled before dispatch or discarded as stale.
    RoutesInvalidated,
    /// Pending path requests replaced in place by a newer goal for the same follower.
    RoutesCoalesced,
    /// Resident actors classified at [`SimulationLevel::Active`](crate::simulation_level::SimulationLevel::Active) this tick.
    LevelActive,
    /// Resident actors classified at [`SimulationLevel::Nearby`](crate::simulation_level::SimulationLevel::Nearby) this tick.
    LevelNearby,
    /// Resident actors classified at [`SimulationLevel::Distant`](crate::simulation_level::SimulationLevel::Distant) this tick.
    LevelDistant,
    /// Resident actors classified at [`SimulationLevel::Dormant`](crate::simulation_level::SimulationLevel::Dormant) this tick.
    LevelDormant,
    /// Optional civilian route blocker checks executed.
    RouteDecisions,
    /// Melee enemy planning evaluations executed.
    EnemyDecisions,
    /// Actor simulation level promotions.
    LevelPromotions,
    /// Actor simulation level demotions.
    LevelDemotions,
    /// Immediate wakes triggered by hits, projectiles, dialogue, statuses, or commitments.
    UrgentWakes,
}

/// Counts of every [`Counter`], in [`Counter::VARIANTS`] order.
pub type Counts = [u64; Counter::VARIANTS.len()];

#[cfg(feature = "workload-counters")]
thread_local! {
    static RECORDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COUNTS: std::cell::Cell<Counts> =
        const { std::cell::Cell::new([0; Counter::VARIANTS.len()]) };
}

/// Start or stop counting the work this thread does. It starts stopped.
pub fn record(on: bool) {
    #[cfg(feature = "workload-counters")]
    RECORDING.set(on);
    #[cfg(not(feature = "workload-counters"))]
    let _ = on;
}

/// Record one piece of work.
#[inline]
pub fn count(counter: Counter) {
    #[cfg(feature = "workload-counters")]
    if RECORDING.get() {
        let mut counts = COUNTS.get();
        for (total, &known) in counts.iter_mut().zip(Counter::VARIANTS) {
            *total += u64::from(known == counter);
        }
        COUNTS.set(counts);
    }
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

#[cfg(all(test, feature = "workload-counters"))]
mod tests {
    use super::*;

    #[test]
    fn work_is_counted_only_while_recording() {
        count(Counter::LineProbes);
        record(true);
        count(Counter::GroundProbes);
        record(false);
        count(Counter::LineProbes);
        let counts = take();
        for (&counter, total) in Counter::VARIANTS.iter().zip(counts) {
            assert_eq!(
                total,
                u64::from(counter == Counter::GroundProbes),
                "{counter:?}"
            );
        }
    }
}
