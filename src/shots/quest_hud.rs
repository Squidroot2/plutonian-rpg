use super::{
    COURTYARD_LOOK_TARGET, COURTYARD_SPOT, OutputDir, SETTLE_FRAMES, WORM_NEST_SURFACE_DISTANCE,
    WORM_NEST_SURFACE_PITCH, basin_world_point, capture_to, fail, place_player,
    runner::{DriverSystems, track},
    worm_nest_surface_target,
};
use crate::{
    camera::Orbit,
    campaign_sites,
    content::{Areas, ContentId},
    experience::{DiscoveredLocations, ExperienceNotice},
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
const WORM_NEST_LOCATION: ContentId = ContentId::new("worm_nest");
/// Frames between placement and capture: long enough for the camera, the
/// repositioned FPS counter, and the quest HUD to settle, short enough to
/// stay inside whichever experience notice window is open at capture —
/// the seeding's own, or the refreshed discovery notice's once the
/// seeding banners have drained past the seeding window.
const HUD_SETTLE_FRAMES: u8 = 12;

/// Progress through the tracked quest HUD and Rest quest selection captures.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    Settle(u8),
    WaitNotice,
    WaitCapture(Entity),
    SelectRest,
    SettleLog(u8),
    WaitLogCapture(Entity),
}

/// Installs the quest HUD driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(SystemParam)]
struct Drive<'w, 's> {
    step: ResMut<'w, Step>,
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
    areas: Res<'w, Areas>,
    spatial: SpatialQuery<'w, 's>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static DiscoveredLocations,
        ),
    >,
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut drive: Drive) {
    match *drive.step {
        Step::WaitPlaying => {
            seed(&mut drive);
            *drive.step = Step::Settle(HUD_SETTLE_FRAMES);
        }
        Step::Settle(frames) if frames > 0 => {
            *drive.step = Step::Settle(frames - 1);
        }
        Step::Settle(_)
            if drive.quest_banners.is_empty() && drive.quest_banner_queue.is_empty() =>
        {
            if drive.notice.text.is_none() {
                // The seeding banners outlast the notice the seeding
                // opened. Rediscovering the Worm Nest through the
                // ordinary discovery award reopens a notice window
                // with no banners left to wait out. The award only
                // fires on first discovery, so once the location is
                // recorded a lapsed notice cannot be reopened: fail
                // here rather than wait in `WaitNotice` for a notice
                // that can never arrive.
                if drive.player.4.0.contains(&WORM_NEST_LOCATION) {
                    fail(
                        &mut drive.exit,
                        format_args!(
                            "Quest HUD capture needs an XP notice, but the Worm Nest discovery refresh already fired and its notice expired"
                        ),
                    );
                    return;
                }
                refresh_notice(&mut drive);
                *drive.step = Step::WaitNotice;
            } else {
                inspect(&drive);
                let entity = capture_to(&mut drive.commands, &drive.out.0, CAPTURE_FILE);
                *drive.step = Step::WaitCapture(entity);
            }
        }
        Step::WaitNotice => {
            if drive.notice.text.is_none() {
                return;
            }
            place_courtyard(&mut drive);
            *drive.step = Step::Settle(HUD_SETTLE_FRAMES);
        }
        // Let the reward overlays clear before opening the journal over the courtyard.
        Step::WaitCapture(entity)
            if !drive.captures.contains(entity)
                && drive.notice.text.is_none()
                && drive.banners.is_empty()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty() =>
        {
            drive.keys.press(KeyCode::KeyL);
            *drive.step = Step::SelectRest;
        }
        Step::SelectRest => {
            drive.keys.release(KeyCode::KeyL);
            if !drive.menu.is_on(MenuTab::Quest) {
                return;
            }
            if drive.selection.selected() == Some(REST_BEFORE_THE_RELAY) {
                *drive.step = Step::SettleLog(SETTLE_FRAMES);
            } else if let Some((row, _)) = drive
                .rows
                .iter()
                .find(|(_, row)| row.id == REST_BEFORE_THE_RELAY)
            {
                drive.commands.trigger(pointer_click(row));
            }
        }
        Step::SettleLog(frames) if frames > 0 => {
            *drive.step = Step::SettleLog(frames - 1);
        }
        Step::SettleLog(0) => {
            let entity = capture_to(&mut drive.commands, &drive.out.0, "nivalis-rest.png");
            *drive.step = Step::WaitLogCapture(entity);
        }
        Step::WaitLogCapture(entity) if !drive.captures.contains(entity) => {
            println!("QUEST HUD CAPTURE PASS");
            drive.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// Stand the player in the Nivalis courtyard, framing the beacon.
fn place_courtyard(drive: &mut Drive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform, _) = &mut *drive.player;
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        basin_world_point(&drive.areas, COURTYARD_SPOT),
        basin_world_point(&drive.areas, COURTYARD_LOOK_TARGET),
        0.14,
        5.5,
    );
}

/// Stand the player on the Worm Nest surface ledge, inside the
/// location's discovery radius. The journal already synced this
/// discovery in [`seed`], so the production discovery award opens
/// a notice without starting another quest banner.
fn refresh_notice(drive: &mut Drive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform, _) = &mut *drive.player;
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        campaign_sites::worm_nest_return_probe(&drive.areas),
        worm_nest_surface_target(&drive.areas),
        WORM_NEST_SURFACE_PITCH,
        WORM_NEST_SURFACE_DISTANCE,
    );
}

/// Seed three tracked quests through the ordinary journal actions: the
/// Worm Nest track joins The Last Light, then completing The Last Light
/// awards its XP (opening the experience notice) and auto-tracks Old
/// Relay and Rest Before the Relay, leaving three tracked pairs. The FPS
/// counter moves top-right so the capture covers its readable corner too.
fn seed(drive: &mut Drive) {
    place_courtyard(drive);
    *drive.fps = FpsPosition::TopRight;
    let journal = drive.journal.bypass_change_detection();
    journal.sync_discovered_locations([WORM_NEST_LOCATION]);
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
        "the capture must show an XP notice alongside the tracked quests"
    );
}
