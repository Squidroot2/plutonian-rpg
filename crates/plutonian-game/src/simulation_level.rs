//! Simulation levels and wake-up rules for resident actors (`docs/design/actor-simulation.md`).
//!
//! Controls how often eligible actors reconsider optional decisions while
//! keeping continuous movement, combat resolution, gameplay timers, and
//! dialogue availability at full frequency. All scheduling state is transient:
//! never persisted in checkpoints or Area records, and newly spawned or
//! restored actors start [`SimulationLevel::Active`].

use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit, ConsumableHit, Dead, Hit, PowerHit},
    crossing::village::Homebound,
    dialogue::{Dialogue, Screen},
    enemy::{self, GroundMovement, MeleePhase, MeleePursuit},
    frost_puff::FrostPuffBehavior,
    npc_flight::FleeState,
    npc_route::NpcRoute,
    player::Player,
    statuses::ActorStatuses,
    workload::{Counter, count},
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Default distance within which an actor enters [`SimulationLevel::Active`].
///
/// Derived from [`enemy::SIGHT_RANGE`] plus [`ACTIVE_MARGIN_M`].
pub(crate) const DEFAULT_ACTIVE_ENTER_M: f32 = enemy::SIGHT_RANGE + ACTIVE_MARGIN_M;
/// Approach margin beyond an actor's sight range before entering `Active`.
///
/// Covers closing distance over a full distant decision interval at sprint
/// speed (`8.4 m/s`) plus actor speed (`~3 m/s`) with safety slack.
pub(crate) const ACTIVE_MARGIN_M: f32 = 4.0;
/// Extra retreat distance beyond the `Active` enter radius before demotion.
pub(crate) const ACTIVE_HYSTERESIS_M: f32 = 3.0;
/// Distance within which an actor enters [`SimulationLevel::Nearby`].
pub(crate) const NEARBY_ENTER_M: f32 = 24.0;
/// Extra retreat distance beyond the `Nearby` enter radius before demotion.
pub(crate) const NEARBY_HYSTERESIS_M: f32 = 4.0;
/// Sustained quiet time required before each single-step demotion.
///
/// Three steps (`Active -> Nearby -> Distant -> Dormant`) take 1.5 s total,
/// avoiding boundary oscillation while settling well inside the 2 s warmup.
pub(crate) const QUIET_TO_DEMOTE_S: f32 = 0.5;
/// Optional decision cadence for [`SimulationLevel::Nearby`] actors (8 ticks at 64 Hz).
pub(crate) const NEARBY_DECISION_INTERVAL_S: f32 = 0.125;
/// Optional decision cadence for [`SimulationLevel::Distant`] actors (16 ticks at 64 Hz).
pub(crate) const DISTANT_DECISION_INTERVAL_S: f32 = 0.25;
/// Number of deterministic stagger slots used to spread distant refreshes across ticks.
const STAGGER_SLOTS: u16 = 16;
/// Extra threat radius around an actor when checking a projectile's swept path.
const WAKE_RADIUS_MARGIN_M: f32 = 1.0;
/// Default actor radius when no collider is present on a projectile wake check.
const DEFAULT_ACTOR_RADIUS_M: f32 = 0.35;

/// Decision cadence tier for a resident actor.
///
/// Ordered from least to most demanding so combining reasons uses `Ord::max`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SimulationLevel {
    Dormant,
    Distant,
    Nearby,
    #[default]
    Active,
}

impl SimulationLevel {
    /// Demote by one tier, stopping at [`Self::Dormant`].
    const fn demote_one(self) -> Self {
        match self {
            Self::Active => Self::Nearby,
            Self::Nearby => Self::Distant,
            Self::Distant | Self::Dormant => Self::Dormant,
        }
    }

    const fn decision_interval_s(self) -> Option<f32> {
        match self {
            Self::Active => None,
            Self::Nearby => Some(NEARBY_DECISION_INTERVAL_S),
            Self::Distant => Some(DISTANT_DECISION_INTERVAL_S),
            Self::Dormant => None,
        }
    }
}

/// Policy toggle for simulation levels.
///
/// Defaults to enabled (`force_active: false`). Tests can switch to
/// [`Self::full_rate`] to compare observable outcomes against full-rate simulation.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SimulationLevelPolicy {
    pub force_active: bool,
}

impl SimulationLevelPolicy {
    pub const fn full_rate() -> Self {
        Self { force_active: true }
    }
}

/// Transient per-actor simulation level and scheduling state.
///
/// Newly spawned or restored actors start [`SimulationLevel::Active`] with an
/// immediate decision due, and are never persisted to checkpoints or Area records.
#[derive(Component, Clone, Copy, Debug)]
pub struct ActorRelevance {
    level: SimulationLevel,
    quiet_elapsed_s: f32,
    decision_elapsed_s: f32,
    decision_due: bool,
    wake_pending: bool,
    last_status_revision: Option<u64>,
}

impl Default for ActorRelevance {
    fn default() -> Self {
        Self::active()
    }
}

