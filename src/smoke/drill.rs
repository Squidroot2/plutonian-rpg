//! Desktop smoke scenario for Orren's *Find Your Footing* drill (#734).
//!
//! Drives the full friendly route on the shipped outpost with real
//! dialogue choices, movement, jumps and reporting: Nemi's briefing,
//! acceptance at the Barracks, a run to the beacon, a sprint to the dummy
//! and a dodge beside it, a mid-drill tent-bed checkpoint restored through
//! death, the narrow fissure crossing, a missed wide jump at a run, the
//! walk back around, a sprint-jump home, and the report to Orren. No
//! journal credit is injected and the player is never teleported: every
//! exercise under test is reached by walking, running, sprinting,
//! dodging and jumping. Repeated logic cases stay in the headless tests;
//! this driver keeps only the rendered route, real picking, the rebound
//! tutorial tip, and the captures a reviewer can inspect.
//!
//! Named phases keep input, observation and screenshot capture on
//! separate frames. Route and landing waits are bounded by generous
//! frame budgets and complete on conditions (objective credits and
//! grounded landings), never on exact movement speeds.
use super::{
    ClickPhase, SmokeCommands, capture,
    compact_capture::{CompactCapture, CompactSize},
    input::send_ui_click,
    inventory::pointer_click,
    world::{TENT_APPROACH, assert_bed_menu_offers_save, assert_checkpoint_bed, at_bed, defeat},
};
use crate::{
    GameState,
    camera::Orbit,
    combat::{Dead, Hit},
    combat_feedback::DeathAnimation,
    config::{ConfigFile, load_keybinds, load_tutorials},
    content::{NpcId, Placements},
    controls::{Binding, Control, KeybindCategory, KeybindSlot, Keybinds},
    dialogue::{Dialogue, DialogueCatalog, Page, Screen},
    experience::Experience,
    guard::GuardPost,
    interaction::{InteractionTarget, Nearby},
    level::Level,
    nemi::Nemi,
    player::{CharacterProgress, DODGE_KEY, PLAYER_GROUND_OFFSET, Player},
    player_menu::{MenuTab, PlayerMenu},
    quest::{FIND_YOUR_FOOTING, QuestAction, QuestJournal},
    save::{RespawnClock, RunSave, STARTING_TENT_BED},
    ui::{
        Action as PauseAction, PausePanel,
        death_screen::ContinueAfterDeath,
        footing_tips::SPRINT_JUMP_TIP_ID,
        menu_ui::binding_label,
        quest_hud::TrackedQuestHudRead,
        quest_ui::{QuestRow, QuestSelection, QuestTrackToggle},
        settings::{Action as SettingsAction, SettingsMenu, SettingsPanel},
        sleep_allocation::SleepAllocation,
        tutorial::TutorialTips,
        tutorial_popup::{TutorialPopupRow, TutorialPopupText},
    },
    world::{
        SmokeRun, WorldLayout,
        training_ground::{
            BEACON_PRACTICE_ZONE, DUMMY_PRACTICE_ZONE, NARROW_CROSSING, WIDE_CROSSING,
            is_below_shelf_rim,
        },
    },
};
use bevy::{
    app::AppExit, ecs::system::SystemParam, picking::pointer::PointerInput, prelude::*,
    render::view::screenshot::Screenshot, window::PrimaryWindow,
};
use std::time::Duration;
use strum::VariantArray;

const CONTINUE_RESPONSE_DEADLINE: Duration = Duration::from_millis(500);
/// Waypoint reach radius, matching the headless route drivers.
const WAYPOINT_RADIUS_M: f32 = 0.65;
/// Generous frame budget for one walking route leg (50 virtual seconds):
/// legs are at most about 40 m, so this bounds a stuck player without
/// depending on the exact gait speeds.
const MAX_ROUTE_FRAMES: u32 = 2500;
/// Bounded wait for leaving the ground after a jump or dodge press.
const MAX_AIRBORNE_FRAMES: u32 = 150;
/// Bounded wait for the landing after a jump or dodge.
const MAX_LANDING_FRAMES: u32 = 500;
/// Bounded wait for a tutorial tip to appear or XP to be awarded.
const MAX_OBSERVE_FRAMES: u32 = 750;
/// Constrained tutorial row width for the compact capture, not a window size.
const COMPACT_TIP_SIZE: CompactSize = CompactSize::new(640.0, None);
/// The rebound Jump key chosen in Settings during the first settings trip.
const REBOUND_JUMP_KEY: KeyCode = KeyCode::KeyJ;
/// Frames to let the Keybinds page lay out (and its scrollbar sync)
/// before capturing it, so the shot shows the settled page.
const KEYBINDS_CAPTURE_SETTLE_FRAMES: u32 = 10;

