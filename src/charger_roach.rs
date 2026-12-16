use crate::enemy::{EnemyClip, EnemyModel};
use bevy::math::Vec3;

/// Bellows Charger roach model and runtime animation contract for #669 and #673:
/// - **Root & grounding (Bevy Y-up, `+Z` forward):** model origin `(0, 0, 0)` sits
///   [`GROUND_OFFSET`] (`0.34 m`) above the walkable floor, where all six claw tips rest solidly
///   at `Y = -0.34 m` across idle, brace, recovery, and stance frames.
/// - **Visual envelope:** `~1.92 m` neutral leg span (`±0.96 m` X, widening to `±1.08 m` when
///   braced), `~1.67 m` fore-aft length (`-0.88..+0.79 m` Z), and `~0.74 m` shell height off the
///   floor at rest (dropping to `~0.58 m` during the compressed low-silhouette rush).
/// - **Collider (#669):** compound cuboid sized [`COLLIDER_SIZE`] (`1.20 × 1.05 × 1.45 m`, X/Y/Z)
///   extending upward from the floor at `Y = COLLIDER_SIZE.y / 2.0 - GROUND_OFFSET + 0.01`,
///   matching the ordinary roach convention while clearing the `5.6 m` cellar charge lane and
///   `2.56 m` gallery weave gaps.
/// - **Clips (authored at 60 fps; world rush translation owned by gameplay #669):**
///   - `ChargerIdle` (`2.000 s`): seamless breathing loop with subtle bellows plate heave and
///     planted feet.
///   - `ChargerCrawl` (`0.600 s`): seamless alternating tripod scuttle matching the Relay roach
///     cadence.
///   - `ChargerCharge` (`1.200 s`): one-shot bellows brace and committed rush:
///     - `0.000–0.600 s`: legs splay wide, body drops low, and all three overlapping armour plates
///       compress tightly together with a late pre-launch tremor.
///     - `0.600–1.200 s` ([`RUSH_LAUNCH_SECONDS`]): committed low-silhouette rush maintaining
///       tight plate compression through the rapid horizontal sprint; front contact point sits at
///       [`CONTACT_OFFSET`] (`(0.0, -0.12, 0.76)` in local Bevy coordinates).
///   - `ChargerRecovery` (`1.000 s`, [`RECOVERY_CLIP`]): starts from the exact low compressed
///     rush pose (allowing seamless transition either at rush end or on early wall impact), brakes,
///     separates the three plates wide to expose the dark bellows gaps (`0.180–0.650 s`), and
///     settles cleanly back into `ChargerIdle` / `ChargerCrawl` frame 0.
///   - `ChargerDeath` (`0.800 s`): roach-family belly-up roll with the three plates separating
///     slightly and six dark legs curling upward; final resting shell clears the floor at
///     `Y = -0.32 m` (`>= -GROUND_OFFSET`).
pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/charger_roach.glb",
    clips: [
        EnemyClip::new("ChargerIdle", 2.0),
        EnemyClip::new("ChargerCharge", 1.2),
        EnemyClip::new("ChargerDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("ChargerCrawl", 0.6)),
    extra_clips: &[EnemyClip::new(RECOVERY_CLIP, RECOVERY_DURATION_S)],
};

pub(crate) const RECOVERY_CLIP: &str = "ChargerRecovery";
pub(crate) const RECOVERY_DURATION_S: f32 = 1.0;

#[expect(
    dead_code,
    reason = "consumed by Charger grounding and collider setup in #669"
)]
pub(crate) const GROUND_OFFSET: f32 = 0.34;

#[expect(dead_code, reason = "consumed by Charger rush launch timing in #669")]
pub(crate) const RUSH_LAUNCH_SECONDS: f32 = 0.6;

#[expect(
    dead_code,
    reason = "consumed by Charger rush impact detection in #669"
)]
pub(crate) const CONTACT_OFFSET: Vec3 = Vec3::new(0.0, -0.12, 0.76);

#[expect(dead_code, reason = "consumed by Charger collider setup in #669")]
pub(crate) const COLLIDER_SIZE: Vec3 = Vec3::new(1.20, 1.05, 1.45);