impl ActorRelevance {
    /// Construct a freshly resident `Active` relevance state.
    pub const fn active() -> Self {
        Self {
            level: SimulationLevel::Active,
            quiet_elapsed_s: 0.0,
            decision_elapsed_s: 0.0,
            decision_due: true,
            wake_pending: false,
            last_status_revision: None,
        }
    }

    pub const fn level(&self) -> SimulationLevel {
        self.level
    }

    pub const fn is_active(&self) -> bool {
        matches!(self.level, SimulationLevel::Active)
    }

    pub const fn decision_due(&self) -> bool {
        self.decision_due
    }

    /// Promote immediately to [`SimulationLevel::Active`], canceling any pending demotion.
    pub fn wake_now(&mut self) {
        let was_lower = self.level != SimulationLevel::Active;
        self.level = SimulationLevel::Active;
        self.quiet_elapsed_s = 0.0;
        self.decision_elapsed_s = 0.0;
        self.decision_due = true;
        self.wake_pending = true;
        if was_lower {
            count(Counter::LevelPromotions);
            count(Counter::UrgentWakes);
        }
    }

    /// Record that the actor's optional decision ran on this tick.
    pub fn mark_decision_ran(&mut self) {
        self.decision_elapsed_s = 0.0;
        self.decision_due = false;
    }

    fn stagger_offset_s(entity: Entity, interval_s: f32) -> f32 {
        let slot = u16::try_from(entity.index_u32() % u32::from(STAGGER_SLOTS))
            .expect("modulo STAGGER_SLOTS fits in u16");
        interval_s * (f32::from(slot) / f32::from(STAGGER_SLOTS))
    }

    fn advance_decision_clock(&mut self, delta_s: f32) {
        match self.level.decision_interval_s() {
            None => {
                self.decision_elapsed_s = 0.0;
                self.decision_due = self.level == SimulationLevel::Active;
            }
            Some(interval_s) => {
                self.decision_elapsed_s += delta_s;
                if self.decision_elapsed_s >= interval_s {
                    self.decision_due = true;
                }
            }
        }
    }

    fn apply_demand(&mut self, entity: Entity, demand: SimulationLevel, delta_s: f32) {
        let previous = self.level;
        let (next, quiet) = step_level(previous, self.quiet_elapsed_s, demand, delta_s);
        self.level = next;
        self.quiet_elapsed_s = quiet;
        if next != previous {
            if next > previous {
                count(Counter::LevelPromotions);
            } else {
                count(Counter::LevelDemotions);
            }
            match next.decision_interval_s() {
                // Re-seed when entering a cadence tier so actors demoting in lockstep
                // spread their refreshes across ticks instead of spiking together.
                Some(interval_s) => {
                    self.decision_elapsed_s = Self::stagger_offset_s(entity, interval_s);
                    self.decision_due = false;
                }
                None => {
                    self.decision_elapsed_s = 0.0;
                    self.decision_due = next == SimulationLevel::Active;
                }
            }
        }
        self.wake_pending = false;
    }
}

/// Immediate wake request emitted by systems that cannot take `&mut ActorRelevance`
/// directly without conflicting in parallel schedules (such as projectile advancement).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeRequest {
    pub entity: Entity,
}

/// Ordering set for [`classify_levels`] in `FixedUpdate`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SimulationLevelSystems;

pub struct SimulationLevelPlugin;

