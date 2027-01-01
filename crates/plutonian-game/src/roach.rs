use crate::{
    content::{EnemyDefinition, enemy_melee},
    enemy,
    loading::EnemyVisuals,
    navigation::AgentSize,
    world::AreaId,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;

pub(crate) use plutonian_asset_contracts::enemy::roach::MODEL;

pub const GROUND_OFFSET: f32 = 0.32;
#[derive(Component)]
pub struct Roach;

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: AreaId,
    class: enemy::EncounterClass,
) -> Entity {
    let entity = enemy::spawn_ground_melee(
        commands,
        Roach,
        visuals.get(&MODEL),
        home,
        area,
        class,
        enemy_melee(definition, GROUND_OFFSET),
        collider(),
    );
    commands
        .entity(entity)
        .insert(enemy::ReturnPath::new(AgentSize::Large, area));
    entity
}

pub fn collider() -> Collider {
    let height = 1.10;
    // Extend the collider upward from the floor at the roach's existing model height.
    Collider::compound(vec![(
        Vec3::Y * (height / 2.0 - GROUND_OFFSET + 0.01),
        Quat::IDENTITY,
        Collider::cuboid(1.0, height, 1.2),
    )])
}
