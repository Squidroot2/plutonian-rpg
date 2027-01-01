use crate::content::{Areas, Footprint, SawjawChamber};
use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit, Dead, Hit},
    content::{EnemyDefinition, enemy_melee},
    enemy::{
        self, ChamberBounds, CorpseDrop, ENCOUNTER_GROUND_PROBE_RANGE, Enemy, EnemyPose,
        RenewedEncounter,
    },
    loading::EnemyVisuals,
    player::Player,
    terrain::{ground_heading, walkable_height},
    world::AreaId,
};
use avian3d::prelude::*;
use az::SaturatingAs;
use bevy::prelude::*;
use std::{cmp::Reverse, collections::BinaryHeap, sync::LazyLock};

pub(crate) use plutonian_asset_contracts::enemy::sawjaw::RELEASE_DURATION_S;
pub use plutonian_asset_contracts::enemy::sawjaw::{MODEL, RELEASE_CLIP};

pub const ROOST_FOOT_ANCHOR_OFFSET: Vec3 = Vec3::new(0.0, 0.74, 0.0);
pub const CORPSE_GROUND_OFFSET: f32 = 0.36;
pub(crate) const TORSO_RADIUS_M: f32 = 0.30;
pub(crate) const TORSO_LENGTH_M: f32 = 0.42;

const WING_SHOULDER_OFFSET_X_M: f32 = 0.38;
const WING_SHOULDER_OFFSET_Y_M: f32 = 0.04;
const WING_SHOULDER_RADIUS_M: f32 = 0.24;

const HOVER_OFFSET_M: f32 = 1.15;
const REAR_UP_OFFSET_M: f32 = 1.28;
const SWOOP_DIP_OFFSET_M: f32 = 0.98;
const RECOVERY_OFFSET_M: f32 = 1.05;
const RELEASE_DROP_M: f32 = 1.4;
const RETURN_ASCENT_SPEED_MPS: f32 = 3.2;
const ROOST_ARRIVAL_EPSILON_M: f32 = 0.05;

const SIGHT_ORIGIN_HEIGHT_M: f32 = 0.0;
const ATTACK_ORIGIN: Vec3 = Vec3::new(0.0, 0.0, 0.48);
const CHAMBER_SIGHT_RANGE_M: f32 = 22.0;
const TURN_SPEED_RAD_PS: f32 = 8.0;
const COMBAT_WEAVE_AMPLITUDE_M: f32 = 1.35;
const COMBAT_WEAVE_FREQUENCY_RAD_PS: f32 = 3.4;
const COMBAT_WEAVE_TAPER_DISTANCE_M: f32 = 2.4;
const COMBAT_WEAVE_STRIKE_FRACTION: f32 = 0.85;
const HOVER_BOB_AMPLITUDE_M: f32 = 0.09;
const HOVER_BOB_FREQUENCY_RAD_PS: f32 = 2.8;
const PHASE_OFFSET_WEIGHT_X: f32 = 0.7;
const PHASE_OFFSET_WEIGHT_Z: f32 = 0.3;
const RECOVERY_BOB_AMPLITUDE_M: f32 = 0.02;
const SWOOP_LUNGE_WINDOW_S: f32 = 0.15;
const SWOOP_LUNGE_SPEED_MPS: f32 = 5.0;
const SWOOP_MIN_DISTANCE_M: f32 = 1.10;
const ALTITUDE_RESPONSE: f32 = 5.0;
const CEILING_PROBE_RANGE_M: f32 = 2.5;
const CEILING_NORMAL_MAX_Y: f32 = -0.5;
const FLOOR_PROBE_START_HEIGHT_M: f32 = 0.3;
const CORPSE_DROP_MIN_S: f32 = 0.35;
const CORPSE_DROP_MAX_S: f32 = 0.72;
const CORPSE_DROP_GRAVITY_MPS2: f32 = 24.0;

/// How long a pursuing Sawjaw keeps chasing after losing sight while the player stays inside its chamber.
pub const SIGHT_LOSS_GRACE_S: f32 = 1.5;
/// Reserve the full wingbeat on straight paths and detours around rock columns.
const FLIGHT_CLEARANCE_RADIUS_M: f32 = 1.5;
const FLIGHT_CLEARANCE_HEIGHT_M: f32 = TORSO_RADIUS_M * 2.0;
const DETOUR_CELL_SIZE_M: f32 = 0.75;
const DETOUR_MAX_GRID_AXIS: usize = 64;
const DETOUR_WAYPOINT_REACHED_M: f32 = 0.45;
const DETOUR_GOAL_MOVED_M: f32 = 0.6;
const DETOUR_REPLAN_INTERVAL_S: f32 = 0.35;
const DETOUR_STALL_SECONDS: f32 = 0.5;
const DETOUR_PROGRESS_M: f32 = 0.15;
const DETOUR_CLOSE_GOAL_M: f32 = 2.0;
const ALTITUDE_PROBE_EPSILON_M: f32 = 0.1;

#[derive(Component)]
pub struct Sawjaw;

/// Encounter chamber and airborne flight limits supplied for a Sawjaw roost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SawjawBounds {
    /// Horizontal chamber footprint in which the player can wake and hold pursuit.
    pub chamber: ChamberBounds,
    /// Open space under the roosts where a bat can fly at full height.
    pub flight_xz: ChamberBounds,
    /// Minimum airborne root altitude reserving wingbeat clearance above the floor.
    pub min_y: f32,
    /// Maximum airborne root altitude reserving wingbeat clearance below the ceiling.
    pub max_y: f32,
    /// Authored floor height, used until the roost probes the floor below it.
    pub floor_y: f32,
}

/// The world bounds an authored chamber confines its bats to.
pub fn sawjaw_bounds(chamber: &SawjawChamber, areas: &Areas) -> SawjawBounds {
    let chamber = chamber
        .resolve(areas)
        .expect("validated Sawjaw chamber must resolve");
    let bounds = |footprint: Footprint| ChamberBounds {
        min_xz: Vec2::from_array(footprint.min),
        max_xz: Vec2::from_array(footprint.max),
    };
    SawjawBounds {
        chamber: bounds(chamber.chamber),
        flight_xz: bounds(chamber.flight_xz),
        min_y: chamber.min_y,
        max_y: chamber.max_y,
        floor_y: chamber.floor_y,
    }
}

impl SawjawBounds {
    pub(crate) fn clamp_altitude(self, y: f32) -> f32 {
        y.clamp(self.min_y, self.max_y)
    }
}

#[derive(Clone, Copy)]
struct ProbeAltitudes {
    primary_y: f32,
    secondary_y: Option<f32>,
}

impl ProbeAltitudes {
    fn single(y: f32) -> Self {
        Self {
            primary_y: y,
            secondary_y: None,
        }
    }

    fn between(travel_y: f32, start_y: f32) -> Self {
        Self {
            primary_y: travel_y,
            secondary_y: ((travel_y - start_y).abs() > ALTITUDE_PROBE_EPSILON_M).then_some(start_y),
        }
    }

    fn corridor_clear(
        self,
        spatial: &SpatialQuery,
        filter: &SpatialQueryFilter,
        from: Vec3,
        to: Vec3,
    ) -> bool {
        clear_flight_corridor(spatial, filter, from.with_y(self.primary_y), to)
            && self
                .secondary_y
                .is_none_or(|y| clear_flight_corridor(spatial, filter, from.with_y(y), to))
    }

    fn cell_clear(
        self,
        spatial: &SpatialQuery,
        shape: &Collider,
        center_xz: Vec2,
        filter: &SpatialQueryFilter,
    ) -> bool {
        shape_is_clear(
            spatial,
            shape,
            Vec3::new(center_xz.x, self.primary_y, center_xz.y),
            filter,
        ) && self.secondary_y.is_none_or(|y| {
            shape_is_clear(
                spatial,
                shape,
                Vec3::new(center_xz.x, y, center_xz.y),
                filter,
            )
        })
    }
}

/// Reusable A\* workspace stored in a system `Local` so detour replans do not
/// allocate temporary buffers on the fixed update path after warmup.
#[derive(Default)]
struct DetourScratch {
    passable: Vec<Option<bool>>,
    g_score: Vec<f32>,
    closed: Vec<bool>,
    came_from: Vec<Option<usize>>,
    open: BinaryHeap<Reverse<(u32, usize)>>,
    raw: Vec<Vec3>,
    points: Vec<Vec3>,
}

impl DetourScratch {
    fn prepare(&mut self, count: usize) {
        self.passable.clear();
        self.passable.resize(count, None);
        self.g_score.clear();
        self.g_score.resize(count, f32::INFINITY);
        self.closed.clear();
        self.closed.resize(count, false);
        self.came_from.clear();
        self.came_from.resize(count, None);
        self.open.clear();
        self.raw.clear();
        self.points.clear();
    }
}

#[derive(Default)]
struct FlightPath {
    waypoints: Vec<Vec3>,
    next: usize,
    goal: Option<Vec2>,
    replan_wait_s: f32,
    closest_m: f32,
    stalled_s: f32,
    used_fallback: bool,
}

impl FlightPath {
    fn clear(&mut self) {
        self.waypoints.clear();
        self.next = 0;
        self.goal = None;
        self.replan_wait_s = 0.0;
        self.closest_m = f32::INFINITY;
        self.stalled_s = 0.0;
        self.used_fallback = false;
    }

