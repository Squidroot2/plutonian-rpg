//! Opt-in desktop checks for live gameplay and shipped-map collisions.
mod audio;
mod bench;
mod console;
mod drill;
mod equipment;
pub(crate) mod inventory;
mod nemi;
mod population;
mod quest_tracking;
mod residency;
mod smoke;
mod spear;
mod statuses;
mod world;
mod worm;
pub(crate) use population::PopulationSmokePlugin;
pub(crate) use residency::ResidencyPlugin;
pub(crate) use smoke::*;
