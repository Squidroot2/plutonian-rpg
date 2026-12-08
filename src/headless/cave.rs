//! Exercise the shipped South Basin and walk-in cavern without a renderer.

use super::{encounter, playing_game, queue_key, sprint_to_waypoint, step_until};
use crate::{
    cave::{CHAMBER_FLOOR_Y, GUIDE_MUSHROOM_CAP_POS, GUIDE_MUSHROOM_STALK_NAME},
    content::{ContentId, Enemies, Locations, Placements},
    dungeon::HATCH,
    enemy::{Enemy, ranged::SpitProjectile},
    hushcap::Hushcap,
    nemi::Nemi,
    player::{PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    route_probe::check_route,
    save::EncounterId,
    terrain::{ground_heading, walkable_height},
    world::WorldLayout,
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, input::ButtonState, prelude::*};

const ENTRANCE_HUSHCAP: EncounterId = EncounterId::Added(ContentId::new("cave_first_west_hushcap"));
const MOUTH: Vec3 = Vec3::new(14.0, 0.0, 84.0);
const BASIN_APPROACH: [(f32, f32); 8] = [
    (6.0, -2.7),
    (4.0, 7.0),
    (0.0, 20.0),
    (-7.0, 35.0),
    (-12.5, 46.0),
    (-14.0, 57.0),
    (-15.0, 72.0),
    (-13.0, 77.5),
];
const MOUTH_APPROACH: [(f32, f32); 2] = [(8.0, 78.5), (14.0, 80.7)];
const ENTRANCE_RAMP: [(f32, f32); 6] = [
    (14.0, 86.0),
    (13.0, 90.5),
    (11.7, 95.0),
    (13.0, 99.2),
    (10.0, 101.0),
    (11.0, 105.1),
];

#[test]
fn south_basin_guide_mushroom_is_visible_from_village_and_leads_to_cave_mouth() {
    playing_game()
        .world_mut()
        .run_system_once(check_entrance_views)
        .expect("guide mushroom and cave mouth sightline checks must run");
}

fn check_entrance_views(
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Enemy>, With<Player>, With<Nemi>)>>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
) {
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (label, origin) in [
        ("Old Relay hatch", HATCH + Vec3::Y * 1.2),
        ("Nemi", WorldLayout::Campaign.keeper() + Vec3::Y * 2.0),
        (
            "Outpost start",
            WorldLayout::Campaign.start() + Vec3::Y * 0.8,
        ),
        ("South courtyard", Vec3::new(0.0, 1.0, 16.0)),
    ] {
        assert!(
            !sight_line_blocked(&spatial, &filter, origin, GUIDE_MUSHROOM_CAP_POS),
            "guide mushroom must be visible from {label} ({origin})"
        );
        assert!(
            sight_line_blocked(&spatial, &filter, origin, MOUTH),
            "cave mouth must stay concealed from {label} ({origin})"
        );
    }
    check_village_orbit_views(&spatial, &filter);

    let stalk = spatial
        .cast_ray(Vec3::new(-13.2, -1.0, 72.5), Dir3::X, 2.5, true, &filter)
        .expect("the guide mushroom stalk must have a collider");
    assert!(
        has_named_ancestor(stalk.entity, &names, &parents, GUIDE_MUSHROOM_STALK_NAME),
        "the probe must hit the guide mushroom stalk collider"
    );

    for reveal in [Vec3::new(-13.0, 0.0, 76.0), Vec3::new(14.0, 0.10, 79.0)] {
        assert!(
            !sight_line_blocked(&spatial, &filter, reveal, MOUTH),
            "cave mouth must be visible after rounding the ridge at {reveal}"
        );
    }
}

