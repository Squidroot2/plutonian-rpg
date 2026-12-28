//! Meshes built from small geometry, and generation that fails.

use crate::{
    navigation::{
        AgentSize, FollowOutcome, Navigation, NavigationMeshes, NavigationPlugin, PathError,
        PathFollower, PathKey, PathPriority, PathQueue, PathSlot,
    },
    terrain::{MAX_GROUND_STEP, MIN_WALKABLE_NORMAL_Y},
    test_app::{STEP, base_app, finish_app, step_until},
    world::{AreaId, AreaInstance, AreaMember, AreaTerrain, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use bevy_rerecast::NavmeshSettings;
use strum::VariantArray;

/// Thick enough that nothing reaches a floor's underside.
const SLAB_M: f32 = 1.0;
const HALF_M: f32 = 6.0;

#[derive(Clone, Copy)]
struct Block {
    center: Vec3,
    size: Vec3,
    rotation: Quat,
}

/// A floor spanning `x` and the whole test depth, with its walkable face at `top`.
fn floor(from_x: f32, to_x: f32, top: f32) -> Block {
    Block {
        center: Vec3::new((from_x + to_x) * 0.5, top - SLAB_M * 0.5, 0.0),
        size: Vec3::new(to_x - from_x, SLAB_M, HALF_M * 2.0),
        rotation: Quat::IDENTITY,
    }
}

/// A wall along x at z = 0.
fn wall(from_x: f32, to_x: f32) -> Block {
    Block {
        center: Vec3::new((from_x + to_x) * 0.5, 1.5, 0.0),
        size: Vec3::new(to_x - from_x, 3.0, 0.3),
        rotation: Quat::IDENTITY,
    }
}

/// A ramp rising `rise` from the floor edge at x = 0, and the platform it reaches.
fn ramp(rise: f32, angle: f32) -> [Block; 3] {
    let run = rise / angle.tan();
    let rotation = Quat::from_rotation_z(angle);
    let thickness = 0.2;
    let slope = Block {
        center: Vec3::new(run, rise, 0.0) * 0.5 - rotation * Vec3::Y * thickness * 0.5,
        size: Vec3::new(run.hypot(rise), thickness, HALF_M),
        rotation,
    };
    [floor(-HALF_M, 0.0, 0.0), slope, floor(run, run + 4.0, rise)]
}

fn mesh_app(blocks: &[Block]) -> App {
    mesh_app_with_cache(blocks, None, None)
}

fn mesh_app_with_cache(
    blocks: &[Block],
    cache_dir: Option<&std::path::Path>,
    settings_override: Option<fn(&mut NavmeshSettings)>,
) -> App {
    mesh_app_with_stores(blocks, None, cache_dir, settings_override)
}

fn mesh_app_with_stores(
    blocks: &[Block],
    shipped_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
    settings_override: Option<fn(&mut NavmeshSettings)>,
) -> App {
    let mut app = base_app(STEP);
    app.insert_resource(WorldLayout::SmokeArena)
        .add_plugins(NavigationPlugin);
    if shipped_dir.is_some() || cache_dir.is_some() || settings_override.is_some() {
        let mut cache = app.world_mut().resource_mut::<NavigationMeshes>();
        if let Some(dir) = shipped_dir {
            cache.use_shipped_meshes(dir.to_path_buf());
        }
        if let Some(dir) = cache_dir {
            cache.use_disk_cache(dir.to_path_buf());
        }
        if let Some(override_fn) = settings_override {
            cache.override_settings(override_fn);
        }
    }
    let instance = app.world_mut().spawn_empty().id();
    for block in blocks {
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(block.size.x, block.size.y, block.size.z),
            Transform::from_translation(block.center).with_rotation(block.rotation),
            AreaTerrain,
            AreaMember(instance),
        ));
    }
    finish_app(&mut app, 3);
    app.world_mut()
        .entity_mut(instance)
        .insert(AreaInstance::awaiting_navigation(AreaId::NivalisBasin));
    step_until(&mut app, 100_000, |world| {
        let built = world
            .get::<AreaInstance>(instance)
            .expect("the staged instance stays");
        assert_eq!(built.navigation_error(), None);
        built.ready()
    });
    app
}

fn path(app: &mut App, start: Vec3, goal: Vec3) -> Result<Vec<Vec3>, PathError> {
    path_for(app, AgentSize::Humanoid, start, goal)
}

