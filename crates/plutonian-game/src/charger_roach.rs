use crate::{
    GameState,
    combat::{CombatSystems, Dead, Hit},
    content::EnemyDefinition,
    enemy::{self, EnemyClip, EnemyModel, EnemyPose, GroundMovement, PursuitCrowd},
    loading::EnemyVisuals,
    navigation::{AgentSize, PathQueue},
    player::{PLUTONIAN_COLLIDER_RADIUS_M, Player},
    terrain::ground_heading,
    world::Area,
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Bellows Charger roach model and runtime animation contract for #669 and #673:
/// - **Root & grounding (Bevy Y-up, `+Z` forward):** model origin `(0, 0, 0)` sits
///   [`GROUND_OFFSET`] (`0.34 m`) above the walkable floor, where all six claw tips rest solidly
///   at `Y = -0.34 m` across idle, brace, recovery, and stance frames.
/// - **Visual envelope:** `~1.92 m` neutral leg span (`±0.96 m` X, widening to `±1.08 m` when
///   braced), `~1.67 m` fore-aft length (`-0.88..+0.79 m` Z), and `~0.74 m` shell height off the
///   floor at rest (dropping to `~0.58 m` during the compressed low-silhouette rush).
/// - **Collider (#669):** compound cuboid sized [`COLLIDER_SIZE`] (`1.20 × 1.05 × 1.45 m`, X/Y/Z)
///   extending upward from the floor at `Y = COLLIDER_SIZE.y / 2.0 - GROUND_OFFSET + 0.01`,
///   matching the ordinary roach convention while clearing the `5.6 m` cellar charge lane and
///   `2.56 m` gallery weave gaps.
/// - **Clips (authored at 60 fps; world rush translation owned by gameplay #669):**
///   - `ChargerIdle` (`2.000 s`): seamless breathing loop with subtle bellows plate heave and
///     planted feet.
///   - `ChargerCrawl` (`0.600 s`): seamless alternating tripod scuttle matching the Relay roach
///     cadence.
///   - `ChargerCharge` (`1.200 s`): one-shot bellows brace and committed rush:
///     - `0.000–0.600 s`: legs splay wide, body drops low, and all three overlapping armour plates
///       compress tightly together with a late pre-launch tremor.
///     - `0.600–1.200 s` ([`RUSH_LAUNCH_SECONDS`]): committed low-silhouette rush maintaining
///       tight plate compression through the rapid horizontal sprint; front contact point sits at
///       [`CONTACT_OFFSET`] (`(0.0, -0.12, 0.76)` in local Bevy coordinates).
///   - `ChargerRecovery` (`1.000 s`, [`RECOVERY_CLIP`]): starts from the exact low compressed
///     rush pose (allowing seamless transition either at rush end or on early wall impact), brakes,
///     separates the three plates wide to expose the dark bellows gaps (`0.180–0.650 s`), and
///     settles cleanly back into `ChargerIdle` / `ChargerCrawl` frame 0.
///   - `ChargerDeath` (`0.800 s`): roach-family belly-up roll with the three plates separating
///     slightly and six dark legs curling upward; final resting shell clears the floor at
///     `Y = -0.32 m` (`>= -GROUND_OFFSET`).
pub const MODEL: EnemyModel = EnemyModel {
    path: "models/charger_roach.glb",
    clips: [
        EnemyClip::new("ChargerIdle", 2.0),
        EnemyClip::new("ChargerCharge", 1.2),
        EnemyClip::new("ChargerDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("ChargerCrawl", 0.6)),
    extra_clips: &[EnemyClip::new(RECOVERY_CLIP, RECOVERY_DURATION_S)],
};

pub const RECOVERY_CLIP: &str = "ChargerRecovery";
pub(crate) const RECOVERY_DURATION_S: f32 = 1.0;

pub const GROUND_OFFSET: f32 = 0.34;

/// Authored brace duration inside the `ChargerCharge` clip (launch at `0.600 s`).
/// Gameplay brace time comes from the enemy catalog windup, tuned to match.
#[expect(
    dead_code,
    reason = "documents the authored brace timing in the ChargerCharge clip for catalog tuning"
)]
pub(crate) const RUSH_LAUNCH_SECONDS: f32 = 0.6;

pub(crate) const CONTACT_OFFSET: Vec3 = Vec3::new(0.0, -0.12, 0.76);

pub(crate) const COLLIDER_SIZE: Vec3 = Vec3::new(1.20, 1.05, 1.45);

/// Stop this far short of a swept-shape obstruction so the rush ends touching cover
/// without penetrating it.
const WALL_BACKOFF_M: f32 = 0.02;
const RUSH_SEGMENT_EPSILON_M: f32 = 0.001;

/// Configuration for a Charger roach's brace-and-rush attack.
///
/// Distances are in meters, durations in seconds, and speeds in meters per
/// second. `range` is both the pursuit distance at which the Charger braces
/// and the maximum distance one rush travels before it runs out of momentum.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    /// Ground pursuit speed before the Charger braces.
    #[serde(rename = "speed_mps")]
    pub(crate) speed: f32,
    /// Committed straight-rush speed once the brace launches.
    #[serde(rename = "rush_speed_mps")]
    pub rush_speed: f32,
    /// Brace trigger distance and maximum rush travel distance.
    #[serde(rename = "range_m")]
    pub range: f32,
    /// Visible brace (telegraph) duration before the rush launches.
    #[serde(rename = "windup_seconds")]
    pub windup: f32,
    /// Vulnerable recovery after a hit or a missed rush.
    #[serde(rename = "recovery_seconds")]
    pub recovery: f32,
    /// Longer vulnerable recovery after the rush impacts solid cover.
    #[serde(rename = "wall_recovery_seconds")]
    pub(crate) wall_recovery: f32,
    /// Damage dealt by the single contact of one rush.
    pub damage: u16,
}

