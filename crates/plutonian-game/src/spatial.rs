//! Reusable conservative 3D spatial grid for local gameplay candidate queries.
//!
//! # Why a lightweight grid instead of Avian broad-phase for candidate lists
//!
//! Avian's [`avian3d::prelude::SpatialQuery::aabb_intersections_with_aabb_callback`]
//! traverses `ColliderTrees`, which:
//!
//! 1. Only indexes entities that carry a `Collider`, missing colliderless
//!    interaction targets such as pickups, readable notices, and waystone nodes.
//! 2. Mixes static terrain, walls, props, and every actor population together, so
//!    local actor lookups still touch unrelated geometry and filter membership.
//! 3. Updates during `FixedPostUpdate` (`PhysicsStepSystems::BroadPhase`), lagging
//!    behind `Transform` writes made during `FixedUpdate` (`player::movement`,
//!    `move_ground_enemies`) as well as mid-frame spawns, deaths, and teleports.
//!
//! Keep Avian [`avian3d::prelude::SpatialQuery`] for exact rays, shape sweeps,
//! ground/sight probes, and collider-registration checks. For collider-only
//! sparse queries after `FixedPostUpdate`, Avian's BVH avoids a separate rebuild
//! cost because the physics step already maintains it. Use [`SpatialGrid`] for
//! conservative local candidate selection over a specific gameplay population
//! (including colliderless targets and synchronous `FixedUpdate`/`Update`
//! snapshots) before consumers apply exact geometry, eligibility, sight, and
//! tie-breaking rules.
//!
//! # Snapshot validity across `FixedUpdate` and `Update`
//!
//! Each gameplay population keeps its own index so blocker and target distinctions
//! stay explicit and callers never copy or rebuild a shared world-wide index:
//!
//! - **`FixedUpdate` pursuit crowd** (`enemy::pursuit::PursuitCrowd`, #1169):
//!   rebuilt once per tick in `snapshot_crowd` (after `player::movement`). Valid
//!   through `plan_actions`, `follow_return_paths`, and other pre-movement planners;
//!   not valid after `move_ground_enemies` moves actors or across `FixedPostUpdate`.
//!   Indexes living `Enemy` bodies only.
//! - **`FixedUpdate` civilian route blockers** (`npc_route::walk_routes`, #1169):
//!   rebuilt once at the start of `walk_routes` (before `enemy::move_ground_enemies`).
//!   Valid only within that system call. Indexes living `Player` and `FleeState`
//!   bodies only.
//! - **`Update` / `PostUpdate` interaction targets** (`interaction`, #1170):
//!   `TransformSystems::Propagate` runs in `PostUpdate`, after `Update`. An
//!   `Update` snapshot therefore reads the previous frame's propagated
//!   `GlobalTransform` (newly spawned children stay at their unpropagated
//!   default until `PostUpdate`). Schedule the snapshot in `PostUpdate`
//!   `.after(TransformSystems::Propagate)` when current-frame `GlobalTransform`
//!   children are required. Valid only for that frame's targeting pass.
//!
//! Because every snapshot clears and rebuilds from its live ECS query at its
//! documented point (and persistent snapshot resources should also call
//! [`SpatialGrid::clear`] on [`crate::save::SessionReset`] and
//! `OnEnter(GameState::Transferring)`), spawn, death (`Dead`), despawn, Area
//! transfer, and checkpoint rebuild leave no stale candidates at the query point.

use avian3d::prelude::{Collider, SimpleCollider};
use az::CheckedAs;
use bevy::{platform::collections::HashMap, prelude::*};

/// Default uniform cell width (and height for stacked-floor separation) in meters.
///
/// Measured fastest across small, sparse (500 at 4 m spacing), and dense (100 at
/// 1.3 m spacing) fixtures compared with 2 m and 4 m cells because it cuts
/// cell-boundary straddles and hash lookups while keeping distant crowds and
/// stacked interiors isolated. Consumers can pass another size to
/// [`SpatialGrid::new`] when a population warrants tighter buckets.
pub const DEFAULT_CELL_SIZE_M: f32 = 8.0;

/// Entries spanning more than this many cells go into the overflow list so one
/// very large body never inflates rebuild time or hash-table memory.
const MAX_CELLS_PER_ENTRY: u64 = 64;

const NONE: usize = usize::MAX;

type CellKey = [i32; 3];

/// Conservative axis-aligned 3D bounds for an indexed candidate or local query.
///
/// Fields are private so constructors preserve per-axis `min <= max` ordering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialBounds {
    min: Vec3,
    max: Vec3,
}

impl SpatialBounds {
    /// Minimum corner (per-axis lower bound).
    pub const fn min(self) -> Vec3 {
        self.min
    }

    /// Maximum corner (per-axis upper bound).
    pub const fn max(self) -> Vec3 {
        self.max
    }

