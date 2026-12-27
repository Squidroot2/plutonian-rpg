//! Runs a workload in the headless game, one fixed tick per frame.
//!
//! A counting run is single-threaded, so that one thread sees all the work.
//! A timing run uses the game's own multi-threaded schedules and counts nothing.

use super::driver::{self, Outcome, PopulationConfig, PopulationRun};
use crate::{GameState, headless_harness, loading::LoadStatus};
use bevy::{ecs::schedule::SingleThreadedExecutor, prelude::*, time::TimeUpdateStrategy};
use plutonian_game::workload as work;
use std::time::{Duration, Instant};

/// Far longer than any workload takes, to end a run that stopped ticking.
const TIMEOUT: Duration = Duration::from_secs(600);

pub(super) fn measure(config: PopulationConfig) -> Outcome {
    let mut app = headless_harness::game();
    driver::install(&mut app, config.clone());
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    work::record(config.counting);
    if config.counting {
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
    }
    let deadline = Instant::now() + TIMEOUT;
    // The driver starts a new game once the headless app reaches the title.
    loop {
        assert!(
            app.world()
                .get_resource::<State<GameState>>()
                .is_none_or(|state| *state.get() != GameState::Failed),
            "loading failed: {:?}",
            app.world().resource::<LoadStatus>().error
        );
        if let Some(outcome) = app
            .world_mut()
            .resource_mut::<PopulationRun>()
            .outcome
            .take()
        {
            return outcome;
        }
        assert!(
            Instant::now() < deadline,
            "population workload {} never finished",
            config.workload.name
        );
        app.update();
        std::thread::yield_now();
    }
}
