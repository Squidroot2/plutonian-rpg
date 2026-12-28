//! Asynchronous mesh generation from Area terrain, cached in memory and on disk.

use super::{disk, query::snaps_to_mesh, size::AgentSize};
use crate::{
    terrain::{MAX_GROUND_STEP, MIN_WALKABLE_NORMAL_Y},
    world::{AreaId, AreaInstance, AreaMember, AreaTerrain, WorldLayout},
};
use avian_rerecast::{AvianBackendPlugin, ExcludeColliderFromNavmesh};
use avian3d::prelude::*;
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use bevy_landmass::{
    Archipelago3d, ArchipelagoOptions, ArchipelagoRef3d, FromAgentRadius, Island, Landmass3dPlugin,
    NavMesh3d, NavMeshHandle, NavigationMesh3d,
};
use bevy_rerecast::{Navmesh, NavmeshSettings, RerecastPlugin, generator::NavmeshGenerator};
use landmass_rerecast::convert_rerecast_navmesh_to_landmass_navmesh;
use std::{path::PathBuf, sync::Arc, time::Instant};
use strum::VariantArray;

/// Voxel layers in [`MAX_GROUND_STEP`].
/// Whole layers keep the mesh's climb equal to the movers' step.
const CLIMB_LAYERS: f32 = 4.0;
/// Voxel widths are multiples of one over this, in meters,
/// so that corner positions are exact in floating point.
const CELL_STEPS_PER_M: f32 = 256.0;

/// Whether an Area instance can answer path queries yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum NavigationReadiness {
    #[default]
    Pending,
    Ready,
    /// Generation failed, with the reason to report.
    Failed(String),
}

/// Terrain is authored, so one mesh serves every visit to an Area in a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MeshKey {
    layout: WorldLayout,
    area: AreaId,
}

/// A query mesh that is not yet in an archipelago.
struct Converted {
    vertices: usize,
    polygons: usize,
    size: AgentSize,
    mesh: Handle<NavMesh3d>,
    origin: Vec3,
    probe: Vec3,
}

struct ClassMesh {
    vertices: usize,
    polygons: usize,
    size: AgentSize,
    archipelago: Entity,
    /// A point on the mesh, which samples once the query data is built.
    probe: Vec3,
}

struct PendingMesh {
    size: AgentSize,
    handle: Handle<Navmesh>,
    fingerprint: Option<disk::Fingerprint>,
}

enum Entry {
    Generating {
        /// The instance whose colliders were requested.
        source: Entity,
        /// Classes already satisfied from disk while remaining classes generate.
        ready: Vec<Converted>,
        pending: Vec<PendingMesh>,
        started: Instant,
    },
    Built(Vec<ClassMesh>),
}

/// Size of the query meshes held in memory, for residency measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CachedNavigation {
    /// Areas with every size class built.
    pub areas: usize,
    pub meshes: usize,
    pub vertices: usize,
    pub polygons: usize,
}

/// Every mesh built or loaded by this process, with optional shipped and player-cache stores.
#[derive(Resource, Default)]
pub struct NavigationMeshes {
    entries: HashMap<MeshKey, Entry>,
    shipped_dir: Option<PathBuf>,
    disk_dir: Option<PathBuf>,
    generations: usize,
    shipped_loads: usize,
    disk_loads: usize,
    #[cfg(any(test, feature = "test-support"))]
    builds: usize,
    #[cfg(any(test, feature = "test-support"))]
    settings_override: Option<fn(&mut NavmeshSettings)>,
    /// Set by a test that needs this App to run the generator itself.
    #[cfg(any(test, feature = "test-support"))]
    isolated: bool,
    /// Areas whose first missing mesh this cache has counted in `builds`.
    /// A cache waiting on another App's generation must count only once,
    /// however many frames it polls for the shared meshes.
    #[cfg(any(test, feature = "test-support"))]
    counted: HashSet<MeshKey>,
    /// This cache's generation claims on Areas, by Area.
    #[cfg(any(test, feature = "test-support"))]
    claims: HashMap<AreaId, u64>,
}

