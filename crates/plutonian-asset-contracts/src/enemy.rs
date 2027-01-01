//! Enemy models and the animation clips their exports must supply.

use glam::Vec3;

pub mod broodmother;
pub mod centiworm;
pub mod charger_roach;
pub mod gullet_moth;
pub mod hushcap;
pub mod roach;
pub mod sawjaw;
pub mod spitter_roach;
pub mod worm;

/// The registry used by both runtime loading and the headless asset checker.
pub const ENEMY_MODELS: &[EnemyModel] = &[
    worm::MODEL,
    centiworm::MODEL,
    broodmother::MODEL,
    roach::MODEL,
    charger_roach::MODEL,
    spitter_roach::MODEL,
    hushcap::MODEL,
    gullet_moth::MODEL,
    sawjaw::MODEL,
];

#[derive(Clone, Copy)]
pub struct EnemyClip {
    pub name: &'static str,
    /// Duration of the authored export, independent of runtime playback speed.
    pub duration_s: f32,
}

impl EnemyClip {
    pub const fn new(name: &'static str, duration_s: f32) -> Self {
        Self { name, duration_s }
    }
}

pub struct EnemyModel {
    pub path: &'static str,
    /// Idle, attack, and death, in that order.
    pub clips: [EnemyClip; 3],
    pub locomotion: Option<EnemyClip>,
    /// Additional named clips beyond idle/attack/death/locomotion (e.g. `SawjawRelease`).
    pub extra_clips: &'static [EnemyClip],
    pub visual_offset: Vec3,
}
