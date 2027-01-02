//! Using the equipped consumable: remedies, thrown bombs, and placed traps on one shared slot,
//! mirroring the casting cycle in [`crate::powers`].
mod bombs;
mod consumables;
mod traps;

pub use bombs::{
    BOMB_BURST_MODELS, BombBurst, BombDetonated, BombVisuals, FROST_BOMB_BURST_MODEL,
    METHANE_BOMB_BURST_MODEL, ThrownBomb,
};
pub use consumables::*;
pub use traps::{ArmedTrap, MAX_ARMED_TRAPS, TRAP_MODELS, TrapSnap, TrapTriggered, TrapVisuals};
