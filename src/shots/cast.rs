use super::{FRAME_STEP, OutputDir, SETTLE_FRAMES, ShotStep, capture_to, fail, place_player};
use crate::{
    camera::Orbit,
    content::ContentId,
    player::{Dodge, Player},
    powers::{CastCycle, KnownPowers, SelectPower},
    ranged::RangedShot,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, prelude::*, render::view::screenshot::Screenshot};
use std::{
    f32::consts::{FRAC_PI_3, PI},
    time::Duration,
};

const CRYSTAL_BOLT: ContentId = ContentId::new("crystal_bolt");
const CAST_KEY: KeyCode = KeyCode::KeyQ;
const CAST_SPOT: Vec3 = Vec3::new(2.2, 4.0, -4.5);
const LOOK_TARGET: Vec3 = Vec3::new(2.2, 0.0, 5.0);
const CAMERA_PITCH: f32 = 0.02;
const CAMERA_DISTANCE_M: f32 = 5.5;
const CASTER_YAW_OFFSET: f32 = -FRAC_PI_3;
const WINDUP_FRACTION: f32 = 0.75;
const RELEASE_AGE: Duration = FRAME_STEP;
const IN_FLIGHT_AGE: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Settle(u8),
    Windup,
    WaitForBolt(Entity),
    Flight {
        bolt: Entity,
        spawned_at: Duration,
        before_release: Entity,
        release: Option<Entity>,
    },
    WaitForCaptures([Entity; 3]),
}

pub(super) fn drive_input(
    mut step: ResMut<ShotStep>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    spatial: SpatialQuery,
    mut player: Single<(
        Entity,
        &mut Player,
        &mut Dodge,
        &mut Transform,
        &KnownPowers,
    )>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, player, dodge, transform, known) = &mut *player;
    match *step {
        ShotStep::WaitPlaying => {
            keys.release(KeyCode::Enter);
            if !known.knows(CRYSTAL_BOLT) {
                fail(&mut exit, "Mystic does not know Crystal Bolt");
                return;
            }
            place_player(
                &spatial,
                &SpatialQueryFilter::from_excluded_entities([*entity]),
                player,
                dodge,
                transform,
                &mut orbit,
                CAST_SPOT,
                LOOK_TARGET,
                CAMERA_PITCH,
                CAMERA_DISTANCE_M,
            );
            // Turn the caster across the view so its arm and the bolt stay
            // visible beside the silhouette in the follow camera.
            transform.rotation = Quat::from_rotation_y(orbit.yaw + PI + CASTER_YAW_OFFSET);
            commands.trigger(SelectPower(CRYSTAL_BOLT));
            *step = ShotStep::Cast(Step::Settle(SETTLE_FRAMES));
        }
        ShotStep::Cast(Step::Settle(remaining)) if remaining > 0 => {
            *step = ShotStep::Cast(Step::Settle(remaining - 1));
        }
        ShotStep::Cast(Step::Settle(0))
            if player.grounded && known.active() == Some(CRYSTAL_BOLT) =>
        {
            // Smoke settings use the default binding. Inject after Bevy's
            // InputSystems, before the normal cast system reads the button.
            keys.press(CAST_KEY);
            *step = ShotStep::Cast(Step::Windup);
        }
        ShotStep::Cast(_) => keys.release(CAST_KEY),
        _ => {}
    }
}

pub(super) fn drive_captures(
    mut step: ResMut<ShotStep>,
    cycle: Single<&CastCycle, With<Player>>,
    new_shots: Query<Entity, Added<RangedShot>>,
    shots: Query<(), With<RangedShot>>,
    captures: Query<(), With<Screenshot>>,
    time: Res<Time>,
    out_dir: Res<OutputDir>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let ShotStep::Cast(phase) = *step else {
        return;
    };
    match phase {
        Step::Windup => match **cycle {
            CastCycle::Casting {
                power: CRYSTAL_BOLT,
                elapsed,
                duration,
            } => {
                // The arms start to return to idle in the last quarter of
                // the cast clip. Sample before that, or on the last casting
                // frame if a short cast advances past the target fraction.
                if elapsed >= duration * WINDUP_FRACTION || elapsed + time.delta_secs() >= duration
                {
                    let capture = capture_to(&mut commands, &out_dir.0, "cast-before-release.png");
                    *step = ShotStep::Cast(Step::WaitForBolt(capture));
                }
            }
            _ => fail(
                &mut exit,
                "Crystal Bolt was not casting at the windup capture",
            ),
        },
        Step::WaitForBolt(before_release) => {
            if let Ok(bolt) = new_shots.single() {
                *step = ShotStep::Cast(Step::Flight {
                    bolt,
                    spawned_at: time.elapsed(),
                    before_release,
                    release: None,
                });
            } else if !cycle.is_casting() {
                fail(&mut exit, "Crystal Bolt was not in flight after release");
            }
        }
        Step::Flight {
            bolt,
            spawned_at,
            before_release,
            release,
        } => {
            if !shots.contains(bolt) {
                fail(
                    &mut exit,
                    "Crystal Bolt vanished before the flight captures",
                );
                return;
            }
            // Request each render frame by projectile age. Earlier PNGs may
            // still be in readback when the next one is requested.
            let age = time.elapsed() - spawned_at;
            let next = match release {
                None if age >= RELEASE_AGE => Step::Flight {
                    bolt,
                    spawned_at,
                    before_release,
                    release: Some(capture_to(&mut commands, &out_dir.0, "cast-release.png")),
                },
                Some(release) if age >= IN_FLIGHT_AGE => {
                    let flight = capture_to(&mut commands, &out_dir.0, "cast-in-flight.png");
                    Step::WaitForCaptures([before_release, release, flight])
                }
                _ => return,
            };
            *step = ShotStep::Cast(next);
        }
        Step::WaitForCaptures(pending) if pending.iter().all(|&id| !captures.contains(id)) => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
