//! Using the equipped consumable: remedies and thrown bombs on one shared slot,
//! mirroring the casting cycle in [`crate::powers`].
mod bombs;
mod consumables;

pub(crate) use bombs::ClearTransientBombs;
pub use bombs::{
    BOMB_BURST_MODELS, BombBurst, BombDetonated, BombVisuals, FROST_BOMB_BURST_MODEL,
    METHANE_BOMB_BURST_MODEL, ThrownBomb,
};
pub use consumables::*;
