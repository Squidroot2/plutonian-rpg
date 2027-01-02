use super::{
    broodmother, centiworm, charger_roach, frost_puff, gullet_moth, hushcap, roach, sawjaw,
    spitter_roach, worm,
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
    frost_puff::MODEL,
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
    pub idle: EnemyClip,
    /// Attack clip for hostile archetypes; `None` for non-hostile wildlife.
    pub attack: Option<EnemyClip>,
    pub death: EnemyClip,
    pub locomotion: Option<EnemyClip>,
    /// Additional named clips beyond idle/attack/death/locomotion (e.g. `SawjawRelease`, `FrostPuffStartle`).
    pub extra_clips: &'static [EnemyClip],
    pub visual_offset: Vec3,
}

impl EnemyModel {
    /// Every authored clip declared by this model contract.
    pub fn all_clips(&self) -> impl Iterator<Item = EnemyClip> + Clone {
        std::iter::once(self.idle)
            .chain(self.attack)
            .chain(std::iter::once(self.death))
            .chain(self.locomotion)
            .chain(self.extra_clips.iter().copied())
    }
}
