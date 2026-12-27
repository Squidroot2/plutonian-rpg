use crate::{
    GameState,
    combat::{CombatSystems, Dead},
    content::EnemyDefinition,
    enemy::{
        self, DESTINATION_EPSILON_SQUARED, EnemyClip, EnemyModel, EnemyPose, GroundMovement,
        HOME_ARRIVAL_RADIUS, LEASH, PursuitCrowd, SIGHT_ORIGIN_HEIGHT, clear_path, no_dialogue,
        ranged::{Spit, SpitSource, SpitVisuals, spawn_spit},
    },
    loading::EnemyVisuals,
    navigation::{AgentSize, PathQueue},
    player::Player,
    terrain::ground_heading,
    world::Area,
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Fan Spitter roach model and runtime animation contract for #670 and #673:
/// - **Root & grounding (Bevy Y-up, `+Z` forward):** model origin `(0, 0, 0)` sits
///   [`GROUND_OFFSET`] (`0.32 m`, matching the ordinary Relay roach) above the walkable floor,
///   where all six claw tips rest solidly at `Y = -0.32 m` across idle, windup, spit, recovery,
///   and stance frames.
/// - **Visual envelope:** `~1.70 m` neutral leg span (`±0.85 m` X, widening to `±0.93 m` while
///   planted for spit), `~1.57 m` fore-aft length (`-0.84..+0.73 m` Z). While scuttling, the
///   pleated russet frill stays folded flat along the back (`~0.58 m` crest height off the floor);
///   at full windup, the semicircular russet-and-yellow-green fan rises to `Y = +0.93 m`
///   (`~1.25 m` above the floor) with no separate throat sac.
/// - **Collider:** compound cuboid sized [`COLLIDER_SIZE`] (`1.00 × 1.10 × 1.25 m`, X/Y/Z)
///   extending upward from the floor at `Y = COLLIDER_SIZE.y / 2.0 - GROUND_OFFSET + 0.01`,
///   matching the ordinary roach footprint reserved at `SPITTER_ANCHOR_LOCAL` in `inn_cellar.rs`.
/// - **Luminous frill material:** the glowing yellow-green fluid core, suspended bubbles, and
///   mouth spit droplet share the `"Spitter frill glow"` material asset.
/// - **Clips (authored at 60 fps; projectile spawn and repositioning owned by gameplay):**
///   - `SpitterIdle` (`2.000 s`): seamless breathing loop with the frill folded sleekly back and
///     dimmed, and all six feet planted.
///   - `SpitterCrawl` (`0.600 s`): seamless nimble tripod scuttle matching the Relay roach cadence
///     with the frill kept folded back and dim.
///   - `SpitterSpit` (`0.900 s`): one-shot planted windup and mouth spit:
///     - `0.000–0.800 s`: feet plant firmly, chest rises slightly, and the seven-rib frill unfolds
///       into a broad glowing yellow-green fan as a spit droplet swells at the mouth.
///     - `0.800 s` ([`SPIT_RELEASE_SECONDS`]): projectile release from the mouth at full fan
///       extension; local Bevy muzzle offset sits at [`SPIT_MUZZLE_OFFSET`] (`(0.0, 0.01, 0.71)`),
///       authored as the catalog spit muzzle.
///     - `0.800–0.900 s`: forward spitting follow-through ending in the exact `SpitterRecovery`
///       frame 0 pose.
///   - `SpitterRecovery` (`0.900 s`, [`RECOVERY_CLIP`]): starts from the full-fan post-spit pose,
///     rapidly dims the luminous fluid core (`0.000–0.310 s`), folds the frill completely back
///     over the carapace (`0.130–0.740 s`), and relaxes the legs into `SpitterIdle` /
///     `SpitterCrawl` frame 0 before moving again.
///   - `SpitterDeath` (`0.800 s`): roach-family belly-up roll with the frill dimmed and pleated
///     beneath the overturned shell and all six legs curled upward; final resting shell sits at
///     `Y = -0.33 m` (within `1 cm` of `-GROUND_OFFSET`).
pub const MODEL: EnemyModel = EnemyModel {
    path: "models/spitter_roach.glb",
    clips: [
        EnemyClip::new("SpitterIdle", 2.0),
        EnemyClip::new("SpitterSpit", 0.9),
        EnemyClip::new("SpitterDeath", 0.8),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("SpitterCrawl", 0.6)),
    extra_clips: &[EnemyClip::new(RECOVERY_CLIP, RECOVERY_DURATION_S)],
};

pub const RECOVERY_CLIP: &str = "SpitterRecovery";
pub(crate) const RECOVERY_DURATION_S: f32 = 0.9;

pub const GROUND_OFFSET: f32 = 0.32;

/// Authored release point inside the `SpitterSpit` clip (projectile spawns at `0.800 s`).
/// The catalog windup is validated against this release point so the shot
/// leaves the mouth at full fan extension.
pub(crate) const SPIT_RELEASE_SECONDS: f32 = 0.8;

/// Authored mouth release offset in the `SpitterSpit` clip. The catalog spit
/// muzzle is validated against it so the projectile spawns at the mouth.
pub(crate) const SPIT_MUZZLE_OFFSET: Vec3 = Vec3::new(0.0, 0.01, 0.71);

pub(crate) const COLLIDER_SIZE: Vec3 = Vec3::new(1.00, 1.10, 1.25);

/// Half-width of the firing band around the preferred firing distance: the
/// Spitter plants and fires only while the player is inside it, repositioning
/// toward the preferred distance from either side. The shared mover stops
/// within its own epsilon of the firing point, so a strict preferred-range
/// check could leave the roach hovering a fraction outside the band forever.
const FIRING_ARRIVAL_TOLERANCE_M: f32 = 0.25;

/// Configuration for a mobile Spitter roach.
///
/// Distances are in meters, durations in seconds, and speeds in meters per
/// second. `preferred_range` is the horizontal distance from the player at
/// which the Spitter plants and begins its windup; between volleys it
/// repositions toward that firing distance. `spit.sight` is the widest
/// distance at which it can see the player well enough to engage at all.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpitterConfig {
    /// Ground repositioning speed between volleys.
    #[serde(rename = "speed_mps")]
    pub(crate) speed: f32,
    /// Horizontal firing distance the Spitter repositions to.
    #[serde(rename = "preferred_range_m")]
    pub(crate) preferred_range: f32,
    /// Projectile, windup, and recovery tuning shared with the Hushcap spit.
    pub spit: Spit,
}