fn check_village_orbit_views(spatial: &SpatialQuery, filter: &SpatialQueryFilter) {
    let mouth_samples = [
        MOUTH,
        Vec3::new(10.9, -0.9, 84.0),
        Vec3::new(17.1, -0.9, 84.0),
        Vec3::new(14.0, 2.45, 84.0),
    ];
    let courtyard = [-17.0, 0.0, 17.0]
        .into_iter()
        .flat_map(|x| [-8.0, 4.0, 17.0].map(|z| Vec3::new(x, 0.1, z)));
    let origins = [
        WorldLayout::Campaign.initial_spawn(),
        WorldLayout::Campaign.start(),
    ]
    .into_iter()
    .chain(courtyard);
    for origin in origins {
        // Sample the orbit's eight-meter horizontal reach and a high view.
        for offset in [
            Vec3::Y,
            Vec3::new(-8.0, 2.0, 0.0),
            Vec3::new(8.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, -8.0),
            Vec3::new(0.0, 2.0, 8.0),
            Vec3::new(0.0, 9.0, 0.0),
        ] {
            let view = origin + offset;
            for target in mouth_samples {
                assert!(
                    sight_line_blocked(spatial, filter, view, target),
                    "cave mouth must stay concealed from {view} toward {target}"
                );
            }
        }
    }
}

fn sight_line_blocked(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    from: Vec3,
    to: Vec3,
) -> bool {
    let delta = to - from;
    spatial
        .cast_ray(
            from,
            Dir3::new(delta).expect("the landmark is away from the viewpoint"),
            delta.length(),
            true,
            filter,
        )
        .is_some()
}

pub(super) fn has_named_ancestor(
    entity: Entity,
    names: &Query<&Name>,
    parents: &Query<&ChildOf>,
    label: &str,
) -> bool {
    std::iter::once(entity)
        .chain(parents.iter_ancestors(entity))
        .any(|node| names.get(node).is_ok_and(|name| name.as_str() == label))
}

#[test]
fn shipped_cavern_routes_clear_the_capsule_and_entrance_cover_intercepts_spit() {
    playing_game()
        .world_mut()
        .run_system_once(check_geometry)
        .expect("the shipped basin and cavern are ready for collision probes");
}

fn check_geometry(
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Enemy>, With<Player>)>>,
    capsule: Single<&Collider, With<Player>>,
    encounters: Query<(&EncounterId, &Transform, &Collider)>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
) {
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    let entrance = placements
        .encounter(ENTRANCE_HUSHCAP)
        .expect("the first chamber has an authored west Hushcap");
    let spit = enemies
        .get(entrance.enemy)
        .expect("the entrance Hushcap has a catalog definition")
        .spit();
    let home = Vec3::from_array(entrance.position);
    let covered = Vec3::new(15.3, -4.6, 102.5);
    // The enemy turns to face its target before spawning the catalogued muzzle offset.
    let origin = home + ground_heading(covered - home) * spit.muzzle;
    let delta = covered - origin;
    let cover = spatial
        .cast_shape(
            &Collider::sphere(spit.radius_m),
            origin,
            Quat::IDENTITY,
            Dir3::new(delta).expect("the covered spot is away from the Hushcap"),
            &ShapeCastConfig::from_max_distance(delta.length().min(spit.travel_m)),
            &filter,
        )
        .expect("the entrance rock must intercept the first Hushcap's shot");
    assert!(
        has_named_ancestor(cover.entity, &names, &parents, "Entrance cover"),
        "the entrance rock must be the first obstruction, got {cover:?}"
    );

    for entry in placements
        .encounters()
        .filter(|entry| entry.id.as_str().starts_with("cave_"))
    {
        let id = entry.id;
        let home = Vec3::from_array(entry.position);
        let (_, pose, body) = encounters
            .iter()
            .find(|(encounter, ..)| **encounter == EncounterId::Added(id))
            .unwrap_or_else(|| panic!("{id} must have a body"));
        assert!(
            pose.translation.distance(home) < 0.08,
            "{id} is displaced from its home"
        );
        let ground = walkable_height(&spatial, &filter, home + Vec3::Y * 2.0, 4.0, 0.0);
        assert!(
            ground.is_some_and(|floor| (floor - CHAMBER_FLOOR_Y).abs() < 0.02),
            "{id} must stand on the cavern floor at {home}, found {ground:?}"
        );
        assert!(
            spatial
                .shape_intersections(body, home + Vec3::Y * 0.10, pose.rotation, &filter)
                .is_empty(),
            "{id} intersects cave terrain at {home}"
        );
    }
    check_cavern_routes(&spatial, &filter, *capsule);
}

