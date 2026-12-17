//! Desktop Spitter encounter: repositioning, locked windup, sidestepped shot.
//!
//! Runs after the worm encounter in the arena scenario. The Spitter spawns in
//! front of the player beyond its preferred firing distance, scuttles closer,
//! plants with its frill spread to lock its aim, and the driver sidesteps the
//! released shot before capturing the recovery pose and retreating so the
//! Spitter returns home.

use super::{SmokeCommands, capture, inventory::walk, spear::SpearSmoke};
use crate::{
    camera::Orbit,
    combat::Health,
    content::{Enemies, EnemyArchetype},
    enemy::{EnemyPose, ranged::SpitProjectile},
    loading::EnemyVisuals,
    player::{DODGE_KEY, Player},
    spitter_roach::{self, RECOVERY_CLIP, SpitterPhase, SpitterPursuit},
    world::Area,
};
use bevy::prelude::*;

/// Spawn inside sight but beyond the preferred firing distance, so the
/// Spitter repositions before its first windup.
const SPAWN_DISTANCE_M: f32 = 5.5;
const CAMERA_YAW_OFFSET_RAD: f32 = 0.35;
/// Capture the windup once the fan is spread but the shot has not released.
const WINDUP_CAPTURE_REMAINING_S: f32 = 0.55;
const DODGE_REMAINING_S: f32 = 0.4;
/// Capture the folded-fan scuttle once the Spitter closes to this distance.
const REPOSITION_CAPTURE_DISTANCE_M: f32 = 4.6;
const RETREAT_DISTANCE_M: f32 = 10.0;
/// Idle time at the end of the encounter for stamina to recover. The chained
/// encounters sprint repeatedly; without a breather the later equipment
/// sprint capture starts exhausted and cannot reach sprint pace.
const RECOVER_SECONDS: f32 = 5.0;
/// Where the Charger retreat leaves the player. The stages after this
/// encounter were tuned from that position; ending the Spitter anywhere
/// else shifts their walk paths enough to clip incidental pickups (a carried
/// large boulder alone exceeds the carry capacity for the sprint capture).
const DOWNSTREAM_START: Vec3 = Vec3::new(11.39, 0.0, -9.74);

#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    Spawn,
    Windup,
    Sidestep,
    Recovery,
    Retreat,
    Recover,
}

#[derive(Resource, Default)]
pub(super) struct Encounter {
    step: Step,
    health_before: f64,
    captured: bool,
    reposition_captured: bool,
    shot_captured: bool,
    dodged: bool,
    retreat_target: Vec3,
    recover_elapsed: f32,
    spawned: Option<Entity>,
}

pub(super) fn spit(
    mut encounter: ResMut<Encounter>,
    mut smoke: ResMut<SpearSmoke>,
    time: Res<Time>,
    (visuals, enemies): (Option<Res<EnemyVisuals>>, Option<Res<Enemies>>),
    player: Query<(&Player, &Transform, &Health)>,
    spitters: Query<(&SpitterPursuit, &Transform, &EnemyPose)>,
    shots: Query<(), With<SpitProjectile>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
) {
    if *smoke != SpearSmoke::SpitterEncounter {
        return;
    }
    let (controller, transform, health) = player.single().expect("spitter smoke requires a player");
    let spitter_view = encounter
        .spawned
        .and_then(|entity| spitters.get(entity).ok());
    match encounter.step {
        Step::Spawn => spawn_spitter(
            &mut encounter,
            &mut commands,
            visuals.as_deref(),
            enemies.as_deref(),
            transform,
            &mut orbit,
            &mut keys,
        ),
        Step::Windup => check_windup(
            &mut encounter,
            spitter_view,
            transform,
            health,
            &mut commands,
        ),
        Step::Sidestep => check_sidestep(
            &mut encounter,
            spitter_view,
            &shots,
            controller,
            &mut keys,
            &mut commands,
        ),
        Step::Recovery => check_recovery(
            &mut encounter,
            spitter_view,
            &shots,
            transform,
            health,
            &mut commands,
        ),
        Step::Retreat => check_retreat(
            &mut encounter,
            spitter_view,
            transform,
            &mut keys,
            &mut orbit,
            &mut commands,
        ),
        Step::Recover => check_recover(
            &mut encounter,
            &mut smoke,
            &time,
            transform,
            &mut keys,
            &mut orbit,
        ),
    }
}

