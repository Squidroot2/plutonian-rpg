//! Path queries over the shipped Areas, and mesh reuse across transfers.

use super::{playing_game, step_until, transfer::*};
use crate::{
    broodmother::Broodmother,
    crossing::COURTYARD_AUDITOR_POST,
    dungeon::{DungeonTarget, ShippedMouth},
    enemy::{Enemy, GroundMovement, ReturnPath},
    navigation::{AgentSize, Navigation, NavigationMeshes},
    save::LiveRestoreMode,
    terrain::walkable_height,
    world::{AreaId, AreaInstance, AreaMember, AreaTerrain, build_area},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use bevy_rerecast::{NavmeshApp as _, NavmeshSettings, rerecast::TriMesh};
use strum::VariantArray;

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

pub(super) fn instance_of(world: &mut World, area: AreaId) -> Entity {
    world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
        .expect("the area is built")
}

pub(super) fn route(
    world: &mut World,
    area: AreaId,
    size: AgentSize,
    start: Vec3,
    goal: Vec3,
) -> Vec<Vec3> {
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
    let surface = instance_of(world, AreaId::NivalisBasin);
    // The probes start just above each spot, so roofs and ledges overhead are not picked.
    let village = |x: f32, z: f32| Vec3::new(x, 0.6, z);
    let courtyard = ground(world, surface, COURTYARD_AUDITOR_POST.with_y(0.6));
    for (name, from) in [
        ("overlook", Vec3::new(-117.0, 40.0, 76.0)),
        ("valley floor", Vec3::new(-103.0, 1.0, 58.0)),
        ("roadside", Vec3::new(-107.5, 40.0, 89.0)),
    ] {
        let start = ground(world, surface, from);
        let walk = route(
            world,
            AreaId::NivalisBasin,
            AgentSize::Humanoid,
            start,
            courtyard,
        );
        assert!(walk.len() > 2, "{name}: the terrain has to be walked round");
    }
    for (name, home, threshold) in [
        ("family home", village(-8.15, -1.0), Vec2::new(-6.4, -1.0)),
        ("workshop", village(-11.55, 8.0), Vec2::new(-9.4, 8.0)),
    ] {
        let home = ground(world, surface, home);
        let walk = route(
            world,
            AreaId::NivalisBasin,
            AgentSize::Humanoid,
            courtyard,
            home,
        );
        let z = doorway_z(&walk, threshold.x);
        assert!(
            (z - threshold.y).abs() < 1.0,
            "{name}: entered at z = {z}, {walk:?}"
        );
        route(
            world,
            AreaId::NivalisBasin,
            AgentSize::Humanoid,
            home,
            courtyard,
        );
    }
}

#[test]
fn interior_routes_reach_every_ground_encounter_from_the_entrance() {
    let mut app = playing_game();
    for (area, landing) in [
        (
            AreaId::OldRelay,
            crate::dungeon::ORIGIN + crate::dungeon::RELAY_LANDING_OFFSET,
        ),
        (
            AreaId::WormNest,
            crate::worm_nest::ORIGIN + crate::worm_nest::INTERIOR_LANDING_LOCAL + Vec3::Y,
        ),
        (
            AreaId::InnCellar,
            crate::inn_cellar::ORIGIN + crate::inn_cellar::HATCH_LANDING_LOCAL + Vec3::Y,
        ),
    ] {
        super::area_instances::prepare_area(&mut app, area);
        let instance = build_area(app.world_mut(), area, LiveRestoreMode::Reentry)
            .expect("the area builds with warm assets");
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
    let surface = instance_of(world, AreaId::NivalisBasin);
    let posts = ground_posts(world, surface);
    assert!(!posts.is_empty(), "Nivalis Basin has ground encounters");
    for (post, size) in posts {
        let goal = ground(world, surface, post);
        route(world, AreaId::NivalisBasin, size, goal, goal);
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
    assert_eq!(generations(&app), 1, "a new run generates Nivalis Basin");
    for visit in 0..2 {
        use_dungeon(&mut app, DungeonTarget::Hatch);
        wait_for_transfer(&mut app, AreaId::OldRelay);
        use_portal(&mut app, ShippedMouth::EXIT);
        wait_for_transfer(&mut app, AreaId::NivalisBasin);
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
    wait_for_transfer(&mut app, AreaId::NivalisBasin);

    let generations = app.world().resource::<NavigationMeshes>().builds();
    assert_eq!(generations, 2, "the relay's mesh was requested");
}

#[test]
fn hostile_guard_paths_around_building_to_reach_player() {
    use crate::{
        combat::ConfirmedHit,
        guard::{GuardPost, OUTPOST_GROUP},
        hostility::Hostility,
        player::{PLAYER_GROUND_OFFSET, PlayerWorldExt as _},
    };

    let mut app = playing_game();
    let surface = instance_of(app.world_mut(), AreaId::NivalisBasin);
    // Inside the family home (within the 12 m outpost defense radius) so the
    // building walls block any straight-line approach from the courtyard guards.
    let target = ground(app.world_mut(), surface, Vec3::new(-8.15, 0.6, -1.0))
        + Vec3::Y * PLAYER_GROUND_OFFSET;
    super::outpost::place_player(&mut app, target);
    app.world_mut()
        .resource_mut::<Hostility>()
        .raise(OUTPOST_GROUP);

    let player = app.world().player_entity();
    let mut cursor = app
        .world()
        .resource::<Messages<ConfirmedHit>>()
        .get_cursor_current();
    let mut reached = false;
    step_until(&mut app, 2_000, |world| {
        reached = reached
            || cursor
                .read(world.resource::<Messages<ConfirmedHit>>())
                .any(|hit| hit.target == player && world.get::<GuardPost>(hit.source).is_some());
        reached
    });
    assert!(
        reached,
        "a hostile guard must path around the building walls to strike the player"
    );
}

fn find_area_cache_file(dir: &std::path::Path, area_slug: &str) -> std::path::PathBuf {
    let matches: Vec<_> = std::fs::read_dir(dir)
        .expect("read temp nav cache")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains(area_slug))
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "expected one cache file matching {area_slug:?}: {matches:?}"
    );
    matches[0].clone()
}

fn game_with_nav_cache(dir: &std::path::Path, assert_default_disabled: bool) -> App {
    let mut app = crate::headless_harness::game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    if assert_default_disabled {
        let meshes = app.world().resource::<NavigationMeshes>();
        assert!(
            !meshes.has_disk_cache() && !meshes.has_shipped_meshes(),
            "tests must not read or write player or shipped navigation meshes"
        );
    }
    app.world_mut()
        .resource_mut::<NavigationMeshes>()
        .use_disk_cache(dir.to_path_buf());
    crate::headless_harness::load_session(&mut app);
    app
}

#[test]
fn saved_meshes_skip_generation_on_relaunch_and_recover_from_corruption() {
    const CLASSES: usize = AgentSize::VARIANTS.len();
    let cache_dir = crate::paths::TempDir::new("plutonian-headless-nav-cache");

    // Launch 1: generate Nivalis Basin and OldRelay meshes and save them to disk.
    let mut first = game_with_nav_cache(cache_dir.path(), true);
    let surface = instance_of(first.world_mut(), AreaId::NivalisBasin);
    let surface_start = ground(first.world_mut(), surface, Vec3::new(-117.0, 40.0, 76.0));
    let surface_goal = ground(
        first.world_mut(),
        surface,
        COURTYARD_AUDITOR_POST.with_y(0.6),
    );
    let surface_route = route(
        first.world_mut(),
        AreaId::NivalisBasin,
        AgentSize::Humanoid,
        surface_start,
        surface_goal,
    );

    power_relay(first.world_mut());
    use_dungeon(&mut first, DungeonTarget::Hatch);
    wait_for_transfer(&mut first, AreaId::OldRelay);
    let relay = instance_of(first.world_mut(), AreaId::OldRelay);
    let relay_start = ground(
        first.world_mut(),
        relay,
        crate::dungeon::ORIGIN + crate::dungeon::RELAY_LANDING_OFFSET,
    );
    let relay_goal_probe = first
        .world_mut()
        .query_filtered::<(&Transform, &AreaMember), With<GroundMovement>>()
        .iter(first.world())
        .filter(|(_, owner)| owner.0 == relay)
        .map(|(pose, _)| pose.translation)
        .min_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.z.total_cmp(&b.z)))
        .expect("OldRelay has a ground encounter");
    let relay_goal = ground(first.world_mut(), relay, relay_goal_probe);
    let relay_route = route(
        first.world_mut(),
        AreaId::OldRelay,
        AgentSize::Humanoid,
        relay_start,
        relay_goal,
    );

    assert_eq!(
        first.world().resource::<NavigationMeshes>().generations(),
        2 * CLASSES
    );
    assert_eq!(first.world().resource::<NavigationMeshes>().disk_loads(), 0);
    drop(first);

    // Launch 2: load both Areas from disk, then confirm transfers and reloads stay in memory.
    let mut second = game_with_nav_cache(cache_dir.path(), false);
    assert_eq!(
        route(
            second.world_mut(),
            AreaId::NivalisBasin,
            AgentSize::Humanoid,
            surface_start,
            surface_goal
        ),
        surface_route
    );
    power_relay(second.world_mut());
    use_dungeon(&mut second, DungeonTarget::Hatch);
    wait_for_transfer(&mut second, AreaId::OldRelay);
    assert_eq!(
        route(
            second.world_mut(),
            AreaId::OldRelay,
            AgentSize::Humanoid,
            relay_start,
            relay_goal
        ),
        relay_route
    );
    use_portal(&mut second, ShippedMouth::EXIT);
    wait_for_transfer(&mut second, AreaId::NivalisBasin);
    crate::headless_harness::load_session(&mut second);

    assert_eq!(
        second.world().resource::<NavigationMeshes>().generations(),
        0
    );
    assert_eq!(
        second.world().resource::<NavigationMeshes>().disk_loads(),
        2 * CLASSES,
        "return transfer and reload must reuse the in-memory cache without re-reading disk"
    );
    drop(second);

    // Launch 3: corrupt only OldRelay's Humanoid file; intact classes load from disk and only
    // the truncated class regenerates (exercising the partial-hit path).
    let relay_file = find_area_cache_file(cache_dir.path(), "old-relay-humanoid");
    let truncated = b"trunc";
    std::fs::write(&relay_file, truncated).expect("truncate OldRelay cache file");

    let mut third = game_with_nav_cache(cache_dir.path(), false);
    power_relay(third.world_mut());
    use_dungeon(&mut third, DungeonTarget::Hatch);
    wait_for_transfer(&mut third, AreaId::OldRelay);
    assert_eq!(
        route(
            third.world_mut(),
            AreaId::OldRelay,
            AgentSize::Humanoid,
            relay_start,
            relay_goal
        ),
        relay_route
    );
    assert_eq!(
        third.world().resource::<NavigationMeshes>().generations(),
        1
    );
    assert_eq!(
        third.world().resource::<NavigationMeshes>().disk_loads(),
        2 * CLASSES - 1
    );
    let repaired_len = std::fs::metadata(&relay_file)
        .expect("stat repaired OldRelay cache file")
        .len();
    assert!(
        repaired_len > u64::try_from(truncated.len()).expect("truncated length fits in u64"),
        "regenerated cache file must replace the truncated stub ({repaired_len} bytes)"
    );
}

