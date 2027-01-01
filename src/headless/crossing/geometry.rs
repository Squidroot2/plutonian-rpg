use super::{FLATS_FLOOR, HOMES};
use crate::sawjaw::sawjaw_bounds;
use crate::{
    content::{ContentId, Locations, NpcId, Placements},
    crossing::gate_center,
    headless::{queue_key, sprint_to_waypoint},
    headless_harness::{
        inn_cellar_hatch_anchor, inn_cellar_return_probe, place_player, step_until,
    },
    player::{PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    route_probe::{check_route, segment_samples},
    save::{CROSSING_INN_BED, EncounterId, checkpoint_origin},
    terrain::{MAX_GROUND_STEP, walkable_height},
    world::perimeter::assert_blocked,
};
use crate::{headless_harness::campaign_site, world::WorldSite};
use avian3d::prelude::*;
use bevy::{input::ButtonState, prelude::*};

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
    areas: Res<crate::content::Areas>,
) -> Option<Entity> {
    let (player, capsule) = *player;
    spatial
        .cast_shape(
            capsule,
            Vec3::new(gate_center(&areas).x, -0.27, 22.0),
            Quat::IDENTITY,
            Dir3::Z,
            &ShapeCastConfig::from_max_distance(8.0),
            &SpatialQueryFilter::from_excluded_entities([player]),
        )
        .map(|hit| hit.entity)
}

