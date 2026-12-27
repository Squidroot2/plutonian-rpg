//! Reusable repeating navigation-mesh routes for peaceful NPCs.

use crate::{
    GameState,
    combat::Dead,
    content::NpcId,
    dialogue::{Dialogue, Screen},
    enemy::{self, GroundMovement, clear_path},
    navigation::{
        AgentSize, FollowOutcome, PathFollower, PathKey, PathPriority, PathQueue, PathSlot,
        cancel_slot_on_remove,
    },
    npc_flight::{self, FleeState},
    player::{NpcGait, Player},
    simulation_level::ActorRelevance,
    terrain::{ground_heading, walkable_height},
    workload::{Counter, count},
    world::Area,
};
use avian3d::prelude::*;
use bevy::prelude::*;

const ARRIVAL_RADIUS_M: f32 = 0.16;
/// If another actor occupies the exact stop point, pause beside it within this radius.
const OCCUPIED_STOP_ARRIVAL_M: f32 = 1.45;
const ACTOR_PROBE_LIFT_M: f32 = 1.5;
const ACTOR_PROBE_RANGE_M: f32 = 4.5;
const CHEST_RAY_HEIGHT_M: f32 = 0.6;
const PASS_MARGIN_M: f32 = 0.22;
const PASS_FLANK_EXTRA_M: f32 = 0.10;
const PASS_LOOKAHEAD_MULTIPLIER: f32 = 2.2;
const PASS_BEHIND_CUTOFF_M: f32 = -0.25;
const PASS_FORWARD_BIAS_MAX_M: f32 = 0.35;
const PASS_FORWARD_BIAS_START_M: f32 = 0.8;
const DIALOGUE_TURN_SPEED: f32 = 12.0;

/// One stop along a repeating NPC route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteStop {
    /// Horizontal ground point where the NPC stands during this stop.
    pub position: Vec2,
    /// Horizontal direction the NPC faces while paused at this stop.
    pub facing: Vec3,
    /// Seconds to wait at this stop before walking to the next one.
    pub pause_seconds: f32,
}

impl RouteStop {
    pub const fn new(position: Vec2, facing: Vec3, pause_seconds: f32) -> Self {
        Self {
            position,
            facing,
            pause_seconds,
        }
    }
}

/// Repeating navigation-mesh walk through an ordered list of stops.
///
/// Route progress is transient and never saved.
#[derive(Component, Debug)]
#[require(ActorRelevance)]
pub struct NpcRoute {
    area: Area,
    stops: Vec<RouteStop>,
    index: usize,
    pause_remaining: Option<f32>,
    /// The destination on the floor, probed once per stop leg.
    goal: Option<Vec3>,
    path: PathFollower,
    /// Last optional blocker detour chosen for the matching path corner.
    held_detour: Option<(Vec3, Vec3)>,
    /// Whether the current leg has already logged that no route exists.
    warned: bool,
}

impl NpcRoute {
    /// Start walking a repeating route from stop `0`.
    pub fn new(area: Area, stops: Vec<RouteStop>) -> Self {
        Self::starting_at(area, stops, 0)
    }

    /// Start walking a repeating route targeting `stops[index % stops.len()]`.
    pub fn starting_at(area: Area, stops: Vec<RouteStop>, index: usize) -> Self {
        assert!(!stops.is_empty(), "an NPC route needs at least one stop");
        Self {
            area,
            index: index % stops.len(),
            stops,
            pause_remaining: None,
            goal: None,
            path: PathFollower::new(AgentSize::Humanoid),
            held_detour: None,
            warned: false,
        }
    }

    pub fn stops(&self) -> &[RouteStop] {
        &self.stops
    }

    pub fn current_stop(&self) -> usize {
        self.index
    }

    pub fn is_paused(&self) -> bool {
        self.pause_remaining.is_some()
    }

    pub fn pause_remaining(&self) -> Option<f32> {
        self.pause_remaining
    }

    fn begin_pause(&mut self) {
        self.pause_remaining = Some(self.stops[self.index].pause_seconds.max(0.0));
        self.goal = None;
        self.path.clear();
        self.held_detour = None;
        self.warned = false;
    }

