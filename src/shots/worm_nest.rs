use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, place_player};
use crate::{
    camera::Orbit,
    campaign_sites,
    content::{Areas, world_point},
    desktop_automation::click,
    dungeon::{PortalMouth, UseDungeonTarget},
    interaction::pointer_click,
    player::{Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    quest::WORM_NEST,
    ui::quest_ui::{QuestRow, QuestSelection},
    world::AreaId,
    worm_nest::{
        BROODMOTHER_ANCHOR_LOCAL, GALLERY_CENTER_LOCAL, INTERIOR_EXIT_LOCAL,
        INTERIOR_LANDING_LOCAL, REVEAL_POINT_LOCAL, VAULTED_CAVERN_CENTER_LOCAL,
    },
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

/// Height of the surface aim point above the Basin burrow mouth anchor.
const SURFACE_AIM_HEIGHT_M: f32 = 0.6;

fn shots(areas: &Areas) -> [(&'static str, AreaId, Vec3, Vec3, f32, f32); 5] {
    [
        (
            "worm-nest-surface-entrance.png",
            AreaId::NivalisBasin,
            campaign_sites::worm_nest_return_probe(areas),
            campaign_sites::worm_nest_entrance(areas) + Vec3::Y * SURFACE_AIM_HEIGHT_M,
            0.28,
            4.6,
        ),
        (
            "worm-nest-vestibule.png",
            AreaId::WormNest,
            Vec3::new(INTERIOR_LANDING_LOCAL.x, 3.0, INTERIOR_LANDING_LOCAL.z),
            Vec3::new(0.0, 1.4, -12.0),
            0.18,
            3.0,
        ),
        (
            "worm-nest-gallery.png",
            AreaId::WormNest,
            Vec3::new(GALLERY_CENTER_LOCAL.x, 3.0, GALLERY_CENTER_LOCAL.z + 4.0),
            Vec3::new(1.2, 1.4, -25.0),
            0.18,
            3.6,
        ),
        (
            "worm-nest-vaulted.png",
            AreaId::WormNest,
            Vec3::new(
                VAULTED_CAVERN_CENTER_LOCAL.x + 4.0,
                3.0,
                VAULTED_CAVERN_CENTER_LOCAL.z + 4.0,
            ),
            Vec3::new(-5.0, 2.4, -34.0),
            0.16,
            5.5,
        ),
        (
            "worm-nest-brood-reveal.png",
            AreaId::WormNest,
            Vec3::new(REVEAL_POINT_LOCAL.x, 3.0, REVEAL_POINT_LOCAL.z - 2.5),
            Vec3::new(BROODMOTHER_ANCHOR_LOCAL.x, 2.4, BROODMOTHER_ANCHOR_LOCAL.z),
            0.18,
            3.2,
        ),
    ]
}

/// Escape-route camera in Worm Nest local metres.
const ESCAPE_SPOT: Vec3 = Vec3::new(INTERIOR_EXIT_LOCAL.x, 3.0, INTERIOR_EXIT_LOCAL.z - 1.8);
/// Escape-route look point in Worm Nest local metres.
const ESCAPE_TARGET: Vec3 = Vec3::new(INTERIOR_EXIT_LOCAL.x, 1.2, INTERIOR_EXIT_LOCAL.z);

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
    areas: Res<'w, Areas>,
    menu: Res<'w, PlayerMenu>,
    selection: Res<'w, QuestSelection>,
    tabs: Query<'w, 's, (Entity, &'static MenuTab)>,
    rows: Query<'w, 's, (Entity, &'static QuestRow)>,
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
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                shots(&drive.areas)[index].0,
            );
            *drive.step = ShotStep::WormNest(Step::WaitCapture { index, entity });
        }
        ShotStep::WormNest(Step::WaitCapture { index, entity })
            if drive.captures.get(entity).is_err() =>
        {
            advance_after_room(&mut drive, &filter, index);
        }
        ShotStep::WormNest(Step::WaitDescend)
            if drive.player.1.area == AreaId::WormNest && drive.player.1.grounded =>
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
                (target.key.as_str() == "worm_nest_entrance").then_some(entity)
            })
            .expect("the Nivalis Basin cove has its entrance");
        drive.commands.trigger(UseDungeonTarget(entrance));
        *drive.step = ShotStep::WormNest(Step::WaitDescend);
    } else if index + 1 < shots(&drive.areas).len() {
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
                let spot = crate::content::world_point(&drive.areas, AreaId::WormNest, ESCAPE_SPOT);
                let target =
                    crate::content::world_point(&drive.areas, AreaId::WormNest, ESCAPE_TARGET);
                let (_, player, dodge, transform) = &mut *drive.player;
                place_player(
                    &drive.spatial,
                    filter,
                    player,
                    dodge,
                    transform,
                    &mut drive.orbit,
                    AreaId::WormNest,
                    spot,
                    target,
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
    if !drive.menu.is_on(MenuTab::Quest) {
        click(&mut drive.commands, MenuTab::Quest, &drive.tabs);
        return;
    }
    if drive.selection.selected() != Some(WORM_NEST)
        && let Some((row, _)) = drive.rows.iter().find(|(_, row)| row.id == WORM_NEST)
    {
        drive.commands.trigger(pointer_click(row));
        return;
    }
    if drive.selection.selected() == Some(WORM_NEST) {
        *drive.step = ShotStep::WormNest(Step::SettleQuestLog(SETTLE_FRAMES));
    }
}

fn place_shot(drive: &mut WormNestShotDrive, filter: &SpatialQueryFilter, index: usize) {
    let (_, area, spot, target, pitch, distance) = shots(&drive.areas)[index];
    // The surface shot already resolved its probe and target in world space;
    // interior shots are in Worm Nest local metres.
    let (spot, target) = if area == AreaId::WormNest {
        (
            world_point(&drive.areas, area, spot),
            world_point(&drive.areas, area, target),
        )
    } else {
        (spot, target)
    };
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