fn path_for(
    app: &mut App,
    size: AgentSize,
    start: Vec3,
    goal: Vec3,
) -> Result<Vec<Vec3>, PathError> {
    app.world_mut()
        .run_system_once(move |navigation: Navigation| {
            navigation.find_path(AreaId::NivalisBasin, size, start, goal)
        })
        .expect("the query system runs")
}

/// Where the walk from `start` first crosses z = 0.
fn crossing_x(start: Vec3, corners: &[Vec3]) -> f32 {
    std::iter::once(start)
        .chain(corners.iter().copied())
        .zip(corners.iter().copied())
        .find(|(from, to)| from.z.signum() != to.z.signum())
        .map(|(from, to)| from.lerp(to, from.z / (from.z - to.z)).x)
        .expect("the walk reaches the far side")
}

#[test]
fn walls_and_doorways_shape_the_route() {
    let start = Vec3::new(-3.0, 0.0, -3.0);
    let goal = Vec3::new(-3.0, 0.0, 3.0);
    let ground = floor(-HALF_M, HALF_M, 0.0);

    let mut detour = mesh_app(&[ground, wall(-HALF_M, 3.0)]);
    let corners = path(&mut detour, start, goal).expect("a way round the wall");
    assert!(crossing_x(start, &corners) > 3.0, "{corners:?}");
    assert!(
        corners.last().expect("a goal").distance(goal) < 0.5,
        "{corners:?}"
    );
    let owner = detour.world_mut().spawn_empty().id();
    let key = PathKey::new(owner, PathSlot::Route);
    let mut follower = PathFollower::new(AgentSize::Humanoid);
    let first = {
        let mut queue = detour.world_mut().resource_mut::<PathQueue>();
        follower.follow(
            &mut queue,
            key,
            AreaId::NivalisBasin,
            PathPriority::Routine,
            start,
            goal,
            0.1,
            Some(WorldLayout::SmokeArena),
        )
    };
    assert_eq!(first, FollowOutcome::Pending);
    detour
        .world_mut()
        .run_system_once(super::queue::dispatch_path_requests)
        .expect("the dispatcher runs");
    let resolved = {
        let mut queue = detour.world_mut().resource_mut::<PathQueue>();
        let outcome = follower.follow(
            &mut queue,
            key,
            AreaId::NivalisBasin,
            PathPriority::Routine,
            start,
            goal,
            0.1,
            Some(WorldLayout::SmokeArena),
        );
        follower.clear_in(&mut queue);
        outcome
    };
    assert_eq!(
        resolved,
        FollowOutcome::Corner(*corners.first().expect("a corner"))
    );

    let mut doorway = mesh_app(&[ground, wall(-HALF_M, -0.7), wall(0.7, HALF_M)]);
    let corners = path(&mut doorway, start, goal).expect("a way through the doorway");
    assert!(crossing_x(start, &corners).abs() < 0.7, "{corners:?}");

    let gap = AgentSize::Humanoid.radius_m() * 0.75;
    let mut narrow = mesh_app(&[ground, wall(-HALF_M, -gap), wall(gap, HALF_M)]);
    assert_eq!(path(&mut narrow, start, goal), Err(PathError::NoRoute));

    // A gap only the smaller body fits, and a way round at the far end.
    let gap = AgentSize::Large.radius_m() * 0.9;
    let mut choice = mesh_app(&[ground, wall(-HALF_M, -gap), wall(gap, 3.0)]);
    let corners = path(&mut choice, start.with_x(0.0), goal.with_x(0.0)).expect("the gap");
    assert!(
        crossing_x(start.with_x(0.0), &corners).abs() < gap,
        "{corners:?}"
    );
    let corners = path_for(
        &mut choice,
        AgentSize::Large,
        start.with_x(0.0),
        goal.with_x(0.0),
    )
    .expect("the way round");
    assert!(crossing_x(start.with_x(0.0), &corners) > 3.0, "{corners:?}");
}