fn spawn_spitter(
    encounter: &mut Encounter,
    commands: &mut SmokeCommands,
    visuals: Option<&EnemyVisuals>,
    enemies: Option<&Enemies>,
    transform: &Transform,
    orbit: &mut Orbit,
    keys: &mut ButtonInput<KeyCode>,
) {
    // The Charger retreat leaves the player near the arena edge, where a
    // forward-based spawn can land off the floor. Return to the worm fight
    // position first, as the worm driver does, so the spawn point is on
    // known ground in any facing.
    let fight_position = Vec3::new(9.5, 0.0, 0.0);
    if transform.translation.xz().distance(fight_position.xz()) > 0.2 {
        // Walk pace, not sprint: repeated sprinting through the chained
        // encounters drains stamina to exhaustion, and the later equipment
        // sprint capture then cannot reach sprint pace.
        let delta = (fight_position - transform.translation).with_y(0.0);
        orbit.yaw = (-delta.x).atan2(-delta.z);
        keys.press(KeyCode::KeyW);
        return;
    }
    let forward = (transform.rotation * Vec3::Z)
        .with_y(0.0)
        .normalize_or_zero();
    let forward = if forward == Vec3::ZERO {
        Vec3::NEG_Z
    } else {
        forward
    };
    let home = transform.translation + forward * SPAWN_DISTANCE_M;
    let home = home.with_y(spitter_roach::GROUND_OFFSET);
    encounter.spawned = Some(spitter_roach::spawn(
        &mut commands.ecs,
        visuals.expect("the loaded smoke arena must provide the spitter visuals"),
        enemies
            .expect("the smoke catalog must load")
            .get(EnemyArchetype::SpitterRoach.id())
            .expect("the shipped Spitter definition must exist"),
        Transform::from_translation(home),
        Area::Surface,
        crate::enemy::EncounterClass::Disposable,
    ));
    let delta = forward * SPAWN_DISTANCE_M;
    orbit.yaw = delta.x.atan2(delta.z) - std::f32::consts::PI + CAMERA_YAW_OFFSET_RAD;
    orbit.pitch = 0.5;
    orbit.distance = 7.0;
    encounter.step = Step::Windup;
}

fn check_windup(
    encounter: &mut Encounter,
    spitter: Option<(&SpitterPursuit, &Transform, &EnemyPose)>,
    transform: &Transform,
    health: &Health,
    commands: &mut SmokeCommands,
) {
    let Some((pursuit, spitter_transform, _)) = spitter else {
        return;
    };
    // Capture once the scuttling Spitter is close enough to read clearly,
    // with its frill still folded.
    if matches!(pursuit.phase, SpitterPhase::Repositioning)
        && !encounter.reposition_captured
        && spitter_transform
            .translation
            .xz()
            .distance(transform.translation.xz())
            <= REPOSITION_CAPTURE_DISTANCE_M
    {
        capture(commands, "spitter-reposition");
        encounter.reposition_captured = true;
    }
    let winding = match pursuit.phase {
        SpitterPhase::Windup { remaining, .. } => remaining <= WINDUP_CAPTURE_REMAINING_S,
        SpitterPhase::Recovery(_) => true,
        _ => false,
    };
    if winding {
        if !encounter.captured {
            capture(commands, "spitter-windup");
            encounter.captured = true;
        }
        encounter.health_before = health.current();
        encounter.step = Step::Sidestep;
    }
}

