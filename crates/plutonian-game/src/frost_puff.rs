use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit, Dead},
    content::{EnemyDefinition, FrostPuffConfig, enemy_body},
    enemy::{self, EnemyPose, GroundMovement, HOME_ARRIVAL_RADIUS, PursuitCrowd},
    loading::EnemyVisuals,
    navigation::AgentSize,
    player::{Pace, Player},
    simulation_level::ActorRelevance,
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::prelude::*;

pub use plutonian_asset_contracts::enemy::frost_puff::{MODEL, STARTLE_CLIP, STARTLE_DURATION_S};

/// Model origin sits directly at the Frost Puff's feet (`Y = 0.00 m`).
pub const GROUND_OFFSET: f32 = 0.0;

const COLLIDER_RADIUS_M: f32 = 0.24;
const COLLIDER_LENGTH_M: f32 = 0.14;
/// Bottom of the capsule sits `0.01 m` above the floor (`0.32 - (0.14 / 2 + 0.24)`),
/// matching other ground creatures so `move_and_slide` never snags on flat terrain.
const COLLIDER_CENTER_Y_M: f32 = 0.32;
/// Raises the sight ray origin from `SIGHT_ORIGIN_HEIGHT` (`0.15 m`) to the Frost Puff's
/// eye height (`~0.45 m`) so gentle ridge slopes do not block line of sight.
const SIGHT_ELEVATION_M: f32 = 0.30;
const TURN_SPEED: f32 = 12.0;
const FLEE_PROBE_STEP_M: f32 = 1.6;
const GROUP_STARTLE_STAGGER_S: f32 = 0.12;
const FLEE_AVOIDANCE_DEGREES: [f32; 9] =
    [0.0, 35.0, -35.0, 70.0, -70.0, 105.0, -105.0, 140.0, -140.0];

/// Marker for non-hostile, huntable Frost Puff wildlife.
#[derive(Component)]
pub struct FrostPuff;

/// Flight, startle, and return state for one Frost Puff.
#[derive(Component)]
#[require(ActorRelevance)]
pub struct FrostPuffBehavior {
    pub phase: FrostPuffPhase,
    home: Transform,
    config: FrostPuffConfig,
}

impl FrostPuffBehavior {
    pub(crate) fn set_home(&mut self, translation: Vec3) {
        self.home.translation = translation;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.phase != FrostPuffPhase::Idle
    }

