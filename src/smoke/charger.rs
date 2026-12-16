//! Desktop Charger encounter: brace telegraph, sidestep dodge, recovery opening.
//!
//! Runs after the worm encounter in the arena scenario. The Charger spawns in
//! front of the player, braces with its heading locked, and the driver dodges
//! sideways out of the committed rush, then captures the recovery pose before
//! retreating out of sight so the Charger returns home.

use super::{SmokeCommands, capture, inventory::walk, spear::SpearSmoke};
use crate::{
    camera::Orbit,
    charger_roach::{self, ChargerPhase, ChargerPursuit, RECOVERY_CLIP},
    combat::Health,
    content::{Enemies, EnemyArchetype},
    enemy::{EncounterClass, EnemyPose},
    loading::EnemyVisuals,
    player::{DODGE_KEY, Player},
    world::Area,
};
use bevy::prelude::*;

/// Spawn beyond brace range so the Charger pursues first, giving the camera
/// time to settle behind the player before the brace capture.
const SPAWN_DISTANCE_M: f32 = 6.0;
/// Slight three-quarter camera offset so the Charger is not hidden directly
/// behind the player in the brace capture.
const CAMERA_YAW_OFFSET_RAD: f32 = 0.35;
const DODGE_REMAINING_S: f32 = 0.35;
const RETREAT_DISTANCE_M: f32 = 10.0;
/// Capture the brace once the compression is under way but still telegraphing,
/// giving the spawned model frames to appear in the shot.
const BRACE_CAPTURE_REMAINING_S: f32 = 0.45;

#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    Spawn,
    Brace,
    Sidestep,
    Recovery,
    Retreat,
}

#[derive(Resource, Default)]
pub(super) struct Encounter {
    step: Step,
    health_before: f64,
    captured: bool,
    dodged: bool,
    retreat_target: Vec3,
    spawned: Option<Entity>,
}

pub(super) fn charge(
    mut encounter: ResMut<Encounter>,
    mut smoke: ResMut<SpearSmoke>,
    (visuals, enemies): (Option<Res<EnemyVisuals>>, Option<Res<Enemies>>),
    player: Query<(&Player, &Transform, &Health)>,
    chargers: Query<(&ChargerPursuit, &Transform, &EnemyPose)>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
) {
    if *smoke != SpearSmoke::ChargerEncounter {
        return;
    }
    let (controller, transform, health) = player.single().expect("charger smoke requires a player");
    let charger_view = encounter
        .spawned
        .and_then(|entity| chargers.get(entity).ok());
    match encounter.step {
        Step::Spawn => spawn_charger(
            &mut encounter,
            &mut commands,
            visuals.as_deref(),
            enemies.as_deref(),
            transform,
            &mut orbit,
        ),
        Step::Brace => check_brace(&mut encounter, charger_view, health, &mut commands),
        Step::Sidestep => check_sidestep(&mut encounter, charger_view, controller, &mut keys),
        Step::Recovery => check_recovery(
            &mut encounter,
            charger_view,
            transform,
            health,
            &mut commands,
        ),
        Step::Retreat => check_retreat(
            &mut encounter,
            &mut smoke,
            charger_view,
            transform,
            &mut commands,
            &mut keys,
            &mut orbit,
        ),
    }
}

fn spawn_charger(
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
    let home = home.with_y(charger_roach::GROUND_OFFSET);
    encounter.spawned = Some(charger_roach::spawn(
        &mut commands.ecs,
        visuals.expect("the loaded smoke arena must provide the charger visuals"),
        enemies
            .expect("the smoke catalog must load")
            .get(EnemyArchetype::ChargerRoach.id())
            .expect("the shipped Charger definition must exist"),
        Transform::from_translation(home),
        Area::Surface,
        EncounterClass::Disposable,
    ));
    let delta = forward * SPAWN_DISTANCE_M;
    orbit.yaw = delta.x.atan2(delta.z) - std::f32::consts::PI + CAMERA_YAW_OFFSET_RAD;
    orbit.pitch = 0.65;
    orbit.distance = 7.0;
    encounter.step = Step::Brace;
}

fn check_brace(
    encounter: &mut Encounter,
    charger: Option<(&ChargerPursuit, &Transform, &EnemyPose)>,
    health: &Health,
    commands: &mut SmokeCommands,
) {
    let Some((pursuit, _, _)) = charger else {
        return;
    };
    let braced = match pursuit.phase {
        ChargerPhase::Brace(remaining) => remaining <= BRACE_CAPTURE_REMAINING_S,
        ChargerPhase::Rush { .. } => true,
        _ => false,
    };
    if braced {
        if !encounter.captured {
            capture(commands, "charger-brace");
            encounter.captured = true;
        }
        encounter.health_before = health.current();
        encounter.step = Step::Sidestep;
    }
}

fn check_sidestep(
    encounter: &mut Encounter,
    charger: Option<(&ChargerPursuit, &Transform, &EnemyPose)>,
    controller: &Player,
    keys: &mut ButtonInput<KeyCode>,
) {
    let Some((pursuit, _, _)) = charger else {
        return;
    };
    match pursuit.phase {
        ChargerPhase::Recovery(_) => {
            encounter.step = Step::Recovery;
            encounter.captured = false;
        }
        ChargerPhase::Brace(remaining)
            if remaining <= DODGE_REMAINING_S && !encounter.dodged && controller.grounded =>
        {
            keys.press(KeyCode::KeyD);
            keys.press(DODGE_KEY);
            encounter.dodged = true;
        }
        _ => {}
    }
}

fn check_recovery(
    encounter: &mut Encounter,
    charger: Option<(&ChargerPursuit, &Transform, &EnemyPose)>,
    transform: &Transform,
    health: &Health,
    commands: &mut SmokeCommands,
) {
    let Some((pursuit, charger_transform, pose)) = charger else {
        return;
    };
    if !matches!(pursuit.phase, ChargerPhase::Recovery(_))
        || *pose != EnemyPose::Extra(RECOVERY_CLIP)
    {
        return;
    }
    if !encounter.captured {
        capture(commands, "charger-recovery");
        encounter.captured = true;
    }
    assert_eq!(
        health.current(),
        encounter.health_before,
        "sidestepping the locked rush must avoid all damage"
    );
    let away = (transform.translation - charger_transform.translation).with_y(0.0);
    let away = away.normalize_or_zero();
    let away = if away == Vec3::ZERO { Vec3::Z } else { away };
    encounter.retreat_target = transform.translation + away * RETREAT_DISTANCE_M;
    encounter.step = Step::Retreat;
}

fn check_retreat(
    encounter: &mut Encounter,
    smoke: &mut SpearSmoke,
    charger: Option<(&ChargerPursuit, &Transform, &EnemyPose)>,
    transform: &Transform,
    commands: &mut SmokeCommands,
    keys: &mut ButtonInput<KeyCode>,
    orbit: &mut Orbit,
) {
    let Some((pursuit, _, _)) = charger else {
        return;
    };
    if pursuit.phase == ChargerPhase::Waiting {
        info!("CHARGER SMOKE PASS: braced, was sidestepped, recovered, and returned home");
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
