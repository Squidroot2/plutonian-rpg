//! Desktop visual and layout capture for the sleep allocation screen (#739).
//!
//! Captures normal (1280x800) and compact (640x704) layouts with several banked
//! levels, long effect descriptions, capped ranks, and both sleep actions so
//! focus, scrolling, and readability without hover can be inspected on desktop.

use super::{OutputDir, SETTLE_FRAMES, ShotStep, TENT_BED_POS, capture_to, place_player};
use crate::{
    GameState,
    attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks, MAX_RANK},
    camera::Orbit,
    interaction::{InteractionTarget, Nearby},
    player::{Dodge, Player},
    smoke::compact_capture::{CompactCapture, CompactSize},
    ui::sleep_allocation::{
        AllocationFocus, AttributeListPane, SleepAllocation, SleepAllocationScreen, SleepChoice,
    },
    world::Area,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const TENT_BED_APPROACH: Vec3 = Vec3::new(9.45, 0.40, -3.55);
/// Compact panel size for the compact captures, not a window size.
const COMPACT_SIZE: CompactSize = CompactSize::new(640.0, Some(704.0));
const BANKED_POINTS: u32 = 15;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    ApproachBed,
    WaitBed(u8),
    StageDesktop,
    SettleDesktop(u8),
    WaitDesktopCapture(Entity),
    StageCapped,
    SettleCapped(u8),
    WaitCappedCapture(Entity),
    ResizeCompact,
    SettleCompactEffects(CompactCapture),
    WaitCompactEffectsCapture(Entity),
    FocusBottomCompact(u8),
    SettleCompactScrolled(CompactCapture),
    WaitCompactScrolledCapture(Entity),
}

#[derive(SystemParam)]
pub(super) struct Drive<'w, 's> {
    state: Res<'w, State<GameState>>,
    step: ResMut<'w, ShotStep>,
    out: Res<'w, OutputDir>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    nearby: Res<'w, Nearby>,
    allocation: ResMut<'w, SleepAllocation>,
    spatial: SpatialQuery<'w, 's>,
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
        ),
    >,
    screens: Query<'w, 's, (&'static mut Node, &'static ComputedNode), With<SleepAllocationScreen>>,
    list_panes: Query<'w, 's, &'static ScrollPosition, With<AttributeListPane>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn drive(mut drive: Drive) {
    let phase = match *drive.step {
        ShotStep::WaitPlaying if *drive.state.get() == GameState::Playing => Step::ApproachBed,
        ShotStep::SleepAllocation(phase) => phase,
        _ => return,
    };
    drive.keys.reset_all();
    *drive.step = ShotStep::SleepAllocation(match phase {
        Step::ApproachBed => {
            approach_tent_bed(&mut drive);
            Step::WaitBed(SETTLE_FRAMES)
        }
        Step::WaitBed(frames) if frames > 0 => Step::WaitBed(frames - 1),
        Step::WaitBed(_) => {
            assert_eq!(
                drive.nearby.0.map(|(_, target)| target),
                Some(InteractionTarget::Bed),
                "tent bed must be reachable before opening the sleep menu"
            );
            drive.keys.press(KeyCode::KeyE);
            Step::StageDesktop
        }
        Step::StageDesktop if *drive.state.get() == GameState::SleepMenu => {
            stage_sample_draft(&mut drive.allocation, SleepChoice::SleepAndSave);
            Step::SettleDesktop(SETTLE_FRAMES)
        }
        Step::SettleDesktop(frames) if frames > 0 => {
            drive_to_agility(&mut drive, frames);
            Step::SettleDesktop(frames - 1)
        }
        Step::SettleDesktop(_) => {
            assert_eq!(
                drive.allocation.selected_attribute(),
                Some(AttributeId::Agility),
                "desktop capture must show Agility's long before-and-after effects without hover"
            );
            let entity = capture_to(
                &mut drive.commands,
                &drive.out.0,
                "sleep-allocation-desktop.png",
            );
            Step::WaitDesktopCapture(entity)
        }
        Step::WaitDesktopCapture(entity) if drive.captures.get(entity).is_err() => {
            Step::StageCapped
        }
        Step::StageCapped => {
            stage_capped_sleep_draft(&mut drive.allocation);
            Step::SettleCapped(SETTLE_FRAMES + 2)
        }
        Step::SettleCapped(frames) if frames > 0 => {
            drive_to_strength(&mut drive, frames);
            Step::SettleCapped(frames - 1)
        }
        Step::SettleCapped(_) => {
            assert_eq!(
                drive.allocation.selected_attribute(),
                Some(AttributeId::Strength),
                "capped capture must focus Strength at max rank without hover"
            );
            let entity = capture_to(
                &mut drive.commands,
                &drive.out.0,
                "sleep-allocation-capped.png",
            );
            Step::WaitCappedCapture(entity)
        }
        Step::WaitCappedCapture(entity) if drive.captures.get(entity).is_err() => {
            stage_sample_draft(&mut drive.allocation, SleepChoice::SleepAndSave);
            Step::ResizeCompact
        }
        Step::ResizeCompact => {
            let capture = CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES);
            if let Ok((mut node, _)) = drive.screens.single_mut() {
                capture.resize_node(&mut node);
            }
            Step::SettleCompactEffects(capture)
        }
        Step::SettleCompactEffects(mut capture) => {
            let frames = capture.remaining_settle_frames();
            if capture.tick_settle() {
                assert_compact_layout(&drive, &capture);
                assert_eq!(
                    drive.allocation.selected_attribute(),
                    Some(AttributeId::Agility)
                );
                let entity = capture_to(
                    &mut drive.commands,
                    &drive.out.0,
                    "sleep-allocation-compact.png",
                );
                Step::WaitCompactEffectsCapture(entity)
            } else {
                drive_to_agility(&mut drive, frames);
                Step::SettleCompactEffects(capture)
            }
        }
        Step::WaitCompactEffectsCapture(entity) if drive.captures.get(entity).is_err() => {
            Step::FocusBottomCompact(4)
        }
        Step::FocusBottomCompact(steps) if steps > 0 => {
            drive.keys.press(KeyCode::ArrowDown);
            Step::FocusBottomCompact(steps - 1)
        }
        Step::FocusBottomCompact(_) => {
            Step::SettleCompactScrolled(CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES))
        }
        Step::SettleCompactScrolled(mut capture) => {
            if capture.tick_settle() {
                assert_compact_layout(&drive, &capture);
                assert_eq!(
                    drive.allocation.focus(),
                    Some(AllocationFocus::Attribute(AttributeId::Charm)),
                    "navigating down four steps from Agility must focus Charm"
                );
                let scroll = drive
                    .list_panes
                    .single()
                    .expect("compact layout must have one attribute list scroll pane");
                assert!(
                    scroll.0.y > 0.0,
                    "focusing Charm at 640x704 must scroll the attribute list, got {}",
                    scroll.0.y
                );
                let entity = capture_to(
                    &mut drive.commands,
                    &drive.out.0,
                    "sleep-allocation-compact-scrolled.png",
                );
                Step::WaitCompactScrolledCapture(entity)
            } else {
                Step::SettleCompactScrolled(capture)
            }
        }
        Step::WaitCompactScrolledCapture(entity) if drive.captures.get(entity).is_err() => {
            println!("SLEEP ALLOCATION CAPTURE PASS");
            drive.exit.write(AppExit::Success);
            return;
        }
        _ => phase,
    });
}

