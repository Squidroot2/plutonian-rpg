use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, place_player};
use crate::{
    camera::Orbit,
    clara_abbey::{
        CAMP_LOCAL, GUEST_BED_LOCAL, HALL_LOCAL, ORIGIN, PASS_LANDING_LOCAL, PASS_MOUTH,
    },
    dungeon::{PortalMouth, ShippedMouth, UseDungeonTarget},
    experience::ExperienceNotice,
    player::{Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    ui::level_up::LevelBanner,
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

/// One staged view: probe and look target are local to the Area's origin.
struct Shot {
    file: &'static str,
    probe: Vec3,
    look_at: Vec3,
    pitch: f32,
    distance: f32,
}

const SURFACE_SHOT: Shot = Shot {
    file: "clara-surface-pass.png",
    probe: Vec3::new(PASS_MOUTH.x + 1.0, PASS_MOUTH.y + 3.0, PASS_MOUTH.z - 9.0),
    look_at: Vec3::new(PASS_MOUTH.x + 3.5, PASS_MOUTH.y + 1.8, PASS_MOUTH.z),
    pitch: 0.06,
    distance: 4.0,
};

const HIGH_ICE_SHOTS: [Shot; 10] = [
    Shot {
        file: "clara-arrival.png",
        probe: Vec3::new(PASS_LANDING_LOCAL.x, 3.0, PASS_LANDING_LOCAL.z + 2.0),
        look_at: Vec3::new(4.0, 2.0, 30.0),
        pitch: 0.08,
        distance: 4.5,
    },
    Shot {
        file: "clara-ridge.png",
        probe: Vec3::new(4.0, 10.0, 73.0),
        look_at: Vec3::new(0.0, 20.0, 170.0),
        pitch: 0.02,
        distance: 5.0,
    },
    Shot {
        file: "clara-forecourt.png",
        probe: Vec3::new(-3.0, 18.0, 130.0),
        look_at: Vec3::new(0.0, 19.0, 166.0),
        pitch: 0.02,
        distance: 6.0,
    },
    Shot {
        file: "clara-courtyard.png",
        probe: Vec3::new(-4.0, 17.4, 153.0),
        look_at: Vec3::new(1.0, 17.0, 166.0),
        pitch: 0.10,
        distance: 4.0,
    },
    Shot {
        file: "clara-hall.png",
        probe: Vec3::new(-3.4, HALL_LOCAL.y + 2.4, 170.5),
        look_at: Vec3::new(HALL_LOCAL.x, HALL_LOCAL.y + 1.4, 184.0),
        pitch: 0.14,
        distance: 3.6,
    },
    Shot {
        file: "clara-scriptorium.png",
        probe: Vec3::new(-14.0, 17.4, 161.4),
        look_at: Vec3::new(-20.0, 16.2, 168.0),
        pitch: 0.18,
        distance: 3.2,
    },
    Shot {
        file: "clara-quarters.png",
        probe: Vec3::new(14.0, 17.4, 161.4),
        look_at: Vec3::new(20.0, 16.2, 168.0),
        pitch: 0.18,
        distance: 3.2,
    },
    Shot {
        file: "clara-guest-room.png",
        probe: Vec3::new(17.0, 17.4, 180.0),
        look_at: Vec3::new(
            GUEST_BED_LOCAL.x - 3.0,
            GUEST_BED_LOCAL.y + 0.4,
            GUEST_BED_LOCAL.z,
        ),
        pitch: 0.20,
        distance: 3.2,
    },
    Shot {
        file: "clara-fellow-trail.png",
        probe: Vec3::new(41.0, 17.0, 150.8),
        look_at: Vec3::new(60.0, 11.0, 180.0),
        pitch: 0.10,
        distance: 4.5,
    },
    Shot {
        file: "clara-clan-camp.png",
        probe: Vec3::new(CAMP_LOCAL.x + 3.0, CAMP_LOCAL.y + 3.0, CAMP_LOCAL.z - 13.0),
        look_at: Vec3::new(CAMP_LOCAL.x - 1.0, CAMP_LOCAL.y + 1.6, CAMP_LOCAL.z + 4.0),
        pitch: 0.12,
        distance: 5.0,
    },
];
const MAP_FILE: &str = "clara-map.png";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    SettlePass(u8),
    WaitPassCapture(Entity),
    WaitTransfer,
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
    SettleMap(u8),
    WaitMapCapture(Entity),
}

#[derive(SystemParam)]
pub(super) struct ClaraAbbeyShotDrive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    menu: ResMut<'w, PlayerMenu>,
    notice: Res<'w, ExperienceNotice>,
    banners: Query<'w, 's, (), With<LevelBanner>>,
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

pub(super) fn drive(mut drive: ClaraAbbeyShotDrive) {
    if *drive.step == ShotStep::WaitPlaying {
        drive.keys.release(KeyCode::Enter);
        place(&mut drive, AreaId::NivalisBasin, Vec3::ZERO, &SURFACE_SHOT);
        *drive.step = ShotStep::ClaraAbbey(Step::SettlePass(SETTLE_FRAMES));
        return;
    }
    let ShotStep::ClaraAbbey(step) = *drive.step else {
        return;
    };
    let captured = |entity| drive.captures.get(entity).is_err();
    let next = match step {
        Step::SettlePass(remaining) if remaining > 0 => Step::SettlePass(remaining - 1),
        Step::SettlePass(_) => Step::WaitPassCapture(shoot(&mut drive, SURFACE_SHOT.file)),
        Step::WaitPassCapture(entity) if captured(entity) => {
            let pass = drive
                .targets
                .iter()
                .find_map(|(entity, target)| {
                    (target.key.as_str() == ShippedMouth::CLARA_PASS_ENTRANCE.key).then_some(entity)
                })
                .expect("Nivalis Basin has the pass behind the inn");
            drive.commands.trigger(UseDungeonTarget(pass));
            Step::WaitTransfer
        }
        Step::WaitTransfer if drive.player.1.area == AreaId::ClaraAbbey => stage(&mut drive, 0),
        Step::Settle { index, remaining } if remaining > 0 => Step::Settle {
            index,
            remaining: remaining - 1,
        },
        // Discovery notices would cover the view they announce.
        Step::Settle { index, .. } if drive.banners.is_empty() && drive.notice.text.is_none() => {
            Step::WaitCapture {
                index,
                entity: shoot(&mut drive, HIGH_ICE_SHOTS[index].file),
            }
        }
        Step::WaitCapture { index, entity } if captured(entity) => {
            if index + 1 < HIGH_ICE_SHOTS.len() {
                stage(&mut drive, index + 1)
            } else {
                drive.menu.show(MenuTab::Map);
                Step::SettleMap(SETTLE_FRAMES)
            }
        }
        Step::SettleMap(remaining) if remaining > 0 => Step::SettleMap(remaining - 1),
        Step::SettleMap(_) => Step::WaitMapCapture(shoot(&mut drive, MAP_FILE)),
        Step::WaitMapCapture(entity) if captured(entity) => {
            drive.exit.write(AppExit::Success);
            return;
        }
        waiting => waiting,
    };
    *drive.step = ShotStep::ClaraAbbey(next);
}

fn shoot(drive: &mut ClaraAbbeyShotDrive, file: &str) -> Entity {
    capture_to(&mut drive.commands, &drive.out_dir.0, file)
}

fn stage(drive: &mut ClaraAbbeyShotDrive, index: usize) -> Step {
    place(drive, AreaId::ClaraAbbey, ORIGIN, &HIGH_ICE_SHOTS[index]);
    Step::Settle {
        index,
        remaining: SETTLE_FRAMES,
    }
}

fn place(drive: &mut ClaraAbbeyShotDrive, area: AreaId, origin: Vec3, shot: &Shot) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        area,
        origin + shot.probe,
        origin + shot.look_at,
        shot.pitch,
        shot.distance,
    );
}
