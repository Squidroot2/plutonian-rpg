use super::{EnemyClip, EnemyModel};
use glam::Vec3;

/// Frost Puff model and runtime animation contract:
/// - **Root & grounding (Bevy Y-up, `+Z` forward):** model origin `(0, 0, 0)` sits at the feet
///   on walkable ground, with hind foot soles resting at `Y = 0.00 m` across idle and startle
///   stance frames.
/// - **Visual envelope:** `~0.54 m` wide (`±0.27 m` X), `~0.54 m` fore-aft depth
///   (`-0.31..+0.23 m` Z), and `~0.66 m` standing height at the crown crystal apex (peaking near
///   `Y = 0.85 m` mid-hop).
/// - **Clips (authored at 60 fps; world translation owned by gameplay):**
///   - `FrostPuffIdle` (`1.600 s`): seamless breathing and curious head-tilt loop with planted
///     feet.
///   - `FrostPuffStartle` (`0.400 s`, [`STARTLE_CLIP`]): one-shot crouch and startled pop-up hop
///     triggered when spooked before fleeing.
///   - `FrostPuffHop` (`0.500 s`): seamless bounding hop cycle used while fleeing or relocating.
///   - `FrostPuffDeath` (`0.600 s`): one-shot tumble onto its side resting cleanly at `Y >= 0.00 m`.
pub const MODEL: EnemyModel = EnemyModel {
    path: "models/frost_puff.glb",
    idle: EnemyClip::new("FrostPuffIdle", 1.6),
    attack: None,
    death: EnemyClip::new("FrostPuffDeath", 0.6),
    locomotion: Some(EnemyClip::new("FrostPuffHop", 0.5)),
    extra_clips: &[EnemyClip::new(STARTLE_CLIP, STARTLE_DURATION_S)],
    visual_offset: Vec3::ZERO,
};

pub const STARTLE_CLIP: &str = "FrostPuffStartle";
pub const STARTLE_DURATION_S: f32 = 0.4;