pub(super) fn check_flats_route_and_lookout(
    locations: Res<Locations>,
    areas: Res<crate::content::Areas>,
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
    enemies: Query<Entity, With<crate::enemy::Enemy>>,
) {
    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    check_route(&spatial, &filter, capsule, &FLATS_ROUTE, FLATS_FLOOR, 0.24);

    let door = locations
        .locations
        .iter()
        .find(|location| location.id == ContentId::new("inn"))
        .expect("shipped inn")
        .position_world(&areas)
        .expect("inn center");
    let aisle = checkpoint_origin(&crate::content::test_areas(), CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;
    // Cross behind the benches and turn through the guest doorway.
    let inn_route = [
        (door[0], door[2] - 5.0),
        (door[0], 508.5),
        (-116.0, 508.5),
        (-116.0, aisle.z),
        (aisle.x, aisle.z),
    ];
    check_route(
        &spatial,
        &filter,
        capsule,
        &inn_route,
        FLATS_FLOOR,
        MAX_GROUND_STEP,
    );

    check_route(
        &spatial,
        &filter,
        capsule,
        &[(door[0], 508.5), (-102.0, 508.5), (-102.0, 514.0)],
        FLATS_FLOOR,
        MAX_GROUND_STEP,
    );
    let storeroom_filter =
        SpatialQueryFilter::from_excluded_entities(std::iter::once(player).chain(enemies.iter()));
    check_storeroom_routes(&spatial, &storeroom_filter, capsule, &areas);

    let probe = Vec3::new(-117.0, 17.0, 70.0);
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

pub(super) fn walk_flats_road(app: &mut App) {
    let [(x, z), waypoints @ ..] = FLATS_ROUTE;
    place_player(app, Vec3::new(x, 0.2, z));
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Pressed);
    for waypoint in waypoints {
        sprint_to_waypoint(app, Vec2::from(waypoint), 0.55, FLATS_FLOOR);
    }
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Released);
    step_until(app, 50, |world| world.actor_data::<Player>().grounded);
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
    locations: Res<Locations>,
    areas: Res<crate::content::Areas>,
    spatial: SpatialQuery,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    colliders: Query<Entity, With<Collider>>,
    capsule: Single<&Collider, With<Player>>,
) {
    // The map should trace the actual collision wall all the way around the shelf.
    let rim = locations
        .landmarks
        .iter()
        .find(|mark| mark.id == ContentId::new("listening_flats_escarpment"))
        .expect("mapped Listening Flats rim");
    let terrain_filter = |meshes: &[&str]| {
        SpatialQueryFilter::from_excluded_entities(colliders.iter().filter(|entity| {
            !std::iter::once(*entity)
                .chain(parents.iter_ancestors(*entity))
                .any(|ancestor| {
                    names
                        .get(ancestor)
                        .is_ok_and(|name| meshes.contains(&name.as_str()))
                })
        }))
    };
    check_valley_sightlines(
        &spatial,
        &terrain_filter(&["Flats solid Roadside ridge", "Flats solid Overlook spur"]),
    );
    let filter = terrain_filter(&["Perimeter solid Listening Flats cliffs"]);
    let mut previous = None;
    for (index, point) in rim.points_world(&areas).enumerate() {
        let point =
            point.unwrap_or_else(|error| panic!("Listening Flats rim vertex {index}: {error}"));
        if let Some(previous) = previous {
            let (a, b) = (Vec3::from(previous).xz(), Vec3::from(point).xz());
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
        previous = Some(point);
    }
}

fn check_valley_sightlines(spatial: &SpatialQuery, filter: &SpatialQueryFilter) {
    const MAX_VIEW_M: f32 = 20.0;
    // Eye-level views along the old gaps at the rim, between the fins and beside the cliff.
    for (x, z, bearing) in [
        (-57.705, 50.127, 291.0_f32),
        (-66.671, 61.612, 314.0),
        (-105.668, 77.450, 347.0),
    ] {
        let eye = Vec3::new(x, FLATS_FLOOR + PLAYER_GROUND_OFFSET + 0.65, z);
        for angle in [bearing - 10.0, bearing, bearing + 10.0] {
            let forward = Quat::from_rotation_y(-angle.to_radians()) * Dir3::NEG_Z;
            let hit = spatial.cast_ray(eye, forward, MAX_VIEW_M, true, filter);
            assert!(
                hit.is_some(),
                "open valley approach from {eye} facing {angle} degrees"
            );
        }
    }
}

const CAVE_ROUTE: [(f32, f32); 14] = [
    (-53.0, 205.0),
    (-35.0, 200.0),
    (-12.0, 200.0),
    (-6.0, 199.0),
    (0.0, 205.5),
    (7.0, 205.5),
    (15.0, 204.0),
    (38.0, 204.0),
    (44.0, 200.0),
    (50.0, 191.5),
    (57.0, 191.5),
    (63.0, 196.0),
    (75.0, 200.0),
    (87.0, 200.0),
];

#[test]
fn bat_cave_opens_from_the_wagon_track_to_a_roofed_flight_chamber() {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = crate::headless::playing_game();
    app.world_mut()
        .run_system_once(check_bat_cave)
        .expect("the Nivalis Basin collision is ready for cave probes");

    let track = (-53.0, 205.0);
    place_player(
        &mut app,
        Vec3::new(track.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, track.1),
    );
    queue_key(&mut app, KeyCode::KeyW, "w", ButtonState::Pressed);
    // Isolate traversal from combat damage. Turn around the pursuing
    // colony on the open south side instead of running through its bodies.
    app.world_mut()
        .actor_data_mut::<crate::combat::Health>()
        .god_mode = true;
    queue_key(&mut app, KeyCode::ShiftLeft, "", ButtonState::Pressed);
    let turn = [(86.0, 206.0), (73.0, 208.0), (65.0, 202.0)];
    for point in CAVE_ROUTE
        .iter()
        .copied()
        .skip(1)
        .chain(turn)
        .chain(CAVE_ROUTE.iter().rev().copied().skip(2))
    {
        sprint_to_waypoint(&mut app, Vec2::from(point), 0.55, FLATS_FLOOR);
    }
}

fn check_bat_cave(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
    sawjaws: Query<Entity, With<crate::sawjaw::Sawjaw>>,
) {
    let (player, capsule) = *player;
    // The probes measure terrain, so the roosting colony itself is excluded:
    // its bodies legitimately occupy the flight volume and hang below the holds.
    let filter =
        SpatialQueryFilter::from_excluded_entities(std::iter::once(player).chain(sawjaws.iter()));
    check_route(
        &spatial,
        &filter,
        capsule,
        &[(-70.0, 189.0), (-48.0, 210.0), (-39.0, 233.0)],
        FLATS_FLOOR,
        MAX_GROUND_STEP,
    );

    check_route(
        &spatial,
        &filter,
        capsule,
        &CAVE_ROUTE,
        FLATS_FLOOR,
        MAX_GROUND_STEP,
    );
    for [a, b] in CAVE_ROUTE[1..].array_windows::<2>() {
        for point in segment_samples(Vec2::from(*a), Vec2::from(*b), 0.5) {
            let origin = Vec3::new(point.x, 0.0, point.y);
            assert!(
                spatial
                    .cast_ray(origin, Dir3::Y, 16.0, true, &filter)
                    .is_some(),
                "open roof above {origin}"
            );
        }
    }
    // Both doglegs must occlude the next room at eye level.
    for (from, to) in [
        ((-16.0, 200.0), (25.0, 204.0)),
        ((25.0, 204.0), (75.0, 200.0)),
    ] {
        let eye = Vec3::new(from.0, 0.0, from.1);
        let delta = Vec3::new(to.0, 0.0, to.1) - eye;
        assert!(
            spatial
                .cast_ray(
                    eye,
                    Dir3::new(delta).expect("distinct rooms"),
                    delta.length(),
                    true,
                    &filter
                )
                .is_some()
        );
    }
}

#[test]
fn sawjaw_clips_contact_and_corpse_grounding_in_bat_cave() {
    use crate::{
        combat::{Dead, Health, Hit},
        combat_feedback::DeathAnimation,
        enemy::{CorpseDrop, EnemyAnimations, EnemyPose},
        sawjaw::{
            CORPSE_GROUND_OFFSET, RELEASE_CLIP, ROOST_FOOT_ANCHOR_OFFSET, SawjawFlight, SawjawPhase,
        },
    };

    let mut app = crate::headless::playing_game();
    // Keep the player on the wagon track outside the cave first.
    place_player(
        &mut app,
        Vec3::new(-53.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 205.0),
    );
    let anchor = colony_anchors(app.world())
        .into_iter()
        .find(|(id, _)| id.as_str() == BAT_CAVE_WEST_SAWJAW)
        .map(|(_, anchor)| anchor)
        .expect("the west Sawjaw placement is cataloged");
    let bat = crate::headless_harness::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new(BAT_CAVE_WEST_SAWJAW)),
    );
    step_until(&mut app, 60, |world| {
        world.get::<DeathAnimation>(bat).is_some()
    });

    // Verify hanging roost pose and clip binding while player is on the road.
    let animations = app
        .world()
        .get::<EnemyAnimations>(bat)
        .expect("sawjaw animations")
        .clone();
    assert_eq!(
        app.world().get::<SawjawFlight>(bat).expect("flight").phase,
        SawjawPhase::Roosting
    );
    assert_eq!(
        *app.world().get::<EnemyPose>(bat).expect("pose"),
        EnemyPose::Idle
    );
    assert!(
        app.world()
            .get::<Transform>(bat)
            .expect("transform")
            .translation
            .distance(anchor - ROOST_FOOT_ANCHOR_OFFSET)
            < 0.02
    );
    assert_ne!(
        animations.clip_node(EnemyPose::Extra(RELEASE_CLIP)),
        animations.clip_node(EnemyPose::Idle)
    );

    // Step inside the Bat Cave chamber to wake the bat.
    place_player(
        &mut app,
        Vec3::new(-16.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 199.0),
    );
    step_until(&mut app, 30, |world| {
        matches!(
            world.get::<SawjawFlight>(bat).expect("flight").phase,
            SawjawPhase::Releasing { .. }
        )
    });
    assert_eq!(
        *app.world().get::<EnemyPose>(bat).expect("pose"),
        EnemyPose::Extra(RELEASE_CLIP)
    );

    step_until(&mut app, 80, |world| {
        world.get::<SawjawFlight>(bat).expect("flight").phase == SawjawPhase::Pursuing
    });
    assert_eq!(
        *app.world().get::<EnemyPose>(bat).expect("pose"),
        EnemyPose::Moving
    );

    let health_before = app.world().actor_data::<Health>().current();
    step_until(&mut app, 240, |world| {
        matches!(
            world.get::<SawjawFlight>(bat).expect("flight").phase,
            SawjawPhase::Windup { .. }
        )
    });
    assert_eq!(
        *app.world().get::<EnemyPose>(bat).expect("pose"),
        EnemyPose::Attacking
    );

    step_until(&mut app, 80, |world| {
        matches!(
            world.get::<SawjawFlight>(bat).expect("flight").phase,
            SawjawPhase::Recovery(_)
        )
    });
    assert!(
        app.world().actor_data::<Health>().current() < health_before,
        "in-range player inside Bat Cave must take bite contact"
    );

    // Defeat the airborne Sawjaw and verify it settles onto the Bat Cave floor.
    let player_entity = app
        .world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .expect("player entity");
    app.world_mut().write_message(Hit {
        source: player_entity,
        target: bat,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 100, |world| {
        world.get::<Dead>(bat).is_some() && world.get::<CorpseDrop>(bat).is_none()
    });
    let corpse_y = app
        .world()
        .get::<Transform>(bat)
        .expect("corpse transform")
        .translation
        .y;
    assert!(
        (corpse_y - (FLATS_FLOOR + CORPSE_GROUND_OFFSET)).abs() < 0.05,
        "corpse settled at {corpse_y} instead of {}",
        FLATS_FLOOR + CORPSE_GROUND_OFFSET
    );
}

