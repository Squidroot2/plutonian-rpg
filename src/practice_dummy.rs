use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

use crate::{
    GameState,
    combat::{CombatSystems, HitReaction, TrainingTarget},
    loading::{GameAssets, PendingScene, scene_ready},
    world::{SessionEntity, SpawnAreaContent, WorldLayout},
};

const REACTION_DURATION: f32 = 0.42;

#[derive(Component, Default)]
pub struct PracticeDummy;

#[derive(Component)]
struct DummyVisual;

#[derive(Component)]
struct DummyFlash;

pub struct PracticeDummyPlugin;

impl Plugin for PracticeDummyPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_dummy)
            .add_systems(crate::world::GroundArea, ground_dummy)
            .add_systems(
                Update,
                react
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn spawn_dummy(
    event: On<SpawnAreaContent>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    layout: Res<WorldLayout>,
) {
    if event.area != crate::world::Area::Surface {
        return;
    }
    let scene = models
        .get(&assets.dummy)
        .expect("the validated practice dummy model must be loaded")
        .scenes[0]
        .clone();
    commands
        .spawn((
            SessionEntity,
            Name::new("Practice dummy"),
            PracticeDummy,
            TrainingTarget,
            HitReaction::new(REACTION_DURATION),
            RigidBody::Static,
            Collider::cuboid(0.72, 1.5, 0.55),
            Transform::from_translation(layout.dummy()),
            Visibility::default(),
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    DummyVisual,
                    PendingScene,
                    WorldAssetRoot(scene),
                    Transform::from_xyz(0.0, -0.75, 0.0),
                ))
                .observe(scene_ready);
            parent.spawn((
                DummyFlash,
                PointLight {
                    color: Color::srgb(1.0, 0.42, 0.1),
                    intensity: 0.0,
                    range: 4.0,
                    ..default()
                },
                Visibility::Hidden,
                Transform::from_xyz(0.0, 0.25, -0.55),
            ));
        });
}

fn ground_dummy(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    mut dummies: Query<(Entity, &crate::world::AreaMember, &mut Transform), With<PracticeDummy>>,
) {
    for (entity, owner, mut transform) in &mut dummies {
        if !scope.owns(owner) {
            continue;
        }
        let origin = transform.translation + Vec3::Y;
        let filter = SpatialQueryFilter::from_excluded_entities(
            [entity]
                .into_iter()
                .chain(scope.exclude_other_colliders(colliders.iter())),
        );
        if let Some(hit) = spatial.cast_ray(origin, Dir3::NEG_Y, 15.0, true, &filter) {
            transform.translation.y = origin.y - hit.distance + 0.75;
        }
    }
}

fn react(
    dummies: Query<(&HitReaction, &Children), (With<PracticeDummy>, Changed<HitReaction>)>,
    mut visuals: Query<&mut Transform, With<DummyVisual>>,
    mut lights: Query<(&mut PointLight, &mut Visibility), With<DummyFlash>>,
) {
    for (reaction, children) in &dummies {
        let strength = reaction.strength();
        let phase = 1.0 - strength;
        for child in children.iter() {
            if let Ok(mut transform) = visuals.get_mut(child) {
                transform.rotation = Quat::from_rotation_z(0.24 * (phase * 14.0).sin() * strength);
            }
            if let Ok((mut light, mut visibility)) = lights.get_mut(child) {
                light.intensity = 180_000.0 * strength.powi(3);
                let next_visibility = if light.intensity > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *visibility != next_visibility {
                    *visibility = next_visibility;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn dummy_flash_visibility_follows_the_reaction() {
        let mut world = World::new();
        let mut reaction = HitReaction::new(1.0);
        reaction.remaining = 1.0;
        let dummy = world.spawn((PracticeDummy, reaction)).id();
        let flash = world
            .spawn((
                ChildOf(dummy),
                DummyFlash,
                PointLight {
                    intensity: 0.0,
                    ..default()
                },
                Visibility::Hidden,
                Transform::default(),
            ))
            .id();

        world.run_system_once(react).expect("flash a fresh hit");
        assert_eq!(
            world.get::<Visibility>(flash),
            Some(&Visibility::Inherited),
            "a struck dummy's flash must be visible"
        );
        assert!(
            world
                .get::<PointLight>(flash)
                .expect("dummy flash")
                .intensity
                > 0.0,
            "a struck dummy's flash must be lit"
        );

        world
            .get_mut::<HitReaction>(dummy)
            .expect("hit reaction")
            .remaining = 0.0;
        world
            .run_system_once(react)
            .expect("settle a spent reaction");
        assert_eq!(
            world.get::<Visibility>(flash),
            Some(&Visibility::Hidden),
            "a settled dummy's flash must be hidden"
        );
        assert_eq!(
            world
                .get::<PointLight>(flash)
                .expect("dummy flash")
                .intensity,
            0.0,
            "a settled dummy's flash must be dark"
        );
    }
}
