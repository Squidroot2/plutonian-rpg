use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/relay_roach.glb",
    idle: EnemyClip::new("RoachIdle", 2.0),
    attack: Some(EnemyClip::new("RoachBite", 1.2)),
    death: EnemyClip::new("RoachDeath", 0.7),
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("RoachCrawl", 0.6)),
    extra_clips: &[],
};