/// Wingspan from the Sawjaw model contract in `src/sawjaw.rs`:
/// neighboring anchors must sit at least one wingspan apart so a bat can
/// launch beside a folded-wing neighbor without touching it.
const SAWJAW_WINGSPAN_M: f32 = 2.72;
const BAT_CAVE_WEST_SAWJAW: &str = "bat_cave_west_sawjaw";
const BAT_CAVE_CENTER_SAWJAW: &str = "bat_cave_center_sawjaw";
const BAT_CAVE_EAST_SAWJAW: &str = "bat_cave_east_sawjaw";

/// The shipped Nivalis Basin Sawjaw placements as `(id, ceiling foot anchor)`:
/// placement coordinates are anchors, and spawn and renewal convert each
/// anchor to the model root.
fn colony_anchors(world: &World) -> Vec<(ContentId, Vec3)> {
    world
        .resource::<Placements>()
        .encounters()
        .filter(|entry| {
            entry.area == crate::world::AreaId::NivalisBasin && entry.enemy.as_str() == "sawjaw"
        })
        .map(|entry| {
            let home = entry
                .position_world(world.resource::<crate::content::Areas>())
                .expect("authored home");
            (entry.id, Vec3::from_array(home))
        })
        .collect()
}

fn colony_bat(world: &mut World, id: ContentId) -> Vec<Entity> {
    let wanted = EncounterId::Added(id);
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .filter_map(|(entity, found)| (*found == wanted).then_some(entity))
        .collect()
}

/// Every placement must be present exactly once: the named bats roost at
/// their converted roots, full health, while the named dead stay dead.
fn assert_colony_roosting(world: &mut World, dead: &[&str]) {
    use crate::{
        combat::{Dead, Health},
        sawjaw::{ROOST_FOOT_ANCHOR_OFFSET, Sawjaw, SawjawFlight, SawjawPhase},
    };

    let anchors = colony_anchors(world);
    assert!(
        anchors.len() > 1,
        "the Bat Cave must hold a colony, found {} Sawjaw placements",
        anchors.len()
    );
    let mut spawned = 0_usize;
    for (id, anchor) in &anchors {
        let bats = colony_bat(world, *id);
        assert_eq!(bats.len(), 1, "{id} must spawn exactly once");
        spawned += bats.len();
        let bat = bats[0];
        let health = world.get::<Health>(bat).expect("Sawjaw health");
        if dead.contains(&id.as_str()) {
            assert!(
                world.get::<Dead>(bat).is_some(),
                "{id} must stay defeated until Nivalis Basin renewal"
            );
            assert_eq!(health.current(), 0.0, "{id} must stay at zero health");
            continue;
        }
        assert!(
            world.get::<Dead>(bat).is_none(),
            "{id} must be alive in the roosting colony"
        );
        assert!(health.is_full(), "{id} must roost at full health");
        assert_eq!(
            world
                .get::<SawjawFlight>(bat)
                .expect("Sawjaw flight state")
                .phase,
            SawjawPhase::Roosting,
            "{id} must be hanging at its roost"
        );
        let root = world
            .get::<Transform>(bat)
            .expect("Sawjaw transform")
            .translation;
        assert!(
            root.distance(*anchor - ROOST_FOOT_ANCHOR_OFFSET) < 0.05,
            "{id} root {root} must sit at its anchor minus the foot offset"
        );
    }
    assert_eq!(
        spawned,
        anchors.len(),
        "each placement returns exactly once"
    );
    assert_eq!(
        world
            .query_filtered::<Entity, With<Sawjaw>>()
            .iter(world)
            .count(),
        anchors.len(),
        "no duplicate or stray Sawjaws may share the cave"
    );
}

fn only_chamber_awake(world: &mut World, chamber: &str) -> bool {
    use crate::sawjaw::{SawjawFlight, SawjawPhase};

    let placements = world.resource::<Placements>();
    let expected: Vec<_> = placements
        .encounters()
        .filter(|entry| entry.enemy.as_str() == "sawjaw")
        .map(|entry| (entry.id, entry.chamber == Some(ContentId::new(chamber))))
        .collect();
    expected.iter().any(|(_, awake)| *awake)
        && expected.into_iter().all(|(id, awake)| {
            let bats = colony_bat(world, id);
            bats.len() == 1
                && world
                    .get::<SawjawFlight>(bats[0])
                    .is_some_and(|flight| (flight.phase != SawjawPhase::Roosting) == awake)
        })
}

#[test]
fn inner_chambers_wake_separately_and_return_around_cover() {
    for (room, x, z) in [("bat_gallery", 25.0, 204.0), ("deep_roost", 75.0, 200.0)] {
        let mut app = crate::headless::playing_game();
        place_player(
            &mut app,
            Vec3::new(x, FLATS_FLOOR + PLAYER_GROUND_OFFSET, z),
        );
        step_until(&mut app, 120, |world| only_chamber_awake(world, room));
        step_until(&mut app, 360, |world| {
            world
                .query::<&crate::sawjaw::SawjawFlight>()
                .iter(world)
                .any(|flight| matches!(flight.phase, crate::sawjaw::SawjawPhase::Windup { .. }))
        });
        place_player(
            &mut app,
            Vec3::new(-53.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 205.0),
        );
        step_until(&mut app, 900, |world| {
            world
                .query::<&crate::sawjaw::SawjawFlight>()
                .iter(world)
                .all(|flight| flight.phase == crate::sawjaw::SawjawPhase::Roosting)
        });
        assert_colony_roosting(app.world_mut(), &[]);
    }
}