fn check_sidestep(
    encounter: &mut Encounter,
    spitter: Option<(&SpitterPursuit, &Transform, &EnemyPose)>,
    shots: &Query<(), With<SpitProjectile>>,
    controller: &Player,
    keys: &mut ButtonInput<KeyCode>,
    commands: &mut SmokeCommands,
) {
    let Some((pursuit, _, _)) = spitter else {
        return;
    };
    if !shots.is_empty() && !encounter.shot_captured {
        capture(commands, "spitter-shot");
        encounter.shot_captured = true;
    }
    match pursuit.phase {
        SpitterPhase::Recovery(_) => {
            encounter.step = Step::Recovery;
            encounter.captured = false;
        }
        SpitterPhase::Windup { remaining, .. } if remaining <= DODGE_REMAINING_S => {
            keys.press(KeyCode::KeyD);
            if !encounter.dodged && controller.grounded {
                keys.press(DODGE_KEY);
                encounter.dodged = true;
            }
        }
        _ => {}
    }
}

fn check_recovery(
    encounter: &mut Encounter,
    spitter: Option<(&SpitterPursuit, &Transform, &EnemyPose)>,
    shots: &Query<(), With<SpitProjectile>>,
    transform: &Transform,
    health: &Health,
    commands: &mut SmokeCommands,
) {
    let Some((pursuit, spitter_transform, pose)) = spitter else {
        return;
    };
    if !matches!(pursuit.phase, SpitterPhase::Recovery(_))
        || *pose != EnemyPose::Extra(RECOVERY_CLIP)
    {
        return;
    }
    if !encounter.captured {
        capture(commands, "spitter-recovery");
        encounter.captured = true;
    }
    if !shots.is_empty() {
        return;
    }
    // Health only regenerates upward in the arena, so a landed shot would
    // still show as a net drop from the windup capture.
    assert!(
        health.current() >= encounter.health_before,
        "sidestepping the locked shot must avoid all damage, got {} from {}",
        health.current(),
        encounter.health_before
    );
    let away = (transform.translation - spitter_transform.translation).with_y(0.0);
    let away = away.normalize_or_zero();
    let away = if away == Vec3::ZERO { Vec3::Z } else { away };
    encounter.retreat_target = transform.translation + away * RETREAT_DISTANCE_M;
    encounter.step = Step::Retreat;
}

fn check_retreat(
    encounter: &mut Encounter,
    spitter: Option<(&SpitterPursuit, &Transform, &EnemyPose)>,
    transform: &Transform,
    keys: &mut ButtonInput<KeyCode>,
    orbit: &mut Orbit,
    commands: &mut SmokeCommands,
) {
    let Some((pursuit, _, _)) = spitter else {
        return;
    };
    if pursuit.phase == SpitterPhase::Waiting {
        if let Some(entity) = encounter.spawned {
            commands.ecs.entity(entity).despawn();
        }
        encounter.spawned = None;
        encounter.recover_elapsed = 0.0;
        encounter.step = Step::Recover;
        return;
    }
    walk(keys, orbit, transform.translation, encounter.retreat_target);
}

fn check_recover(
    encounter: &mut Encounter,
    smoke: &mut SpearSmoke,
    time: &Time,
    transform: &Transform,
    keys: &mut ButtonInput<KeyCode>,
    orbit: &mut Orbit,
) {
    encounter.recover_elapsed += time.delta_secs();
    // Walk pace back to the downstream start position; the walk itself
    // recovers stamina, and any remaining time is spent idle there.
    if transform.translation.xz().distance(DOWNSTREAM_START.xz()) > 0.2 {
        let delta = (DOWNSTREAM_START - transform.translation).with_y(0.0);
        orbit.yaw = (-delta.x).atan2(-delta.z);
        keys.press(KeyCode::KeyW);
    }
    if encounter.recover_elapsed >= RECOVER_SECONDS
        && transform.translation.xz().distance(DOWNSTREAM_START.xz()) <= 0.2
    {
        info!("SPITTER SMOKE PASS: repositioned, was sidestepped, recovered, and returned home");
        *encounter = Encounter::default();
        keys.press(KeyCode::KeyI);
        *smoke = SpearSmoke::Unequip;
    }
}