/// Replace collider input with `triangles`, standing in for terrain the generator cannot use.
fn feed_generator(app: &mut App, triangles: bevy_rerecast::rerecast::TriMesh) {
    use bevy_rerecast::{NavmeshApp as _, NavmeshSettings};

    app.world_mut().resource_mut::<NavigationMeshes>().isolate();
    app.set_navmesh_backend(move |_: In<NavmeshSettings>| triangles.clone());
}

/// Far too steep to walk on.
/// The generator panics on input narrower than a few body widths, so this is large.
fn unwalkable_triangle() -> bevy_rerecast::rerecast::TriMesh {
    use bevy_rerecast::rerecast::{AreaType, TriMesh};

    TriMesh {
        vertices: vec![Vec3A::ZERO, Vec3A::X * 4.0, Vec3A::new(0.0, 16.0, 4.0)],
        indices: vec![UVec3::new(0, 1, 2)],
        area_types: vec![AreaType::NOT_WALKABLE],
    }
}

fn title_game() -> App {
    use crate::GameState;

    let mut app = crate::headless_harness::game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app
}

#[test]
fn a_generation_error_or_empty_mesh_fails_loading() {
    use crate::{GameState, loading::LoadStatus, world::WorldLayout};
    use bevy_rerecast::rerecast::TriMesh;

    for (case, triangles) in [
        ("generator error", TriMesh::default()),
        ("empty mesh", unwalkable_triangle()),
    ] {
        let mut app = title_game();
        feed_generator(&mut app, triangles);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        step_until(&mut app, 100_000, |world| {
            let state = *world.resource::<State<GameState>>().get();
            assert_ne!(state, GameState::Playing, "{case}");
            state == GameState::Failed
        });
        let error = app.world().resource::<LoadStatus>().error.clone();
        assert!(
            error
                .as_ref()
                .is_some_and(|text| text.contains("navigation")),
            "{case}: {error:?}"
        );
        // A failed mesh is not kept, so a later build asks again.
        assert_eq!(
            app.world().resource::<NavigationMeshes>().archipelago(
                WorldLayout::Campaign,
                AreaId::NivalisBasin,
                AgentSize::Humanoid
            ),
            None,
            "{case}"
        );
    }
}