fn check_colony_holds(
    spatial: SpatialQuery,
    placements: Res<Placements>,
    bats: Query<Entity, With<crate::sawjaw::Sawjaw>>,
    areas: Res<crate::content::Areas>,
) {
    use crate::sawjaw::ROOST_FOOT_ANCHOR_OFFSET;

    let anchors: Vec<_> = placements
        .encounters()
        .filter(|entry| {
            entry.area == crate::world::AreaId::NivalisBasin && entry.enemy.as_str() == "sawjaw"
        })
        .map(|entry| {
            let chamber_id = entry
                .chamber
                .expect("shipped Sawjaw placement must name a chamber");
            let chamber = placements
                .sawjaw_chamber(chamber_id)
                .expect("shipped Sawjaw chamber must exist");
            let home = entry.position_world(&areas).expect("authored home");
            (Vec3::from_array(home), chamber)
        })
        .collect();
    assert!(
        anchors.len() > 1,
        "the Bat Cave must hold a colony, found {} Sawjaw placements",
        anchors.len()
    );
    // Check every pair rather than relying on catalog order.
    for (index, (first, _)) in anchors.iter().enumerate() {
        for (second, _) in &anchors[index + 1..] {
            assert!(
                first.distance(*second) > SAWJAW_WINGSPAN_M,
                "anchors {first} and {second} are closer than a wingspan"
            );
        }
    }

    let filter = SpatialQueryFilter::from_excluded_entities(bats.iter());
    for (anchor, chamber) in &anchors {
        let bounds = sawjaw_bounds(chamber, &areas);
        assert!(
            bounds.max_y < anchor.y - 0.69,
            "the flight ceiling must reserve the wingbeat band below hold {anchor}"
        );
        assert!(
            bounds.min_y > FLATS_FLOOR + 0.30,
            "the flight floor must reserve the wingbeat band above the landing floor"
        );
        assert!(
            bounds.chamber.contains(anchor.xz()),
            "anchor {anchor} must lie inside the wake chamber"
        );
        assert!(
            bounds.flight_xz.contains(anchor.xz()),
            "anchor {anchor} must lie inside the flight box so its bat can return"
        );
        // Connect each launch point to a common clear lane through its room.
        // The gallery columns can interrupt the box on either side of that lane.
        let flight_xz = chamber
            .resolve(&areas)
            .expect("shipped bounds resolve")
            .flight_xz;
        let center = Vec2::from_array(flight_xz.min).midpoint(Vec2::from_array(flight_xz.max));
        let height = bounds.max_y - bounds.min_y;
        for (start, end) in [
            (anchor.xz(), Vec2::new(anchor.x, center.y)),
            (Vec2::new(anchor.x, center.y), center),
        ] {
            let size = (end - start).abs() + Vec2::splat(3.0);
            let mid = (start + end) * 0.5;
            let lane = Collider::cuboid(size.x, height + 1.0, size.y);
            let at = Vec3::new(mid.x, bounds.min_y + height * 0.5 + 0.2, mid.y);
            assert!(
                spatial
                    .shape_intersections(&lane, at, Quat::IDENTITY, &filter)
                    .is_empty(),
                "blocked wingbeat lane from {start} to {end}"
            );
        }
        let root = *anchor - ROOST_FOOT_ANCHOR_OFFSET;
        let hold = spatial
            .cast_ray(root, Dir3::Y, 2.5, true, &filter)
            .unwrap_or_else(|| panic!("anchor {anchor} needs a ceiling hold above its root"));
        assert!(
            (hold.distance - ROOST_FOOT_ANCHOR_OFFSET.y).abs() < 0.05 && hold.normal.y < -0.99,
            "anchor {anchor} must grip a level hold one foot offset above its root"
        );
        let probe = anchor.with_y(anchor.y - 1.0);
        let floor = spatial
            .cast_ray(probe, Dir3::NEG_Y, 12.0, true, &filter)
            .unwrap_or_else(|| panic!("anchor {anchor} needs a corpse landing floor below it"));
        assert!(
            (floor.distance - (probe.y - FLATS_FLOOR)).abs() < 0.05 && floor.normal.y > 0.99,
            "anchor {anchor} must land the corpse on the level chamber floor"
        );
    }
}