impl Plugin for SimulationLevelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimulationLevelPolicy>()
            .add_message::<WakeRequest>()
            .add_systems(
                FixedUpdate,
                classify_levels
                    .in_set(SimulationLevelSystems)
                    .after(enemy::snapshot_crowd)
                    .before(enemy::plan_actions)
                    .before(crate::npc_route::walk_routes)
                    .run_if(in_state(GameState::Playing))
                    .run_if(enemy::no_dialogue),
            )
            .add_systems(
                Update,
                (
                    wake_on_hits,
                    wake_from_requests,
                    wake_dialogue_speaker,
                    wake_on_status_change,
                )
                    .chain()
                    .in_set(CombatSystems::React)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

/// Compute the next simulation level and updated quiet timer.
///
/// Promotions apply immediately and cancel any pending demotion.
/// Demotions step down by one tier only after [`QUIET_TO_DEMOTE_S`] of continuous quiet.
pub(crate) fn step_level(
    current: SimulationLevel,
    quiet_elapsed_s: f32,
    demand: SimulationLevel,
    delta_s: f32,
) -> (SimulationLevel, f32) {
    if demand >= current {
        return (demand, 0.0);
    }
    let quiet = quiet_elapsed_s + delta_s;
    if quiet >= QUIET_TO_DEMOTE_S {
        (current.demote_one(), 0.0)
    } else {
        (current, quiet)
    }
}

/// Compute distance-based demand with separate approach and retreat boundaries.
pub(crate) fn distance_demand(
    current: SimulationLevel,
    distance_m: f32,
    sight_range_m: f32,
) -> SimulationLevel {
    let active_enter = DEFAULT_ACTIVE_ENTER_M.max(sight_range_m + ACTIVE_MARGIN_M);
    let active_exit = active_enter + ACTIVE_HYSTERESIS_M;
    let nearby_enter = NEARBY_ENTER_M.max(active_exit + 1.0);
    let nearby_exit = nearby_enter + NEARBY_HYSTERESIS_M;

    let active_threshold = if current == SimulationLevel::Active {
        active_exit
    } else {
        active_enter
    };
    if distance_m <= active_threshold {
        return SimulationLevel::Active;
    }

    let nearby_threshold = if current >= SimulationLevel::Nearby {
        nearby_exit
    } else {
        nearby_enter
    };
    if distance_m <= nearby_threshold {
        return SimulationLevel::Nearby;
    }

    SimulationLevel::Dormant
}

/// Whether the swept segment `[from, to]` enters a sphere centered at `actor_center`
/// with radius `radius`.
pub(crate) fn segment_enters_threat_volume(
    from: Vec3,
    to: Vec3,
    actor_center: Vec3,
    radius: f32,
) -> bool {
    let segment = to - from;
    let length_sq = segment.length_squared();
    let t = if length_sq <= f32::EPSILON {
        0.0
    } else {
        ((actor_center - from).dot(segment) / length_sq).clamp(0.0, 1.0)
    };
    let closest = from + segment * t;
    closest.distance_squared(actor_center) <= radius * radius
}

/// Half-extent bounding radius for a collider around its bounds center.
pub(crate) fn collider_radius(collider: &Collider) -> f32 {
    let bounds = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
    let half = (bounds.max - bounds.min) * 0.5;
    half.max_element()
}

fn actor_threat_bounds(
    transform: &Transform,
    collider: Option<&Collider>,
    shot_radius: f32,
) -> (Vec3, f32) {
    let (center, actor_radius) =
        collider.map_or((transform.translation, DEFAULT_ACTOR_RADIUS_M), |shape| {
            let bounds = shape.aabb(Vec3::ZERO, transform.rotation, 0.0);
            let center = transform.translation + (bounds.min + bounds.max) * 0.5;
            let radius = ((bounds.max - bounds.min) * 0.5).max_element();
            (center, radius)
        });
    (center, actor_radius + shot_radius + WAKE_RADIUS_MARGIN_M)
}

/// Queue immediate wakes for any living non-`Active` tracked actors whose threat
/// volume intersects a projectile's swept segment `[from, to]`.
pub(crate) fn wake_along_segment<'a>(
    from: Vec3,
    to: Vec3,
    shot_radius: f32,
    exclude: Entity,
    actors: impl IntoIterator<
        Item = (
            Entity,
            &'a Transform,
            Option<&'a Collider>,
            &'a ActorRelevance,
        ),
    >,
    wakes: &mut Option<ResMut<Messages<WakeRequest>>>,
) {
    let Some(wakes) = wakes.as_mut() else {
        return;
    };
    for (entity, transform, collider, relevance) in actors {
        if entity == exclude || relevance.is_active() {
            continue;
        }
        let (center, radius) = actor_threat_bounds(transform, collider, shot_radius);
        if segment_enters_threat_volume(from, to, center, radius) {
            wakes.write(WakeRequest { entity });
        }
    }
}

fn count_level(level: SimulationLevel) {
    match level {
        SimulationLevel::Active => count(Counter::LevelActive),
        SimulationLevel::Nearby => count(Counter::LevelNearby),
        SimulationLevel::Distant => count(Counter::LevelDistant),
        SimulationLevel::Dormant => count(Counter::LevelDormant),
    }
}

fn classify_levels(
    time: Res<Time<Fixed>>,
    policy: Res<SimulationLevelPolicy>,
    dialogue: Res<Dialogue>,
    players: Query<&Transform, (With<Player>, Without<Dead>)>,
    mut actors: Query<
        (
            Entity,
            &Transform,
            &mut ActorRelevance,
            Option<&NpcRoute>,
            Option<&FleeState>,
            Option<&MeleePursuit>,
            Option<&FrostPuffBehavior>,
            Option<&GroundMovement>,
            Has<Homebound>,
        ),
        Without<Dead>,
    >,
) {
    let delta_s = time.delta_secs();
    let player_pos = players.single().ok().map(|transform| transform.translation);
    let dialogue_speaker = match dialogue.screen() {
        Some(Screen::Conversation { speaker, .. }) => Some(*speaker),
        _ => None,
    };

    for (entity, transform, mut relevance, route, flee, pursuit, puff, movement, homebound) in
        &mut actors
    {
        let position = transform.translation;
        let demand = if policy.force_active
            || relevance.wake_pending
            || dialogue_speaker == Some(entity)
            || homebound
            || flee.is_some_and(|state| !state.can_talk())
            || puff.is_some_and(FrostPuffBehavior::is_active)
            || pursuit.is_some_and(|state| {
                state.phase != MeleePhase::Waiting
                    || state.is_displaced(position)
                    || player_pos.is_some_and(|pos| state.in_chamber(pos.xz()))
            }) {
            SimulationLevel::Active
        } else {
            let sight_range = pursuit
                .map_or(0.0, MeleePursuit::sight_range)
                .max(puff.map_or(0.0, FrostPuffBehavior::alert_range));
            let proximity = player_pos.map_or(SimulationLevel::Active, |pos| {
                distance_demand(relevance.level, position.distance(pos), sight_range)
            });
            // Moving actors and actors with a scheduled route pause stay at least Distant.
            let activity = if route.is_some() || movement.is_some_and(|motion| motion.moving) {
                SimulationLevel::Distant
            } else {
                SimulationLevel::Dormant
            };
            proximity.max(activity)
        };

        relevance.apply_demand(entity, demand, delta_s);
        relevance.advance_decision_clock(delta_s);
        count_level(relevance.level);
    }
}

