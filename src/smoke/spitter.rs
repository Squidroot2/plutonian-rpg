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

#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    Spawn,
    Windup,
    Sidestep,
    Recovery,
    Retreat,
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
    spawned: Option<Entity>,
}

pub(super) fn spit(
    mut encounter: ResMut<Encounter>,
    mut smoke: ResMut<SpearSmoke>,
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
            &mut smoke,
            spitter_view,
            transform,
            &mut keys,
            &mut orbit,
            &mut commands,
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
) {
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
    assert_eq!(
        health.current(),
        encounter.health_before,
        "sidestepping the locked shot must avoid all damage"
    );
    let away = (transform.translation - spitter_transform.translation).with_y(0.0);
    let away = away.normalize_or_zero();
    let away = if away == Vec3::ZERO { Vec3::Z } else { away };
    encounter.retreat_target = transform.translation + away * RETREAT_DISTANCE_M;
    encounter.step = Step::Retreat;
}

fn check_retreat(
    encounter: &mut Encounter,
    smoke: &mut SpearSmoke,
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
        info!("SPITTER SMOKE PASS: repositioned, was sidestepped, recovered, and returned home");
        if let Some(entity) = encounter.spawned {
            commands.ecs.entity(entity).despawn();
        }
        *encounter = Encounter::default();
        keys.press(KeyCode::KeyI);
        *smoke = SpearSmoke::Unequip;
        return;
    }
    walk(keys, orbit, transform.translation, encounter.retreat_target);
}
