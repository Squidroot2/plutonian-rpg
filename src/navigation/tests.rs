//! Meshes built from small geometry, and generation that fails.

use super::{AgentSize, Navigation, NavigationMeshes, NavigationPlugin, PathError, PathFollower};
use crate::{
    GameState,
    headless_harness::{STEP, step_until},
    loading::LoadStatus,
    terrain::{MAX_GROUND_STEP, MIN_WALKABLE_NORMAL_Y},
    test_app::{base_app, finish_app},
    world::{Area, AreaInstance, AreaMember, AreaTerrain, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use bevy_rerecast::{
    NavmeshApp as _, NavmeshSettings,
    rerecast::{AreaType, TriMesh},
};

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
    let mut app = base_app(STEP);
    app.insert_resource(WorldLayout::SmokeArena)
        .add_plugins(NavigationPlugin);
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
        .insert(AreaInstance::awaiting_navigation(Area::Surface));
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
    app.world_mut()
        .run_system_once(move |navigation: Navigation| {
            navigation.find_path(Area::Surface, AgentSize::Humanoid, start, goal)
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
    let next = detour
        .world_mut()
        .run_system_once(move |navigation: Navigation| {
            let mut follower = PathFollower::new(AgentSize::Humanoid);
            let next = follower.follow(&navigation, Area::Surface, start, goal, 0.1);
            follower.clear();
            next
        })
        .expect("the query system runs");
    assert_eq!(next, Ok(corners.first().copied()));

    let mut doorway = mesh_app(&[ground, wall(-HALF_M, -0.7), wall(0.7, HALF_M)]);
    let corners = path(&mut doorway, start, goal).expect("a way through the doorway");
    assert!(crossing_x(start, &corners).abs() < 0.7, "{corners:?}");

    let gap = AgentSize::Humanoid.radius_m() * 0.75;
    let mut narrow = mesh_app(&[ground, wall(-HALF_M, -gap), wall(gap, HALF_M)]);
    assert_eq!(path(&mut narrow, start, goal), Err(PathError::NoRoute));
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

/// Replace collider input with `triangles`, standing in for terrain the generator cannot use.
fn feed_generator(app: &mut App, triangles: TriMesh) {
    app.world_mut().resource_mut::<NavigationMeshes>().isolate();
    app.set_navmesh_backend(move |_: In<NavmeshSettings>| triangles.clone());
}

/// Far too steep to walk on.
/// The generator panics on input narrower than a few body widths, so this is large.
fn unwalkable_triangle() -> TriMesh {
    TriMesh {
        vertices: vec![Vec3A::ZERO, Vec3A::X * 4.0, Vec3A::new(0.0, 16.0, 4.0)],
        indices: vec![UVec3::new(0, 1, 2)],
        area_types: vec![AreaType::NOT_WALKABLE],
    }
}

fn title_game() -> App {
    let mut app = crate::headless_harness::game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app
}

#[test]
fn a_generation_error_or_empty_mesh_fails_loading() {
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
                Area::Surface,
                AgentSize::Humanoid
            ),
            None,
            "{case}"
        );
    }
}

struct TempCacheDir(std::path::PathBuf);

impl TempCacheDir {
    fn new(prefix: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}-{count}",
            std::process::id(),
            now.as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp cache dir");
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempCacheDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mesh_app_with_cache(
    blocks: &[Block],
    cache_dir: &std::path::Path,
    settings_override: Option<fn(&mut NavmeshSettings)>,
) -> App {
    let mut app = base_app(STEP);
    app.insert_resource(WorldLayout::SmokeArena)
        .add_plugins(NavigationPlugin);
    {
        let mut cache = app.world_mut().resource_mut::<NavigationMeshes>();
        cache.use_disk_cache(cache_dir.to_path_buf());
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
        .insert(AreaInstance::awaiting_navigation(Area::Surface));
    step_until(&mut app, 100_000, |world| {
        let built = world
            .get::<AreaInstance>(instance)
            .expect("the staged instance stays");
        assert_eq!(built.navigation_error(), None);
        built.ready()
    });
    app
}

fn allow_higher_step(settings: &mut NavmeshSettings) {
    settings.walkable_climb += 0.25;
}

#[test]
fn disk_cache_reuses_saved_meshes_and_regenerates_on_terrain_or_setting_change() {
    let dir = TempCacheDir::new("plutonian-nav-reuse");
    let start = Vec3::new(-3.0, 0.0, -3.0);
    let goal = Vec3::new(-3.0, 0.0, 3.0);
    let ground = floor(-HALF_M, HALF_M, 0.0);
    let doorway_blocks = [ground, wall(-HALF_M, -0.7), wall(0.7, HALF_M)];
    let reversed_blocks = [doorway_blocks[2], doorway_blocks[1], doorway_blocks[0]];
    let cache_file = super::disk::file_path(
        dir.path(),
        WorldLayout::SmokeArena,
        Area::Surface,
        AgentSize::Humanoid,
    );

    let mut cold = mesh_app_with_cache(&doorway_blocks, dir.path(), None);
    let cold_cache = cold.world().resource::<NavigationMeshes>();
    assert_eq!(cold_cache.generations(), 1);
    assert_eq!(cold_cache.disk_loads(), 0);
    assert!(cache_file.is_file(), "cold run must persist the .nav file");
    let route_a = path(&mut cold, start, goal).expect("a route through the doorway");
    assert!(crossing_x(start, &route_a).abs() < 0.7, "{route_a:?}");

    let mut warm = mesh_app_with_cache(&reversed_blocks, dir.path(), None);
    let warm_cache = warm.world().resource::<NavigationMeshes>();
    assert_eq!(warm_cache.generations(), 0);
    assert_eq!(warm_cache.disk_loads(), 1);
    assert_eq!(path(&mut warm, start, goal), Ok(route_a));

    let changed_blocks = [ground, wall(-HALF_M, 3.0)];
    let mut changed = mesh_app_with_cache(&changed_blocks, dir.path(), None);
    let changed_cache = changed.world().resource::<NavigationMeshes>();
    assert_eq!(changed_cache.generations(), 1);
    assert_eq!(changed_cache.disk_loads(), 0);
    let detour_route = path(&mut changed, start, goal).expect("a detour around the changed wall");
    assert!(crossing_x(start, &detour_route) > 3.0, "{detour_route:?}");

    let step_dir = TempCacheDir::new("plutonian-nav-settings");
    let step_height = MAX_GROUND_STEP + 0.15;
    let step_blocks = [floor(-HALF_M, 0.0, 0.0), floor(0.0, HALF_M, step_height)];
    let step_start = Vec3::new(-3.0, 0.0, 0.0);
    let step_goal = Vec3::new(3.0, step_height, 0.0);
    let mut blocked = mesh_app_with_cache(&step_blocks, step_dir.path(), None);
    assert_eq!(
        blocked.world().resource::<NavigationMeshes>().generations(),
        1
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
        mesh_app_with_cache(&step_blocks, step_dir.path(), Some(allow_higher_step));
    assert_eq!(
        higher_climb
            .world()
            .resource::<NavigationMeshes>()
            .generations(),
        1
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
    let mut uncached = mesh_app_with_cache(&doorway_blocks, &unwritable, None);
    assert_eq!(
        uncached
            .world()
            .resource::<NavigationMeshes>()
            .generations(),
        1
    );
    assert_eq!(
        uncached.world().resource::<NavigationMeshes>().disk_loads(),
        0
    );
    assert!(path(&mut uncached, start, goal).is_ok());
}

#[test]
fn corrupt_or_truncated_cache_file_regenerates_without_failing() {
    let dir = TempCacheDir::new("plutonian-nav-corrupt");
    let start = Vec3::new(-3.0, 0.0, -3.0);
    let goal = Vec3::new(-3.0, 0.0, 3.0);
    let blocks = [floor(-HALF_M, HALF_M, 0.0), wall(-HALF_M, 3.0)];
    let cache_file = super::disk::file_path(
        dir.path(),
        WorldLayout::SmokeArena,
        Area::Surface,
        AgentSize::Humanoid,
    );

    let mut initial = mesh_app_with_cache(&blocks, dir.path(), None);
    let expected_route = path(&mut initial, start, goal).expect("initial detour route");
    let valid_bytes = std::fs::read(&cache_file).expect("read saved mesh");

    let mut bad_magic = valid_bytes.clone();
    bad_magic[0] ^= 0xff;
    let mut flipped_payload = valid_bytes.clone();
    let last = flipped_payload.len() - 1;
    flipped_payload[last] ^= 1;
    let mut trailing = valid_bytes.clone();
    trailing.push(0x5a);

    for (name, corrupt_bytes) in [
        ("empty", Vec::new()),
        (
            "truncated half",
            valid_bytes[..valid_bytes.len() / 2].to_vec(),
        ),
        ("bad magic", bad_magic),
        ("flipped payload byte", flipped_payload),
        ("trailing byte", trailing),
    ] {
        std::fs::write(&cache_file, corrupt_bytes).expect("write corrupt cache file");
        let mut recovered = mesh_app_with_cache(&blocks, dir.path(), None);
        let cache = recovered.world().resource::<NavigationMeshes>();
        assert_eq!(cache.generations(), 1, "{name}");
        assert_eq!(cache.disk_loads(), 0, "{name}");
        assert_eq!(
            path(&mut recovered, start, goal),
            Ok(expected_route.clone()),
            "{name}"
        );

        let reused = mesh_app_with_cache(&blocks, dir.path(), None);
        let reused_cache = reused.world().resource::<NavigationMeshes>();
        assert_eq!(
            reused_cache.generations(),
            0,
            "{name}: repaired file should load"
        );
        assert_eq!(
            reused_cache.disk_loads(),
            1,
            "{name}: repaired file should load"
        );
    }
}
