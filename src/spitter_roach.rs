use crate::enemy::{EnemyClip, EnemyModel};
use bevy::math::Vec3;

/// Fan Spitter roach model and runtime animation contract for #670 and #673:
/// - **Root & grounding (Bevy Y-up, `+Z` forward):** model origin `(0, 0, 0)` sits
///   [`GROUND_OFFSET`] (`0.32 m`, matching the ordinary Relay roach) above the walkable floor,
///   where all six claw tips rest solidly at `Y = -0.32 m` across idle, windup, spit, recovery,
///   and stance frames.
/// - **Visual envelope:** `~1.70 m` neutral leg span (`±0.85 m` X, widening to `±0.93 m` while
///   planted for spit), `~1.57 m` fore-aft length (`-0.84..+0.73 m` Z). While scuttling, the
///   pleated russet frill stays folded flat along the back (`~0.58 m` crest height off the floor);
///   at full windup, the semicircular russet-and-yellow-green fan rises to `Y = +0.93 m`
///   (`~1.25 m` above the floor) with no separate throat sac.
/// - **Collider (#670):** compound cuboid sized [`COLLIDER_SIZE`] (`1.00 × 1.10 × 1.25 m`, X/Y/Z)
///   extending upward from the floor at `Y = COLLIDER_SIZE.y / 2.0 - GROUND_OFFSET + 0.01`,
///   matching the ordinary roach footprint reserved at `SPITTER_ANCHOR_LOCAL` in `inn_cellar.rs`.
/// - **Luminous frill material:** the glowing yellow-green fluid core, suspended bubbles, and
///   mouth spit droplet share [`FRILL_GLOW_MATERIAL`] (`"Spitter frill glow"`), allowing optional
///   runtime emissive modulation or charge lighting in #670.
/// - **Clips (authored at 60 fps; projectile spawn and repositioning owned by gameplay #670):**
///   - `SpitterIdle` (`2.000 s`): seamless breathing loop with the frill folded sleekly back and
///     dimmed, and all six feet planted.
///   - `SpitterCrawl` (`0.600 s`): seamless nimble tripod scuttle matching the Relay roach cadence
///     with the frill kept folded back and dim.
///   - `SpitterSpit` (`0.900 s`): one-shot planted windup and mouth spit:
///     - `0.000–0.800 s`: feet plant firmly, chest rises slightly, and the seven-rib frill unfolds
///       into a broad glowing yellow-green fan as a spit droplet swells at the mouth.
///     - `0.800 s` ([`SPIT_RELEASE_SECONDS`]): projectile release from the mouth at full fan
///       extension; local Bevy muzzle offset sits at [`SPIT_MUZZLE_OFFSET`] (`(0.0, 0.01, 0.71)`).
///     - `0.800–0.900 s`: forward spitting follow-through ending in the exact `SpitterRecovery`
///       frame 0 pose.
///   - `SpitterRecovery` (`0.900 s`, [`RECOVERY_CLIP`]): starts from the full-fan post-spit pose,
///     rapidly dims the luminous fluid core (`0.000–0.310 s`), folds the frill completely back
///     over the carapace (`0.130–0.740 s`), and relaxes the legs into `SpitterIdle` /
///     `SpitterCrawl` frame 0 before moving again.
///   - `SpitterDeath` (`0.800 s`): roach-family belly-up roll with the frill dimmed and pleated
///     beneath the overturned shell and all six legs curled upward; final resting shell sits at
///     `Y = -0.33 m` (within `1 cm` of `-GROUND_OFFSET`).
pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/spitter_roach.glb",
    clips: [
        EnemyClip::new("SpitterIdle", 2.0),
        EnemyClip::new("SpitterSpit", 0.9),
        EnemyClip::new("SpitterDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("SpitterCrawl", 0.6)),
    extra_clips: &[EnemyClip::new(RECOVERY_CLIP, RECOVERY_DURATION_S)],
};

pub(crate) const RECOVERY_CLIP: &str = "SpitterRecovery";
pub(crate) const RECOVERY_DURATION_S: f32 = 0.9;

#[expect(
    dead_code,
    reason = "consumed by Spitter grounding and collider setup in #670"
)]
pub(crate) const GROUND_OFFSET: f32 = 0.32;

#[expect(
    dead_code,
    reason = "consumed by Spitter projectile release timing in #670"
)]
pub(crate) const SPIT_RELEASE_SECONDS: f32 = 0.8;

#[expect(
    dead_code,
    reason = "consumed by Spitter projectile spawn offset in #670"
)]
pub(crate) const SPIT_MUZZLE_OFFSET: Vec3 = Vec3::new(0.0, 0.01, 0.71);

#[expect(dead_code, reason = "consumed by Spitter collider setup in #670")]
pub(crate) const COLLIDER_SIZE: Vec3 = Vec3::new(1.00, 1.10, 1.25);

#[expect(
    dead_code,
    reason = "consumed by optional Spitter frill emissive cues in #670"
)]
pub(crate) const FRILL_GLOW_MATERIAL: &str = "Spitter frill glow";
