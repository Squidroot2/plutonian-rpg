use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/centiworm.glb",
    clips: [
        EnemyClip::new("CentiwormIdle", 1.6),
        EnemyClip::new("CentiwormAttack", 1.0),
        EnemyClip::new("CentiwormDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("CentiwormSkitter", 0.5)),
    extra_clips: &[],
};