impl NavigationMeshes {
    pub fn with_stores(shipped_dir: Option<PathBuf>, disk_dir: Option<PathBuf>) -> Self {
        Self {
            shipped_dir,
            disk_dir,
            ..Self::default()
        }
    }

    pub fn with_disk_cache(disk_dir: Option<PathBuf>) -> Self {
        Self::with_stores(None, disk_dir)
    }

    /// What the cache holds; entries are never evicted.
    pub fn cached(&self) -> CachedNavigation {
        let mut cached = CachedNavigation::default();
        for entry in self.entries.values() {
            let Entry::Built(classes) = entry else {
                continue;
            };
            cached.areas += 1;
            for class in classes {
                cached.meshes += 1;
                cached.vertices += class.vertices;
                cached.polygons += class.polygons;
            }
        }
        cached
    }

    pub fn archipelago(
        &self,
        layout: WorldLayout,
        area: AreaId,
        size: AgentSize,
    ) -> Option<Entity> {
        match self.entries.get(&MeshKey { layout, area })? {
            Entry::Generating { .. } => None,
            Entry::Built(classes) => classes
                .iter()
                .find(|class| class.size == size)
                .map(|class| class.archipelago),
        }
    }

    /// How many times this cache has lacked an Area's meshes and had to build them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn builds(&self) -> usize {
        self.builds
    }

    /// How many size-class meshes were submitted to the generator.
    pub fn generations(&self) -> usize {
        self.generations
    }

    /// How many size-class meshes were satisfied from shipped prebuilt meshes.
    pub fn shipped_loads(&self) -> usize {
        self.shipped_loads
    }

    /// How many size-class meshes were satisfied from the player disk cache.
    pub fn disk_loads(&self) -> usize {
        self.disk_loads
    }

    /// Override generation settings so tests can exercise settings-change invalidation.
    #[cfg(any(test, feature = "test-support"))]
    pub fn override_settings(&mut self, override_fn: fn(&mut NavmeshSettings)) {
        self.settings_override = Some(override_fn);
    }

    /// Enable an isolated player disk cache directory, bypassing the process-wide test mesh share.
    #[cfg(any(test, feature = "test-support"))]
    pub fn use_disk_cache(&mut self, dir: PathBuf) {
        self.disk_dir = Some(dir);
        self.isolated = true;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn has_disk_cache(&self) -> bool {
        self.disk_dir.is_some()
    }

    /// Enable an isolated shipped prebuilt mesh directory, bypassing the process-wide test mesh share.
    #[cfg(any(test, feature = "test-support"))]
    pub fn use_shipped_meshes(&mut self, dir: PathBuf) {
        self.shipped_dir = Some(dir);
        self.isolated = true;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn has_shipped_meshes(&self) -> bool {
        self.shipped_dir.is_some()
    }

    /// Stop taking meshes that other test Apps generated.
    #[cfg(any(test, feature = "test-support"))]
    pub fn isolate(&mut self) {
        self.isolated = true;
    }

    /// Count a missing entry, and fill it if another test App
    /// generated meshes from the same authored terrain.
    #[cfg(any(test, feature = "test-support"))]
    fn adopt_shared(
        &mut self,
        key: MeshKey,
        landmass_meshes: &mut Assets<NavMesh3d>,
        commands: &mut Commands,
    ) -> bool {
        if self.isolated
            || self.shipped_dir.is_some()
            || self.disk_dir.is_some()
            || key.layout != WorldLayout::Campaign
        {
            return false;
        }
        let Some(shared) = AgentSize::VARIANTS
            .iter()
            .map(|&size| Some((size, super::shared::find(key.area, size)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let meshes = shared.iter().map(|(size, navmesh)| (*size, navmesh));
        let built = build(meshes, landmass_meshes).expect("a shared mesh already built once");
        let classes = spawn_archipelagos(commands, built);
        self.entries.insert(key, Entry::Built(classes));
        true
    }

    /// Note that this cache has lacked an Area's meshes, counting it once.
    /// The count is forgotten when the generation is abandoned,
    /// so a later attempt counts again.
    #[cfg(any(test, feature = "test-support"))]
    fn first_sight(&mut self, key: MeshKey) -> bool {
        self.counted.insert(key)
    }

    /// Whether every size class of a Campaign Area is in the shared cache,
    /// so this cache can adopt them instead of generating its own.
    #[cfg(any(test, feature = "test-support"))]
    fn shared_ready(&self, key: MeshKey) -> bool {
        !self.isolated
            && self.shipped_dir.is_none()
            && self.disk_dir.is_none()
            && key.layout == WorldLayout::Campaign
            && AgentSize::VARIANTS
                .iter()
                .all(|&size| super::shared::has(key.area, size))
    }

    /// Claim this Area's generation, unless another test App holds it.
    /// Holding it means this cache generates and shares the result;
    /// not holding it means the shared cache is polled on later frames.
    #[cfg(any(test, feature = "test-support"))]
    fn claim_generation(&mut self, key: MeshKey) -> bool {
        if self.claims.contains_key(&key.area) {
            return true;
        }
        match super::shared::claim(key.area) {
            Some(token) => {
                self.claims.insert(key.area, token);
                true
            }
            None => false,
        }
    }

    /// Release this cache's claim on an Area, keeping any claim another App took over.
    #[cfg(any(test, feature = "test-support"))]
    fn release_generation(&mut self, key: MeshKey) {
        if let Some(token) = self.claims.remove(&key.area) {
            super::shared::release(key.area, token);
        }
    }

    /// Abandon an Area's generation: release its claim and let a later attempt count again.
    #[cfg(any(test, feature = "test-support"))]
    fn abandon_generation(&mut self, key: MeshKey) {
        self.release_generation(key);
        self.counted.remove(&key);
    }
}

pub(crate) struct NavigationPlugin;

impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            RerecastPlugin::default(),
            AvianBackendPlugin::default(),
            // Outside the fixed schedule, so meshes become queryable on every frame,
            // including the frames that only wait for loading.
            Landmass3dPlugin::default().in_schedule(PostUpdate),
        ))
        .init_resource::<NavigationMeshes>()
        .add_systems(Update, prepare_navigation);
        if !app.is_plugin_added::<super::queue::PathQueuePlugin>() {
            app.add_plugins(super::queue::PathQueuePlugin);
        }
    }
}