impl Charge {
    pub(crate) fn is_valid(self) -> bool {
        self.damage != 0
            && [
                self.speed,
                self.rush_speed,
                self.range,
                self.windup,
                self.recovery,
                self.wall_recovery,
            ]
            .into_iter()
            .all(crate::content::positive)
    }
}

#[derive(Component)]
pub struct ChargerRoach;

/// Pursuit and committed-attack state for one Charger roach.
///
/// The Charger crawls toward a visible player like an ordinary roach, then
/// braces in place facing the target. The direction locked at brace start
/// cannot change: the rush that follows travels in a straight line until it
/// connects, exhausts its range, or impacts solid cover. Every rush end
/// enters a vulnerable recovery before pursuit resumes.
#[derive(Component)]
pub struct ChargerPursuit {
    pub phase: ChargerPhase,
    home: Transform,
    charge: Charge,
    locked_dir: Vec3,
    last_seen: Option<Vec3>,
}

impl ChargerPursuit {
    pub(crate) fn set_home(&mut self, translation: Vec3) {
        self.home.translation = translation;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChargerPhase {
    Waiting,
    Pursuing,
    Searching {
        last_seen: Vec3,
        remaining: f32,
    },
    /// Visible telegraph; `remaining` counts down to the locked-direction launch.
    Brace(f32),
    /// Committed straight rush with `remaining_m` of travel left.
    Rush {
        remaining_m: f32,
    },
    /// Vulnerable opening; `remaining` counts down to resumed pursuit.
    Recovery(f32),
    Returning,
}

pub(crate) struct ChargerPlugin;

impl Plugin for ChargerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            plan_charger_actions
                .before(enemy::follow_return_paths)
                .after(enemy::snapshot_crowd)
                .run_if(in_state(GameState::Playing))
                .run_if(enemy::no_dialogue),
        )
        .add_systems(
            Update,
            pose_chargers
                .before(enemy::animate)
                .after(CombatSystems::Resolve)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: Area,
    class: enemy::EncounterClass,
) -> Entity {
    let charge = definition.charge();
    let entity = enemy::spawn_enemy(
        commands,
        ChargerRoach,
        visuals.get(&MODEL),
        home,
        area,
        class,
        definition.body(),
        (
            ChargerPursuit {
                phase: ChargerPhase::Waiting,
                home,
                charge,
                locked_dir: Vec3::ZERO,
                last_seen: None,
            },
            GroundMovement::new(charge.speed, GROUND_OFFSET),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            collider(),
        ),
    );
    commands
        .entity(entity)
        .insert(enemy::ReturnPath::new(AgentSize::Large, area));
    entity
}

pub(crate) fn collider() -> Collider {
    // Extend the collider upward from the floor at the Charger's model height.
    Collider::compound(vec![(
        Vec3::new(0.0, COLLIDER_SIZE.y / 2.0 - GROUND_OFFSET + 0.01, 0.0),
        Quat::IDENTITY,
        Collider::cuboid(COLLIDER_SIZE.x, COLLIDER_SIZE.y, COLLIDER_SIZE.z),
    )])
}

/// Whether the player's body crosses the corridor swept by one rush step.
///
/// `direction` is the locked unit rush heading on the ground plane and
/// `travel_m` is how far the Charger's center advances this step. The front
/// contact point leads the center by [`CONTACT_OFFSET`], and the target's own
/// radius widens the corridor, so a fast rush cannot skip over the player
/// between fixed ticks.
fn rush_contact(start: Vec3, direction: Vec3, travel_m: f32, target: Vec3) -> bool {
    let to_target = (target - start).with_y(0.0);
    let ahead_m = to_target.dot(direction);
    let lateral_m = (to_target - direction * ahead_m).length();
    let front_reach_m = CONTACT_OFFSET.z + PLUTONIAN_COLLIDER_RADIUS_M;
    let back_reach_m = COLLIDER_SIZE.z / 2.0;
    ahead_m >= -back_reach_m
        && ahead_m <= travel_m + front_reach_m
        && lateral_m <= COLLIDER_SIZE.x / 2.0 + PLUTONIAN_COLLIDER_RADIUS_M
}

/// Movement speed is deliberately left untouched: rush-ending ticks keep any
/// destination they set reachable at rush speed for the shared mover this
/// tick, and pursuit speed is restored when the recovery ends (the planner's
/// decision branch and `head_home` both reset it before setting a destination).
fn enter_recovery(pursuit: &mut ChargerPursuit, seconds: f32) {
    pursuit.phase = ChargerPhase::Recovery(seconds);
}

fn head_home(pursuit: &mut ChargerPursuit, motion: &mut GroundMovement, position: Vec3) {
    motion.speed = pursuit.charge.speed;
    pursuit.last_seen = None;
    if position.xz().distance(pursuit.home.translation.xz()) < enemy::HOME_ARRIVAL_RADIUS {
        pursuit.phase = ChargerPhase::Waiting;
        pursuit.home.translation.y = position.y;
    } else {
        pursuit.phase = ChargerPhase::Returning;
        motion.homeward = Some(pursuit.home.translation);
    }
}

fn begin_brace(
    pursuit: &mut ChargerPursuit,
    transform: &mut Transform,
    position: Vec3,
    target: Vec3,
) {
    let toward = (target - position).with_y(0.0);
    let direction = if toward.length_squared() >= enemy::DESTINATION_EPSILON_SQUARED {
        toward.normalize()
    } else {
        (transform.rotation * Vec3::Z)
            .with_y(0.0)
            .normalize_or_zero()
    };
    pursuit.locked_dir = direction;
    transform.rotation = ground_heading(direction);
    pursuit.phase = ChargerPhase::Brace(pursuit.charge.windup);
}

/// First obstruction along `direction` within one rush step, swept with the
/// Charger's full collider so thin walls cannot be tunnelled. Returns the
/// travel distance to contact and the obstructing entity; the caller decides
/// whether it counts as cover or as an actor that merely blocks the lane.
fn rush_obstruction_m(
    spatial: &SpatialQuery,
    entity: Entity,
    player_entity: Entity,
    transform: &Transform,
    collider: &Collider,
    direction: Vec3,
    step_m: f32,
) -> Option<(f32, Entity)> {
    let aim = Dir3::new(direction).ok()?;
    let filter = SpatialQueryFilter::from_excluded_entities([entity, player_entity]);
    spatial
        .cast_shape(
            collider,
            transform.translation,
            transform.rotation,
            aim,
            &ShapeCastConfig::from_max_distance(step_m),
            &filter,
        )
        .map(|hit| (hit.distance, hit.entity))
}

/// Solid cover ends a rush in the long wall recovery; an actor blocking the
/// lane (ally, NPC, or other creature) only ends it in ordinary recovery.
/// Static world geometry counts as cover, as does anything whose rigid body
/// cannot be classified.
fn obstruction_is_cover(rigid_bodies: &Query<&RigidBody>, hit_entity: Entity) -> bool {
    rigid_bodies
        .get(hit_entity)
        .map_or(true, |body| matches!(body, RigidBody::Static))
}

/// Advance one committed rush tick: at most one hit, stopping at the player,
/// at solid cover, at unsupported ground, or at the end of the rush range.
fn step_rush(
    delta: f32,
    entity: Entity,
    player_entity: Entity,
    spatial: &SpatialQuery,
    crowd: &PursuitCrowd,
    rigid_bodies: &Query<&RigidBody>,
    pursuit: &mut ChargerPursuit,
    transform: &mut Transform,
    motion: &mut GroundMovement,
    collider: &Collider,
    target: Vec3,
    hits: &mut MessageWriter<Hit>,
) {
    let ChargerPhase::Rush { remaining_m } = pursuit.phase else {
        return;
    };
    let charge = pursuit.charge;
    let position = transform.translation;
    let direction = pursuit.locked_dir;
    let step_m = (charge.rush_speed * delta).min(remaining_m);
    if step_m <= RUSH_SEGMENT_EPSILON_M {
        enter_recovery(pursuit, charge.recovery);
        return;
    }
    let obstruction_m = rush_obstruction_m(
        spatial,
        entity,
        player_entity,
        transform,
        collider,
        direction,
        step_m,
    );
    let travel_m =
        obstruction_m.map_or(step_m, |(distance, _)| (distance - WALL_BACKOFF_M).max(0.0));
    if rush_contact(position, direction, travel_m, target) {
        hits.write(Hit {
            source: entity,
            target: player_entity,
            damage: charge.damage,
            contact: None,
        });
        enter_recovery(pursuit, charge.recovery);
        return;
    }
    if let Some((distance, hit_entity)) = obstruction_m {
        if distance > WALL_BACKOFF_M {
            motion.destination = Some(position + direction * (distance - WALL_BACKOFF_M));
        }
        let recovery_s = if obstruction_is_cover(rigid_bodies, hit_entity) {
            charge.wall_recovery
        } else {
            charge.recovery
        };
        enter_recovery(pursuit, recovery_s);
        return;
    }
    let ahead = position + direction * step_m;
    if !motion.can_pass(spatial, &crowd.sight, position, ahead) {
        enter_recovery(pursuit, charge.recovery);
        return;
    }
    motion.destination = Some(ahead);
    let next_remaining_m = remaining_m - step_m;
    if next_remaining_m <= RUSH_SEGMENT_EPSILON_M {
        // Recovery starts now, but this tick's destination remains set so the
        // shared mover completes the final step before the pause begins.
        enter_recovery(pursuit, charge.recovery);
    } else {
        pursuit.phase = ChargerPhase::Rush {
            remaining_m: next_remaining_m,
        };
    }
}

fn plan_charger_actions(
    crowd: Res<PursuitCrowd>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<crate::world::WorldLayout>>,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut chargers: Query<
        (
            Entity,
            &mut ChargerPursuit,
            &mut Transform,
            &mut GroundMovement,
            &Collider,
            Option<&mut enemy::ReturnPath>,
        ),
        (With<ChargerRoach>, Without<Player>, Without<Dead>),
    >,
    rigid_bodies: Query<&RigidBody>,
    mut hits: MessageWriter<Hit>,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let target = player.single().ok();
    let shared_target_ground =
        target.map(|(_, transform)| enemy::target_ground(&crowd, &spatial, transform.translation));
    for (entity, mut pursuit, mut transform, mut motion, collider, mut path) in &mut chargers {
        motion.destination = None;
        motion.face_target = None;
        let position = transform.translation;
        let Some((player_entity, player_transform)) = target else {
            // No living player to pursue: abandon any committed attack and head home.
            if let ChargerPhase::Recovery(remaining) = pursuit.phase {
                match enemy::step_recovery(remaining, delta) {
                    enemy::AttackStep::Finished => head_home(&mut pursuit, &mut motion, position),
                    enemy::AttackStep::Recovery(next) => {
                        pursuit.phase = ChargerPhase::Recovery(next);
                    }
                    _ => {}
                }
            } else {
                head_home(&mut pursuit, &mut motion, position);
            }
            continue;
        };
        let charge = pursuit.charge;
        match pursuit.phase {
            ChargerPhase::Brace(remaining) => {
                transform.rotation = ground_heading(pursuit.locked_dir);
                let next = (remaining - delta).max(0.0);
                if next <= 0.0 {
                    pursuit.phase = ChargerPhase::Rush {
                        remaining_m: charge.range,
                    };
                    motion.speed = charge.rush_speed;
                } else {
                    pursuit.phase = ChargerPhase::Brace(next);
                }
                continue;
            }
            ChargerPhase::Rush { .. } => {
                step_rush(
                    delta,
                    entity,
                    player_entity,
                    &spatial,
                    &crowd,
                    &rigid_bodies,
                    &mut pursuit,
                    &mut transform,
                    &mut motion,
                    collider,
                    player_transform.translation,
                    &mut hits,
                );
                continue;
            }
            ChargerPhase::Recovery(remaining) => match enemy::step_recovery(remaining, delta) {
                enemy::AttackStep::Finished => {
                    pursuit.phase = ChargerPhase::Pursuing;
                }
                enemy::AttackStep::Recovery(next) => {
                    pursuit.phase = ChargerPhase::Recovery(next);
                    continue;
                }
                _ => continue,
            },
            ChargerPhase::Waiting
            | ChargerPhase::Pursuing
            | ChargerPhase::Searching { .. }
            | ChargerPhase::Returning => {}
        }
        // Reacquisition follows the shared ground-pursuit rules: a visible
        // player near home is pursued; losing sight searches to the last seen
        // position; otherwise the Charger returns home and must arrive before
        // it can reacquire.
        motion.speed = charge.speed;
        let target_pos = player_transform.translation;
        let to_target = target_pos - position;
        let has_sight = to_target.length_squared() < enemy::SIGHT_RANGE * enemy::SIGHT_RANGE
            && enemy::clear_path(
                &spatial,
                &crowd.sight,
                position + Vec3::Y * enemy::SIGHT_ORIGIN_HEIGHT,
                target_pos,
            );
        let enemy_within_leash =
            position.xz().distance(pursuit.home.translation.xz()) < enemy::LEASH;
        let target_within_leash =
            target_pos.xz().distance(pursuit.home.translation.xz()) < enemy::LEASH;
        let sees_player = enemy_within_leash && target_within_leash && has_sight;
        let near_home =
            position.xz().distance(pursuit.home.translation.xz()) < enemy::HOME_ARRIVAL_RADIUS;
        if sees_player && (pursuit.phase != ChargerPhase::Returning || near_home) {
            pursuit.phase = ChargerPhase::Pursuing;
            let target_ground = shared_target_ground
                .expect("a living player is present when the Charger sees them");
            pursuit.last_seen = Some(target_ground);
            if to_target.with_y(0.0).length() <= charge.range {
                begin_brace(&mut pursuit, &mut transform, position, target_pos);
                continue;
            }
            motion.destination = Some(enemy::pursue_destination(
                entity,
                position,
                target_pos,
                target_ground,
                delta,
                &mut queue,
                layout,
                &crowd,
                &spatial,
                &mut motion,
                path.as_deref_mut(),
                enemy::TargetPassing::Compute,
            ));
            continue;
        }
        search_charger(
            entity,
            position,
            has_sight,
            delta,
            &mut queue,
            layout,
            &crowd,
            &spatial,
            &mut pursuit,
            &mut motion,
            path.as_deref_mut(),
        );
    }
}

/// Search toward the last seen position while sight is broken, or head home
/// when the search gives up, times out, or never started.
fn search_charger(
    entity: Entity,
    position: Vec3,
    has_sight: bool,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<crate::world::WorldLayout>,
    crowd: &PursuitCrowd,
    spatial: &SpatialQuery,
    pursuit: &mut ChargerPursuit,
    motion: &mut GroundMovement,
    mut path: Option<&mut enemy::ReturnPath>,
) {
    let search_state = match pursuit.phase {
        ChargerPhase::Searching {
            last_seen,
            remaining,
        } if !has_sight => Some((last_seen, remaining)),
        ChargerPhase::Pursuing if !has_sight => pursuit
            .last_seen
            .map(|last_seen| (last_seen, enemy::SEARCH_SECONDS)),
        _ => None,
    };
    if let Some((last_seen, remaining)) = search_state
        && let enemy::SearchStep::Continue {
            remaining,
            destination,
        } = enemy::step_search(
            entity,
            position,
            pursuit.home.translation,
            enemy::LEASH,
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
        pursuit.phase = ChargerPhase::Searching {
            last_seen,
            remaining,
        };
        motion.destination = Some(destination);
        motion.path_active = true;
        return;
    }
    if matches!(pursuit.phase, ChargerPhase::Searching { .. })
        && let Some(path) = path
    {
        path.clear();
    }
    head_home(pursuit, motion, position);
}

fn pose_chargers(
    mut chargers: Query<
        (&ChargerPursuit, &GroundMovement, &mut EnemyPose),
        (With<ChargerRoach>, Without<Dead>),
    >,
) {
    for (pursuit, motion, mut pose) in &mut chargers {
        pose.set_if_neq(match pursuit.phase {
            ChargerPhase::Brace(_) | ChargerPhase::Rush { .. } => EnemyPose::Attacking,
            ChargerPhase::Recovery(_) => EnemyPose::Extra(RECOVERY_CLIP),
            _ if motion.moving => EnemyPose::Moving,
            _ => EnemyPose::Idle,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Health,
        content::{EnemyArchetype, test_enemies},
        enemy::tests::test_app,
        player::PLAYER_GROUND_OFFSET,
    };

    fn charge() -> Charge {
        test_enemies()
            .get(EnemyArchetype::ChargerRoach.id())
            .expect("shipped Charger definition")
            .charge()
    }

    fn spawn_arena(player_pos: Vec3) -> (App, Entity, Entity) {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(30.0, 1.0, 30.0),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        let player = world
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_translation(player_pos),
            ))
            .id();
        let charger = spawn(
            &mut world.commands(),
            &EnemyVisuals::test_stub(&MODEL),
            test_enemies()
                .get(EnemyArchetype::ChargerRoach.id())
                .expect("shipped Charger definition"),
            Transform::from_xyz(0.0, GROUND_OFFSET, 0.0),
            Area::Surface,
            enemy::EncounterClass::Disposable,
        );
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }
        (app, player, charger)
    }

