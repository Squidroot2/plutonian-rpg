use super::{
    COURTYARD_LOOK_TARGET, COURTYARD_SPOT, OutputDir, SETTLE_FRAMES, ShotStep, capture_to,
    place_player,
};
use crate::{
    camera::Orbit,
    experience::ExperienceNotice,
    interaction::pointer_click,
    player::{Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    quest::{
        FactCatalog, FactId, MAX_TRACKED_QUESTS, QuestAction, QuestJournal, REST_BEFORE_THE_RELAY,
    },
    ui::{
        level_up::LevelBanner,
        quest_banner::{QuestBanner, QuestBannerQueue},
        quest_hud::tracked_pairs,
        quest_ui::{QuestRow, QuestSelection},
        settings::FpsPosition,
    },
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const CAPTURE_FILE: &str = "tracked-quest-hud.png";
/// Frames between seeding and capture: long enough for the camera, the
/// repositioned FPS counter, and the quest HUD to settle, short enough to
/// stay inside the experience notice window the seeding opens.
const HUD_SETTLE_FRAMES: u8 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Settle(u8),
    WaitCapture(Entity),
    SelectRest,
    SettleLog(u8),
    WaitLogCapture(Entity),
}

#[derive(SystemParam)]
pub(super) struct Drive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    out: Res<'w, OutputDir>,
    orbit: ResMut<'w, Orbit>,
    journal: ResMut<'w, QuestJournal>,
    facts: Res<'w, FactCatalog>,
    notice: Res<'w, ExperienceNotice>,
    banners: Query<'w, 's, (), With<LevelBanner>>,
    quest_banners: Query<'w, 's, (), With<QuestBanner>>,
    quest_banner_queue: Res<'w, QuestBannerQueue>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    menu: Res<'w, PlayerMenu>,
    selection: Res<'w, QuestSelection>,
    rows: Query<'w, 's, (Entity, &'static QuestRow)>,
    fps: ResMut<'w, FpsPosition>,
    spatial: SpatialQuery<'w, 's>,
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
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn drive(mut drive: Drive) {
    match *drive.step {
        ShotStep::WaitPlaying => {
            seed(&mut drive);
            *drive.step = ShotStep::QuestHud(Step::Settle(HUD_SETTLE_FRAMES));
        }
        ShotStep::QuestHud(Step::Settle(frames)) if frames > 0 => {
            *drive.step = ShotStep::QuestHud(Step::Settle(frames - 1));
        }
        ShotStep::QuestHud(Step::Settle(_))
            if drive.quest_banners.is_empty() && drive.quest_banner_queue.is_empty() =>
        {
            inspect(&drive);
            let entity = capture_to(&mut drive.commands, &drive.out.0, CAPTURE_FILE);
            *drive.step = ShotStep::QuestHud(Step::WaitCapture(entity));
        }
        // Let the reward overlays clear before opening the journal over the courtyard.
        ShotStep::QuestHud(Step::WaitCapture(entity))
            if !drive.captures.contains(entity)
                && drive.notice.text.is_none()
                && drive.banners.is_empty()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty() =>
        {
            drive.keys.press(KeyCode::KeyL);
            *drive.step = ShotStep::QuestHud(Step::SelectRest);
        }
        ShotStep::QuestHud(Step::SelectRest) => {
            drive.keys.release(KeyCode::KeyL);
            if !drive.menu.is_on(MenuTab::Quest) {
                return;
            }
            if drive.selection.selected() == Some(REST_BEFORE_THE_RELAY) {
                *drive.step = ShotStep::QuestHud(Step::SettleLog(SETTLE_FRAMES));
            } else if let Some((row, _)) = drive
                .rows
                .iter()
                .find(|(_, row)| row.id == REST_BEFORE_THE_RELAY)
            {
                drive.commands.trigger(pointer_click(row));
            }
        }
        ShotStep::QuestHud(Step::SettleLog(frames)) if frames > 0 => {
            *drive.step = ShotStep::QuestHud(Step::SettleLog(frames - 1));
        }
        ShotStep::QuestHud(Step::SettleLog(0)) => {
            let entity = capture_to(&mut drive.commands, &drive.out.0, "nivalis-rest.png");
            *drive.step = ShotStep::QuestHud(Step::WaitLogCapture(entity));
        }
        ShotStep::QuestHud(Step::WaitLogCapture(entity)) if !drive.captures.contains(entity) => {
            println!("QUEST HUD CAPTURE PASS");
            drive.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// Seed three tracked quests through the ordinary journal actions: the
/// Worm Nest track joins The Last Light, then completing The Last Light
/// awards its XP (opening the experience notice) and auto-tracks Old
/// Relay and Rest Before the Relay, leaving three tracked pairs. The FPS
/// counter moves top-right so the capture covers its readable corner too.
fn seed(drive: &mut Drive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        COURTYARD_SPOT,
        COURTYARD_LOOK_TARGET,
        0.14,
        5.5,
    );
    *drive.fps = FpsPosition::TopRight;
    let journal = drive.journal.bypass_change_detection();
    journal.sync_discovered_locations([crate::content::ContentId::new("worm_nest")]);
    journal
        .record_declared_fact(&drive.facts, crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    journal.record(QuestAction::RecoveredCore);
    journal
        .record_declared_fact(&drive.facts, FactId::new("returned_beacon_core"))
        .expect("shipped fact");
}

fn inspect(drive: &Drive) {
    assert_eq!(
        tracked_pairs(&drive.journal).len(),
        MAX_TRACKED_QUESTS,
        "the seeded journal must track three quests for the HUD capture"
    );
    assert!(
        drive.notice.text.is_some(),
        "the seeded Last Light completion must leave an XP notice for the capture"
    );
}
