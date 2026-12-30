use crate::{
    content::{EnemyDefinition, enemy_body},
    enemy::{
        self, EnemyClip, EnemyModel,
        ranged::{ChargeLight, RangedAttack, SpitSource},
    },
    loading::EnemyVisuals,
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::prelude::*;

pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/hushcap.glb",
    clips: [
        EnemyClip::new("HushcapIdle", 2.0),
        EnemyClip::new("HushcapSpit", 2.1),
        EnemyClip::new("HushcapDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: None,
    extra_clips: &[],
};
const CHARGE_LUMENS: f32 = 2_600.0;
const CHARGE_RANGE_M: f32 = 2.4;

#[derive(Component)]
pub struct Hushcap;

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: AreaId,
    class: enemy::EncounterClass,
) -> Entity {
    let stalk = (
        Vec3::Y * 0.53,
        Quat::IDENTITY,
        Collider::cylinder(0.42, 1.04),
    );
    let cap = (
        Vec3::Y * 1.27,
        Quat::IDENTITY,
        Collider::cylinder(0.75, 0.48),
    );
    let spit = definition.spit();
    let enemy = enemy::spawn_enemy(
        commands,
        Hushcap,
        visuals.get(&MODEL),
        home,
        area,
        class,
        enemy_body(definition),
        (
            RangedAttack::new(area, spit),
            SpitSource,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::compound(vec![stalk, cap]),
        ),
    );
    commands.entity(enemy).with_children(|root| {
        root.spawn((
            ChargeLight {
                peak_lumens: CHARGE_LUMENS,
            },
            PointLight {
                color: Color::srgb(0.29, 1.0, 0.69),
                intensity: 0.0,
                range: CHARGE_RANGE_M,
                ..default()
            },
            Visibility::Hidden,
            Transform::from_translation(spit.muzzle.into()),
        ));
    });
    enemy
}