impl SpitterConfig {
    pub(crate) fn is_valid(self) -> bool {
        crate::content::positive(self.speed)
            && crate::content::positive(self.preferred_range)
            && self.preferred_range <= self.spit.sight_m
            && self.spit.windup_seconds == SPIT_RELEASE_SECONDS
            && self.spit.muzzle == SPIT_MUZZLE_OFFSET
            && self.spit.is_valid()
    }
}

#[derive(Component)]
pub struct SpitterRoach;

/// Repositioning and firing state for one Spitter roach.
///
/// The Spitter scuttles toward a firing position at `preferred_range` from a
/// visible player — backing away when the player crowds inside that distance,
/// unless cornered with no room to back away, in which case it fires from
/// where it stands — then plants with its frill fanned and its aim locked for
/// the catalog windup. The locked shot releases at the end of the windup and
/// the roach stays planted through recovery before repositioning again.
/// Losing sight of the player or leaving the engagement leash returns it
/// home; it must arrive home before it can reacquire, like ordinary ground
/// pursuit. A dead player cancels a windup instead of firing at a corpse.
#[derive(Component)]
pub struct SpitterPursuit {
    pub phase: SpitterPhase,
    home: Transform,
    area: Area,
    config: SpitterConfig,
    last_seen: Option<Vec3>,
}