    fn phase(world: &World, charger: Entity) -> ChargerPhase {
        world
            .get::<ChargerPursuit>(charger)
            .expect("charger pursuit")
            .phase
    }

    fn pose(world: &World, charger: Entity) -> EnemyPose {
        *world.get::<EnemyPose>(charger).expect("charger pose")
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

    #[test]
    fn rush_contact_checks_the_swept_corridor() {
        let start = Vec3::ZERO;
        let direction = Vec3::Z;
        let travel_m = 1.0;
        assert!(rush_contact(
            start,
            direction,
            travel_m,
            Vec3::new(0.0, 0.0, 1.5)
        ));
        assert!(rush_contact(
            start,
            direction,
            travel_m,
            Vec3::new(
                COLLIDER_SIZE.x / 2.0 + PLUTONIAN_COLLIDER_RADIUS_M - 0.01,
                0.0,
                0.5
            )
        ));
        assert!(!rush_contact(
            start,
            direction,
            travel_m,
            Vec3::new(
                COLLIDER_SIZE.x / 2.0 + PLUTONIAN_COLLIDER_RADIUS_M + 0.01,
                0.0,
                0.5
            )
        ));
        assert!(!rush_contact(
            start,
            direction,
            travel_m,
            Vec3::new(0.0, 0.0, -2.0)
        ));
        assert!(!rush_contact(
            start,
            direction,
            travel_m,
            Vec3::new(0.0, 0.0, 3.5)
        ));
    }

    #[test]
    fn pursuit_braces_rushes_hits_once_recovers_and_reacquires() {
        let charge = charge();
        let initial_health = 500.0;
        let (mut app, player, charger) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 6.0));
        let mut saw_pursuing = false;
        let mut saw_rush = false;
        let mut brace_pose = None;
        let mut recovery_pose = None;
        for _ in 0..600 {
            app.update();
            match phase(app.world(), charger) {
                ChargerPhase::Pursuing => saw_pursuing = true,
                ChargerPhase::Brace(_) => {
                    brace_pose.get_or_insert(pose(app.world(), charger));
                }
                ChargerPhase::Rush { .. } => saw_rush = true,
                ChargerPhase::Recovery(_) => {
                    recovery_pose.get_or_insert(pose(app.world(), charger));
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_pursuing, "the Charger must pursue before bracing");
        assert!(saw_rush, "the brace must launch into a rush");
        assert_eq!(brace_pose, Some(EnemyPose::Attacking));
        assert_eq!(recovery_pose, Some(EnemyPose::Extra(RECOVERY_CLIP)));
        assert!(matches!(
            phase(app.world(), charger),
            ChargerPhase::Recovery(_)
        ));

        // The stationary player takes exactly one rush hit before the next brace.
        let health_after_hit = app.world().get::<Health>(player).expect("health").current();
        assert_eq!(health_after_hit, initial_health - f64::from(charge.damage));
        advance_until(&mut app, 400, |world| {
            matches!(phase(world, charger), ChargerPhase::Brace(_))
        });
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            health_after_hit,
            "no second hit may land before the next rush launches"
        );
    }