    fn steer(
        &mut self,
        spatial: &SpatialQuery,
        filter: &SpatialQueryFilter,
        scratch: &mut DetourScratch,
        position: Vec3,
        goal: Vec3,
        bounds: ChamberBounds,
        altitudes: ProbeAltitudes,
        fallback: Option<(ChamberBounds, ProbeAltitudes)>,
        delta: f32,
        allow_near_goal: bool,
    ) -> Option<(Vec3, bool)> {
        self.replan_wait_s = (self.replan_wait_s - delta).max(0.0);
        if altitudes.corridor_clear(spatial, filter, position, goal) {
            self.clear();
            return Some((goal, false));
        }

        let active_altitudes = if self.used_fallback {
            fallback.map_or(altitudes, |(_, fb_altitudes)| fb_altitudes)
        } else {
            altitudes
        };
        while self.next < self.waypoints.len() {
            let waypoint = self.waypoints[self.next];
            if position.xz().distance(waypoint.xz()) <= DETOUR_WAYPOINT_REACHED_M {
                self.next += 1;
                self.closest_m = f32::INFINITY;
                self.stalled_s = 0.0;
                continue;
            }
            if self.next + 1 < self.waypoints.len()
                && active_altitudes.corridor_clear(
                    spatial,
                    filter,
                    position,
                    self.waypoints[self.next + 1],
                )
            {
                self.next += 1;
                self.closest_m = f32::INFINITY;
                self.stalled_s = 0.0;
                continue;
            }
            break;
        }

        if let Some(current) = self.waypoints.get(self.next) {
            let distance = position.xz().distance(current.xz());
            if distance + DETOUR_PROGRESS_M < self.closest_m {
                self.closest_m = distance;
                self.stalled_s = 0.0;
            } else {
                self.stalled_s += delta;
            }
        }

        let goal_moved = self
            .goal
            .is_some_and(|saved| saved.distance(goal.xz()) > DETOUR_GOAL_MOVED_M);
        let stalled = self.stalled_s >= DETOUR_STALL_SECONDS;
        let outdated = self.next >= self.waypoints.len() || goal_moved || stalled;
        if self.goal.is_none() || (outdated && self.replan_wait_s <= 0.0) {
            self.replan_wait_s = DETOUR_REPLAN_INTERVAL_S;
            self.goal = Some(goal.xz());
            self.next = 0;
            self.closest_m = f32::INFINITY;
            self.stalled_s = 0.0;
            self.used_fallback = false;
            if plan_chamber_detour(
                spatial,
                filter,
                scratch,
                position,
                goal,
                bounds,
                altitudes,
                allow_near_goal,
                &mut self.waypoints,
            ) {
            } else if let Some((fb_bounds, fb_altitudes)) = fallback
                && plan_chamber_detour(
                    spatial,
                    filter,
                    scratch,
                    position,
                    goal,
                    fb_bounds,
                    fb_altitudes,
                    allow_near_goal,
                    &mut self.waypoints,
                )
            {
                self.used_fallback = true;
            } else {
                self.waypoints.clear();
            }
        }
        self.waypoints
            .get(self.next)
            .copied()
            .map(|point| (point.with_y(goal.y), self.used_fallback))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SawjawPhase {
    Roosting,
    Releasing {
        remaining: f32,
    },
    Pursuing,
    Windup {
        remaining: f32,
        locked_heading: Quat,
    },
    Recovery(f32),
    Returning,
}

#[derive(Component)]
pub struct SawjawFlight {
    pub phase: SawjawPhase,
    home: Transform,
    floor_y: f32,
    bite: enemy::Bite,
    speed: f32,
    sight_range: f32,
    bounds: SawjawBounds,
    weave_time_s: f32,
    phase_offset: f32,
    destination: Option<Vec3>,
    target_y: f32,
    lunge_velocity: Option<Vec3>,
    ascending_to_roost: bool,
    last_seen: Option<Vec3>,
    sight_lost_s: f32,
    flight_path: FlightPath,
}

impl SawjawFlight {
    pub(crate) fn with_bounds(
        roost_home: Transform,
        bite: enemy::Bite,
        speed: f32,
        bounds: SawjawBounds,
    ) -> Self {
        let phase_offset = roost_home.translation.x * PHASE_OFFSET_WEIGHT_X
            + roost_home.translation.z * PHASE_OFFSET_WEIGHT_Z;
        Self {
            phase: SawjawPhase::Roosting,
            home: roost_home,
            floor_y: bounds.floor_y,
            bite,
            speed,
            sight_range: CHAMBER_SIGHT_RANGE_M,
            bounds,
            weave_time_s: 0.0,
            phase_offset,
            destination: None,
            target_y: roost_home.translation.y,
            lunge_velocity: None,
            ascending_to_roost: false,
            last_seen: None,
            sight_lost_s: 0.0,
            flight_path: FlightPath::default(),
        }
    }

    pub(crate) fn floor_y(&self) -> f32 {
        self.floor_y
    }

    /// A grounded corpse fall from `start_y` to `floor_y + CORPSE_GROUND_OFFSET`.
    pub(crate) fn corpse_drop(&self, floor_y: f32, start_y: f32) -> CorpseDrop {
        let target_y = floor_y + CORPSE_GROUND_OFFSET;
        let duration = corpse_drop_duration(start_y, target_y);
        let elapsed = if start_y <= target_y { duration } else { 0.0 };
        CorpseDrop {
            start_y,
            target_y,
            elapsed,
            duration,
        }
    }

    fn begin_release(&mut self) {
        self.phase = SawjawPhase::Releasing {
            remaining: RELEASE_DURATION_S,
        };
        self.destination = None;
        self.lunge_velocity = None;
        self.ascending_to_roost = false;
        self.sight_lost_s = 0.0;
        self.flight_path.clear();
    }

    fn begin_return(&mut self) {
        if self.phase != SawjawPhase::Returning {
            self.flight_path.clear();
        }
        self.phase = SawjawPhase::Returning;
        self.last_seen = None;
        self.sight_lost_s = 0.0;
        self.lunge_velocity = None;
    }

    fn active_bounds(&self, position: Vec3) -> ChamberBounds {
        // The entrance is wider than the high flight box. Descend before
        // leaving it, then use the chamber walls and actual terrain collisions.
        if position.y > self.hover_y(REAR_UP_OFFSET_M)
            && self.bounds.flight_xz.contains(position.xz())
        {
            self.bounds.flight_xz
        } else {
            self.bounds.chamber
        }
    }

    fn release_clear_y(&self) -> f32 {
        self.bounds
            .clamp_altitude(self.home.translation.y - RELEASE_DROP_M)
    }

    fn hover_y(&self, offset: f32) -> f32 {
        self.bounds.clamp_altitude(self.floor_y + offset)
    }
}

pub(crate) struct SawjawPlugin;

impl Plugin for SawjawPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(crate::world::GroundArea, anchor_sawjaws)
            .add_systems(OnEnter(GameState::GameOver), cancel_sawjaws_on_player_death)
            .add_systems(
                Update,
                anchor_new_sawjaws
                    .before(enemy::ground_new_encounters)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (plan_sawjaw_actions, move_sawjaws)
                    .chain()
                    .after(enemy::snapshot_crowd)
                    .run_if(in_state(GameState::Playing))
                    .run_if(enemy::no_dialogue),
            )
            .add_systems(
                Update,
                (
                    (wake_sawjaws_on_hit, pose_sawjaws)
                        .chain()
                        .before(enemy::animate),
                    start_sawjaw_corpse_drop.before(enemy::advance_corpse_drop),
                )
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

/// Convert an authored ceiling foot anchor into the roosting entity root position.
pub(crate) const fn roost_root_from_anchor(anchor: Vec3) -> Vec3 {
    Vec3::new(
        anchor.x - ROOST_FOOT_ANCHOR_OFFSET.x,
        anchor.y - ROOST_FOOT_ANCHOR_OFFSET.y,
        anchor.z - ROOST_FOOT_ANCHOR_OFFSET.z,
    )
}

pub(crate) fn collider() -> Collider {
    Collider::compound(vec![
        (
            Vec3::ZERO,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Collider::capsule(TORSO_RADIUS_M, TORSO_LENGTH_M),
        ),
        (
            Vec3::new(-WING_SHOULDER_OFFSET_X_M, WING_SHOULDER_OFFSET_Y_M, 0.0),
            Quat::IDENTITY,
            Collider::sphere(WING_SHOULDER_RADIUS_M),
        ),
        (
            Vec3::new(WING_SHOULDER_OFFSET_X_M, WING_SHOULDER_OFFSET_Y_M, 0.0),
            Quat::IDENTITY,
            Collider::sphere(WING_SHOULDER_RADIUS_M),
        ),
    ])
}

/// Spawn a Sawjaw hanging from the authored ceiling foot anchor in `ceiling_anchor.translation`
/// with explicit chamber bounds and initial floor reference.
///
/// Subtracts [`ROOST_FOOT_ANCHOR_OFFSET`] to position the roosting model root.
pub(crate) fn spawn_with_bounds(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    ceiling_anchor: Transform,
    area: AreaId,
    class: enemy::EncounterClass,
    bounds: SawjawBounds,
) -> Entity {
    let config = enemy_melee(definition, HOVER_OFFSET_M);
    let roost_home = Transform {
        translation: roost_root_from_anchor(ceiling_anchor.translation),
        ..ceiling_anchor
    };
    enemy::spawn_enemy(
        commands,
        Sawjaw,
        visuals.get(&MODEL),
        roost_home,
        area,
        class,
        config.body,
        (
            SawjawFlight::with_bounds(roost_home, config.bite, config.movement.speed, bounds),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            collider(),
        ),
    )
}

fn clamp_xz(point: Vec3, bounds: ChamberBounds) -> Vec3 {
    Vec3::new(
        point.x.clamp(bounds.min_xz.x, bounds.max_xz.x),
        point.y,
        point.z.clamp(bounds.min_xz.y, bounds.max_xz.y),
    )
}

fn clearance_collider() -> &'static Collider {
    static SHAPE: LazyLock<Collider> =
        LazyLock::new(|| Collider::cylinder(FLIGHT_CLEARANCE_RADIUS_M, FLIGHT_CLEARANCE_HEIGHT_M));
    &SHAPE
}

fn shape_is_clear(
    spatial: &SpatialQuery,
    shape: &Collider,
    center: Vec3,
    filter: &SpatialQueryFilter,
) -> bool {
    let mut clear = true;
    spatial.shape_intersections_callback(shape, center, Quat::IDENTITY, filter, |_| {
        clear = false;
        false
    });
    clear
}

fn clear_flight_corridor(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    from: Vec3,
    to: Vec3,
) -> bool {
    let delta = (to - from).with_y(0.0);
    let distance = delta.length();
    if distance <= f32::EPSILON {
        return true;
    }
    let Ok(direction) = Dir3::new(delta) else {
        return true;
    };
    spatial
        .cast_shape(
            clearance_collider(),
            from,
            Quat::IDENTITY,
            direction,
            &ShapeCastConfig::from_max_distance(distance),
            filter,
        )
        .is_none()
}

struct DetourGrid {
    min_xz: Vec2,
    step: Vec2,
    cols: usize,
    rows: usize,
    altitudes: ProbeAltitudes,
    start_cell: usize,
}

impl DetourGrid {
    fn new(bounds: ChamberBounds, altitudes: ProbeAltitudes, start: Vec2) -> Option<Self> {
        let size = bounds.max_xz - bounds.min_xz;
        if size.x <= 0.0 || size.y <= 0.0 {
            return None;
        }
        let cols = (size.x / DETOUR_CELL_SIZE_M)
            .ceil()
            .saturating_as::<usize>()
            .clamp(1, DETOUR_MAX_GRID_AXIS);
        let rows = (size.y / DETOUR_CELL_SIZE_M)
            .ceil()
            .saturating_as::<usize>()
            .clamp(1, DETOUR_MAX_GRID_AXIS);
        let cols_f = f32::from(u16::try_from(cols).expect("grid width capped"));
        let rows_f = f32::from(u16::try_from(rows).expect("grid height capped"));
        let mut grid = Self {
            min_xz: bounds.min_xz,
            step: Vec2::new(size.x / cols_f, size.y / rows_f),
            cols,
            rows,
            altitudes,
            start_cell: 0,
        };
        grid.start_cell = grid.cell_index(start);
        Some(grid)
    }

    fn cell_index(&self, point: Vec2) -> usize {
        let col = ((point.x - self.min_xz.x) / self.step.x)
            .floor()
            .saturating_as::<usize>()
            .min(self.cols - 1);
        let row = ((point.y - self.min_xz.y) / self.step.y)
            .floor()
            .saturating_as::<usize>()
            .min(self.rows - 1);
        row * self.cols + col
    }

    fn cell_center_xz(&self, index: usize) -> Vec2 {
        let col = u16::try_from(index % self.cols).expect("grid column capped");
        let row = u16::try_from(index / self.cols).expect("grid row capped");
        Vec2::new(
            self.min_xz.x + (f32::from(col) + 0.5) * self.step.x,
            self.min_xz.y + (f32::from(row) + 0.5) * self.step.y,
        )
    }

    fn is_passable(
        &self,
        index: usize,
        passable: &mut [Option<bool>],
        shape: &Collider,
        spatial: &SpatialQuery,
        filter: &SpatialQueryFilter,
    ) -> bool {
        if index == self.start_cell {
            return true;
        }
        if let Some(cached) = passable[index] {
            return cached;
        }
        let clear = self
            .altitudes
            .cell_clear(spatial, shape, self.cell_center_xz(index), filter);
        passable[index] = Some(clear);
        clear
    }
}

fn plan_chamber_detour(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    scratch: &mut DetourScratch,
    start: Vec3,
    goal: Vec3,
    bounds: ChamberBounds,
    altitudes: ProbeAltitudes,
    allow_near_goal: bool,
    out: &mut Vec<Vec3>,
) -> bool {
    let Some(grid) = DetourGrid::new(bounds, altitudes, start.xz()) else {
        return false;
    };
    let goal_cell = grid.cell_index(goal.xz());
    let goal_xz = goal.xz();
    scratch.prepare(grid.cols * grid.rows);
    let shape = clearance_collider();

    scratch.g_score[grid.start_cell] = 0.0;
    let start_h = grid.cell_center_xz(grid.start_cell).distance(goal_xz);
    scratch
        .open
        .push(Reverse((start_h.to_bits(), grid.start_cell)));

    let mut best_cell = grid.start_cell;
    let mut best_dist = start_h;
    let mut reached_goal = false;

    while let Some(Reverse((_, current))) = scratch.open.pop() {
        if scratch.closed[current] {
            continue;
        }
        scratch.closed[current] = true;
        if current == goal_cell {
            reached_goal = true;
            break;
        }
        let current_center = grid.cell_center_xz(current);
        let current_dist = current_center.distance(goal_xz);
        if current_dist < best_dist {
            best_dist = current_dist;
            best_cell = current;
        }
        expand_detour_neighbors(
            &grid,
            current,
            current_center,
            goal_xz,
            scratch,
            shape,
            spatial,
            filter,
        );
    }

    let end_cell = if reached_goal {
        goal_cell
    } else if allow_near_goal && best_cell != grid.start_cell && best_dist <= DETOUR_CLOSE_GOAL_M {
        best_cell
    } else {
        return false;
    };

    let mut cursor = end_cell;
    while cursor != grid.start_cell {
        let center = grid.cell_center_xz(cursor);
        scratch.raw.push(Vec3::new(center.x, goal.y, center.y));
        let Some(prev) = scratch.came_from[cursor] else {
            return false;
        };
        cursor = prev;
    }
    scratch.raw.reverse();
    if reached_goal {
        scratch.raw.push(goal);
    }
    smooth_detour(spatial, filter, scratch, start, altitudes, out);
    true
}

fn expand_detour_neighbors(
    grid: &DetourGrid,
    current: usize,
    current_center: Vec2,
    goal_xz: Vec2,
    scratch: &mut DetourScratch,
    shape: &Collider,
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
) {
    let col = isize::try_from(current % grid.cols).expect("grid column capped");
    let row = isize::try_from(current / grid.cols).expect("grid row capped");
    let cols = isize::try_from(grid.cols).expect("grid width capped");
    let rows = isize::try_from(grid.rows).expect("grid height capped");
    for (dc, dr) in [
        (-1_isize, 0_isize),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
        (1, 1),
    ] {
        let nc = col + dc;
        let nr = row + dr;
        if nc < 0 || nc >= cols || nr < 0 || nr >= rows {
            continue;
        }
        let neighbor = usize::try_from(nr * cols + nc).expect("non-negative cell index");
        if scratch.closed[neighbor]
            || !grid.is_passable(neighbor, &mut scratch.passable, shape, spatial, filter)
        {
            continue;
        }
        if dc != 0 && dr != 0 {
            let adj_x = usize::try_from(row * cols + nc).expect("non-negative cell index");
            let adj_z = usize::try_from(nr * cols + col).expect("non-negative cell index");
            if !grid.is_passable(adj_x, &mut scratch.passable, shape, spatial, filter)
                || !grid.is_passable(adj_z, &mut scratch.passable, shape, spatial, filter)
            {
                continue;
            }
        }
        let neighbor_center = grid.cell_center_xz(neighbor);
        let tentative_g = scratch.g_score[current] + current_center.distance(neighbor_center);
        if tentative_g < scratch.g_score[neighbor] {
            scratch.came_from[neighbor] = Some(current);
            scratch.g_score[neighbor] = tentative_g;
            let f = tentative_g + neighbor_center.distance(goal_xz);
            scratch.open.push(Reverse((f.to_bits(), neighbor)));
        }
    }
}

fn smooth_detour(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    scratch: &mut DetourScratch,
    start: Vec3,
    altitudes: ProbeAltitudes,
    out: &mut Vec<Vec3>,
) {
    out.clear();
    if scratch.raw.is_empty() {
        return;
    }
    scratch.points.clear();
    scratch.points.push(start);
    scratch.points.extend_from_slice(&scratch.raw);
    let mut i = 0;
    while i + 1 < scratch.points.len() {
        let from = scratch.points[i];
        let next_i = ((i + 1)..scratch.points.len())
            .rev()
            .find(|&j| altitudes.corridor_clear(spatial, filter, from, scratch.points[j]))
            .unwrap_or(i + 1);
        out.push(scratch.points[next_i]);
        i = next_i;
    }
}

fn hover_bob(time_s: f32, phase_offset: f32, amplitude: f32) -> f32 {
    (time_s * HOVER_BOB_FREQUENCY_RAD_PS + phase_offset).sin() * amplitude
}

fn release_altitude(start_y: f32, clear_y: f32, remaining: f32) -> f32 {
    let progress = if RELEASE_DURATION_S <= 0.0 {
        1.0
    } else {
        (1.0 - remaining / RELEASE_DURATION_S).clamp(0.0, 1.0)
    };
    let eased = progress * progress;
    start_y + (clear_y - start_y) * eased
}

fn corpse_drop_duration(start_y: f32, target_y: f32) -> f32 {
    let height = (start_y - target_y).max(0.0);
    (2.0 * height / CORPSE_DROP_GRAVITY_MPS2)
        .sqrt()
        .clamp(CORPSE_DROP_MIN_S, CORPSE_DROP_MAX_S)
}

fn combat_weave_target(
    position: Vec3,
    target: Vec3,
    floor_y: f32,
    time_s: f32,
    phase_offset: f32,
    strike_range: f32,
    bounds: SawjawBounds,
) -> Vec3 {
    let delta_xz = (target - position).with_y(0.0);
    let distance = delta_xz.length();
    let forward = delta_xz.normalize_or_zero();
    let right = Vec3::new(-forward.z, 0.0, forward.x);
    let taper = ((distance - strike_range * COMBAT_WEAVE_STRIKE_FRACTION)
        / COMBAT_WEAVE_TAPER_DISTANCE_M)
        .clamp(0.0, 1.0);
    let sway = (time_s * COMBAT_WEAVE_FREQUENCY_RAD_PS + phase_offset).sin()
        * COMBAT_WEAVE_AMPLITUDE_M
        * taper;
    let y = bounds.clamp_altitude(
        floor_y + HOVER_OFFSET_M + hover_bob(time_s, phase_offset, HOVER_BOB_AMPLITUDE_M),
    );
    clamp_xz(
        Vec3::new(target.x, y, target.z) + right * sway,
        bounds.chamber,
    )
}

fn anchor_sawjaws(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<Enemy>, With<crate::nemi::Nemi>)>>,
    mut bats: Query<(&crate::world::AreaMember, &mut Transform, &mut SawjawFlight), With<Sawjaw>>,
) {
    if bats.is_empty() {
        return;
    }
    let filter = SpatialQueryFilter::from_excluded_entities(
        actors
            .iter()
            .chain(scope.exclude_other_colliders(colliders.iter())),
    );
    for (owner, mut transform, mut flight) in &mut bats {
        if !scope.owns(owner) {
            continue;
        }
        anchor_sawjaw(&spatial, &filter, &mut transform, &mut flight);
    }
}

fn anchor_new_sawjaws(
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<Enemy>, With<crate::nemi::Nemi>)>>,
    mut bats: Query<(&mut Transform, &mut SawjawFlight), (With<Sawjaw>, With<RenewedEncounter>)>,
) {
    if bats.is_empty() {
        return;
    }
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (mut transform, mut flight) in &mut bats {
        anchor_sawjaw(&spatial, &filter, &mut transform, &mut flight);
    }
}