const EXIT_TENT_ROUTE: &[Vec2] = &[Vec2::new(4.0, -2.72)];
const NEMI_TO_ORREN_ROUTE: &[Vec2] = &[Vec2::new(0.5, -4.0), Vec2::new(-2.8, -11.5)];
const ORREN_TO_BEACON_ROUTE: &[Vec2] = &[
    Vec2::new(-3.8, -4.0),
    Vec2::new(-2.5, 2.0),
    Vec2::new(1.0, 3.0),
];
const BEACON_TO_DUMMY_ROUTE: &[Vec2] = &[
    Vec2::new(3.8, 8.0),
    Vec2::new(4.2, 11.0),
    Vec2::new(6.0, 12.5),
];
const DUMMY_TO_TENT_ROUTE: &[Vec2] = &[
    Vec2::new(2.0, 2.0),
    Vec2::new(3.5, -1.0),
    Vec2::new(5.5, -2.72),
    Vec2::new(9.45, -2.72),
];
const TENT_TO_TRAINING_ROUTE: &[Vec2] = &[
    Vec2::new(4.0, -2.72),
    Vec2::new(1.5, -1.0),
    Vec2::new(-2.8, -11.5),
    Vec2::new(-5.5, -16.5),
    Vec2::new(-19.5, -16.5),
];
const FAR_BANK_ROUTE: &[Vec2] = &[
    Vec2::new(-39.5, -16.5),
    Vec2::new(-39.5, -26.5),
    Vec2::new(-41.0, -26.5),
];
const RECOVER_SLOPE_ROUTE: &[Vec2] = &[Vec2::new(-25.5, -16.1), Vec2::new(-25.5, -9.5)];
const RETURN_TO_WIDE_ROUTE: &[Vec2] = &[
    Vec2::new(-39.5, -9.5),
    Vec2::new(-39.5, -16.5),
    Vec2::new(-39.5, -26.5),
    Vec2::new(-36.0, -26.5),
];
const WIDE_TO_ORREN_ROUTE: &[Vec2] = &[
    Vec2::new(-15.5, -26.5),
    Vec2::new(-11.0, -19.0),
    Vec2::new(-3.2, -10.15),
];
const ORREN_TO_TENT_ROUTE: &[Vec2] = &[
    Vec2::new(-2.8, -11.5),
    Vec2::new(0.5, -4.0),
    Vec2::new(3.5, -1.0),
    Vec2::new(5.5, -2.72),
    Vec2::new(9.45, -2.72),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gait {
    Walk,
    Run,
    Sprint,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct RouteState {
    waypoints: &'static [Vec2],
    next: usize,
    frames: u32,
    /// Objective credit that also completes the route early.
    expect: Option<QuestAction>,
}

impl RouteState {
    const fn new(waypoints: &'static [Vec2], expect: Option<QuestAction>) -> Self {
        Self {
            waypoints,
            next: 0,
            frames: 0,
            expect,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RouteAfter {
    ExitTent,
    ToOrrenStatic,
    ToBeacon,
    ToDummy,
    ToTentBedMid,
    ReachTrainingFirst,
    ReachTrainingRedo,
    FarBank,
    RecoverSlope,
    ReturnToWideStand,
    ToOrrenStaticFinal,
    ToTentBedFinal,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ApproachAfter {
    NarrowStandFirst,
    NarrowStandRedo,
    WideRunupStand,
    WideStandForTips,
    BedMid,
    BedFinal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TalkWho {
    NemiHelp,
    OrrenAccept,
    OrrenReport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToggleTarget {
    BeaconRun,
    NarrowWalkFirst,
    NarrowWalkRedo,
    WideRun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JumpSite {
    NarrowFirst,
    NarrowRedo,
    WideMiss,
    WideSuccess,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct JumpPlan {
    site: JumpSite,
    trigger_x: f32,
    eastbound: bool,
    gait: Gait,
    target: Vec2,
}

const NARROW_FIRST_PLAN: JumpPlan = JumpPlan {
    site: JumpSite::NarrowFirst,
    trigger_x: NARROW_CROSSING.takeoff.min_x + 0.4,
    eastbound: false,
    gait: Gait::Walk,
    target: Vec2::new(-30.0, -16.5),
};
const NARROW_REDO_PLAN: JumpPlan = JumpPlan {
    site: JumpSite::NarrowRedo,
    trigger_x: NARROW_CROSSING.takeoff.min_x + 0.4,
    eastbound: false,
    gait: Gait::Walk,
    target: Vec2::new(-30.0, -16.5),
};
const WIDE_MISS_PLAN: JumpPlan = JumpPlan {
    site: JumpSite::WideMiss,
    trigger_x: WIDE_CROSSING.takeoff.max_x - 0.5,
    eastbound: true,
    gait: Gait::Run,
    target: Vec2::new(-15.0, -26.5),
};
const WIDE_SUCCESS_PLAN: JumpPlan = JumpPlan {
    site: JumpSite::WideSuccess,
    // West of the lip by several sprint frames (about 0.17 m per
    // 20 ms frame): the trigger is only observed on a later frame
    // than the step that crossed it, and the takeoff zone ends at
    // the lip, so a trigger at the lip can overshoot the zone.
    trigger_x: WIDE_CROSSING.takeoff.max_x - 0.7,
    eastbound: true,
    gait: Gait::Sprint,
    target: Vec2::new(-15.0, -26.5),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaptureAfter {
    Keybinds,
    QuestLog,
    NarrowCrossing,
    WideCrossing,
    WideTip,
    WideTipCompact,
    Completion,
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub(super) enum DrillCheck {
    #[default]
    Start,
    Route {
        route: RouteState,
        gait: Gait,
        after: RouteAfter,
    },
    ApproachPoint {
        target: Vec2,
        gait: Gait,
        after: ApproachAfter,
        frames: u32,
    },
    ApproachTalk {
        who: TalkWho,
        frames: u32,
    },
    TalkPress(TalkWho),
    TalkOpened(TalkWho),
    TalkChosen(TalkWho),
    TalkReplyObserve(TalkWho),
    ReportXpWait {
        frames: u32,
    },
    TalkClosePress(TalkWho),
    TalkClosed(TalkWho),
    OpenQuestLogPress,
    QuestLogSelectPress,
    QuestLogObserve,
    QuestLogToggleOff(ClickPhase),
    QuestLogToggleObserve,
    CloseQuestLogPress,
    QuestLogClosed,
    OpenPauseTripA,
    OpenPauseTripB,
    ToggleRunPress(ToggleTarget),
    ToggleRunObserve(ToggleTarget),
    DodgePress,
    DodgeAirWait {
        frames: u32,
    },
    DodgeLandingWait {
        frames: u32,
    },
    DodgeObserve,
    JumpRunUp {
        plan: JumpPlan,
        frames: u32,
    },
    JumpAirWait {
        plan: JumpPlan,
        frames: u32,
    },
    JumpLandingWait {
        plan: JumpPlan,
        frames: u32,
    },
    JumpObserve(JumpPlan),
    BedWait {
        final_: bool,
    },
    SleepMenuSave {
        day_before: u32,
        final_: bool,
    },
    WaitingBedSave {
        day_before: u32,
        final_: bool,
    },
    DefeatPress {
        final_: bool,
    },
    GoToGameOver {
        defeated: Entity,
        click: ClickPhase,
        released_at: Option<Duration>,
        final_: bool,
    },
    AfterContinueObserve {
        final_: bool,
    },
    WideTipWait {
        frames: u32,
    },
    WideTipCompact {
        compact: CompactCapture,
    },
    CaptureWait {
        shot: Entity,
        after: CaptureAfter,
    },
    // Settings trip A (paused): tutorials off, Jump rebound to J.
    TripAClickSettings(ClickPhase),
    TripAWaitSettings,
    TripAOpenGameplay(ClickPhase),
    TripAWaitGameplay,
    TripAToggleTutorialsOff(ClickPhase),
    TripAVerify,
    TripABackFromGameplay(ClickPhase),
    TripAWaitCategories,
    TripAOpenControls(ClickPhase),
    TripAWaitControls,
    TripAOpenKeybinds(ClickPhase),
    TripAWaitKeybinds {
        frames: u32,
    },
    TripARebindNav {
        remaining: u32,
    },
    TripAPressRebindEnter,
    TripAWaitCapture,
    TripAPressJumpKey,
    TripAVerifyRebind,
    TripACloseSettings,
    TripAResume(ClickPhase),
    // Settings trip B (paused): tutorials back on for the rebound tip.
    TripBClickSettings(ClickPhase),
    TripBWaitSettings,
    TripBOpenGameplay(ClickPhase),
    TripBWaitGameplay,
    TripBToggleTutorialsOn(ClickPhase),
    TripBVerify,
    TripBCloseSettings,
    TripBResume(ClickPhase),
}

/// Experience baselines for the report award and its checkpoint reload.
#[derive(Resource, Default)]
pub(super) struct DrillBaseline {
    start_xp: u64,
    report_before_xp: u64,
    reward_xp: u64,
    completed_xp: u64,
}

type TutorialPopupRowFilter = (
    With<TutorialPopupRow>,
    Without<crate::ui::power_hud::PowerHudSlot>,
    Without<crate::ui::consumable_hud::ConsumableHudSlot>,
    Without<crate::ui::consumable_hud::ConsumableHudCount>,
);

#[derive(SystemParam)]
pub(super) struct DrillContext<'w, 's> {
    phase: ResMut<'w, DrillCheck>,
    baseline: ResMut<'w, DrillBaseline>,
    run: Res<'w, SmokeRun>,
    journal: Res<'w, QuestJournal>,
    dialogue: Res<'w, Dialogue>,
    catalog: Res<'w, DialogueCatalog>,
    nearby: Res<'w, Nearby>,
    menu: Res<'w, PlayerMenu>,
    selection: Res<'w, QuestSelection>,
    hud: TrackedQuestHudRead<'w, 's>,
    orbit: ResMut<'w, Orbit>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    mouse: ResMut<'w, ButtonInput<MouseButton>>,
    pointer: MessageWriter<'w, PointerInput>,
    hits: MessageWriter<'w, Hit>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: SmokeCommands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
    window: Single<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static Player,
            &'static mut Transform,
            &'static Experience,
            &'static CharacterProgress,
        ),
        (Without<Dead>, Without<Nemi>),
    >,
    nemi: Single<'w, 's, &'static Transform, (With<Nemi>, Without<Player>)>,
    placements: Res<'w, Placements>,
    rows: Query<'w, 's, (Entity, &'static QuestRow)>,
    toggles: Query<
        'w,
        's,
        (
            Entity,
            &'static QuestTrackToggle,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    bindings: Res<'w, Keybinds>,
    tips: Res<'w, TutorialTips>,
    tutorial_row:
        Query<'w, 's, (Entity, &'static Node, &'static ComputedNode), TutorialPopupRowFilter>,
    tutorial_text: Query<'w, 's, &'static Text, With<TutorialPopupText>>,
    clock: Res<'w, RespawnClock>,
    next: Res<'w, NextState<GameState>>,
    run_save: Res<'w, RunSave>,
}

impl DrillContext<'_, '_> {
    fn position(&self) -> Vec3 {
        self.player.2.translation
    }

    fn grounded(&self) -> bool {
        self.player.1.grounded
    }

    fn lifetime_xp(&self) -> u64 {
        lifetime_xp(self.player.4, self.player.3)
    }
}

/// Lifetime XP across levels, so a level-up mid-award cannot hide part
/// of a quest reward from the assertion (mirrors the headless drill).
fn lifetime_xp(progress: &CharacterProgress, xp: &Experience) -> u64 {
    let mut total = xp.0;
    for value in 1..progress.level.get() {
        total += Experience::required(Level::new(value).expect("a passed level exists"))
            .expect("a passed level is below the maximum");
    }
    total
}

pub(super) fn drive_playing(mut ctx: DrillContext) {
    ctx.keys.reset_all();
    ctx.mouse.reset_all();
    match *ctx.phase {
        DrillCheck::Start => drive_start(&mut ctx),
        DrillCheck::Route { .. } => drive_route(&mut ctx),
        DrillCheck::ApproachPoint { .. } => drive_approach_point(&mut ctx),
        DrillCheck::ApproachTalk { .. } => drive_approach_talk(&mut ctx),
        DrillCheck::TalkPress(_)
        | DrillCheck::TalkOpened(_)
        | DrillCheck::TalkChosen(_)
        | DrillCheck::TalkReplyObserve(_)
        | DrillCheck::ReportXpWait { .. }
        | DrillCheck::TalkClosePress(_)
        | DrillCheck::TalkClosed(_) => drive_talk(&mut ctx),
        DrillCheck::OpenQuestLogPress
        | DrillCheck::QuestLogSelectPress
        | DrillCheck::QuestLogObserve
        | DrillCheck::QuestLogToggleOff(_)
        | DrillCheck::QuestLogToggleObserve
        | DrillCheck::CloseQuestLogPress
        | DrillCheck::QuestLogClosed => drive_quest_log(&mut ctx),
        DrillCheck::OpenPauseTripA => {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = DrillCheck::TripAClickSettings(ClickPhase::Move);
        }
        DrillCheck::OpenPauseTripB => {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = DrillCheck::TripBClickSettings(ClickPhase::Move);
        }
        DrillCheck::GoToGameOver { final_, .. } => {
            *ctx.phase = DrillCheck::AfterContinueObserve { final_ };
        }
        DrillCheck::ToggleRunPress(_) | DrillCheck::ToggleRunObserve(_) => {
            drive_toggle_run(&mut ctx)
        }
        DrillCheck::DodgePress
        | DrillCheck::DodgeAirWait { .. }
        | DrillCheck::DodgeLandingWait { .. }
        | DrillCheck::DodgeObserve => drive_dodge(&mut ctx),
        DrillCheck::JumpRunUp { .. }
        | DrillCheck::JumpAirWait { .. }
        | DrillCheck::JumpLandingWait { .. }
        | DrillCheck::JumpObserve(_) => drive_jump(&mut ctx),
        DrillCheck::BedWait { .. } | DrillCheck::WaitingBedSave { .. } => drive_bed(&mut ctx),
        DrillCheck::DefeatPress { .. } => drive_defeat(&mut ctx),
        DrillCheck::AfterContinueObserve { .. } => drive_after_continue(&mut ctx),
        DrillCheck::WideTipWait { .. } | DrillCheck::WideTipCompact { .. } => {
            drive_wide_tip(&mut ctx)
        }
        DrillCheck::CaptureWait { .. } => drive_capture_wait(&mut ctx),
        _ => {}
    }
}

fn drive_start(ctx: &mut DrillContext) {
    if !ctx.grounded() {
        return;
    }
    assert!(
        ctx.position()
            .xz()
            .distance(WorldLayout::Campaign.initial_spawn().xz())
            < 0.1,
        "the drill must start at the shipped tent spawn, got {:?}",
        ctx.position()
    );
    ctx.baseline.start_xp = ctx.lifetime_xp();
    *ctx.phase = DrillCheck::Route {
        route: RouteState::new(EXIT_TENT_ROUTE, None),
        gait: Gait::Walk,
        after: RouteAfter::ExitTent,
    };
}

fn steer(ctx: &mut DrillContext, target: Vec2, gait: Gait) {
    let delta = target - ctx.position().xz();
    ctx.orbit.yaw = (-delta.x).atan2(-delta.y);
    ctx.keys.press(KeyCode::KeyW);
    if gait == Gait::Sprint {
        ctx.keys.press(KeyCode::ShiftLeft);
    }
}

enum RouteStep {
    Moving(RouteState),
    Done,
}

fn step_route(
    ctx: &mut DrillContext,
    mut route: RouteState,
    gait: Gait,
    after: RouteAfter,
) -> RouteStep {
    if route
        .expect
        .is_some_and(|action| ctx.journal.expects(action))
    {
        return RouteStep::Done;
    }
    while route.next < route.waypoints.len()
        && ctx.position().xz().distance(route.waypoints[route.next]) < WAYPOINT_RADIUS_M
    {
        route.next += 1;
    }
    if route.next >= route.waypoints.len() {
        return RouteStep::Done;
    }
    route.frames += 1;
    assert!(
        route.frames <= MAX_ROUTE_FRAMES,
        "drill route {after:?} timed out at {:?} heading for {:?}",
        ctx.position(),
        route.waypoints[route.next]
    );
    steer(ctx, route.waypoints[route.next], gait);
    RouteStep::Moving(route)
}

fn drive_route(ctx: &mut DrillContext) {
    let DrillCheck::Route { route, gait, after } = *ctx.phase else {
        return;
    };
    if after == RouteAfter::ExitTent && ctx.dialogue.is_open() {
        ctx.keys.release(KeyCode::KeyW);
        *ctx.phase = DrillCheck::TalkOpened(TalkWho::NemiHelp);
        return;
    }
    if after == RouteAfter::ToBeacon {
        assert_tips_off(ctx);
    }
    match step_route(ctx, route, gait, after) {
        RouteStep::Moving(route) => {
            *ctx.phase = DrillCheck::Route { route, gait, after };
        }
        RouteStep::Done => after_route(ctx, after),
    }
}

fn after_route(ctx: &mut DrillContext, after: RouteAfter) {
    *ctx.phase = match after {
        RouteAfter::ExitTent => DrillCheck::ApproachTalk {
            who: TalkWho::NemiHelp,
            frames: 0,
        },
        RouteAfter::ToOrrenStatic => DrillCheck::ApproachTalk {
            who: TalkWho::OrrenAccept,
            frames: 0,
        },
        RouteAfter::ToBeacon => DrillCheck::Route {
            route: RouteState::new(BEACON_TO_DUMMY_ROUTE, Some(QuestAction::DodgedBesideDummy)),
            gait: Gait::Sprint,
            after: RouteAfter::ToDummy,
        },
        RouteAfter::ToDummy => DrillCheck::DodgePress,
        RouteAfter::ToTentBedMid => DrillCheck::ApproachPoint {
            target: TENT_APPROACH.xz(),
            gait: Gait::Run,
            after: ApproachAfter::BedMid,
            frames: 0,
        },
        RouteAfter::ReachTrainingFirst => DrillCheck::ApproachPoint {
            target: Vec2::new(-19.5, NARROW_CROSSING.centerline_z),
            gait: Gait::Run,
            after: ApproachAfter::NarrowStandFirst,
            frames: 0,
        },
        RouteAfter::ReachTrainingRedo => DrillCheck::ApproachPoint {
            target: Vec2::new(-19.5, NARROW_CROSSING.centerline_z),
            gait: Gait::Run,
            after: ApproachAfter::NarrowStandRedo,
            frames: 0,
        },
        RouteAfter::FarBank => DrillCheck::ApproachPoint {
            target: Vec2::new(-41.0, WIDE_CROSSING.centerline_z),
            gait: Gait::Run,
            after: ApproachAfter::WideRunupStand,
            frames: 0,
        },
        RouteAfter::RecoverSlope => DrillCheck::Route {
            route: RouteState::new(RETURN_TO_WIDE_ROUTE, None),
            gait: Gait::Run,
            after: RouteAfter::ReturnToWideStand,
        },
        RouteAfter::ReturnToWideStand => DrillCheck::ApproachPoint {
            target: Vec2::new(-36.0, WIDE_CROSSING.centerline_z),
            gait: Gait::Run,
            after: ApproachAfter::WideStandForTips,
            frames: 0,
        },
        RouteAfter::ToOrrenStaticFinal => DrillCheck::ApproachTalk {
            who: TalkWho::OrrenReport,
            frames: 0,
        },
        RouteAfter::ToTentBedFinal => DrillCheck::ApproachPoint {
            target: TENT_APPROACH.xz(),
            gait: Gait::Run,
            after: ApproachAfter::BedFinal,
            frames: 0,
        },
    };
}

fn drive_approach_point(ctx: &mut DrillContext) {
    let DrillCheck::ApproachPoint {
        target,
        gait,
        after,
        frames,
    } = *ctx.phase
    else {
        return;
    };
    if ctx.grounded() && ctx.position().xz().distance(target) < WAYPOINT_RADIUS_M {
        after_approach(ctx, after);
        return;
    }
    let frames = frames + 1;
    assert!(
        frames <= MAX_ROUTE_FRAMES,
        "drill approach {after:?} timed out at {:?} heading for {target}",
        ctx.position()
    );
    steer(ctx, target, gait);
    *ctx.phase = DrillCheck::ApproachPoint {
        target,
        gait,
        after,
        frames,
    };
}

fn after_approach(ctx: &mut DrillContext, after: ApproachAfter) {
    match after {
        ApproachAfter::NarrowStandFirst => {
            face(ctx, Vec2::new(-1.0, 0.0));
            spawn_capture(ctx, CaptureAfter::NarrowCrossing);
        }
        ApproachAfter::NarrowStandRedo => {
            *ctx.phase = DrillCheck::ToggleRunPress(ToggleTarget::NarrowWalkRedo);
        }
        ApproachAfter::WideRunupStand => {
            face(ctx, Vec2::new(1.0, 0.0));
            spawn_capture(ctx, CaptureAfter::WideCrossing);
        }
        ApproachAfter::WideStandForTips => {
            assert!(
                WIDE_CROSSING.takeoff.contains_xz(ctx.position().xz()),
                "the sprint-jump tip stand must be inside the wide takeoff zone, at {:?}",
                ctx.position()
            );
            *ctx.phase = DrillCheck::OpenPauseTripB;
        }
        ApproachAfter::BedMid => {
            *ctx.phase = DrillCheck::BedWait { final_: false };
        }
        ApproachAfter::BedFinal => {
            *ctx.phase = DrillCheck::BedWait { final_: true };
        }
    }
}

fn face(ctx: &mut DrillContext, heading: Vec2) {
    ctx.orbit.yaw = (-heading.x).atan2(-heading.y);
}

fn drive_approach_talk(ctx: &mut DrillContext) {
    let DrillCheck::ApproachTalk { who, frames } = *ctx.phase else {
        return;
    };
    if who == TalkWho::NemiHelp && ctx.dialogue.is_open() {
        ctx.keys.release(KeyCode::KeyW);
        *ctx.phase = DrillCheck::TalkOpened(who);
        return;
    }
    let target = talk_stand_point(ctx, who);
    if matches!(ctx.nearby.0, Some((_, InteractionTarget::Talk))) {
        assert!(
            ctx.grounded(),
            "the interaction prompt must be reachable while grounded"
        );
        *ctx.phase = DrillCheck::TalkPress(who);
        return;
    }
    let frames = frames + 1;
    assert!(
        frames <= MAX_ROUTE_FRAMES,
        "drill approach to {who:?} timed out at {:?} heading for {target}",
        ctx.position()
    );
    steer(ctx, target, Gait::Walk);
    *ctx.phase = DrillCheck::ApproachTalk { who, frames };
}

fn talk_stand_point(ctx: &DrillContext, who: TalkWho) -> Vec2 {
    match who {
        TalkWho::NemiHelp => ctx.nemi.translation.xz() + Vec2::new(0.0, 1.6),
        TalkWho::OrrenAccept | TalkWho::OrrenReport => {
            ctx.placements
                .guard_post(GuardPost::East)
                .home()
                .translation
                .xz()
                + Vec2::new(1.2, 0.0)
        }
    }
}

fn drive_talk(ctx: &mut DrillContext) {
    let phase = *ctx.phase;
    match phase {
        DrillCheck::TalkPress(who) => {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = DrillCheck::TalkOpened(who);
        }
        DrillCheck::TalkOpened(who) => observe_talk_opened(ctx, who),
        DrillCheck::TalkChosen(who) => {
            ctx.keys.press(KeyCode::Enter);
            *ctx.phase = DrillCheck::TalkReplyObserve(who);
        }
        DrillCheck::TalkReplyObserve(who) => observe_talk_reply(ctx, who),
        DrillCheck::ReportXpWait { frames } => drive_report_xp(ctx, frames),
        DrillCheck::TalkClosePress(who) => {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = DrillCheck::TalkClosed(who);
        }
        DrillCheck::TalkClosed(who) if !ctx.dialogue.is_open() => {
            after_talk_closed(ctx, who);
        }
        _ => {}
    }
}

fn observe_talk_opened(ctx: &mut DrillContext, who: TalkWho) {
    assert!(ctx.dialogue.is_open(), "dialogue with {who:?} must open");
    match who {
        TalkWho::NemiHelp => {
            assert!(matches!(
                ctx.dialogue.screen(),
                Some(Screen::Conversation {
                    page: Page::Topics,
                    ..
                })
            ));
        }
        TalkWho::OrrenAccept => {
            assert_eq!(
                ctx.dialogue.selected_topic(),
                Some("accept_footing_drill"),
                "Orren's offer must be the highlighted topic on open"
            );
        }
        TalkWho::OrrenReport => {
            assert_eq!(
                ctx.dialogue.selected_topic(),
                Some("report_footing_drill"),
                "Orren's report must be the highlighted topic on open"
            );
            ctx.baseline.report_before_xp = ctx.lifetime_xp();
            ctx.baseline.reward_xp = ctx
                .journal
                .completion_reward(FIND_YOUR_FOOTING)
                .expect("the drill carries a completion reward");
        }
    }
    *ctx.phase = DrillCheck::TalkChosen(who);
}

fn observe_talk_reply(ctx: &mut DrillContext, who: TalkWho) {
    let text = ctx.dialogue.text().expect("the reply page carries text");
    assert_no_control_labels(text, "dialogue reply");
    match who {
        TalkWho::NemiHelp => {
            assert!(ctx.journal.expects(QuestAction::RecoveredCore));
            assert_eq!(
                text,
                ctx.catalog
                    .profile(NpcId::Nemi)
                    .expect("Nemi profile")
                    .outcome_text("last_light", "beacon_briefing"),
                "Nemi's first briefing must be the plain beacon briefing"
            );
        }
        TalkWho::OrrenAccept => {
            assert!(ctx.journal.expects(QuestAction::RanToBeacon));
            assert_eq!(
                text,
                ctx.catalog
                    .profile(NpcId::Orren)
                    .expect("Orren profile")
                    .outcome_text("accept_footing_drill", "footing_drill_accepted")
            );
            assert!(ctx.journal.is_tracked(FIND_YOUR_FOOTING));
            assert_journal_has_no_control_text(ctx);
        }
        TalkWho::OrrenReport => {
            assert!(
                ctx.journal.is_complete(FIND_YOUR_FOOTING),
                "the report must complete the drill"
            );
            assert_eq!(
                text,
                ctx.catalog
                    .profile(NpcId::Orren)
                    .expect("Orren profile")
                    .outcome_text("report_footing_drill", "footing_drill_reported")
            );
            *ctx.phase = DrillCheck::ReportXpWait { frames: 0 };
            return;
        }
    }
    *ctx.phase = DrillCheck::TalkClosePress(who);
}

fn drive_report_xp(ctx: &mut DrillContext, frames: u32) {
    if ctx.journal.pending_completion_xp() > 0 {
        let frames = frames + 1;
        assert!(
            frames <= MAX_OBSERVE_FRAMES,
            "the drill reward was never awarded"
        );
        *ctx.phase = DrillCheck::ReportXpWait { frames };
        return;
    }
    assert_eq!(
        ctx.lifetime_xp(),
        ctx.baseline.report_before_xp + ctx.baseline.reward_xp,
        "the report must award the catalog reward exactly once"
    );
    ctx.baseline.completed_xp = ctx.lifetime_xp();
    spawn_capture(ctx, CaptureAfter::Completion);
}

fn after_talk_closed(ctx: &mut DrillContext, who: TalkWho) {
    *ctx.phase = match who {
        TalkWho::NemiHelp => DrillCheck::Route {
            route: RouteState::new(NEMI_TO_ORREN_ROUTE, None),
            gait: Gait::Walk,
            after: RouteAfter::ToOrrenStatic,
        },
        TalkWho::OrrenAccept => DrillCheck::OpenQuestLogPress,
        TalkWho::OrrenReport => DrillCheck::Route {
            route: RouteState::new(ORREN_TO_TENT_ROUTE, None),
            gait: Gait::Run,
            after: RouteAfter::ToTentBedFinal,
        },
    };
}

/// Default binding labels that must never appear in in-world text.
/// The shipped defaults are checked deliberately, not the player's
/// live bindings: after Jump is rebound to a single letter, a live
/// substring check would degenerate into matching prose words.
fn assert_no_control_labels(text: &str, what: &str) {
    let defaults = Keybinds::default();
    for control in [
        Control::ToggleRun,
        Control::Sprint,
        Control::Jump,
        Control::Dodge,
    ] {
        let label = binding_label(&defaults, control);
        assert!(
            !text.contains(&label),
            "{what} must not name the {control:?} binding {label:?}: {text}"
        );
    }
}

fn assert_journal_has_no_control_text(ctx: &DrillContext) {
    let (quest, _) = ctx
        .journal
        .entries()
        .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
        .expect("the accepted drill has a journal entry");
    assert_no_control_labels(&quest.title, "tracked quest title");
    assert_no_control_labels(&quest.summary, "journal summary");
    for objective in &quest.objectives {
        assert_no_control_labels(&objective.title, "tracked objective title");
        assert_no_control_labels(&objective.directions, "journal directions");
    }
}

fn drive_quest_log(ctx: &mut DrillContext) {
    match *ctx.phase {
        DrillCheck::OpenQuestLogPress => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = DrillCheck::QuestLogSelectPress;
        }
        DrillCheck::QuestLogSelectPress if ctx.menu.is_on(MenuTab::Quest) => {
            let (row, _) = ctx
                .rows
                .iter()
                .find(|(_, row)| row.id == FIND_YOUR_FOOTING)
                .expect("the drill has an active Quest Log row");
            ctx.commands.ecs.trigger(pointer_click(row));
            *ctx.phase = DrillCheck::QuestLogObserve;
        }
        DrillCheck::QuestLogObserve if ctx.menu.is_on(MenuTab::Quest) => {
            assert_eq!(ctx.selection.selected(), Some(FIND_YOUR_FOOTING));
            assert!(ctx.journal.is_tracked(FIND_YOUR_FOOTING));
            spawn_capture(ctx, CaptureAfter::QuestLog);
        }
        DrillCheck::QuestLogToggleOff(click) => {
            if send_ui_click(
                ctx.toggles
                    .iter()
                    .map(|(_, toggle, layout, transform)| (toggle, layout, transform)),
                *ctx.window,
                &mut ctx.pointer,
                click,
                |toggle| toggle.id == FIND_YOUR_FOOTING,
            ) {
                *ctx.phase = click.next().map_or(
                    DrillCheck::QuestLogToggleObserve,
                    DrillCheck::QuestLogToggleOff,
                );
            }
        }
        DrillCheck::QuestLogToggleObserve => {
            assert!(
                !ctx.journal.is_tracked(FIND_YOUR_FOOTING),
                "untracking in the Quest Log must take effect"
            );
            assert_hud_excludes_footing(ctx);
            *ctx.phase = DrillCheck::CloseQuestLogPress;
        }
        DrillCheck::CloseQuestLogPress => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = DrillCheck::QuestLogClosed;
        }
        DrillCheck::QuestLogClosed if !ctx.menu.is_open() => {
            assert_hud_excludes_footing(ctx);
            *ctx.phase = DrillCheck::OpenPauseTripA;
        }
        _ => {}
    }
}

fn assert_hud_excludes_footing(ctx: &DrillContext) {
    let title = ctx
        .journal
        .entries()
        .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
        .map(|(quest, _)| quest.title.as_str())
        .expect("the drill has a journal entry")
        .to_owned();
    assert!(
        ctx.hud
            .displayed_pairs()
            .iter()
            .all(|(quest, _)| quest != &title),
        "the untracked drill must leave the tracked HUD"
    );
}

fn drive_toggle_run(ctx: &mut DrillContext) {
    let (DrillCheck::ToggleRunPress(target) | DrillCheck::ToggleRunObserve(target)) = *ctx.phase
    else {
        return;
    };
    let desired = target != ToggleTarget::NarrowWalkFirst && target != ToggleTarget::NarrowWalkRedo;
    if matches!(*ctx.phase, DrillCheck::ToggleRunPress(_)) && ctx.player.1.run_enabled != desired {
        ctx.keys.press(KeyCode::CapsLock);
    }
    *ctx.phase = DrillCheck::ToggleRunObserve(target);
    if matches!(*ctx.phase, DrillCheck::ToggleRunObserve(_)) && ctx.player.1.run_enabled == desired
    {
        after_toggle_run(ctx, target);
    }
}

fn after_toggle_run(ctx: &mut DrillContext, target: ToggleTarget) {
    *ctx.phase = match target {
        ToggleTarget::BeaconRun => DrillCheck::Route {
            route: RouteState::new(ORREN_TO_BEACON_ROUTE, Some(QuestAction::SprintedToDummy)),
            gait: Gait::Run,
            after: RouteAfter::ToBeacon,
        },
        ToggleTarget::NarrowWalkFirst => DrillCheck::JumpRunUp {
            plan: NARROW_FIRST_PLAN,
            frames: 0,
        },
        ToggleTarget::NarrowWalkRedo => DrillCheck::JumpRunUp {
            plan: NARROW_REDO_PLAN,
            frames: 0,
        },
        ToggleTarget::WideRun => DrillCheck::JumpRunUp {
            plan: WIDE_MISS_PLAN,
            frames: 0,
        },
    };
}

fn drive_dodge(ctx: &mut DrillContext) {
    match *ctx.phase {
        DrillCheck::DodgePress => {
            assert!(ctx.grounded());
            assert!(
                DUMMY_PRACTICE_ZONE.contains_xz(ctx.position().xz()),
                "the dodge must start beside the dummy, at {:?}",
                ctx.position()
            );
            ctx.keys.press(DODGE_KEY);
            *ctx.phase = DrillCheck::DodgeAirWait { frames: 0 };
        }
        DrillCheck::DodgeAirWait { frames } => {
            if ctx.grounded() {
                *ctx.phase = DrillCheck::DodgeLandingWait { frames: 0 };
            } else {
                let frames = frames + 1;
                assert!(
                    frames <= MAX_AIRBORNE_FRAMES,
                    "the dodge never left the ground"
                );
                *ctx.phase = DrillCheck::DodgeAirWait { frames };
            }
        }
        DrillCheck::DodgeLandingWait { frames } => {
            if ctx.grounded() {
                *ctx.phase = DrillCheck::DodgeObserve;
            } else {
                let frames = frames + 1;
                assert!(frames <= MAX_LANDING_FRAMES, "the dodge never landed");
                *ctx.phase = DrillCheck::DodgeLandingWait { frames };
            }
        }
        DrillCheck::DodgeObserve => {
            assert!(
                ctx.journal.expects(QuestAction::ReachedTrainingGround),
                "the dodge beside the dummy must credit"
            );
            *ctx.phase = DrillCheck::Route {
                route: RouteState::new(DUMMY_TO_TENT_ROUTE, None),
                gait: Gait::Run,
                after: RouteAfter::ToTentBedMid,
            };
        }
        _ => {}
    }
}

fn drive_jump(ctx: &mut DrillContext) {
    match *ctx.phase {
        DrillCheck::JumpRunUp { plan, frames } => {
            steer(ctx, plan.target, plan.gait);
            let x = ctx.position().x;
            let crossed = if plan.eastbound {
                x >= plan.trigger_x
            } else {
                x <= plan.trigger_x
            };
            if crossed {
                // Press Jump on the crossing frame itself: deferring
                // to a later frame spends another frame of travel
                // past the trigger before the jump input lands.
                let key = jump_key(ctx);
                ctx.keys.press(key);
                *ctx.phase = DrillCheck::JumpAirWait { plan, frames: 0 };
            } else {
                let frames = frames + 1;
                assert!(
                    frames <= MAX_ROUTE_FRAMES,
                    "the {:?} run-up never reached its jump trigger at {:?}",
                    plan.site,
                    ctx.position()
                );
                *ctx.phase = DrillCheck::JumpRunUp { plan, frames };
            }
        }
        DrillCheck::JumpAirWait { plan, frames } => {
            steer(ctx, plan.target, plan.gait);
            if ctx.grounded() {
                let frames = frames + 1;
                assert!(
                    frames <= MAX_AIRBORNE_FRAMES,
                    "the {:?} jump never left the ground at {:?}",
                    plan.site,
                    ctx.position()
                );
                *ctx.phase = DrillCheck::JumpAirWait { plan, frames };
            } else {
                *ctx.phase = DrillCheck::JumpLandingWait { plan, frames: 0 };
            }
        }
        DrillCheck::JumpLandingWait { plan, frames } => {
            steer(ctx, plan.target, plan.gait);
            if ctx.grounded() {
                *ctx.phase = DrillCheck::JumpObserve(plan);
            } else {
                let frames = frames + 1;
                assert!(
                    frames <= MAX_LANDING_FRAMES,
                    "the {:?} jump never landed at {:?}",
                    plan.site,
                    ctx.position()
                );
                *ctx.phase = DrillCheck::JumpLandingWait { plan, frames };
            }
        }
        DrillCheck::JumpObserve(plan) => observe_jump_landing(ctx, plan),
        _ => {}
    }
}

fn jump_key(ctx: &DrillContext) -> KeyCode {
    match ctx.bindings.get(Control::Jump) {
        Some(Binding::Key(code)) => code,
        other => panic!("Jump must be rebound to a key before jumping, got {other:?}"),
    }
}

fn observe_jump_landing(ctx: &mut DrillContext, plan: JumpPlan) {
    assert!(ctx.grounded(), "the jump must be observed after landing");
    let (zone, below_shelf, next_expect) = match plan.site {
        JumpSite::NarrowFirst | JumpSite::NarrowRedo => (
            NARROW_CROSSING.landing,
            false,
            Some(QuestAction::SprintJumpedWideFissure),
        ),
        JumpSite::WideMiss => (
            WIDE_CROSSING.gap,
            true,
            Some(QuestAction::SprintJumpedWideFissure),
        ),
        JumpSite::WideSuccess => (WIDE_CROSSING.landing, false, None),
    };
    assert_crossing_landing(ctx, plan.site, zone, below_shelf);
    match next_expect {
        Some(action) => assert!(
            ctx.journal.expects(action),
            "the {:?} landing must leave the drill expecting {action:?}",
            plan.site
        ),
        None => assert!(
            ctx.journal
                .expects_fact(crate::quest::FactId::new("reported_find_your_footing")),
            "the {:?} landing must leave the drill expecting the report",
            plan.site
        ),
    }
    *ctx.phase = match plan.site {
        JumpSite::NarrowFirst => DrillCheck::DefeatPress { final_: false },
        JumpSite::NarrowRedo => DrillCheck::Route {
            route: RouteState::new(FAR_BANK_ROUTE, None),
            gait: Gait::Run,
            after: RouteAfter::FarBank,
        },
        JumpSite::WideMiss => DrillCheck::Route {
            route: RouteState::new(RECOVER_SLOPE_ROUTE, None),
            gait: Gait::Run,
            after: RouteAfter::RecoverSlope,
        },
        JumpSite::WideSuccess => DrillCheck::Route {
            route: RouteState::new(WIDE_TO_ORREN_ROUTE, None),
            gait: Gait::Run,
            after: RouteAfter::ToOrrenStaticFinal,
        },
    };
}

fn assert_crossing_landing(
    ctx: &DrillContext,
    site: JumpSite,
    zone: crate::world::training_ground::SurfaceRect,
    below_shelf: bool,
) {
    let position = ctx.position();
    let feet = position - Vec3::Y * PLAYER_GROUND_OFFSET;
    assert!(
        zone.contains_xz(position.xz()),
        "{site:?} must land in its bank zone, landed at {position:?}"
    );
    assert_eq!(
        is_below_shelf_rim(feet),
        below_shelf,
        "{site:?} landing shelf state at {position:?}"
    );
}

fn drive_bed(ctx: &mut DrillContext) {
    match *ctx.phase {
        DrillCheck::BedWait { final_ } => {
            if ctx.grounded() && at_bed(&ctx.nearby) && matches!(*ctx.next, NextState::Unchanged) {
                ctx.keys.press(KeyCode::KeyE);
                *ctx.phase = DrillCheck::SleepMenuSave {
                    day_before: ctx.clock.day(),
                    final_,
                };
            }
        }
        DrillCheck::WaitingBedSave { day_before, final_ } => {
            assert!(ctx.grounded(), "the player must wake grounded");
            assert_eq!(
                ctx.clock.day(),
                day_before + 1,
                "the bed night must advance the day"
            );
            assert_checkpoint_bed(&ctx.run_save, STARTING_TENT_BED);
            *ctx.phase = if final_ {
                assert!(ctx.journal.is_complete(FIND_YOUR_FOOTING));
                DrillCheck::DefeatPress { final_: true }
            } else {
                assert!(
                    ctx.journal.expects(QuestAction::ReachedTrainingGround),
                    "the mid-drill checkpoint must hold the credited exercises"
                );
                DrillCheck::Route {
                    route: RouteState::new(
                        TENT_TO_TRAINING_ROUTE,
                        Some(QuestAction::JumpedNarrowFissure),
                    ),
                    gait: Gait::Run,
                    after: RouteAfter::ReachTrainingFirst,
                }
            };
        }
        _ => {}
    }
}

fn drive_defeat(ctx: &mut DrillContext) {
    let DrillCheck::DefeatPress { final_ } = *ctx.phase else {
        return;
    };
    if !ctx.grounded() || ctx.menu.is_open() || ctx.dialogue.is_open() {
        return;
    }
    let defeated = ctx.player.0;
    defeat(&mut ctx.hits, defeated);
    *ctx.phase = DrillCheck::GoToGameOver {
        defeated,
        click: ClickPhase::Move,
        released_at: None,
        final_,
    };
}

fn drive_after_continue(ctx: &mut DrillContext) {
    let DrillCheck::AfterContinueObserve { final_ } = *ctx.phase else {
        return;
    };
    if !ctx.grounded() {
        return;
    }
    assert!(
        ctx.position()
            .xz()
            .distance(WorldLayout::Campaign.initial_spawn().xz())
            < 0.1,
        "Continue must restore the tent checkpoint arrival, got {:?}",
        ctx.position()
    );
    if final_ {
        assert!(
            ctx.journal.is_complete(FIND_YOUR_FOOTING),
            "completion must survive the later checkpoint reload"
        );
        assert_eq!(
            ctx.lifetime_xp(),
            ctx.baseline.completed_xp,
            "the restored run must keep the one drill reward"
        );
        info!(
            "DRILL SMOKE PASS: completed Find Your Footing on foot with real dialogue, movement, jumps and reporting, restored a mid-drill checkpoint through death, missed and recovered the wide jump, captured the rebound sprint-jump tip at compact width, and kept the completion across a later reload in {:.2}s",
            ctx.run.0.elapsed().as_secs_f64()
        );
        ctx.exit.write(AppExit::Success);
        return;
    }
    assert!(
        ctx.journal.expects(QuestAction::ReachedTrainingGround),
        "the mid-drill checkpoint must restore the pre-narrow drill state"
    );
    assert!(!ctx.journal.is_complete(FIND_YOUR_FOOTING));
    assert!(
        !ctx.journal.is_tracked(FIND_YOUR_FOOTING),
        "the checkpoint must restore the untracked choice"
    );
    assert_eq!(
        ctx.lifetime_xp(),
        ctx.baseline.start_xp,
        "no drill XP may leak across the mid-drill restore"
    );
    *ctx.phase = DrillCheck::Route {
        route: RouteState::new(
            TENT_TO_TRAINING_ROUTE,
            Some(QuestAction::JumpedNarrowFissure),
        ),
        gait: Gait::Run,
        after: RouteAfter::ReachTrainingRedo,
    };
}

fn drive_wide_tip(ctx: &mut DrillContext) {
    match *ctx.phase {
        DrillCheck::WideTipWait { frames } => {
            if ctx
                .tips
                .visible_tip()
                .is_some_and(|tip| tip.id == SPRINT_JUMP_TIP_ID)
            {
                assert_rebound_tip(ctx);
                spawn_capture(ctx, CaptureAfter::WideTip);
            } else {
                let frames = frames + 1;
                assert!(
                    frames <= MAX_OBSERVE_FRAMES,
                    "the sprint-jump tip never appeared at the wide takeoff"
                );
                *ctx.phase = DrillCheck::WideTipWait { frames };
            }
        }
        DrillCheck::WideTipCompact { compact } => {
            let mut compact = compact;
            if compact.tick_settle() {
                assert_rebound_tip(ctx);
                let (_, _, computed) = ctx
                    .tutorial_row
                    .single()
                    .expect("tutorial popup row for compact layout");
                compact.assert_layout(computed, "compact tutorial row");
                spawn_capture(ctx, CaptureAfter::WideTipCompact);
            } else {
                *ctx.phase = DrillCheck::WideTipCompact { compact };
            }
        }
        _ => {}
    }
}

fn assert_rebound_tip(ctx: &DrillContext) {
    let (_, row, _) = ctx.tutorial_row.single().expect("the tutorial popup row");
    assert_eq!(
        row.display,
        Display::Flex,
        "the rebound sprint-jump tip must be visible"
    );
    let text = &ctx
        .tutorial_text
        .single()
        .expect("the tutorial popup text")
        .0;
    let sprint = binding_label(&ctx.bindings, Control::Sprint);
    let jump = binding_label(&ctx.bindings, Control::Jump);
    let sprint_pos = text
        .find(&sprint)
        .unwrap_or_else(|| panic!("the tip must name the Sprint binding {sprint:?}: {text}"));
    let jump_needle = format!("press {jump}");
    let jump_pos = text.find(&jump_needle).unwrap_or_else(|| {
        panic!("the tip must name the rebound Jump binding {jump:?} after Sprint: {text}")
    });
    assert!(
        sprint_pos < jump_pos,
        "the tip must show Sprint before the rebound Jump: {text}"
    );
    assert_ne!(
        jump,
        binding_label(&Keybinds::default(), Control::Jump),
        "the captured tip must use the rebound Jump binding, not the default"
    );
}

fn assert_tips_off(ctx: &DrillContext) {
    if !BEACON_PRACTICE_ZONE.contains_xz(ctx.position().xz()) || !ctx.grounded() {
        return;
    }
    assert!(
        !ctx.tips.is_enabled(),
        "tips must stay disabled during the beacon run"
    );
    assert_eq!(
        ctx.tips.visible_tip(),
        None,
        "no tip may show while tutorials are disabled"
    );
    if let Ok((_, row, _)) = ctx.tutorial_row.single() {
        assert_eq!(
            row.display,
            Display::None,
            "the tutorial popup must hide while tutorials are disabled"
        );
    }
}

fn spawn_capture(ctx: &mut DrillContext, after: CaptureAfter) {
    let shot = capture(&mut ctx.commands, capture_name(after));
    *ctx.phase = DrillCheck::CaptureWait { shot, after };
}

fn capture_name(after: CaptureAfter) -> &'static str {
    match after {
        CaptureAfter::Keybinds => "drill-keybinds",
        CaptureAfter::QuestLog => "drill-quest-log",
        CaptureAfter::NarrowCrossing => "drill-narrow-crossing",
        CaptureAfter::WideCrossing => "drill-wide-crossing",
        CaptureAfter::WideTip => "drill-tutorial-popup",
        CaptureAfter::WideTipCompact => "drill-tutorial-popup-compact",
        CaptureAfter::Completion => "drill-completion",
    }
}

fn drive_capture_wait(ctx: &mut DrillContext) {
    let DrillCheck::CaptureWait { shot, after } = *ctx.phase else {
        return;
    };
    if ctx.captures.contains(shot) {
        return;
    }
    after_capture(ctx, after);
}

fn after_capture(ctx: &mut DrillContext, after: CaptureAfter) {
    *ctx.phase = match after {
        CaptureAfter::Keybinds => DrillCheck::TripARebindNav {
            remaining: steps_to_jump_primary(),
        },
        CaptureAfter::QuestLog => DrillCheck::QuestLogToggleOff(ClickPhase::Move),
        CaptureAfter::NarrowCrossing => DrillCheck::ToggleRunPress(ToggleTarget::NarrowWalkFirst),
        CaptureAfter::WideCrossing => DrillCheck::ToggleRunPress(ToggleTarget::WideRun),
        CaptureAfter::WideTip => {
            let compact = CompactCapture::new(COMPACT_TIP_SIZE, 2);
            resize_tip_row(ctx, |row| {
                compact.resize_node(row);
                row.right = Val::Auto;
            });
            DrillCheck::WideTipCompact { compact }
        }
        CaptureAfter::WideTipCompact => DrillCheck::JumpRunUp {
            plan: WIDE_SUCCESS_PLAN,
            frames: 0,
        },
        CaptureAfter::Completion => DrillCheck::TalkClosePress(TalkWho::OrrenReport),
    };
    if after == CaptureAfter::WideTipCompact {
        resize_tip_row(ctx, |row| {
            row.width = Val::Auto;
            row.right = px(0);
        });
    }
}

/// Resize or restore the tutorial popup row through a deferred
/// insert, keeping the row query shared so it can coexist with the
/// tracked-quest HUD query in this one driver system.
fn resize_tip_row(ctx: &mut DrillContext, edit: impl FnOnce(&mut Node)) {
    if let Ok((entity, row, _)) = ctx.tutorial_row.single() {
        let mut row = row.clone();
        edit(&mut row);
        ctx.commands.ecs.entity(entity).insert(row);
    }
}

pub(super) fn drive_sleep_menu(
    mut phase: ResMut<DrillCheck>,
    texts: Query<&Text>,
    allocation: Res<SleepAllocation>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    keys.reset_all();
    if allocation.is_open() {
        if allocation.accepts_input() {
            keys.press(KeyCode::Enter);
        }
        return;
    }
    if let DrillCheck::SleepMenuSave { day_before, final_ } = *phase {
        assert_bed_menu_offers_save(&texts);
        keys.press(KeyCode::Enter);
        *phase = DrillCheck::WaitingBedSave { day_before, final_ };
    }
}

pub(super) fn drive_game_over(
    mut phase: ResMut<DrillCheck>,
    player: Single<(Entity, &DeathAnimation), (With<Player>, With<Dead>)>,
    animations: Query<&AnimationPlayer>,
    button: Single<(&Visibility, &ComputedNode, &UiGlobalTransform), With<ContinueAfterDeath>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
    time: Res<Time<Virtual>>,
) {
    let DrillCheck::GoToGameOver {
        defeated,
        click,
        released_at,
        final_,
    } = *phase
    else {
        panic!("drill smoke entered GameOver unexpectedly in {:?}", *phase);
    };
    let (entity, death) = *player;
    assert_eq!(entity, defeated);
    let animation = animations
        .get(death.players[0])
        .expect("the player animation must stay bound during GameOver")
        .animation(death.clip)
        .expect("the collapse clip must remain active during GameOver");
    let (visibility, layout, transform) = *button;
    if let Some(released) = released_at {
        assert!(
            time.elapsed() - released < CONTINUE_RESPONSE_DEADLINE,
            "clicking Continue did not leave Game Over"
        );
        return;
    }
    if *visibility != Visibility::Inherited
        || !animation.is_finished()
        || !super::input::send_click_at(*window, &mut pointer, layout, transform, click)
    {
        return;
    }
    let next_click = click.next();
    *phase = DrillCheck::GoToGameOver {
        defeated,
        click: next_click.unwrap_or(click),
        released_at: next_click.is_none().then(|| time.elapsed()),
        final_,
    };
}

pub(super) fn drive_paused(
    commands: SmokeCommands,
    captures: Query<(), With<Screenshot>>,
    phase: ResMut<DrillCheck>,
    settings_menu: Res<SettingsMenu>,
    tips: Res<TutorialTips>,
    bindings: Res<Keybinds>,
    config: Res<ConfigFile>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    pause_panel: Single<&Visibility, With<PausePanel>>,
    settings_panel: Single<&Visibility, With<SettingsPanel>>,
    pause_buttons: Query<(&PauseAction, &ComputedNode, &UiGlobalTransform)>,
    settings_buttons: Query<(&SettingsAction, &ComputedNode, &UiGlobalTransform)>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    pointer: MessageWriter<PointerInput>,
) {
    keys.reset_all();
    mouse.reset_all();
    match *phase {
        DrillCheck::TripBClickSettings(_)
        | DrillCheck::TripBWaitSettings
        | DrillCheck::TripBOpenGameplay(_)
        | DrillCheck::TripBWaitGameplay
        | DrillCheck::TripBToggleTutorialsOn(_)
        | DrillCheck::TripBVerify
        | DrillCheck::TripBCloseSettings
        | DrillCheck::TripBResume(_) => drive_trip_b_paused(
            phase,
            settings_menu,
            tips,
            bindings,
            config,
            keys,
            pause_panel,
            settings_panel,
            pause_buttons,
            settings_buttons,
            window,
            pointer,
        ),
        _ => drive_trip_a_paused(
            commands,
            captures,
            phase,
            settings_menu,
            tips,
            bindings,
            config,
            keys,
            pause_panel,
            settings_panel,
            pause_buttons,
            settings_buttons,
            window,
            pointer,
        ),
    }
}

/// Settle the Keybinds page, capture it, and resume the rebind
/// navigation once the shot lands. The capture wait must resolve here:
/// the playing-state driver that handles other captures never runs
/// while paused.
fn drive_keybinds_capture(
    commands: &mut SmokeCommands,
    captures: &Query<(), With<Screenshot>>,
    phase: &mut DrillCheck,
    keybinds_open: bool,
) {
    match *phase {
        DrillCheck::TripAWaitKeybinds { frames } if keybinds_open => {
            if frames < KEYBINDS_CAPTURE_SETTLE_FRAMES {
                *phase = DrillCheck::TripAWaitKeybinds { frames: frames + 1 };
            } else {
                let shot = capture(commands, capture_name(CaptureAfter::Keybinds));
                *phase = DrillCheck::CaptureWait {
                    shot,
                    after: CaptureAfter::Keybinds,
                };
            }
        }
        DrillCheck::CaptureWait {
            shot,
            after: CaptureAfter::Keybinds,
        } if !captures.contains(shot) => {
            *phase = DrillCheck::TripARebindNav {
                remaining: steps_to_jump_primary(),
            };
        }
        _ => {}
    }
}

/// Check the rebound Jump key landed in memory and in the isolated
/// config, then close Settings.
fn verify_trip_a_rebind(
    phase: &mut DrillCheck,
    settings_menu: &SettingsMenu,
    bindings: &Keybinds,
    config: &ConfigFile,
) {
    assert_eq!(settings_menu.rebind_capture(), None);
    assert_eq!(
        bindings.get(Control::Jump),
        Some(Binding::Key(REBOUND_JUMP_KEY)),
        "Jump must be rebound to the chosen key"
    );
    assert_eq!(
        load_keybinds(config.0.as_deref()).get(Control::Jump),
        Some(Binding::Key(REBOUND_JUMP_KEY)),
        "the rebound Jump key must persist to the isolated config"
    );
    *phase = DrillCheck::TripACloseSettings;
}

fn drive_trip_a_paused(
    mut commands: SmokeCommands,
    captures: Query<(), With<Screenshot>>,
    mut phase: ResMut<DrillCheck>,
    settings_menu: Res<SettingsMenu>,
    tips: Res<TutorialTips>,
    bindings: Res<Keybinds>,
    config: Res<ConfigFile>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    pause_panel: Single<&Visibility, With<PausePanel>>,
    settings_panel: Single<&Visibility, With<SettingsPanel>>,
    pause_buttons: Query<(&PauseAction, &ComputedNode, &UiGlobalTransform)>,
    settings_buttons: Query<(&SettingsAction, &ComputedNode, &UiGlobalTransform)>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
) {
    match *phase {
        DrillCheck::TripAClickSettings(click) => {
            if *pause_panel == Visibility::Visible
                && send_ui_click(pause_buttons, *window, &mut pointer, click, |kind| {
                    **kind == PauseAction::Settings
                })
            {
                *phase = click.next().map_or(
                    DrillCheck::TripAWaitSettings,
                    DrillCheck::TripAClickSettings,
                );
            }
        }
        DrillCheck::TripAWaitSettings => {
            if settings_menu.is_open() && **settings_panel == Visibility::Inherited {
                *phase = DrillCheck::TripAOpenGameplay(ClickPhase::Move);
            }
        }
        DrillCheck::TripAOpenGameplay(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::OpenGameplay
            }) {
                *phase = click
                    .next()
                    .map_or(DrillCheck::TripAWaitGameplay, DrillCheck::TripAOpenGameplay);
            }
        }
        DrillCheck::TripAWaitGameplay => {
            *phase = DrillCheck::TripAToggleTutorialsOff(ClickPhase::Move);
        }
        DrillCheck::TripAToggleTutorialsOff(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::ToggleTutorials
            }) {
                *phase = click
                    .next()
                    .map_or(DrillCheck::TripAVerify, DrillCheck::TripAToggleTutorialsOff);
            }
        }
        DrillCheck::TripAVerify => {
            assert!(!tips.is_enabled(), "tutorials must be off after the toggle");
            assert!(
                !load_tutorials(config.0.as_deref()),
                "the tutorials preference must persist to the isolated config"
            );
            *phase = DrillCheck::TripABackFromGameplay(ClickPhase::Move);
        }
        DrillCheck::TripABackFromGameplay(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::Back
            }) {
                *phase = click.next().map_or(
                    DrillCheck::TripAWaitCategories,
                    DrillCheck::TripABackFromGameplay,
                );
            }
        }
        DrillCheck::TripAWaitCategories => {
            *phase = DrillCheck::TripAOpenControls(ClickPhase::Move);
        }
        DrillCheck::TripAOpenControls(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::OpenControls
            }) {
                *phase = click
                    .next()
                    .map_or(DrillCheck::TripAWaitControls, DrillCheck::TripAOpenControls);
            }
        }
        DrillCheck::TripAWaitControls => {
            *phase = DrillCheck::TripAOpenKeybinds(ClickPhase::Move);
        }
        DrillCheck::TripAOpenKeybinds(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::Keybinds
            }) {
                *phase = click.next().map_or(
                    DrillCheck::TripAWaitKeybinds { frames: 0 },
                    DrillCheck::TripAOpenKeybinds,
                );
            }
        }
        DrillCheck::TripAWaitKeybinds { .. }
        | DrillCheck::CaptureWait {
            after: CaptureAfter::Keybinds,
            ..
        } => drive_keybinds_capture(
            &mut commands,
            &captures,
            &mut phase,
            settings_menu.is_keybinds_open(),
        ),
        DrillCheck::TripARebindNav { remaining } => {
            if remaining == 0 {
                *phase = DrillCheck::TripAPressRebindEnter;
            } else {
                keys.press(KeyCode::ArrowDown);
                *phase = DrillCheck::TripARebindNav {
                    remaining: remaining - 1,
                };
            }
        }
        DrillCheck::TripAPressRebindEnter => {
            keys.press(KeyCode::Enter);
            *phase = DrillCheck::TripAWaitCapture;
        }
        DrillCheck::TripAWaitCapture => {
            assert_eq!(
                settings_menu.rebind_capture(),
                Some((Control::Jump, KeybindSlot::Primary)),
                "keyboard navigation must land capture on the Jump primary row"
            );
            *phase = DrillCheck::TripAPressJumpKey;
        }
        DrillCheck::TripAPressJumpKey => {
            keys.press(REBOUND_JUMP_KEY);
            *phase = DrillCheck::TripAVerifyRebind;
        }
        DrillCheck::TripAVerifyRebind => {
            verify_trip_a_rebind(&mut phase, &settings_menu, &bindings, &config);
        }
        // Escape is Settings' Back action: keybinds pane first, then
        // the general screen, until the menu closes to the pause menu.
        DrillCheck::TripACloseSettings => {
            if settings_menu.is_open() {
                keys.press(KeyCode::Escape);
            } else {
                *phase = DrillCheck::TripAResume(ClickPhase::Move);
            }
        }
        DrillCheck::TripAResume(click)
            if **pause_panel == Visibility::Visible
                && send_ui_click(pause_buttons, *window, &mut pointer, click, |kind| {
                    **kind == PauseAction::Resume
                }) =>
        {
            *phase = click.next().map_or(
                DrillCheck::ToggleRunPress(ToggleTarget::BeaconRun),
                DrillCheck::TripAResume,
            );
        }
        _ => {}
    }
}