#[test]
fn steps_and_slopes_follow_the_ground_movement_limits() {
    let start = Vec3::new(-3.0, 0.0, 0.0);
    for (height, walkable) in [(MAX_GROUND_STEP, true), (MAX_GROUND_STEP + 0.15, false)] {
        let mut app = mesh_app(&[floor(-HALF_M, 0.0, 0.0), floor(0.0, HALF_M, height)]);
        let route = path(&mut app, start, Vec3::new(3.0, height, 0.0));
        assert_eq!(route.is_ok(), walkable, "step of {height}: {route:?}");
        if !walkable {
            assert_eq!(route, Err(PathError::NoRoute));
        }
    }

    let limit = MIN_WALKABLE_NORMAL_Y.acos();
    let margin = 3_f32.to_radians();
    let rise = 2.0;
    for (angle, walkable) in [(limit - margin, true), (limit + margin, false)] {
        let mut app = mesh_app(&ramp(rise, angle));
        let goal = Vec3::new(rise / angle.tan() + 2.0, rise, 0.0);
        let route = path(&mut app, start, goal);
        assert_eq!(route.is_ok(), walkable, "slope of {angle}: {route:?}");
        if !walkable {
            assert_eq!(route, Err(PathError::NoRoute));
        }
    }
}

#[test]
fn floors_and_islands_stay_separate() {
    let start = Vec3::new(-3.0, 0.0, 0.0);
    let below = Vec3::new(3.0, 0.0, 0.0);
    let storey = 3.0;
    let upper = Block {
        center: Vec3::new(0.0, storey - 0.1, 0.0),
        size: Vec3::new(HALF_M * 2.0, 0.2, HALF_M * 2.0),
        rotation: Quat::IDENTITY,
    };
    let mut stacked = mesh_app(&[floor(-HALF_M, HALF_M, 0.0), upper]);
    let corners = path(&mut stacked, start, below).expect("the lower floor is walkable");
    assert!(
        corners.iter().all(|corner| corner.y < storey * 0.5),
        "{corners:?}"
    );
    assert_eq!(
        path(&mut stacked, start, below.with_y(storey)),
        Err(PathError::NoRoute),
        "the goal upstairs stays upstairs"
    );
    assert_eq!(
        path(&mut stacked, start, below.with_y(storey * 0.5)),
        Err(PathError::OffMesh),
        "a point between floors belongs to neither"
    );

    let mut islands = mesh_app(&[floor(-HALF_M, -1.0, 0.0), floor(1.0, HALF_M, 0.0)]);
    assert_eq!(path(&mut islands, start, below), Err(PathError::NoRoute));
    assert_eq!(
        path(&mut islands, start, Vec3::new(HALF_M * 3.0, 0.0, 0.0)),
        Err(PathError::OffMesh)
    );
}

fn allow_higher_step(settings: &mut NavmeshSettings) {
    settings.walkable_climb += 0.25;
}