    #[test]
    fn sidestep_after_brace_makes_the_committed_rush_miss() {
        let charge = charge();
        let (mut app, player, charger) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.0));
        advance_until(&mut app, 200, |world| {
            matches!(
                phase(world, charger),
                ChargerPhase::Brace(_) | ChargerPhase::Rush { .. }
            )
        });
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation
            .x = 2.0;
        advance_until(&mut app, 300, |world| {
            matches!(phase(world, charger), ChargerPhase::Recovery(_))
        });
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            500.0,
            "sidestepping the locked rush must avoid all damage"
        );
        let ChargerPhase::Recovery(remaining) = phase(app.world(), charger) else {
            panic!("expected recovery after the missed rush");
        };
        assert!(
            remaining <= charge.recovery,
            "a missed rush ends in ordinary recovery, got {remaining}"
        );
        let rushed_z = app
            .world()
            .get::<Transform>(charger)
            .expect("charger transform")
            .translation
            .z;
        assert!(
            rushed_z > 3.0,
            "the missed rush must commit past the player's old position, got {rushed_z}"
        );
    }

    #[test]
    fn rush_stops_at_thin_cover_with_a_longer_wall_recovery() {
        let charge = charge();
        let (mut app, player, charger) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.0));
        advance_until(&mut app, 200, |world| {
            matches!(phase(world, charger), ChargerPhase::Brace(_))
        });
        // Thin cover dropped into the committed lane after the brace locks.
        let wall_z = 1.6;
        let wall_thickness_m = 0.12;
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(6.0, 2.0, wall_thickness_m),
            Transform::from_xyz(0.0, 1.0, wall_z),
        ));
        let mut furthest_z = f32::NEG_INFINITY;
        for _ in 0..300 {
            app.update();
            let z = app
                .world()
                .get::<Transform>(charger)
                .expect("charger transform")
                .translation
                .z;
            furthest_z = furthest_z.max(z);
            if matches!(phase(app.world(), charger), ChargerPhase::Recovery(_)) {
                break;
            }
        }
        assert!(
            matches!(phase(app.world(), charger), ChargerPhase::Recovery(_)),
            "the rush must end against the cover"
        );
        let front_face_z = wall_z - wall_thickness_m / 2.0;
        assert!(
            furthest_z + COLLIDER_SIZE.z / 2.0 <= front_face_z + 0.05,
            "the rush must stop at the thin cover instead of tunnelling through it, got {furthest_z}"
        );
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            500.0,
            "the player behind thin cover must stay unharmed"
        );
        let ChargerPhase::Recovery(remaining) = phase(app.world(), charger) else {
            panic!("expected wall recovery");
        };
        assert!(
            remaining > charge.recovery,
            "a wall impact must leave a longer opening than ordinary recovery, got {remaining} vs {}",
            charge.recovery
        );
        assert!(
            remaining <= charge.wall_recovery,
            "wall recovery must not exceed its tuning, got {remaining}"
        );
    }

    #[test]
    fn rush_stopped_by_another_actor_ends_in_ordinary_recovery() {
        let charge = charge();
        let (mut app, player, charger) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.0));
        // Kinematic ally body parked in the lane; it never pursues on its own.
        app.world_mut().spawn((
            enemy::Enemy,
            RigidBody::Kinematic,
            Collider::cuboid(1.0, 1.0, 0.5),
            Transform::from_xyz(0.0, 0.5, 1.6),
        ));
        advance_until(&mut app, 300, |world| {
            matches!(phase(world, charger), ChargerPhase::Recovery(_))
        });
        let ChargerPhase::Recovery(remaining) = phase(app.world(), charger) else {
            panic!("expected recovery after the rush stops at the ally");
        };
        assert!(
            remaining <= charge.recovery,
            "an actor blocking the lane must not earn the long wall recovery, got {remaining}"
        );
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            500.0,
            "the rush stopped at the ally must not reach the player behind it"
        );
    }

    #[test]
    fn killing_the_charger_mid_brace_prevents_any_rush_hit() {
        let (mut app, player, charger) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.0));
        advance_until(&mut app, 200, |world| {
            matches!(phase(world, charger), ChargerPhase::Brace(_))
        });
        app.world_mut().write_message(Hit {
            source: player,
            target: charger,
            damage: u16::MAX,
            contact: None,
        });
        advance_until(&mut app, 100, |world| world.get::<Dead>(charger).is_some());
        for _ in 0..200 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            500.0,
            "an interrupted brace must never launch a late hit"
        );
    }
}
