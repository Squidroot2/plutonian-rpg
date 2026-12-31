//! Shared attack clip timing: the frame rate and the impact and recovery
//! frames of weapon swings and punches.
//!
//! Gameplay contact timing and the asset checker's sampled attack poses
//! read these same definitions, so animation speed, windup and recovery
//! stay in agreement between the two.

use plutonian_content::WeaponKind;

/// Frame rate of the authored attack clips.
pub const ATTACK_CLIP_FPS: f32 = 24.0;
const SPEAR_IMPACT_FRAME: f32 = 6.0;
const SPEAR_RECOVERY_FRAME: f32 = 16.0;
const STAFF_IMPACT_FRAME: f32 = 8.0;
const STAFF_RECOVERY_FRAME: f32 = 20.0;
const SWORD_IMPACT_FRAME: f32 = 5.0;
const SWORD_RECOVERY_FRAME: f32 = 12.0;
const FIST_IMPACT_FRAME: f32 = 5.0;
const FIST_RECOVERY_FRAME: f32 = 12.0;

/// Seconds from the start of a swing to its impact and to the end of its recovery.
pub const fn weapon_timing(kind: WeaponKind) -> (f32, f32) {
    let (impact, recovery) = match kind {
        // Ranged weapons never swing: `WeaponAttack::begin` only starts
        // melee forms, so these arms are unreachable in game.
        WeaponKind::Spear | WeaponKind::Musket | WeaponKind::Pistol => {
            (SPEAR_IMPACT_FRAME, SPEAR_RECOVERY_FRAME)
        }
        WeaponKind::Staff => (STAFF_IMPACT_FRAME, STAFF_RECOVERY_FRAME),
        WeaponKind::Shortsword => (SWORD_IMPACT_FRAME, SWORD_RECOVERY_FRAME),
    };
    (impact / ATTACK_CLIP_FPS, recovery / ATTACK_CLIP_FPS)
}

/// Seconds from the start of a punch to its impact and to the end of its recovery.
pub const fn fist_timing() -> (f32, f32) {
    (
        FIST_IMPACT_FRAME / ATTACK_CLIP_FPS,
        FIST_RECOVERY_FRAME / ATTACK_CLIP_FPS,
    )
}