fn anchor_sawjaw(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    transform: &mut Transform,
    flight: &mut SawjawFlight,
) {
    if let Some(ceiling) = spatial.cast_ray(
        transform.translation,
        Dir3::Y,
        CEILING_PROBE_RANGE_M,
        true,
        filter,
    ) && ceiling.normal.y <= CEILING_NORMAL_MAX_Y
    {
        let ceiling_y = transform.translation.y + ceiling.distance;
        transform.translation.y = ceiling_y - ROOST_FOOT_ANCHOR_OFFSET.y;
        flight.home.translation = transform.translation;
        flight.target_y = transform.translation.y;
    }
    let probe_origin = transform.translation + Vec3::Y * FLOOR_PROBE_START_HEIGHT_M;
    if let Some(floor_y) = walkable_height(
        spatial,
        filter,
        probe_origin,
        ENCOUNTER_GROUND_PROBE_RANGE,
        0.0,
    ) {
        flight.floor_y = floor_y;
    }
}

fn wake_sawjaws_on_hit(
    mut hits: MessageReader<ConfirmedHit>,
    mut bats: Query<&mut SawjawFlight, (With<Sawjaw>, Without<Dead>)>,
) {
    for hit in hits.read() {
        if let Ok(mut flight) = bats.get_mut(hit.target)
            && flight.phase == SawjawPhase::Roosting
        {
            flight.begin_release();
        }
    }
}

