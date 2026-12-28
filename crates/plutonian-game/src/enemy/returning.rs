//! Walking ground enemies and guards along the navigation mesh —
//! when returning home, searching to a last seen position, or chasing around cover.
//!
//! Planners name home in [`GroundMovement::homeward`] or step a search/chase
//! directly via [`ReturnPath::step_toward_ground`] (marking [`GroundMovement::path_active`]).
//! [`follow_return_paths`] turns `homeward` into the next corner (with crowd passing)
//! and drops the path on any tick that uses neither,
//! so reacquiring with clear sight, attacking, arriving, and dying all clear it.
//!
//! # Losing the target: opting a planner in
//!
//! A planner that wants the shared disengagement behavior (as the Charger
//! and Spitter roaches do) resolves target availability itself, then:
//!
//! 1. For an available target, computes [`sight_target`] from its position
//!    before deciding whether to engage or search. The helper takes the
//!    target position as an `Option` and never assumes it is the player, so
//!    an allied-target planner can pass its own target (or `None`).
//! 2. With no available target, calls [`disengage_without_target`] with
//!    `Some(remaining)` only while in post-attack recovery — a committed
//!    attack passes `None` and is cancelled into the return home — and maps
//!    the [`Disengagement`] outcome onto its own phase enum, clearing its
//!    last-seen position on the `AtHome`/`Returning` outcomes.
//! 3. With a target it cannot currently reacquire ([`TargetSighting::can_reacquire`]),
//!    builds its search candidate from its own approach phase
//!    (`Some((last_seen, SEARCH_SECONDS))` on first losing sight) and calls
//!    [`step_search_or_head_home`], mapping `Searching`/`Home` onto its
//!    phases and clearing its last-seen position on `Home`.
//!
//! Locked attacks, aim, attack timing, and presentation stay with the
//! planner; only the loss-of-target decision, recovery progression, and
//! return movement are shared. A planner whose search is conditional (the
//! melee planner in a chamber) can simply not call these helpers on the
//! ticks where its own rules apply.