/// Spawn a grounded `NpcRoute` walker on open courtyard ground.
fn spawn_courtyard_walker(app: &mut App, surface: Entity) -> (Entity, Vec3) {
    const HEIGHT_M: f32 = 1.66;
    const SOLE_CLEARANCE_M: f32 = 0.035;
    let radius = crate::player::PLUTONIAN_COLLIDER_RADIUS_M;
    let start = ground(app.world_mut(), surface, COURTYARD_AUDITOR_POST.with_y(0.6));
    let goal = ground(
        app.world_mut(),
        surface,
        COURTYARD_AUDITOR_POST.with_y(0.6) + Vec3::new(0.0, 0.0, 4.0),
    );
    let entity = app
        .world_mut()
        .spawn((
            crate::npc_route::NpcRoute::new(
                AreaId::NivalisBasin,
                vec![crate::npc_route::RouteStop::new(goal.xz(), Vec3::Z, 1.0)],
            ),
            crate::crossing::village::travel(),
            crate::player::NpcGait::Idle,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::compound(vec![(
                Vec3::Y * (HEIGHT_M * 0.5 + SOLE_CLEARANCE_M),
                Quat::IDENTITY,
                Collider::capsule(radius, HEIGHT_M - 2.0 * radius),
            )]),
            Transform::from_translation(start),
        ))
        .id();
    (entity, start)
}