    /// Construct axis-aligned bounds, ordering `min` and `max` per axis.
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    /// Zero-extent bounds at a world-space point (for colliderless targets or
    /// offset interaction points).
    pub const fn point(position: Vec3) -> Self {
        Self {
            min: position,
            max: position,
        }
    }

    /// Bounds around `center` extending by `half_extents` along each axis.
    pub fn around(center: Vec3, half_extents: Vec3) -> Self {
        let clamped = half_extents.max(Vec3::ZERO);
        Self {
            min: center - clamped,
            max: center + clamped,
        }
    }

    /// Horizontal square prism covering a cylindrical actor body centered at
    /// `center_xz` with radius `half_width` and vertical span `[bottom, top]`.
    pub fn cylinder_xz(center_xz: Vec2, half_width: f32, bottom: f32, top: f32) -> Self {
        let radius = half_width.max(0.0);
        let (min_y, max_y) = if bottom <= top {
            (bottom, top)
        } else {
            (top, bottom)
        };
        Self {
            min: Vec3::new(center_xz.x - radius, min_y, center_xz.y - radius),
            max: Vec3::new(center_xz.x + radius, max_y, center_xz.y + radius),
        }
    }

    /// Conservative unrotated actor bounds matching the passing clearance model
    /// in `enemy::pursuit` and `npc_route` (lateral extent from local X).
    pub fn from_collider_unrotated(position: Vec3, collider: &Collider) -> Self {
        let aabb = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        let half_width = aabb.max.x.max(-aabb.min.x);
        Self::cylinder_xz(
            position.xz(),
            half_width,
            position.y + aabb.min.y,
            position.y + aabb.max.y,
        )
    }

    /// Expand every face outward by non-negative `margin`.
    pub fn expanded(self, margin: Vec3) -> Self {
        let clamped = margin.max(Vec3::ZERO);
        Self {
            min: self.min - clamped,
            max: self.max + clamped,
        }
    }

    /// Inclusive overlap test. Any `NaN` coordinate returns `false`.
    #[inline]
    pub fn intersects(self, other: Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
            && self.min.z <= other.max.z
            && self.max.z >= other.min.z
    }
}

struct Entry<T> {
    entity: Entity,
    bounds: SpatialBounds,
    min_cell: CellKey,
    data: T,
}

#[derive(Clone, Copy)]
struct CellNode {
    entry: usize,
    next: usize,
}

/// Uniform 3D spatial hash grid that reuses all internal buffers across rebuilds.
///
/// Queries require only `&self` (so multiple Bevy systems can read a snapshot in
/// parallel) and perform zero heap allocations. Multi-cell entries are yielded at
/// most once via the canonical minimum overlapping cell corner; entries whose
/// extents span more than `MAX_CELLS_PER_ENTRY` cells or fall outside the `i32`
/// cell range live in an overflow list visited once per query.
pub struct SpatialGrid<T = ()> {
    cell_size: f32,
    entries: Vec<Entry<T>>,
    heads: HashMap<CellKey, usize>,
    nodes: Vec<CellNode>,
    oversized: Vec<usize>,
}

impl<T> Default for SpatialGrid<T> {
    fn default() -> Self {
        Self::new(DEFAULT_CELL_SIZE_M)
    }
}

impl<T> SpatialGrid<T> {
    /// Create an empty grid with the given uniform cell edge length in meters.
    ///
    /// # Panics
    ///
    /// Panics if `cell_size_m` is not positive and finite.
    pub fn new(cell_size_m: f32) -> Self {
        assert!(
            cell_size_m.is_finite() && cell_size_m > 0.0,
            "spatial grid cell size must be positive and finite, got {cell_size_m}"
        );
        Self {
            cell_size: cell_size_m,
            entries: Vec::new(),
            heads: HashMap::default(),
            nodes: Vec::new(),
            oversized: Vec::new(),
        }
    }

    pub fn cell_size_m(&self) -> f32 {
        self.cell_size
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn occupied_cells(&self) -> usize {
        self.heads.len()
    }

    pub fn oversized_count(&self) -> usize {
        self.oversized.len()
    }

    /// Allocated element capacities across internal buffers, useful for
    /// confirming steady-state rebuilds perform no reallocations.
    #[cfg(test)]
    fn capacities(&self) -> (usize, usize, usize, usize) {
        (
            self.entries.capacity(),
            self.heads.capacity(),
            self.nodes.capacity(),
            self.oversized.capacity(),
        )
    }

    /// Remove all entries while retaining heap allocations for the next rebuild.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.heads.clear();
        self.nodes.clear();
        self.oversized.clear();
    }

