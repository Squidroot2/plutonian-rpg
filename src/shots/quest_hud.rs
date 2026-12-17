use super::{COURTYARD_LOOK_TARGET, COURTYARD_SPOT, OutputDir, ShotStep, capture_to, place_player};
use crate::{
    camera::Orbit,
    experience::ExperienceNotice,
    player::{Dodge, Player},
    quest::{MAX_TRACKED_QUESTS, QuestAction, QuestJournal},
    ui::{quest_hud::tracked_pairs, settings::FpsPosition},
    world::Area,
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
}

#[derive(SystemParam)]
pub(super) struct Drive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    out: Res<'w, OutputDir>,
    orbit: ResMut<'w, Orbit>,
    journal: ResMut<'w, QuestJournal>,
    notice: Res<'w, ExperienceNotice>,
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
        ShotStep::QuestHud(Step::Settle(_)) => {
            inspect(&drive);
            let entity = capture_to(&mut drive.commands, &drive.out.0, CAPTURE_FILE);
            *drive.step = ShotStep::QuestHud(Step::WaitCapture(entity));
        }
        ShotStep::QuestHud(Step::WaitCapture(entity)) if drive.captures.get(entity).is_err() => {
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
        Area::Surface,
        COURTYARD_SPOT,
        COURTYARD_LOOK_TARGET,
        0.14,
        5.5,
    );
    *drive.fps = FpsPosition::TopRight;
    let journal = drive.journal.bypass_change_detection();
    for action in [
        QuestAction::DiscoveredWormNest,
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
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
