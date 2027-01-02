//! Enemy models and the animation clips their exports must supply.

pub mod broodmother;
pub mod centiworm;
pub mod charger_roach;
pub mod frost_puff;
pub mod gullet_moth;
pub mod hushcap;
mod model;
pub mod roach;
pub mod sawjaw;
pub mod spitter_roach;
pub mod worm;

pub use model::{ENEMY_MODELS, EnemyClip, EnemyModel};