#[test]
fn bat_cave_mouth_wakes_alone_and_drops_catalog_loot() {
    use crate::{
        GameState,
        combat::{Dead, Health},
        content::{Enemies, EnemyArchetype},
        enemy::CorpseDrop,
        interaction::CorpseLoot,
        quest::QuestJournal,
        sawjaw::{CORPSE_GROUND_OFFSET, SawjawFlight, SawjawPhase},
    };
    use bevy::ecs::system::RunSystemOnce;

    let mut app = crate::headless::playing_game();
    assert_colony_roosting(app.world_mut(), &[]);
    app.world_mut()
        .run_system_once(check_colony_holds)
        .expect("the shipped Bat Cave collision is ready for colony probes");
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    let worm = crate::headless_harness::encounter(app.world_mut(), worm_id);
    let (worm_health, defeats_before) = {
        let world = app.world();
        (
            world.get::<Health>(worm).expect("worm health").current(),
            world
                .resource::<QuestJournal>()
                .defeat_progress(
                    crate::quest::CONTAIN_THE_HUSHCAPS,
                    crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
                )
                .expect("cavern defeat requirement")
                .0,
        )
    };

    place_player(
        &mut app,
        Vec3::new(-53.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 205.0),
    );
    queue_key(&mut app, KeyCode::KeyW, "w", ButtonState::Pressed);
    queue_key(&mut app, KeyCode::ShiftLeft, "", ButtonState::Pressed);
    for point in [(-35.0, 200.0), (-16.0, 200.0)] {
        sprint_to_waypoint(&mut app, Vec2::from(point), 0.55, FLATS_FLOOR);
    }
    step_until(&mut app, 120, |world| only_chamber_awake(world, "bat_cave"));

    let west = crate::headless_harness::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new(BAT_CAVE_WEST_SAWJAW)),
    );
    super::defeat(&mut app, west);
    step_until(&mut app, 200, |world| {
        world.get::<Dead>(west).is_some() && world.get::<CorpseDrop>(west).is_none()
    });
    let corpse_y = app
        .world()
        .get::<Transform>(west)
        .expect("corpse transform")
        .translation
        .y;
    assert!(
        (corpse_y - (FLATS_FLOOR + CORPSE_GROUND_OFFSET)).abs() < 0.05,
        "defeated Sawjaw settled at {corpse_y} instead of the chamber floor"
    );
    let loot_table = app
        .world()
        .resource::<Enemies>()
        .get(EnemyArchetype::Sawjaw.id())
        .expect("shipped sawjaw definition")
        .loot_table()
        .to_vec();
    let stacks = &app
        .world()
        .get::<CorpseLoot>(west)
        .expect("Sawjaw corpse loot")
        .stacks;
    assert_eq!(stacks.len(), loot_table.len());
    for (stack, expected) in stacks.iter().zip(&loot_table) {
        assert_eq!(crate::enemy::LootReward::Item(stack.item), expected.reward);
        assert!(
            (expected.min..=expected.max).contains(&stack.quantity),
            "corpse stack {stack:?} must follow the catalog loot table"
        );
    }

    for point in [(-35.0, 200.0), (-53.0, 205.0)] {
        sprint_to_waypoint(&mut app, Vec2::from(point), 0.55, FLATS_FLOOR);
    }
    queue_key(&mut app, KeyCode::KeyW, "w", ButtonState::Released);
    queue_key(&mut app, KeyCode::ShiftLeft, "", ButtonState::Released);
    step_until(&mut app, 600, |world| {
        colony_anchors(world)
            .iter()
            .filter(|(id, _)| id.as_str() != BAT_CAVE_WEST_SAWJAW)
            .all(|(id, _)| {
                let bats = colony_bat(world, *id);
                bats.len() == 1
                    && world
                        .get::<SawjawFlight>(bats[0])
                        .is_some_and(|flight| flight.phase == SawjawPhase::Roosting)
            })
    });
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing,
        "the player must walk back to the road alive"
    );
    assert_colony_roosting(app.world_mut(), &[BAT_CAVE_WEST_SAWJAW]);

    let world = app.world();
    assert!(
        world.get::<Dead>(worm).is_none(),
        "the cave fight must not touch the trail worm"
    );
    assert_eq!(
        world.get::<Health>(worm).expect("worm health").current(),
        worm_health,
        "the cave fight must not wound unrelated enemies"
    );
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .defeat_progress(
                crate::quest::CONTAIN_THE_HUSHCAPS,
                crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
            )
            .expect("cavern defeat requirement")
            .0,
        defeats_before,
        "a Sawjaw defeat must not credit the cavern Hushcap count"
    );
}

#[test]
fn bat_cave_colony_persists_across_reloads_and_renews_each_roost_once() {
    use super::super::{power_relay, use_portal, wait_for_transfer};
    use crate::{
        GameState,
        combat::{Dead, Health},
        headless_harness::save_at_checkpoint_bed,
        player::Player,
        save::RESPAWN_DAYS,
        world::AreaId,
    };

    let mut app = crate::headless::playing_game();
    let west_id = EncounterId::Added(ContentId::new(BAT_CAVE_WEST_SAWJAW));
    let center_id = EncounterId::Added(ContentId::new(BAT_CAVE_CENTER_SAWJAW));
    let east_id = EncounterId::Added(ContentId::new(BAT_CAVE_EAST_SAWJAW));

    // Defeat one bat and wound another, then checkpoint-save and reload:
    // the defeated bat stays absent while the wounded survivor is
    // restored at its own roost by the checkpoint load.
    let west = crate::headless_harness::encounter(app.world_mut(), west_id);
    super::defeat(&mut app, west);
    let center = crate::headless_harness::encounter(app.world_mut(), center_id);
    // Simulate a checkpoint from before the gallery holds moved out of the mouth.
    let obsolete_pose = *app.world().get::<Transform>(west).expect("mouth pose");
    *app.world_mut()
        .get_mut::<Transform>(center)
        .expect("gallery pose") = obsolete_pose;
    app.world_mut()
        .get_mut::<Health>(center)
        .expect("center Sawjaw health")
        .set_current(1.0);
    save_at_checkpoint_bed(&mut app);
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(&mut app, 600, |world| world.actor_data::<Player>().grounded);
    assert_colony_roosting(app.world_mut(), &[BAT_CAVE_WEST_SAWJAW]);

    // Leave and re-enter the Nivalis Basin twice over: the defeated bat stays
    // dead and no survivor is duplicated by the area rebuilds.
    power_relay(app.world_mut());
    for _ in 0..2 {
        use_portal(&mut app, AreaId::NivalisBasin, "hatch");
        wait_for_transfer(&mut app, AreaId::OldRelay);
        use_portal(&mut app, AreaId::OldRelay, "exit");
        wait_for_transfer(&mut app, AreaId::NivalisBasin);
        assert_colony_roosting(app.world_mut(), &[BAT_CAVE_WEST_SAWJAW]);
    }

    // Sleep at the tent bed through the normal Nivalis Basin renewal: the
    // defeated placement stays absent until the due sleep replaces it,
    // and the survivors are not replaced before that sleep.
    let start = campaign_site(app.world(), WorldSite::Start);
    place_player(&mut app, start);
    let survivor_center = crate::headless_harness::encounter(app.world_mut(), center_id);
    let survivor_east = crate::headless_harness::encounter(app.world_mut(), east_id);
    let max_sleeps = usize::try_from(RESPAWN_DAYS).expect("renewal period fits in usize") * 2;
    let mut sleeps = 0_usize;
    loop {
        save_at_checkpoint_bed(&mut app);
        sleeps += 1;
        assert!(
            sleeps <= max_sleeps,
            "the colony must renew within {max_sleeps} sleeps"
        );
        let renewed_west = crate::headless_harness::encounter(app.world_mut(), west_id);
        if app.world().get::<Dead>(renewed_west).is_none() {
            break;
        }
        assert_eq!(
            crate::headless_harness::encounter(app.world_mut(), center_id),
            survivor_center,
            "a survivor must not be replaced before Nivalis Basin renewal is due"
        );
        assert_eq!(
            crate::headless_harness::encounter(app.world_mut(), east_id),
            survivor_east,
            "a survivor must not be replaced before Nivalis Basin renewal is due"
        );
    }
    assert_colony_roosting(app.world_mut(), &[]);
    let renewed = [
        crate::headless_harness::encounter(app.world_mut(), west_id),
        crate::headless_harness::encounter(app.world_mut(), center_id),
        crate::headless_harness::encounter(app.world_mut(), east_id),
    ];

    // One more ordinary sleep, with renewal no longer due: every renewed
    // placement stays exactly once, on the same bodies.
    save_at_checkpoint_bed(&mut app);
    assert_eq!(
        [
            crate::headless_harness::encounter(app.world_mut(), west_id),
            crate::headless_harness::encounter(app.world_mut(), center_id),
            crate::headless_harness::encounter(app.world_mut(), east_id),
        ],
        renewed,
        "a non-due sleep must not replace or duplicate the renewed colony"
    );
    assert_colony_roosting(app.world_mut(), &[]);
}

