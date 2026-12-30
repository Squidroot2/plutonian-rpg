use crate::{
    content::{EnemyDefinition, enemy_melee},
    enemy::{self, EnemyClip, EnemyModel},
    loading::EnemyVisuals,
    navigation::AgentSize,
    world::AreaId,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;

pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/centiworm.glb",
    clips: [
        EnemyClip::new("CentiwormIdle", 1.6),
        EnemyClip::new("CentiwormAttack", 1.0),
        EnemyClip::new("CentiwormDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("CentiwormSkitter", 0.5)),
    extra_clips: &[],
};
pub const GROUND_OFFSET: f32 = 0.42;
const WINDUP_EMISSIVE_BOOST: f32 = 1.5;

#[derive(Component)]
#[require(crate::worm::WarmThroat)]
pub struct Centiworm;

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
        Centiworm,
        visuals.get(&MODEL),
        home,
        area,
        class,
        enemy_melee(definition, GROUND_OFFSET),
        collider(),
    );
    commands.entity(entity).insert((
        crate::worm::WindupThroatFlare::new(WINDUP_EMISSIVE_BOOST),
        enemy::ReturnPath::new(AgentSize::Large, area),
    ));
    entity
}

pub fn collider() -> Collider {
    Collider::compound(vec![
        (
            Vec3::new(0.0, 0.0, 0.45),
            Quat::IDENTITY,
            Collider::sphere(0.36),
        ),
        (
            Vec3::new(0.0, -0.02, -0.05),
            Quat::IDENTITY,
            Collider::sphere(0.35),
        ),
        (
            Vec3::new(0.0, -0.04, -0.52),
            Quat::IDENTITY,
            Collider::sphere(0.30),
        ),
    ])
}
