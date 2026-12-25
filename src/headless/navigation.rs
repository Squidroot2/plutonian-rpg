//! Path queries over the shipped Areas, and mesh reuse across transfers.

use super::{playing_game, step_until, transfer::*};
use crate::{
    broodmother::Broodmother,
    crossing::COURTYARD_AUDITOR_POST,
    dungeon::DungeonTarget,
    enemy::{Enemy, GroundMovement, ReturnPath},
    navigation::{AgentSize, Navigation, NavigationMeshes},
    save::LiveRestoreMode,
    terrain::walkable_height,
    world::{Area, AreaInstance, AreaMember, AreaTerrain, build_area},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use bevy_rerecast::{NavmeshApp as _, NavmeshSettings, rerecast::TriMesh};

/// A ground point under `from`, ignoring everything but the Area's terrain.
pub(super) fn ground(world: &mut World, instance: Entity, from: Vec3) -> Vec3 {
    world
        .run_system_once(
            move |spatial: SpatialQuery,
                  colliders: Query<(Entity, Option<&AreaMember>, &ColliderOf)>,
                  terrain: Query<(), With<AreaTerrain>>| {
                let filter = SpatialQueryFilter::from_excluded_entities(
                    colliders.iter().filter_map(|(collider, owner, body)| {
                        let support =
                            owner == Some(&AreaMember(instance)) && terrain.contains(body.body);
                        (!support).then_some(collider)
                    }),
                );
                walkable_height(&spatial, &filter, from, 60.0, 0.0).map(|y| from.with_y(y))
            },
        )
        .expect("the probe runs")
        .unwrap_or_else(|| panic!("no ground under {from}"))
}

pub(super) fn instance_of(world: &mut World, area: Area) -> Entity {
    world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
        .expect("the Area is built")
}

fn route(world: &mut World, area: Area, size: AgentSize, start: Vec3, goal: Vec3) -> Vec<Vec3> {
    let corners = world
        .run_system_once(move |navigation: Navigation| {
            navigation.find_path(area, size, start, goal)
        })
        .expect("the query runs")
        .unwrap_or_else(|error| panic!("{area:?} {start} to {goal}: {error:?}"));
    let end = *corners.last().expect("a route ends somewhere");
    assert!(
        end.xz().distance(goal.xz()) < 0.6,
        "{area:?} {start} to {goal} stops at {end}"
    );
    std::iter::once(start).chain(corners).collect()
}

/// The `z` at which a walk first passes the plane of a west-facing doorway.
fn doorway_z(walk: &[Vec3], threshold_x: f32) -> f32 {
    walk.windows(2)
        .find(|leg| (leg[0].x - threshold_x) * (leg[1].x - threshold_x) <= 0.0)
        .map(|leg| {
            let along = (threshold_x - leg[0].x) / (leg[1].x - leg[0].x);
            leg[0].lerp(leg[1], along).z
        })
        .expect("the walk passes the doorway")
}

#[test]
fn surface_routes_reach_the_courtyard_and_enter_homes_by_their_doors() {
    let mut app = playing_game();
    let world = app.world_mut();
    let surface = instance_of(world, Area::Surface);
    // The probes start just above each spot, so roofs and ledges overhead are not picked.
    let village = |x: f32, z: f32| Vec3::new(x, 0.6, z);
    let courtyard = ground(world, surface, COURTYARD_AUDITOR_POST.with_y(0.6));
    for (name, from) in [
        ("overlook", Vec3::new(-117.0, 40.0, 76.0)),
        ("valley floor", Vec3::new(-103.0, 1.0, 58.0)),
        ("roadside", Vec3::new(-107.5, 40.0, 89.0)),
    ] {
        let start = ground(world, surface, from);
        let walk = route(world, Area::Surface, AgentSize::Humanoid, start, courtyard);
        assert!(walk.len() > 2, "{name}: the terrain has to be walked round");
    }
    for (name, home, threshold) in [
        ("family home", village(-8.15, -1.0), Vec2::new(-6.4, -1.0)),
        ("workshop", village(-11.55, 8.0), Vec2::new(-9.4, 8.0)),
    ] {
        let home = ground(world, surface, home);
        let walk = route(world, Area::Surface, AgentSize::Humanoid, courtyard, home);
        let z = doorway_z(&walk, threshold.x);
        assert!(
            (z - threshold.y).abs() < 1.0,
            "{name}: entered at z = {z}, {walk:?}"
        );
        route(world, Area::Surface, AgentSize::Humanoid, home, courtyard);
    }
}

#[test]
fn interior_routes_reach_every_ground_encounter_from_the_entrance() {
    let mut app = playing_game();
    for (area, landing) in [
        (
            Area::OldRelay,
            crate::dungeon::ORIGIN + crate::dungeon::RELAY_LANDING_OFFSET,
        ),
        (
            Area::WormNest,
            crate::worm_nest::ORIGIN + crate::worm_nest::INTERIOR_LANDING_LOCAL + Vec3::Y,
        ),
        (
            Area::InnCellar,
            crate::inn_cellar::ORIGIN + crate::inn_cellar::HATCH_LANDING_LOCAL + Vec3::Y,
        ),
    ] {
        let instance = build_area(app.world_mut(), area, LiveRestoreMode::Reentry)
            .expect("the Area builds with warm assets");
        step_until(&mut app, 100_000, |world| {
            world
                .get::<AreaInstance>(instance)
                .is_some_and(AreaInstance::ready)
        });
        let world = app.world_mut();
        let start = ground(world, instance, landing);
        let posts = ground_posts(world, instance);
        assert!(!posts.is_empty(), "{area:?} has ground encounters");
        for (post, size) in posts {
            let goal = ground(world, instance, post);
            route(world, area, size, start, goal);
        }
    }
}

#[test]
fn every_surface_ground_enemy_has_its_post_on_its_mesh() {
    let mut app = playing_game();
    let world = app.world_mut();
    let surface = instance_of(world, Area::Surface);
    let posts = ground_posts(world, surface);
    assert!(!posts.is_empty(), "the Surface has ground encounters");
    for (post, size) in posts {
        let goal = ground(world, surface, post);
        route(world, Area::Surface, size, goal, goal);
    }
}

/// Where each ground enemy of an Area stands at the start, and the size it walks home as,
/// which must cover its collider.
/// The Broodmother never leaves sight of her post, so she plans no way back.
fn ground_posts(world: &mut World, instance: Entity) -> Vec<(Vec3, AgentSize)> {
    world
        .query_filtered::<(&Transform, &AreaMember, &Collider, Option<&ReturnPath>), (
            With<Enemy>,
            With<GroundMovement>,
            Without<Broodmother>,
        )>()
        .iter(world)
        .filter(|(_, owner, ..)| owner.0 == instance)
        .map(|(pose, _, collider, path)| {
            let post = pose.translation;
            let size = path
                .unwrap_or_else(|| panic!("no size class for the enemy at {post}"))
                .follower
                .size();
            let bounds = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
            assert!(
                (bounds.max.x - bounds.min.x) * 0.5 <= size.radius_m() + 0.001,
                "{size:?} is narrower than the enemy at {post}"
            );
            (post, size)
        })
        .collect()
}

#[test]
fn leaving_and_re_entering_an_area_reuses_its_mesh() {
    let mut app = playing_game();
    power_relay(app.world_mut());
    let generations = |app: &App| app.world().resource::<NavigationMeshes>().builds();
    assert_eq!(generations(&app), 1, "a new run generates the Surface");
    for visit in 0..2 {
        use_dungeon(&mut app, DungeonTarget::Hatch);
        wait_for_transfer(&mut app, Area::OldRelay);
        use_dungeon(&mut app, DungeonTarget::Exit);
        wait_for_transfer(&mut app, Area::Surface);
        assert_eq!(generations(&app), 2, "visit {visit}: one mesh per Area");
    }
    crate::headless_harness::load_session(&mut app);
    assert_eq!(generations(&app), 2, "a reload generates nothing");
}

#[test]
fn a_transfer_that_cannot_build_its_mesh_returns_the_player() {
    let mut app = playing_game();
    power_relay(app.world_mut());
    app.world_mut().resource_mut::<NavigationMeshes>().isolate();
    app.set_navmesh_backend(|_: In<NavmeshSettings>| TriMesh::default());

    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::Surface);

    let generations = app.world().resource::<NavigationMeshes>().builds();
    assert_eq!(generations, 2, "the relay's mesh was requested");
}