fn plan_sawjaw_actions(
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut bats: Query<
        (Entity, &mut SawjawFlight, &mut Transform),
        (With<Sawjaw>, Without<Player>, Without<Dead>),
    >,
    mut hits: MessageWriter<Hit>,
    crowd: Res<enemy::PursuitCrowd>,
    mut detour_scratch: Local<DetourScratch>,
) {
    let delta = time.delta_secs();
    let player = player.single().ok();
    for (entity, mut flight, mut transform) in &mut bats {
        flight.weave_time_s += delta;
        flight.destination = None;
        flight.lunge_velocity = None;
        if flight.phase != SawjawPhase::Returning {
            flight.ascending_to_roost = false;
        }

        if step_release(
            delta,
            player,
            transform.translation,
            &spatial,
            &crowd.sight,
            &mut flight,
        ) {
            continue;
        }

        let Some((player_entity, player_transform)) = player else {
            disengage_sawjaw(
                transform.translation,
                delta,
                &spatial,
                &crowd.sight,
                &mut detour_scratch,
                &mut flight,
            );
            continue;
        };
        let target = player_transform.translation;
        let in_chamber = flight.bounds.chamber.contains(target.xz());
        if !in_chamber {
            disengage_sawjaw(
                transform.translation,
                delta,
                &spatial,
                &crowd.sight,
                &mut detour_scratch,
                &mut flight,
            );
            continue;
        }

        let position = transform.translation;
        let to_target = target - position;
        let sees_player =
            sawjaw_sees_player(&spatial, &crowd.sight, position, target, flight.sight_range);
        if sees_player {
            flight.last_seen = Some(target);
            flight.sight_lost_s = 0.0;
        }

        let sight = SpatialQueryFilter::from_excluded_entities([entity, player_entity]);
        if step_active_attack(
            delta,
            entity,
            player_entity,
            target,
            &spatial,
            &sight,
            &mut flight,
            &mut transform,
            &mut hits,
        ) {
            continue;
        }

        match flight.phase {
            SawjawPhase::Roosting => {
                if sees_player {
                    flight.begin_release();
                    flight.last_seen = Some(target);
                }
            }
            SawjawPhase::Returning => {
                disengage_sawjaw(
                    position,
                    delta,
                    &spatial,
                    &crowd.sight,
                    &mut detour_scratch,
                    &mut flight,
                );
            }
            SawjawPhase::Pursuing => {
                plan_sawjaw_pursuit(
                    delta,
                    entity,
                    position,
                    target,
                    to_target,
                    sees_player,
                    &spatial,
                    &crowd,
                    &mut detour_scratch,
                    &mut flight,
                    &mut transform,
                );
            }
            SawjawPhase::Releasing { .. }
            | SawjawPhase::Windup { .. }
            | SawjawPhase::Recovery(_) => {}
        }
    }
}

fn sawjaw_sees_player(
    spatial: &SpatialQuery,
    sight: &SpatialQueryFilter,
    position: Vec3,
    target: Vec3,
    sight_range: f32,
) -> bool {
    (target - position).length_squared() < sight_range * sight_range
        && enemy::clear_path(
            spatial,
            sight,
            position + Vec3::Y * SIGHT_ORIGIN_HEIGHT_M,
            target,
        )
}

fn plan_sawjaw_pursuit(
    delta: f32,
    entity: Entity,
    position: Vec3,
    target: Vec3,
    to_target: Vec3,
    sees_player: bool,
    spatial: &SpatialQuery,
    crowd: &enemy::PursuitCrowd,
    scratch: &mut DetourScratch,
    flight: &mut SawjawFlight,
    transform: &mut Transform,
) {
    if !sees_player {
        flight.sight_lost_s += delta;
        let Some(last_seen) = flight.last_seen else {
            disengage_sawjaw(position, delta, spatial, &crowd.sight, scratch, flight);
            return;
        };
        if flight.sight_lost_s >= SIGHT_LOSS_GRACE_S {
            disengage_sawjaw(position, delta, spatial, &crowd.sight, scratch, flight);
            return;
        }
        let goal = clamp_xz(
            last_seen.with_y(flight.hover_y(HOVER_OFFSET_M)),
            flight.bounds.chamber,
        );
        flight.target_y = goal.y;
        if position.xz().distance(goal.xz()) > enemy::HOME_ARRIVAL_RADIUS {
            let active = flight.active_bounds(position);
            let altitudes = ProbeAltitudes::between(goal.y, position.y);
            let steered = flight
                .flight_path
                .steer(
                    spatial,
                    &crowd.sight,
                    scratch,
                    position,
                    goal,
                    active,
                    altitudes,
                    None,
                    delta,
                    true,
                )
                .map_or(goal, |(point, _)| point);
            flight.destination = Some(steered.with_y(goal.y));
        }
        return;
    }

    let enemy::BiteApproach::Advance { waypoint } = crowd.bite_approach(
        entity,
        position,
        target,
        flight.bite,
        Some(flight.bounds.chamber),
        |point| enemy::clear_path(spatial, &crowd.sight, position, point.with_y(position.y)),
    ) else {
        let locked_heading = ground_heading(to_target);
        transform.rotation = locked_heading;
        flight.flight_path.clear();
        flight.phase = SawjawPhase::Windup {
            remaining: flight.bite.windup,
            locked_heading,
        };
        flight.target_y = flight.hover_y(REAR_UP_OFFSET_M);
        return;
    };
    let weave = combat_weave_target(
        position,
        target,
        flight.floor_y,
        flight.weave_time_s,
        flight.phase_offset,
        flight.bite.range,
        flight.bounds,
    );
    flight.target_y = weave.y;
    let altitudes = ProbeAltitudes::between(weave.y, position.y);
    if let Some(pass) = waypoint {
        flight.flight_path.clear();
        flight.destination = Some(pass.with_y(weave.y));
    } else if altitudes.corridor_clear(spatial, &crowd.sight, position, weave) {
        flight.flight_path.clear();
        flight.destination = Some(weave);
    } else if altitudes.corridor_clear(spatial, &crowd.sight, position, target) {
        flight.flight_path.clear();
        flight.destination = Some(target.with_y(weave.y));
    } else {
        let goal = clamp_xz(target.with_y(weave.y), flight.bounds.chamber);
        let active = flight.active_bounds(position);
        let steered = flight
            .flight_path
            .steer(
                spatial,
                &crowd.sight,
                scratch,
                position,
                goal,
                active,
                altitudes,
                None,
                delta,
                true,
            )
            .map_or(goal, |(point, _)| point);
        flight.destination = Some(steered.with_y(weave.y));
    }
}

fn step_release(
    delta: f32,
    player: Option<(Entity, &Transform)>,
    position: Vec3,
    spatial: &SpatialQuery,
    sight: &SpatialQueryFilter,
    flight: &mut SawjawFlight,
) -> bool {
    let SawjawPhase::Releasing { remaining } = flight.phase else {
        return false;
    };
    if let Some((_, player_transform)) = player {
        let target = player_transform.translation;
        if flight.bounds.chamber.contains(target.xz())
            && sawjaw_sees_player(spatial, sight, position, target, flight.sight_range)
        {
            flight.last_seen = Some(target);
            flight.sight_lost_s = 0.0;
        }
    }
    let next = (remaining - delta).max(0.0);
    flight.target_y = release_altitude(flight.home.translation.y, flight.release_clear_y(), next);
    if next <= 0.0 {
        let player_in_chamber = player.is_some_and(|(_, player_transform)| {
            flight
                .bounds
                .chamber
                .contains(player_transform.translation.xz())
        });
        flight.phase = if player_in_chamber {
            SawjawPhase::Pursuing
        } else {
            SawjawPhase::Returning
        };
    } else {
        flight.phase = SawjawPhase::Releasing { remaining: next };
    }
    true
}