#[test]
fn disk_cache_invalidates_on_terrain_or_setting_change_and_tolerates_write_failure() {
    const CLASSES: usize = AgentSize::VARIANTS.len();
    let dir = crate::paths::TempDir::new("plutonian-nav-reuse");
    let start = Vec3::new(-3.0, 0.0, -3.0);
    let goal = Vec3::new(-3.0, 0.0, 3.0);
    let ground = floor(-HALF_M, HALF_M, 0.0);
    let doorway_blocks = [ground, wall(-HALF_M, -0.7), wall(0.7, HALF_M)];
    let reversed_blocks = [doorway_blocks[2], doorway_blocks[1], doorway_blocks[0]];

    let mut cold = mesh_app_with_cache(&doorway_blocks, Some(dir.path()), None);
    let cold_cache = cold.world().resource::<NavigationMeshes>();
    assert_eq!(cold_cache.generations(), CLASSES);
    assert_eq!(cold_cache.disk_loads(), 0);
    for &size in AgentSize::VARIANTS {
        let cache_file = super::disk::file_path(
            dir.path(),
            WorldLayout::SmokeArena,
            AreaId::NivalisBasin,
            size,
        );
        assert!(
            cache_file.is_file(),
            "cold run must persist the .nav file for {size:?}"
        );
    }
    let route_a = path(&mut cold, start, goal).expect("a route through the doorway");
    assert!(crossing_x(start, &route_a).abs() < 0.7, "{route_a:?}");

    let mut warm = mesh_app_with_cache(&reversed_blocks, Some(dir.path()), None);
    let warm_cache = warm.world().resource::<NavigationMeshes>();
    assert_eq!(warm_cache.generations(), 0);
    assert_eq!(warm_cache.disk_loads(), CLASSES);
    assert_eq!(path(&mut warm, start, goal), Ok(route_a));

    let changed_blocks = [ground, wall(-HALF_M, 3.0)];
    let mut changed = mesh_app_with_cache(&changed_blocks, Some(dir.path()), None);
    let changed_cache = changed.world().resource::<NavigationMeshes>();
    assert_eq!(changed_cache.generations(), CLASSES);
    assert_eq!(changed_cache.disk_loads(), 0);
    let detour_route = path(&mut changed, start, goal).expect("a detour around the changed wall");
    assert!(crossing_x(start, &detour_route) > 3.0, "{detour_route:?}");

    let step_dir = crate::paths::TempDir::new("plutonian-nav-settings");
    let step_height = MAX_GROUND_STEP + 0.15;
    let step_blocks = [floor(-HALF_M, 0.0, 0.0), floor(0.0, HALF_M, step_height)];
    let step_start = Vec3::new(-3.0, 0.0, 0.0);
    let step_goal = Vec3::new(3.0, step_height, 0.0);
    let mut blocked = mesh_app_with_cache(&step_blocks, Some(step_dir.path()), None);
    assert_eq!(
        blocked.world().resource::<NavigationMeshes>().generations(),
        CLASSES
    );
    assert_eq!(
        blocked.world().resource::<NavigationMeshes>().disk_loads(),
        0
    );
    assert_eq!(
        path(&mut blocked, step_start, step_goal),
        Err(PathError::NoRoute)
    );

    let mut higher_climb =
        mesh_app_with_cache(&step_blocks, Some(step_dir.path()), Some(allow_higher_step));
    assert_eq!(
        higher_climb
            .world()
            .resource::<NavigationMeshes>()
            .generations(),
        CLASSES
    );
    assert_eq!(
        higher_climb
            .world()
            .resource::<NavigationMeshes>()
            .disk_loads(),
        0
    );
    assert!(path(&mut higher_climb, step_start, step_goal).is_ok());

    // A regular file standing in for the cache directory makes persistence fail; play continues.
    let unwritable = dir.path().join("not-a-directory");
    std::fs::write(&unwritable, b"blocker").expect("create blocker file");
    let mut uncached = mesh_app_with_cache(&doorway_blocks, Some(&unwritable), None);
    assert_eq!(
        uncached
            .world()
            .resource::<NavigationMeshes>()
            .generations(),
        CLASSES
    );
    assert_eq!(
        uncached.world().resource::<NavigationMeshes>().disk_loads(),
        0
    );
    assert!(path(&mut uncached, start, goal).is_ok());
}

