use super::{
    driver::{Outcome, PopulationConfig, count_of},
    headless::measure,
    placement::{self, Kind},
    workload::{self, Scenario, Workload},
};
use plutonian_game::workload::Counter;
use std::{env, process::Command};

/// Set in the child process that runs a counted test by itself.
const ALONE: &str = "PLUTONIAN_POPULATION_TEST_ALONE";

/// Runs `body` in a process that runs only the test named `name`.
///
/// Work is counted per thread,
/// and a thread waiting on the shared task pool runs other tests' systems too.
fn alone(name: &str, body: impl FnOnce()) {
    if env::var_os(ALONE).is_some() {
        body();
        return;
    }
    let (_, module) = module_path!()
        .split_once("::")
        .expect("a module in a crate");
    let child = Command::new(env::current_exe().expect("the test binary"))
        .args([&format!("{module}::{name}"), "--exact", "--nocapture"])
        .env(ALONE, "1")
        .output()
        .expect("the test binary runs");
    let stdout = String::from_utf8_lossy(&child.stdout);
    assert!(
        child.status.success() && stdout.contains("1 passed"),
        "{stdout}{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

fn counted(workload: Workload, warmup_ticks: u32, measure_ticks: u32) -> Outcome {
    let mut config = PopulationConfig::new(workload, 7, None);
    config.warmup_ticks = warmup_ticks;
    config.measure_ticks = measure_ticks;
    config.counting = true;
    measure(config)
}

fn total(outcome: &Outcome, counter: Counter) -> u64 {
    outcome
        .counts
        .iter()
        .map(|counts| count_of(counts, counter))
        .sum()
}

#[test]
fn placements_depend_only_on_the_workload_and_seed() {
    for workload in workload::WORKLOADS {
        let placed = placement::place(workload.scenario, 3);
        assert_eq!(
            placed,
            placement::place(workload.scenario, 3),
            "{}",
            workload.name
        );
        // Lanes are a fixed formation that no seed moves.
        if matches!(workload.scenario, Scenario::Crowd(_)) {
            assert_ne!(
                placed,
                placement::place(workload.scenario, 4),
                "{}",
                workload.name
            );
        }
    }
}

/// Every kind of actor acts as the workload intends,
/// and a rerun does exactly the same work.
#[test]
fn a_seeded_population_repeats_its_work_and_behavior() {
    alone(
        "a_seeded_population_repeats_its_work_and_behavior",
        repeats_work_and_behavior,
    );
}

fn repeats_work_and_behavior() {
    let mixed = workload::mixed("test-mixed", 3);
    let first = counted(mixed, 128, 192);
    assert_eq!(first.failures, Vec::<String>::new());
    for kind in [Kind::Idle, Kind::Walker, Kind::Pursuer, Kind::Waiting] {
        let name: &str = kind.into();
        assert!(first.behavior.contains_key(name), "{name} actors ran");
    }
    for counter in [
        Counter::PursuitCandidates,
        Counter::InteractionCandidates,
        Counter::GroundProbes,
        Counter::LineProbes,
        Counter::MovementProbes,
        Counter::RoutesFound,
    ] {
        assert!(total(&first, counter) > 0, "{counter:?} is counted");
    }

    let second = counted(mixed, 128, 192);
    assert_eq!(first.counts, second.counts);
    assert_eq!(first.behavior, second.behavior);
    assert_eq!(first.hits, second.hits);
}

#[test]
fn lane_walkers_respect_the_path_queue_budget_per_tick() {
    alone(
        "lane_walkers_respect_the_path_queue_budget_per_tick",
        lane_walkers_are_budgeted,
    );
}

fn lane_walkers_are_budgeted() {
    let walkers = 12;
    let budget = u64::try_from(plutonian_game::navigation::DEFAULT_SEARCHES_PER_TICK)
        .expect("budget fits in u64");
    let outcome = counted(
        Workload {
            name: "test-lanes",
            scenario: Scenario::Lanes { walkers },
        },
        16,
        128,
    );
    assert_eq!(outcome.failures, Vec::<String>::new());
    let peak = outcome
        .counts
        .iter()
        .map(|counts| count_of(counts, Counter::RouteAttempts))
        .max()
        .unwrap_or(0);
    assert!(peak > 0, "lane walkers queried routes");
    assert!(
        peak <= budget,
        "peak per-tick route attempts {peak} exceeded budget {budget}"
    );
    assert!(
        total(&outcome, Counter::RoutesFound) >= u64::from(walkers),
        "all lane walkers received routes"
    );
    assert_eq!(total(&outcome, Counter::RoutesOffMesh), 0);
    assert_eq!(total(&outcome, Counter::RoutesUnconnected), 0);
}