fn disengage_sawjaw(
    position: Vec3,
    delta: f32,
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    scratch: &mut DetourScratch,
    flight: &mut SawjawFlight,
) {
    if flight.phase == SawjawPhase::Roosting {
        return;
    }
    flight.begin_return();
    let return_point = clamp_xz(
        flight.home.translation.with_y(flight.bounds.max_y),
        flight.bounds.flight_xz,
    );
    if flight.ascending_to_roost
        || position.xz().distance(return_point.xz()) < enemy::HOME_ARRIVAL_RADIUS
    {
        flight.ascending_to_roost = true;
        flight.target_y = flight.home.translation.y;
        flight.flight_path.clear();
    } else {
        let active = flight.active_bounds(position);
        let low_y = flight.hover_y(HOVER_OFFSET_M);
        // Stay below the sloping roof until back under the roosts, or descend
        // into chamber height when routing around a column outside flight_xz.
        let normal_y = if flight.bounds.flight_xz.contains(position.xz()) {
            return_point.y
        } else {
            low_y
        };
        let altitudes = ProbeAltitudes::between(normal_y, position.y);
        let fallback = (active != flight.bounds.chamber)
            .then_some((flight.bounds.chamber, ProbeAltitudes::single(low_y)));
        let (destination, used_fallback) = flight
            .flight_path
            .steer(
                spatial,
                filter,
                scratch,
                position,
                return_point,
                active,
                altitudes,
                fallback,
                delta,
                false,
            )
            .unwrap_or((return_point, false));
        flight.target_y = if !used_fallback { normal_y } else { low_y };
        flight.destination = Some(destination.with_y(flight.target_y));
    }
}

fn cancel_sawjaws_on_player_death(
    mut bats: Query<(&mut SawjawFlight, &mut EnemyPose), (With<Sawjaw>, Without<Dead>)>,
) {
    for (mut flight, mut pose) in &mut bats {
        if flight.phase == SawjawPhase::Roosting {
            pose.set_if_neq(EnemyPose::Idle);
        } else {
            flight.begin_return();
            pose.set_if_neq(EnemyPose::Moving);
        }
    }
}

fn step_active_attack(
    delta: f32,
    entity: Entity,
    player_entity: Entity,
    target: Vec3,
    spatial: &SpatialQuery,
    sight: &SpatialQueryFilter,
    flight: &mut SawjawFlight,
    transform: &mut Transform,
    hits: &mut MessageWriter<Hit>,
) -> bool {
    match flight.phase {
        SawjawPhase::Windup {
            remaining,
            locked_heading,
        } => {
            transform.rotation = locked_heading;
            match enemy::step_windup(remaining, delta, flight.bite.recovery) {
                enemy::AttackStep::Impact { recovery } => {
                    if enemy::bite_contact(
                        spatial,
                        sight,
                        transform,
                        target,
                        flight.bite.range,
                        ATTACK_ORIGIN,
                    ) {
                        hits.write(Hit {
                            source: entity,
                            target: player_entity,
                            damage: flight.bite.damage,
                            contact: None,
                        });
                    }
                    flight.phase = SawjawPhase::Recovery(recovery);
                    flight.target_y = flight.hover_y(RECOVERY_OFFSET_M);
                }
                enemy::AttackStep::Windup(next) => {
                    if remaining <= SWOOP_LUNGE_WINDOW_S {
                        let horizontal = (target - transform.translation).with_y(0.0);
                        if horizontal.length_squared() > SWOOP_MIN_DISTANCE_M * SWOOP_MIN_DISTANCE_M
                        {
                            let forward =
                                (locked_heading * Vec3::Z).with_y(0.0).normalize_or_zero();
                            flight.lunge_velocity = Some(forward * SWOOP_LUNGE_SPEED_MPS);
                        }
                        flight.target_y = flight.hover_y(SWOOP_DIP_OFFSET_M);
                    } else {
                        flight.target_y = flight.hover_y(REAR_UP_OFFSET_M);
                    }
                    flight.phase = SawjawPhase::Windup {
                        remaining: next,
                        locked_heading,
                    };
                }
                _ => {}
            }
            true
        }
        SawjawPhase::Recovery(remaining) => {
            flight.target_y = flight.hover_y(
                RECOVERY_OFFSET_M
                    + hover_bob(
                        flight.weave_time_s,
                        flight.phase_offset,
                        RECOVERY_BOB_AMPLITUDE_M,
                    ),
            );
            flight.phase = match enemy::step_recovery(remaining, delta) {
                enemy::AttackStep::Finished => SawjawPhase::Pursuing,
                enemy::AttackStep::Recovery(next) => SawjawPhase::Recovery(next),
                _ => SawjawPhase::Pursuing,
            };
            true
        }
        _ => false,
    }
}

fn move_sawjaws(
    time: Res<Time<Fixed>>,
    mover: MoveAndSlide,
    mut bats: Query<
        (Entity, &mut Transform, &Collider, &mut SawjawFlight),
        (With<Sawjaw>, Without<Dead>),
    >,
) {
    let delta = time.delta_secs();
    for (entity, mut transform, collider, mut flight) in &mut bats {
        if flight.phase == SawjawPhase::Roosting {
            continue;
        }
        if matches!(flight.phase, SawjawPhase::Releasing { .. }) {
            transform.translation.y = flight.target_y;
            continue;
        }
        if flight.ascending_to_roost {
            ascend_to_roost(delta, &mut transform, &mut flight);
            continue;
        }

        let position = transform.translation;
        let horizontal_velocity = if let Some(lunge) = flight.lunge_velocity {
            lunge.with_y(0.0)
        } else if let Some(destination) = flight.destination {
            let toward = (destination - position).with_y(0.0);
            if toward.length_squared() >= enemy::DESTINATION_EPSILON_SQUARED {
                transform.rotation = transform
                    .rotation
                    .slerp(ground_heading(toward), (TURN_SPEED_RAD_PS * delta).min(1.0));
                toward.clamp_length_max(flight.speed * delta) / delta
            } else {
                Vec3::ZERO
            }
        } else {
            Vec3::ZERO
        };

        let moved_pos = if horizontal_velocity.length_squared() > 0.0 {
            let filter = SpatialQueryFilter::from_excluded_entities([entity]);
            let slid = enemy::slide_enemy(
                &mover,
                collider,
                position,
                transform.rotation,
                horizontal_velocity,
                delta,
                &filter,
            );
            // The entrance is wider than the high flight box. Descend before
            // leaving it, then use the chamber walls and actual terrain collisions.
            clamp_xz(slid, flight.active_bounds(position))
        } else {
            position
        };

        let next_y =
            position.y + (flight.target_y - position.y) * (ALTITUDE_RESPONSE * delta).min(1.0);
        let clamped_y = flight.bounds.clamp_altitude(next_y);
        transform.translation = moved_pos.with_y(clamped_y);
    }
}

fn ascend_to_roost(delta: f32, transform: &mut Transform, flight: &mut SawjawFlight) {
    let target = flight.home.translation;
    let delta_y = target.y - transform.translation.y;
    let vertical_step = RETURN_ASCENT_SPEED_MPS * delta;
    let horizontal = (target - transform.translation).with_y(0.0);
    let horizontal_step_max = flight.speed * delta;
    let vertical_arrived = delta_y.abs() <= vertical_step.max(ROOST_ARRIVAL_EPSILON_M);
    let horizontal_arrived =
        horizontal.length() <= horizontal_step_max.max(ROOST_ARRIVAL_EPSILON_M);
    if vertical_arrived && horizontal_arrived {
        transform.translation = target;
        transform.rotation = flight.home.rotation;
        flight.phase = SawjawPhase::Roosting;
        flight.ascending_to_roost = false;
    } else {
        let horizontal_step = horizontal.clamp_length_max(horizontal_step_max);
        transform.translation.x += horizontal_step.x;
        transform.translation.z += horizontal_step.z;
        if vertical_arrived {
            transform.translation.y = target.y;
        } else {
            transform.translation.y += delta_y.signum() * vertical_step;
        }
        transform.rotation = transform
            .rotation
            .slerp(flight.home.rotation, (TURN_SPEED_RAD_PS * delta).min(1.0));
    }
}

fn pose_sawjaws(mut bats: Query<(&SawjawFlight, &mut EnemyPose), (With<Sawjaw>, Without<Dead>)>) {
    for (flight, mut pose) in &mut bats {
        pose.set_if_neq(match flight.phase {
            SawjawPhase::Roosting => EnemyPose::Idle,
            SawjawPhase::Releasing { .. } => EnemyPose::Extra(RELEASE_CLIP),
            SawjawPhase::Pursuing | SawjawPhase::Returning => EnemyPose::Moving,
            SawjawPhase::Windup { .. } | SawjawPhase::Recovery(_) => EnemyPose::Attacking,
        });
    }
}