const GUARD_PROOF_HEALTH: f64 = 1.0e6;

#[test]
fn guard_pursuit_and_civilian_returns_progress_under_a_tight_path_budget() {
    use crate::{
        combat::{ConfirmedHit, Hit},
        guard::{GuardPost, OUTPOST_GROUP},
        hostility::Hostility,
        navigation::{PathPriority, PathQueue},
        npc_flight::FleeState,
        npc_route::NpcRoute,
        player::{PLAYER_GROUND_OFFSET, PlayerWorldExt as _},
    };

    let mut app = playing_game();
    // Tighten the shared budget so civilian route/return and guard pursuit compete.
    app.world_mut().resource_mut::<PathQueue>().set_budget(1);
    app.world_mut().resource_mut::<PathQueue>().reset_stats();
    let surface = instance_of(app.world_mut(), AreaId::NivalisBasin);
    let target = ground(app.world_mut(), surface, Vec3::new(-8.15, 0.6, -1.0))
        + Vec3::Y * PLAYER_GROUND_OFFSET;
    super::outpost::place_player(&mut app, target);
    app.world_mut()
        .resource_mut::<Hostility>()
        .raise(OUTPOST_GROUP);

    let player = app.world().player_entity();
    // Outlast the guard: losing the fight would freeze the civilian before it heads home.
    app.world_mut()
        .entity_mut(player)
        .insert(crate::combat::Health::new(GUARD_PROOF_HEALTH));
    // Pick a peaceful civilian to flee/return (Observable) and a nearby ground walker
    // in Nivalis Basin (Routine) so all three priority tiers compete under budget 1.
    let mut fleeing_candidates: Vec<(Entity, Vec3)> = app
        .world_mut()
        .query_filtered::<(Entity, &Transform, &FleeState), (Without<GuardPost>, Without<NpcRoute>)>()
        .iter(app.world())
        .filter(|(_, _, flee)| flee.can_talk())
        .map(|(entity, pose, _)| (entity, pose.translation))
        .collect();
    fleeing_candidates.sort_by(|a, b| {
        a.1.xz()
            .distance_squared(target.xz())
            .total_cmp(&b.1.xz().distance_squared(target.xz()))
    });
    assert!(!fleeing_candidates.is_empty(), "a peaceful civilian exists");
    let (fleeing, fleeing_home) = fleeing_candidates[0];
    app.world_mut().write_message(Hit {
        source: player,
        target: fleeing,
        damage: 1,
        contact: None,
    });
    // Wait until the hit puts the civilian into flight, then move it past safe distance
    // so it enters Returning and must plan an Observable route back home.
    step_until(&mut app, 10, |world| {
        world
            .get::<FleeState>(fleeing)
            .is_some_and(|flee| !flee.can_talk())
    });
    let away = ground(
        app.world_mut(),
        surface,
        fleeing_home + Vec3::new(12.0, 1.0, 0.0),
    );
    app.world_mut()
        .get_mut::<Transform>(fleeing)
        .expect("fleeing pose")
        .translation = away;

    let (walker, walker_start) = spawn_courtyard_walker(&mut app, surface);

    let mut cursor = app
        .world()
        .resource::<Messages<ConfirmedHit>>()
        .get_cursor_current();
    let mut guard_hit = false;
    let mut max_dispatched = 0;
    let mut walker_moved = false;
    let mut observable_done = false;
    for _ in 0..2_500 {
        app.update();
        let world = app.world();
        let stats = world.resource::<PathQueue>().stats();
        max_dispatched = max_dispatched.max(stats.last_dispatched);
        observable_done = observable_done || stats.completed_for(PathPriority::Observable) >= 1;
        walker_moved = walker_moved
            || world
                .get::<Transform>(walker)
                .is_some_and(|pose| pose.translation.xz().distance(walker_start.xz()) > 0.5);
        guard_hit = guard_hit
            || cursor
                .read(world.resource::<Messages<ConfirmedHit>>())
                .any(|hit| hit.target == player && world.get::<GuardPost>(hit.source).is_some());
        if guard_hit && walker_moved && observable_done {
            break;
        }
    }
    let stats = app.world().resource::<PathQueue>().stats();
    let walker_pos = app.world().get::<Transform>(walker).map(|t| t.translation);
    let flee_pos = app.world().get::<Transform>(fleeing).map(|t| t.translation);
    let flee_can_talk = app
        .world()
        .get::<FleeState>(fleeing)
        .map(FleeState::can_talk);
    assert!(
        guard_hit,
        "guard must still reach the player under budget 1 (stats={stats:?})"
    );
    assert!(
        walker_moved,
        "routine route walker must still progress under budget 1 (start={walker_start}, pos={walker_pos:?}, stats={stats:?})"
    );
    assert!(
        max_dispatched <= 1,
        "every fixed tick must respect the configured budget: max_dispatched={max_dispatched}"
    );
    assert!(
        stats.completed_for(PathPriority::Combat) >= 1,
        "guard pursuit used combat priority: {stats:?}"
    );
    assert!(
        stats.completed_for(PathPriority::Routine) >= 1,
        "route walker used routine priority: {stats:?}"
    );
    assert!(
        stats.completed_for(PathPriority::Observable) >= 1,
        "fleeing civilian return used observable priority (flee_pos={flee_pos:?}, can_talk={flee_can_talk:?}, stats={stats:?})"
    );
}