/// The widest voxel that still accepts the steepest walkable ground.
/// Generation time grows with the inverse square of it.
fn cell_size_m() -> f32 {
    // The generator drops a voxel whose neighbors differ in height by more than the climb,
    // so a slope fits only while it rises at most half the climb in each voxel.
    let widest = MAX_GROUND_STEP / (2.0 * MIN_WALKABLE_NORMAL_Y.acos().tan());
    (widest * CELL_STEPS_PER_M).floor() / CELL_STEPS_PER_M
}

fn settings(size: AgentSize, colliders: HashSet<Entity>) -> NavmeshSettings {
    let layer_height_m = MAX_GROUND_STEP / CLIMB_LAYERS;
    NavmeshSettings {
        cell_size_fraction: size.radius_m() / cell_size_m(),
        cell_height_fraction: size.radius_m() / layer_height_m,
        // The generator rounds down to whole layers,
        // so aim between the last wanted layer and the next.
        walkable_climb: MAX_GROUND_STEP + layer_height_m * 0.5,
        walkable_slope_angle: MIN_WALKABLE_NORMAL_Y.acos(),
        filter: Some(colliders),
        ..NavmeshSettings::from_agent_3d(size.radius_m(), size.height_m())
    }
}

fn settings_for(
    cache: &NavigationMeshes,
    size: AgentSize,
    colliders: HashSet<Entity>,
) -> NavmeshSettings {
    #[cfg(any(test, feature = "test-support"))]
    {
        let mut configured = settings(size, colliders);
        if let Some(override_fn) = cache.settings_override {
            override_fn(&mut configured);
        }
        configured
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let _ = cache;
        settings(size, colliders)
    }
}

