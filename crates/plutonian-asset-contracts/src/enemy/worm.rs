use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/ice_worm.glb",
    idle: EnemyClip::new("WormIdle", 2.0),
    attack: Some(EnemyClip::new("WormBite", 1.4)),
    death: EnemyClip::new("WormDeath", 0.7),
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("WormCrawl", 0.9)),
    extra_clips: &[],
};