    fn advance_stop(&mut self) {
        self.index = (self.index + 1) % self.stops.len();
        self.pause_remaining = None;
        self.goal = None;
        self.path.clear();
        self.held_detour = None;
        self.warned = false;
    }
}

pub struct NpcRoutePlugin;

impl Plugin for NpcRoutePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(cancel_slot_on_remove::<NpcRoute>(PathSlot::Route))
            .add_systems(
                FixedUpdate,
                (
                    walk_routes
                        .before(enemy::move_ground_enemies)
                        .run_if(enemy::no_dialogue),
                    face_route_speaker_in_dialogue.before(enemy::move_ground_enemies),
                    animate_routes
                        .after(enemy::move_ground_enemies)
                        .before(npc_flight::move_fleeing_actors),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) struct Blocker {
    entity: Entity,
    position: Vec3,
    half_width: f32,
    bottom: f32,
    top: f32,
}

impl Blocker {
    fn from_actor(entity: Entity, transform: &Transform, collider: &Collider) -> Self {
        let bounds = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        let position = transform.translation;
        Self {
            entity,
            position,
            half_width: bounds.max.x.max(-bounds.min.x),
            bottom: position.y + bounds.min.y,
            top: position.y + bounds.max.y,
        }
    }

    fn vertically_overlaps(&self, bottom: f32, top: f32) -> bool {
        self.bottom < top && self.top > bottom
    }
}

pub(crate) fn walk_routes(
    time: Res<Time<Fixed>>,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<crate::world::WorldLayout>>,
    spatial: SpatialQuery,
    blockers: Query<
        (Entity, &Transform, &Collider),
        (Or<(With<Player>, With<FleeState>)>, Without<Dead>),
    >,
    mut actor_blockers: Local<Vec<Blocker>>,
    mut walker_entities: Local<Vec<Entity>>,
    mut walkers: Query<
        (
            Entity,
            Option<&NpcId>,
            &Transform,
            &Collider,
            &mut NpcRoute,
            &mut GroundMovement,
            Option<&FleeState>,
            Option<&mut ActorRelevance>,
        ),
        Without<Dead>,
    >,
) {
    if walkers.is_empty() {
        return;
    }
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let mut blockers_loaded = false;
    let needs_terrain = walkers
        .iter()
        .any(|(_, _, _, _, route, _, flee, relevance)| {
            flee.is_none_or(FleeState::can_talk)
                && route
                    .pause_remaining
                    .is_none_or(|remaining| remaining <= delta)
                && (route.goal.is_none()
                    || !route.path.is_following()
                    || relevance.is_none_or(|state| state.is_active() || state.decision_due()))
        });
    let load_blockers = |loaded: &mut bool,
                         cache: &mut Vec<Blocker>,
                         blockers: &Query<
        (Entity, &Transform, &Collider),
        (Or<(With<Player>, With<FleeState>)>, Without<Dead>),
    >| {
        if !*loaded {
            cache.clear();
            cache.extend(blockers.iter().map(|(entity, transform, collider)| {
                Blocker::from_actor(entity, transform, collider)
            }));
            *loaded = true;
        }
    };
    let terrain_filter = needs_terrain.then(|| {
        load_blockers(&mut blockers_loaded, &mut actor_blockers, &blockers);
        walker_entities.clear();
        walker_entities.extend(walkers.iter().map(|(entity, ..)| entity));
        SpatialQueryFilter::from_excluded_entities(
            actor_blockers
                .iter()
                .map(|blocker| blocker.entity)
                .chain(walker_entities.iter().copied()),
        )
    });

    for (entity, id, pose, collider, mut route, mut movement, flee, mut relevance) in &mut walkers {
        let mut destination = None;
        let mut face_target = None;
        if !flee.is_none_or(FleeState::can_talk) {
            // Fleeing can end anywhere, so plan afresh once calm.
            route.path.clear_in(&mut queue);
            route.held_detour = None;
            set_route_targets(&mut movement, destination, face_target);
            continue;
        }
        if let Some(remaining) = route.pause_remaining {
            if remaining > delta {
                route.path.sync_cancellation(&mut queue);
                route.pause_remaining = Some(remaining - delta);
                face_target = Some(pose.translation + route.stops[route.index].facing);
                set_route_targets(&mut movement, destination, face_target);
                continue;
            }
            route.advance_stop();
        }

        let stop = route.stops[route.index];
        let self_body = Blocker::from_actor(entity, pose, collider);
        let distance_to_stop = pose.translation.xz().distance(stop.position);
        let reached_stop = distance_to_stop <= ARRIVAL_RADIUS_M
            || (distance_to_stop <= OCCUPIED_STOP_ARRIVAL_M && {
                load_blockers(&mut blockers_loaded, &mut actor_blockers, &blockers);
                stop_occupied(&self_body, stop.position, &actor_blockers)
            });
        if reached_stop {
            route.begin_pause();
            route.path.sync_cancellation(&mut queue);
            face_target = Some(pose.translation + stop.facing);
            set_route_targets(&mut movement, destination, face_target);
            continue;
        }

        if route.goal.is_none() {
            let filter = terrain_filter
                .as_ref()
                .expect("terrain filter loaded when a walker has no goal");
            let probe = Vec3::new(
                stop.position.x,
                pose.translation.y + ACTOR_PROBE_LIFT_M,
                stop.position.y,
            );
            route.goal = walkable_height(&spatial, filter, probe, ACTOR_PROBE_RANGE_M, 0.0)
                .map(|y| probe.with_y(y));
        }
        let goal = route
            .goal
            .unwrap_or_else(|| Vec3::new(stop.position.x, pose.translation.y, stop.position.y));
        let needs_initial_path = !route.path.is_following();
        if let Some(corner) = next_corner(
            entity, &mut queue, layout, id, &mut route, pose, goal, delta,
        ) {
            let check_blockers = needs_initial_path
                || relevance
                    .as_deref()
                    .is_none_or(|state| state.is_active() || state.decision_due());
            if check_blockers {
                count(Counter::RouteDecisions);
                let filter = terrain_filter
                    .as_ref()
                    .expect("terrain filter loaded when a walker checks blockers");
                let detour = passing_waypoint(
                    &self_body,
                    corner,
                    &movement,
                    &actor_blockers,
                    &spatial,
                    filter,
                );
                route.held_detour = detour.map(|waypoint| (corner, waypoint));
                if let Some(state) = relevance.as_deref_mut() {
                    state.mark_decision_ran();
                }
                destination = Some(detour.unwrap_or(corner));
            } else {
                let held = route
                    .held_detour
                    .filter(|&(saved_corner, _)| saved_corner == corner)
                    .map(|(_, waypoint)| waypoint);
                destination = Some(held.unwrap_or(corner));
            }
        }
        set_route_targets(&mut movement, destination, face_target);
    }
}

fn set_route_targets(
    movement: &mut GroundMovement,
    destination: Option<Vec3>,
    face_target: Option<Vec3>,
) {
    if movement.destination != destination {
        movement.destination = destination;
    }
    if movement.face_target != face_target {
        movement.face_target = face_target;
    }
}

fn stop_occupied(actor: &Blocker, stop: Vec2, blockers: &[Blocker]) -> bool {
    blockers.iter().any(|other| {
        count(Counter::RouteCandidates);
        if other.entity == actor.entity || !other.vertically_overlaps(actor.bottom, actor.top) {
            return false;
        }
        let clearance = actor.half_width + other.half_width + PASS_MARGIN_M;
        other.position.xz().distance(stop) <= clearance
    })
}

fn next_corner(
    entity: Entity,
    queue: &mut PathQueue,
    layout: Option<crate::world::WorldLayout>,
    id: Option<&NpcId>,
    route: &mut NpcRoute,
    pose: &Transform,
    goal: Vec3,
    delta: f32,
) -> Option<Vec3> {
    match route.path.follow(
        queue,
        PathKey::new(entity, PathSlot::Route),
        route.area,
        PathPriority::Routine,
        pose.translation,
        goal,
        delta,
        layout,
    ) {
        // A path can end just short of the stop, so close the last step directly.
        FollowOutcome::Corner(corner) => Some(corner),
        FollowOutcome::Arrived => Some(goal),
        FollowOutcome::Pending => None,
        FollowOutcome::Failed(error) => {
            if !route.warned {
                warn!(
                    "{id:?} has no route to stop {} ({goal}) from {}: {error:?}",
                    route.index, pose.translation
                );
                route.warned = true;
            }
            None
        }
    }
}

/// Steer around a nearby blocking actor (such as a stationary player) standing on the leg
/// toward `corner`, choosing a flank with clear terrain and walkable ground.
fn passing_waypoint(
    actor: &Blocker,
    corner: Vec3,
    movement: &GroundMovement,
    blockers: &[Blocker],
    spatial: &SpatialQuery,
    terrain: &SpatialQueryFilter,
) -> Option<Vec3> {
    let toward = corner.xz() - actor.position.xz();
    let (forward, distance) = Dir2::new_and_length(toward).ok()?;
    let forward = forward.as_vec2();
    let right = forward.perp();
    let blocker = blockers
        .iter()
        .filter(|other| {
            count(Counter::RouteCandidates);
            if other.entity == actor.entity || !other.vertically_overlaps(actor.bottom, actor.top) {
                return false;
            }
            let offset = other.position.xz() - actor.position.xz();
            let clearance = actor.half_width + other.half_width + PASS_MARGIN_M;
            let ahead = offset.dot(forward);
            ahead >= PASS_BEHIND_CUTOFF_M
                && ahead < PASS_LOOKAHEAD_MULTIPLIER * clearance
                && ahead < distance
                && offset.dot(right).abs() < clearance
        })
        .min_by(|a, b| {
            let dist = |body: &Blocker| body.position.xz().distance_squared(actor.position.xz());
            dist(a)
                .total_cmp(&dist(b))
                .then_with(|| a.entity.cmp(&b.entity))
        })?;

    let offset = blocker.position.xz() - actor.position.xz();
    let ahead = offset.dot(forward);
    let clearance = actor.half_width + blocker.half_width + PASS_MARGIN_M;
    let preferred_side = if offset.dot(right) > 0.0 {
        -right
    } else {
        right
    };
    let forward_bias = (ahead - PASS_FORWARD_BIAS_START_M)
        .clamp(0.0, PASS_FORWARD_BIAS_MAX_M)
        .max(-ahead);
    let lateral_distance = clearance + PASS_FLANK_EXTRA_M;

    for side in [preferred_side, -preferred_side] {
        let flank_xz = blocker.position.xz() + forward * forward_bias + side * lateral_distance;
        let candidate = Vec3::new(flank_xz.x, actor.position.y, flank_xz.y);
        if can_step_to(spatial, terrain, actor, movement, candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Check chest-height horizontal clearance for the walker's body width and walkable floor
/// support between `actor.position` and `to`.
fn can_step_to(
    spatial: &SpatialQuery,
    terrain: &SpatialQueryFilter,
    actor: &Blocker,
    movement: &GroundMovement,
    to: Vec3,
) -> bool {
    let from = actor.position;
    let delta = (to - from).with_y(0.0);
    let Ok((direction, _)) = Dir3::new_and_length(delta) else {
        return true;
    };
    let lift = Vec3::Y * CHEST_RAY_HEIGHT_M;
    let right = Vec3::new(-direction.z, 0.0, direction.x) * actor.half_width;
    let from_chest = from + lift;
    let to_chest = from_chest + delta;
    clear_path(spatial, terrain, from_chest, to_chest)
        && clear_path(spatial, terrain, from_chest + right, to_chest + right)
        && clear_path(spatial, terrain, from_chest - right, to_chest - right)
        && movement.has_ground_support(spatial, terrain, from, to)
}

fn face_route_speaker_in_dialogue(
    time: Res<Time<Fixed>>,
    dialogue: Res<Dialogue>,
    players: Query<&Transform, (With<Player>, Without<NpcRoute>)>,
    mut speakers: Query<
        (&mut Transform, &mut GroundMovement, &mut NpcGait),
        (With<NpcRoute>, Without<Dead>, Without<Player>),
    >,
) {
    let Some(Screen::Conversation { speaker, .. }) = dialogue.screen() else {
        return;
    };
    let Ok(player) = players.single() else {
        return;
    };
    let Ok((mut transform, mut movement, mut gait)) = speakers.get_mut(*speaker) else {
        return;
    };
    set_route_targets(&mut movement, None, None);
    if movement.moving {
        movement.moving = false;
    }
    gait.set_if_neq(NpcGait::Idle);
    let toward = (player.translation - transform.translation).with_y(0.0);
    if toward.length_squared() > 1e-4 {
        let blend = (DIALOGUE_TURN_SPEED * time.delta_secs()).min(1.0);
        transform.rotation = transform.rotation.slerp(ground_heading(toward), blend);
    }
}

fn animate_routes(
    dialogue: Res<Dialogue>,
    mut actors: Query<(&GroundMovement, Option<&FleeState>, &mut NpcGait), With<NpcRoute>>,
) {
    for (movement, flee, mut gait) in &mut actors {
        if flee.is_none_or(FleeState::can_talk) {
            gait.set_if_neq(if !dialogue.is_open() && movement.moving {
                NpcGait::Walk(movement.speed)
            } else {
                NpcGait::Idle
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::CombatPlugin,
        enemy::EnemyPlugin,
        navigation::NavigationPlugin,
        player::PLUTONIAN_COLLIDER_RADIUS_M,
        test_app::{base_app, finish_app, step_until},
        world::{AreaInstance, AreaMember, AreaTerrain, WorldLayout},
    };
    use std::time::Duration;

    const WALK_SPEED: f32 = 1.95;

    fn route_test_app() -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.add_plugins((CombatPlugin, EnemyPlugin, NavigationPlugin, NpcRoutePlugin))
            .init_resource::<Dialogue>()
            .insert_resource(WorldLayout::SmokeArena);
        let instance = app.world_mut().spawn_empty().id();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(30.0, 1.0, 30.0),
            Transform::from_xyz(0.0, -0.5, 0.0),
            AreaTerrain,
            AreaMember(instance),
        ));
        finish_app(&mut app, 3);
        app.world_mut()
            .entity_mut(instance)
            .insert(AreaInstance::awaiting_navigation(Area::NivalisBasin));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        step_until(&mut app, 100_000, |world| {
            world
                .get::<AreaInstance>(instance)
                .is_some_and(AreaInstance::ready)
        });
        app
    }

    fn spawn_walker(app: &mut App, start: Vec3, route: NpcRoute) -> Entity {
        const HEIGHT_M: f32 = 1.66;
        const SOLE_CLEARANCE_M: f32 = 0.035;
        let radius = PLUTONIAN_COLLIDER_RADIUS_M;
        app.world_mut()
            .spawn((
                route,
                GroundMovement::new(WALK_SPEED, 0.0),
                NpcGait::Idle,
                RigidBody::Kinematic,
                CustomPositionIntegration,
                Collider::compound(vec![(
                    Vec3::Y * (HEIGHT_M * 0.5 + SOLE_CLEARANCE_M),
                    Quat::IDENTITY,
                    Collider::capsule(radius, HEIGHT_M - 2.0 * radius),
                )]),
                Transform::from_translation(start),
            ))
            .id()
    }

    #[test]
    fn generic_npc_repeats_route_and_pauses_at_each_stop() {
        let mut app = route_test_app();
        let stops = vec![
            RouteStop::new(Vec2::new(0.0, 0.0), Vec3::Z, 0.4),
            RouteStop::new(Vec2::new(4.0, 0.0), Vec3::NEG_X, 0.4),
        ];
        let walker = spawn_walker(
            &mut app,
            Vec3::ZERO,
            NpcRoute::starting_at(Area::NivalisBasin, stops, 1),
        );

        // Walks to stop 1 and pauses there.
        step_until(&mut app, 500, |world| {
            let route = world.get::<NpcRoute>(walker).expect("route");
            route.current_stop() == 1 && route.is_paused()
        });
        let at_stop_1 = app
            .world()
            .get::<Transform>(walker)
            .expect("pose")
            .translation;
        assert!(at_stop_1.xz().distance(Vec2::new(4.0, 0.0)) < 0.25);

        // Finishes pause, walks back to stop 0, pauses, then departs for stop 1 again.
        step_until(&mut app, 500, |world| {
            let route = world.get::<NpcRoute>(walker).expect("route");
            route.current_stop() == 0 && route.is_paused()
        });
        step_until(&mut app, 500, |world| {
            let route = world.get::<NpcRoute>(walker).expect("route");
            route.current_stop() == 1 && !route.is_paused()
        });
    }
}
