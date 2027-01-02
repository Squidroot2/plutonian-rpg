use super::{fail, recipe::ACTOR_ORIGIN};
use avian3d::prelude::*;
use bevy::prelude::*;
use plutonian_rpg::runtime::terrain::walkable_height;

// Open ice in the Nivalis courtyard, below this probe and above the lower terrain.
const FLOOR_PROBE: Vec3 = Vec3::new(ACTOR_ORIGIN.x, 1.0, ACTOR_ORIGIN.z);
const FLOOR_PROBE_RANGE_M: f32 = 3.0;

#[derive(Component)]
pub(super) struct PendingGround;

#[derive(Component)]
struct PreviewFloor;

/// Stage a shared floor anchor at the raw walkable surface for `Ground` and `Creature` shots.
pub(super) fn stage(app: &mut App, needs_floor: bool) -> Option<Entity> {
    if !needs_floor {
        return None;
    }
    app.add_plugins(PhysicsPlugins::default())
        .add_systems(FixedPostUpdate, place_on_floor.in_set(PhysicsSystems::Last));
    Some(
        app.world_mut()
            .spawn((
                PendingGround,
                Transform::from_translation(FLOOR_PROBE),
                Visibility::default(),
            ))
            .id(),
    )
}

pub(super) fn mark_floor(commands: &mut Commands, entity: Entity) {
    commands.entity(entity).insert((
        PreviewFloor,
        RigidBody::Static,
        Visibility::Hidden,
        ColliderConstructorHierarchy::new(ColliderConstructor::TrimeshFromMesh),
    ));
}

fn place_on_floor(
    floor: Query<(), (With<PreviewFloor>, Without<ColliderConstructorHierarchy>)>,
    mut pending: Query<(Entity, &mut Transform), With<PendingGround>>,
    spatial: SpatialQuery,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    // The constructor removes itself after building the mesh colliders.
    // Run after the physics step so those colliders are in the query pipeline.
    if floor.is_empty() {
        return;
    }
    let Ok((entity, mut transform)) = pending.single_mut() else {
        return;
    };
    let Some(height) = walkable_height(
        &spatial,
        &SpatialQueryFilter::default(),
        FLOOR_PROBE,
        FLOOR_PROBE_RANGE_M,
        0.0,
    ) else {
        fail(
            &mut exit,
            "No walkable Outpost floor under the preview subject",
        );
        return;
    };
    transform.translation.y = height;
    commands.entity(entity).remove::<PendingGround>();
}
