use super::{EnemyClip, EnemyModel};
use glam::Vec3;

pub const MODEL: EnemyModel = EnemyModel {
    path: "models/broodmother.glb",
    clips: [
        EnemyClip::new("BroodmotherIdle", 2.4),
        EnemyClip::new("BroodmotherSlam", 3.3),
        EnemyClip::new("BroodmotherDeath", 1.5),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("BroodmotherShift", 1.2)),
    extra_clips: &[],
};
