use super::{
    broodmother, centiworm, charger_roach, gullet_moth, hushcap, roach, sawjaw, spitter_roach, worm,
};
use glam::Vec3;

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
