//! Outward Power captures: the shared cast from windup to flight in lamplit Nivalis,
//! then every outward Power side by side on the unlit Flats.
use super::{
    FRAME_STEP, OutputDir, SETTLE_FRAMES, basin_world_point, capture_to, fail, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    combat::Uumma,
    content::{Areas, ContentId, Powers},
    dialogue::Dialogue,
    outward_pulse::PulseBurst,
    player::{Dodge, Player},
    powers::{CastCycle, KnownPowers, SelectPower},
    ranged::RangedShot,
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, prelude::*, render::view::screenshot::Screenshot};
use std::time::Duration;

const CAST_KEY: KeyCode = KeyCode::KeyQ;
const CAMERA_DISTANCE_M: f32 = 5.5;
const WINDUP_FRACTION: f32 = 0.75;
const RELEASE_AGE: Duration = FRAME_STEP;

/// One staged cast and the moments of it worth capturing.
struct Subject {
    power: ContentId,
    /// Where the caster stands, and what they face.
    spot: Vec3,
    look_target: Vec3,
    camera_pitch: f32,
    /// Swing the camera this far around the caster at release.
    /// It cannot turn sooner, because a projectile flies where the camera looks.
    release_turn: f32,
    /// File names for the late windup and the frame of release.
    windup: Option<&'static str>,
    release: Option<&'static str>,
    /// File name for the effect underway, `effect_age` after release.
    effect: &'static str,
    effect_age: Duration,
}

impl Subject {
    const fn lamplit(power: &'static str) -> Self {
        Self {
            power: ContentId::new(power),
            spot: Vec3::new(2.2, 4.0, -4.5),
            look_target: Vec3::new(2.2, 0.0, 5.0),
            camera_pitch: 0.02,
            release_turn: 0.0,
            windup: Some("cast-before-release.png"),
            release: Some("cast-release.png"),
            effect: "cast-in-flight.png",
            effect_age: Duration::from_millis(100),
        }
    }

    const fn unlit(
        power: &'static str,
        camera_pitch: f32,
        release_turn: f32,
        effect: &'static str,
        effect_age: Duration,
    ) -> Self {
        Self {
            power: ContentId::new(power),
            spot: UNLIT_SPOT,
            look_target: UNLIT_LOOK_TARGET,
            camera_pitch,
            release_turn,
            windup: None,
            release: None,
            effect,
            effect_age,
        }
    }
}

const UNLIT_SPOT: Vec3 = Vec3::new(-40.0, 3.0, 60.0);
const UNLIT_LOOK_TARGET: Vec3 = Vec3::new(-40.0, 3.0, 50.0);
const PROJECTILE_PITCH: f32 = 0.06;
/// Shows a projectile's length, which the view along its flight hides.
const PROFILE_TURN: f32 = 0.6;
/// Looks down on the ring, so its whole reach is in frame.
const PULSE_PITCH: f32 = 0.45;

const SUBJECTS: [Subject; 5] = [
    Subject::lamplit("crystal_bolt"),
    Subject::unlit(
        "crystal_bolt",
        PROJECTILE_PITCH,
        PROFILE_TURN,
        "cast-dim-crystal-bolt.png",
        Duration::from_millis(160),
    ),
    Subject::unlit(
        "rime_bolt",
        PROJECTILE_PITCH,
        PROFILE_TURN,
        "cast-dim-rime-bolt.png",
        Duration::from_millis(160),
    ),
    Subject::unlit(
        "crystal_lance",
        PROJECTILE_PITCH,
        PROFILE_TURN,
        "cast-dim-crystal-lance.png",
        Duration::from_millis(100),
    ),
    Subject::unlit(
        "frost_pulse",
        PULSE_PITCH,
        0.0,
        "cast-dim-frost-pulse.png",
        Duration::from_millis(240),
    ),
];

/// Cast progress, shared by the PreUpdate input and PostUpdate capture
/// systems so timed effect captures can span frames within one subject.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// First frame after startup hands off: learn every subject Power,
    /// then stage the first subject.
    WaitPlaying,
    Cast {
        /// Index into [`SUBJECTS`].
        subject: usize,
        phase: Phase,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Stage,
    Settle(u8),
    Windup,
    WaitForEffect {
        windup: Option<Entity>,
    },
    Effect {
        effect: Entity,
        spawned_at: Duration,
        windup: Option<Entity>,
        release: Option<Entity>,
    },
    WaitForCaptures([Option<Entity>; 3]),
}

/// Installs the cast driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive_input.in_set(DriverSystems::PlayingInput))
        .add_systems(
            PostUpdate,
            drive_captures.in_set(DriverSystems::PlayingCapture),
        );
}