#[test]
fn transfer_invalidates_pending_path_requests() {
    use crate::navigation::PathQueue;

    let mut app = playing_game();
    power_relay(app.world_mut());
    // Hold the budget at 0 so the walker's route request stays pending until the transfer.
    // Spawn a dedicated walker rather than borrowing a shipped civilian: the first
    // `FleeState` entity may be a stationary speaker with no `GroundMovement`, which
    // `walk_routes` never processes, so its route would never be submitted.
    app.world_mut().resource_mut::<PathQueue>().set_budget(0);
    let surface = instance_of(app.world_mut(), AreaId::NivalisBasin);
    let (_walker, _start) = spawn_courtyard_walker(&mut app, surface);
    step_until(&mut app, 20, |world| {
        world.resource::<PathQueue>().pending_len() > 0
    });
    let before = app.world().resource::<PathQueue>().stats().invalidated;
    use_dungeon(&mut app, DungeonTarget::Hatch);
    // Entering Transferring clears the queue, and no follower systems run in that
    // state, so the cleared queue stays empty until arrival. After arrival the
    // surviving walker legitimately resubmits, so pending length is only
    // meaningful here.
    step_until(&mut app, 20, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Transferring
    });
    let queue = app.world().resource::<PathQueue>();
    assert_eq!(
        queue.pending_len(),
        0,
        "Area transfer must clear pending requests"
    );
    assert!(
        queue.stats().invalidated > before,
        "pending request must be recorded as invalidated on transfer"
    );
    wait_for_transfer(&mut app, AreaId::OldRelay);
    assert!(
        app.world().resource::<PathQueue>().stats().invalidated > before,
        "pending request must stay recorded as invalidated after arrival"
    );
}

