use super::{
    OutputDir, SETTLE_FRAMES, basin_world_point, capture_to, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    player::{Dodge, Player},
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, input::ButtonInput, input::keyboard::KeyCode,
    prelude::*, render::view::screenshot::Screenshot,
};

/// The south-entrance approach and the plinth framing inside the power-core
/// cavern on the northeast mountain plateau, in Bevy coordinates (the plinth
/// rests at (146, 16.5, -229)).
const SHOTS: [(&str, Vec3, Vec3, f32, f32); 2] = [
    (
        "power-cavern-entrance.png",
        Vec3::new(148.0, 18.0, -203.0),
        Vec3::new(146.0, 18.0, -229.0),
        0.18,
        7.0,
    ),
    (
        "power-cavern-plinth.png",
        Vec3::new(146.8, 18.0, -220.0),
        Vec3::new(146.0, 18.1, -229.0),
        0.18,
        4.2,
    ),
];

/// Progress through the two power-cavern views.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
}

/// Installs the power-cavern driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(SystemParam)]
struct PowerCavernShotDrive<'w, 's> {
    step: ResMut<'w, Step>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, crate::camera::Orbit>,
    areas: Res<'w, crate::content::Areas>,
    spatial: SpatialQuery<'w, 's>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    out_dir: Res<'w, OutputDir>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut drive: PowerCavernShotDrive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    match *drive.step {
        Step::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            place_shot(&mut drive, &filter, 0);
            *drive.step = Step::Settle {
                index: 0,
                remaining: SETTLE_FRAMES,
            };
        }
        Step::Settle { index, remaining } if remaining > 0 => {
            *drive.step = Step::Settle {
                index,
                remaining: remaining - 1,
            };
        }
        Step::Settle {
            index,
            remaining: 0,
        } => {
            let entity = capture_to(&mut drive.commands, &drive.out_dir.0, SHOTS[index].0);
            *drive.step = Step::WaitCapture { index, entity };
        }
        Step::WaitCapture { index, entity } if drive.captures.get(entity).is_err() => {
            if index + 1 < SHOTS.len() {
                let next = index + 1;
                place_shot(&mut drive, &filter, next);
                *drive.step = Step::Settle {
                    index: next,
                    remaining: SETTLE_FRAMES,
                };
            } else {
                drive.exit.write(AppExit::Success);
            }
        }
        _ => {}
    }
}

fn place_shot(drive: &mut PowerCavernShotDrive, filter: &SpatialQueryFilter, index: usize) {
    let (_, local_spot, local_target, pitch, distance) = SHOTS[index];
    let spot = basin_world_point(&drive.areas, local_spot);
    let target = basin_world_point(&drive.areas, local_target);
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        spot,
        target,
        pitch,
        distance,
    );
}
