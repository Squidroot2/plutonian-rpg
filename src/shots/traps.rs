//! Placed trap captures in dim light: each armed floor fixture,
//! the cue when an ice worm sets it off, and the equipped HUD icons.
use super::{
    OutputDir, SETTLE_FRAMES, basin_world_point, capture_to, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    camera::Orbit,
    consumables::{ArmedTrap, TrapTriggered},
    content::{Areas, ContentId, Items},
    dialogue::Dialogue,
    inventory::{EquippedConsumable, Inventory, ItemKind, SelectConsumable},
    player::{Dodge, Player},
    save::EncounterId,
    world::AreaId,
};
use avian3d::prelude::{Position, SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, prelude::*, render::view::screenshot::Screenshot};
use std::time::Duration;

const USE_KEY: KeyCode = KeyCode::KeyF;
const CAMERA_DISTANCE_M: f32 = 3.6;
const CAMERA_PITCH: f32 = 0.42;
/// Swing the camera beside the player once the trap is down,
/// so they do not stand in front of it.
const PROFILE_TURN: f32 = 1.35;
/// Each trap is placed looking this way from its spot.
const LOOK_OFFSET: Vec3 = Vec3::new(0.0, 0.0, -10.0);
/// Time for the camera to settle on the armed fixture.
const ARMED_CAPTURE_AGE: Duration = Duration::from_millis(900);
const TRIGGER_CAPTURE_AGE: Duration = Duration::from_millis(100);
#[derive(Clone, Copy)]
struct Subject {
    item: ItemKind,
    /// Unlit ground, apart from the other subject's so no corpse is in frame.
    spot: Vec3,
    armed_file: &'static str,
    triggered_file: &'static str,
    /// The ice worm walked onto the trap; a fresh one each time, in case it dies.
    victim: ContentId,
}

const SUBJECTS: [Subject; 2] = [
    Subject {
        item: ItemKind::JawTrap,
        spot: Vec3::new(-40.0, 3.0, 60.0),
        armed_file: "trap-dim-jaw-armed.png",
        triggered_file: "trap-dim-jaw-triggered.png",
        victim: ContentId::new("near_trail_worm"),
    },
    Subject {
        item: ItemKind::MethaneTripMine,
        spot: Vec3::new(-50.0, 3.0, 60.0),
        armed_file: "trap-dim-mine-armed.png",
        triggered_file: "trap-dim-mine-triggered.png",
        victim: ContentId::new("far_trail_worm"),
    },
];

/// Progress shared by the input system and the capture system.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
struct Step {
    /// Index into [`SUBJECTS`].
    subject: usize,
    phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Stage,
    Settle(u8),
    Placing,
    Armed { since: Duration },
    CapturingArmed(Entity),
    Triggering,
    Triggered { since: Duration },
    CapturingTriggered(Entity),
}

pub(super) fn install(app: &mut App) {
    track(
        app,
        Step {
            subject: 0,
            phase: Phase::Stage,
        },
    );
    app.add_observer(note_trigger)
        .add_systems(PreUpdate, drive_input.in_set(DriverSystems::PlayingInput))
        .add_systems(
            PostUpdate,
            drive_captures.in_set(DriverSystems::PlayingCapture),
        );
}

fn note_trigger(_: On<TrapTriggered>, time: Res<Time>, mut step: ResMut<Step>) {
    step.phase = Phase::Triggered {
        since: time.elapsed(),
    };
}

fn drive_input(
    mut step: ResMut<Step>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    items: Res<Items>,
    areas: Res<Areas>,
    dialogue: Res<Dialogue>,
    spatial: SpatialQuery,
    mut player: Single<(
        Entity,
        &mut Player,
        &mut Dodge,
        &mut Transform,
        &mut Inventory,
        &EquippedConsumable,
    )>,
    mut commands: Commands,
) {
    let (entity, player, dodge, transform, bag, equipped) = &mut *player;
    let Subject { item, spot, .. } = SUBJECTS[step.subject];
    match step.phase {
        Phase::Stage => {
            keys.release(KeyCode::Enter);
            // Two, so the HUD still shows a live stack once one is placed.
            assert!(bag.add(item, 2, &items), "the bag holds two traps");
            place_player(
                &spatial,
                &SpatialQueryFilter::from_excluded_entities([*entity]),
                player,
                dodge,
                transform,
                &mut orbit,
                AreaId::NivalisBasin,
                basin_world_point(&areas, spot),
                basin_world_point(&areas, spot + LOOK_OFFSET),
                CAMERA_PITCH,
                CAMERA_DISTANCE_M,
            );
            // Placement follows the body, which faces along +Z.
            transform.rotate_y(std::f32::consts::PI);
            commands.trigger(SelectConsumable(Some(item)));
            step.phase = Phase::Settle(SETTLE_FRAMES);
        }
        Phase::Settle(_) if dialogue.is_open() => {
            keys.press(KeyCode::Escape);
            step.phase = Phase::Settle(SETTLE_FRAMES);
        }
        Phase::Settle(remaining) if remaining > 0 => {
            keys.release(KeyCode::Escape);
            step.phase = Phase::Settle(remaining - 1);
        }
        Phase::Settle(_) if player.grounded && equipped.kind() == Some(item) => {
            keys.press(USE_KEY);
            step.phase = Phase::Placing;
        }
        Phase::Settle(_) | Phase::Placing => keys.release(USE_KEY),
        _ => {
            keys.release(USE_KEY);
            orbit.yaw = (-LOOK_OFFSET.x).atan2(-LOOK_OFFSET.z) + PROFILE_TURN;
        }
    }
}

fn drive_captures(
    mut step: ResMut<Step>,
    armed: Query<&Transform, (With<ArmedTrap>, Without<EncounterId>)>,
    mut enemies: Query<(&EncounterId, &mut Transform, &mut Position)>,
    captures: Query<(), With<Screenshot>>,
    time: Res<Time>,
    out_dir: Res<OutputDir>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let subject = &SUBJECTS[step.subject];
    let now = time.elapsed();
    match step.phase {
        Phase::Placing if !armed.is_empty() => step.phase = Phase::Armed { since: now },
        Phase::Armed { since } if now - since >= ARMED_CAPTURE_AGE => {
            step.phase =
                Phase::CapturingArmed(capture_to(&mut commands, &out_dir.0, subject.armed_file));
        }
        Phase::CapturingArmed(shot) if !captures.contains(shot) => {
            let trap = armed.single().expect("the armed trap waits for its victim");
            let (_, mut pose, mut position) = enemies
                .iter_mut()
                .find(|(id, ..)| **id == EncounterId::Added(subject.victim))
                .expect("the trail worm is resident");
            pose.translation = trap.translation;
            position.0 = trap.translation;
            step.phase = Phase::Triggering;
        }
        Phase::Triggered { since } if now - since >= TRIGGER_CAPTURE_AGE => {
            step.phase = Phase::CapturingTriggered(capture_to(
                &mut commands,
                &out_dir.0,
                subject.triggered_file,
            ));
        }
        Phase::CapturingTriggered(shot) if !captures.contains(shot) => {
            if step.subject + 1 < SUBJECTS.len() {
                *step = Step {
                    subject: step.subject + 1,
                    phase: Phase::Stage,
                };
            } else {
                exit.write(AppExit::Success);
            }
        }
        _ => {}
    }
}
