use super::{EnemyClip, EnemyModel};
use glam::Vec3;

/// Sawjaw model and runtime animation contract for #658, #659, and #660:
/// - **Root & ceiling foot anchor (Bevy Y-up, `+Z` forward):** model origin `(0, 0, 0)` sits at
///   the flying thorax center. In `SawjawRoost`, the hooked hind claws grip at
///   `Y = +0.74 m` (`ROOST_FOOT_ANCHOR_OFFSET`), with folded wings staying at `Y <= 0.75 m` so
///   nothing penetrates the ceiling. Place a roosting entity root at
///   `ceiling_hold - ROOST_FOOT_ANCHOR_OFFSET`. Hanging envelope relative to root: `0.80 m` wide
///   (`±0.40 m` X), `0.90 m` deep, hanging down to `Y = -0.78 m` (`~1.52 m` total drop below the
///   ceiling hold).
/// - **Wing clearance & flight envelope:** `~2.72 m` wingspan (`-1.41..+1.31 m` X), `~1.60 m`
///   fore-aft length including serrated mandibles and tucked feet, and `-0.30..+0.69 m` Y across
///   the wingbeat. Reserve at least `1.50 m` horizontal clearance from walls and `1.10 m` vertical
///   band in flight chambers (#659).
/// - **Torso collider (#658):** horizontal torso capsule (`radius =` `TORSO_RADIUS_M`,
///   `length =` `TORSO_LENGTH_M`, aligned along `+Z`) at the origin, plus symmetric inner
///   wing-shoulder spheres at `(±0.38, 0.04, 0.0)` with `radius = 0.24 m`.
/// - **Clips (authored at 60 fps; world translation owned by gameplay #658):**
///   - `SawjawRoost` (`1.600 s`): seamless upside-down hanging idle loop.
///   - `SawjawRelease` (`0.600 s`): one-shot unhook and wing unfold from `SawjawRoost` frame 0
///     into `SawjawFlight` frame 0; gameplay owns the vertical descent to flight altitude.
///   - `SawjawFlight` (`0.800 s`): seamless bat-like looping flight.
///   - `SawjawAttack` (`1.400 s`): wide mandible-opening windup `0.000–0.550 s`, forward swooping
///     bite with jaw-snap contact peaking at `0.700 s` (held to `0.750 s`), and punishable recovery
///     hover `0.750–1.400 s`.
///   - `SawjawDeath` (`0.900 s`): in-place collapse around origin; gameplay owns the ground-probed
///     vertical drop to `CORPSE_GROUND_OFFSET` above walkable floor (final frame lowest body
///     vertex `-0.350 m`, wings `-0.139 m`, so the corpse settles cleanly with no clipping).
pub const MODEL: EnemyModel = EnemyModel {
    path: "models/sawjaw.glb",
    clips: [
        EnemyClip::new("SawjawRoost", 1.6),
        EnemyClip::new("SawjawAttack", 1.4),
        EnemyClip::new("SawjawDeath", 0.9),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("SawjawFlight", 0.8)),
    extra_clips: &[EnemyClip::new(RELEASE_CLIP, RELEASE_DURATION_S)],
};

pub const RELEASE_CLIP: &str = "SawjawRelease";
pub const RELEASE_DURATION_S: f32 = 0.6;