#[test]
fn hostile_guard_paths_around_building_to_reach_player() {
    use crate::{
        combat::ConfirmedHit,
        guard::{GuardPost, OutpostSecurity},
        player::{PLAYER_GROUND_OFFSET, PlayerWorldExt as _},
    };

    let mut app = playing_game();
    let surface = instance_of(app.world_mut(), Area::Surface);
    // Inside the family home (within the 12 m outpost defense radius) so the
    // building walls block any straight-line approach from the courtyard guards.
    let target = ground(app.world_mut(), surface, Vec3::new(-8.15, 0.6, -1.0))
        + Vec3::Y * PLAYER_GROUND_OFFSET;
    super::outpost::place_player(&mut app, target);
    app.world_mut().resource_mut::<OutpostSecurity>().hostile = true;

    let player = app.world().player_entity();
    let mut cursor = app
        .world()
        .resource::<Messages<ConfirmedHit>>()
        .get_cursor_current();
    let mut reached = false;
    for _ in 0..2_000 {
        app.update();
        let guards_hit = cursor
            .read(app.world().resource::<Messages<ConfirmedHit>>())
            .any(|hit| hit.target == player && app.world().get::<GuardPost>(hit.source).is_some());
        if guards_hit {
            reached = true;
            break;
        }
    }
    assert!(
        reached,
        "a hostile guard must path around the building walls to strike the player"
    );
}