fn approach_tent_bed(drive: &mut Drive) {
    let (entity, mut player, mut dodge, mut transform) = drive
        .player
        .single_mut()
        .expect("a player in the starting tent");
    place_player(
        &drive.spatial,
        &SpatialQueryFilter::from_excluded_entities([entity]),
        &mut player,
        &mut dodge,
        &mut transform,
        &mut drive.orbit,
        Area::Surface,
        TENT_BED_APPROACH,
        TENT_BED_POS,
        0.2,
        2.5,
    );
}

fn stage_sample_draft(allocation: &mut SleepAllocation, choice: SleepChoice) {
    let starting = AttributeRanks::default()
        .with_rank(AttributeId::Endurance, 14)
        .with_rank(AttributeId::Agility, 12)
        .with_rank(AttributeId::Strength, MAX_RANK);
    let mut draft = AttributeAllocationDraft::new(starting, BANKED_POINTS)
        .expect("sample sleep allocation draft is valid");
    draft.increase(AttributeId::Vitality).expect("vitality +1");
    draft.increase(AttributeId::Vitality).expect("vitality +2");
    draft.increase(AttributeId::Agility).expect("agility +1");
    draft.increase(AttributeId::Agility).expect("agility +2");
    draft.increase(AttributeId::Agility).expect("agility +3");
    allocation.open(choice, draft);
}

fn stage_capped_sleep_draft(allocation: &mut SleepAllocation) {
    let starting = AttributeRanks::default()
        .with_rank(AttributeId::Vitality, 16)
        .with_rank(AttributeId::Strength, MAX_RANK);
    let mut draft =
        AttributeAllocationDraft::new(starting, 2).expect("capped sample draft is valid");
    draft
        .increase(AttributeId::Endurance)
        .expect("endurance +1");
    draft.increase(AttributeId::Focus).expect("focus +1");
    allocation.open(SleepChoice::Sleep, draft);
}

/// Step from initial `Spend Later` focus down to `Agility` (3 presses: Vitality, Endurance, Agility).
fn drive_to_agility(drive: &mut Drive, remaining: u8) {
    if remaining <= 3 && drive.allocation.selected_attribute() != Some(AttributeId::Agility) {
        drive.keys.press(KeyCode::ArrowDown);
    }
}

/// Step from initial `Spend Later` focus down to `Strength` (4 presses: Vitality..Strength).
fn drive_to_strength(drive: &mut Drive, remaining: u8) {
    if remaining <= 4 && drive.allocation.selected_attribute() != Some(AttributeId::Strength) {
        drive.keys.press(KeyCode::ArrowDown);
    }
}

fn assert_compact_layout(drive: &Drive, capture: &CompactCapture) {
    let (_, computed) = drive
        .screens
        .single()
        .expect("compact capture must have one sleep allocation screen");
    capture.assert_layout(computed, "compact sleep allocation screen");
}