fn drive_input(
    mut step: ResMut<Step>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    powers: Res<Powers>,
    areas: Res<Areas>,
    dialogue: Res<Dialogue>,
    spatial: SpatialQuery,
    mut player: Single<(
        Entity,
        &mut Player,
        &mut Dodge,
        &mut Transform,
        &mut KnownPowers,
        &mut AttributeRanks,
        &mut Uumma,
    )>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, player, dodge, transform, known, ranks, uumma) = &mut *player;
    if *step == Step::WaitPlaying {
        keys.release(KeyCode::Enter);
        // The strongest Powers outrank any starting background.
        let mut focus = ranks.rank(AttributeId::Focus);
        for subject in &SUBJECTS {
            let Ok(power) = powers.get(subject.power) else {
                fail(&mut exit, format_args!("No {} to capture", subject.power));
                return;
            };
            focus = focus.max(power.min_focus);
            known.learn(subject.power);
        }
        **ranks = ranks.clone().with_rank(AttributeId::Focus, focus);
        *step = Step::Cast {
            subject: 0,
            phase: Phase::Stage,
        };
        return;
    }
    let Step::Cast {
        subject: index,
        phase,
    } = *step
    else {
        return;
    };
    let subject = &SUBJECTS[index];
    match phase {
        Phase::Stage => {
            let spot = basin_world_point(&areas, subject.spot);
            let look_target = basin_world_point(&areas, subject.look_target);
            place_player(
                &spatial,
                &SpatialQueryFilter::from_excluded_entities([*entity]),
                player,
                dodge,
                transform,
                &mut orbit,
                AreaId::NivalisBasin,
                spot,
                look_target,
                subject.camera_pitch,
                CAMERA_DISTANCE_M,
            );
            commands.trigger(SelectPower(subject.power));
            *step = Step::Cast {
                subject: index,
                phase: Phase::Settle(SETTLE_FRAMES),
            };
        }
        // Nemi greets a player who leaves the tent, and nobody casts mid-talk.
        Phase::Settle(_) if dialogue.is_open() => {
            keys.press(KeyCode::Escape);
            *step = Step::Cast {
                subject: index,
                phase: Phase::Settle(SETTLE_FRAMES),
            };
        }
        Phase::Settle(remaining) if remaining > 0 => {
            keys.release(KeyCode::Escape);
            *step = Step::Cast {
                subject: index,
                phase: Phase::Settle(remaining - 1),
            };
        }
        Phase::Settle(0) if player.grounded && known.active() == Some(subject.power) => {
            let maximum = uumma.maximum();
            uumma.recover(maximum);
            // Smoke settings use the default binding. Inject after Bevy's
            // InputSystems, before the normal cast system reads the button.
            keys.press(CAST_KEY);
            *step = Step::Cast {
                subject: index,
                phase: Phase::Windup,
            };
        }
        Phase::Effect { .. } => {
            let delta = subject.look_target - subject.spot;
            orbit.yaw = (-delta.x).atan2(-delta.z) + subject.release_turn;
        }
        _ => keys.release(CAST_KEY),
    }
}

fn drive_captures(
    mut step: ResMut<Step>,
    cycle: Single<&CastCycle, With<Player>>,
    new_effects: Query<Entity, Or<(Added<RangedShot>, Added<PulseBurst>)>>,
    effects: Query<(), Or<(With<RangedShot>, With<PulseBurst>)>>,
    captures: Query<(), With<Screenshot>>,
    time: Res<Time>,
    out_dir: Res<OutputDir>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Step::Cast {
        subject: index,
        phase,
    } = *step
    else {
        return;
    };
    let subject = &SUBJECTS[index];
    let power = subject.power;
    let mut capture = |name| capture_to(&mut commands, &out_dir.0, name);
    match phase {
        Phase::Windup => match &**cycle {
            CastCycle::Casting {
                power: casting,
                elapsed,
                duration,
                ..
            } if *casting == power => {
                // Capture before the arms return to idle. If the next PreUpdate
                // will release a short cast before we reach the target fraction,
                // capture this frame while CastCycle is still Casting.
                if *elapsed >= duration * WINDUP_FRACTION
                    || elapsed + FRAME_STEP.as_secs_f32() >= *duration
                {
                    *step = Step::Cast {
                        subject: index,
                        phase: Phase::WaitForEffect {
                            windup: subject.windup.map(capture),
                        },
                    };
                }
            }
            _ => fail(
                &mut exit,
                format_args!("{power} was not casting at the windup capture"),
            ),
        },
        Phase::WaitForEffect { windup } => {
            if let Ok(effect) = new_effects.single() {
                *step = Step::Cast {
                    subject: index,
                    phase: Phase::Effect {
                        effect,
                        spawned_at: time.elapsed(),
                        windup,
                        release: None,
                    },
                };
            } else if !cycle.is_casting() {
                fail(
                    &mut exit,
                    format_args!("{power} threw nothing into the world on release"),
                );
            }
        }
        Phase::Effect {
            effect,
            spawned_at,
            windup,
            release,
        } => {
            if !effects.contains(effect) {
                fail(
                    &mut exit,
                    format_args!("{power} vanished before its captures"),
                );
                return;
            }
            // Request each render frame by the effect's age. Earlier PNGs may
            // still be in readback when the next one is requested.
            let age = time.elapsed() - spawned_at;
            if let (Some(name), None) = (subject.release, release) {
                if age >= RELEASE_AGE {
                    *step = Step::Cast {
                        subject: index,
                        phase: Phase::Effect {
                            effect,
                            spawned_at,
                            windup,
                            release: Some(capture(name)),
                        },
                    };
                }
            } else if age >= subject.effect_age {
                let effect = capture(subject.effect);
                *step = Step::Cast {
                    subject: index,
                    phase: Phase::WaitForCaptures([windup, release, Some(effect)]),
                };
            }
        }
        // Wait out the effect too, so it cannot stray into the next capture.
        Phase::WaitForCaptures(pending)
            if effects.is_empty() && !pending.iter().flatten().any(|&id| captures.contains(id)) =>
        {
            let next = index + 1;
            if next == SUBJECTS.len() {
                exit.write(AppExit::Success);
            } else {
                *step = Step::Cast {
                    subject: next,
                    phase: Phase::Stage,
                };
            }
        }
        _ => {}
    }
}