    pub(crate) fn alert_range(&self) -> f32 {
        self.config.sprint_alert_m
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrostPuffPhase {
    Idle,
    /// Brief startled pop-up beat before bolting.
    Startle(f32),
    /// Bounding away from the player, or peeking back once outside safe range.
    Fleeing {
        safe_for: f32,
    },
    /// Hopping calmly home along the navigation mesh.
    Returning,
}

pub(crate) struct FrostPuffPlugin;

impl Plugin for FrostPuffPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            spook_on_hit
                .in_set(CombatSystems::React)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            plan_frost_puffs
                .before(enemy::follow_return_paths)
                .after(enemy::snapshot_crowd)
                .run_if(in_state(GameState::Playing))
                .run_if(enemy::no_dialogue),
        )
        .add_systems(
            Update,
            pose_frost_puffs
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
    area: AreaId,
    class: enemy::EncounterClass,
) -> Entity {
    let config = definition.frost_puff_config();
    let entity = enemy::spawn_enemy(
        commands,
        FrostPuff,
        visuals.get(&MODEL),
        home,
        area,
        class,
        enemy_body(definition),
        (
            FrostPuffBehavior {
                phase: FrostPuffPhase::Idle,
                home,
                config,
            },
            GroundMovement::new(config.flee_speed_mps, GROUND_OFFSET).with_turn_speed(TURN_SPEED),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            collider(),
        ),
    );
    commands
        .entity(entity)
        .insert(enemy::ReturnPath::new(AgentSize::Humanoid, area));
    entity
}

fn collider() -> Collider {
    Collider::compound(vec![(
        Vec3::new(0.0, COLLIDER_CENTER_Y_M, 0.0),
        Quat::IDENTITY,
        Collider::capsule(COLLIDER_RADIUS_M, COLLIDER_LENGTH_M),
    )])
}

/// Immediately bolt when struck (for example by a ranged shot or Power)
/// without waiting through the startle beat.
fn spook_on_hit(
    mut hits: MessageReader<ConfirmedHit>,
    mut puffs: Query<&mut FrostPuffBehavior, (With<FrostPuff>, Without<Dead>)>,
) {
    for hit in hits.read() {
        if let Ok(mut behavior) = puffs.get_mut(hit.target) {
            behavior.phase = FrostPuffPhase::Fleeing { safe_for: 0.0 };
        }
    }
}

fn alert_radius_for_pace(config: FrostPuffConfig, pace: Pace) -> f32 {
    match pace {
        Pace::Walk => config.walk_alert_m,
        Pace::Run => (config.walk_alert_m + config.sprint_alert_m) * 0.5,
        Pace::Sprint => config.sprint_alert_m,
    }
}

fn choose_flee_destination(
    spatial: &SpatialQuery,
    terrain: &SpatialQueryFilter,
    motion: &GroundMovement,
    position: Vec3,
    away_dir: Vec3,
) -> Option<Vec3> {
    let base = away_dir.with_y(0.0).try_normalize().unwrap_or(Vec3::Z);
    for angle in FLEE_AVOIDANCE_DEGREES {
        let dir = Quat::from_rotation_y(angle.to_radians()) * base;
        let candidate = position + dir * FLEE_PROBE_STEP_M;
        if motion.can_pass(spatial, terrain, position, candidate) {
            return Some(candidate);
        }
    }
    None
}

fn plan_frost_puffs(
    time: Res<Time<Fixed>>,
    crowd: Res<PursuitCrowd>,
    spatial: SpatialQuery,
    player: Query<(&Player, &Transform), Without<Dead>>,
    mut puffs: Query<
        (
            Entity,
            &Transform,
            &mut FrostPuffBehavior,
            &mut GroundMovement,
        ),
        (With<FrostPuff>, Without<Player>, Without<Dead>),
    >,
) {
    let delta = time.delta_secs();
    let target = player.single().ok();
    let mut spooked_positions = Vec::new();

    for (_, transform, behavior, _) in &puffs {
        if matches!(
            behavior.phase,
            FrostPuffPhase::Startle(_) | FrostPuffPhase::Fleeing { .. }
        ) {
            spooked_positions.push(transform.translation);
        }
    }

    for (_, transform, mut behavior, mut motion) in &mut puffs {
        motion.destination = None;
        motion.face_target = None;
        motion.homeward = None;

        let position = transform.translation;
        let config = behavior.config;

        let Some((player_state, player_transform)) = target else {
            return_home_or_idle(&mut behavior, &mut motion, position);
            continue;
        };

        let player_pos = player_transform.translation;
        let alert_radius = alert_radius_for_pace(config, player_state.pace);
        let sighting = enemy::sight_target(
            &spatial,
            &crowd.sight,
            position + Vec3::Y * SIGHT_ELEVATION_M,
            Some(player_pos),
            behavior.home.translation,
            alert_radius,
            f32::INFINITY,
        );
        let distance_xz = position.xz().distance(player_pos.xz());

        match behavior.phase {
            FrostPuffPhase::Idle => {
                if sighting.has_sight {
                    behavior.phase = FrostPuffPhase::Startle(STARTLE_DURATION_S);
                    motion.face_target = Some(player_pos);
                    spooked_positions.push(position);
                } else if spooked_positions
                    .iter()
                    .any(|&other| other.xz().distance(position.xz()) <= config.group_alert_m)
                {
                    behavior.phase =
                        FrostPuffPhase::Startle(STARTLE_DURATION_S + GROUP_STARTLE_STAGGER_S);
                    motion.face_target = Some(player_pos);
                }
            }
            FrostPuffPhase::Startle(remaining) => {
                if remaining <= delta {
                    behavior.phase = FrostPuffPhase::Fleeing { safe_for: 0.0 };
                    step_fleeing(
                        &spatial,
                        &crowd.sight,
                        position,
                        player_pos,
                        distance_xz,
                        delta,
                        &mut behavior,
                        &mut motion,
                    );
                } else {
                    behavior.phase = FrostPuffPhase::Startle(remaining - delta);
                    motion.face_target = Some(player_pos);
                }
            }
            FrostPuffPhase::Fleeing { .. } => {
                step_fleeing(
                    &spatial,
                    &crowd.sight,
                    position,
                    player_pos,
                    distance_xz,
                    delta,
                    &mut behavior,
                    &mut motion,
                );
            }
            FrostPuffPhase::Returning => {
                if sighting.has_sight {
                    behavior.phase = FrostPuffPhase::Fleeing { safe_for: 0.0 };
                    step_fleeing(
                        &spatial,
                        &crowd.sight,
                        position,
                        player_pos,
                        distance_xz,
                        delta,
                        &mut behavior,
                        &mut motion,
                    );
                } else {
                    return_home_or_idle(&mut behavior, &mut motion, position);
                }
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "fleeing step needs spatial sight context, positions, delta, behavior, and motion"
)]
fn step_fleeing(
    spatial: &SpatialQuery,
    terrain: &SpatialQueryFilter,
    position: Vec3,
    player_pos: Vec3,
    distance_xz: f32,
    delta: f32,
    behavior: &mut FrostPuffBehavior,
    motion: &mut GroundMovement,
) {
    let config = behavior.config;
    if distance_xz < config.safe_distance_m {
        behavior.phase = FrostPuffPhase::Fleeing { safe_for: 0.0 };
        motion.speed = config.flee_speed_mps;
        if let Some(dest) =
            choose_flee_destination(spatial, terrain, motion, position, position - player_pos)
        {
            motion.destination = Some(dest);
        } else {
            // Cornered against rock or cliff: turn to face the player instead of vibrating.
            motion.face_target = Some(player_pos);
        }
        return;
    }

    let safe_for = match behavior.phase {
        FrostPuffPhase::Fleeing { safe_for } => safe_for + delta,
        _ => delta,
    };
    if safe_for >= config.safe_seconds {
        return_home_or_idle(behavior, motion, position);
    } else {
        behavior.phase = FrostPuffPhase::Fleeing { safe_for };
        // Peek back curiously toward the player from a safe distance before heading home.
        motion.face_target = Some(player_pos);
    }
}

fn return_home_or_idle(
    behavior: &mut FrostPuffBehavior,
    motion: &mut GroundMovement,
    position: Vec3,
) {
    let home = behavior.home.translation;
    if position.xz().distance(home.xz()) <= HOME_ARRIVAL_RADIUS {
        behavior.phase = FrostPuffPhase::Idle;
    } else {
        behavior.phase = FrostPuffPhase::Returning;
        motion.speed = behavior.config.return_speed_mps;
        motion.homeward = Some(home);
    }
}

fn pose_frost_puffs(
    mut puffs: Query<(&FrostPuffBehavior, &GroundMovement, &mut EnemyPose), Without<Dead>>,
) {
    for (behavior, motion, mut pose) in &mut puffs {
        let next = match behavior.phase {
            FrostPuffPhase::Startle(_) => EnemyPose::Extra(STARTLE_CLIP),
            _ if motion.moving => EnemyPose::Moving,
            _ => EnemyPose::Idle,
        };
        pose.set_if_neq(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Hit,
        content::{EnemyArchetype, ItemKind, test_enemies},
        enemy::{EncounterClass, tests::test_app as base_test_app},
        interaction::CorpseLoot,
        loading::EnemyVisuals,
        player::PLAYER_GROUND_OFFSET,
    };

    fn test_app() -> App {
        let mut app = base_test_app();
        // Wide flat walkable ice floor covering the test arena.
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(120.0, 1.0, 120.0),
            Transform::from_xyz(0.0, -0.5, 0.0),
        ));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app
    }

    fn fixed_steps(app: &mut App, steps: usize) {
        for _ in 0..steps {
            app.update();
        }
    }

    fn spawn_puff(app: &mut App, pos: Vec3) -> Entity {
        let enemies = test_enemies();
        let definition = enemies
            .get(EnemyArchetype::FrostPuff.id())
            .expect("frost_puff must exist in catalog");
        let visuals = EnemyVisuals::test_stub(&MODEL);
        let mut commands = app.world_mut().commands();
        let entity = spawn(
            &mut commands,
            &visuals,
            definition,
            Transform::from_translation(pos),
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
        );
        app.world_mut().flush();
        entity
    }

    fn spawn_player(app: &mut App, pos: Vec3, pace: Pace) -> Entity {
        let mut player = Player::default();
        player.pace = pace;
        app.world_mut()
            .spawn((
                player,
                Transform::from_translation(pos + Vec3::Y * PLAYER_GROUND_OFFSET),
            ))
            .id()
    }

    #[test]
    fn pace_controls_alert_distance_before_startle_and_flee() {
        let mut app = test_app();
        let puff = spawn_puff(&mut app, Vec3::new(0.0, 0.0, 0.0));
        // 9 m away: beyond walk_alert_m (6.5 m) but inside sprint_alert_m (12.5 m).
        let player = spawn_player(&mut app, Vec3::new(0.0, 0.0, 9.0), Pace::Walk);

        fixed_steps(&mut app, 5);
        assert_eq!(
            app.world()
                .get::<FrostPuffBehavior>(puff)
                .expect("puff behavior")
                .phase,
            FrostPuffPhase::Idle,
            "walking 9 m away should not spook a Frost Puff"
        );

        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .pace = Pace::Sprint;
        fixed_steps(&mut app, 2);
        assert!(
            matches!(
                app.world()
                    .get::<FrostPuffBehavior>(puff)
                    .expect("puff behavior")
                    .phase,
                FrostPuffPhase::Startle(_)
            ),
            "sprinting within sprint_alert_m should trigger Startle"
        );
        assert_eq!(
            *app.world().get::<EnemyPose>(puff).expect("puff pose"),
            EnemyPose::Extra(STARTLE_CLIP),
            "startle phase should play FrostPuffStartle"
        );

        // Advance past the 0.40 s startle beat into fleeing hops.
        fixed_steps(&mut app, 45);
        let behavior = app
            .world()
            .get::<FrostPuffBehavior>(puff)
            .expect("puff behavior");
        assert!(
            matches!(behavior.phase, FrostPuffPhase::Fleeing { .. }),
            "after Startle finishes the Frost Puff should be Fleeing, got {:?}",
            behavior.phase
        );
        let pos = app
            .world()
            .get::<Transform>(puff)
            .expect("puff transform")
            .translation;
        assert!(
            pos.z < -1.0,
            "Frost Puff should hop away from a player at +Z, ended at {pos:?}"
        );
    }

    #[test]
    fn startled_puff_alerts_nearby_packmate() {
        let mut app = test_app();
        let lead = spawn_puff(&mut app, Vec3::new(0.0, 0.0, 0.0));
        // Packmate is 4 m behind lead (10 m from walking player, outside walk_alert_m).
        let buddy = spawn_puff(&mut app, Vec3::new(0.0, 0.0, -4.0));
        spawn_player(&mut app, Vec3::new(0.0, 0.0, 5.5), Pace::Walk);

        fixed_steps(&mut app, 3);
        assert!(matches!(
            app.world()
                .get::<FrostPuffBehavior>(lead)
                .expect("lead behavior")
                .phase,
            FrostPuffPhase::Startle(_)
        ));
        assert!(
            matches!(
                app.world()
                    .get::<FrostPuffBehavior>(buddy)
                    .expect("buddy behavior")
                    .phase,
                FrostPuffPhase::Startle(_)
            ),
            "a packmate within group_alert_m should also startle when its neighbor spooks"
        );
    }

    #[test]
    fn frost_puff_returns_home_once_safe_and_has_rare_eye_drop_with_no_xp() {
        let mut app = test_app();
        let home = Vec3::new(0.0, 0.0, 0.0);
        let puff = spawn_puff(&mut app, home);
        let player = spawn_player(&mut app, Vec3::new(0.0, 0.0, 5.0), Pace::Sprint);

        // Startle and flee until well away from home.
        fixed_steps(&mut app, 80);
        let fled_z = app
            .world()
            .get::<Transform>(puff)
            .expect("puff transform")
            .translation
            .z;
        assert!(
            fled_z < -4.0,
            "expected puff to flee past z=-4, got {fled_z}"
        );

        // Move the player far away so the puff feels safe and hops home.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .translation = Vec3::new(0.0, PLAYER_GROUND_OFFSET, 45.0);
        fixed_steps(&mut app, 360);
        let phase = app
            .world()
            .get::<FrostPuffBehavior>(puff)
            .expect("puff behavior")
            .phase;
        let final_pos = app
            .world()
            .get::<Transform>(puff)
            .expect("puff transform")
            .translation;
        assert_eq!(
            phase,
            FrostPuffPhase::Idle,
            "puff should settle back to Idle at home, pos={final_pos:?}"
        );
        assert!(
            final_pos.xz().distance(home.xz()) < 0.5,
            "puff should return near home, ended at {final_pos:?}"
        );

        // Shipped Frost Puff grants 0 XP and only a rare 1-in-50 Frost Puff Eye drop.
        let definition = test_enemies()
            .get(EnemyArchetype::FrostPuff.id())
            .expect("frost puff definition");
        assert_eq!(definition.xp(), 0);
        let table = definition.loot_table();
        assert_eq!(table.len(), 1);
        let rare_hit = crate::enemy::roll_loot_table(table, || 0.01);
        assert_eq!(rare_hit.stacks.len(), 1);
        assert_eq!(rare_hit.stacks[0].item, ItemKind::FrostPuffEye);
        assert_eq!(rare_hit.stacks[0].quantity, 1);
        assert_eq!(rare_hit.scrip, 0);
        let ordinary_miss = crate::enemy::roll_loot_table(table, || 0.50);
        assert!(ordinary_miss.stacks.is_empty());
        assert_eq!(ordinary_miss.scrip, 0);

        // Hunting it with a lethal hit kills it and never drops anything other than an eye.
        app.world_mut().write_message(Hit {
            source: player,
            target: puff,
            damage: 50,
            contact: None,
        });
        app.update();
        assert!(app.world().get::<Dead>(puff).is_some());
        let loot = app.world().get::<CorpseLoot>(puff).expect("corpse loot");
        assert!(
            loot.stacks.is_empty()
                || (loot.stacks.len() == 1
                    && loot.stacks[0].item == ItemKind::FrostPuffEye
                    && loot.stacks[0].quantity == 1),
            "hunted Frost Puff should drop only a rare frost_puff_eye or nothing, got {:?}",
            loot.stacks
        );
    }
}
