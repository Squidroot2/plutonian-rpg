//! Desktop visual and layout capture for the sleep allocation screen (#739, #798).
//!
//! Captures normal (1280x800) and compact (640x704) layouts with several banked
//! levels, long effect descriptions, capped ranks, both sleep actions, and the
//! dual-tab Attributes + Skills draft view so focus, scrolling, and readability
//! without hover can be inspected on desktop.

use super::{
    OutputDir, SETTLE_FRAMES, basin_world_point, capture_to, place_player,
    runner::{DriverSystems, track},
    tent_bed_anchor,
};
use crate::{
    GameState,
    attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks, MAX_RANK},
    camera::Orbit,
    content::{ContentId, Skills},
    desktop_automation::{CompactCapture, CompactSize},
    interaction::{InteractionTarget, Nearby},
    level::Level,
    player::{Dodge, Player},
    skills::SkillRanks,
    ui::{
        orbit_ui::OrbitTarget,
        sleep_allocation::{
            AllocationFocus, AllocationTab, AttributeListPane, SleepAllocation,
            SleepAllocationScreen, SleepChoice,
        },
    },
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const TENT_BED_APPROACH: Vec3 = Vec3::new(9.45, 0.40, -3.55);
/// Compact panel size for the compact captures, not a window size.
const COMPACT_SIZE: CompactSize = CompactSize::new(640.0, Some(704.0));
const BANKED_POINTS: u32 = 15;

#[derive(Resource, Debug, Clone, Copy, PartialEq)]
enum Step {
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
    StageJoint,
    SettleJointAttributes(u8),
    WaitJointAttributesCapture(Entity),
    SwitchToSkillsTab,
    SelectBattlemage(u8),
    SettleJointSkills(u8),
    WaitJointSkillsCapture(Entity),
    ResizeJointCompact,
    SettleJointSkillsCompact(CompactCapture),
    WaitJointSkillsCompactCapture(Entity),
}

/// Installs the sleep allocation driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::ApproachBed);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::AnyStateInput));
}

#[derive(SystemParam)]
struct Drive<'w, 's> {
    state: Res<'w, State<GameState>>,
    step: ResMut<'w, Step>,
    out: Res<'w, OutputDir>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    nearby: Res<'w, Nearby>,
    skills: Option<Res<'w, Skills>>,
    allocation: ResMut<'w, SleepAllocation>,
    spatial: SpatialQuery<'w, 's>,
    areas: Res<'w, plutonian_game::content::Areas>,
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

fn drive(mut drive: Drive) {
    let phase = *drive.step;
    drive.keys.reset_all();
    *drive.step = match phase {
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
            Step::StageJoint
        }
        other => match drive_joint_phase(&mut drive, other) {
            Some(next) => next,
            None => return,
        },
    };
}

