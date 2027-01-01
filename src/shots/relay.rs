use super::{
    OutputDir, SETTLE_FRAMES, capture_to, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    camera::Orbit,
    content::Areas,
    dungeon::{PortalMouth, UseDungeonTarget},
    player::{Dodge, Player},
    quest::{FactCatalog, FactId, QuestAction, QuestJournal},
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const SHOTS: [(&str, Vec3, Vec3, f32, f32); 7] = [
    (
        "relay-vestibule.png",
        Vec3::new(0.0, 1.5, -4.5),
        Vec3::new(0.0, -0.4, -22.0),
        0.16,
        3.5,
    ),
    (
        "relay-concourse.png",
        Vec3::new(0.0, -0.4, -17.5),
        Vec3::new(0.0, 1.0, -35.0),
        0.16,
        3.6,
    ),
    (
        "relay-quarters.png",
        Vec3::new(-13.0, -0.4, -22.5),
        Vec3::new(-21.0, -0.8, -23.0),
        0.16,
        3.4,
    ),
    (
        "relay-breach.png",
        Vec3::new(-18.5, -0.4, -31.5),
        Vec3::new(-22.5, -0.5, -43.5),
        0.16,
        3.6,
    ),
    (
        "relay-generator.png",
        Vec3::new(31.5, -2.0, -19.5),
        Vec3::new(37.5, -0.5, -32.0),
        0.16,
        3.6,
    ),
    (
        "relay-maintenance.png",
        Vec3::new(24.8, -0.4, -30.0),
        Vec3::new(33.0, -1.4, -30.0),
        0.16,
        3.4,
    ),
    (
        "relay-archive.png",
        Vec3::new(0.0, -0.4, -44.0),
        Vec3::new(0.0, 1.2, -63.0),
        0.16,
        3.6,
    ),
];

/// Progress through the Old Relay views. `WaitDescend` stays in place
/// across the Loading state the hatch descent passes through, so the
/// driver resumes here when gameplay returns in Playing.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    WaitDescend,
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
}

/// Installs the Old Relay driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(SystemParam)]
struct RelayShotDrive<'w, 's> {
    step: ResMut<'w, Step>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    areas: Res<'w, Areas>,
    journal: ResMut<'w, QuestJournal>,
    facts: Res<'w, FactCatalog>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    targets: Query<'w, 's, (Entity, &'static PortalMouth)>,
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

fn drive(mut drive: RelayShotDrive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    match *drive.step {
        Step::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            drive
                .journal
                .record_declared_fact(&drive.facts, crate::quest::TALKED_TO_NEMI)
                .expect("shipped fact");
            drive.journal.record(QuestAction::RecoveredCore);
            drive
                .journal
                .record_declared_fact(&drive.facts, FactId::new("returned_beacon_core"))
                .expect("shipped fact");
            let hatch = drive
                .targets
                .iter()
                .find_map(|(entity, mouth)| (mouth.key.as_str() == "hatch").then_some(entity))
                .expect("the Nivalis Basin outpost has its Relay hatch");
            drive.commands.trigger(UseDungeonTarget(hatch));
            *drive.step = Step::WaitDescend;
        }
        Step::WaitDescend if drive.player.1.area == AreaId::OldRelay && drive.player.1.grounded => {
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

fn place_shot(drive: &mut RelayShotDrive, filter: &SpatialQueryFilter, index: usize) {
    let (_, spot, target, pitch, distance) = SHOTS[index];
    let spot = crate::content::world_point(&drive.areas, AreaId::OldRelay, spot);
    let target = crate::content::world_point(&drive.areas, AreaId::OldRelay, target);
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::OldRelay,
        spot,
        target,
        pitch,
        distance,
    );
}
