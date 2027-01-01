use super::{EnemyClip, EnemyModel};
use glam::Vec3;

/// Gullet Moth model and runtime animation contract for #444:
/// - **Hover offset:** `1.15 m` above walkable floor so always-low hover and recovery stay within
///   melee reach for shortswords, staves, and polearms.
/// - **Torso collider:** horizontal torso capsule (`radius = 0.38 m`, `length = 0.45 m`) plus
///   symmetric inner wing-shoulder spheres (`(±0.42, -0.04, 0.0)`, `radius = 0.34 m`) inside the
///   hovering `~2.5 m` wingspan.
/// - **Attack phases (`MothAttack`, `1.5 s`):** wing-flare windup `0.0–0.60 s`, forward swoop-strike
///   contact peaking at `~0.75 s`, and steadier recovery hover `0.87–1.50 s`.
/// - **Death & grounding ownership:** runtime (#444) owns the ground-probed vertical drop from
///   hover height (`1.15 m`) down to the resting corpse origin (`0.36 m` above walkable floor).
///   `MothDeath` (`0.9 s`) plays the in-place collapse and upward wing-fold around the origin so
///   the body and wings settle cleanly on top of the floor without double-dropping or clipping,
///   while runtime death fades `Warm throat` toward `Mouth cavity` (matching `src/worm.rs`).
pub const MODEL: EnemyModel = EnemyModel {
    path: "models/gullet_moth.glb",
    clips: [
        EnemyClip::new("MothIdle", 1.6),
        EnemyClip::new("MothAttack", 1.5),
        EnemyClip::new("MothDeath", 0.9),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("MothFlight", 0.8)),
    extra_clips: &[],
};
