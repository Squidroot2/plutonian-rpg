//! Walking ground enemies and guards along the navigation mesh —
//! when returning home, searching to a last seen position, or chasing around cover.
//!
//! Planners name home in [`GroundMovement::homeward`] or step a search/chase
//! directly via [`ReturnPath::step_toward_ground`] (marking [`GroundMovement::path_active`]).
//! [`follow_return_paths`] turns `homeward` into the next corner (with crowd passing)
//! and drops the path on any tick that uses neither,
//! so reacquiring with clear sight, attacking, arriving, and dying all clear it.

use super::{GroundMovement, PursuitCrowd};
use crate::{
    combat::Dead,
    navigation::{
        AgentSize, FollowOutcome, PathFollower, PathKey, PathPriority, PathQueue, PathSlot,
    },
    player::PLAYER_GROUND_OFFSET,
    terrain::walkable_height,
    world::{Area, WorldLayout},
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
    area: Area,
    pub follower: PathFollower,
}

impl ReturnPath {
    pub(crate) fn new(size: AgentSize, area: Area) -> Self {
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
        combat::{Health, Hit},
        content::{EnemyArchetype, test_enemies},
        enemy::{EncounterClass, MeleePhase, MeleePursuit, tests::test_app_builder},
        loading::EnemyVisuals,
        navigation::NavigationPlugin,
        player::{PLAYER_GROUND_OFFSET, Player},
        roach,
        spitter_roach::{self, SpitterPhase, SpitterPursuit},
        test_app::{finish_app, step_until},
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
            .insert(AreaInstance::awaiting_navigation(Area::Surface));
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
        searching: fn(&World, Entity) -> bool,
        returning: fn(&World, Entity) -> bool,
        attacking: fn(&World, Entity) -> bool,
    }

    fn spawn_roach(commands: &mut Commands, home: Transform) -> Entity {
        roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::Roach.id())
                .expect("shipped roach"),
            home,
            Area::Surface,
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
            Area::Surface,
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
            Area::Surface,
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
        },
    ];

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
}