#[test]
fn failed_transfer_allows_pending_followers_to_resubmit_and_walk() {
    use crate::{dialogue::Dialogue, navigation::PathQueue};

    let mut app = playing_game();
    power_relay(app.world_mut());
    app.world_mut().resource_mut::<NavigationMeshes>().isolate();
    app.set_navmesh_backend(|_: In<NavmeshSettings>| TriMesh::default());
    app.world_mut().resource_mut::<PathQueue>().set_budget(0);

    let surface = instance_of(app.world_mut(), AreaId::NivalisBasin);
    let (walker, start) = spawn_courtyard_walker(&mut app, surface);
    step_until(&mut app, 20, |world| {
        world.resource::<PathQueue>().pending_len() > 0
    });
    let before = app.world().resource::<PathQueue>().stats().invalidated;

    // A failed transfer returns to the intact source Area after clearing PathQueue.
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    // Dismiss the transfer-failure notice so route walking resumes.
    app.world_mut().resource_mut::<Dialogue>().clear();
    assert!(
        app.world().get::<Transform>(walker).is_some(),
        "source-area walker stays resident after failed transfer"
    );
    assert!(
        app.world().resource::<PathQueue>().stats().invalidated > before,
        "failed transfer must invalidate queued requests"
    );

    // Restoring budget must let the unchanged-goal walker resubmit and actually move.
    app.world_mut().resource_mut::<PathQueue>().set_budget(2);
    let mut moved = false;
    for _ in 0..300 {
        app.update();
        if app
            .world()
            .get::<Transform>(walker)
            .is_some_and(|pose| pose.translation.xz().distance(start.xz()) > 0.5)
        {
            moved = true;
            break;
        }
    }
    let stats = app.world().resource::<PathQueue>().stats();
    let pos = app.world().get::<Transform>(walker).map(|t| t.translation);
    let pending = app.world().resource::<PathQueue>().pending_len();
    assert!(
        moved,
        "walker did not move after failed transfer: start={start}, pos={pos:?}, pending={pending}, stats={stats:?}"
    );
}