fn drive_joint_phase(drive: &mut Drive, phase: Step) -> Option<Step> {
    Some(match phase {
        Step::StageJoint => {
            if let Ok((mut node, _)) = drive.screens.single_mut() {
                node.width = percent(100);
                node.height = percent(100);
            }
            let catalog = drive
                .skills
                .as_deref()
                .expect("skills catalog required for joint allocation capture");
            stage_joint_draft(&mut drive.allocation, catalog);
            Step::SettleJointAttributes(SETTLE_FRAMES + 1)
        }
        Step::SettleJointAttributes(frames) if frames > 0 => {
            drive_to_strength(drive, frames);
            Step::SettleJointAttributes(frames - 1)
        }
        Step::SettleJointAttributes(_) => {
            assert_eq!(
                drive.allocation.tab(),
                Some(AllocationTab::Attributes),
                "joint attributes capture must show the Attributes tab"
            );
            let entity = capture_to(
                &mut drive.commands,
                &drive.out.0,
                "sleep-allocation-joint-attributes.png",
            );
            Step::WaitJointAttributesCapture(entity)
        }
        Step::WaitJointAttributesCapture(entity) if drive.captures.get(entity).is_err() => {
            Step::SwitchToSkillsTab
        }
        Step::SwitchToSkillsTab => {
            drive.keys.press(KeyCode::ControlLeft);
            drive.keys.press(KeyCode::Tab);
            Step::SelectBattlemage(3)
        }
        Step::SelectBattlemage(3) => {
            assert_eq!(
                drive.allocation.tab(),
                Some(AllocationTab::Skills),
                "Ctrl+Tab must switch to the Skills tab"
            );
            drive.keys.press(KeyCode::ArrowLeft);
            Step::SelectBattlemage(2)
        }
        Step::SelectBattlemage(2) => {
            drive.keys.press(KeyCode::ArrowUp);
            Step::SelectBattlemage(1)
        }
        Step::SelectBattlemage(1) => {
            drive.keys.press(KeyCode::ArrowUp);
            Step::SettleJointSkills(SETTLE_FRAMES)
        }
        Step::SettleJointSkills(frames) if frames > 0 => Step::SettleJointSkills(frames - 1),
        Step::SettleJointSkills(_) => {
            assert_eq!(
                drive.allocation.selected_skill(),
                Some(OrbitTarget::Skill(ContentId::new("battlemage"))),
                "joint skills capture must select Battlemage"
            );
            let entity = capture_to(
                &mut drive.commands,
                &drive.out.0,
                "sleep-allocation-joint-skills.png",
            );
            Step::WaitJointSkillsCapture(entity)
        }
        Step::WaitJointSkillsCapture(entity) if drive.captures.get(entity).is_err() => {
            Step::ResizeJointCompact
        }
        Step::ResizeJointCompact => {
            let capture = CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES);
            if let Ok((mut node, _)) = drive.screens.single_mut() {
                capture.resize_node(&mut node);
            }
            Step::SettleJointSkillsCompact(capture)
        }
        Step::SettleJointSkillsCompact(mut capture) => {
            if capture.tick_settle() {
                assert_compact_layout(drive, &capture);
                assert_eq!(drive.allocation.tab(), Some(AllocationTab::Skills));
                let entity = capture_to(
                    &mut drive.commands,
                    &drive.out.0,
                    "sleep-allocation-joint-skills-compact.png",
                );
                Step::WaitJointSkillsCompactCapture(entity)
            } else {
                Step::SettleJointSkillsCompact(capture)
            }
        }
        Step::WaitJointSkillsCompactCapture(entity) if drive.captures.get(entity).is_err() => {
            println!("SLEEP ALLOCATION CAPTURE PASS");
            drive.exit.write(AppExit::Success);
            return None;
        }
        _ => phase,
    })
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
        AreaId::NivalisBasin,
        basin_world_point(&drive.areas, TENT_BED_APPROACH),
        tent_bed_anchor(&drive.areas),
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

fn stage_joint_draft(allocation: &mut SleepAllocation, catalog: &Skills) {
    let battlemage = catalog
        .get(ContentId::new("battlemage"))
        .expect("battlemage exists in shipped skills catalog");
    let still_focus = catalog
        .get(ContentId::new("still_focus"))
        .expect("still_focus exists in shipped skills catalog");
    let min_for = |def: &crate::content::SkillDefinition, attr| {
        def.ranks[0]
            .requirements
            .iter()
            .find(|req| req.attribute == attr)
            .expect("skill attribute requirement")
            .minimum
    };
    let starting = AttributeRanks::default()
        .with_rank(
            AttributeId::Strength,
            min_for(battlemage, AttributeId::Strength) - 1,
        )
        .with_rank(
            AttributeId::Focus,
            min_for(battlemage, AttributeId::Focus).max(min_for(still_focus, AttributeId::Focus)),
        );
    let mut draft = AttributeAllocationDraft::new_with_skills(
        starting,
        2,
        SkillRanks::default(),
        Level::new(8).expect("valid joint capture level"),
        4,
        0,
        catalog,
    )
    .expect("joint sample draft is valid");
    draft.increase(AttributeId::Strength).expect("strength +1");
    draft
        .buy_skill(catalog, ContentId::new("concentration"))
        .expect("concentration +1");
    draft
        .buy_skill(catalog, ContentId::new("still_focus"))
        .expect("still_focus +1");
    allocation.open_with_skills(SleepChoice::SleepAndSave, draft);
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