/// Static, non-excluded colliders of one instance's authored terrain.
/// Mirrors `avian_rerecast::collider_backend` so fingerprints match the generator's input.
fn terrain_colliders<'a>(
    instance: Entity,
    colliders: &'a Query<
        (
            Entity,
            &AreaMember,
            &ColliderOf,
            &Collider,
            &Position,
            &Rotation,
        ),
        Without<ExcludeColliderFromNavmesh>,
    >,
    terrain: &Query<&RigidBody, (With<AreaTerrain>, Without<ExcludeColliderFromNavmesh>)>,
) -> Vec<(Entity, &'a Collider, Position, Rotation)> {
    colliders
        .iter()
        .filter_map(|(entity, owner, body, collider, pos, rot)| {
            if owner.0 != instance {
                return None;
            }
            let rigid_body = terrain.get(body.body).ok()?;
            rigid_body
                .is_static()
                .then_some((entity, collider, *pos, *rot))
        })
        .collect()
}

fn prepare_navigation(
    layout: Res<WorldLayout>,
    mut cache: ResMut<NavigationMeshes>,
    mut instances: Query<(Entity, &mut AreaInstance)>,
    colliders: Query<
        (
            Entity,
            &AreaMember,
            &ColliderOf,
            &Collider,
            &Position,
            &Rotation,
        ),
        Without<ExcludeColliderFromNavmesh>,
    >,
    terrain: Query<&RigidBody, (With<AreaTerrain>, Without<ExcludeColliderFromNavmesh>)>,
    mut generator: NavmeshGenerator,
    navmeshes: Res<Assets<Navmesh>>,
    mut landmass_meshes: ResMut<Assets<NavMesh3d>>,
    archipelagos: Query<&Archipelago3d>,
    mut commands: Commands,
) {
    for (entity, mut instance) in &mut instances {
        if instance.navigation != NavigationReadiness::Pending || !instance.colliders_ready {
            continue;
        }
        let key = MeshKey {
            layout: *layout,
            area: instance.area,
        };
        let outcome = match cache.entries.get(&key) {
            None => start_prepare(
                &mut cache,
                key,
                entity,
                &colliders,
                &terrain,
                &mut generator,
                &mut landmass_meshes,
                &mut commands,
            ),
            Some(Entry::Generating { .. }) => poll_generating(
                &mut cache,
                key,
                entity,
                &mut generator,
                &navmeshes,
                &mut landmass_meshes,
                &mut commands,
            ),
            Some(Entry::Built(classes)) => {
                let queryable = classes.iter().all(|class| {
                    archipelagos
                        .get(class.archipelago)
                        .is_ok_and(|archipelago| snaps_to_mesh(archipelago, class.probe))
                });
                if queryable {
                    instance.navigation = NavigationReadiness::Ready;
                }
                continue;
            }
        };
        match outcome {
            Ok(Some(classes)) => {
                cache.entries.insert(key, Entry::Built(classes));
                #[cfg(any(test, feature = "test-support"))]
                cache.release_generation(key);
            }
            Ok(None) => {}
            Err(error) => {
                cache.entries.remove(&key);
                #[cfg(any(test, feature = "test-support"))]
                cache.abandon_generation(key);
                instance.navigation = NavigationReadiness::Failed(format!(
                    "Could not build navigation for {:?}: {error}",
                    key.area
                ));
            }
        }
    }
}