fn drive_trip_b_paused(
    mut phase: ResMut<DrillCheck>,
    settings_menu: Res<SettingsMenu>,
    tips: Res<TutorialTips>,
    _bindings: Res<Keybinds>,
    config: Res<ConfigFile>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    pause_panel: Single<&Visibility, With<PausePanel>>,
    settings_panel: Single<&Visibility, With<SettingsPanel>>,
    pause_buttons: Query<(&PauseAction, &ComputedNode, &UiGlobalTransform)>,
    settings_buttons: Query<(&SettingsAction, &ComputedNode, &UiGlobalTransform)>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
) {
    match *phase {
        DrillCheck::TripBClickSettings(click) => {
            if *pause_panel == Visibility::Visible
                && send_ui_click(pause_buttons, *window, &mut pointer, click, |kind| {
                    **kind == PauseAction::Settings
                })
            {
                *phase = click.next().map_or(
                    DrillCheck::TripBWaitSettings,
                    DrillCheck::TripBClickSettings,
                );
            }
        }
        DrillCheck::TripBWaitSettings => {
            if settings_menu.is_open() && **settings_panel == Visibility::Inherited {
                *phase = DrillCheck::TripBOpenGameplay(ClickPhase::Move);
            }
        }
        DrillCheck::TripBOpenGameplay(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::OpenGameplay
            }) {
                *phase = click
                    .next()
                    .map_or(DrillCheck::TripBWaitGameplay, DrillCheck::TripBOpenGameplay);
            }
        }
        DrillCheck::TripBWaitGameplay => {
            *phase = DrillCheck::TripBToggleTutorialsOn(ClickPhase::Move);
        }
        DrillCheck::TripBToggleTutorialsOn(click) => {
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::ToggleTutorials
            }) {
                *phase = click
                    .next()
                    .map_or(DrillCheck::TripBVerify, DrillCheck::TripBToggleTutorialsOn);
            }
        }
        DrillCheck::TripBVerify => {
            assert!(tips.is_enabled(), "tutorials must be back on");
            assert!(
                load_tutorials(config.0.as_deref()),
                "the re-enabled tutorials must persist to the isolated config"
            );
            *phase = DrillCheck::TripBCloseSettings;
        }
        DrillCheck::TripBCloseSettings => {
            if settings_menu.is_open() {
                keys.press(KeyCode::Escape);
            } else {
                *phase = DrillCheck::TripBResume(ClickPhase::Move);
            }
        }
        DrillCheck::TripBResume(click)
            if **pause_panel == Visibility::Visible
                && send_ui_click(pause_buttons, *window, &mut pointer, click, |kind| {
                    **kind == PauseAction::Resume
                }) =>
        {
            *phase = click.next().map_or(
                DrillCheck::WideTipWait { frames: 0 },
                DrillCheck::TripBResume,
            );
        }
        _ => {}
    }
}

/// Menu-down steps from the first keybind row to Jump's primary row:
/// two rows (primary, secondary) per preceding Gameplay control.
fn steps_to_jump_primary() -> u32 {
    let preceding = Control::VARIANTS
        .iter()
        .take_while(|control| **control != Control::Jump)
        .filter(|control| control.keybind_category() == KeybindCategory::Gameplay)
        .count();
    u32::try_from(preceding * 2).expect("keybind navigation steps fit in u32")
}
