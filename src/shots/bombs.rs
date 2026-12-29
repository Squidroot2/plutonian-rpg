//! Thrown bomb captures in dim light: readable arcing flight, detonation bursts,
//! and equipped consumable HUD icons for both Methane Bomb and Frost Bomb.
use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, place_player};
use crate::{
    camera::Orbit,
    consumables::{BombBurst, ThrownBomb},
    content::Items,
    dialogue::Dialogue,
    inventory::{EquippedConsumable, Inventory, ItemKind, SelectConsumable},
    player::{Dodge, Player},
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, prelude::*, render::view::screenshot::Screenshot};
use std::time::Duration;

const USE_KEY: KeyCode = KeyCode::KeyF;
const CAMERA_DISTANCE_M: f32 = 6.2;
const UNLIT_SPOT: Vec3 = Vec3::new(-40.0, 3.0, 60.0);
const UNLIT_LOOK_TARGET: Vec3 = Vec3::new(-40.0, 3.0, 50.0);
const THROW_PITCH: f32 = 0.04;
/// Swing camera to side profile once released so the lobbed arc and burst read clearly.
const PROFILE_TURN: f32 = 0.72;
const ARC_CAPTURE_AGE: Duration = Duration::from_millis(260);
const BURST_CAPTURE_AGE: Duration = Duration::from_millis(120);

struct Subject {
    item: ItemKind,
    arc_file: &'static str,
    detonation_file: &'static str,
}

const SUBJECTS: [Subject; 2] = [
    Subject {
        item: ItemKind::MethaneBomb,
        arc_file: "bomb-dim-methane-arc.png",
        detonation_file: "bomb-dim-methane-detonation.png",
    },
    Subject {
        item: ItemKind::FrostBomb,
        arc_file: "bomb-dim-frost-arc.png",
        detonation_file: "bomb-dim-frost-detonation.png",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Step {
    subject: usize,
    phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Stage,
    Settle(u8),
    WaitForBomb,
    InFlight {
        spawned_at: Duration,
        arc_capture: Option<Entity>,
    },
    WaitForBurst {
        arc_capture: Option<Entity>,
    },
    Detonated {
        spawned_at: Duration,
        arc_capture: Option<Entity>,
        burst_capture: Option<Entity>,
    },
    WaitForCaptures([Option<Entity>; 2]),
}

impl Step {
    fn at(self, phase: Phase) -> ShotStep {
        ShotStep::Bombs(Self { phase, ..self })
    }
}

pub(super) fn drive_input(
    mut step: ResMut<ShotStep>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    items: Res<Items>,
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
    if *step == ShotStep::WaitPlaying {
        keys.release(KeyCode::Enter);
        for subject in &SUBJECTS {
            let _ = bag.add(subject.item, 3, &items);
        }
        *step = ShotStep::Bombs(Step {
            subject: 0,
            phase: Phase::Stage,
        });
        return;
    }
    let ShotStep::Bombs(current) = *step else {
        return;
    };
    let subject = &SUBJECTS[current.subject];
    match current.phase {
        Phase::Stage => {
            place_player(
                &spatial,
                &SpatialQueryFilter::from_excluded_entities([*entity]),
                player,
                dodge,
                transform,
                &mut orbit,
                AreaId::NivalisBasin,
                UNLIT_SPOT,
                UNLIT_LOOK_TARGET,
                THROW_PITCH,
                CAMERA_DISTANCE_M,
            );
            commands.trigger(SelectConsumable(Some(subject.item)));
            *step = current.at(Phase::Settle(SETTLE_FRAMES));
        }
        Phase::Settle(_) if dialogue.is_open() => {
            keys.press(KeyCode::Escape);
            *step = current.at(Phase::Settle(SETTLE_FRAMES));
        }
        Phase::Settle(remaining) if remaining > 0 => {
            keys.release(KeyCode::Escape);
            *step = current.at(Phase::Settle(remaining - 1));
        }
        Phase::Settle(0) if player.grounded && equipped.kind() == Some(subject.item) => {
            keys.press(USE_KEY);
            *step = current.at(Phase::WaitForBomb);
        }
        Phase::InFlight { .. } | Phase::WaitForBurst { .. } | Phase::Detonated { .. } => {
            keys.release(USE_KEY);
            let delta = UNLIT_LOOK_TARGET - UNLIT_SPOT;
            orbit.yaw = (-delta.x).atan2(-delta.z) + PROFILE_TURN;
            orbit.pitch = 0.20;
        }
        _ => keys.release(USE_KEY),
    }
}

pub(super) fn drive_captures(
    mut step: ResMut<ShotStep>,
    new_bombs: Query<Entity, Added<ThrownBomb>>,
    bombs: Query<(), With<ThrownBomb>>,
    new_bursts: Query<Entity, Added<BombBurst>>,
    captures: Query<(), With<Screenshot>>,
    time: Res<Time>,
    out_dir: Res<OutputDir>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let ShotStep::Bombs(current) = *step else {
        return;
    };
    let subject = &SUBJECTS[current.subject];
    match current.phase {
        Phase::WaitForBomb => {
            if new_bombs.iter().next().is_some() {
                *step = current.at(Phase::InFlight {
                    spawned_at: time.elapsed(),
                    arc_capture: None,
                });
            }
        }
        Phase::InFlight {
            spawned_at,
            mut arc_capture,
        } => {
            if arc_capture.is_none() && time.elapsed() - spawned_at >= ARC_CAPTURE_AGE {
                arc_capture = Some(capture_to(&mut commands, &out_dir.0, subject.arc_file));
                *step = current.at(Phase::InFlight {
                    spawned_at,
                    arc_capture,
                });
            }
            if new_bursts.iter().next().is_some() {
                *step = current.at(Phase::Detonated {
                    spawned_at: time.elapsed(),
                    arc_capture,
                    burst_capture: None,
                });
            } else if bombs.is_empty() {
                *step = current.at(Phase::WaitForBurst { arc_capture });
            }
        }
        Phase::WaitForBurst { arc_capture } => {
            if new_bursts.iter().next().is_some() {
                *step = current.at(Phase::Detonated {
                    spawned_at: time.elapsed(),
                    arc_capture,
                    burst_capture: None,
                });
            }
        }
        Phase::Detonated {
            spawned_at,
            arc_capture,
            mut burst_capture,
        } => {
            if burst_capture.is_none() && time.elapsed() - spawned_at >= BURST_CAPTURE_AGE {
                burst_capture = Some(capture_to(
                    &mut commands,
                    &out_dir.0,
                    subject.detonation_file,
                ));
                *step = current.at(Phase::WaitForCaptures([arc_capture, burst_capture]));
            }
        }
        Phase::WaitForCaptures(pending) => {
            let done = pending
                .into_iter()
                .flatten()
                .all(|entity| !captures.contains(entity));
            if done {
                if current.subject + 1 < SUBJECTS.len() {
                    *step = ShotStep::Bombs(Step {
                        subject: current.subject + 1,
                        phase: Phase::Stage,
                    });
                } else {
                    exit.write(AppExit::Success);
                }
            }
        }
        Phase::Stage | Phase::Settle(_) => {}
    }
}