impl SpitterPursuit {
    pub(crate) fn set_home(&mut self, translation: Vec3) {
        self.home.translation = translation;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpitterPhase {
    Waiting,
    Repositioning,
    Searching {
        last_seen: Vec3,
        remaining: f32,
    },
    /// Planted telegraph; `aim` stays locked for the whole windup.
    Windup {
        remaining: f32,
        aim: Dir3,
    },
    /// Planted opening after release; `remaining` counts down to repositioning.
    Recovery(f32),
    Returning,
}

pub(crate) struct SpitterPlugin;

impl Plugin for SpitterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            plan_spitter_actions
                .before(enemy::follow_return_paths)
                .after(enemy::snapshot_crowd)
                .run_if(in_state(GameState::Playing))
                .run_if(no_dialogue),
        )
        .add_systems(
            Update,
            pose_spitters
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
    let config = definition.spitter_config();
    let entity = enemy::spawn_enemy(
        commands,
        SpitterRoach,
        visuals.get(&MODEL),
        home,
        area,
        class,
        definition.body(),
        (
            SpitterPursuit {
                phase: SpitterPhase::Waiting,
                home,
                area,
                config,
                last_seen: None,
            },
            SpitSource,
            GroundMovement::new(config.speed, GROUND_OFFSET),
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
    // Extend the collider upward from the floor at the Spitter's model height.
    Collider::compound(vec![(
        Vec3::new(0.0, COLLIDER_SIZE.y / 2.0 - GROUND_OFFSET + 0.01, 0.0),
        Quat::IDENTITY,
        Collider::cuboid(COLLIDER_SIZE.x, COLLIDER_SIZE.y, COLLIDER_SIZE.z),
    )])
}

fn head_home(pursuit: &mut SpitterPursuit, motion: &mut GroundMovement, position: Vec3) {
    pursuit.last_seen = None;
    if position.xz().distance(pursuit.home.translation.xz()) < HOME_ARRIVAL_RADIUS {
        pursuit.phase = SpitterPhase::Waiting;
        pursuit.home.translation.y = position.y;
    } else {
        pursuit.phase = SpitterPhase::Returning;
        motion.homeward = Some(pursuit.home.translation);
    }
}

/// The firing position `preferred_range` from the target on the Spitter's side.
fn firing_point(position: Vec3, target: Vec3, preferred_range: f32) -> Vec3 {
    let away = (position - target).with_y(0.0);
    let direction = if away.length_squared() >= DESTINATION_EPSILON_SQUARED {
        away.normalize()
    } else {
        Vec3::NEG_Z
    };
    Vec3::new(target.x, position.y, target.z) + direction * preferred_range
}

/// The locked heading and aim for a shot fired from `transform` now, when the
/// target is inside the firing band around the preferred firing distance
/// with a clear muzzle path. A target closer than the band only counts when
/// `allow_closer_than_preferred` holds — the Spitter is cornered and cannot
/// back away to regain its distance.
fn firing_solution(
    spatial: &SpatialQuery,
    source: Entity,
    target_entity: Entity,
    transform: &Transform,
    target: Vec3,
    config: SpitterConfig,
    allow_closer_than_preferred: bool,
) -> Option<(Quat, Dir3)> {
    let toward = target - transform.translation;
    let distance = toward.with_y(0.0).length();
    if distance > config.preferred_range + FIRING_ARRIVAL_TOLERANCE_M {
        return None;
    }
    if distance < config.preferred_range - FIRING_ARRIVAL_TOLERANCE_M
        && !allow_closer_than_preferred
    {
        return None;
    }
    let heading = ground_heading(toward);
    let muzzle = transform.translation + heading * config.spit.muzzle;
    let aim = Dir3::new(target - muzzle).ok()?;
    let filter = SpatialQueryFilter::from_excluded_entities([source, target_entity]);
    clear_path(spatial, &filter, muzzle, target).then_some((heading, aim))
}

fn plan_spitter_actions(
    crowd: Res<PursuitCrowd>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<crate::world::WorldLayout>>,
    visuals: Res<SpitVisuals>,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut spitters: Query<
        (
            Entity,
            &mut SpitterPursuit,
            &mut Transform,
            &mut GroundMovement,
            Option<&mut enemy::ReturnPath>,
        ),
        (With<SpitterRoach>, Without<Player>, Without<Dead>),
    >,
    mut commands: Commands,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let target = player.single().ok();
    let shared_target_ground =
        target.map(|(_, transform)| enemy::target_ground(&crowd, &spatial, transform.translation));
    for (entity, mut pursuit, mut transform, mut motion, mut path) in &mut spitters {
        motion.destination = None;
        let position = transform.translation;
        let Some((player_entity, player_transform)) = target else {
            // No living player to engage: cancel any windup and head home.
            match pursuit.phase {
                SpitterPhase::Recovery(remaining) => match enemy::step_recovery(remaining, delta) {
                    enemy::AttackStep::Finished => {
                        pursuit.phase = SpitterPhase::Waiting;
                        head_home(&mut pursuit, &mut motion, position);
                    }
                    enemy::AttackStep::Recovery(next) => {
                        pursuit.phase = SpitterPhase::Recovery(next);
                    }
                    _ => {}
                },
                SpitterPhase::Windup { .. } => {
                    pursuit.phase = SpitterPhase::Waiting;
                    head_home(&mut pursuit, &mut motion, position);
                }
                _ => head_home(&mut pursuit, &mut motion, position),
            }
            continue;
        };
        let config = pursuit.config;
        match pursuit.phase {
            SpitterPhase::Windup { remaining, aim } => {
                if remaining <= delta {
                    spawn_spit(
                        &mut commands,
                        &visuals,
                        entity,
                        pursuit.area,
                        &transform,
                        aim,
                        config.spit,
                    );
                    pursuit.phase = SpitterPhase::Recovery(config.spit.recovery_seconds);
                } else {
                    pursuit.phase = SpitterPhase::Windup {
                        remaining: remaining - delta,
                        aim,
                    };
                }
                continue;
            }
            SpitterPhase::Recovery(remaining) => match enemy::step_recovery(remaining, delta) {
                enemy::AttackStep::Finished => {
                    pursuit.phase = SpitterPhase::Repositioning;
                }
                enemy::AttackStep::Recovery(next) => {
                    pursuit.phase = SpitterPhase::Recovery(next);
                    continue;
                }
                _ => continue,
            },
            _ => {}
        }
        // Reacquisition follows the shared ground-pursuit rules: a visible
        // player near home is engaged; losing sight searches to the last seen
        // position; otherwise the Spitter returns home and must arrive before
        // it can reacquire.
        let target_pos = player_transform.translation;
        let to_target = target_pos - position;
        let has_sight = to_target.length_squared() < config.spit.sight_m * config.spit.sight_m
            && clear_path(
                &spatial,
                &crowd.sight,
                position + Vec3::Y * SIGHT_ORIGIN_HEIGHT,
                target_pos,
            );
        let enemy_within_leash = position.xz().distance(pursuit.home.translation.xz()) < LEASH;
        let target_within_leash = target_pos.xz().distance(pursuit.home.translation.xz()) < LEASH;
        let sees_player = enemy_within_leash && target_within_leash && has_sight;
        let near_home = position.xz().distance(pursuit.home.translation.xz()) < HOME_ARRIVAL_RADIUS;
        if sees_player && (pursuit.phase != SpitterPhase::Returning || near_home) {
            pursuit.last_seen = Some(
                shared_target_ground
                    .expect("a living player is present when the Spitter sees them"),
            );
            let point = firing_point(position, target_pos, config.preferred_range);
            // Crowded inside the firing band, the Spitter backs away toward
            // `point` — unless the way back is blocked, leaving it cornered
            // at its current distance.
            let crowded = to_target.with_y(0.0).length()
                < config.preferred_range - FIRING_ARRIVAL_TOLERANCE_M;
            let cornered = crowded && !motion.can_pass(&spatial, &crowd.sight, position, point);
            if let Some((heading, aim)) = firing_solution(
                &spatial,
                entity,
                player_entity,
                &transform,
                target_pos,
                config,
                cornered,
            ) {
                transform.rotation = heading;
                pursuit.phase = SpitterPhase::Windup {
                    remaining: config.spit.windup_seconds,
                    aim,
                };
                continue;
            }
            pursuit.phase = SpitterPhase::Repositioning;
            let waypoint = crowd.passing_waypoint(entity, point, None, |waypoint| {
                motion.can_pass(&spatial, &crowd.sight, position, waypoint)
            });
            motion.destination = Some(waypoint.unwrap_or(point));
            continue;
        }
        search_spitter(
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
fn search_spitter(
    entity: Entity,
    position: Vec3,
    has_sight: bool,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<crate::world::WorldLayout>,
    crowd: &PursuitCrowd,
    spatial: &SpatialQuery,
    pursuit: &mut SpitterPursuit,
    motion: &mut GroundMovement,
    mut path: Option<&mut enemy::ReturnPath>,
) {
    let search_state = if !has_sight {
        match pursuit.phase {
            SpitterPhase::Searching {
                last_seen,
                remaining,
            } => Some((last_seen, remaining)),
            SpitterPhase::Repositioning => pursuit
                .last_seen
                .map(|last_seen| (last_seen, enemy::SEARCH_SECONDS)),
            _ => None,
        }
    } else {
        None
    };
    if let Some((last_seen, remaining)) = search_state
        && let enemy::SearchStep::Continue {
            remaining,
            destination,
        } = enemy::step_search(
            entity,
            position,
            pursuit.home.translation,
            LEASH,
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
        pursuit.phase = SpitterPhase::Searching {
            last_seen,
            remaining,
        };
        motion.destination = Some(destination);
        motion.path_active = true;
        return;
    }
    if matches!(pursuit.phase, SpitterPhase::Searching { .. })
        && let Some(path) = path
    {
        path.clear();
    }
    head_home(pursuit, motion, position);
}

fn pose_spitters(
    mut spitters: Query<
        (&SpitterPursuit, &GroundMovement, &mut EnemyPose),
        (With<SpitterRoach>, Without<Dead>),
    >,
) {
    for (pursuit, motion, mut pose) in &mut spitters {
        pose.set_if_neq(match pursuit.phase {
            SpitterPhase::Windup { .. } => EnemyPose::Attacking,
            // The first recovery beat still plays the spit clip's follow-through;
            // the recovery clip starts at that exact pose.
            SpitterPhase::Recovery(remaining) if remaining > RECOVERY_DURATION_S => {
                EnemyPose::Attacking
            }
            SpitterPhase::Recovery(_) => EnemyPose::Extra(RECOVERY_CLIP),
            _ if motion.moving => EnemyPose::Moving,
            _ => EnemyPose::Idle,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{Dead, Health, Hit},
        content::{EnemyArchetype, test_enemies},
        dialogue::Dialogue,
        enemy::{EnemyPose, tests::test_app},
        player::{PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M},
    };

    fn config() -> SpitterConfig {
        test_enemies()
            .get(EnemyArchetype::SpitterRoach.id())
            .expect("shipped Spitter definition")
            .spitter_config()
    }

    fn spawn_arena(player_pos: Vec3) -> (App, Entity, Entity) {
        let (app, player, spitter, _) = arena(player_pos, None);
        (app, player, spitter)
    }

    fn arena(player_pos: Vec3, cover_z: Option<f32>) -> (App, Entity, Entity, Option<Entity>) {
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
                RigidBody::Static,
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
            ))
            .id();
        let spitter = spawn(
            &mut world.commands(),
            &EnemyVisuals::test_stub(&MODEL),
            test_enemies()
                .get(EnemyArchetype::SpitterRoach.id())
                .expect("shipped Spitter definition"),
            Transform::from_xyz(0.0, GROUND_OFFSET, 0.0),
            Area::Surface,
            enemy::EncounterClass::Disposable,
        );
        let barrier = cover_z.map(|z| {
            world
                .spawn((
                    Transform::from_xyz(0.0, 1.0, z),
                    RigidBody::Static,
                    Collider::cuboid(1.1, 2.0, 0.2),
                ))
                .id()
        });
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }
        (app, player, spitter, barrier)
    }

    fn phase(world: &World, spitter: Entity) -> SpitterPhase {
        world
            .get::<SpitterPursuit>(spitter)
            .expect("spitter pursuit")
            .phase
    }

    fn pose(world: &World, spitter: Entity) -> EnemyPose {
        *world.get::<EnemyPose>(spitter).expect("spitter pose")
    }

    fn health(app: &App, player: Entity) -> f64 {
        app.world()
            .get::<Health>(player)
            .expect("player health")
            .current()
    }

    fn projectile_count(app: &mut App) -> usize {
        let mut shots = app
            .world_mut()
            .query_filtered::<Entity, With<crate::enemy::ranged::SpitProjectile>>();
        shots.iter(app.world()).count()
    }

    fn run_until(
        app: &mut App,
        max_steps: usize,
        mut predicate: impl FnMut(&World) -> bool,
    ) -> bool {
        for _ in 0..max_steps {
            if predicate(app.world()) {
                return true;
            }
            app.update();
        }
        predicate(app.world())
    }

    fn cover(app: &mut App, z: f32) -> Entity {
        app.world_mut()
            .spawn((
                Transform::from_xyz(0.0, 1.0, z),
                RigidBody::Static,
                Collider::cuboid(1.1, 2.0, 0.2),
            ))
            .id()
    }

    #[test]
    fn firing_point_keeps_the_preferred_distance_on_the_spitters_side() {
        assert_eq!(
            firing_point(
                Vec3::new(0.0, GROUND_OFFSET, 0.0),
                Vec3::new(0.0, 0.9, 5.5),
                4.0
            ),
            Vec3::new(0.0, GROUND_OFFSET, 1.5)
        );
        // A Spitter overshooting the player backs away to its firing distance.
        assert_eq!(
            firing_point(
                Vec3::new(0.0, GROUND_OFFSET, 9.0),
                Vec3::new(0.0, 0.9, 5.5),
                4.0
            ),
            Vec3::new(0.0, GROUND_OFFSET, 9.5)
        );
    }

    #[test]
    fn repositioning_windup_release_impact_and_recovery_repeat_between_volleys() {
        let config = config();
        let full_health = 500.0;
        let (mut app, player, spitter) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 5.5));
        let mut saw_repositioning = false;
        let mut windup_position = None;
        let mut windup_pose = None;
        let mut planted_through_windup = true;
        for _ in 0..600 {
            app.update();
            match phase(app.world(), spitter) {
                SpitterPhase::Repositioning => saw_repositioning = true,
                SpitterPhase::Windup { .. } => {
                    let here = app
                        .world()
                        .get::<Transform>(spitter)
                        .expect("spitter transform")
                        .translation;
                    match windup_position {
                        None => {
                            windup_position = Some(here);
                            windup_pose = Some(pose(app.world(), spitter));
                        }
                        Some(start) if here != start => planted_through_windup = false,
                        _ => {}
                    }
                }
                SpitterPhase::Recovery(_) => break,
                _ => {}
            }
        }
        assert!(
            saw_repositioning,
            "the Spitter must reposition before firing"
        );
        assert!(
            planted_through_windup,
            "the Spitter must stay planted to fire"
        );
        assert_eq!(windup_pose, Some(EnemyPose::Attacking));
        let start = windup_position.expect("a windup must begin");
        let player_pos = app
            .world()
            .get::<Transform>(player)
            .expect("player transform")
            .translation;
        assert!(
            (config.preferred_range - FIRING_ARRIVAL_TOLERANCE_M
                ..=config.preferred_range + FIRING_ARRIVAL_TOLERANCE_M)
                .contains(&start.xz().distance(player_pos.xz())),
            "the windup must begin inside the firing band around the preferred distance"
        );
        assert!(
            matches!(phase(app.world(), spitter), SpitterPhase::Recovery(_)),
            "release must enter recovery"
        );

        // The released shot lands exactly once on the stationary player.
        assert!(run_until(&mut app, 300, |world| {
            world
                .get::<Health>(player)
                .expect("player health")
                .current()
                < full_health
        }));
        assert_eq!(
            health(&app, player),
            full_health - f64::from(config.spit.damage)
        );

        // While the Spitter recovers planted, the player backs away; the
        // Spitter must finish its recovery clip, reposition to a new firing
        // distance, and only then begin the next volley.
        let health_after_first = health(&app, player);
        let spitter_pos = app
            .world()
            .get::<Transform>(spitter)
            .expect("spitter transform")
            .translation;
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = spitter_pos + Vec3::new(0.0, PLAYER_GROUND_OFFSET - GROUND_OFFSET, 5.5);
        let mut saw_recovery_pose = false;
        let mut saw_second_repositioning = false;
        let recovery_end = spitter_pos;
        for _ in 0..600 {
            app.update();
            saw_recovery_pose |= pose(app.world(), spitter) == EnemyPose::Extra(RECOVERY_CLIP);
            match phase(app.world(), spitter) {
                SpitterPhase::Repositioning => saw_second_repositioning = true,
                SpitterPhase::Windup { .. } if saw_second_repositioning => break,
                _ => {}
            }
        }
        assert!(saw_recovery_pose, "recovery must play the recovery clip");
        assert!(
            saw_second_repositioning,
            "the Spitter must reposition between volleys"
        );
        let second_windup_pos = app
            .world()
            .get::<Transform>(spitter)
            .expect("spitter transform")
            .translation;
        assert!(
            second_windup_pos.xz().distance_squared(recovery_end.xz()) > 0.25,
            "repositioning must carry the Spitter to its new firing point"
        );
        assert_eq!(
            health(&app, player),
            health_after_first,
            "no second hit may land before the second release"
        );
        assert!(run_until(&mut app, 400, |world| {
            world
                .get::<Health>(player)
                .expect("player health")
                .current()
                < health_after_first
        }));
        assert_eq!(
            health(&app, player),
            health_after_first - f64::from(config.spit.damage)
        );
    }

    #[test]
    fn sidestepping_during_windup_escapes_the_locked_shot() {
        let (mut app, player, spitter) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.5));
        assert!(run_until(&mut app, 300, |world| matches!(
            phase(world, spitter),
            SpitterPhase::Windup { .. }
        )));
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation
            .x = 1.6;
        let mut saw_shot = false;
        let mut saw_recovery = false;
        for _ in 0..400 {
            app.update();
            saw_shot |= projectile_count(&mut app) > 0;
            saw_recovery |= matches!(phase(app.world(), spitter), SpitterPhase::Recovery(_));
            if saw_recovery && projectile_count(&mut app) == 0 {
                break;
            }
        }
        assert!(saw_shot, "the locked windup must still release its shot");
        assert!(saw_recovery, "release must enter recovery");
        assert_eq!(health(&app, player), 500.0);
    }

    #[test]
    fn cover_prevents_aiming_and_intercepts_a_committed_shot() {
        // The cover must exist before the first windup can begin.
        let (mut app, player, spitter, barrier) =
            arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.5), Some(1.75));
        let barrier = barrier.expect("the arena cover");
        let mut saw_windup = false;
        for _ in 0..150 {
            app.update();
            saw_windup |= matches!(phase(app.world(), spitter), SpitterPhase::Windup { .. });
        }
        assert!(!saw_windup, "cover must prevent aiming");
        assert_eq!(health(&app, player), 500.0);

