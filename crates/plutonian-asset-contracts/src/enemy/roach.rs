use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/relay_roach.glb",
    clips: [
        EnemyClip::new("RoachIdle", 2.0),
        EnemyClip::new("RoachBite", 1.2),
        EnemyClip::new("RoachDeath", 0.7),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("RoachCrawl", 0.6)),
    extra_clips: &[],
};
