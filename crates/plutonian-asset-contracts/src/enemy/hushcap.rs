use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/hushcap.glb",
    clips: [
        EnemyClip::new("HushcapIdle", 2.0),
        EnemyClip::new("HushcapSpit", 2.1),
        EnemyClip::new("HushcapDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: None,
    extra_clips: &[],
};