    /// Insert one candidate with its conservative world-space bounds and payload.
    pub fn insert(&mut self, entity: Entity, bounds: SpatialBounds, data: T) {
        let entry_index = self.entries.len();
        let Some((min_cell, max_cell)) = cell_range(bounds, self.cell_size) else {
            self.entries.push(Entry {
                entity,
                bounds,
                min_cell: [0, 0, 0],
                data,
            });
            self.oversized.push(entry_index);
            return;
        };
        if cell_span(min_cell, max_cell).is_none_or(|span| span > MAX_CELLS_PER_ENTRY) {
            self.entries.push(Entry {
                entity,
                bounds,
                min_cell,
                data,
            });
            self.oversized.push(entry_index);
            return;
        }
        self.entries.push(Entry {
            entity,
            bounds,
            min_cell,
            data,
        });
        for cx in min_cell[0]..=max_cell[0] {
            for cy in min_cell[1]..=max_cell[1] {
                for cz in min_cell[2]..=max_cell[2] {
                    let key = [cx, cy, cz];
                    let node_index = self.nodes.len();
                    let next = self.heads.insert(key, node_index).unwrap_or(NONE);
                    self.nodes.push(CellNode {
                        entry: entry_index,
                        next,
                    });
                }
            }
        }
    }

    /// Visit every indexed entry whose bounds intersect `query`, each at most once.
    ///
    /// Order is unspecified; consumers must apply exact geometry, eligibility,
    /// sight, and tie-breaking rules themselves.
    pub fn query_aabb(
        &self,
        query: SpatialBounds,
        mut visit: impl FnMut(Entity, SpatialBounds, &T),
    ) {
        if self.entries.is_empty() {
            return;
        }
        let Some((q_min, q_max)) = cell_range(query, self.cell_size) else {
            self.scan_all(query, visit);
            return;
        };
        let entry_count = u64::try_from(self.entries.len()).unwrap_or(u64::MAX);
        // For tiny populations or very wide queries, scanning the flat entry
        // slice avoids empty-cell hash lookups and still visits each entry once.
        if cell_span(q_min, q_max).is_none_or(|span| span > entry_count) {
            self.scan_all(query, visit);
            return;
        }
        for cx in q_min[0]..=q_max[0] {
            for cy in q_min[1]..=q_max[1] {
                for cz in q_min[2]..=q_max[2] {
                    let Some(&head) = self.heads.get(&[cx, cy, cz]) else {
                        continue;
                    };
                    let mut node_index = head;
                    while node_index != NONE {
                        let node = self.nodes[node_index];
                        let entry = &self.entries[node.entry];
                        // Emit multi-cell entries only at the minimum corner of
                        // their intersection with the query cell box.
                        let first_x = entry.min_cell[0].max(q_min[0]);
                        let first_y = entry.min_cell[1].max(q_min[1]);
                        let first_z = entry.min_cell[2].max(q_min[2]);
                        if cx == first_x
                            && cy == first_y
                            && cz == first_z
                            && entry.bounds.intersects(query)
                        {
                            visit(entry.entity, entry.bounds, &entry.data);
                        }
                        node_index = node.next;
                    }
                }
            }
        }
        for &entry_index in &self.oversized {
            let entry = &self.entries[entry_index];
            if entry.bounds.intersects(query) {
                visit(entry.entity, entry.bounds, &entry.data);
            }
        }
    }

    fn scan_all(&self, query: SpatialBounds, mut visit: impl FnMut(Entity, SpatialBounds, &T)) {
        for entry in &self.entries {
            if entry.bounds.intersects(query) {
                visit(entry.entity, entry.bounds, &entry.data);
            }
        }
    }
}

/// Convert a scalar world coordinate to its cell index, matching
/// `world::cells::CellManifest` (exact boundaries belong to the higher cell).
fn cell_coord(value: f32, cell_size: f32) -> Option<i32> {
    (f64::from(value) / f64::from(cell_size))
        .floor()
        .checked_as::<i32>()
}

fn cell_range(bounds: SpatialBounds, cell_size: f32) -> Option<(CellKey, CellKey)> {
    let min = [
        cell_coord(bounds.min.x, cell_size)?,
        cell_coord(bounds.min.y, cell_size)?,
        cell_coord(bounds.min.z, cell_size)?,
    ];
    let max = [
        cell_coord(bounds.max.x, cell_size)?,
        cell_coord(bounds.max.y, cell_size)?,
        cell_coord(bounds.max.z, cell_size)?,
    ];
    if min[0] > max[0] || min[1] > max[1] || min[2] > max[2] {
        return None;
    }
    Some((min, max))
}