const STOREROOM_ROACH_SPOT: Vec3 = Vec3::new(-90.8, FLATS_FLOOR, 506.8);
const STOREROOM_DOORWAY: (f32, f32) = (-98.5, 502.6);

fn check_storeroom_routes(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    areas: &crate::content::Areas,
) {
    let probe = inn_cellar_return_probe(areas);
    let landing = (probe.x, probe.z);
    let entry_route = [
        (-109.0, 502.6),
        STOREROOM_DOORWAY,
        (-95.0, 503.5),
        (-92.5, 506.0),
        landing,
    ];
    check_route(
        spatial,
        filter,
        capsule,
        &entry_route,
        FLATS_FLOOR,
        MAX_GROUND_STEP,
    );
    for side_x in [-94.4_f32, -90.6] {
        let hatch_loop = [
            landing,
            (side_x, 510.6),
            (side_x, 513.8),
            (landing.0, 514.1),
        ];
        check_route(
            spatial,
            filter,
            capsule,
            &hatch_loop,
            FLATS_FLOOR,
            MAX_GROUND_STEP,
        );
    }
}

fn check_hatch_and_interaction(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    areas: &crate::content::Areas,
) {
    use crate::interaction::{HATCH_INTERACTION_OFFSET, INTERACT_HEIGHT, INTERACT_RANGE};

    let hatch = inn_cellar_hatch_anchor(areas);
    let hatch_top_probe = hatch + Vec3::Y * 2.0;
    let hatch_hit = spatial
        .cast_ray(hatch_top_probe, Dir3::NEG_Y, 4.0, true, filter)
        .expect("sealed cellar hatch must have solid top collision");
    let hatch_top_y = hatch_top_probe.y - hatch_hit.distance;
    assert!(
        (hatch_top_y - (FLATS_FLOOR + 0.28)).abs() < 0.03,
        "expected hatch top near {}, got {hatch_top_y}",
        FLATS_FLOOR + 0.28
    );

    // The resolved landing is already the downward probe origin: ground
    // the player from it directly, with no extra height added.
    let return_probe = inn_cellar_return_probe(areas);
    let landing_y = walkable_height(spatial, filter, return_probe, 3.5, PLAYER_GROUND_OFFSET)
        .expect("cellar hatch return landing must have walkable floor below the ceiling");
    assert!(
        (landing_y - (FLATS_FLOOR + PLAYER_GROUND_OFFSET)).abs() < MAX_GROUND_STEP,
        "unexpected return landing height {landing_y}"
    );
    assert!(
        spatial
            .shape_intersections(
                capsule,
                return_probe.with_y(landing_y),
                Quat::IDENTITY,
                filter
            )
            .is_empty(),
        "return landing must be clear of hatch and pier collision"
    );

    let origin = return_probe.with_y(landing_y) + Vec3::Y * INTERACT_HEIGHT;
    let target = hatch + Vec3::Y * HATCH_INTERACTION_OFFSET;
    let delta = target - origin;
    let distance = delta.length();
    assert!(
        distance < INTERACT_RANGE,
        "hatch target {target} is out of interact range ({distance:.2} m) from {origin}"
    );
    let direction = Dir3::new(delta).expect("hatch anchor is distinct from return origin");
    assert!(
        spatial
            .cast_ray(origin, direction, distance, true, filter)
            .is_none(),
        "hatch interaction ray from return landing must stay unobstructed"
    );
}

fn check_roach_fight_space_and_isolation(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    keeper_post: Vec3,
) {
    use crate::{enemy::MeleeProfile, roach};

    let fight_volume = Collider::cuboid(7.2, 3.5, 7.6);
    assert!(
        spatial
            .shape_intersections(
                &fight_volume,
                Vec3::new(-92.6, FLATS_FLOOR + 1.9, 506.4),
                Quat::IDENTITY,
                filter,
            )
            .is_empty(),
        "pod breach debris or walls must not intrude into the storeroom fight space"
    );

    let roach_center = STOREROOM_ROACH_SPOT + Vec3::Y * roach::GROUND_OFFSET;
    assert!(
        spatial
            .shape_intersections(&roach::collider(), roach_center, Quat::IDENTITY, filter)
            .is_empty(),
        "storeroom roach anchor must be clear of static collision"
    );

    let sight_range = MeleeProfile::default().sight_range;
    for (label, spot) in [
        (
            "storeroom doorway",
            Vec3::new(STOREROOM_DOORWAY.0, FLATS_FLOOR, STOREROOM_DOORWAY.1),
        ),
        ("common room aisle", Vec3::new(-109.0, FLATS_FLOOR, 505.0)),
        ("innkeeper post", keeper_post),
        ("guest doorway", Vec3::new(-116.0, FLATS_FLOOR, 510.0)),
        ("survey doorway", Vec3::new(-109.0, FLATS_FLOOR, 510.0)),
        ("keeper doorway", Vec3::new(-102.0, FLATS_FLOOR, 510.0)),
    ] {
        let horizontal = STOREROOM_ROACH_SPOT.xz().distance(spot.xz());
        assert!(
            horizontal > sight_range,
            "roach anchor must be outside sight range ({sight_range} m) from {label} ({horizontal:.2} m)"
        );
        if label != "storeroom doorway" {
            let eye = STOREROOM_ROACH_SPOT + Vec3::Y * 0.45;
            let delta = (spot + Vec3::Y * 0.45) - eye;
            let dir = Dir3::new(delta).expect("isolated inn spot is separated from roach");
            assert!(
                spatial
                    .cast_ray(eye, dir, delta.length(), true, filter)
                    .is_some(),
                "solid walls must block roach sightline to {label}"
            );
        }
    }
}