fn start_sawjaw_corpse_drop(
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<Enemy>, With<crate::nemi::Nemi>)>>,
    bats: Query<
        (Entity, &Transform, &SawjawFlight),
        (
            With<Sawjaw>,
            Added<Dead>,
            Without<crate::combat::RestoredCorpse>,
        ),
    >,
    mut commands: Commands,
) {
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (entity, transform, flight) in &bats {
        let floor_y = walkable_height(
            &spatial,
            &filter,
            transform.translation + Vec3::Y * FLOOR_PROBE_START_HEIGHT_M,
            ENCOUNTER_GROUND_PROBE_RANGE,
            0.0,
        )
        .unwrap_or(flight.floor_y);
        let drop = flight.corpse_drop(floor_y, transform.translation.y);
        commands.entity(entity).insert(drop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Health,
        content::{EnemyArchetype, test_enemies},
        enemy::tests::test_app,
        loading::EnemyVisuals,
    };

    const TEST_FLOOR_Y: f32 = 0.0;
    const TEST_CEILING_Y: f32 = 6.0;
    const TEST_PLAYER_Y: f32 = 0.905;

    const fn test_bounds() -> SawjawBounds {
        SawjawBounds {
            chamber: ChamberBounds {
                min_xz: Vec2::new(-8.0, -8.0),
                max_xz: Vec2::new(8.0, 8.0),
            },
            flight_xz: ChamberBounds {
                min_xz: Vec2::new(-5.0, -5.0),
                max_xz: Vec2::new(5.0, 5.0),
            },
            min_y: 0.55,
            max_y: 4.7,
            floor_y: TEST_FLOOR_Y,
        }
    }

    fn spawn_test_chamber(app: &mut App) {
        // Floor at Y = 0 (top surface at Y = 0).
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(30.0, 0.4, 30.0),
            Transform::from_xyz(0.0, TEST_FLOOR_Y - 0.2, 0.0),
        ));
        // Ceiling at Y = 6.0 (underside at Y = 6.0).
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(16.0, 0.4, 16.0),
            Transform::from_xyz(0.0, TEST_CEILING_Y + 0.2, 0.0),
        ));
    }

    fn spawn_chamber_sawjaw(app: &mut App, ceiling_anchor: Vec3) -> Entity {
        let definition = test_enemies()
            .get(EnemyArchetype::Sawjaw.id())
            .expect("shipped sawjaw definition");
        let visuals = EnemyVisuals::test_stub(&MODEL);
        let entity = spawn_with_bounds(
            &mut app.world_mut().commands(),
            &visuals,
            definition,
            Transform::from_translation(ceiling_anchor),
            AreaId::NivalisBasin,
            enemy::EncounterClass::Disposable,
            test_bounds(),
        );
        app.update();
        entity
    }

    fn setup_playing_chamber(player_pos: Vec3) -> (App, Entity, Entity) {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        spawn_test_chamber(&mut app);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(200.0),
                Transform::from_translation(player_pos),
            ))
            .id();
        let bat = spawn_chamber_sawjaw(&mut app, Vec3::new(0.0, TEST_CEILING_Y, 0.0));
        // Step physics registration so static floor/ceiling colliders are queryable.
        for _ in 0..3 {
            app.update();
        }
        (app, player, bat)
    }

    fn advance_until(app: &mut App, max_steps: usize, mut predicate: impl FnMut(&World) -> bool) {
        for _ in 0..max_steps {
            if predicate(app.world()) {
                return;
            }
            app.update();
        }
        panic!("condition was not met within {max_steps} updates");
    }

    fn sawjaw_phase(world: &World, bat: Entity) -> SawjawPhase {
        world.get::<SawjawFlight>(bat).expect("sawjaw flight").phase
    }

    fn sawjaw_pose(world: &World, bat: Entity) -> EnemyPose {
        *world.get::<EnemyPose>(bat).expect("sawjaw pose")
    }

    #[test]
    fn sawjaw_weave_release_and_drop_duration_stay_within_bounds() {
        let bounds = test_bounds();
        let home = Vec3::new(0.0, TEST_CEILING_Y - ROOST_FOOT_ANCHOR_OFFSET.y, 0.0);
        for step in 0..40 {
            let t = f32::from(u16::try_from(step).expect("step fits u16")) * 0.2;
            let target = Vec3::new(7.5, TEST_PLAYER_Y, -7.5);
            let weave = combat_weave_target(home, target, TEST_FLOOR_Y, t, 0.4, 2.0, bounds);
            assert!(bounds.chamber.contains(weave.xz()));
            assert!((bounds.min_y..=bounds.max_y).contains(&weave.y));
        }
        let clear_y = bounds.clamp_altitude(home.y - RELEASE_DROP_M);
        assert_eq!(
            release_altitude(home.y, clear_y, RELEASE_DURATION_S),
            home.y
        );
        assert_eq!(release_altitude(home.y, clear_y, 0.0), clear_y);
        assert!(clear_y <= bounds.max_y);
        let duration = corpse_drop_duration(home.y, TEST_FLOOR_Y + CORPSE_GROUND_OFFSET);
        assert!((CORPSE_DROP_MIN_S..=CORPSE_DROP_MAX_S).contains(&duration));
    }

    #[test]
    fn roost_advances_through_wake_flight_attack_recovery_return_and_second_wake() {
        let (mut app, player, bat) = setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 12.0));
        let roost_home = roost_root_from_anchor(Vec3::new(0.0, TEST_CEILING_Y, 0.0));
        assert_eq!(sawjaw_phase(app.world(), bat), SawjawPhase::Roosting);
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Idle);
        assert!(
            app.world()
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation
                .distance(roost_home)
                < 0.01
        );

        // Enter chamber in sight of the hanging bat.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 3.0);
        advance_until(&mut app, 10, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Releasing { .. })
        });
        assert_eq!(
            sawjaw_pose(app.world(), bat),
            EnemyPose::Extra(RELEASE_CLIP)
        );

        // During release, the bat drops vertically without drifting horizontally.
        advance_until(&mut app, 60, |world| {
            let pos = world
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation;
            assert!(
                pos.xz().distance(roost_home.xz()) < 0.05,
                "release drifted horizontally: {pos}"
            );
            sawjaw_phase(world, bat) == SawjawPhase::Pursuing
        });
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Moving);

        // Pursue into melee reach and begin windup.
        advance_until(&mut app, 240, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Windup { .. })
        });
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Attacking);

        // Windup resolves exactly one bite and enters recovery.
        let health_before = app.world().get::<Health>(player).expect("health").current();
        advance_until(&mut app, 80, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Recovery(_))
        });
        let health_after = app.world().get::<Health>(player).expect("health").current();
        let expected_damage = f64::from(
            enemy_melee(
                test_enemies()
                    .get(EnemyArchetype::Sawjaw.id())
                    .expect("sawjaw"),
                HOVER_OFFSET_M,
            )
            .bite
            .damage,
        );
        assert!(
            (health_before - health_after - expected_damage).abs() < 0.01,
            "expected one bite of {expected_damage}, took {}",
            health_before - health_after
        );
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Attacking);

        // Leave chamber during/after recovery so the bat returns to its roost.
        advance_until(&mut app, 80, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Pursuing
        });
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 12.0);
        advance_until(&mut app, 10, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Returning
        });
        advance_until(&mut app, 300, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Roosting
        });
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Idle);
        assert!(
            app.world()
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation
                .distance(roost_home)
                < 0.05
        );

        // Re-enter chamber to verify a second wake.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 3.0);
        advance_until(&mut app, 10, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Releasing { .. })
        });
        assert_eq!(
            sawjaw_pose(app.world(), bat),
            EnemyPose::Extra(RELEASE_CLIP)
        );
    }

    #[test]
    fn trailing_sawjaw_flanks_a_colony_member_and_bites_the_player() {
        let (mut app, player, leader) = setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 12.0));
        let follower = spawn_chamber_sawjaw(&mut app, Vec3::new(0.0, TEST_CEILING_Y, -1.5));
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation
            .z = 1.5;
        for (bat, z) in [(leader, 0.0), (follower, -1.5)] {
            let mut entity = app.world_mut().entity_mut(bat);
            entity.get_mut::<Transform>().expect("bat").translation =
                Vec3::new(0.0, HOVER_OFFSET_M, z);
            entity.get_mut::<SawjawFlight>().expect("flight").phase = SawjawPhase::Pursuing;
        }
        let mut hits = app
            .world()
            .resource::<Messages<ConfirmedHit>>()
            .get_cursor_current();
        advance_until(&mut app, 180, |world| {
            assert!(!matches!(
                sawjaw_phase(world, follower),
                SawjawPhase::Returning | SawjawPhase::Roosting
            ));
            hits.read(world.resource::<Messages<ConfirmedHit>>())
                .any(|hit| hit.source == follower && hit.target == player)
        });
        let position = app
            .world()
            .get::<Transform>(follower)
            .expect("follower")
            .translation;
        assert!(
            position.x.abs() > TORSO_RADIUS_M,
            "expected a lateral pass at {position}"
        );
    }

    #[test]
    fn player_behind_cliff_cannot_wake_roosting_sawjaw_by_proximity() {
        let (mut app, player, bat) = setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 12.0));
        // Solid cliff wall directly between the player's approach and the roost.
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(12.0, 8.0, 0.5),
            Transform::from_xyz(0.0, 3.0, 1.5),
        ));
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 3.0);
        for _ in 0..40 {
            app.update();
        }
        assert_eq!(sawjaw_phase(app.world(), bat), SawjawPhase::Roosting);
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Idle);
    }

    #[test]
    fn dodge_and_chamber_exit_interrupt_prevent_bite_contact() {
        let (mut app, player, bat) = setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 2.5));
        advance_until(&mut app, 260, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Windup { .. })
        });

        // Dodge laterally out of the locked bite cone before impact.
        let health_before = app.world().get::<Health>(player).expect("health").current();
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(4.0, TEST_PLAYER_Y, 2.5);
        advance_until(&mut app, 80, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Recovery(_))
        });
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            health_before,
            "dodging out of the swoop must prevent contact damage"
        );

        // Wait for next windup, then exit the chamber to interrupt it.
        advance_until(&mut app, 240, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Windup { .. })
        });
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 12.0);
        for _ in 0..50 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            health_before,
            "leaving the chamber mid-windup must cancel the bite"
        );
        assert!(matches!(
            sawjaw_phase(app.world(), bat),
            SawjawPhase::Returning | SawjawPhase::Roosting
        ));
    }

    #[test]
    fn death_while_hanging_or_airborne_settles_once_with_no_late_bite() {
        // Case 1: killed while hanging at the ceiling roost.
        let (mut app, player, hanging_bat) =
            setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 12.0));
        app.world_mut().write_message(Hit {
            source: player,
            target: hanging_bat,
            damage: u16::MAX,
            contact: None,
        });
        app.update();
        assert!(app.world().get::<Dead>(hanging_bat).is_some());
        assert_eq!(
            sawjaw_phase(app.world(), hanging_bat),
            SawjawPhase::Roosting
        );
        assert!(app.world().get::<CorpseDrop>(hanging_bat).is_some());

        advance_until(&mut app, 80, |world| {
            world.get::<CorpseDrop>(hanging_bat).is_none()
        });
        let settled_y = app
            .world()
            .get::<Transform>(hanging_bat)
            .expect("corpse transform")
            .translation
            .y;
        assert!(
            (settled_y - (TEST_FLOOR_Y + CORPSE_GROUND_OFFSET)).abs() < 0.02,
            "hanging death corpse settled at {settled_y}"
        );

        // Case 2: killed mid-windup while airborne.
        let (mut app, player, flying_bat) =
            setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 2.5));
        advance_until(&mut app, 260, |world| {
            matches!(sawjaw_phase(world, flying_bat), SawjawPhase::Windup { .. })
        });
        let health_before = app.world().get::<Health>(player).expect("health").current();
        app.world_mut().write_message(Hit {
            source: player,
            target: flying_bat,
            damage: u16::MAX,
            contact: None,
        });
        advance_until(&mut app, 80, |world| {
            world.get::<CorpseDrop>(flying_bat).is_none() && world.get::<Dead>(flying_bat).is_some()
        });
        for _ in 0..40 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            health_before,
            "dying mid-windup must not emit a late bite"
        );
        let settled_y = app
            .world()
            .get::<Transform>(flying_bat)
            .expect("corpse transform")
            .translation
            .y;
        assert!(
            (settled_y - (TEST_FLOOR_Y + CORPSE_GROUND_OFFSET)).abs() < 0.02,
            "airborne death corpse settled at {settled_y}"
        );
    }

    #[test]
    fn pursuit_toward_exit_and_loss_of_sight_stay_bounded_and_return_to_roost() {
        let bounds = test_bounds();
        // Stand inside the chamber near the exit edge, outside flight_xz.
        let (mut app, _player, bat) = setup_playing_chamber(Vec3::new(0.0, TEST_PLAYER_Y, 7.2));
        advance_until(&mut app, 120, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Pursuing
        });
        advance_until(&mut app, 180, |world| {
            let pos = world
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation;
            assert!(bounds.chamber.contains(pos.xz()), "escaped chamber: {pos}");
            assert!((bounds.min_y..=bounds.max_y).contains(&pos.y));
            if bounds.flight_xz.contains(pos.xz()) {
                return false;
            }
            assert!(
                pos.y <= TEST_FLOOR_Y + REAR_UP_OFFSET_M,
                "left high flight box at {pos}"
            );
            true
        });

        // Introduce a full-width wall blocking sight while the player remains in chamber.
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(18.0, 8.0, 0.5),
            Transform::from_xyz(0.0, 3.0, 6.0),
        ));
        for _ in 0..3 {
            app.update();
        }
        let fixed_step = app
            .world()
            .resource::<Time<Fixed>>()
            .timestep()
            .as_secs_f32();
        let grace_ticks = (SIGHT_LOSS_GRACE_S / fixed_step)
            .ceil()
            .saturating_as::<usize>();
        for _ in 0..(grace_ticks / 2) {
            app.update();
            assert_eq!(
                sawjaw_phase(app.world(), bat),
                SawjawPhase::Pursuing,
                "brief sight loss inside the chamber must keep pursuing"
            );
        }
        advance_until(&mut app, grace_ticks + 10, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Returning
        });
        advance_until(&mut app, 300, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Roosting
        });
    }

    fn two_chamber_placements() -> crate::content::Placements {
        use crate::{
            content::{
                ContentId, GuardPostPlacement, NpcPlacement, PlacedEncounter, Placements,
                test_items, test_npcs,
            },
            storage::ChestId,
        };

        let mut placements = Placements::default();
        placements.set_starter_stock(vec![
            (ChestId::Lamp, Vec::new()),
            (ChestId::Supply, Vec::new()),
            (ChestId::Gear, Vec::new()),
        ]);
        placements.sawjaw_chambers_mut().extend([
            SawjawChamber {
                id: ContentId::new("west_chamber"),
                area: AreaId::NivalisBasin,
                chamber_local: Footprint {
                    min: [-16.0, -8.0],
                    max: [-0.5, 8.0],
                },
                flight_xz_local: Footprint {
                    min: [-12.0, -5.0],
                    max: [-2.0, 5.0],
                },
                min_y_local: 0.55,
                max_y_local: 4.7,
                floor_y_local: 0.0,
            },
            SawjawChamber {
                id: ContentId::new("east_chamber"),
                area: AreaId::NivalisBasin,
                chamber_local: Footprint {
                    min: [0.5, -8.0],
                    max: [16.0, 8.0],
                },
                flight_xz_local: Footprint {
                    min: [2.0, -5.0],
                    max: [12.0, 5.0],
                },
                min_y_local: 0.55,
                max_y_local: 4.7,
                floor_y_local: 0.0,
            },
        ]);
        placements.encounters_mut().extend([
            PlacedEncounter {
                id: ContentId::new("west_bat"),
                enemy: ContentId::new("sawjaw"),
                area: AreaId::NivalisBasin,
                position_local: [-6.0, 6.0, 0.0],
                yaw_degrees: 0.0,
                consequential: false,
                chamber: Some(ContentId::new("west_chamber")),
                defense_group: None,
                speaker: None,
            },
            PlacedEncounter {
                id: ContentId::new("east_bat"),
                enemy: ContentId::new("sawjaw"),
                area: AreaId::NivalisBasin,
                position_local: [6.0, 6.0, 0.0],
                yaw_degrees: 0.0,
                consequential: false,
                chamber: Some(ContentId::new("east_chamber")),
                defense_group: None,
                speaker: None,
            },
        ]);
        placements.guard_posts_mut().extend([
            GuardPostPlacement {
                id: ContentId::new("guard_west"),
                npc: crate::content::NpcId::Sella,
                position_local: [-4.0, 0.0, -8.0],
                facing_xz: [1.0, 0.0],
                interaction_height_m: 0.4,
                consequential: true,
            },
            GuardPostPlacement {
                id: ContentId::new("guard_east"),
                npc: crate::content::NpcId::Orren,
                position_local: [-4.0, 0.0, -11.0],
                facing_xz: [1.0, 0.0],
                interaction_height_m: 0.4,
                consequential: true,
            },
        ]);
        placements.npc_placements_mut().extend([
            NpcPlacement {
                id: ContentId::new("inn_counter"),
                npc: crate::content::NpcId::Innkeeper,
                area: AreaId::NivalisBasin,
                position_local: [0.0, 0.0, 0.0],
                facing_xz: [0.0, 1.0],
                interaction_height_m: plutonian_content::SPEAKER_HEIGHT_M,
            },
            NpcPlacement {
                id: ContentId::new("road_camp"),
                npc: crate::content::NpcId::Ilo,
                area: AreaId::NivalisBasin,
                position_local: [2.0, 0.0, 0.0],
                facing_xz: [0.0, 1.0],
                interaction_height_m: plutonian_content::SPEAKER_HEIGHT_M,
            },
        ]);
        placements
            .validate(test_items(), test_enemies(), &test_npcs())
            .expect("two-chamber fixture validates");
        placements
    }

    /// Two adjacent chambers, with their Area's origin and the whole test room
    /// moved by `delta`.
    fn setup_two_chamber_app(
        delta: Vec3,
    ) -> (App, Entity, (Entity, SawjawBounds), (Entity, SawjawBounds)) {
        use crate::content::ContentId;

        let placements = two_chamber_placements();
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        crate::content::shift_area_origin(
            &mut app.world_mut().resource_mut::<Areas>(),
            AreaId::NivalisBasin,
            delta,
        );
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(40.0, 0.4, 30.0),
            Transform::from_translation(delta + Vec3::Y * (TEST_FLOOR_Y - 0.2)),
        ));
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(40.0, 0.4, 30.0),
            Transform::from_translation(delta + Vec3::Y * (TEST_CEILING_Y + 0.2)),
        ));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(200.0),
                Transform::from_translation(delta + Vec3::new(0.0, TEST_PLAYER_Y, 12.0)),
            ))
            .id();
        let visuals = EnemyVisuals::test_stub(&MODEL);
        let areas = app.world().resource::<crate::content::Areas>().clone();
        let mut spawned = Vec::new();
        for entry in placements.encounters() {
            let chamber = placements
                .sawjaw_chamber(entry.chamber.expect("sawjaw chamber"))
                .expect("validated chamber");
            let definition = test_enemies().get(entry.enemy).expect("shipped sawjaw");
            let entity = enemy::spawn_variant(
                &mut app.world_mut().commands(),
                &visuals,
                definition,
                Transform::from_translation(Vec3::from_array(
                    entry.position_world(&areas).expect("fixture position"),
                )),
                entry.area,
                crate::save::EncounterId::Added(entry.id),
                enemy::EncounterClass::Disposable,
                Some(chamber),
                &areas,
            );
            spawned.push((entry.id, entity, sawjaw_bounds(chamber, &areas)));
        }
        for _ in 0..3 {
            app.update();
        }
        let find = |name: &str| {
            spawned
                .iter()
                .copied()
                .find_map(|(id, entity, bounds)| {
                    (id == ContentId::new(name)).then_some((entity, bounds))
                })
                .expect("fixture bat")
        };
        (app, player, find("west_bat"), find("east_bat"))
    }

    #[test]
    fn a_translated_sawjaw_flies_inside_its_translated_volume() {
        let delta = Vec3::new(200.0, 30.0, -150.0);
        let (mut app, player, (bat, bounds), _) = setup_two_chamber_app(delta);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = delta + Vec3::new(-6.0, TEST_PLAYER_Y, 3.0);
        advance_until(&mut app, 80, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Pursuing
        });
        assert_eq!(bounds.floor_y, delta.y + TEST_FLOOR_Y);
        for _ in 0..120 {
            app.update();
            let position = app
                .world()
                .get::<Transform>(bat)
                .expect("bat pose")
                .translation;
            assert!(
                bounds.chamber.contains(position.xz()),
                "escaped: {position}"
            );
            assert!(
                (bounds.min_y..=bounds.max_y).contains(&position.y),
                "left the translated altitude band: {position}"
            );
        }
    }

    #[test]
    fn adjacent_chambers_isolate_waking_fighting_hits_and_leaving() {
        let (mut app, player, (west_bat, west_bounds), (east_bat, east_bounds)) =
            setup_two_chamber_app(Vec3::ZERO);
        let east_home = *app.world().get::<Transform>(east_bat).expect("east home");
        let east_full = app
            .world()
            .get::<Health>(east_bat)
            .expect("east health")
            .current();
        let west_home = *app.world().get::<Transform>(west_bat).expect("west home");

        let assert_roosting_untouched = |world: &World, bat: Entity, home: Transform, hp: f64| {
            assert_eq!(sawjaw_phase(world, bat), SawjawPhase::Roosting);
            assert_eq!(sawjaw_pose(world, bat), EnemyPose::Idle);
            assert!(
                world
                    .get::<Transform>(bat)
                    .expect("transform")
                    .translation
                    .distance(home.translation)
                    < 0.01
            );
            assert_eq!(world.get::<Health>(bat).expect("health").current(), hp);
        };

        // Enter west chamber, fight, hit west bat, approach the shared border, and leave.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(-6.0, TEST_PLAYER_Y, 3.0);
        advance_until(&mut app, 80, |world| {
            assert_roosting_untouched(world, east_bat, east_home, east_full);
            sawjaw_phase(world, west_bat) == SawjawPhase::Pursuing
        });
        advance_until(&mut app, 240, |world| {
            assert_roosting_untouched(world, east_bat, east_home, east_full);
            let pos = world
                .get::<Transform>(west_bat)
                .expect("west pos")
                .translation;
            assert!(
                west_bounds.chamber.contains(pos.xz()),
                "west escaped: {pos}"
            );
            matches!(sawjaw_phase(world, west_bat), SawjawPhase::Recovery(_))
        });
        app.world_mut().write_message(Hit {
            source: player,
            target: west_bat,
            damage: 5,
            contact: None,
        });
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(-0.6, TEST_PLAYER_Y, 0.0);
        for _ in 0..40 {
            app.update();
            let world = app.world();
            assert_roosting_untouched(world, east_bat, east_home, east_full);
            let pos = world
                .get::<Transform>(west_bat)
                .expect("west pos")
                .translation;
            assert!(
                west_bounds.chamber.contains(pos.xz()),
                "west escaped near shared border: {pos}"
            );
        }
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 12.0);
        advance_until(&mut app, 360, |world| {
            assert_roosting_untouched(world, east_bat, east_home, east_full);
            sawjaw_phase(world, west_bat) == SawjawPhase::Roosting
        });

        // A direct hit on east wakes only east, and east returns inside its own chamber.
        let west_hp = app
            .world()
            .get::<Health>(west_bat)
            .expect("west hp")
            .current();
        app.world_mut().write_message(Hit {
            source: player,
            target: east_bat,
            damage: 5,
            contact: None,
        });
        app.update();
        assert!(matches!(
            sawjaw_phase(app.world(), east_bat),
            SawjawPhase::Releasing { .. }
        ));
        assert_roosting_untouched(app.world(), west_bat, west_home, west_hp);
        advance_until(&mut app, 120, |world| {
            assert_roosting_untouched(world, west_bat, west_home, west_hp);
            let pos = world
                .get::<Transform>(east_bat)
                .expect("east pos")
                .translation;
            assert!(
                east_bounds.chamber.contains(pos.xz()),
                "east escaped: {pos}"
            );
            sawjaw_phase(world, east_bat) == SawjawPhase::Roosting
        });
    }

    #[test]
    fn sawjaw_pursues_through_brief_sight_loss_around_column_attacks_and_roosts() {
        use crate::combat::CombatState;
        use bevy::ecs::system::RunSystemOnce;

        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        spawn_test_chamber(&mut app);
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(2.2, 6.0, 2.2),
            Transform::from_xyz(0.0, 3.0, 0.0),
        ));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(200.0),
                Transform::from_xyz(0.0, TEST_PLAYER_Y, 12.0),
            ))
            .id();
        let anchor = Vec3::new(0.0, TEST_CEILING_Y, -3.5);
        let roost_home = roost_root_from_anchor(anchor);
        let bat = spawn_chamber_sawjaw(&mut app, anchor);
        for _ in 0..3 {
            app.update();
        }

        // Wake the bat with clear sight past the east face of the column.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(3.5, TEST_PLAYER_Y, 1.0);
        advance_until(&mut app, 80, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Pursuing
        });

        // Duck behind the column so line of sight breaks while staying inside the chamber.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 3.0);
        let can_see = |app: &mut App| {
            app.world_mut()
                .run_system_once(
                    move |spatial: SpatialQuery,
                          crowd: Res<enemy::PursuitCrowd>,
                          transforms: Query<&Transform>| {
                        let pos = transforms.get(bat).expect("bat").translation;
                        let target = transforms.get(player).expect("player").translation;
                        sawjaw_sees_player(
                            &spatial,
                            &crowd.sight,
                            pos,
                            target,
                            CHAMBER_SIGHT_RANGE_M,
                        )
                    },
                )
                .expect("sight check")
        };
        assert!(
            !can_see(&mut app),
            "column must block sight from the roost side"
        );

        let mut saw_blind_pursuit = false;
        let mut regained_sight = false;
        for _ in 0..240 {
            app.update();
            let phase = sawjaw_phase(app.world(), bat);
            let sight_lost = app
                .world()
                .get::<SawjawFlight>(bat)
                .expect("flight")
                .sight_lost_s;
            let visible = can_see(&mut app);
            if !visible && !regained_sight {
                assert_eq!(
                    phase,
                    SawjawPhase::Pursuing,
                    "bat must hold pursuit around the column instead of disengaging or attacking blind"
                );
                assert_eq!(*app.world().resource::<CombatState>(), CombatState::Engaged);
                if sight_lost > 0.0 {
                    saw_blind_pursuit = true;
                }
            } else if visible && saw_blind_pursuit {
                regained_sight = true;
                break;
            }
        }
        assert!(saw_blind_pursuit, "must pursue while sight is blocked");
        assert!(regained_sight, "must round the column and regain sight");

        let health_before = app.world().get::<Health>(player).expect("health").current();
        advance_until(&mut app, 240, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Windup { .. })
        });
        advance_until(&mut app, 80, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Recovery(_))
        });
        assert!(
            app.world().get::<Health>(player).expect("health").current() < health_before,
            "regained pursuit must complete a bite attack"
        );

        // Leave the chamber from behind the column; the bat must route back around it and roost.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 12.0);
        advance_until(&mut app, 10, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Returning
        });
        advance_until(&mut app, 360, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Roosting
        });
        assert_eq!(sawjaw_pose(app.world(), bat), EnemyPose::Idle);
        assert!(
            app.world()
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation
                .distance(roost_home)
                < 0.05
        );
    }

    #[test]
    fn returning_sawjaw_routes_around_column_from_far_side() {
        let bounds = test_bounds();
        for (name, column_size, column_pos, anchor_xz, start_pos) in [
            (
                "centered column",
                Vec3::new(2.4, 6.0, 2.4),
                Vec3::new(0.0, 3.0, 0.0),
                Vec2::new(0.0, -3.5),
                Vec3::new(0.0, TEST_FLOOR_Y + HOVER_OFFSET_M, 3.5),
            ),
            (
                "wall-hugging column",
                Vec3::new(3.6, 6.0, 2.4),
                Vec3::new(2.4, 3.0, 0.0),
                Vec2::new(2.4, -3.5),
                Vec3::new(2.4, TEST_FLOOR_Y + HOVER_OFFSET_M, 3.5),
            ),
            (
                "low boulder below high start",
                Vec3::new(2.4, 2.2, 2.4),
                Vec3::new(0.0, 1.1, 3.0),
                Vec2::new(0.0, -3.5),
                Vec3::new(0.0, 4.0, 6.0),
            ),
        ] {
            let mut app = test_app();
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            spawn_test_chamber(&mut app);
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(column_size.x, column_size.y, column_size.z),
                Transform::from_translation(column_pos),
            ));
            app.world_mut().spawn((
                Player::default(),
                Health::new(200.0),
                Transform::from_xyz(0.0, TEST_PLAYER_Y, 12.0),
            ));
            let anchor = Vec3::new(anchor_xz.x, TEST_CEILING_Y, anchor_xz.y);
            let roost_home = roost_root_from_anchor(anchor);
            let bat = spawn_chamber_sawjaw(&mut app, anchor);
            for _ in 0..3 {
                app.update();
            }
            {
                let mut entity = app.world_mut().entity_mut(bat);
                entity.get_mut::<Transform>().expect("bat").translation = start_pos;
                entity.get_mut::<SawjawFlight>().expect("flight").phase = SawjawPhase::Pursuing;
            }
            advance_until(&mut app, 400, |world| {
                let pos = world
                    .get::<Transform>(bat)
                    .expect("bat transform")
                    .translation;
                assert!(
                    bounds.chamber.contains(pos.xz()),
                    "{name}: escaped chamber at {pos}"
                );
                let flight = world.get::<SawjawFlight>(bat).expect("flight");
                let upper_y = if flight.ascending_to_roost || flight.phase == SawjawPhase::Roosting
                {
                    roost_home.y.max(bounds.max_y)
                } else {
                    bounds.max_y
                };
                assert!(
                    (bounds.min_y..=upper_y).contains(&pos.y),
                    "{name}: left altitude bounds at {pos}"
                );
                flight.phase == SawjawPhase::Roosting
            });
            let final_pos = app
                .world()
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation;
            assert!(
                final_pos.distance(roost_home) < 0.05,
                "{name}: stopped at {final_pos} instead of {roost_home}"
            );
        }
    }

    #[test]
    fn roost_outside_flight_box_still_returns_to_roosting_and_wakes_again() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        spawn_test_chamber(&mut app);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(200.0),
                Transform::from_xyz(0.0, TEST_PLAYER_Y, 12.0),
            ))
            .id();
        // Roost anchor lies 1.0 m beyond flight_xz.max_xz.x (5.0), still inside chamber (8.0).
        let outer_anchor = Vec3::new(6.0, TEST_CEILING_Y, 0.0);
        let roost_home = roost_root_from_anchor(outer_anchor);
        let bat = spawn_chamber_sawjaw(&mut app, outer_anchor);
        for _ in 0..3 {
            app.update();
        }

        // Wake the bat and let it pursue into the flight box.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 2.0);
        advance_until(&mut app, 80, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Pursuing
        });

        // Exit chamber; the bat must return to Roosting rather than stalling at flight_xz edge.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 12.0);
        advance_until(&mut app, 320, |world| {
            sawjaw_phase(world, bat) == SawjawPhase::Roosting
        });
        assert!(
            app.world()
                .get::<Transform>(bat)
                .expect("bat transform")
                .translation
                .distance(roost_home)
                < 0.05
        );

        // Re-entering the chamber must wake the bat a second time.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, TEST_PLAYER_Y, 2.0);
        advance_until(&mut app, 10, |world| {
            matches!(sawjaw_phase(world, bat), SawjawPhase::Releasing { .. })
        });
    }
}
