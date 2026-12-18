//! Opt-in desktop checks for live gameplay and shipped-map collisions.
mod bench;
mod charger;
mod equipment;
mod input;
pub(crate) mod inventory;
mod nemi;
mod quest_tracking;
mod smoke;
mod spear;
mod spitter;
mod world;
mod worm;
pub(crate) use input::{IgnoreDesktopInput, SmokeInputPlugin};
pub(crate) use smoke::*;