#[test]
fn prebuilt_meshes_verify_every_area_and_reject_missing_stale_or_corrupt_files() {
    use crate::world::WorldLayout;

    let shipped_dir = crate::paths::TempDir::new("plutonian-prebuilt-nav");
    let built = crate::navmesh::build(shipped_dir.path(), false).expect("build prebuilt navmeshes");
    assert!(!built.files.is_empty());
    assert_eq!(built.generated, built.files.len());
    assert_eq!(built.reused, 0);
    assert_eq!(built.pruned, 0);
    for entry in &built.files {
        assert_eq!(entry.fingerprint_hex.len(), 64, "{}", entry.file_name);
        assert!(entry.bytes > 0, "{}", entry.file_name);
    }

    // Rebuilding reuses fresh meshes and prunes obsolete .nav files.
    let obsolete = shipped_dir.path().join("campaign-obsolete-humanoid.nav");
    std::fs::write(&obsolete, b"stale").expect("write obsolete nav file");
    let rebuilt = crate::navmesh::build(shipped_dir.path(), false).expect("rebuild navmeshes");
    assert_eq!(rebuilt.generated, 0);
    assert_eq!(rebuilt.reused, built.files.len());
    assert_eq!(rebuilt.pruned, 1);
    assert!(!obsolete.exists());

    let verified = crate::navmesh::verify(shipped_dir.path()).expect("verify prebuilt navmeshes");
    assert_eq!(verified.files.len(), built.files.len());
    assert!(verified.areas > 0);

    let target_name = crate::navigation::file_name(
        WorldLayout::Campaign,
        AreaId::NivalisBasin,
        AgentSize::Humanoid,
    );
    let target_path = shipped_dir.path().join(&target_name);
    let valid_bytes = std::fs::read(&target_path).expect("read valid prebuilt mesh");

    let mut corrupt_payload = valid_bytes.clone();
    let last = corrupt_payload.len() - 1;
    corrupt_payload[last] ^= 1;
    let mut stale_fingerprint = valid_bytes.clone();
    stale_fingerprint[12] ^= 1;

    for (name, content) in [
        ("corrupt payload", corrupt_payload),
        ("stale fingerprint", stale_fingerprint),
    ] {
        std::fs::write(&target_path, content).expect("write broken prebuilt mesh");
        assert!(
            crate::navmesh::verify(shipped_dir.path()).is_err(),
            "verify must reject {name}"
        );
    }

    std::fs::remove_file(&target_path).expect("remove shipped mesh");
    let missing_err =
        crate::navmesh::verify(shipped_dir.path()).expect_err("missing mesh rejected");
    assert!(missing_err.contains(&target_name), "{missing_err}");
    std::fs::write(&target_path, &valid_bytes).expect("restore shipped mesh");

    let extra_name = "campaign-extra-humanoid.nav";
    let extra_path = shipped_dir.path().join(extra_name);
    std::fs::write(&extra_path, b"extra").expect("write extra nav file");
    let extra_err = crate::navmesh::verify(shipped_dir.path()).expect_err("extra file rejected");
    assert!(extra_err.contains(extra_name), "{extra_err}");
    std::fs::remove_file(&extra_path).expect("remove extra nav file");

    // Corrupting one shipped file falls back to generation into the player cache.
    let cache_dir = crate::paths::TempDir::new("plutonian-prebuilt-fallback-cache");
    let stub = b"trunc";
    std::fs::write(&target_path, stub).expect("corrupt shipped humanoid mesh");
    let mut app = crate::headless_harness::game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    app.insert_resource(NavigationMeshes::with_stores(
        Some(shipped_dir.path().to_path_buf()),
        Some(cache_dir.path().to_path_buf()),
    ));
    crate::headless_harness::load_session(&mut app);
    let meshes = app.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), AgentSize::VARIANTS.len() - 1);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), 1);
    assert!(cache_dir.path().join(&target_name).is_file());
    assert_eq!(
        std::fs::read(&target_path).expect("shipped mesh unchanged"),
        stub
    );
}
