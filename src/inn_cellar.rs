//! Authored layout contract for the Crossing Inn cellar interior (`inn_cellar.glb`).
//!
//! All `*_LOCAL` coordinates are in Bevy-local meters relative to [`ORIGIN`].
//! Area residency and hatch transfer wiring follow in #672; encounter spawning follows in #673.

use bevy::prelude::Vec3;

/// Visual scene for the Crossing Inn cellar interior.
pub(crate) const INN_CELLAR_MODEL: &str = "models/inn_cellar.glb";
/// Simplified static collision companion paired with [`INN_CELLAR_MODEL`].
#[allow(
    dead_code,
    reason = "referenced by plutonian-assets and reserved for Area wiring in #672"
)]
pub(crate) const INN_CELLAR_COLLISION_MODEL: &str = "models/inn_cellar_collision.glb";

/// World-space origin of the Crossing Inn cellar, positioned so `ORIGIN + HATCH_EXIT_LOCAL`
/// (`(-92.5, -10.0, 512.2)`) sits directly beneath `INN_CELLAR_HATCH` while staying well
/// inside `WorldLayout::Campaign` recovery bounds and below the Surface floor.
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #672"
)]
pub(crate) const ORIGIN: Vec3 = Vec3::new(-92.5, -10.0, 510.0);

/// Upper hatch vestibule floor height (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #672"
)]
pub(crate) const UPPER_FLOOR_Y_LOCAL: f32 = 0.0;

/// Lower cellar vault floor height below the descent ramp (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #672"
)]
pub(crate) const LOWER_FLOOR_Y_LOCAL: f32 = -1.2;

/// Safe player landing position at the north rim of the overhead hatch shaft, facing north (`-Z`)
/// down the ramp. Downward ground probes targeting this landing must start below the `y = 3.8`
/// vestibule ceiling.
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #672"
)]
pub(crate) const HATCH_LANDING_LOCAL: Vec3 = Vec3::new(0.0, UPPER_FLOOR_Y_LOCAL, 1.0);

/// Return-prompt anchor directly beneath the overhead cellar hatch shaft (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #672"
)]
pub(crate) const HATCH_EXIT_LOCAL: Vec3 = Vec3::new(0.0, UPPER_FLOOR_Y_LOCAL, 2.2);

/// Straight charge-lane anchor for the Charger roach introduction (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #673"
)]
pub(crate) const CHARGER_ANCHOR_LOCAL: Vec3 = Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL, -15.0);

/// Cold-storage fin gallery anchor for the Spitter roach introduction (local to [`ORIGIN`]),
/// clear of `Cold fin west-north` (`z = -25.0`) for a full roach collider footprint at any yaw.
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #673"
)]
pub(crate) const SPITTER_ANCHOR_LOCAL: Vec3 = Vec3::new(-2.0, LOWER_FLOOR_Y_LOCAL, -26.4);

/// Center of the final mixed-fight infestation vault (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #673"
)]
pub(crate) const MIXED_FIGHT_CENTER_LOCAL: Vec3 = Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL, -31.5);

/// West flank Charger anchor in the infestation vault (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #673"
)]
pub(crate) const MIXED_CHARGER_ANCHOR_LOCAL: Vec3 = Vec3::new(-4.5, LOWER_FLOOR_Y_LOCAL, -33.5);

/// East flank Spitter anchor in the infestation vault (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #673"
)]
pub(crate) const MIXED_SPITTER_ANCHOR_LOCAL: Vec3 = Vec3::new(4.5, LOWER_FLOOR_Y_LOCAL, -34.0);

/// Center-north ordinary roach anchor in the infestation vault (local to [`ORIGIN`]).
#[allow(
    dead_code,
    reason = "verified by inn cellar geometry probes and reserved for #673"
)]
pub(crate) const MIXED_ROACH_ANCHOR_LOCAL: Vec3 = Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL, -33.5);