use super::{
    AttackStep, GroundMovement, HOME_ARRIVAL_RADIUS, PursuitCrowd, SIGHT_ORIGIN_HEIGHT,
    step_recovery,
};
use crate::{
    combat::Dead,
    navigation::{
        AgentSize, FollowOutcome, PathFollower, PathKey, PathPriority, PathQueue, PathSlot,
    },
    player::PLAYER_GROUND_OFFSET,
    terrain::walkable_height,
    world::{AreaId, WorldLayout},
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Downward probe range used to find walkable ground beneath a player when
/// recording their last seen position (covers a mid-jump player).
const TARGET_GROUND_PROBE_M: f32 = 3.0;

/// The navigation path follower of one ground actor.
/// An actor without one heads straight to its goal and does not search around cover.
#[derive(Component)]
pub struct ReturnPath {
    area: AreaId,
    pub follower: PathFollower,
}

impl ReturnPath {
    pub(crate) fn new(size: AgentSize, area: AreaId) -> Self {
        Self {
            area,
            follower: PathFollower::new(size),
        }
    }

    /// Follow a queued navigation path to `goal_ground` (on the floor), returning the
    /// next corner at the actor's origin height (`ground_offset` above the floor),
    /// [`FollowOutcome::Arrived`] on arrival, [`FollowOutcome::Pending`] when waiting
    /// safely for a queued search, or [`FollowOutcome::Failed`] when no route exists.
    pub(crate) fn step_toward_ground(
        &mut self,
        entity: Entity,
        queue: &mut PathQueue,
        priority: PathPriority,
        position: Vec3,
        goal_ground: Vec3,
        ground_offset: f32,
        delta: f32,
        layout: Option<WorldLayout>,
    ) -> FollowOutcome {
        let offset = Vec3::Y * ground_offset;
        match self.follower.follow(
            queue,
            PathKey::new(entity, PathSlot::Return),
            self.area,
            priority,
            position - offset,
            goal_ground,
            delta,
            layout,
        ) {
            FollowOutcome::Corner(point) => FollowOutcome::Corner(point + offset),
            other => other,
        }
    }

    /// Forget any held path so the next query plans immediately.
    pub fn clear(&mut self) {
        self.follower.clear();
    }

    pub fn radius_m(&self) -> f32 {
        self.follower.size().radius_m()
    }
}

/// Whether an actor of `radius` has an unobstructed straight corridor from
/// `from` to `to` (checked with center and lateral-edge rays).
pub(crate) fn clear_corridor(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    from: Vec3,
    to: Vec3,
    radius: f32,
) -> bool {
    let delta = (to - from).with_y(0.0);
    let Some(forward) = delta.try_normalize() else {
        return true;
    };
    let right = Vec3::new(-forward.z, 0.0, forward.x) * radius;
    super::clear_path(spatial, filter, from, to)
        && super::clear_path(spatial, filter, from + right, to + right)
        && super::clear_path(spatial, filter, from - right, to - right)
}

/// Floor position under a player's origin, resilient to jumps and slopes.
pub fn ground_under(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    player_origin: Vec3,
) -> Vec3 {
    let y = walkable_height(spatial, filter, player_origin, TARGET_GROUND_PROBE_M, 0.0)
        .unwrap_or(player_origin.y - PLAYER_GROUND_OFFSET);
    player_origin.with_y(y)
}

/// Whether the crowd-passing waypoint toward the target was already computed
/// for this enemy this tick (by the melee planner's bite approach), in which
/// case it can be reused when the destination remains the target itself.
pub enum TargetPassing {
    /// Reuse this `passing_waypoint` result for the target.
    Reuse(Option<Vec3>),
    /// Compute the passing waypoint for the chosen destination inside.
    Compute,
}

/// Choose the movement destination toward a visible target: direct (with
/// crowd passing) when the body corridor is unobstructed, the next
/// navigation corner (with crowd passing) when a wall grazes the straight line,
/// or `position` to wait safely while a queued search is pending.
pub fn pursue_destination(
    entity: Entity,
    position: Vec3,
    target: Vec3,
    target_ground: Vec3,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<WorldLayout>,
    crowd: &PursuitCrowd,
    spatial: &SpatialQuery,
    motion: &mut GroundMovement,
    path: Option<&mut ReturnPath>,
    passing: TargetPassing,
) -> Vec3 {
    let next_target = if let Some(path) = path
        && !clear_corridor(
            spatial,
            &crowd.sight,
            position + Vec3::Y * super::SIGHT_ORIGIN_HEIGHT,
            target,
            path.radius_m(),
        ) {
        motion.path_active = true;
        match path.step_toward_ground(
            entity,
            queue,
            PathPriority::Combat,
            position,
            target_ground,
            motion.ground_offset,
            delta,
            layout,
        ) {
            FollowOutcome::Corner(corner) => corner,
            FollowOutcome::Pending => return position,
            FollowOutcome::Arrived | FollowOutcome::Failed(_) => target,
        }
    } else {
        target
    };
    let waypoint = match passing {
        // The bite approach already scanned bodies toward the target; reuse
        // that result when the destination is still the target itself.
        TargetPassing::Reuse(waypoint) if next_target == target => waypoint,
        _ => crowd.passing_waypoint(entity, next_target, None, |point| {
            motion.can_pass(spatial, &crowd.sight, position, point)
        }),
    };
    waypoint.unwrap_or(next_target)
}

/// Outcome of one fixed tick searching toward a hidden player's last seen position.
pub enum SearchStep {
    /// Keep searching with the updated timer and crowd-adjusted next corner.
    Continue { remaining: f32, destination: Vec3 },
    /// Arrived without seeing the player, timed out, out of leash, or no route.
    GiveUp,
}

/// Advance a ground enemy's search toward `last_seen_ground` along its
/// navigation path, applying crowd passing to the next corner.
pub fn step_search(
    entity: Entity,
    position: Vec3,
    home: Vec3,
    leash_radius: f32,
    last_seen_ground: Vec3,
    remaining: f32,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<WorldLayout>,
    crowd: &PursuitCrowd,
    spatial: &SpatialQuery,
    motion: &GroundMovement,
    path: Option<&mut ReturnPath>,
) -> SearchStep {
    let next_remaining = remaining - delta;
    if next_remaining <= 0.0
        || position.xz().distance(home.xz()) >= leash_radius
        || last_seen_ground.xz().distance(home.xz()) >= leash_radius
    {
        if let Some(path) = path {
            path.follower.clear_in(queue);
        }
        return SearchStep::GiveUp;
    }
    let Some(path) = path else {
        return SearchStep::GiveUp;
    };
    match path.step_toward_ground(
        entity,
        queue,
        PathPriority::Combat,
        position,
        last_seen_ground,
        motion.ground_offset,
        delta,
        layout,
    ) {
        FollowOutcome::Corner(corner) => {
            let waypoint = crowd.passing_waypoint(entity, corner, None, |point| {
                motion.can_pass(spatial, &crowd.sight, position, point)
            });
            SearchStep::Continue {
                remaining: next_remaining,
                destination: waypoint.unwrap_or(corner),
            }
        }
        FollowOutcome::Pending => SearchStep::Continue {
            remaining: next_remaining,
            destination: position,
        },
        FollowOutcome::Arrived | FollowOutcome::Failed(_) => {
            path.follower.clear_in(queue);
            SearchStep::GiveUp
        }
    }
}

/// Where [`head_home`] left an actor relative to its home anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeDisposition {
    /// Within [`HOME_ARRIVAL_RADIUS`] of home; the anchor's height was synced
    /// to the actor and no homeward destination was set.
    AtHome,
    /// A homeward destination was set on the actor's [`GroundMovement`], for
    /// [`follow_return_paths`] to walk along the navigation mesh.
    Returning,
}

/// Send one tick of return-home movement, shared by disengaging planners.
///
/// `speed` restores the planner's approach speed when `Some` (a planner that
/// raised its speed for a committed attack passes the approach speed here;
/// one that never changes speed passes `None`). The caller records the
/// returned [`HomeDisposition`] in its own phase enum and clears its own
/// last-seen position; this helper owns only the home anchor and movement.
pub fn head_home(
    home: &mut Transform,
    motion: &mut GroundMovement,
    position: Vec3,
    speed: Option<f32>,
) -> HomeDisposition {
    if let Some(speed) = speed {
        motion.speed = speed;
    }
    if position.xz().distance(home.translation.xz()) < HOME_ARRIVAL_RADIUS {
        home.translation.y = position.y;
        HomeDisposition::AtHome
    } else {
        motion.homeward = Some(home.translation);
        HomeDisposition::Returning
    }
}

/// One tick's decision after the target became unavailable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Disengagement {
    /// Post-attack recovery is still running; the caller keeps its recovery
    /// phase with the new remaining time and sets no destination this tick.
    Recovering(f32),
    /// Recovery finished this tick (or none was running): the caller is at
    /// home and should idle there.
    AtHome,
    /// Recovery finished this tick (or none was running): the caller is
    /// walking home.
    Returning,
}