fn check_storeroom_enclosure_and_camera(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    areas: &crate::content::Areas,
) {
    use crate::camera::{Orbit, orbit_forward};

    for x in [-97_i16, -94, -91, -89] {
        for z in [502_i16, 506, 509, 513] {
            let origin = Vec3::new(f32::from(x), FLATS_FLOOR + 0.5, f32::from(z));
            let hit = spatial
                .cast_ray(origin, Dir3::Y, 5.0, true, filter)
                .unwrap_or_else(|| panic!("storeroom needs a solid roof above {origin}"));
            assert!(
                hit.distance <= 3.6,
                "storeroom ceiling above {origin} is higher than expected ({})",
                hit.distance
            );
        }
    }

    for (at, outward) in [
        (Vec3::new(-95.0, FLATS_FLOOR + 1.0, 500.75), Dir3::NEG_Z),
        (Vec3::new(-87.25, FLATS_FLOOR + 1.0, 511.2), Dir3::X),
        (Vec3::new(-94.4, FLATS_FLOOR + 1.0, 514.75), Dir3::Z),
        (Vec3::new(-90.6, FLATS_FLOOR + 1.0, 514.75), Dir3::Z),
        (Vec3::new(-98.25, FLATS_FLOOR + 1.0, 508.0), Dir3::NEG_X),
    ] {
        assert_blocked(spatial, capsule, filter, at, outward);
    }

    // Camera feet stand on the walkable floor below the return probe,
    // before the pivot offset below is applied.
    let return_probe = inn_cellar_return_probe(areas);
    let hatch_landing = return_probe.with_y(
        walkable_height(spatial, filter, return_probe, 4.0, 0.0).unwrap_or_else(|| {
            panic!("no walkable floor below the inn return probe {return_probe}")
        }),
    );

    let camera_probe = Collider::sphere(0.18);
    let pitch = Orbit::default().pitch;
    let default_distance = Orbit::default().distance;
    for (label, foot, yaw, min_clearance) in [
        (
            "doorway looking east",
            Vec3::new(STOREROOM_DOORWAY.0, FLATS_FLOOR, STOREROOM_DOORWAY.1),
            -std::f32::consts::FRAC_PI_2,
            4.5_f32,
        ),
        (
            "doorway looking west",
            Vec3::new(STOREROOM_DOORWAY.0, FLATS_FLOOR, STOREROOM_DOORWAY.1),
            std::f32::consts::FRAC_PI_2,
            4.5,
        ),
        (
            "fight space facing south",
            Vec3::new(-92.5, FLATS_FLOOR, 506.0),
            std::f32::consts::PI,
            4.5,
        ),
        (
            "fight space facing east",
            Vec3::new(-92.5, FLATS_FLOOR, 506.0),
            -std::f32::consts::FRAC_PI_2,
            3.5,
        ),
        (
            "hatch landing facing hatch",
            hatch_landing,
            std::f32::consts::PI,
            4.5,
        ),
        ("hatch landing facing north", hatch_landing, 0.0, 4.0),
    ] {
        let pivot = foot + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.65);
        let offset = Vec3::Y * pitch.sin() - orbit_forward(yaw) * pitch.cos();
        let dir = Dir3::new(offset).expect("orbit pitch and yaw produce a valid direction");
        let clearance = spatial
            .cast_shape(
                &camera_probe,
                pivot,
                Quat::IDENTITY,
                dir,
                &ShapeCastConfig::from_max_distance(default_distance),
                filter,
            )
            .map_or(default_distance, |hit| hit.distance);
        assert!(
            clearance >= min_clearance,
            "insufficient camera clearance ({clearance:.2} m < {min_clearance:.2} m) at {label}"
        );
    }
}

fn check_inn_bedrooms_and_auditor_door(app: &mut App) {
    use crate::quest::{QuestAction, QuestJournal};
    use bevy::ecs::system::RunSystemOnce;

    let aisle = checkpoint_origin(&crate::content::test_areas(), CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (player, capsule) = *player;
                let filter = SpatialQueryFilter::from_excluded_entities([player]);
                check_route(
                    &spatial,
                    &filter,
                    capsule,
                    &[
                        (-109.0, 508.5),
                        (-116.0, 508.5),
                        (-116.0, aisle.z),
                        (aisle.x, aisle.z),
                    ],
                    FLATS_FLOOR,
                    MAX_GROUND_STEP,
                );
                check_route(
                    &spatial,
                    &filter,
                    capsule,
                    &[(-109.0, 508.5), (-102.0, 508.5), (-102.0, 514.0)],
                    FLATS_FLOOR,
                    MAX_GROUND_STEP,
                );
                assert_blocked(
                    &spatial,
                    capsule,
                    &filter,
                    Vec3::new(-109.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET + 0.05, 510.0),
                    Dir3::Z,
                );
            },
        )
        .expect("inn bedrooms and closed auditor door probe");

    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::AuditorAtInn);
    for _ in 0..3 {
        app.update();
    }
    app.world_mut()
        .run_system_once(
            |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (player, capsule) = *player;
                let filter = SpatialQueryFilter::from_excluded_entities([player]);
                check_route(
                    &spatial,
                    &filter,
                    capsule,
                    &[(-109.0, 508.5), (-109.0, 514.0)],
                    FLATS_FLOOR,
                    MAX_GROUND_STEP,
                );
            },
        )
        .expect("open auditor doorway probe");
}

