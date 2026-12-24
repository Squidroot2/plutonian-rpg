use super::{
    fail,
    recipe::{ACTOR_ORIGIN, Mount},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use plutonian_rpg::runtime::{inventory::PICKUP_GROUND_CLEARANCE_M, terrain::walkable_height};

// Open ice in the Nivalis courtyard, below this probe and above the lower terrain.
const FLOOR_PROBE: Vec3 = Vec3::new(ACTOR_ORIGIN.x, 1.0, ACTOR_ORIGIN.z);
const FLOOR_PROBE_RANGE_M: f32 = 3.0;

#[derive(Component)]
pub(super) struct PendingGround {
    clearance_m: f32,
}

#[derive(Component)]
struct PreviewFloor;

/// Stage a shared floor anchor for a pickup or creature and its dedicated camera.
pub(super) fn stage(app: &mut App, mount: &Mount) -> Option<Entity> {
    let clearance_m = match mount {
        Mount::Ground => PICKUP_GROUND_CLEARANCE_M,
        Mount::Creature => 0.0,
        _ => return None,
    };
    app.add_plugins(PhysicsPlugins::default())
        .add_systems(FixedPostUpdate, place_on_floor.in_set(PhysicsSystems::Last));
    Some(
        app.world_mut()
            .spawn((
                PendingGround { clearance_m },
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
    mut pending: Query<(Entity, &PendingGround, &mut Transform)>,
    spatial: SpatialQuery,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    // The constructor removes itself after building the mesh colliders.
    // Run after the physics step so those colliders are in the query pipeline.
    if floor.is_empty() {
        return;
    }
    let Ok((entity, pending, mut transform)) = pending.single_mut() else {
        return;
    };
    let Some(height) = walkable_height(
        &spatial,
        &SpatialQueryFilter::default(),
        FLOOR_PROBE,
        FLOOR_PROBE_RANGE_M,
        pending.clearance_m,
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