/// Advance one tick with no available target, shared by disengaging planners.
///
/// `recovery_remaining` is `Some` only while the planner is in its
/// post-attack recovery; every other state — approach, search, return, and
/// any committed attack — passes `None`, so a committed attack is cancelled
/// immediately instead of producing its hit or projectile. Recovery always
/// finishes before the return home starts, so a recovering actor neither
/// moves home early nor resumes its attack. Disengagement itself does not
/// touch already-released projectiles; their own systems govern them (the
/// spit advance system clears them when no living player remains).
pub fn disengage_without_target(
    recovery_remaining: Option<f32>,
    delta: f32,
    home: &mut Transform,
    motion: &mut GroundMovement,
    position: Vec3,
    speed: Option<f32>,
) -> Disengagement {
    if let Some(remaining) = recovery_remaining
        && let AttackStep::Recovery(next) = step_recovery(remaining, delta)
    {
        return Disengagement::Recovering(next);
    }
    match head_home(home, motion, position, speed) {
        HomeDisposition::AtHome => Disengagement::AtHome,
        HomeDisposition::Returning => Disengagement::Returning,
    }
}

/// One tick's sight and leash decision for a possible target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TargetSighting {
    /// The target is within sight range with a clear path to it.
    pub has_sight: bool,
    /// Both actor and target are within the leash of home and the actor has sight.
    pub sees_target: bool,
    /// The actor is within [`HOME_ARRIVAL_RADIUS`] of home.
    pub near_home: bool,
}

impl TargetSighting {
    /// Whether the target may be (re)acquired this tick: a returning actor
    /// must first arrive home, a waiting or engaged one may act at once.
    pub fn can_reacquire(self, returning: bool) -> bool {
        self.sees_target && (!returning || self.near_home)
    }
}

/// Compute the shared sight/leash decision for `target` this tick.
///
/// `target` is `None` when the caller has no available target; the caller
/// owns that availability decision, so this helper does not assume the
/// target is the player. `sight_range` and `leash_radius` are the planner's
/// own tuning. `near_home` is computed even without a target.
pub fn sight_target(
    spatial: &SpatialQuery,
    sight_filter: &SpatialQueryFilter,
    position: Vec3,
    target: Option<Vec3>,
    home: Vec3,
    sight_range: f32,
    leash_radius: f32,
) -> TargetSighting {
    let near_home = position.xz().distance(home.xz()) < HOME_ARRIVAL_RADIUS;
    let Some(target) = target else {
        return TargetSighting {
            has_sight: false,
            sees_target: false,
            near_home,
        };
    };
    let has_sight = (target - position).length_squared() < sight_range * sight_range
        && super::clear_path(
            spatial,
            sight_filter,
            position + Vec3::Y * SIGHT_ORIGIN_HEIGHT,
            target,
        );
    let sees_target = has_sight
        && position.xz().distance(home.xz()) < leash_radius
        && target.xz().distance(home.xz()) < leash_radius;
    TargetSighting {
        has_sight,
        sees_target,
        near_home,
    }
}

/// Outcome of [`step_search_or_head_home`] for one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SearchOrHome {
    /// Keep searching with the updated timer and the destination to walk to.
    Searching { remaining: f32, destination: Vec3 },
    /// The search gave up (or never started): head home instead.
    Home(HomeDisposition),
}

/// Search toward the last seen position while sight is broken, or head home
/// when the search gives up, times out, or never started.
///
/// `search` is the planner's candidate — `Some((last_seen, remaining))` from
/// its approach phase on first losing sight, or from its searching phase
/// thereafter — and `was_searching` whether it is currently in that phase,
/// so a finished search drops its held path before heading home. `speed` is
/// forwarded to [`head_home`].
pub fn step_search_or_head_home(
    entity: Entity,
    position: Vec3,
    home: &mut Transform,
    leash_radius: f32,
    search: Option<(Vec3, f32)>,
    was_searching: bool,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<WorldLayout>,
    crowd: &PursuitCrowd,
    spatial: &SpatialQuery,
    motion: &mut GroundMovement,
    speed: Option<f32>,
    mut path: Option<&mut ReturnPath>,
) -> SearchOrHome {
    if let Some((last_seen, remaining)) = search
        && let SearchStep::Continue {
            remaining,
            destination,
        } = step_search(
            entity,
            position,
            home.translation,
            leash_radius,
            last_seen,
            remaining,
            delta,
            queue,
            layout,
            crowd,
            spatial,
            motion,
            path.as_deref_mut(),
        )
    {
        motion.destination = Some(destination);
        motion.path_active = true;
        return SearchOrHome::Searching {
            remaining,
            destination,
        };
    }
    if was_searching && let Some(path) = path {
        path.follower.clear_in(queue);
    }
    SearchOrHome::Home(head_home(home, motion, position, speed))
}