fn wake_on_hits(
    mut hits: MessageReader<Hit>,
    mut power_hits: MessageReader<PowerHit>,
    mut consumable_hits: MessageReader<ConsumableHit>,
    mut confirmed: MessageReader<ConfirmedHit>,
    mut actors: Query<&mut ActorRelevance, Without<Dead>>,
) {
    let mut wake = |entity: Entity| {
        if let Ok(mut relevance) = actors.get_mut(entity)
            && (!relevance.is_active() || !relevance.wake_pending)
        {
            relevance.wake_now();
        }
    };
    for hit in hits.read() {
        wake(hit.target);
        wake(hit.source);
    }
    for hit in power_hits.read() {
        wake(hit.hit.target);
        wake(hit.hit.source);
    }
    for hit in consumable_hits.read() {
        wake(hit.hit.target);
        wake(hit.hit.source);
    }
    for hit in confirmed.read() {
        wake(hit.target);
        wake(hit.source);
    }
}

fn wake_from_requests(
    mut requests: MessageReader<WakeRequest>,
    mut actors: Query<&mut ActorRelevance, Without<Dead>>,
) {
    for request in requests.read() {
        if let Ok(mut relevance) = actors.get_mut(request.entity)
            && !relevance.is_active()
        {
            relevance.wake_now();
        }
    }
}

fn wake_dialogue_speaker(
    dialogue: Res<Dialogue>,
    mut actors: Query<&mut ActorRelevance, Without<Dead>>,
) {
    if let Some(Screen::Conversation { speaker, .. }) = dialogue.screen()
        && let Ok(mut relevance) = actors.get_mut(*speaker)
        && !relevance.is_active()
    {
        relevance.wake_now();
    }
}

