use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/centiworm.glb",
    idle: EnemyClip::new("CentiwormIdle", 1.6),
    attack: Some(EnemyClip::new("CentiwormAttack", 1.0)),
    death: EnemyClip::new("CentiwormDeath", 0.8),
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("CentiwormSkitter", 0.5)),
    extra_clips: &[],
};
