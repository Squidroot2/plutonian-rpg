//! The default documentation tour: the world drive from the tent bed
//! through the Nemi dialogue, character menu, caverns, overlooks and
//! approaches to the inn common room.
//!
//! Title, creation and profession captures stay in [`super::startup`];
//! this driver starts once startup hands off to play.

use super::{
    COURTYARD_LOOK_TARGET, COURTYARD_SPOT, NEMI_APPROACH_SPOT, OutputDir, SETTLE_FRAMES,
    basin_world_point, capture_to, place_player, runner::DriverSystems, tent_bed_anchor,
};
use crate::{
    camera::{FollowCamera, Orbit},
    cave::CHAMBER_FLOOR_Y,
    content::Locations,
    desktop_automation::click,
    dialogue::Dialogue,
    interaction::{InteractionTarget, Nearby},
    player::{Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    world::{AreaId, WorldLayout, WorldSite},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

/// Long enough for the camera to ease onto a speaker before the capture.
const CONVERSATION_SETTLE_FRAMES: u8 = 30;

const CAVERN_CHAMBER_SPOT: Vec3 = Vec3::new(6.4, CHAMBER_FLOOR_Y + 3.0, 130.0);
const CAVERN_LOOK_TARGET: Vec3 = Vec3::new(4.6, CHAMBER_FLOOR_Y + 1.5, 124.4);

/// Progress through the documentation tour, from the tent bed to the
/// inn common room.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
enum Step {
    WaitPlaying,
    SettleTent(u8),
    WaitTentCapture(Entity),
    SettleCourtyard(u8),
    WaitCourtyardCapture(Entity),
    ApproachNemi(u8),
    WaitNemiDialogue,
    SettleNemiDialogue(u8),
    WaitNemiDialogueCapture(Entity),
    CloseNemiDialogue,
    OpenPlayerMenu,
    SettleCharacterMenu(u8),
    WaitCharacterMenuCapture(Entity),
    CloseCharacterMenu,
    SettleCavern(u8),
    WaitCavernCapture(Entity),
    SettleLookout(u8),
    WaitLookoutCapture(Entity),
    SettleLight(u8),
    WaitLightCapture(Entity),
    SettleAuditor(u8),
    WaitAuditorCapture(Entity),
    CloseAuditor,
    SettleTrail(u8),
    WaitTrailCapture(Entity),
    SettleInn(u8),
    WaitInnCapture(Entity),
    SettleCommonRoom(u8),
    WaitCommonRoomCapture(Entity),
    SettleApproach(usize, u8),
    WaitApproachCapture(usize, Entity),
}

/// Installs the documentation driver and its typed progress.
pub(super) fn install(app: &mut App) {
    super::runner::track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive_world.in_set(DriverSystems::PlayingInput));
}

#[derive(SystemParam)]
struct WorldDrive<'w, 's> {
    out_dir: Res<'w, OutputDir>,
    step: ResMut<'w, Step>,
    orbit: ResMut<'w, Orbit>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    dialogue: Res<'w, Dialogue>,
    notice: Res<'w, crate::experience::ExperienceNotice>,
    level_banners: Query<'w, 's, (), With<crate::ui::level_up::LevelBanner>>,
    quest_banners: Query<'w, 's, (), With<crate::ui::quest_banner::QuestBanner>>,
    quest_banner_queue: Res<'w, crate::ui::quest_banner::QuestBannerQueue>,
    nearby: Res<'w, Nearby>,
    menu: Res<'w, PlayerMenu>,
    spatial: SpatialQuery<'w, 's>,
    locations: Res<'w, Locations>,
    areas: Res<'w, plutonian_game::content::Areas>,
    tabs: Query<'w, 's, (Entity, &'static MenuTab)>,
    cameras: Query<'w, 's, &'static mut Projection, With<FollowCamera>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Transform,
            &'static mut Player,
            &'static mut Dodge,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive_world(mut drive: WorldDrive) {
    let Ok((player_entity, mut transform, mut player, mut dodge)) = drive.player.single_mut()
    else {
        return;
    };
    let filter = SpatialQueryFilter::from_excluded_entities([player_entity]);
    match *drive.step {
        Step::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            let delta = tent_bed_anchor(&drive.areas) - transform.translation;
            drive.orbit.yaw = (-delta.x).atan2(-delta.z) + 0.35;
            drive.orbit.pitch = 0.28;
            drive.orbit.distance = 3.2;
            *drive.step = Step::SettleTent(SETTLE_FRAMES);
        }
        Step::SettleTent(remaining) => {
            settle_or_capture(
                &mut drive,
                remaining,
                "tent-bed.png",
                Step::SettleTent,
                Step::WaitTentCapture,
            );
        }
        Step::WaitTentCapture(entity) if drive.captures.get(entity).is_err() => {
            place_player(
                &drive.spatial,
                &filter,
                &mut player,
                &mut dodge,
                &mut transform,
                &mut drive.orbit,
                AreaId::NivalisBasin,
                basin_world_point(&drive.areas, COURTYARD_SPOT),
                basin_world_point(&drive.areas, COURTYARD_LOOK_TARGET),
                0.14,
                5.5,
            );
            *drive.step = Step::SettleCourtyard(SETTLE_FRAMES);
        }
        Step::SettleCourtyard(remaining) => {
            if drive.dialogue.is_open() {
                drive.keys.press(KeyCode::Escape);
                *drive.step = Step::SettleCourtyard(SETTLE_FRAMES);
                return;
            }
            drive.keys.release(KeyCode::Escape);
            settle_or_capture(
                &mut drive,
                remaining,
                "nivalis-courtyard.png",
                Step::SettleCourtyard,
                Step::WaitCourtyardCapture,
            );
        }
        Step::WaitCourtyardCapture(entity) if drive.captures.get(entity).is_err() => {
            let nemi = WorldLayout::Campaign.spawn_point(&drive.areas, WorldSite::Keeper);
            place_player(
                &drive.spatial,
                &filter,
                &mut player,
                &mut dodge,
                &mut transform,
                &mut drive.orbit,
                AreaId::NivalisBasin,
                basin_world_point(&drive.areas, NEMI_APPROACH_SPOT),
                nemi,
                0.18,
                3.8,
            );
            drive.orbit.yaw += 0.30;
            *drive.step = Step::ApproachNemi(SETTLE_FRAMES);
        }
        Step::CloseCharacterMenu => {
            drive.keys.release(KeyCode::Tab);
            if !drive.menu.is_open() {
                place_player(
                    &drive.spatial,
                    &filter,
                    &mut player,
                    &mut dodge,
                    &mut transform,
                    &mut drive.orbit,
                    AreaId::NivalisBasin,
                    basin_world_point(&drive.areas, CAVERN_CHAMBER_SPOT),
                    basin_world_point(&drive.areas, CAVERN_LOOK_TARGET),
                    0.22,
                    5.0,
                );
                assert_eq!(
                    drive.locations.hud_label(
                        &drive.areas,
                        AreaId::NivalisBasin,
                        transform.translation.to_array()
                    ),
                    "HUSHCAP CAVERNS"
                );
                *drive.step = Step::SettleCavern(SETTLE_FRAMES);
            }
        }
        Step::SettleCavern(remaining) => {
            settle_or_capture(
                &mut drive,
                remaining,
                "hushcap-caverns.png",
                Step::SettleCavern,
                Step::WaitCavernCapture,
            );
        }
        _ => drive_landscapes(&mut drive),
    }
}

// Road to the overlook, then the Bat Cave from the wagon track through the vault.
const APPROACH_VIEWS: [(&str, f32, f32, f32, f32); 7] = [
    ("overlook-rim.png", -57.705, 50.127, 291.0, 0.12),
    ("overlook-fins.png", -66.671, 61.612, 314.0, 0.12),
    ("overlook-spur.png", -105.668, 77.450, 347.0, 0.12),
    ("overlook-waystone.png", -107.5, 89.0, 195.0, 0.12),
    ("bat-cave-road.png", -53.0, 205.0, 75.0, 0.08),
    ("bat-cave-threshold.png", -31.0, 200.0, 90.0, 0.05),
    ("bat-cave-chamber.png", -18.0, 200.0, 90.0, -0.08),
];

fn approach_view(drive: &mut WorldDrive, index: usize) -> (Vec3, Vec3, f32) {
    let (_, x, z, bearing, pitch) = APPROACH_VIEWS[index];
    let probe = basin_world_point(&drive.areas, Vec3::new(x, 3.0, z));
    let forward = Quat::from_rotation_y(-bearing.to_radians()) * Vec3::NEG_Z;
    *drive.step = Step::SettleApproach(index, SETTLE_FRAMES);
    (probe, probe + forward * 10.0, pitch)
}

// Take this view last so the wider lens only affects the interior.
fn common_room_view(drive: &mut WorldDrive) -> (Vec3, Vec3, f32) {
    let mut projection = drive.cameras.single_mut().expect("one follow camera");
    if let Projection::Perspective(lens) = projection.as_mut() {
        lens.fov = 76_f32.to_radians();
    }
    *drive.step = Step::SettleCommonRoom(SETTLE_FRAMES);
    (
        basin_world_point(&drive.areas, Vec3::new(-109.0, 0.5, 506.6)),
        crate::crossing::inn_auditor_post(&drive.areas),
        0.12,
    )
}

fn settle_approach(drive: &mut WorldDrive, index: usize, remaining: u8) {
    if drive.notice.text.is_some()
        || !drive.level_banners.is_empty()
        || !drive.quest_banners.is_empty()
        || !drive.quest_banner_queue.is_empty()
    {
        return;
    }
    if remaining > 0 {
        *drive.step = Step::SettleApproach(index, remaining - 1);
    } else {
        let entity = capture_to(
            &mut drive.commands,
            &drive.out_dir.0,
            APPROACH_VIEWS[index].0,
        );
        *drive.step = Step::WaitApproachCapture(index, entity);
    }
}

fn drive_landscapes(drive: &mut WorldDrive) {
    let (probe, target, pitch) = match *drive.step {
        Step::WaitCavernCapture(entity) if drive.captures.get(entity).is_err() => {
            *drive.step = Step::SettleLookout(SETTLE_FRAMES);
            (
                basin_world_point(&drive.areas, Vec3::new(-117.0, 18.0, 70.0)),
                basin_world_point(&drive.areas, Vec3::new(-114.0, 65.0, -100.0)),
                -0.14,
            )
        }
        Step::SettleLookout(remaining) => {
            if drive.notice.text.is_some()
                || !drive.quest_banners.is_empty()
                || !drive.quest_banner_queue.is_empty()
            {
                return;
            }
            return settle_or_capture(
                drive,
                remaining,
                "charon-overlook.png",
                Step::SettleLookout,
                Step::WaitLookoutCapture,
            );
        }
        Step::WaitLookoutCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.orbit.pitch = 0.22;
            *drive.step = Step::SettleLight(SETTLE_FRAMES);
            return;
        }
        Step::SettleLight(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "second-light.png",
                Step::SettleLight,
                Step::WaitLightCapture,
            );
        }
        Step::WaitLightCapture(entity) if drive.captures.get(entity).is_err() => {
            if drive.dialogue.selected_topic() == Some(crate::quest::AUDITOR_MEETING.key()) {
                *drive.step = Step::SettleAuditor(SETTLE_FRAMES);
            }
            return;
        }
        Step::SettleAuditor(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "auditor.png",
                Step::SettleAuditor,
                Step::WaitAuditorCapture,
            );
        }
        Step::WaitAuditorCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.keys.press(KeyCode::Escape);
            *drive.step = Step::CloseAuditor;
            return;
        }
        Step::CloseAuditor => {
            drive.keys.release(KeyCode::Escape);
            if drive.dialogue.is_open() {
                return;
            }
            *drive.step = Step::SettleTrail(SETTLE_FRAMES);
            (
                basin_world_point(&drive.areas, Vec3::new(2.5, 4.0, -26.0)),
                basin_world_point(&drive.areas, Vec3::new(1.0, 2.0, -50.0)),
                -0.045,
            )
        }
        Step::SettleTrail(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "north-trail.png",
                Step::SettleTrail,
                Step::WaitTrailCapture,
            );
        }
        Step::WaitTrailCapture(entity) if drive.captures.get(entity).is_err() => {
            let inn = drive
                .locations
                .locations
                .iter()
                .find(|location| location.id == crate::content::ContentId::new("inn"))
                .expect("shipped inn");
            let entrance = Vec3::from(inn.position_world(&drive.areas).expect("inn center"));
            *drive.step = Step::SettleInn(SETTLE_FRAMES);
            (entrance + Vec3::new(0.0, 4.0, -14.0), entrance, 0.08)
        }
        Step::SettleInn(remaining) => {
            if drive.notice.text.is_some()
                || !drive.quest_banners.is_empty()
                || !drive.quest_banner_queue.is_empty()
            {
                return;
            }
            return settle_or_capture(
                drive,
                remaining,
                "crossing-inn.png",
                Step::SettleInn,
                Step::WaitInnCapture,
            );
        }
        Step::WaitInnCapture(entity) if drive.captures.get(entity).is_err() => {
            approach_view(drive, 0)
        }
        Step::SettleCommonRoom(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "inn-common-room.png",
                Step::SettleCommonRoom,
                Step::WaitCommonRoomCapture,
            );
        }
        Step::WaitCommonRoomCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.exit.write(AppExit::Success);
            return;
        }
        Step::SettleApproach(index, remaining) => {
            return settle_approach(drive, index, remaining);
        }
        Step::WaitApproachCapture(index, entity) if drive.captures.get(entity).is_err() => {
            if index + 1 == APPROACH_VIEWS.len() {
                common_room_view(drive)
            } else {
                approach_view(drive, index + 1)
            }
        }
        _ => return drive_ui_steps(drive),
    };
    let Ok((entity, mut transform, mut player, mut dodge)) = drive.player.single_mut() else {
        return;
    };
    place_player(
        &drive.spatial,
        &SpatialQueryFilter::from_excluded_entities([entity]),
        &mut player,
        &mut dodge,
        &mut transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        probe,
        target,
        pitch,
        7.5,
    );
}