fn check_cavern_routes(spatial: &SpatialQuery, filter: &SpatialQueryFilter, capsule: &Collider) {
    let first = [(11.0, 105.1), (13.0, 111.0), (13.0, 119.0)];
    let west = [
        (13.0, 119.0),
        (6.0, 122.0),
        (6.4, 130.0),
        (8.0, 133.0),
        (13.0, 137.0),
    ];
    let east = [(13.0, 119.0), (19.0, 122.5), (19.0, 131.0), (13.0, 137.0)];
    let gallery = [
        (13.0, 137.0),
        (12.0, 141.0),
        (10.0, 144.0),
        (8.0, 147.0),
        (8.0, 152.0),
        (14.0, 154.0),
        (15.0, 158.0),
    ];
    for route in [first.as_slice(), &west, &east, &gallery] {
        check_route(spatial, filter, capsule, route, CHAMBER_FLOOR_Y, 0.05);
    }
    let east_basin = [
        (-7.0, 35.0),
        (6.0, 37.0),
        (9.5, 47.0),
        (8.0, 55.7),
        (-8.0, 55.7),
        (-14.0, 57.0),
    ];
    check_route(spatial, filter, capsule, &east_basin, -1.9, 0.8);
}

#[test]
fn player_reaches_the_first_chamber_draws_entrance_hushcap_fire_and_climbs_out() {
    let mut app = playing_game();
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    let start = app.world().actor_data::<Transform>().translation;
    assert!(start.distance(WorldLayout::Campaign.initial_spawn()) < 0.2);

    set_sprint_input(&mut app, ButtonState::Pressed);
    follow_route(&mut app, BASIN_APPROACH);
    assert_region(app.world(), "SOUTH BASIN");
    follow_route(&mut app, MOUTH_APPROACH);
    assert_region(app.world(), "SOUTH BASIN");
    follow_route(&mut app, ENTRANCE_RAMP);
    set_sprint_input(&mut app, ButtonState::Released);
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    assert_region(app.world(), "HUSHCAP CAVERNS");
    let chamber_y = app.world().actor_data::<Transform>().translation.y;
    assert!((chamber_y - (CHAMBER_FLOOR_Y + PLAYER_GROUND_OFFSET)).abs() < 0.1);
    wait_for_entrance_spit(&mut app);

    set_sprint_input(&mut app, ButtonState::Pressed);
    follow_route(
        &mut app,
        ENTRANCE_RAMP
            .into_iter()
            .rev()
            .skip(1)
            .chain([MOUTH_APPROACH[1]]),
    );
    set_sprint_input(&mut app, ButtonState::Released);
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    assert_region(app.world(), "SOUTH BASIN");
    assert!(app.world().actor_data::<Transform>().translation.y > chamber_y);
}

fn set_sprint_input(app: &mut App, state: ButtonState) {
    queue_key(app, KeyCode::KeyW, "w", state);
    queue_key(app, KeyCode::ShiftLeft, "", state);
}

fn follow_route(app: &mut App, route: impl IntoIterator<Item = (f32, f32)>) {
    for waypoint in route {
        sprint_to_waypoint(app, Vec2::from(waypoint), 0.38, CHAMBER_FLOOR_Y);
    }
}

fn assert_region(world: &World, expected: &str) {
    let position = world.actor_data::<Transform>().translation;
    let area = world.actor_data::<Player>().area;
    assert_eq!(
        world.resource::<Locations>().hud_label(area, position),
        expected,
        "region at {position}"
    );
}

fn wait_for_entrance_spit(app: &mut App) {
    let world = app.world_mut();
    let source = encounter(world, ENTRANCE_HUSHCAP);
    let entrance = world
        .resource::<Placements>()
        .encounter(ENTRANCE_HUSHCAP)
        .expect("the first chamber has an authored west Hushcap");
    let authored = Vec3::from_array(entrance.position);
    assert!(world.get::<Hushcap>(source).is_some());
    let mut projectiles = world.query::<&SpitProjectile>();
    step_until(app, 180, |world| {
        assert!(
            world
                .get::<Transform>(source)
                .expect("entrance Hushcap still has a pose")
                .translation
                .distance(authored)
                < 0.08,
            "the entrance Hushcap must fire from its shipped position"
        );
        projectiles.iter(world).any(|shot| shot.source() == source)
    });
}
