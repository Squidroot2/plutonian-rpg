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
mod inn_cellar;
mod map;
mod orbit;
mod outdoor_area;
mod power_cavern;
mod quest_hud;
mod relay;
mod roster;
mod runner;
mod settings;
mod shots;
mod sleep_allocation;
mod staging;
mod startup;
mod swatches;
mod trapper_ridge;
mod worm_nest;
pub use runner::run;

use capture::{OutputDir, capture_to, fail};
use shots::{FRAME_STEP, SETTLE_FRAMES, ShotStep, ShotSuite};
use staging::{
    COURTYARD_LOOK_TARGET, COURTYARD_SPOT, NEMI_APPROACH_SPOT, place_player, tent_bed_anchor,
};