fn walk_storeroom_and_hatch_loop(app: &mut App) {
    let probe = inn_cellar_return_probe(app.world().resource::<crate::content::Areas>());
    let landing = (probe.x, probe.z);
    place_player(
        app,
        Vec3::new(-109.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 502.6),
    );
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Pressed);
    for waypoint in [
        STOREROOM_DOORWAY,
        (-95.0, 503.5),
        (-92.5, 506.0),
        landing,
        (-94.4, 511.0),
        (-94.4, 513.8),
        (-92.5, 514.1),
        (-90.6, 513.8),
        (-90.6, 511.0),
        landing,
        (-95.0, 503.5),
        STOREROOM_DOORWAY,
        (-109.0, 502.6),
    ] {
        sprint_to_waypoint(app, Vec2::from(waypoint), 0.45, FLATS_FLOOR);
    }
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Released);
    step_until(app, 50, |world| world.actor_data::<Player>().grounded);
}

fn check_storeroom_roach_isolation_and_wake(app: &mut App) {
    use crate::{
        crossing::inn_auditor_post,
        enemy::{EncounterClass, MeleePhase, MeleePursuit},
        roach,
    };

    let storeroom_id = app
        .world()
        .resource::<crate::quest::QuestJournal>()
        .defeat_requirement(
            crate::quest::INN_INFESTATION,
            crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE,
        )
        .expect("inn storeroom defeat requirement")
        .placements[0];
    let roach =
        crate::headless_harness::encounter(app.world_mut(), EncounterId::Added(storeroom_id));
    {
        let world = app.world();
        assert!(world.get::<roach::Roach>(roach).is_some());
        assert_eq!(
            world.get::<EncounterClass>(roach),
            Some(&EncounterClass::Consequential),
            "storeroom roach must be consequential"
        );
        let pose = world
            .get::<Transform>(roach)
            .expect("storeroom roach transform")
            .translation;
        let expected = STOREROOM_ROACH_SPOT + Vec3::Y * roach::GROUND_OFFSET;
        assert!(
            pose.distance(expected) < 0.05,
            "storeroom roach {pose} must sit grounded at {expected}"
        );
    }

    let guest_aisle = checkpoint_origin(&crate::content::test_areas(), CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;
    for (label, spot) in [
        (
            "storeroom doorway",
            Vec3::new(
                STOREROOM_DOORWAY.0,
                FLATS_FLOOR + PLAYER_GROUND_OFFSET,
                STOREROOM_DOORWAY.1,
            ),
        ),
        (
            "common room aisle",
            Vec3::new(-109.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 505.0),
        ),
        (
            "innkeeper counter",
            Vec3::new(-105.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 506.0),
        ),
        ("guest bedroom", guest_aisle),
        (
            "auditor post",
            inn_auditor_post(&crate::content::test_areas()) + Vec3::Y * PLAYER_GROUND_OFFSET,
        ),
        (
            "keeper bedroom",
            Vec3::new(-102.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 514.0),
        ),
    ] {
        place_player(app, spot);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<MeleePursuit>(roach)
                .expect("storeroom roach pursuit")
                .phase,
            MeleePhase::Waiting,
            "storeroom roach must stay waiting when player is at {label}"
        );
    }

    place_player(
        app,
        Vec3::new(-93.5, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 505.5),
    );
    step_until(app, 60, |world| {
        world
            .get::<MeleePursuit>(roach)
            .is_some_and(|pursuit| pursuit.phase == MeleePhase::Pursuing)
    });

    place_player(
        app,
        Vec3::new(-102.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 502.6),
    );
    step_until(app, 200, |world| {
        world
            .get::<MeleePursuit>(roach)
            .is_some_and(|pursuit| pursuit.phase == MeleePhase::Waiting)
    });
    let settled_x = app
        .world()
        .get::<Transform>(roach)
        .expect("storeroom roach transform")
        .translation
        .x;
    assert!(
        settled_x > -98.0,
        "storeroom roach must return inside the storeroom (x={settled_x})"
    );

    super::defeat(app, roach);
}

#[test]
fn crossing_inn_storeroom_and_cellar_hatch_have_matching_collision_and_isolation() {
    use crate::interaction::{InteractionTarget, Nearby};
    use bevy::ecs::system::RunSystemOnce;

    let mut app = crate::headless::playing_game();
    app.world_mut()
        .run_system_once(
            |spatial: SpatialQuery,
             player: Single<(Entity, &Collider), With<Player>>,
             npcs: Query<Entity, With<NpcId>>,
             enemies: Query<Entity, With<crate::enemy::Enemy>>,
             placements: Res<Placements>,
             areas: Res<crate::content::Areas>| {
                let (player, capsule) = *player;
                let static_filter = SpatialQueryFilter::from_excluded_entities(
                    std::iter::once(player)
                        .chain(npcs.iter())
                        .chain(enemies.iter()),
                );
                let live_filter = SpatialQueryFilter::from_excluded_entities(
                    std::iter::once(player).chain(enemies.iter()),
                );
                check_storeroom_routes(&spatial, &live_filter, capsule, &areas);
                check_hatch_and_interaction(&spatial, &static_filter, capsule, &areas);
                check_roach_fight_space_and_isolation(
                    &spatial,
                    &static_filter,
                    placements
                        .npc_post(NpcId::Innkeeper, &crate::content::test_areas())
                        .expect("the keeper is placed"),
                );
                check_storeroom_enclosure_and_camera(&spatial, &static_filter, capsule, &areas);
            },
        )
        .expect("crossing inn storeroom geometry probes");

    check_storeroom_roach_isolation_and_wake(&mut app);
    check_inn_bedrooms_and_auditor_door(&mut app);

    let aisle = checkpoint_origin(&crate::content::test_areas(), CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;
    place_player(&mut app, aisle);
    assert!(
        matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Bed))
        ),
        "crossing inn checkpoint arrival must reach the guest bed"
    );

    walk_storeroom_and_hatch_loop(&mut app);
}
