//! Authored layout contract and residency wiring for the Crossing Inn cellar
//! interior (`inn_cellar.glb`).
//!
//! All `*_LOCAL` coordinates are in Bevy-local meters relative to [`ORIGIN`].
//! Encounter spawning follows in #673.

use crate::{
    dialogue::{DialogueRegistry, NoticeId},
    dungeon::DungeonTarget,
    loading::{GameAssets, spawn_static_scenes},
    world::SpawnAreaContent,
};
use bevy::{gltf::Gltf, prelude::*};

/// Visual scene for the Crossing Inn cellar interior.
pub(crate) const INN_CELLAR_MODEL: &str = "models/inn_cellar.glb";
/// Simplified static collision companion paired with [`INN_CELLAR_MODEL`].
pub(crate) const INN_CELLAR_COLLISION_MODEL: &str = "models/inn_cellar_collision.glb";

/// World-space origin of the Crossing Inn cellar, positioned so `ORIGIN + HATCH_EXIT_LOCAL`
/// (`(-92.5, -10.0, 512.2)`) sits directly beneath `INN_CELLAR_HATCH` while staying well
/// inside `WorldLayout::Campaign` recovery bounds and below the Surface floor.
pub(crate) const ORIGIN: Vec3 = Vec3::new(-92.5, -10.0, 510.0);

/// Upper hatch vestibule floor height (local to [`ORIGIN`]).
pub(crate) const UPPER_FLOOR_Y_LOCAL: f32 = 0.0;

/// Lower cellar vault floor height below the descent ramp (local to [`ORIGIN`]).
pub(crate) const LOWER_FLOOR_Y_LOCAL: f32 = -1.2;

/// Safe player landing position at the north rim of the overhead hatch shaft, facing north (`-Z`)
/// down the ramp. Downward ground probes targeting this landing must start below the `y = 3.8`
/// vestibule ceiling.
pub(crate) const HATCH_LANDING_LOCAL: Vec3 = Vec3::new(0.0, UPPER_FLOOR_Y_LOCAL, 1.0);

/// Return-prompt anchor directly beneath the overhead cellar hatch shaft (local to [`ORIGIN`]).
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

const INTERIOR_LANDING_PROBE_HEIGHT_M: f32 = 2.4;
const SURFACE_RETURN_PROBE_HEIGHT_M: f32 = 2.6;

// Match the inn cellar notice IDs in data/dialogue/catalog.dialogue.ron.
pub(crate) const LOCKED_HATCH: NoticeId = NoticeId("inn_cellar.locked_hatch");
pub(crate) const HATCH_OBSTRUCTED: NoticeId = NoticeId("inn_cellar.hatch_obstructed");
pub(crate) const INN_CELLAR_NOTICES: &[NoticeId] = &[LOCKED_HATCH, HATCH_OBSTRUCTED];

/// Probe origin above the cellar hatch landing floor, below the vestibule ceiling.
pub(crate) fn interior_landing_probe() -> Vec3 {
    ORIGIN + HATCH_LANDING_LOCAL + Vec3::Y * INTERIOR_LANDING_PROBE_HEIGHT_M
}

/// Probe origin above the safe storeroom return landing north of the hatch,
/// below the storeroom ceiling.
pub(crate) fn surface_return_probe() -> Vec3 {
    crate::crossing::INN_CELLAR_HATCH_RETURN + Vec3::Y * SURFACE_RETURN_PROBE_HEIGHT_M
}

/// Spawn the surface cellar hatch target inside the inn's east storeroom.
pub(crate) fn spawn_surface_entrance(commands: &mut Commands) {
    commands.spawn((
        crate::world::SessionEntity,
        DungeonTarget::InnCellarEntrance,
        Name::new("Inn cellar hatch"),
        Transform::from_translation(crate::crossing::INN_CELLAR_HATCH),
    ));
}

pub(crate) struct InnCellarPlugin;

impl Plugin for InnCellarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DialogueRegistry>()
            .world_mut()
            .resource_mut::<DialogueRegistry>()
            .require_notices(INN_CELLAR_NOTICES);
        app.add_observer(spawn_interior);
    }
}

fn spawn_interior(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    mut commands: Commands,
) {
    if event.area != crate::world::Area::InnCellar {
        return;
    }
    let Some(scenes) = &assets.inn_cellar else {
        return;
    };
    spawn_static_scenes(
        &mut commands,
        &models,
        scenes,
        ("Inn cellar visuals", "Inn cellar collision"),
        ORIGIN,
    );
    commands.spawn((
        crate::world::SessionEntity,
        DungeonTarget::InnCellarExit,
        Name::new("Inn cellar return hatch"),
        Transform::from_translation(ORIGIN + HATCH_EXIT_LOCAL),
    ));
    spawn_interior_lights(&mut commands);
}

fn spawn_interior_lights(commands: &mut Commands) {
    let shaft = Color::srgb(1.0, 0.57, 0.28);
    let cold = Color::srgb(0.36, 0.64, 0.94);
    let deep = Color::srgb(0.30, 0.54, 0.84);
    for (offset, color, intensity, range) in [
        // Hatch shaft spill over the landing and return anchor.
        (Vec3::new(0.0, 3.2, 1.8), shaft, 52_000.0, 11.0),
        // Vestibule and descent ramp.
        (Vec3::new(0.0, 3.0, -3.0), shaft, 44_000.0, 11.0),
        (Vec3::new(0.0, 1.8, -11.0), cold, 48_000.0, 13.0),
        // Cold-storage fin gallery.
        (Vec3::new(0.0, 1.6, -22.0), deep, 52_000.0, 14.0),
        // Infestation vault.
        (Vec3::new(0.0, 2.0, -32.0), shaft, 64_000.0, 16.0),
    ] {
        commands.spawn((
            crate::world::SessionEntity,
            PointLight {
                color,
                intensity,
                range,
                radius: 0.45,
                ..default()
            },
            Transform::from_translation(ORIGIN + offset),
        ));
    }
}
