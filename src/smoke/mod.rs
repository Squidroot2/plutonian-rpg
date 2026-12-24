//! Opt-in desktop checks for live gameplay and shipped-map collisions.
mod audio;
mod bench;
pub(crate) mod compact_capture;
mod console;
mod drill;
mod equipment;
mod input;
pub(crate) mod inventory;
mod nemi;
mod quest_tracking;
mod smoke;
mod spear;
mod statuses;
mod world;
mod worm;
pub(crate) use input::{ClickPhase, IgnoreDesktopInput, SmokeInputPlugin, ui_pointer_location};
pub(crate) use smoke::*;