fn wake_on_status_change(
    mut actors: Query<
        (&ActorStatuses, &mut ActorRelevance),
        (Changed<ActorStatuses>, Without<Dead>),
    >,
) {
    for (statuses, mut relevance) in &mut actors {
        let revision = statuses.composition_revision();
        let previous = relevance.last_status_revision;
        if previous == Some(revision) {
            continue;
        }
        relevance.last_status_revision = Some(revision);
        if previous.is_some() && !relevance.is_active() {
            relevance.wake_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, Health},
        content::{EnemyArchetype, test_enemies},
        enemy::{EncounterClass, EnemyPlugin},
        loading::EnemyVisuals,
        navigation::NavigationPlugin,
        npc_flight::NpcFlightPlugin,
        npc_route::{NpcRoutePlugin, RouteStop},
        player::{NpcGait, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M},
        roach,
        statuses::StatusesPlugin,
        test_app::{base_app, finish_app, step_until},
        world::{AreaId, AreaInstance, AreaMember, AreaTerrain, WorldLayout},
    };
    use std::time::Duration;

    const STEP: Duration = Duration::from_millis(20);
    const FAR_POS: Vec3 = Vec3::new(0.0, 0.0, 45.0);
    const WALKER_SPEED: f32 = 1.95;

    fn sim_test_app(policy: SimulationLevelPolicy) -> (App, Entity) {
        let mut app = base_app(STEP);
        app.add_plugins((
            CombatPlugin,
            EnemyPlugin,
            NavigationPlugin,
            NpcRoutePlugin,
            NpcFlightPlugin,
            SimulationLevelPlugin,
            StatusesPlugin,
        ))
        .init_resource::<Dialogue>()
        .insert_resource(crate::content::test_npcs())
        .insert_resource(crate::content::test_statuses().clone())
        .insert_resource(policy)
        .insert_resource(WorldLayout::SmokeArena);
        let instance = app.world_mut().spawn_empty().id();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(140.0, 1.0, 140.0),
            Transform::from_xyz(0.0, -0.5, 0.0),
            AreaTerrain,
            AreaMember(instance),
        ));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, 0.0),
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, 1.0),
                RigidBody::Kinematic,
                CustomPositionIntegration,
            ))
            .id();
        finish_app(&mut app, 3);
        app.world_mut()
            .entity_mut(instance)
            .insert(AreaInstance::awaiting_navigation(AreaId::NivalisBasin));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        step_until(&mut app, 100_000, |world| {
            world
                .get::<AreaInstance>(instance)
                .is_some_and(AreaInstance::ready)
        });
        (app, player)
    }

    fn civilian_collider() -> Collider {
        const HEIGHT_M: f32 = 1.66;
        const SOLE_CLEARANCE_M: f32 = 0.035;
        let radius = PLUTONIAN_COLLIDER_RADIUS_M;
        Collider::compound(vec![(
            Vec3::Y * (HEIGHT_M * 0.5 + SOLE_CLEARANCE_M),
            Quat::IDENTITY,
            Collider::capsule(radius, HEIGHT_M - 2.0 * radius),
        )])
    }

    fn spawn_idle_civilian(app: &mut App, at: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                FleeState::civilian(),
                Health::new(40.0),
                NpcGait::Idle,
                RigidBody::Kinematic,
                CustomPositionIntegration,
                civilian_collider(),
                Transform::from_translation(at),
            ))
            .id()
    }

    fn spawn_walker(app: &mut App, start: Vec3, stops: Vec<RouteStop>, index: usize) -> Entity {
        app.world_mut()
            .spawn((
                NpcRoute::starting_at(AreaId::NivalisBasin, stops, index),
                GroundMovement::new(WALKER_SPEED, 0.0),
                NpcGait::Idle,
                RigidBody::Kinematic,
                CustomPositionIntegration,
                civilian_collider(),
                Transform::from_translation(start),
            ))
            .id()
    }

    fn spawn_roach(app: &mut App, home: Vec3) -> Entity {
        roach::spawn(
            &mut app.world_mut().commands(),
            &EnemyVisuals::test_stub(&roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::Roach.id())
                .expect("shipped roach"),
            Transform::from_translation(home),
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
        )
    }

    fn level_of(world: &World, entity: Entity) -> SimulationLevel {
        world
            .get::<ActorRelevance>(entity)
            .expect("tracked actor carries ActorRelevance")
            .level()
    }

    fn move_player(app: &mut App, player: Entity, at: Vec3) {
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = at.with_y(PLAYER_GROUND_OFFSET);
    }

    #[test]
    fn step_level_promotes_immediately_and_demotes_one_tier_after_quiet() {
        // Immediate multi-tier promotion cancels pending demotion.
        assert_eq!(
            step_level(SimulationLevel::Dormant, 0.4, SimulationLevel::Active, 0.02),
            (SimulationLevel::Active, 0.0)
        );
        // Demotion waits for QUIET_TO_DEMOTE_S and steps down one tier at a time.
        let (level, quiet) = step_level(
            SimulationLevel::Active,
            0.0,
            SimulationLevel::Dormant,
            QUIET_TO_DEMOTE_S * 0.5,
        );
        assert_eq!(level, SimulationLevel::Active);
        assert!(quiet > 0.0);

        let (level, quiet) = step_level(level, quiet, SimulationLevel::Dormant, QUIET_TO_DEMOTE_S);
        assert_eq!(level, SimulationLevel::Nearby);
        assert_eq!(quiet, 0.0);

        let (level, _) = step_level(level, 0.0, SimulationLevel::Dormant, QUIET_TO_DEMOTE_S);
        assert_eq!(level, SimulationLevel::Distant);

        let (level, _) = step_level(level, 0.0, SimulationLevel::Dormant, QUIET_TO_DEMOTE_S);
        assert_eq!(level, SimulationLevel::Dormant);

        // Renewed demand before the quiet timer expires cancels demotion.
        let (level, quiet) = step_level(
            SimulationLevel::Active,
            QUIET_TO_DEMOTE_S * 0.8,
            SimulationLevel::Active,
            0.02,
        );
        assert_eq!((level, quiet), (SimulationLevel::Active, 0.0));
    }

    #[test]
    fn distance_demand_uses_hysteresis_and_respects_sight_range() {
        let eps = 0.1;
        let active_enter = DEFAULT_ACTIVE_ENTER_M;
        let active_exit = active_enter + ACTIVE_HYSTERESIS_M;
        let nearby_enter = NEARBY_ENTER_M.max(active_exit + 1.0);
        let nearby_exit = nearby_enter + NEARBY_HYSTERESIS_M;
        let large_sight = active_exit + ACTIVE_MARGIN_M + 2.0;
        let large_enter = large_sight + ACTIVE_MARGIN_M;
        let large_exit = large_enter + ACTIVE_HYSTERESIS_M;
        let cases = [
            (
                SimulationLevel::Dormant,
                active_enter - eps,
                0.0,
                SimulationLevel::Active,
            ),
            (
                SimulationLevel::Dormant,
                active_enter + eps,
                0.0,
                SimulationLevel::Nearby,
            ),
            (
                SimulationLevel::Active,
                active_exit - eps,
                0.0,
                SimulationLevel::Active,
            ),
            (
                SimulationLevel::Active,
                active_exit + eps,
                0.0,
                SimulationLevel::Nearby,
            ),
            (
                SimulationLevel::Dormant,
                nearby_enter - eps,
                0.0,
                SimulationLevel::Nearby,
            ),
            (
                SimulationLevel::Dormant,
                nearby_enter + eps,
                0.0,
                SimulationLevel::Dormant,
            ),
            (
                SimulationLevel::Nearby,
                nearby_exit - eps,
                0.0,
                SimulationLevel::Nearby,
            ),
            (
                SimulationLevel::Nearby,
                nearby_exit + eps,
                0.0,
                SimulationLevel::Dormant,
            ),
            (
                SimulationLevel::Dormant,
                large_enter - eps,
                large_sight,
                SimulationLevel::Active,
            ),
            (
                SimulationLevel::Dormant,
                large_enter + eps,
                large_sight,
                SimulationLevel::Nearby,
            ),
            (
                SimulationLevel::Active,
                large_exit - eps,
                large_sight,
                SimulationLevel::Active,
            ),
        ];
        for (current, distance, sight, expected) in cases {
            assert_eq!(
                distance_demand(current, distance, sight),
                expected,
                "current={current:?} distance={distance} sight={sight}"
            );
        }
    }

    #[test]
    fn stagger_spreads_lockstep_demotions_and_ignores_active_active_wakes() {
        let mut due_ticks = std::collections::BTreeSet::new();
        let delta_s = STEP.as_secs_f32();
        for index in 0..u32::from(STAGGER_SLOTS) {
            let entity = Entity::from_raw_u32(index + 1).expect("valid test entity");
            let mut relevance = ActorRelevance::active();
            // Starting Active must clear the clock without erasing the stagger re-seed on demotion.
            relevance.apply_demand(entity, SimulationLevel::Active, delta_s);
            relevance.advance_decision_clock(delta_s);
            // Demote Active -> Nearby -> Distant in lockstep.
            relevance.apply_demand(entity, SimulationLevel::Distant, QUIET_TO_DEMOTE_S);
            relevance.apply_demand(entity, SimulationLevel::Distant, QUIET_TO_DEMOTE_S);
            assert_eq!(relevance.level(), SimulationLevel::Distant);
            let mut ticks = 0;
            while !relevance.decision_due() && ticks < 100 {
                relevance.advance_decision_clock(delta_s);
                ticks += 1;
            }
            assert!(relevance.decision_due());
            due_ticks.insert(ticks);
        }
        assert!(
            due_ticks.len() >= 4,
            "stagger must spread distant refreshes across multiple ticks, got {due_ticks:?}"
        );
    }

    #[test]
    fn timed_status_countdown_keeps_dormant_actor_asleep_until_composition_changes() {
        let (mut app, _player) = sim_test_app(SimulationLevelPolicy::default());
        let actor = app
            .world_mut()
            .spawn((
                FleeState::civilian(),
                ActorStatuses::default(),
                Health::new(40.0),
                NpcGait::Idle,
                RigidBody::Kinematic,
                CustomPositionIntegration,
                civilian_collider(),
                Transform::from_translation(FAR_POS),
            ))
            .id();
        step_until(&mut app, 250, |world| {
            level_of(world, actor) == SimulationLevel::Dormant
        });

        // A routine component mutation without a composition revision change must not wake.
        app.world_mut()
            .get_mut::<ActorStatuses>(actor)
            .expect("statuses")
            .advance(0.01);
        app.update();
        assert_eq!(level_of(app.world(), actor), SimulationLevel::Dormant);

        // Clearing an empty ActorStatuses keeps revision unchanged and stays Dormant.
        app.world_mut()
            .get_mut::<ActorStatuses>(actor)
            .expect("statuses")
            .clear();
        app.update();
        assert_eq!(level_of(app.world(), actor), SimulationLevel::Dormant);

        // An actual status admission increments composition_revision and wakes the actor.
        let catalog = crate::content::test_statuses();
        let def = catalog.statuses.first().expect("shipped status");
        let group = catalog.group(def.group).expect("status group");
        let source = app.world_mut().spawn_empty().id();
        let key = crate::statuses::StatusSourceKey {
            effect_id: def.id,
            source_actor: source,
            grant_id: def.id,
        };
        let _ = app
            .world_mut()
            .get_mut::<ActorStatuses>(actor)
            .expect("statuses")
            .admit(def, group, key);
        app.update();
        assert_eq!(level_of(app.world(), actor), SimulationLevel::Active);
    }

    #[test]
    fn projectile_swept_segment_detects_actor_crossing_between_endpoints() {
        let from = Vec3::new(-10.0, 1.0, 0.0);
        let to = Vec3::new(10.0, 1.0, 0.0);
        assert!(segment_enters_threat_volume(
            from,
            to,
            Vec3::new(0.0, 1.0, 0.5),
            1.0
        ));
        assert!(!segment_enters_threat_volume(
            from,
            to,
            Vec3::new(0.0, 1.0, 5.0),
            1.0
        ));
        assert!(!segment_enters_threat_volume(
            from,
            to,
            Vec3::new(20.0, 1.0, 0.0),
            1.0
        ));

        // A raised civilian capsule uses its half-height (not top y) and includes z extents.
        let collider = civilian_collider();
        let pose = Transform::from_xyz(0.0, 0.0, 0.0);
        let (center, radius) = actor_threat_bounds(&pose, Some(&collider), 0.1);
        assert!(
            center.y > 0.5 && center.y < 1.2,
            "unexpected center {center}"
        );
        assert!(
            radius < 1.0 + 0.1 + WAKE_RADIUS_MARGIN_M,
            "capsule radius should be half-height, not top y: {radius}"
        );
        // Rotated elongated box along Z gets its full bounding radius.
        let beam = Collider::cuboid(0.2, 0.2, 4.0);
        let (_, beam_radius) = actor_threat_bounds(&pose, Some(&beam), 0.0);
        assert!(
            beam_radius >= 2.0 + WAKE_RADIUS_MARGIN_M - 1e-3,
            "z-elongated collider must include z extent: {beam_radius}"
        );
    }

    #[test]
    fn distant_actors_demote_mass_wake_immediately_and_resist_boundary_oscillation() {
        let (mut app, player) = sim_test_app(SimulationLevelPolicy::default());
        let idle = spawn_idle_civilian(&mut app, FAR_POS);
        let walker = spawn_walker(
            &mut app,
            FAR_POS + Vec3::X * 4.0,
            vec![
                RouteStop::new(Vec2::new(4.0, 45.0), Vec3::Z, 0.4),
                RouteStop::new(Vec2::new(4.0, 52.0), Vec3::NEG_Z, 0.4),
            ],
            1,
        );
        let enemy = spawn_roach(
            &mut app,
            (FAR_POS + Vec3::X * -4.0).with_y(roach::GROUND_OFFSET),
        );

        // Newly spawned actors start Active before any deferral.
        app.update();
        for actor in [idle, walker, enemy] {
            assert_eq!(level_of(app.world(), actor), SimulationLevel::Active);
        }

        // Distant stationary actors demote to Dormant; the moving walker stays at least Distant.
        step_until(&mut app, 250, |world| {
            level_of(world, idle) == SimulationLevel::Dormant
                && level_of(world, enemy) == SimulationLevel::Dormant
                && level_of(world, walker) == SimulationLevel::Distant
        });

        // Mass activation: moving the player inside range wakes every affected actor on the same tick.
        move_player(&mut app, player, FAR_POS);
        app.update();
        for actor in [idle, walker, enemy] {
            assert_eq!(
                level_of(app.world(), actor),
                SimulationLevel::Active,
                "mass wake must promote {actor:?} with zero tick latency"
            );
        }

        // Repeatedly stepping just across the approach boundary must not oscillate the actor down.
        let outside_enter = FAR_POS + Vec3::Z * (DEFAULT_ACTIVE_ENTER_M + 0.5);
        let inside_enter = FAR_POS + Vec3::Z * (DEFAULT_ACTIVE_ENTER_M - 0.5);
        for tick in 0..40 {
            let target = if tick % 2 == 0 {
                outside_enter
            } else {
                inside_enter
            };
            move_player(&mut app, player, target);
            app.update();
            assert_eq!(
                level_of(app.world(), idle),
                SimulationLevel::Active,
                "oscillating around the enter boundary must keep the actor Active"
            );
        }
    }

    #[test]
    fn passing_civilian_matches_full_rate_route_arrival() {
        fn run(policy: SimulationLevelPolicy) -> (Vec3, usize, Option<f32>) {
            let (mut app, player) = sim_test_app(policy);
            let stops = vec![
                RouteStop::new(Vec2::new(0.0, 40.0), Vec3::Z, 0.6),
                RouteStop::new(Vec2::new(0.0, 48.0), Vec3::NEG_Z, 0.6),
            ];
            let walker = spawn_walker(&mut app, Vec3::new(0.0, 0.0, 40.0), stops, 1);

            for _ in 0..100 {
                app.update();
            }
            if !policy.force_active {
                assert_eq!(level_of(app.world(), walker), SimulationLevel::Distant);
            }

            let pose_now = app
                .world()
                .get::<Transform>(walker)
                .expect("walker pose")
                .translation;
            move_player(&mut app, player, pose_now + Vec3::Z * 1.6);
            app.update();
            assert_eq!(level_of(app.world(), walker), SimulationLevel::Active);

            let mut ticks = 0;
            step_until(&mut app, 400, |world| {
                ticks += 1;
                let route = world.get::<NpcRoute>(walker).expect("route");
                route.current_stop() == 1 && route.is_paused()
            });
            let arrived = app
                .world()
                .get::<Transform>(walker)
                .expect("walker pose")
                .translation;
            let pause = app
                .world()
                .get::<NpcRoute>(walker)
                .expect("route")
                .pause_remaining();
            (arrived, ticks, pause)
        }

        let (tiered_pos, tiered_ticks, tiered_pause) = run(SimulationLevelPolicy::default());
        let (full_pos, full_ticks, full_pause) = run(SimulationLevelPolicy::full_rate());
        assert!(
            tiered_pos.xz().distance(full_pos.xz()) < 0.35,
            "tiered arrival {tiered_pos} diverged from full-rate {full_pos}"
        );
        assert!(
            tiered_ticks.abs_diff(full_ticks) <= 8,
            "tiered arrival ticks {tiered_ticks} diverged from full-rate {full_ticks}"
        );
        assert!(
            (tiered_pause.unwrap_or(0.0) - full_pause.unwrap_or(0.0)).abs() < 0.1,
            "pause remaining diverged: tiered={tiered_pause:?} full={full_pause:?}"
        );
    }

    #[test]
    fn wakes_on_blocked_surviving_and_lethal_hits_preserve_outcomes() {
        #[derive(Clone, Copy)]
        enum ShotCase {
            Blocked,
            Surviving,
            Lethal,
        }

        for case in [ShotCase::Blocked, ShotCase::Surviving, ShotCase::Lethal] {
            let (mut app, player) = sim_test_app(SimulationLevelPolicy::default());
            let civilian = spawn_idle_civilian(&mut app, FAR_POS);
            step_until(&mut app, 250, |world| {
                level_of(world, civilian) == SimulationLevel::Dormant
            });
            let initial_hp = app
                .world()
                .get::<Health>(civilian)
                .expect("civilian health")
                .current();

            match case {
                ShotCase::Blocked => {
                    app.world_mut()
                        .write_message(WakeRequest { entity: civilian });
                }
                ShotCase::Surviving => {
                    app.world_mut().write_message(Hit {
                        source: player,
                        target: civilian,
                        damage: 5,
                        contact: None,
                    });
                }
                ShotCase::Lethal => {
                    app.world_mut().write_message(Hit {
                        source: player,
                        target: civilian,
                        damage: u16::MAX,
                        contact: None,
                    });
                }
            }
            app.update();

            let world = app.world();
            match case {
                ShotCase::Blocked => {
                    assert_eq!(level_of(world, civilian), SimulationLevel::Active);
                    assert_eq!(
                        world.get::<Health>(civilian).expect("hp").current(),
                        initial_hp
                    );
                    assert!(world.get::<Dead>(civilian).is_none());
                    step_until(&mut app, 250, |w| {
                        level_of(w, civilian) == SimulationLevel::Dormant
                    });
                }
                ShotCase::Surviving => {
                    assert_eq!(level_of(world, civilian), SimulationLevel::Active);
                    assert!(world.get::<Health>(civilian).expect("hp").current() < initial_hp);
                    assert!(world.get::<Dead>(civilian).is_none());
                }
                ShotCase::Lethal => {
                    assert!(world.get::<Dead>(civilian).is_some());
                    assert!(world.get::<FleeState>(civilian).expect("flee").can_talk());
                }
            }
        }
    }

    #[test]
    fn dormant_enemy_wakes_on_approach_and_stays_active_until_home() {
        fn engage_and_disengage(policy: SimulationLevelPolicy) -> (usize, usize) {
            let (mut app, player) = sim_test_app(policy);
            let home = FAR_POS.with_y(roach::GROUND_OFFSET);
            let enemy = spawn_roach(&mut app, home);
            for _ in 0..120 {
                app.update();
            }
            if !policy.force_active {
                assert_eq!(level_of(app.world(), enemy), SimulationLevel::Dormant);
            }

            move_player(&mut app, player, home + Vec3::Z * 4.0);
            let mut engage_ticks = 0;
            step_until(&mut app, 60, |world| {
                engage_ticks += 1;
                world.get::<MeleePursuit>(enemy).expect("pursuit").phase == MeleePhase::Pursuing
            });
            assert_eq!(level_of(app.world(), enemy), SimulationLevel::Active);

            step_until(&mut app, 120, |world| {
                world
                    .get::<Transform>(enemy)
                    .expect("pose")
                    .translation
                    .xz()
                    .distance(home.xz())
                    > 1.5
            });
            move_player(&mut app, player, Vec3::ZERO);

            let mut return_ticks = 0;
            step_until(&mut app, 600, |world| {
                return_ticks += 1;
                let phase = world.get::<MeleePursuit>(enemy).expect("pursuit").phase;
                if phase != MeleePhase::Waiting {
                    assert_eq!(
                        level_of(world, enemy),
                        SimulationLevel::Active,
                        "committed enemy ({phase:?}) must stay Active"
                    );
                    false
                } else {
                    true
                }
            });
            (engage_ticks, return_ticks)
        }

        let (tiered_engage, tiered_return) = engage_and_disengage(SimulationLevelPolicy::default());
        let (full_engage, full_return) = engage_and_disengage(SimulationLevelPolicy::full_rate());
        assert_eq!(
            tiered_engage, full_engage,
            "waking a dormant enemy must engage on the exact same tick as full-rate"
        );
        assert!(
            tiered_return.abs_diff(full_return) <= 2,
            "return to Waiting diverged: tiered={tiered_return} full={full_return}"
        );
    }
}
