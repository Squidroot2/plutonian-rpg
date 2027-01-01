mod arbitrary;
mod bombs;
mod capture;
mod cast;
mod catalog;
mod checkpoint;
mod clara_abbey;
mod cli;
mod crafting;
mod creation;
mod dialogue;
mod documentation;
mod inn_cellar;
mod legacy;
mod map;
mod orbit;
mod outdoor_area;
mod power_cavern;
mod quest_hud;
mod relay;
mod roster;
mod runner;
mod settings;
mod sleep_allocation;
mod staging;
mod startup;
mod swatches;
mod trapper_ridge;
mod worm_nest;
pub use runner::run;

use capture::{FRAME_STEP, OutputDir, SETTLE_FRAMES, capture_to, fail};
use catalog::ShotSuite;
use legacy::ShotStep;
use staging::{
    COURTYARD_LOOK_TARGET, COURTYARD_SPOT, NEMI_APPROACH_SPOT, WORM_NEST_SURFACE_DISTANCE,
    WORM_NEST_SURFACE_PITCH, WORM_NEST_SURFACE_SPOT, WORM_NEST_SURFACE_TARGET, place_player,
    tent_bed_anchor,
};