fn cell_span(min_cell: CellKey, max_cell: CellKey) -> Option<u64> {
    let dx = u64::try_from(i64::from(max_cell[0]) - i64::from(min_cell[0]) + 1).ok()?;
    let dy = u64::try_from(i64::from(max_cell[1]) - i64::from(min_cell[1]) + 1).ok()?;
    let dz = u64::try_from(i64::from(max_cell[2]) - i64::from(min_cell[2]) + 1).ok()?;
    dx.checked_mul(dy)?.checked_mul(dz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameState,
        combat::Dead,
        save::{SessionReset, reset_session},
        test_app::{add_session_reset_resources, base_app, finish_app},
        world::{Area, AreaInstance, AreaMember},
    };
    use avian3d::prelude::*;
    use bevy::ecs::entity::EntityHashSet;
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy)]
    struct TestBody {
        bounds: SpatialBounds,
        velocity: Vec3,
    }

    fn lcg(state: &mut u64) -> f32 {
        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let bits = (*state >> 40) & 0x00ff_ffff;
        let max_bits = 16_777_216.0_f64;
        let raw = u32::try_from(bits).expect("24-bit mask fits in u32");
        (f64::from(raw) / max_bits)
            .checked_as::<f32>()
            .expect("normalized value fits in f32")
    }

    fn range(state: &mut u64, min: f32, max: f32) -> f32 {
        min + lcg(state) * (max - min)
    }

    #[test]
    fn matches_brute_force_once_across_edges_sizes_floors_negatives_and_movement() {
        let mut world = World::new();
        let mut seed = 0x51A7_1A16_u64;
        let mut bodies: Vec<(Entity, TestBody)> = Vec::new();

        // Exact cell-boundary points, negative coordinates, and stacked floors.
        for &(pos, half) in &[
            (Vec3::new(0.0, 0.0, 0.0), Vec3::splat(0.4)),
            (Vec3::new(4.0, 0.0, 4.0), Vec3::ZERO),
            (Vec3::new(-4.0, 0.0, -4.0), Vec3::splat(0.0)),
            (Vec3::new(-4.0001, 0.0, 3.9999), Vec3::splat(0.5)),
            (Vec3::new(0.0, 5.0, 0.0), Vec3::splat(0.4)),
            (Vec3::new(0.0, -5.0, 0.0), Vec3::splat(0.4)),
            // Oversized body spanning far more than MAX_CELLS_PER_ENTRY cells at both 4 m and 8 m.
            (Vec3::new(-6.0, 0.0, -6.0), Vec3::new(30.0, 6.0, 30.0)),
            // Extreme coordinates beyond i32 cell bounds.
            (Vec3::new(1.0e12, 0.0, -1.0e12), Vec3::splat(1.0)),
        ] {
            let entity = world.spawn_empty().id();
            bodies.push((
                entity,
                TestBody {
                    bounds: SpatialBounds::around(pos, half),
                    velocity: Vec3::ZERO,
                },
            ));
        }

        // Mixed widths, heights, stacked floors, negative coords, and moving actors.
        for index in 0..160 {
            let entity = world.spawn_empty().id();
            let floor_y = match index % 3 {
                0 => -6.0,
                1 => 0.0,
                _ => 6.0,
            };
            let pos = Vec3::new(
                range(&mut seed, -24.0, 24.0),
                floor_y + range(&mut seed, 0.0, 1.5),
                range(&mut seed, -24.0, 24.0),
            );
            let half_w = if index % 17 == 0 {
                range(&mut seed, 2.5, 6.0)
            } else {
                range(&mut seed, 0.0, 0.9)
            };
            let height = range(&mut seed, 0.0, 2.8);
            let vel = Vec3::new(
                range(&mut seed, -3.5, 3.5),
                range(&mut seed, -0.5, 0.5),
                range(&mut seed, -3.5, 3.5),
            );
            bodies.push((
                entity,
                TestBody {
                    bounds: SpatialBounds::cylinder_xz(pos.xz(), half_w, pos.y, pos.y + height),
                    velocity: vel,
                },
            ));
        }

        let queries = [
            SpatialBounds::around(Vec3::ZERO, Vec3::splat(4.0)),
            SpatialBounds::around(Vec3::new(4.0, 0.0, 4.0), Vec3::ZERO),
            SpatialBounds::around(Vec3::new(8.0, 0.0, 8.0), Vec3::ZERO),
            SpatialBounds::around(Vec3::new(-4.0, 0.0, -4.0), Vec3::splat(2.5)),
            SpatialBounds::around(Vec3::new(0.0, 5.5, 0.0), Vec3::new(3.0, 1.5, 3.0)),
            SpatialBounds::around(Vec3::new(0.0, -5.5, 0.0), Vec3::new(6.0, 2.0, 6.0)),
            SpatialBounds::around(Vec3::new(1.0e12, 0.0, -1.0e12), Vec3::splat(2.0)),
            SpatialBounds::around(Vec3::ZERO, Vec3::splat(60.0)),
        ];

        for cell_size in [4.0, DEFAULT_CELL_SIZE_M] {
            let mut grid = SpatialGrid::<()>::new(cell_size);
            let mut moving = bodies.clone();
            for tick in 0..8 {
                grid.clear();
                for (entity, body) in &mut moving {
                    if tick > 0 {
                        body.bounds = SpatialBounds::new(
                            body.bounds.min + body.velocity,
                            body.bounds.max + body.velocity,
                        );
                    }
                    grid.insert(*entity, body.bounds, ());
                }
                assert!(
                    grid.oversized_count() >= 2,
                    "cell={cell_size}: fixture must exercise the overflow list for both wide and extreme bodies"
                );

                for &query in &queries {
                    let expected: EntityHashSet = moving
                        .iter()
                        .filter(|(_, body)| body.bounds.intersects(query))
                        .map(|(entity, _)| *entity)
                        .collect();
                    let mut seen = EntityHashSet::default();
                    let mut visits = 0usize;
                    grid.query_aabb(query, |entity, bounds, ()| {
                        assert!(
                            seen.insert(entity),
                            "cell={cell_size} tick={tick}: entity {entity:?} yielded more than once for {query:?}"
                        );
                        assert!(bounds.intersects(query));
                        visits += 1;
                    });
                    assert_eq!(
                        visits,
                        expected.len(),
                        "cell={cell_size} tick={tick}, query {query:?}"
                    );
                    assert_eq!(
                        seen, expected,
                        "cell={cell_size} tick={tick}, query {query:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn distant_additions_do_not_grow_local_query_visits() {
        let mut grid = SpatialGrid::<()>::new(DEFAULT_CELL_SIZE_M);
        let mut world = World::new();
        let local_query = SpatialBounds::around(Vec3::ZERO, Vec3::splat(3.5));

        let mut local_count = 0;
        for x in -2..=2 {
            for z in -2..=2 {
                let pos = Vec3::new(
                    f32::from(i8::try_from(x).expect("small")) * 1.5,
                    0.5,
                    f32::from(i8::try_from(z).expect("small")) * 1.5,
                );
                let entity = world.spawn_empty().id();
                grid.insert(entity, SpatialBounds::around(pos, Vec3::splat(0.35)), ());
                local_count += 1;
            }
        }
        let mut baseline_visits = 0usize;
        grid.query_aabb(local_query, |_, _, ()| baseline_visits += 1);
        assert!(baseline_visits > 0 && baseline_visits <= local_count);

        for i in 0..500_i32 {
            let offset = 80.0 + i.checked_as::<f32>().expect("fits in f32") * 1.5;
            let entity = world.spawn_empty().id();
            grid.insert(
                entity,
                SpatialBounds::around(Vec3::new(offset, 0.5, offset), Vec3::splat(0.35)),
                (),
            );
        }
        let mut grown_visits = 0usize;
        grid.query_aabb(local_query, |_, _, ()| grown_visits += 1);
        assert_eq!(
            grown_visits, baseline_visits,
            "distant actors must not add visits to a local query"
        );
    }

    #[test]
    fn steady_state_rebuilds_keep_buffer_capacities_stable() {
        let mut world = World::new();
        let entities: Vec<Entity> = (0..100).map(|_| world.spawn_empty().id()).collect();
        let mut grid = SpatialGrid::<()>::new(DEFAULT_CELL_SIZE_M);
        let rebuild = |grid: &mut SpatialGrid<()>, shift: f32| {
            grid.clear();
            for (index, &entity) in entities.iter().enumerate() {
                let x = i32::try_from(index % 10)
                    .expect("mod 10")
                    .checked_as::<f32>()
                    .expect("fits")
                    * 1.6
                    + shift;
                let z = i32::try_from(index / 10)
                    .expect("div 10")
                    .checked_as::<f32>()
                    .expect("fits")
                    * 1.6;
                grid.insert(
                    entity,
                    SpatialBounds::around(Vec3::new(x, 0.5, z), Vec3::splat(0.4)),
                    (),
                );
            }
        };
        rebuild(&mut grid, 0.0);
        rebuild(&mut grid, 0.8);
        let warmed = grid.capacities();
        for step in 2..12_i32 {
            let shift = (step % 4).checked_as::<f32>().expect("fits") * 0.5;
            rebuild(&mut grid, shift);
            assert_eq!(
                grid.capacities(),
                warmed,
                "steady-state rebuild must reuse existing buffers"
            );
        }
    }

    #[derive(Component)]
    struct LivingActor;

    #[derive(Component)]
    struct InteractionStub;

    #[derive(Resource)]
    struct ActiveArea(Area);

    #[derive(Resource, Default)]
    struct FixedActorIndex(SpatialGrid<()>);

    #[derive(Resource, Default)]
    struct PostUpdateInteractionIndex(SpatialGrid<()>);

    fn rebuild_fixed_actors(
        active: Res<ActiveArea>,
        instances: Query<&AreaInstance>,
        mut index: ResMut<FixedActorIndex>,
        actors: Query<
            (Entity, &AreaMember, &Transform, Option<&Collider>),
            (With<LivingActor>, Without<Dead>),
        >,
    ) {
        index.0.clear();
        for (entity, member, transform, collider) in &actors {
            if !instances
                .get(member.0)
                .is_ok_and(|instance| instance.area == active.0)
            {
                continue;
            }
            let bounds = collider.map_or_else(
                || SpatialBounds::point(transform.translation),
                |collider| SpatialBounds::from_collider_unrotated(transform.translation, collider),
            );
            index.0.insert(entity, bounds, ());
        }
    }

    fn rebuild_post_update_interactions(
        active: Res<ActiveArea>,
        instances: Query<&AreaInstance>,
        mut index: ResMut<PostUpdateInteractionIndex>,
        targets: Query<(Entity, &AreaMember, &GlobalTransform), With<InteractionStub>>,
    ) {
        index.0.clear();
        for (entity, member, transform) in &targets {
            if !instances
                .get(member.0)
                .is_ok_and(|instance| instance.area == active.0)
            {
                continue;
            }
            index
                .0
                .insert(entity, SpatialBounds::point(transform.translation()), ());
        }
    }

    fn clear_on_reset(
        _: On<SessionReset>,
        mut fixed: ResMut<FixedActorIndex>,
        mut interaction: ResMut<PostUpdateInteractionIndex>,
    ) {
        fixed.0.clear();
        interaction.0.clear();
    }

    fn clear_on_transfer(
        mut fixed: ResMut<FixedActorIndex>,
        mut interaction: ResMut<PostUpdateInteractionIndex>,
    ) {
        fixed.0.clear();
        interaction.0.clear();
    }

    fn query_entities(grid: &SpatialGrid<()>, query: SpatialBounds) -> EntityHashSet {
        let mut out = EntityHashSet::default();
        grid.query_aabb(query, |entity, _, ()| {
            out.insert(entity);
        });
        out
    }

    fn lifecycle_test_app() -> App {
        let mut app = base_app(Duration::from_millis(20));
        add_session_reset_resources(&mut app);
        app.insert_resource(ActiveArea(Area::Surface))
            .init_resource::<FixedActorIndex>()
            .init_resource::<PostUpdateInteractionIndex>()
            .add_systems(
                FixedUpdate,
                rebuild_fixed_actors.run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                PostUpdate,
                rebuild_post_update_interactions
                    .after(TransformSystems::Propagate)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(OnEnter(GameState::Transferring), clear_on_transfer)
            .add_observer(clear_on_reset);
        finish_app(&mut app, 2);
        app
    }

    fn fixed_entities(app: &App, query: SpatialBounds) -> EntityHashSet {
        query_entities(&app.world().resource::<FixedActorIndex>().0, query)
    }

    fn interaction_entities(app: &App, query: SpatialBounds) -> EntityHashSet {
        query_entities(
            &app.world().resource::<PostUpdateInteractionIndex>().0,
            query,
        )
    }

    #[test]
    fn spawn_death_despawn_transfer_and_checkpoint_rebuild_leave_no_stale_candidates() {
        let mut app = lifecycle_test_app();
        let local = SpatialBounds::around(Vec3::ZERO, Vec3::splat(6.0));
        let surface = app
            .world_mut()
            .spawn(AreaInstance::awaiting_navigation(Area::Surface))
            .id();

        // Spawn: living actors (one stays alive across transfer), colliderless
        // interaction point, and a transformed child whose unpropagated local
        // position (-16, 1, 0) lies outside `local` while world (4, 1, 0) lies inside.
        let actor = app
            .world_mut()
            .spawn((
                LivingActor,
                AreaMember(surface),
                Collider::sphere(0.4),
                Transform::from_xyz(1.0, 0.5, 0.0),
            ))
            .id();
        let surviving_surface_actor = app
            .world_mut()
            .spawn((
                LivingActor,
                AreaMember(surface),
                Collider::sphere(0.4),
                Transform::from_xyz(-2.0, 0.5, 0.0),
            ))
            .id();
        let pickup = app
            .world_mut()
            .spawn((
                InteractionStub,
                AreaMember(surface),
                Transform::from_xyz(-1.5, 0.2, 0.5),
            ))
            .id();
        let parent = app
            .world_mut()
            .spawn((AreaMember(surface), Transform::from_xyz(20.0, 0.0, 0.0)))
            .id();
        let child = app
            .world_mut()
            .spawn((
                InteractionStub,
                AreaMember(surface),
                ChildOf(parent),
                Transform::from_xyz(-16.0, 1.0, 0.0),
            ))
            .id();
        app.update();

        assert_eq!(
            fixed_entities(&app, local),
            EntityHashSet::from_iter([actor, surviving_surface_actor])
        );
        assert_eq!(
            interaction_entities(&app, local),
            EntityHashSet::from_iter([pickup, child])
        );

        // Moving the parent carries the child outside `local` in the same frame
        // because the snapshot runs in PostUpdate after TransformSystems::Propagate.
        app.world_mut()
            .get_mut::<Transform>(parent)
            .expect("parent transform")
            .translation
            .x = 30.0;
        app.update();
        assert_eq!(
            interaction_entities(&app, local),
            EntityHashSet::from_iter([pickup])
        );
        app.world_mut()
            .get_mut::<Transform>(parent)
            .expect("parent transform")
            .translation
            .x = 20.0;
        app.update();
        assert_eq!(
            interaction_entities(&app, local),
            EntityHashSet::from_iter([pickup, child])
        );

        // Death removes actor from the living index while leaving other actors and targets.
        app.world_mut().entity_mut(actor).insert(Dead);
        app.update();
        assert_eq!(
            fixed_entities(&app, local),
            EntityHashSet::from_iter([surviving_surface_actor])
        );

        // Despawn removes the interaction target.
        app.world_mut().entity_mut(pickup).despawn();
        app.update();
        assert_eq!(
            interaction_entities(&app, local),
            EntityHashSet::from_iter([child])
        );

        // Transfer clears old snapshots immediately and excludes still-living
        // Surface entities after arrival in WormNest.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Transferring);
        app.update();
        assert!(app.world().resource::<FixedActorIndex>().0.is_empty());
        assert!(
            app.world()
                .resource::<PostUpdateInteractionIndex>()
                .0
                .is_empty()
        );

        let nest = app
            .world_mut()
            .spawn(AreaInstance::awaiting_navigation(Area::WormNest))
            .id();
        let nest_actor = app
            .world_mut()
            .spawn((
                LivingActor,
                AreaMember(nest),
                Collider::sphere(0.4),
                Transform::from_xyz(0.0, 0.5, 1.0),
            ))
            .id();
        app.world_mut().resource_mut::<ActiveArea>().0 = Area::WormNest;
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        assert_eq!(
            fixed_entities(&app, local),
            EntityHashSet::from_iter([nest_actor])
        );
        assert!(interaction_entities(&app, local).is_empty());

        // Checkpoint rebuild clears snapshots immediately via SessionReset.
        reset_session(app.world_mut());
        assert!(app.world().resource::<FixedActorIndex>().0.is_empty());
        assert!(
            app.world()
                .resource::<PostUpdateInteractionIndex>()
                .0
                .is_empty()
        );
        app.update();
        assert!(fixed_entities(&app, local).is_empty());
    }

    #[test]
    #[ignore = "measurement harness for #1168 comparing Avian broad-phase and SpatialGrid; run with --profile profiling -- --ignored --nocapture"]
    fn compare_avian_broad_phase_and_spatial_grid() {
        let fixtures = [
            BenchFixture::new("small-25", 25, 4.0, 50, 0),
            BenchFixture::new("sparse-500", 500, 4.0, 200, 0),
            BenchFixture::new("dense-100", 100, 1.3, 50, 0),
            BenchFixture::new("dense-100-plus-500-distant", 100, 1.3, 50, 500),
        ];
        for fixture in fixtures {
            measure_fixture(fixture);
        }
    }

    #[derive(Clone, Copy)]
    struct BenchFixture {
        name: &'static str,
        actors: usize,
        spacing: f32,
        static_props: usize,
        distant_actors: usize,
    }

    impl BenchFixture {
        const fn new(
            name: &'static str,
            actors: usize,
            spacing: f32,
            static_props: usize,
            distant_actors: usize,
        ) -> Self {
            Self {
                name,
                actors,
                spacing,
                static_props,
                distant_actors,
            }
        }
    }

    fn grid_side(count: usize) -> i32 {
        i32::try_from(
            usize::try_from(
                count
                    .checked_as::<f64>()
                    .expect("fits")
                    .sqrt()
                    .ceil()
                    .checked_as::<i64>()
                    .expect("fits"),
            )
            .expect("non-negative"),
        )
        .expect("small side")
    }

    fn measure_fixture(fixture: BenchFixture) {
        let total_actors = fixture.actors + fixture.distant_actors;
        let mut app = base_app(Duration::from_millis(20));
        let mut positions = Vec::with_capacity(total_actors);
        let mut entities = Vec::with_capacity(total_actors);
        let side = grid_side(fixture.actors);
        for i in 0..fixture.actors {
            let ix = i32::try_from(i).expect("fits") % side - side / 2;
            let iz = i32::try_from(i).expect("fits") / side - side / 2;
            let pos = Vec3::new(
                ix.checked_as::<f32>().expect("fits") * fixture.spacing,
                0.5,
                iz.checked_as::<f32>().expect("fits") * fixture.spacing,
            );
            positions.push(pos);
        }
        if fixture.distant_actors > 0 {
            let dside = grid_side(fixture.distant_actors);
            for i in 0..fixture.distant_actors {
                let ix = i32::try_from(i).expect("fits") % dside;
                let iz = i32::try_from(i).expect("fits") / dside;
                let pos = Vec3::new(
                    80.0 + ix.checked_as::<f32>().expect("fits") * 4.0,
                    0.5,
                    80.0 + iz.checked_as::<f32>().expect("fits") * 4.0,
                );
                positions.push(pos);
            }
        }
        for &pos in &positions {
            let entity = app
                .world_mut()
                .spawn((
                    LivingActor,
                    RigidBody::Kinematic,
                    CustomPositionIntegration,
                    Collider::sphere(0.4),
                    Transform::from_translation(pos),
                ))
                .id();
            entities.push(entity);
        }
        for p in 0..fixture.static_props {
            let offset = i32::try_from(p)
                .expect("fits")
                .checked_as::<f32>()
                .expect("fits")
                * 1.9;
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(1.0, 1.0, 1.0),
                Transform::from_xyz(offset - 30.0, 0.5, -1.0),
            ));
        }
        finish_app(&mut app, 3);

        // Warm Avian broad-phase on tick 0, then time the remaining ticks.
        let physics_ticks = 20u32;
        let mut physics_start = None;
        for tick in 0..physics_ticks {
            let nudge = if tick % 2 == 0 { 0.1 } else { -0.1 };
            for &entity in &entities {
                if let Some(mut transform) = app.world_mut().get_mut::<Transform>(entity) {
                    transform.translation.x += nudge;
                }
            }
            if tick == 1 {
                physics_start = Some(Instant::now());
            }
            app.update();
        }
        let physics_per_tick =
            physics_start.expect("physics_ticks > 1").elapsed() / (physics_ticks - 1);

        let local_positions = &positions[..fixture.actors];
        let query_radius = Vec3::new(2.0, 1.2, 2.0);
        let repeats = 20u32;
        let repeats_usize = usize::try_from(repeats).expect("fits");

        let mut brute_hits = 0usize;
        let brute_start = Instant::now();
        for _ in 0..repeats {
            for &pos in local_positions {
                let query = SpatialBounds::around(pos, query_radius);
                for &other in &positions {
                    if SpatialBounds::around(other, Vec3::splat(0.4)).intersects(query) {
                        brute_hits += 1;
                    }
                }
            }
        }
        let brute_time = brute_start.elapsed() / repeats;
        std::hint::black_box(brute_hits);

        let mut avian_hits = 0usize;
        let mut avian_total = 0usize;
        let mut state = bevy::ecs::system::SystemState::<(
            SpatialQuery,
            Query<(), With<LivingActor>>,
        )>::new(app.world_mut());
        let (spatial, living) = state.get(app.world()).expect("spatial query state");
        let avian_start = Instant::now();
        for _ in 0..repeats {
            for &pos in local_positions {
                let aabb = ColliderAabb::from_min_max(pos - query_radius, pos + query_radius);
                spatial.aabb_intersections_with_aabb_callback(aabb, |candidate| {
                    avian_total += 1;
                    if living.contains(candidate) {
                        avian_hits += 1;
                    }
                    true
                });
            }
        }
        let avian_time = avian_start.elapsed() / repeats;
        std::hint::black_box((avian_hits, avian_total));

        eprintln!(
            "fixture={} actors={} distant={} static_props={} avian_tick={:?} brute={:?} (hits={}) avian={:?} (hits={}, visited={})",
            fixture.name,
            fixture.actors,
            fixture.distant_actors,
            fixture.static_props,
            physics_per_tick,
            brute_time,
            brute_hits / repeats_usize,
            avian_time,
            avian_hits / repeats_usize,
            avian_total / repeats_usize,
        );

        for cell_size in [2.0_f32, 4.0, 8.0] {
            measure_grid(
                &entities,
                &positions,
                local_positions,
                query_radius,
                cell_size,
                repeats,
            );
        }
    }

    fn measure_grid(
        entities: &[Entity],
        positions: &[Vec3],
        local_positions: &[Vec3],
        query_radius: Vec3,
        cell_size: f32,
        repeats: u32,
    ) {
        let mut grid = SpatialGrid::<()>::new(cell_size);
        for (&entity, &pos) in entities.iter().zip(positions) {
            grid.insert(entity, SpatialBounds::around(pos, Vec3::splat(0.4)), ());
        }
        let rebuild_start = Instant::now();
        for _ in 0..repeats {
            grid.clear();
            for (&entity, &pos) in entities.iter().zip(positions) {
                grid.insert(entity, SpatialBounds::around(pos, Vec3::splat(0.4)), ());
            }
        }
        let rebuild_time = rebuild_start.elapsed() / repeats;

        let mut grid_hits = 0usize;
        let query_start = Instant::now();
        for _ in 0..repeats {
            for &pos in local_positions {
                let query = SpatialBounds::around(pos, query_radius);
                grid.query_aabb(query, |_, _, ()| {
                    grid_hits += 1;
                });
            }
        }
        let query_time = query_start.elapsed() / repeats;
        std::hint::black_box(grid_hits);
        let (e_cap, h_cap, n_cap, o_cap) = grid.capacities();
        eprintln!(
            "  grid cell={cell_size:.1}m rebuild={:?} query={:?} total={:?} (hits={}, cells={}, nodes={}, oversized={}, cap=({}, {}, {}, {}))",
            rebuild_time,
            query_time,
            rebuild_time + query_time,
            grid_hits / usize::try_from(repeats).expect("fits"),
            grid.occupied_cells(),
            grid.nodes.len(),
            grid.oversized_count(),
            e_cap,
            h_cap,
            n_cap,
            o_cap,
        );
    }
}
