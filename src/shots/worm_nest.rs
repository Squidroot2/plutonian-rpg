use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, place_player};
use crate::{
    camera::{FollowCamera, Orbit},
    dungeon::{DungeonTarget, UseDungeonTarget},
    interaction::pointer_click,
    player::{Dodge, Player},
    quest::WORM_NEST,
    smoke::inventory::click,
    ui::{
        menu_ui::{MenuTab, PlayerMenu},
        quest_ui::{QuestRow, QuestSelection},
    },
    world::Area,
    worm_nest::{
        BROODMOTHER_ANCHOR_LOCAL, GALLERY_CENTER_LOCAL, INTERIOR_EXIT_LOCAL,
        INTERIOR_LANDING_LOCAL, ORIGIN, REVEAL_POINT_LOCAL, SURFACE_ENTRANCE, SURFACE_RETURN_LEDGE,
        VAULTED_CAVERN_CENTER_LOCAL,
    },
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const SHOTS: [(&str, Area, Vec3, Vec3, f32, f32); 5] = [
    (
        "worm-nest-surface-entrance.png",
        Area::Surface,
        Vec3::new(SURFACE_RETURN_LEDGE.x, 4.0, SURFACE_RETURN_LEDGE.z),
        Vec3::new(SURFACE_ENTRANCE.x, 0.6, SURFACE_ENTRANCE.z),
        0.28,
        4.6,
    ),
    (
        "worm-nest-vestibule.png",
        Area::WormNest,
        Vec3::new(
            ORIGIN.x + INTERIOR_LANDING_LOCAL.x,
            ORIGIN.y + 3.0,
            ORIGIN.z + INTERIOR_LANDING_LOCAL.z,
        ),
        Vec3::new(ORIGIN.x, ORIGIN.y + 1.4, ORIGIN.z - 12.0),
        0.18,
        3.0,
    ),
    (
        "worm-nest-gallery.png",
        Area::WormNest,
        Vec3::new(
            ORIGIN.x + GALLERY_CENTER_LOCAL.x,
            ORIGIN.y + 3.0,
            ORIGIN.z + GALLERY_CENTER_LOCAL.z + 4.0,
        ),
        Vec3::new(ORIGIN.x + 1.2, ORIGIN.y + 1.4, ORIGIN.z - 25.0),
        0.18,
        3.6,
    ),
    (
        "worm-nest-vaulted.png",
        Area::WormNest,
        Vec3::new(
            ORIGIN.x + VAULTED_CAVERN_CENTER_LOCAL.x + 4.0,
            ORIGIN.y + 3.0,
            ORIGIN.z + VAULTED_CAVERN_CENTER_LOCAL.z + 4.0,
        ),
        Vec3::new(ORIGIN.x - 5.0, ORIGIN.y + 2.4, ORIGIN.z - 34.0),
        0.16,
        5.5,
    ),
    (
        "worm-nest-brood-reveal.png",
        Area::WormNest,
        Vec3::new(
            ORIGIN.x + REVEAL_POINT_LOCAL.x,
            ORIGIN.y + 3.0,
            ORIGIN.z + REVEAL_POINT_LOCAL.z - 2.5,
        ),
        Vec3::new(
            ORIGIN.x + BROODMOTHER_ANCHOR_LOCAL.x,
            ORIGIN.y + 2.4,
            ORIGIN.z + BROODMOTHER_ANCHOR_LOCAL.z,
        ),
        0.18,
        3.2,
    ),
];

const ESCAPE_SPOT: Vec3 = Vec3::new(
    ORIGIN.x + INTERIOR_EXIT_LOCAL.x,
    ORIGIN.y + 3.0,
    ORIGIN.z + INTERIOR_EXIT_LOCAL.z - 1.8,
);
const ESCAPE_TARGET: Vec3 = Vec3::new(
    ORIGIN.x + INTERIOR_EXIT_LOCAL.x,
    ORIGIN.y + 1.2,
    ORIGIN.z + INTERIOR_EXIT_LOCAL.z,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
    WaitDescend,
    OpenQuestLog,
    SettleQuestLog(u8),
    WaitQuestLogCapture(Entity),
    CloseQuestLog,
    SettleEscape(u8),
    WaitEscapeCapture(Entity),
}

#[derive(SystemParam)]
pub(super) struct WormNestShotDrive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    menu: Res<'w, PlayerMenu>,
    selection: Res<'w, QuestSelection>,
    tabs: Query<'w, 's, (Entity, &'static MenuTab)>,
    rows: Query<'w, 's, (Entity, &'static QuestRow)>,
    windows: Query<'w, 's, Entity, With<Window>>,
    cameras: Query<'w, 's, Entity, With<FollowCamera>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    targets: Query<'w, 's, (Entity, &'static DungeonTarget)>,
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

pub(super) fn drive(mut drive: WormNestShotDrive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    match *drive.step {
        ShotStep::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            place_shot(&mut drive, &filter, 0);
            *drive.step = ShotStep::WormNest(Step::Settle {
                index: 0,
                remaining: SETTLE_FRAMES,
            });
        }
        ShotStep::WormNest(Step::Settle { index, remaining }) if remaining > 0 => {
            *drive.step = ShotStep::WormNest(Step::Settle {
                index,
                remaining: remaining - 1,
            });
        }
        ShotStep::WormNest(Step::Settle {
            index,
            remaining: 0,
        }) => {
            let entity = capture_to(&mut drive.commands, &drive.out_dir.0, SHOTS[index].0);
            *drive.step = ShotStep::WormNest(Step::WaitCapture { index, entity });
        }
        ShotStep::WormNest(Step::WaitCapture { index, entity })
            if drive.captures.get(entity).is_err() =>
        {
            advance_after_room(&mut drive, &filter, index);
        }
        ShotStep::WormNest(Step::WaitDescend)
            if drive.player.1.area == Area::WormNest && drive.player.1.grounded =>
        {
            place_shot(&mut drive, &filter, 1);
            *drive.step = ShotStep::WormNest(Step::Settle {
                index: 1,
                remaining: SETTLE_FRAMES,
            });
        }
        _ => drive_quest_and_escape(&mut drive, &filter),
    }
}

fn advance_after_room(drive: &mut WormNestShotDrive, filter: &SpatialQueryFilter, index: usize) {
    if index == 0 {
        let entrance = drive
            .targets
            .iter()
            .find_map(|(entity, target)| {
                (*target == DungeonTarget::WormNestEntrance).then_some(entity)
            })
            .expect("the Surface cove has its entrance");
        drive.commands.trigger(UseDungeonTarget(entrance));
        *drive.step = ShotStep::WormNest(Step::WaitDescend);
    } else if index + 1 < SHOTS.len() {
        let next = index + 1;
        place_shot(drive, filter, next);
        *drive.step = ShotStep::WormNest(Step::Settle {
            index: next,
            remaining: SETTLE_FRAMES,
        });
    } else {
        drive.keys.press(KeyCode::Tab);
        *drive.step = ShotStep::WormNest(Step::OpenQuestLog);
    }
}

fn drive_quest_and_escape(drive: &mut WormNestShotDrive, filter: &SpatialQueryFilter) {
    match *drive.step {
        ShotStep::WormNest(Step::OpenQuestLog) => open_and_select_worm_nest_quest(drive),
        ShotStep::WormNest(Step::SettleQuestLog(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::WormNest(Step::SettleQuestLog(remaining - 1));
        }
        ShotStep::WormNest(Step::SettleQuestLog(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "worm-nest-quest-log.png",
            );
            *drive.step = ShotStep::WormNest(Step::WaitQuestLogCapture(entity));
        }
        ShotStep::WormNest(Step::WaitQuestLogCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            drive.keys.press(KeyCode::Tab);
            *drive.step = ShotStep::WormNest(Step::CloseQuestLog);
        }
        ShotStep::WormNest(Step::CloseQuestLog) => {
            drive.keys.release(KeyCode::Tab);
            if !drive.menu.is_open() {
                let (_, player, dodge, transform) = &mut *drive.player;
                place_player(
                    &drive.spatial,
                    filter,
                    player,
                    dodge,
                    transform,
                    &mut drive.orbit,
                    Area::WormNest,
                    ESCAPE_SPOT,
                    ESCAPE_TARGET,
                    0.12,
                    3.4,
                );
                *drive.step = ShotStep::WormNest(Step::SettleEscape(SETTLE_FRAMES));
            }
        }
        ShotStep::WormNest(Step::SettleEscape(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::WormNest(Step::SettleEscape(remaining - 1));
        }
        ShotStep::WormNest(Step::SettleEscape(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "worm-nest-escape-route.png",
            );
            *drive.step = ShotStep::WormNest(Step::WaitEscapeCapture(entity));
        }
        ShotStep::WormNest(Step::WaitEscapeCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            drive.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn open_and_select_worm_nest_quest(drive: &mut WormNestShotDrive) {
    drive.keys.release(KeyCode::Tab);
    if !drive.menu.is_open() {
        return;
    }
    let (Ok(window), Ok(camera)) = (drive.windows.single(), drive.cameras.single()) else {
        return;
    };
    if !drive.menu.is_on(MenuTab::Quest) {
        click(
            &mut drive.commands,
            MenuTab::Quest,
            &drive.tabs,
            window,
            camera,
        );
        return;
    }
    if drive.selection.selected() != Some(WORM_NEST)
        && let Some((row, _)) = drive.rows.iter().find(|(_, row)| row.id == WORM_NEST)
    {
        drive.commands.trigger(pointer_click(row, window, camera));
        return;
    }
    if drive.selection.selected() == Some(WORM_NEST) {
        *drive.step = ShotStep::WormNest(Step::SettleQuestLog(SETTLE_FRAMES));
    }
}

fn place_shot(drive: &mut WormNestShotDrive, filter: &SpatialQueryFilter, index: usize) {
    let (_, area, spot, target, pitch, distance) = SHOTS[index];
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        area,
        spot,
        target,
        pitch,
        distance,
    );
}
