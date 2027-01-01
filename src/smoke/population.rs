//! Desktop frame times of one population workload (`--smoke-population`).
//!
//! The workload and its driver are shared with the headless runner,
//! in `crate::population`. `scripts/population_bench.py` runs both.

use crate::desktop_automation::{DesktopInputPlugin, directional_shadows_env_override};
use crate::{
    population::PopulationPlugin,
    world::{DirectionalShadowPreference, SmokeRun},
};
use bevy::prelude::*;
use std::time::Instant;

pub(crate) struct PopulationSmokePlugin;

impl Plugin for PopulationSmokePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((DesktopInputPlugin, PopulationPlugin::from_env()))
            .insert_resource(SmokeRun(Instant::now()))
            .add_systems(Update, select_shadows.run_if(run_once));
    }
}

/// Smoke runs load an isolated config, so the preset comes from the environment.
fn select_shadows(mut shadows: ResMut<DirectionalShadowPreference>) {
    if let Some(quality) = directional_shadows_env_override() {
        shadows.0 = quality;
    }
}
