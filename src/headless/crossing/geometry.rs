use super::{HOMES, place_player, step_until};
use crate::{
    camera::Orbit,
    content::NpcId,
    crossing::GATE_CENTER,
    headless::queue_key,
    player::{PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    route_probe::{check_route, segment_samples},
    terrain::{MAX_GROUND_STEP, walkable_height},
    world::perimeter::assert_blocked,
};
use avian3d::prelude::*;
use bevy::{input::ButtonState, prelude::*};

const FLATS_FLOOR: f32 = -1.46;
const FLATS_ROUTE: [(f32, f32); 16] = [
    (-30.0, 20.0),
    (-30.0, 43.0),
    (-34.5, 49.0),
    (-42.0, 55.0),
    (-53.0, 59.0),
    (-61.0, 63.0),
    (-75.0, 67.0),
    (-89.0, 73.0),
    (-103.0, 78.0),
    (-107.5, 89.0),
    (-99.0, 97.0),
    (-82.0, 96.0),
    (-76.5, 94.0),
    (-65.0, 88.0),
    (-62.0, 72.0),
    (-61.0, 63.0),
];

pub(super) fn gate_obstruction(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
) -> Option<Entity> {
    let (player, capsule) = *player;
    spatial
        .cast_shape(
            capsule,
            Vec3::new(GATE_CENTER.x, -0.27, 22.0),
            Quat::IDENTITY,
            Dir3::Z,
            &ShapeCastConfig::from_max_distance(8.0),
            &SpatialQueryFilter::from_excluded_entities([player]),
        )
        .map(|hit| hit.entity)
}

pub(super) fn check_flats_route_and_lookout(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
) {
    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    check_route(&spatial, &filter, capsule, &FLATS_ROUTE, FLATS_FLOOR, 0.24);

    let probe = Vec3::new(-117.0, 12.0, 70.0);
    let y = walkable_height(&spatial, &filter, probe, 3.0, PLAYER_GROUND_OFFSET)
        .expect("the lookout has solid footing");
    let eye = probe.with_y(y) + Vec3::Y * 0.65;
    let delta = Vec3::new(-72.0, 65.0, -100.0) - eye;
    let dir = Dir3::new(delta).expect("Charon is across the valley");
    assert!(
        spatial
            .cast_ray(eye, dir, delta.length(), true, &filter)
            .is_none(),
        "the notch in the rim must leave Charon visible from the lookout"
    );
}

pub(super) fn walk_flats_loop(app: &mut App) {
    let [(x, z), waypoints @ ..] = FLATS_ROUTE;
    place_player(app, Vec3::new(x, 0.2, z));
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Pressed);
    for waypoint in waypoints {
        sprint_to_waypoint(app, Vec2::from(waypoint));
    }
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Released);
    step_until(app, 50, |world| world.actor_data::<Player>().grounded);
}

fn sprint_to_waypoint(app: &mut App, goal: Vec2) {
    const WAYPOINT_RADIUS_M: f32 = 0.55;
    const WAYPOINT_BUDGET: usize = 600;
    let mut position = app.world().actor_data::<Transform>().translation;
    for _ in 0..WAYPOINT_BUDGET {
        let delta = goal - position.xz();
        if delta.length() < WAYPOINT_RADIUS_M {
            return;
        }
        app.world_mut().resource_mut::<Orbit>().yaw = (-delta.x).atan2(-delta.y);
        app.update();
        position = app.world().actor_data::<Transform>().translation;
        assert!(
            position.y > FLATS_FLOOR,
            "player fell below the shelf at {position} on the way to {goal}"
        );
    }
    panic!("player stopped at {position} before reaching Flats waypoint {goal}");
}

pub(super) fn check_village_rooms(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
    npcs: Query<(Entity, &NpcId)>,
) {
    let (player, capsule) = *player;
    let residents = npcs
        .iter()
        .filter(|(_, id)| HOMES.iter().any(|(resident, _)| resident == *id))
        .map(|(entity, _)| entity);
    let filter =
        SpatialQueryFilter::from_excluded_entities(std::iter::once(player).chain(residents));
    for (name, outside, inside) in [
        ("Family", (-4.9, -1.0), (-11.3, -1.0)),
        ("Workshop", (-7.85, 8.0), (-14.1, 8.0)),
        ("Orla", (7.9, 10.0), (13.2, 10.0)),
        ("Keeper", (5.5, 13.6), (5.5, 17.9)),
        ("Barracks", (-3.6, -10.15), (-10.3, -10.15)),
    ] {
        let mut previous = None;
        for point in segment_samples(Vec2::from(outside), Vec2::from(inside), 0.20) {
            let probe = Vec3::new(point.x, 0.55, point.y);
            let floor = walkable_height(&spatial, &filter, probe, 2.5, 0.0)
                .unwrap_or_else(|| panic!("{name} has no walkable floor at {point}"));
            if let Some(y) = previous {
                assert!(
                    f32::abs(floor - y) < MAX_GROUND_STEP,
                    "{name} threshold at {point}"
                );
            }
            assert!(
                spatial
                    .shape_intersections(
                        capsule,
                        probe.with_y(floor + PLAYER_GROUND_OFFSET + 0.06),
                        Quat::IDENTITY,
                        &filter,
                    )
                    .is_empty(),
                "{name} doorway or aisle is blocked at {point}"
            );
            previous = Some(floor);
        }
    }
}

pub(super) fn check_rim(
    spatial: SpatialQuery,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    colliders: Query<Entity, With<Collider>>,
    capsule: Single<&Collider, With<Player>>,
) {
    // Sample the authored rim from the east side of the gate around to the west.
    const RIM: [(f32, f32); 15] = [
        (-25.0, 26.8),
        (-25.0, 45.0),
        (-37.5, 54.0),
        (-37.0, 73.0),
        (-43.0, 98.0),
        (-62.0, 112.0),
        (-111.0, 112.0),
        (-126.0, 97.0),
        (-128.0, 57.0),
        (-114.0, 38.0),
        (-77.0, 36.0),
        (-57.0, 45.0),
        (-43.0, 54.0),
        (-35.0, 48.0),
        (-35.0, 26.8),
    ];
    let filter = SpatialQueryFilter::from_excluded_entities(colliders.iter().filter(|entity| {
        !std::iter::once(*entity)
            .chain(parents.iter_ancestors(*entity))
            .any(|ancestor| {
                names
                    .get(ancestor)
                    .is_ok_and(|name| name.as_str() == "Perimeter solid Listening Flats cliffs")
            })
    }));
    for [a, b] in RIM.array_windows::<2>() {
        let (a, b) = (Vec2::from(*a), Vec2::from(*b));
        let edge = b - a;
        let outward = Dir3::new(Vec3::new(edge.y, 0.0, -edge.x)).expect("distinct rim corners");
        for point in segment_samples(a, b, 1.0) {
            for y in [-0.45, 2.1, 7.1] {
                assert_blocked(
                    &spatial,
                    *capsule,
                    &filter,
                    Vec3::new(point.x, y, point.y),
                    outward,
                );
            }
        }
    }
}