fn start_prepare(
    cache: &mut NavigationMeshes,
    key: MeshKey,
    entity: Entity,
    colliders: &Query<
        (
            Entity,
            &AreaMember,
            &ColliderOf,
            &Collider,
            &Position,
            &Rotation,
        ),
        Without<ExcludeColliderFromNavmesh>,
    >,
    terrain: &Query<&RigidBody, (With<AreaTerrain>, Without<ExcludeColliderFromNavmesh>)>,
    generator: &mut NavmeshGenerator,
    landmass_meshes: &mut Assets<NavMesh3d>,
    commands: &mut Commands,
) -> Result<Option<Vec<ClassMesh>>, String> {
    let started = Instant::now();
    #[cfg(any(test, feature = "test-support"))]
    {
        if cache.first_sight(key) {
            cache.builds += 1;
        }
        if cache.shared_ready(key) && cache.adopt_shared(key, landmass_meshes, commands) {
            return Ok(None);
        }
        if !cache.isolated
            && cache.shipped_dir.is_none()
            && cache.disk_dir.is_none()
            && key.layout == WorldLayout::Campaign
            && !cache.claim_generation(key)
        {
            // Another test App is generating this Area's meshes.
            // They are adopted from the shared cache on a later frame.
            return Ok(None);
        }
    }
    let area_colliders = terrain_colliders(entity, colliders, terrain);
    if area_colliders.is_empty() {
        return Err("there is no terrain collider".to_owned());
    }
    let mut ready = Vec::new();
    let mut missing = Vec::new();
    let mut from_shipped = 0_usize;
    let mut from_cache = 0_usize;
    if cache.shipped_dir.is_some() || cache.disk_dir.is_some() {
        let shipped_dir = cache.shipped_dir.clone();
        let disk_dir = cache.disk_dir.clone();
        let terrain_fp = disk::terrain_fingerprint(
            area_colliders
                .iter()
                .map(|&(_, collider, pos, rot)| (collider, pos, rot)),
        );
        let cell_m = cell_size_m();
        for &size in AgentSize::VARIANTS {
            let size_settings = settings_for(cache, size, HashSet::default());
            let fp = disk::mesh_fingerprint(
                key.layout,
                key.area,
                size,
                cell_m,
                &size_settings,
                &terrain_fp,
            );
            if let Some(dir) = shipped_dir.as_deref()
                && let Some(converted) = try_load_from_store(
                    dir,
                    disk::StoreKind::Shipped,
                    key,
                    size,
                    fp,
                    &size_settings,
                    landmass_meshes,
                )
            {
                cache.shipped_loads += 1;
                from_shipped += 1;
                ready.push(converted);
                continue;
            }
            if let Some(dir) = disk_dir.as_deref()
                && let Some(converted) = try_load_from_store(
                    dir,
                    disk::StoreKind::PlayerCache,
                    key,
                    size,
                    fp,
                    &size_settings,
                    landmass_meshes,
                )
            {
                cache.disk_loads += 1;
                from_cache += 1;
                ready.push(converted);
                continue;
            }
            missing.push((size, Some(fp)));
        }
    } else {
        missing.extend(AgentSize::VARIANTS.iter().map(|&size| (size, None)));
    }
    if missing.is_empty() {
        let source = match (from_shipped > 0, from_cache > 0) {
            (true, false) => "shipped",
            (true, true) => "shipped+cached",
            _ => "cached",
        };
        info!(
            "NAVIGATION MESH {:?} {:?} ({source}): {:.1} ms",
            key.layout,
            key.area,
            started.elapsed().as_secs_f64() * 1000.0
        );
        return Ok(Some(spawn_archipelagos(commands, ready)));
    }
    let input: HashSet<Entity> = area_colliders.iter().map(|&(id, ..)| id).collect();
    let pending = missing
        .into_iter()
        .map(|(size, fingerprint)| {
            cache.generations += 1;
            let handle = generator.generate(settings_for(cache, size, input.clone()));
            PendingMesh {
                size,
                handle,
                fingerprint,
            }
        })
        .collect();
    cache.entries.insert(
        key,
        Entry::Generating {
            source: entity,
            ready,
            pending,
            started,
        },
    );
    Ok(None)
}