#[test]
fn shipped_meshes_take_precedence_and_reject_changed_terrain_settings_or_corruption() {
    const CLASSES: usize = AgentSize::VARIANTS.len();
    let shipped = crate::paths::TempDir::new("plutonian-nav-shipped");
    let player_cache = crate::paths::TempDir::new("plutonian-nav-player-cache");
    let empty_cache = crate::paths::TempDir::new("plutonian-nav-empty-cache");
    let start = Vec3::new(-3.0, 0.0, -3.0);
    let goal = Vec3::new(-3.0, 0.0, 3.0);
    let ground = floor(-HALF_M, HALF_M, 0.0);
    let doorway_blocks = [ground, wall(-HALF_M, -0.7), wall(0.7, HALF_M)];

    let mut seed_shipped = mesh_app_with_stores(&doorway_blocks, None, Some(shipped.path()), None);
    let expected_route = path(&mut seed_shipped, start, goal).expect("doorway route");
    let _seed_cache = mesh_app_with_stores(&doorway_blocks, None, Some(player_cache.path()), None);

    // Shipped meshes load without touching or populating an empty player cache.
    let mut from_shipped = mesh_app_with_stores(
        &doorway_blocks,
        Some(shipped.path()),
        Some(empty_cache.path()),
        None,
    );
    let meshes = from_shipped.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), CLASSES);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), 0);
    assert_eq!(path(&mut from_shipped, start, goal), Ok(expected_route));
    assert_eq!(
        std::fs::read_dir(empty_cache.path())
            .expect("read empty cache")
            .count(),
        0
    );

    // Shipped takes precedence even when the player cache also has valid meshes.
    let precedence = mesh_app_with_stores(
        &doorway_blocks,
        Some(shipped.path()),
        Some(player_cache.path()),
        None,
    );
    let meshes = precedence.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), CLASSES);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), 0);

    // A corrupt shipped mesh falls back to the player cache, then generation (writing only cache).
    let shipped_humanoid = super::disk::file_path(
        shipped.path(),
        WorldLayout::SmokeArena,
        AreaId::NivalisBasin,
        AgentSize::Humanoid,
    );
    let cache_humanoid = super::disk::file_path(
        player_cache.path(),
        WorldLayout::SmokeArena,
        AreaId::NivalisBasin,
        AgentSize::Humanoid,
    );
    let original_humanoid = std::fs::read(&shipped_humanoid).expect("read valid shipped mesh");
    let stub = b"corrupt";
    std::fs::write(&shipped_humanoid, stub).expect("corrupt shipped humanoid mesh");

    let fallback_cache = mesh_app_with_stores(
        &doorway_blocks,
        Some(shipped.path()),
        Some(player_cache.path()),
        None,
    );
    let meshes = fallback_cache.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), CLASSES - 1);
    assert_eq!(meshes.disk_loads(), 1);
    assert_eq!(meshes.generations(), 0);

    std::fs::remove_file(&cache_humanoid).expect("remove cached humanoid mesh");
    let mut fallback_gen = mesh_app_with_stores(
        &doorway_blocks,
        Some(shipped.path()),
        Some(player_cache.path()),
        None,
    );
    let meshes = fallback_gen.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), CLASSES - 1);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), 1);
    assert!(path(&mut fallback_gen, start, goal).is_ok());
    assert!(
        cache_humanoid.is_file(),
        "generated mesh saved to player cache"
    );
    assert_eq!(
        std::fs::read(&shipped_humanoid).expect("shipped mesh stays untouched"),
        stub
    );

    // A missing shipped mesh falls back safely and writes only to player cache.
    std::fs::remove_file(&shipped_humanoid).expect("remove shipped humanoid mesh");
    std::fs::remove_file(&cache_humanoid).expect("remove cached humanoid mesh");
    let missing_shipped = mesh_app_with_stores(
        &doorway_blocks,
        Some(shipped.path()),
        Some(player_cache.path()),
        None,
    );
    let meshes = missing_shipped.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), CLASSES - 1);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), 1);
    assert!(!shipped_humanoid.exists());
    assert!(cache_humanoid.is_file());

    // Changed terrain rejects shipped meshes and generates from the new geometry.
    std::fs::write(&shipped_humanoid, &original_humanoid).expect("restore shipped humanoid mesh");
    let changed_blocks = [ground, wall(-HALF_M, 3.0)];
    let mut changed_terrain = mesh_app_with_stores(
        &changed_blocks,
        Some(shipped.path()),
        Some(empty_cache.path()),
        None,
    );
    let meshes = changed_terrain.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), 0);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), CLASSES);
    let detour = path(&mut changed_terrain, start, goal).expect("detour route");
    assert!(crossing_x(start, &detour) > 3.0, "{detour:?}");

    // Changed settings reject shipped meshes and generate with the new settings.
    let step_shipped = crate::paths::TempDir::new("plutonian-nav-step-shipped");
    let step_cache = crate::paths::TempDir::new("plutonian-nav-step-cache");
    let step_height = MAX_GROUND_STEP + 0.15;
    let step_blocks = [floor(-HALF_M, 0.0, 0.0), floor(0.0, HALF_M, step_height)];
    let _seed_step = mesh_app_with_stores(&step_blocks, None, Some(step_shipped.path()), None);
    let mut changed_settings = mesh_app_with_stores(
        &step_blocks,
        Some(step_shipped.path()),
        Some(step_cache.path()),
        Some(allow_higher_step),
    );
    let meshes = changed_settings.world().resource::<NavigationMeshes>();
    assert_eq!(meshes.shipped_loads(), 0);
    assert_eq!(meshes.disk_loads(), 0);
    assert_eq!(meshes.generations(), CLASSES);
    assert!(
        path(
            &mut changed_settings,
            Vec3::new(-3.0, 0.0, 0.0),
            Vec3::new(3.0, step_height, 0.0),
        )
        .is_ok()
    );
}