fn settle_or_capture(
    drive: &mut WorldDrive,
    remaining: u8,
    filename: &str,
    next_settle: fn(u8) -> Step,
    next_wait: fn(Entity) -> Step,
) {
    if remaining > 0 {
        *drive.step = next_settle(remaining - 1);
    } else {
        let entity = capture_to(&mut drive.commands, &drive.out_dir.0, filename);
        *drive.step = next_wait(entity);
    }
}

fn drive_ui_steps(drive: &mut WorldDrive) {
    match *drive.step {
        Step::ApproachNemi(remaining) => {
            if remaining > 0 {
                *drive.step = Step::ApproachNemi(remaining - 1);
            } else if drive.dialogue.is_open() {
                *drive.step = Step::WaitNemiDialogue;
            } else if matches!(drive.nearby.0, Some((_, InteractionTarget::Talk))) {
                drive.keys.press(KeyCode::KeyE);
                *drive.step = Step::WaitNemiDialogue;
            }
        }
        Step::WaitNemiDialogue => {
            drive.keys.release(KeyCode::KeyE);
            if drive.dialogue.is_open() {
                *drive.step = Step::SettleNemiDialogue(CONVERSATION_SETTLE_FRAMES);
            }
        }
        Step::SettleNemiDialogue(remaining) => {
            if drive.dialogue.is_open() {
                settle_or_capture(
                    drive,
                    remaining,
                    "nemi-dialogue.png",
                    Step::SettleNemiDialogue,
                    Step::WaitNemiDialogueCapture,
                );
            }
        }
        Step::WaitNemiDialogueCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.keys.press(KeyCode::Escape);
            *drive.step = Step::CloseNemiDialogue;
        }
        Step::CloseNemiDialogue => {
            drive.keys.release(KeyCode::Escape);
            if !drive.dialogue.is_open() {
                drive.keys.press(KeyCode::Tab);
                *drive.step = Step::OpenPlayerMenu;
            }
        }
        Step::OpenPlayerMenu => {
            drive.keys.release(KeyCode::Tab);
            if drive.menu.is_open() {
                click(&mut drive.commands, MenuTab::Character, &drive.tabs);
                *drive.step = Step::SettleCharacterMenu(SETTLE_FRAMES);
            }
        }
        Step::SettleCharacterMenu(remaining) => {
            if drive.menu.is_on(MenuTab::Character) {
                settle_or_capture(
                    drive,
                    remaining,
                    "character-menu.png",
                    Step::SettleCharacterMenu,
                    Step::WaitCharacterMenuCapture,
                );
            }
        }
        Step::WaitCharacterMenuCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.keys.press(KeyCode::Tab);
            *drive.step = Step::CloseCharacterMenu;
        }
        _ => {}
    }
}