        app.world_mut().despawn(barrier);
        assert!(run_until(&mut app, 300, |world| matches!(
            phase(world, spitter),
            SpitterPhase::Windup { .. }
        )));
        cover(&mut app, 1.75);
        let mut saw_recovery = false;
        for _ in 0..400 {
            app.update();
            saw_recovery |= matches!(phase(app.world(), spitter), SpitterPhase::Recovery(_));
            if saw_recovery && projectile_count(&mut app) == 0 {
                break;
            }
        }
        assert!(
            saw_recovery,
            "the committed shot must still release into recovery"
        );
        assert_eq!(health(&app, player), 500.0);
        assert_eq!(projectile_count(&mut app), 0);
    }

    #[test]
    fn dialogue_pauses_windup_and_flight_and_death_clears_the_shot() {
        let (mut app, player, spitter) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.5));
        assert!(run_until(&mut app, 300, |world| matches!(
            phase(world, spitter),
            SpitterPhase::Windup { .. }
        )));
        let windup = phase(app.world(), spitter);
        let planted = app
            .world()
            .get::<Transform>(spitter)
            .expect("spitter transform")
            .translation;
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Survey log");
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(phase(app.world(), spitter), windup);
        assert_eq!(projectile_count(&mut app), 0);
        app.world_mut().resource_mut::<Dialogue>().clear();
        for _ in 0..300 {
            if projectile_count(&mut app) > 0 {
                break;
            }
            app.update();
        }
        assert!(projectile_count(&mut app) > 0, "the windup must release");
        let mut shots = app
            .world_mut()
            .query_filtered::<(Entity, &Transform), With<crate::enemy::ranged::SpitProjectile>>();
        let (shot_entity, shot_before) = shots
            .iter(app.world())
            .next()
            .map(|(entity, transform)| (entity, *transform))
            .expect("the shot is in flight");
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Survey log");
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(
            *app.world()
                .get::<Transform>(shot_entity)
                .expect("paused shot transform"),
            shot_before
        );
        assert_eq!(health(&app, player), 500.0);
        app.world_mut().resource_mut::<Dialogue>().clear();

        app.world_mut().write_message(Hit {
            source: player,
            target: spitter,
            damage: 100,
            contact: None,
        });
        for _ in 0..5 {
            app.update();
        }
        assert!(app.world().get::<Dead>(spitter).is_some());
        assert_eq!(projectile_count(&mut app), 0);
        assert_eq!(
            app.world()
                .get::<Transform>(spitter)
                .expect("spitter transform")
                .translation,
            planted
        );
    }

    #[test]
    fn crowded_player_makes_the_spitter_back_away_before_firing() {
        let config = config();
        let (mut app, player, spitter) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 2.0));
        let mut saw_repositioning = false;
        let mut wound_up_too_close = false;
        for _ in 0..600 {
            app.update();
            match phase(app.world(), spitter) {
                SpitterPhase::Repositioning => saw_repositioning = true,
                SpitterPhase::Windup { .. } => {
                    let spitter_pos = app
                        .world()
                        .get::<Transform>(spitter)
                        .expect("spitter transform")
                        .translation;
                    let player_pos = app
                        .world()
                        .get::<Transform>(player)
                        .expect("player transform")
                        .translation;
                    wound_up_too_close = spitter_pos.xz().distance(player_pos.xz())
                        < config.preferred_range - FIRING_ARRIVAL_TOLERANCE_M;
                    break;
                }
                _ => {}
            }
        }
        assert!(
            saw_repositioning,
            "crowded inside the band, it must back away"
        );
        assert!(
            !wound_up_too_close,
            "the windup must wait until the preferred distance is regained"
        );
        let spitter_pos = app
            .world()
            .get::<Transform>(spitter)
            .expect("spitter transform")
            .translation;
        assert!(
            spitter_pos.z < -1.0,
            "backing away must carry it toward its new firing point, got {spitter_pos}"
        );
    }

    #[test]
    fn cornered_spitter_fires_from_where_it_stands() {
        let config = config();
        let (mut app, player, spitter) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 2.0));
        // A wall directly behind the Spitter blocks the way back to its
        // firing distance, leaving it cornered at close range.
        cover(&mut app, -0.9);
        assert!(run_until(&mut app, 300, |world| matches!(
            phase(world, spitter),
            SpitterPhase::Windup { .. }
        )));
        let spitter_pos = app
            .world()
            .get::<Transform>(spitter)
            .expect("spitter transform")
            .translation;
        let player_pos = app
            .world()
            .get::<Transform>(player)
            .expect("player transform")
            .translation;
        assert!(
            spitter_pos.xz().distance(player_pos.xz())
                < config.preferred_range - FIRING_ARRIVAL_TOLERANCE_M,
            "cornered, it must fire from inside the band instead of backing away"
        );
        assert!(
            spitter_pos.z > -0.6,
            "the cornered Spitter must not have backed through the wall, got {spitter_pos}"
        );
    }

    #[test]
    fn area_departure_clears_the_shot() {
        let (mut app, _player, _spitter) = spawn_arena(Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.5));
        // Build the real Surface instance so `spawn_spit`'s area ownership
        // attaches the shot to it; a wrong area passed at spawn would attach
        // nothing and fail the ownership assertion below.
        app.world_mut()
            .init_resource::<crate::save::LiveAreaRecords>();
        let instance = crate::world::build_area(
            app.world_mut(),
            Area::Surface,
            crate::save::LiveRestoreMode::Reentry,
        )
        .expect("the Surface instance builds");
        for _ in 0..400 {
            if projectile_count(&mut app) > 0 {
                break;
            }
            app.update();
        }
        assert!(projectile_count(&mut app) > 0, "the Spitter must fire");
        let shot = {
            let mut shots = app
                .world_mut()
                .query_filtered::<Entity, With<crate::enemy::ranged::SpitProjectile>>();
            shots
                .iter(app.world())
                .next()
                .expect("the shot is in flight")
        };
        assert_eq!(
            app.world()
                .get::<crate::world::AreaMember>(shot)
                .map(|member| member.0),
            Some(instance),
            "the shot must be owned by the Spitter's Area instance"
        );
        // Leaving the area tears the instance down, shots included.
        crate::world::remove_area(app.world_mut(), instance);
        assert_eq!(projectile_count(&mut app), 0);
    }
}
