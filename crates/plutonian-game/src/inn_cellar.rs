//! Authored layout contract and residency wiring for the Crossing Inn cellar
//! interior (`inn_cellar.glb`).
//!
//! All `*_LOCAL` coordinates are in Area-local metres resolved through the
//! `inn_cellar` Area origin in the Area catalog.
//! Permanent infestation placements live in `data/world/catalog.placement.ron`;
//! the inn hunt's defeat requirements name them in `data/quests/frontier.quest.ron`.

use crate::{
    content::{AreaId, Areas, world_point},
    dungeon::DungeonTarget,
    loading::GameAssets,
    world::SpawnAreaContent,
};
use bevy::prelude::*;

/// Visual scene for the Crossing Inn cellar interior.
pub const INN_CELLAR_MODEL: &str = "models/inn_cellar.glb";
/// Simplified static collision companion paired with [`INN_CELLAR_MODEL`].
pub const INN_CELLAR_COLLISION_MODEL: &str = "models/inn_cellar_collision.glb";

/// Upper hatch vestibule floor height (Area-local metres).
pub const UPPER_FLOOR_Y_LOCAL: f32 = 0.0;

/// Lower cellar vault floor height below the descent ramp (Area-local metres).
pub const LOWER_FLOOR_Y_LOCAL: f32 = -1.2;

/// Safe player landing position at the north rim of the overhead hatch shaft, facing north (`-Z`)
/// down the ramp. Downward ground probes targeting this landing must start below the `y = 3.8`
/// vestibule ceiling.
pub const HATCH_LANDING_LOCAL: Vec3 = Vec3::new(0.0, UPPER_FLOOR_Y_LOCAL, 1.0);

/// Return-prompt anchor directly beneath the overhead cellar hatch shaft (Area-local metres).
pub const HATCH_EXIT_LOCAL: Vec3 = Vec3::new(0.0, UPPER_FLOOR_Y_LOCAL, 2.2);

/// Straight charge-lane anchor for the Charger roach introduction (Area-local metres).
pub const CHARGER_ANCHOR_LOCAL: Vec3 = Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL, -15.0);

/// Cold-storage fin gallery anchor for the Spitter roach introduction (Area-local metres),
/// clear of `Cold fin west-north` (`z = -25.0`) for a full roach collider footprint at any yaw.
#[cfg(any(test, feature = "test-support"))]
pub const SPITTER_ANCHOR_LOCAL: Vec3 = Vec3::new(-2.0, LOWER_FLOOR_Y_LOCAL, -26.4);

/// Center of the final mixed-fight infestation vault (Area-local metres).
pub const MIXED_FIGHT_CENTER_LOCAL: Vec3 = Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL, -31.5);

/// West flank Charger anchor in the infestation vault (Area-local metres).
#[cfg(any(test, feature = "test-support"))]
pub const MIXED_CHARGER_ANCHOR_LOCAL: Vec3 = Vec3::new(-4.5, LOWER_FLOOR_Y_LOCAL, -33.5);

/// East flank Spitter anchor in the infestation vault (Area-local metres).
#[cfg(any(test, feature = "test-support"))]
pub const MIXED_SPITTER_ANCHOR_LOCAL: Vec3 = Vec3::new(4.5, LOWER_FLOOR_Y_LOCAL, -34.0);

/// Center-north ordinary roach anchor in the infestation vault (Area-local metres).
#[cfg(any(test, feature = "test-support"))]
pub const MIXED_ROACH_ANCHOR_LOCAL: Vec3 = Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL, -33.5);

/// Spawn the surface cellar hatch target inside the inn's east storeroom.
pub(crate) fn spawn_surface_entrance(commands: &mut Commands) {
    commands.spawn((
        crate::world::SessionEntity,
        DungeonTarget::InnCellarEntrance,
        Name::new("Inn cellar hatch"),
        Transform::from_translation(crate::crossing::INN_CELLAR_HATCH),
    ));
}

pub struct InnCellarPlugin;

impl Plugin for InnCellarPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_interior);
    }
}

fn spawn_interior(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    areas: Res<Areas>,
    mut commands: Commands,
) {
    if event.area != crate::world::AreaId::InnCellar {
        return;
    }
    if assets
        .area_scenes(crate::world::AreaId::InnCellar)
        .is_none()
    {
        return;
    }
    commands.spawn((
        crate::world::SessionEntity,
        crate::dungeon::PortalMouth::new(
            crate::dungeon::ShippedMouth::INN_CELLAR_EXIT,
            crate::dialogue::NoticeId::InnCellarHatchObstructed,
            "Climb to the storeroom",
        ),
        Name::new("Inn cellar return hatch"),
        Transform::from_translation(world_point(&areas, AreaId::InnCellar, HATCH_EXIT_LOCAL)),
    ));
}