fn poll_generating(
    cache: &mut NavigationMeshes,
    key: MeshKey,
    entity: Entity,
    generator: &mut NavmeshGenerator,
    navmeshes: &Assets<Navmesh>,
    landmass_meshes: &mut Assets<NavMesh3d>,
    commands: &mut Commands,
) -> Result<Option<Vec<ClassMesh>>, String> {
    let all_ready = match cache.entries.get(&key) {
        Some(Entry::Generating { pending, .. }) => {
            pending.iter().all(|item| navmeshes.contains(&item.handle))
        }
        _ => return Ok(None),
    };
    if all_ready {
        let Some(Entry::Generating {
            mut ready,
            pending,
            started,
            ..
        }) = cache.entries.remove(&key)
        else {
            return Ok(None);
        };
        let generated = pending.iter().map(|item| {
            let navmesh = navmeshes
                .get(&item.handle)
                .expect("every requested mesh was just found");
            (item.size, navmesh)
        });
        let mut built = build(generated, landmass_meshes)?;
        if let Some(dir) = cache.disk_dir.as_deref() {
            for item in &pending {
                if let Some(fingerprint) = item.fingerprint {
                    let navmesh = navmeshes
                        .get(&item.handle)
                        .expect("every requested mesh was just found");
                    if let Err(error) =
                        disk::save(dir, key.layout, key.area, item.size, fingerprint, navmesh)
                    {
                        warn!(
                            "Could not save navigation mesh for {:?} {:?} {:?}: {error}",
                            key.layout, key.area, item.size
                        );
                    }
                }
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        if !cache.isolated
            && cache.shipped_dir.is_none()
            && cache.disk_dir.is_none()
            && key.layout == WorldLayout::Campaign
        {
            for item in &pending {
                let navmesh = navmeshes
                    .get(&item.handle)
                    .expect("every requested mesh was just found");
                super::shared::keep(key.area, item.size, navmesh);
            }
        }
        ready.append(&mut built);
        info!(
            "NAVIGATION MESH {:?} {:?} (generated): {:.1} ms",
            key.layout,
            key.area,
            started.elapsed().as_secs_f64() * 1000.0
        );
        return Ok(Some(spawn_archipelagos(commands, ready)));
    }
    let Some(Entry::Generating {
        source, pending, ..
    }) = cache.entries.get(&key)
    else {
        return Ok(None);
    };
    // The generator only logs its errors and forgets the task.
    // Accepting a new request is how it shows that it did;
    // that request is dropped along with the entry's handles.
    let rejected = pending.iter().any(|item| {
        !navmeshes.contains(&item.handle)
            && generator.regenerate(
                &item.handle,
                settings_for(cache, item.size, HashSet::default()),
            )
    });
    if !rejected {
        return Ok(None);
    }
    if *source != entity {
        // The requesting build was torn down before its
        // colliders were read, so ask again from this one.
        cache.entries.remove(&key);
        #[cfg(any(test, feature = "test-support"))]
        cache.abandon_generation(key);
        return Ok(None);
    }
    Err("the generator rejected the terrain".to_owned())
}

fn try_load_from_store(
    dir: &std::path::Path,
    store: disk::StoreKind,
    key: MeshKey,
    size: AgentSize,
    fp: disk::Fingerprint,
    size_settings: &NavmeshSettings,
    landmass_meshes: &mut Assets<NavMesh3d>,
) -> Option<Converted> {
    let navmesh = disk::load(dir, store, key.layout, key.area, size, fp, size_settings)?;
    match convert_one(size, &navmesh, landmass_meshes) {
        Ok(converted) => Some(converted),
        Err(error) => {
            warn!(
                "Invalid {} for {:?} {:?} {:?} ({error}); skipping",
                store.label(),
                key.layout,
                key.area,
                size
            );
            None
        }
    }
}

/// Convert every generated mesh before spawning any, so a failure leaves nothing behind.
fn build<'a>(
    meshes: impl Iterator<Item = (AgentSize, &'a Navmesh)>,
    landmass_meshes: &mut Assets<NavMesh3d>,
) -> Result<Vec<Converted>, String> {
    meshes
        .map(|(size, navmesh)| convert_one(size, navmesh, landmass_meshes))
        .collect()
}

fn convert_one(
    size: AgentSize,
    navmesh: &Navmesh,
    landmass_meshes: &mut Assets<NavMesh3d>,
) -> Result<Converted, String> {
    let origin = navmesh.polygon.aabb.min;
    let converted = convert(navmesh);
    let probe =
        origin + first_height_vertex(&converted).ok_or_else(|| "the mesh is empty".to_owned())?;
    let (vertices, polygons) = (converted.vertices.len(), converted.polygons.len());
    let valid = converted
        .validate()
        .map_err(|error| format!("the mesh is invalid: {error}"))?;
    let mesh = landmass_meshes.add(NavMesh3d {
        nav_mesh: Arc::new(valid),
    });
    Ok(Converted {
        vertices,
        polygons,
        size,
        mesh,
        origin,
        probe,
    })
}

/// The query form of a generated mesh, with corners relative to the mesh's origin.
/// The island's transform puts it back without rounding the corners,
/// which would make straight edges look concave.
fn convert(navmesh: &Navmesh) -> NavigationMesh3d {
    let mut converted = convert_rerecast_navmesh_to_landmass_navmesh(navmesh);
    let cell = Vec3::new(cell_size_m(), navmesh.polygon.cell_height, cell_size_m());
    converted.vertices = navmesh
        .polygon
        .vertices
        .iter()
        .map(|corner| corner.as_vec3() * cell)
        .collect();
    if let Some(heights) = &mut converted.height_mesh {
        for vertex in &mut heights.vertices {
            *vertex -= navmesh.polygon.aabb.min;
        }
    }
    drop_inside_out_polygons(&mut converted);
    converted
}

/// Outline simplification can fold a thin region into an inside-out sliver,
/// which would reject the whole mesh.
/// The sliver lies over its neighbors, so it is left out.
fn drop_inside_out_polygons(mesh: &mut NavigationMesh3d) {
    let keep: Vec<bool> = mesh
        .polygons
        .iter()
        .map(|polygon| is_convex(polygon, &mesh.vertices))
        .collect();
    retain_marked(&mut mesh.polygons, &keep);
    retain_marked(&mut mesh.polygon_type_indices, &keep);
    if let Some(heights) = &mut mesh.height_mesh {
        retain_marked(&mut heights.polygons, &keep);
    }
}

/// The query library's own test: every corner turns the same way or runs straight on.
fn is_convex(polygon: &[usize], vertices: &[Vec3]) -> bool {
    let corners = polygon.iter().cycle();
    corners
        .clone()
        .zip(corners.clone().skip(1))
        .zip(corners.skip(2))
        .take(polygon.len())
        .all(|((&a, &b), &c)| {
            let into = (vertices[b] - vertices[a]).xz();
            let out = (vertices[c] - vertices[b]).xz();
            let turn = into.perp_dot(out);
            turn > 0.0 || turn >= 0.0 && into.dot(out) > 0.0
        })
}

fn retain_marked<T>(items: &mut Vec<T>, keep: &[bool]) {
    let mut keep = keep.iter();
    items.retain(|_| keep.next() == Some(&true));
}

fn first_height_vertex(mesh: &NavigationMesh3d) -> Option<Vec3> {
    let heights = mesh.height_mesh.as_ref()?;
    let first = usize::try_from(heights.polygons.first()?.base_vertex_index).ok()?;
    heights.vertices.get(first).copied()
}

/// Archipelagos outlive the Area instance, which is what caches them.
fn spawn_archipelagos(commands: &mut Commands, meshes: Vec<Converted>) -> Vec<ClassMesh> {
    meshes
        .into_iter()
        .map(|converted| {
            let Converted {
                vertices,
                polygons,
                size,
                mesh,
                origin,
                probe,
            } = converted;
            let archipelago = commands
                .spawn(Archipelago3d::new(ArchipelagoOptions::from_agent_radius(
                    size.radius_m(),
                )))
                .id();
            commands.spawn((
                Island,
                ArchipelagoRef3d::new(archipelago),
                NavMeshHandle(mesh),
                Transform::from_translation(origin),
            ));
            ClassMesh {
                vertices,
                polygons,
                size,
                archipelago,
                probe,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_out_slivers_are_left_out() {
        let square = vec![0, 1, 2, 3];
        let straight_edge = vec![0, 4, 1, 2];
        let inside_out = vec![2, 1, 0];
        let mut mesh = NavigationMesh3d {
            vertices: vec![
                Vec3::ZERO,
                Vec3::X,
                Vec3::X + Vec3::Z,
                Vec3::Z,
                Vec3::X * 0.5,
            ],
            polygons: vec![square.clone(), inside_out, straight_edge.clone()],
            polygon_type_indices: vec![0, 1, 2],
            height_mesh: None,
        };

        drop_inside_out_polygons(&mut mesh);

        assert_eq!(mesh.polygons, [square, straight_edge]);
        assert_eq!(mesh.polygon_type_indices, [0, 2]);
    }
}