pub fn follow_return_paths(
    time: Res<Time<Fixed>>,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<WorldLayout>>,
    crowd: Res<PursuitCrowd>,
    spatial: SpatialQuery,
    mut actors: Query<(
        Entity,
        &Transform,
        &mut GroundMovement,
        Option<&mut ReturnPath>,
        Has<Dead>,
    )>,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    for (entity, transform, mut motion, path, dead) in &mut actors {
        let home = motion.homeward.take().filter(|_| !dead);
        let active = std::mem::take(&mut motion.path_active) && !dead;
        let Some(mut path) = path else {
            if let Some(home) = home {
                motion.destination = Some(home);
            }
            continue;
        };
        let Some(home) = home else {
            if !active {
                path.follower.clear_in(&mut queue);
            } else {
                path.follower.sync_cancellation(&mut queue);
            }
            continue;
        };
        let area = path.area;
        let Some(corner) = path.follower.next_point(
            &mut queue,
            PathKey::new(entity, PathSlot::Return),
            area,
            PathPriority::Routine,
            transform.translation,
            home,
            motion.ground_offset,
            delta,
            layout,
        ) else {
            motion.destination = None;
            continue;
        };
        let waypoint = crowd.passing_waypoint(entity, corner, None, |point| {
            motion.can_pass(&spatial, &crowd.sight, transform.translation, point)
        });
        motion.destination = Some(waypoint.unwrap_or(corner));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        GameState,
        charger_roach::{self, ChargerPhase, ChargerPursuit},
        combat::{ConfirmedHit, Health, Hit},
        content::{EnemyArchetype, test_enemies},
        enemy::{
            EncounterClass, Enemy, MeleePhase, MeleePursuit,
            tests::{test_app, test_app_builder},
        },
        loading::EnemyVisuals,
        navigation::NavigationPlugin,
        player::{PLAYER_GROUND_OFFSET, Player},
        roach,
        spitter_roach::{self, SpitterPhase, SpitterPursuit},
        test_app::{STEP, finish_app, step_until},
        world::{AreaInstance, AreaMember, AreaTerrain, WorldLayout},
    };

    /// How far from the wall each side of it the actor and its home stand.
    pub(crate) const FROM_WALL_M: f32 = 3.0;
    pub(crate) const RETURN_BUDGET: usize = 2_000;

    /// A navigable floor at the height of `center`,
    /// with a wall across it along x that has to be walked round.
    /// `add` installs the planners under test.
    pub(crate) fn walled_app(center: Vec3, add: impl FnOnce(&mut App)) -> App {
        let mut app = test_app_builder();
        // Keeps these meshes out of the cache that tests share.
        app.insert_resource(WorldLayout::SmokeArena)
            .add_plugins(NavigationPlugin);
        add(&mut app);
        let instance = app.world_mut().spawn_empty().id();
        for (at, size) in [
            (center - Vec3::Y * 0.5, Vec3::new(24.0, 1.0, 24.0)),
            (center + Vec3::Y * 1.5, Vec3::new(10.0, 3.0, 0.3)),
        ] {
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                Transform::from_translation(at),
                AreaTerrain,
                AreaMember(instance),
            ));
        }
        finish_app(&mut app, 3);
        app.world_mut()
            .entity_mut(instance)
            .insert(AreaInstance::awaiting_navigation(AreaId::NivalisBasin));
        step_until(&mut app, 100_000, |world| {
            world
                .get::<AreaInstance>(instance)
                .is_some_and(AreaInstance::ready)
        });
        app
    }

    pub(crate) fn following(world: &World, actor: Entity) -> bool {
        world
            .get::<ReturnPath>(actor)
            .expect("the actor has a way home")
            .follower
            .is_following()
    }

    pub(crate) fn place(app: &mut App, actor: Entity, at: Vec3) {
        app.world_mut()
            .get_mut::<Transform>(actor)
            .expect("the actor has a pose")
            .translation = at;
    }

    pub(crate) fn flat_distance(app: &App, actor: Entity, to: Vec3) -> f32 {
        app.world()
            .get::<Transform>(actor)
            .expect("the actor has a pose")
            .translation
            .xz()
            .distance(to.xz())
    }

    struct Species {
        name: &'static str,
        spawn: fn(&mut Commands, Transform) -> Entity,
        ground_offset: f32,
        waiting: fn(&World, Entity) -> bool,
        engaged: fn(&World, Entity) -> bool,
        approach: fn(&World, Entity) -> bool,
        searching: fn(&World, Entity) -> bool,
        returning: fn(&World, Entity) -> bool,
        attacking: fn(&World, Entity) -> bool,
        /// The committed part of the attack, past any telegraph (Brace, for the Charger).
        committed: fn(&World, Entity) -> bool,
        recovery_remaining: fn(&World, Entity) -> Option<f32>,
        /// Player distance (metres along +Z from home) for the committed-attack scenario.
        committed_distance_m: f32,
    }

    fn spawn_roach(commands: &mut Commands, home: Transform) -> Entity {
        roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::Roach.id())
                .expect("shipped roach"),
            home,
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
        )
    }

    fn spawn_charger(commands: &mut Commands, home: Transform) -> Entity {
        charger_roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&charger_roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::ChargerRoach.id())
                .expect("shipped Charger"),
            home,
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
        )
    }

    fn spawn_spitter(commands: &mut Commands, home: Transform) -> Entity {
        spitter_roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&spitter_roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::SpitterRoach.id())
                .expect("shipped Spitter"),
            home,
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
        )
    }

    fn phase<T: Component>(world: &World, actor: Entity) -> &T {
        world.get::<T>(actor).expect("the actor has its planner")
    }

    const SPECIES: [Species; 3] = [
        Species {
            name: "melee",
            spawn: spawn_roach,
            ground_offset: roach::GROUND_OFFSET,
            waiting: |world, actor| {
                phase::<MeleePursuit>(world, actor).phase == MeleePhase::Waiting
            },
            engaged: |world, actor| {
                !matches!(
                    phase::<MeleePursuit>(world, actor).phase,
                    MeleePhase::Waiting | MeleePhase::Returning
                )
            },
            searching: |world, actor| {
                matches!(
                    phase::<MeleePursuit>(world, actor).phase,
                    MeleePhase::Searching { .. }
                )
            },
            returning: |world, actor| {
                phase::<MeleePursuit>(world, actor).phase == MeleePhase::Returning
            },
            attacking: |world, actor| {
                matches!(
                    phase::<MeleePursuit>(world, actor).phase,
                    MeleePhase::Windup(_) | MeleePhase::Recovery(_)
                )
            },
            committed: |world, actor| {
                matches!(
                    phase::<MeleePursuit>(world, actor).phase,
                    MeleePhase::Windup(_)
                )
            },
            approach: |world, actor| {
                phase::<MeleePursuit>(world, actor).phase == MeleePhase::Pursuing
            },
            recovery_remaining: |world, actor| match phase::<MeleePursuit>(world, actor).phase {
                MeleePhase::Recovery(remaining) => Some(remaining),
                _ => None,
            },
            committed_distance_m: 2.0,
        },
        Species {
            name: "charger",
            spawn: spawn_charger,
            ground_offset: charger_roach::GROUND_OFFSET,
            waiting: |world, actor| {
                phase::<ChargerPursuit>(world, actor).phase == ChargerPhase::Waiting
            },
            engaged: |world, actor| {
                !matches!(
                    phase::<ChargerPursuit>(world, actor).phase,
                    ChargerPhase::Waiting | ChargerPhase::Returning
                )
            },
            searching: |world, actor| {
                matches!(
                    phase::<ChargerPursuit>(world, actor).phase,
                    ChargerPhase::Searching { .. }
                )
            },
            returning: |world, actor| {
                phase::<ChargerPursuit>(world, actor).phase == ChargerPhase::Returning
            },
            attacking: |world, actor| {
                matches!(
                    phase::<ChargerPursuit>(world, actor).phase,
                    ChargerPhase::Brace(_) | ChargerPhase::Rush { .. }
                )
            },
            committed: |world, actor| {
                matches!(
                    phase::<ChargerPursuit>(world, actor).phase,
                    ChargerPhase::Rush { .. }
                )
            },
            approach: |world, actor| {
                phase::<ChargerPursuit>(world, actor).phase == ChargerPhase::Pursuing
            },
            recovery_remaining: |world, actor| match phase::<ChargerPursuit>(world, actor).phase {
                ChargerPhase::Recovery(remaining) => Some(remaining),
                _ => None,
            },
            committed_distance_m: 3.0,
        },
        Species {
            name: "spitter",
            spawn: spawn_spitter,
            ground_offset: spitter_roach::GROUND_OFFSET,
            waiting: |world, actor| {
                phase::<SpitterPursuit>(world, actor).phase == SpitterPhase::Waiting
            },
            engaged: |world, actor| {
                !matches!(
                    phase::<SpitterPursuit>(world, actor).phase,
                    SpitterPhase::Waiting | SpitterPhase::Returning
                )
            },
            searching: |world, actor| {
                matches!(
                    phase::<SpitterPursuit>(world, actor).phase,
                    SpitterPhase::Searching { .. }
                )
            },
            returning: |world, actor| {
                phase::<SpitterPursuit>(world, actor).phase == SpitterPhase::Returning
            },
            attacking: |world, actor| {
                matches!(
                    phase::<SpitterPursuit>(world, actor).phase,
                    SpitterPhase::Windup { .. }
                )
            },
            committed: |world, actor| {
                matches!(
                    phase::<SpitterPursuit>(world, actor).phase,
                    SpitterPhase::Windup { .. }
                )
            },
            approach: |world, actor| {
                phase::<SpitterPursuit>(world, actor).phase == SpitterPhase::Repositioning
            },
            recovery_remaining: |world, actor| match phase::<SpitterPursuit>(world, actor).phase {
                SpitterPhase::Recovery(remaining) => Some(remaining),
                _ => None,
            },
            committed_distance_m: 3.5,
        },
    ];

    fn projectile_count(app: &mut App) -> usize {
        let mut shots = app
            .world_mut()
            .query_filtered::<Entity, With<crate::enemy::ranged::SpitProjectile>>();
        shots.iter(app.world()).count()
    }

    fn actor_hit_since(
        app: &App,
        cursor: &mut bevy::ecs::message::MessageCursor<ConfirmedHit>,
        actor: Entity,
    ) -> bool {
        cursor
            .read(app.world().resource::<Messages<ConfirmedHit>>())
            .any(|hit| hit.source == actor)
    }

    /// The phase a species is in when the test target is taken away.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum LossScenario {
        Approach,
        Committed,
        Recovery,
    }

    fn drive_to_loss_phase(
        app: &mut App,
        species: &Species,
        scenario: LossScenario,
        actor: Entity,
        home: Vec3,
    ) {
        match scenario {
            LossScenario::Approach => {
                step_until(app, 600, |world| (species.approach)(world, actor));
                // Away from home, so disengaging must walk it back rather
                // than finding itself already arrived.
                step_until(app, 600, |world| {
                    (species.approach)(world, actor)
                        && world
                            .get::<Transform>(actor)
                            .expect("actor pose")
                            .translation
                            .xz()
                            .distance(home.xz())
                            > 1.0
                });
            }
            LossScenario::Committed => {
                step_until(app, 600, |world| (species.committed)(world, actor));
            }
            LossScenario::Recovery => {
                step_until(app, 2_000, |world| {
                    (species.recovery_remaining)(world, actor).is_some()
                });
            }
        }
    }

    fn loss_scenario_app(species: &Species, scenario: LossScenario) -> (App, Entity, Entity, Vec3) {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(30.0, 1.0, 30.0),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        let player_z = match scenario {
            LossScenario::Committed => species.committed_distance_m,
            LossScenario::Approach | LossScenario::Recovery => 5.5,
        };
        let player = world
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, player_z),
            ))
            .id();
        let home = Vec3::new(0.0, species.ground_offset, 0.0);
        let actor = (species.spawn)(&mut world.commands(), Transform::from_translation(home));
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }
        (app, player, actor, home)
    }

    #[test]
    fn losing_the_target_cancels_attacks_finishes_recovery_and_reacquires() {
        // Only the Charger and Spitter planners adopt the shared
        // disengagement; the melee planner keeps its own no-target behavior.
        for species in SPECIES.iter().filter(|species| species.name != "melee") {
            for scenario in [
                LossScenario::Approach,
                LossScenario::Committed,
                LossScenario::Recovery,
            ] {
                let name = species.name;
                let (mut app, player, actor, home) = loss_scenario_app(species, scenario);

                let spawn_speed = app
                    .world()
                    .get::<GroundMovement>(actor)
                    .expect("actor movement")
                    .speed;
                drive_to_loss_phase(&mut app, species, scenario, actor, home);

                let recovery_at_loss = (species.recovery_remaining)(app.world(), actor);
                if scenario == LossScenario::Recovery {
                    assert!(
                        recovery_at_loss.is_some(),
                        "{name}: the recovery scenario must start in recovery"
                    );
                }
                let projectiles_at_loss = projectile_count(&mut app);
                app.world_mut().despawn(player);
                let mut hit_cursor = app
                    .world()
                    .resource::<Messages<ConfirmedHit>>()
                    .get_cursor_current();

                let mut previous_remaining = recovery_at_loss;
                let mut recovery_ticks = 0usize;
                let mut saw_recovery_end = scenario != LossScenario::Recovery;
                let mut reached_waiting = false;
                for tick in 0..RETURN_BUDGET {
                    app.update();
                    assert!(
                        !actor_hit_since(&app, &mut hit_cursor, actor),
                        "{name} {scenario:?}: an abandoned attack must not hit after losing the target"
                    );
                    assert!(
                        projectile_count(&mut app) <= projectiles_at_loss,
                        "{name} {scenario:?}: losing the target must not release a new projectile"
                    );
                    if tick == 0 && projectiles_at_loss > 0 {
                        // A shot released before the loss follows its existing
                        // behavior: `advance_spit` clears in-flight shots when
                        // no living player remains. Disengagement neither
                        // releases nor hits with it.
                        assert_eq!(
                            projectile_count(&mut app),
                            0,
                            "{name} {scenario:?}: the already-released shot must be cleared with the target gone"
                        );
                    }
                    match scenario {
                        LossScenario::Approach if tick == 0 => {
                            assert!(
                                !(species.approach)(app.world(), actor)
                                    && !(species.attacking)(app.world(), actor),
                                "{name}: losing the target during approach must cancel it at once"
                            );
                        }
                        LossScenario::Committed if tick == 0 => {
                            assert!(
                                !(species.attacking)(app.world(), actor),
                                "{name}: losing the target during a committed attack must cancel it at once"
                            );
                            assert_eq!(
                                app.world()
                                    .get::<GroundMovement>(actor)
                                    .expect("actor movement")
                                    .speed,
                                spawn_speed,
                                "{name}: cancelling a committed attack must restore approach speed"
                            );
                        }
                        LossScenario::Recovery => {
                            if let Some(remaining) =
                                (species.recovery_remaining)(app.world(), actor)
                            {
                                recovery_ticks += 1;
                                assert!(
                                    remaining <= previous_remaining.expect("recovery is running"),
                                    "{name}: recovery without a target must keep counting down"
                                );
                                previous_remaining = Some(remaining);
                            } else if !saw_recovery_end {
                                saw_recovery_end = true;
                                assert!(
                                    (species.returning)(app.world(), actor)
                                        || (species.waiting)(app.world(), actor),
                                    "{name}: finishing recovery without a target must head home"
                                );
                            }
                        }
                        _ => {}
                    }
                    if (species.waiting)(app.world(), actor) {
                        reached_waiting = true;
                        break;
                    }
                }
                assert!(
                    reached_waiting,
                    "{name} {scenario:?}: losing the target must eventually bring it home"
                );
                assert!(
                    flat_distance(&app, actor, home) < 0.3,
                    "{name} {scenario:?}: it must arrive home"
                );
                if scenario == LossScenario::Recovery {
                    assert!(saw_recovery_end, "{name}: its recovery must finish");
                    // Recovery lasts its remaining time at one harness fixed
                    // step per update, plus slack for the finishing tick.
                    use az::CheckedAs as _;
                    let budget = (recovery_at_loss.expect("recovery is running")
                        / STEP.as_secs_f32())
                    .ceil()
                    .checked_as::<usize>()
                    .expect("recovery tick budget fits in usize")
                        + 2;
                    assert!(
                        recovery_ticks <= budget,
                        "{name}: recovery without a target lasted {recovery_ticks} ticks, budget {budget}"
                    );
                }
                assert_eq!(
                    app.world()
                        .get::<GroundMovement>(actor)
                        .expect("actor movement")
                        .speed,
                    spawn_speed,
                    "{name} {scenario:?}: returning home must leave approach speed set"
                );

                // A fresh target near home is reacquired after arriving.
                app.world_mut().spawn((
                    Player::default(),
                    Health::new(500.0),
                    Transform::from_translation(home.with_y(PLAYER_GROUND_OFFSET) + Vec3::X * 3.0),
                ));
                step_until(&mut app, 600, |world| (species.engaged)(world, actor));
            }
        }
    }

    #[test]
    fn enemies_walk_round_a_wall_to_get_home_and_can_reacquire() {
        for species in SPECIES {
            let name = species.name;
            let mut app = walled_app(Vec3::ZERO, |_| {});
            let home = Vec3::new(0.0, species.ground_offset, -FROM_WALL_M);
            let away = home.with_z(FROM_WALL_M);
            let player = app
                .world_mut()
                .spawn((
                    Player::default(),
                    Health::new(500.0),
                    Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, 40.0),
                ))
                .id();
            let actor = (species.spawn)(
                &mut app.world_mut().commands(),
                Transform::from_translation(home),
            );
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            app.update();
            place(&mut app, actor, away);
            app.update();
            app.update();
            assert!(following(app.world(), actor), "{name}: takes a path");
            step_until(&mut app, RETURN_BUDGET, |world| {
                (species.waiting)(world, actor)
            });
            assert!(flat_distance(&app, actor, home) < 0.3, "{name}: is home");
            assert!(!following(app.world(), actor), "{name}: drops the path");

            place(
                &mut app,
                player,
                home.with_y(PLAYER_GROUND_OFFSET) + Vec3::X * 3.0,
            );
            step_until(&mut app, 100, |world| (species.engaged)(world, actor));

            // Dying on the way home drops the path too.
            place(&mut app, player, Vec3::new(0.0, PLAYER_GROUND_OFFSET, 40.0));
            step_until(&mut app, RETURN_BUDGET, |world| {
                (species.waiting)(world, actor)
            });
            place(&mut app, actor, away);
            app.update();
            app.update();
            assert!(following(app.world(), actor), "{name}: takes a path again");
            app.world_mut().write_message(Hit {
                source: player,
                target: actor,
                damage: u16::MAX,
                contact: None,
            });
            step_until(&mut app, 100, |world| !following(world, actor));
        }
    }

    #[test]
    fn enemies_round_a_wall_to_last_seen_without_attacking_hidden_then_attack_on_sight() {
        use crate::combat::CombatState;

        for species in SPECIES {
            let name = species.name;
            let mut app = walled_app(Vec3::ZERO, |_| {});
            // Wall spans x = -5..5 at z = 0. Home sits south of the wall;
            // the corner at (6.0, 0.0) is visible from home and opens onto the far side.
            let home = Vec3::new(2.0, species.ground_offset, -4.0);
            let corner = Vec3::new(6.0, PLAYER_GROUND_OFFSET, 0.0);
            let behind_wall = Vec3::new(3.2, PLAYER_GROUND_OFFSET, 1.4);
            let player = app
                .world_mut()
                .spawn((
                    Player::default(),
                    Health::new(500.0),
                    Transform::from_translation(corner),
                ))
                .id();
            let actor = (species.spawn)(
                &mut app.world_mut().commands(),
                Transform::from_translation(home),
            );
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            step_until(&mut app, 100, |world| (species.engaged)(world, actor));

            // Step behind the wall and stop. The enemy must search without
            // starting any attack while the player is hidden, then reacquire
            // after rounding the corner and attack.
            place(&mut app, player, behind_wall);
            let mut saw_searching = false;
            let mut saw_attack = false;
            let mut max_x = f32::NEG_INFINITY;
            for _ in 0..RETURN_BUDGET {
                app.update();
                let world = app.world();
                max_x = max_x.max(
                    world
                        .get::<Transform>(actor)
                        .expect("actor pose")
                        .translation
                        .x,
                );
                if (species.searching)(world, actor) {
                    saw_searching = true;
                    assert_eq!(
                        *world.resource::<CombatState>(),
                        CombatState::Engaged,
                        "{name}: searching enemy counts as a combat threat"
                    );
                    assert!(
                        !(species.attacking)(world, actor),
                        "{name}: must not start an attack while searching"
                    );
                }
                if (species.attacking)(world, actor) {
                    saw_attack = true;
                    break;
                }
            }
            assert!(saw_searching, "{name}: must search on losing sight");
            assert!(
                saw_attack,
                "{name}: must round the wall, regain sight, and attack"
            );
            assert!(
                max_x > 5.0,
                "{name}: must have rounded the east edge of the wall (max_x={max_x})"
            );
        }
    }

    #[test]
    fn enemies_reach_last_seen_give_up_and_return_home_when_player_leaves() {
        use crate::combat::CombatState;

        for species in SPECIES {
            let name = species.name;
            let mut app = walled_app(Vec3::ZERO, |_| {});
            let home = Vec3::new(3.0, species.ground_offset, -2.5);
            let corner = Vec3::new(6.0, PLAYER_GROUND_OFFSET, 0.0);
            let escaped = Vec3::new(-4.0, PLAYER_GROUND_OFFSET, 6.0);
            let player = app
                .world_mut()
                .spawn((
                    Player::default(),
                    Health::new(500.0),
                    Transform::from_translation(corner),
                ))
                .id();
            let actor = (species.spawn)(
                &mut app.world_mut().commands(),
                Transform::from_translation(home),
            );
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            step_until(&mut app, 100, |world| (species.engaged)(world, actor));

            place(&mut app, player, escaped);
            let mut saw_searching = false;
            let mut closest_to_corner = f32::INFINITY;
            let mut saw_returning = false;
            for _ in 0..RETURN_BUDGET {
                app.update();
                let world = app.world();
                let pos = world.get::<Transform>(actor).expect("pose").translation;
                if (species.searching)(world, actor) {
                    saw_searching = true;
                    closest_to_corner = closest_to_corner.min(pos.xz().distance(corner.xz()));
                    assert!(
                        !(species.attacking)(world, actor),
                        "{name}: must not attack while player is hidden"
                    );
                }
                if (species.returning)(world, actor) {
                    saw_returning = true;
                    assert_eq!(
                        *world.resource::<CombatState>(),
                        CombatState::Clear,
                        "{name}: returning enemy clears combat state"
                    );
                    break;
                }
            }
            assert!(saw_searching, "{name}: must search to last seen");
            assert!(
                closest_to_corner < 1.0,
                "{name}: must reach last seen before giving up, closest {closest_to_corner}"
            );
            assert!(saw_returning, "{name}: must give up and return home");
            step_until(&mut app, RETURN_BUDGET, |world| {
                (species.waiting)(world, actor)
            });
            assert!(flat_distance(&app, actor, home) < 0.3, "{name}: is home");
        }
    }

    #[test]
    fn breaking_sight_beyond_leash_sends_enemy_home() {
        let mut app = walled_app(Vec3::ZERO, |_| {});
        let home = Vec3::new(0.0, roach::GROUND_OFFSET, -8.5);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, -4.0),
            ))
            .id();
        let actor = spawn_roach(
            &mut app.world_mut().commands(),
            Transform::from_translation(home),
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        step_until(&mut app, 100, |world| {
            phase::<MeleePursuit>(world, actor).phase == MeleePhase::Pursuing
        });

        // Break sight behind the wall, then move the searching roach itself
        // beyond the 10 m leash (`step_search` checks the enemy position
        // against the leash before walking another step).
        place(&mut app, player, Vec3::new(0.0, PLAYER_GROUND_OFFSET, 1.0));
        step_until(&mut app, 100, |world| {
            matches!(
                phase::<MeleePursuit>(world, actor).phase,
                MeleePhase::Searching { .. }
            )
        });
        place(&mut app, actor, Vec3::new(8.0, roach::GROUND_OFFSET, -2.0));
        step_until(&mut app, 100, |world| {
            phase::<MeleePursuit>(world, actor).phase == MeleePhase::Returning
        });
        step_until(&mut app, RETURN_BUDGET, |world| {
            phase::<MeleePursuit>(world, actor).phase == MeleePhase::Waiting
        });
        assert!(flat_distance(&app, actor, home) < 0.3);
    }

    #[test]
    fn two_enemies_chase_around_one_corner_without_blocking_each_other() {
        use crate::combat::ConfirmedHit;

        let mut app = walled_app(Vec3::ZERO, |_| {});
        let corner = Vec3::new(6.0, PLAYER_GROUND_OFFSET, 0.0);
        let behind_wall = Vec3::new(3.2, PLAYER_GROUND_OFFSET, 1.6);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_translation(corner),
            ))
            .id();
        let lead = spawn_roach(
            &mut app.world_mut().commands(),
            Transform::from_xyz(3.2, roach::GROUND_OFFSET, -2.2),
        );
        let trailer = spawn_roach(
            &mut app.world_mut().commands(),
            Transform::from_xyz(2.0, roach::GROUND_OFFSET, -3.2),
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        step_until(&mut app, 100, |world| {
            [lead, trailer]
                .into_iter()
                .all(|actor| phase::<MeleePursuit>(world, actor).phase == MeleePhase::Pursuing)
        });

        place(&mut app, player, behind_wall);
        let mut cursor = app
            .world()
            .resource::<Messages<ConfirmedHit>>()
            .get_cursor_current();
        let mut attackers = std::collections::HashSet::new();
        for _ in 0..RETURN_BUDGET {
            app.update();
            for hit in cursor.read(app.world().resource::<Messages<ConfirmedHit>>()) {
                if hit.target == player {
                    attackers.insert(hit.source);
                }
            }
            if attackers.contains(&lead) && attackers.contains(&trailer) {
                break;
            }
        }
        assert!(
            attackers.contains(&lead) && attackers.contains(&trailer),
            "both pursuers must round the corner and land a hit, got {attackers:?}; lead={:?} {:?}, trailer={:?} {:?}",
            app.world().get::<Transform>(lead).map(|t| t.translation),
            phase::<MeleePursuit>(app.world(), lead).phase,
            app.world().get::<Transform>(trailer).map(|t| t.translation),
            phase::<MeleePursuit>(app.world(), trailer).phase,
        );
    }

    #[test]
    fn returning_melee_enemy_flanks_a_blocker_on_its_way_home() {
        let species = &SPECIES[0];
        let (mut app, player, actor, home) = loss_scenario_app(species, LossScenario::Approach);
        drive_to_loss_phase(&mut app, species, LossScenario::Approach, actor, home);
        // Start the return from well away from home so the blocker stands
        // between the actor and home, not beside home itself.
        step_until(&mut app, 600, |world| {
            (species.approach)(world, actor)
                && world
                    .get::<Transform>(actor)
                    .expect("actor pose")
                    .translation
                    .xz()
                    .distance(home.xz())
                    > 3.0
        });
        let start = app
            .world()
            .get::<Transform>(actor)
            .expect("actor pose")
            .translation;
        let between = Vec3::new((start.x + home.x) * 0.5, start.y, (start.z + home.z) * 0.5);
        // A stationary body standing on the straight way home: the return
        // must flank it (crowd passing on the return path), not stall.
        app.world_mut().spawn((
            Enemy,
            RigidBody::Static,
            Collider::sphere(0.45),
            Transform::from_translation(between),
        ));
        // The melee planner idles with no player at all, so break sight and
        // leash by moving the player away instead of despawning them.
        place(&mut app, player, Vec3::new(0.0, PLAYER_GROUND_OFFSET, 40.0));

        let mut return_start: Option<Vec3> = None;
        let mut max_deviation = 0.0f32;
        let mut reached_waiting = false;
        for _ in 0..RETURN_BUDGET {
            app.update();
            let world = app.world();
            let position = world
                .get::<Transform>(actor)
                .expect("actor pose")
                .translation;
            if (species.returning)(world, actor) {
                let origin = *return_start.get_or_insert(position);
                let segment = home.xz() - origin.xz();
                if segment.length_squared() > 1e-6 {
                    let along =
                        (position.xz() - origin.xz()).dot(segment) / segment.length_squared();
                    let closest = origin.xz() + segment * along.clamp(0.0, 1.0);
                    max_deviation = max_deviation.max(position.xz().distance(closest));
                }
            }
            if (species.waiting)(world, actor) {
                reached_waiting = true;
                break;
            }
        }
        assert!(
            reached_waiting,
            "returning enemy never got home past the blocker"
        );
        assert!(flat_distance(&app, actor, home) < 0.3, "is home");
        assert!(
            max_deviation > 0.2,
            "returning enemy must flank the blocker, deviation {max_deviation}"
        );
    }
}
