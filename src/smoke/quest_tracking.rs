//! Desktop smoke scenario verifying quest tracking end to end (#703).
//!
//! Exercises default tracking, objective updates, the Settings auto-tracking
//! preference in an isolated config file, manual checkboxes, oldest-first
//! eviction at capacity, Quest Log and HUD agreement, bed-checkpoint
//! restoration, and terminal quest removal without backfilling.
use super::{
    ClickPhase, SmokeCommands, capture,
    input::{send_click_at, send_ui_click},
    world,
};
use crate::{
    GameState,
    camera::Orbit,
    combat::{Dead, Hit},
    combat_feedback::DeathAnimation,
    config::{ConfigFile, load_auto_track_new_quests},
    dialogue::{Dialogue, Page, Screen},
    dungeon::HATCH,
    interaction::{InteractionTarget, Nearby, Target},
    nemi::Nemi,
    player::{Dodge, PLAYER_GROUND_OFFSET, Player},
    player_menu::{MenuTab, PlayerMenu},
    quest::{
        AUDITOR_MEETING, AutoTrackNewQuests, LAST_LIGHT, OLD_RELAY, QuestAction, QuestId,
        QuestJournal, QuestOutcome, QuestStatus, RELIGHT_BEACON, REST_BEFORE_THE_RELAY, WORM_NEST,
    },
    save::{RespawnClock, RunSave, STARTING_TENT_BED, SaveSlot},
    terrain::walkable_height,
    ui::{
        Action as PauseAction, PausePanel,
        death_screen::ContinueAfterDeath,
        quest_hud::{TrackedQuestHudRead, tracked_pairs},
        quest_ui::{QuestRow, QuestSelection, QuestSubtab, QuestSubtabButton, QuestTrackToggle},
        settings::{
            Action as SettingsAction, ActionLabel as SettingsActionLabel, SettingsMenu,
            SettingsPanel,
        },
        sleep_allocation::SleepAllocation,
    },
    weapon::{GRIP_SIDE, WeaponAttack},
    world::SmokeRun,
};
use avian3d::prelude::*;
use bevy::{
    app::AppExit, ecs::system::SystemParam, picking::pointer::PointerInput, prelude::*,
    render::view::screenshot::Screenshot, window::PrimaryWindow,
};
use std::time::Duration;

const NEMI_APPROACH_OFFSET_M: f32 = 1.5;
const HATCH_APPROACH_OFFSET_M: f32 = 1.35;
const CORE_APPROACH_OFFSET_M: f32 = 1.65;
const GROUND_PROBE_HEIGHT_M: f32 = 1.4;
const GROUND_PROBE_RANGE_M: f32 = 6.0;
const WORM_NEST_PROBE_Y_M: f32 = 4.0;
const OVERLOOK_PROBE: Vec3 = Vec3::new(-117.0, 18.0, 70.0);
const OVERLOOK_PROBE_RANGE_M: f32 = 8.0;
const COURTYARD_PROBE: Vec3 = Vec3::new(3.8, 4.0, -4.5);
const COURTYARD_LOOK_TARGET: Vec3 = Vec3::new(0.0, 2.5, 5.0);
const COURTYARD_PITCH_RAD: f32 = 0.14;
const CONTINUE_RESPONSE_DEADLINE: Duration = Duration::from_millis(500);

const ALL_ACTIVE_FOUR: [QuestId; 4] = [LAST_LIGHT, OLD_RELAY, WORM_NEST, AUDITOR_MEETING];

#[derive(Resource, Clone, Copy, Debug, Default)]
pub(super) enum QuestTrackingCheck {
    #[default]
    Start,
    VerifyDefault,
    PlaceAtNemi,
    TalkToNemi,
    ChooseHelpTopic,
    DismissNemiReply,
    SettleAfterNemi,
    VerifyObjectiveChanged,
    OpenPause,

    ClickPauseSettings(ClickPhase),
    WaitSettingsOpen,
    OpenGameplay(ClickPhase),
    WaitGameplayOpen,
    VerifyAutoTrackOn,
    ToggleAutoTrackOff(ClickPhase),
    VerifyAutoTrackOff,
    CaptureSettings,
    WaitSettingsCapture(Entity),
    BackFromGameplay(ClickPhase),
    WaitSettingsListAfterGameplay,
    CloseSettings(ClickPhase),
    WaitPauseAfterSettings,
    ResumeFromPause(ClickPhase),

    PlaceAtHatch,
    InspectHatch,
    DismissHatchNotice,
    VisitWormNest,
    WaitWormNestActive,
    VisitOverlook,
    WaitOverlookActive,
    SettleUntracked,
    VerifyUntrackedActivations,

    OpenLogForEviction,
    VerifyInitialLog,
    ClickEvictionToggle {
        quest: QuestId,
        click: ClickPhase,
    },
    VerifyEvictionToggle(QuestId),
    CaptureLog,
    WaitLogCapture(Entity),
    CloseLogAfterEviction,
    SettleHudAfterEviction,
    VerifyHudAfterEviction,
    CaptureHud,
    WaitHudCapture(Entity),

    GoToTentBed,
    OpenTentBedMenu,
    SleepMenuSave {
        day_before: u32,
    },
    WaitingBedSave {
        day_before: u32,
    },

    OpenLogToDiverge,
    VerifyLogBeforeDiverge,
    ClickDivergeToggle {
        quest: QuestId,
        click: ClickPhase,
    },
    VerifyDivergeToggle(QuestId),
    CloseLogAfterDiverge,
    SettleHudAfterDiverge,
    VerifyHudAfterDiverge,

    PlaceAtNemiToAttack,
    AimAndAttackNemi,
    WaitNemiFailed,
    SettleAfterFailure,
    VerifyFailedDisappeared,
    DefeatForContinue,

    GoToGameOver {
        defeated: Entity,
        click: ClickPhase,
        released_at: Option<Duration>,
    },
    SettleAfterContinue,
    VerifyRestoredOrder,
    CaptureRestored,
    WaitRestoredCapture(Entity),

    OpenLogAfterContinue,
    VerifyRestoredLog,
    RetrackLastLight(ClickPhase),
    VerifyRetrackLastLight,
    CloseLogAfterRetrack,
    SettleHudBeforeCore,
    VerifyHudBeforeCore,

    PlaceAtCore,
    CollectCore,
    DismissCoreNotice,
    PlaceAtNemiForCore,
    TalkNemiForCore,
    ChooseCoreTopic,
    DismissCoreReply,
    SettleAfterCompletion,
    VerifyCompletedDisappeared,
    CaptureTerminal,
    WaitTerminalCapture(Entity),

    OpenLogAfterCompletion,
    VerifyActiveLogAfterCompletion,
    ClickCompletedSubtab(ClickPhase),
    VerifyCompletedLog,
    CaptureCompletedLog,
    WaitCompletedLogCapture(Entity),
    Done,
}

#[derive(SystemParam)]
pub(super) struct PlayingContext<'w, 's> {
    phase: ResMut<'w, QuestTrackingCheck>,
    run: Res<'w, SmokeRun>,
    config: Res<'w, ConfigFile>,
    auto_track: Res<'w, AutoTrackNewQuests>,
    save_slot: Res<'w, SaveSlot>,
    run_save: Res<'w, RunSave>,
    clock: Res<'w, RespawnClock>,
    next: Res<'w, NextState<GameState>>,
    journal: Res<'w, QuestJournal>,
    dialogue: Res<'w, Dialogue>,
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
    spatial: SpatialQuery<'w, 's>,
    window: Single<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static WeaponAttack,
        ),
        (Without<Dead>, Without<Nemi>, Without<Target>),
    >,
    nemi: Single<
        'w,
        's,
        (Entity, &'static Transform),
        (With<Nemi>, Without<Player>, Without<Target>),
    >,
    targets: Query<'w, 's, (&'static Target, &'static Transform), (Without<Player>, Without<Nemi>)>,
    rows: Query<'w, 's, &'static QuestRow>,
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
    subtabs: Query<
        'w,
        's,
        (
            &'static QuestSubtabButton,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
}

pub(super) fn drive_playing(mut ctx: PlayingContext) {
    ctx.keys.reset_all();
    ctx.mouse.reset_all();
    if matches!(
        *ctx.phase,
        QuestTrackingCheck::Start
            | QuestTrackingCheck::VerifyDefault
            | QuestTrackingCheck::PlaceAtNemi
            | QuestTrackingCheck::TalkToNemi
            | QuestTrackingCheck::ChooseHelpTopic
            | QuestTrackingCheck::DismissNemiReply
            | QuestTrackingCheck::SettleAfterNemi
            | QuestTrackingCheck::VerifyObjectiveChanged
            | QuestTrackingCheck::OpenPause
            | QuestTrackingCheck::PlaceAtHatch
            | QuestTrackingCheck::InspectHatch
            | QuestTrackingCheck::DismissHatchNotice
            | QuestTrackingCheck::VisitWormNest
            | QuestTrackingCheck::WaitWormNestActive
            | QuestTrackingCheck::VisitOverlook
            | QuestTrackingCheck::WaitOverlookActive
            | QuestTrackingCheck::SettleUntracked
            | QuestTrackingCheck::VerifyUntrackedActivations
    ) {
        drive_intro_and_untracked(&mut ctx);
    } else if matches!(
        *ctx.phase,
        QuestTrackingCheck::OpenLogForEviction
            | QuestTrackingCheck::VerifyInitialLog
            | QuestTrackingCheck::ClickEvictionToggle { .. }
            | QuestTrackingCheck::VerifyEvictionToggle(_)
            | QuestTrackingCheck::CaptureLog
            | QuestTrackingCheck::WaitLogCapture(_)
            | QuestTrackingCheck::CloseLogAfterEviction
            | QuestTrackingCheck::SettleHudAfterEviction
            | QuestTrackingCheck::VerifyHudAfterEviction
            | QuestTrackingCheck::CaptureHud
            | QuestTrackingCheck::WaitHudCapture(_)
    ) {
        drive_eviction(&mut ctx);
    } else if matches!(
        *ctx.phase,
        QuestTrackingCheck::GoToTentBed
            | QuestTrackingCheck::OpenTentBedMenu
            | QuestTrackingCheck::SleepMenuSave { .. }
            | QuestTrackingCheck::WaitingBedSave { .. }
            | QuestTrackingCheck::OpenLogToDiverge
            | QuestTrackingCheck::VerifyLogBeforeDiverge
            | QuestTrackingCheck::ClickDivergeToggle { .. }
            | QuestTrackingCheck::VerifyDivergeToggle(_)
            | QuestTrackingCheck::CloseLogAfterDiverge
            | QuestTrackingCheck::SettleHudAfterDiverge
            | QuestTrackingCheck::VerifyHudAfterDiverge
    ) {
        drive_bed_and_diverge(&mut ctx);
    } else if matches!(
        *ctx.phase,
        QuestTrackingCheck::PlaceAtNemiToAttack
            | QuestTrackingCheck::AimAndAttackNemi
            | QuestTrackingCheck::WaitNemiFailed
            | QuestTrackingCheck::SettleAfterFailure
            | QuestTrackingCheck::VerifyFailedDisappeared
            | QuestTrackingCheck::DefeatForContinue
            | QuestTrackingCheck::GoToGameOver { .. }
            | QuestTrackingCheck::SettleAfterContinue
            | QuestTrackingCheck::VerifyRestoredOrder
            | QuestTrackingCheck::CaptureRestored
            | QuestTrackingCheck::WaitRestoredCapture(_)
    ) {
        drive_fail_and_restore(&mut ctx);
    } else if matches!(
        *ctx.phase,
        QuestTrackingCheck::OpenLogAfterContinue
            | QuestTrackingCheck::VerifyRestoredLog
            | QuestTrackingCheck::RetrackLastLight(_)
            | QuestTrackingCheck::VerifyRetrackLastLight
            | QuestTrackingCheck::CloseLogAfterRetrack
            | QuestTrackingCheck::SettleHudBeforeCore
            | QuestTrackingCheck::VerifyHudBeforeCore
    ) {
        drive_post_reload_log(&mut ctx);
    } else {
        drive_completion(&mut ctx);
    }
}

fn drive_intro_and_untracked(ctx: &mut PlayingContext) {
    let phase = *ctx.phase;
    match phase {
        QuestTrackingCheck::Start if ctx.player.1.grounded => {
            let temp_dir = std::env::temp_dir();
            assert!(
                ctx.config
                    .0
                    .as_deref()
                    .is_some_and(|path| path.starts_with(&temp_dir)),
                "quest tracking smoke must use an isolated temporary config"
            );
            assert!(
                ctx.save_slot
                    .directory()
                    .is_some_and(|dir| dir.starts_with(&temp_dir)),
                "quest tracking smoke must use an isolated temporary save directory"
            );
            assert!(ctx.auto_track.0 && ctx.journal.auto_track_enabled());
            *ctx.phase = QuestTrackingCheck::VerifyDefault;
        }
        QuestTrackingCheck::VerifyDefault => {
            assert!(ctx.journal.expects_fact(crate::quest::TALKED_TO_NEMI));
            assert_hud_matches(&ctx.hud, &ctx.journal, &[LAST_LIGHT]);
            *ctx.phase = QuestTrackingCheck::PlaceAtNemi;
        }
        QuestTrackingCheck::PlaceAtNemi => {
            let (nemi_entity, nemi_transform) = *ctx.nemi;
            place_player_at(
                ctx,
                &[nemi_entity],
                nemi_transform.translation
                    + Vec3::Z * NEMI_APPROACH_OFFSET_M
                    + Vec3::Y * GROUND_PROBE_HEIGHT_M,
                GROUND_PROBE_RANGE_M,
            );
            *ctx.phase = QuestTrackingCheck::TalkToNemi;
        }
        QuestTrackingCheck::TalkToNemi if ctx.dialogue.is_open() => {
            *ctx.phase = QuestTrackingCheck::ChooseHelpTopic;
        }
        QuestTrackingCheck::TalkToNemi
            if matches!(ctx.nearby.0, Some((_, InteractionTarget::Talk))) =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = QuestTrackingCheck::ChooseHelpTopic;
        }
        QuestTrackingCheck::ChooseHelpTopic if ctx.dialogue.is_open() => {
            assert!(matches!(
                ctx.dialogue.screen(),
                Some(Screen::Conversation {
                    page: Page::Topics,
                    ..
                })
            ));
            ctx.keys.press(KeyCode::Enter);
            *ctx.phase = QuestTrackingCheck::DismissNemiReply;
        }
        QuestTrackingCheck::DismissNemiReply
            if ctx.dialogue.is_open() && ctx.journal.expects(QuestAction::RecoveredCore) =>
        {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = QuestTrackingCheck::SettleAfterNemi;
        }
        QuestTrackingCheck::SettleAfterNemi if !ctx.dialogue.is_open() => {
            *ctx.phase = QuestTrackingCheck::VerifyObjectiveChanged;
        }
        QuestTrackingCheck::VerifyObjectiveChanged => {
            assert_objective_advanced(&ctx.journal, LAST_LIGHT, QuestAction::RecoveredCore);
            assert_hud_matches(&ctx.hud, &ctx.journal, &[LAST_LIGHT]);
            *ctx.phase = QuestTrackingCheck::OpenPause;
        }
        QuestTrackingCheck::OpenPause => {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = QuestTrackingCheck::ClickPauseSettings(ClickPhase::Move);
        }
        QuestTrackingCheck::PlaceAtHatch => {
            place_player_at(
                ctx,
                &[],
                HATCH + Vec3::Z * HATCH_APPROACH_OFFSET_M + Vec3::Y * GROUND_PROBE_HEIGHT_M,
                GROUND_PROBE_RANGE_M,
            );
            *ctx.phase = QuestTrackingCheck::InspectHatch;
        }
        QuestTrackingCheck::InspectHatch
            if matches!(
                ctx.nearby.0,
                Some((
                    _,
                    InteractionTarget::Dungeon(crate::dungeon::DungeonTarget::Hatch)
                ))
            ) =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = QuestTrackingCheck::DismissHatchNotice;
        }
        QuestTrackingCheck::DismissHatchNotice
            if ctx.dialogue.is_open()
                && ctx.journal.status(OLD_RELAY) == Some(QuestStatus::Active) =>
        {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = QuestTrackingCheck::VisitWormNest;
        }
        QuestTrackingCheck::VisitWormNest if !ctx.dialogue.is_open() => {
            let ledge = crate::worm_nest::SURFACE_RETURN_LEDGE;
            // Face south before visiting Overlook so the valley light starts behind the camera.
            ctx.orbit.yaw = std::f32::consts::PI;
            place_player_at(
                ctx,
                &[],
                Vec3::new(ledge.x, WORM_NEST_PROBE_Y_M, ledge.z),
                GROUND_PROBE_RANGE_M,
            );
            *ctx.phase = QuestTrackingCheck::WaitWormNestActive;
        }
        QuestTrackingCheck::WaitWormNestActive
            if ctx.journal.status(WORM_NEST) == Some(QuestStatus::Active) =>
        {
            *ctx.phase = QuestTrackingCheck::VisitOverlook;
        }
        QuestTrackingCheck::VisitOverlook => {
            ctx.orbit.yaw = std::f32::consts::PI;
            place_player_at(ctx, &[], OVERLOOK_PROBE, OVERLOOK_PROBE_RANGE_M);
            *ctx.phase = QuestTrackingCheck::WaitOverlookActive;
        }
        QuestTrackingCheck::WaitOverlookActive
            if ctx.journal.status(AUDITOR_MEETING) == Some(QuestStatus::Active) =>
        {
            place_in_courtyard(ctx);
            *ctx.phase = QuestTrackingCheck::SettleUntracked;
        }
        QuestTrackingCheck::SettleUntracked => {
            *ctx.phase = QuestTrackingCheck::VerifyUntrackedActivations;
        }
        QuestTrackingCheck::VerifyUntrackedActivations => {
            for id in ALL_ACTIVE_FOUR {
                assert_eq!(ctx.journal.status(id), Some(QuestStatus::Active));
            }
            assert!(!ctx.journal.auto_track_enabled());
            assert_eq!(
                ctx.journal.tracked_quests(),
                [LAST_LIGHT],
                "auto-tracking off must leave newly started quests untracked"
            );
            assert_hud_matches(&ctx.hud, &ctx.journal, &[LAST_LIGHT]);
            *ctx.phase = QuestTrackingCheck::OpenLogForEviction;
        }
        _ => {}
    }
}

fn drive_eviction(ctx: &mut PlayingContext) {
    let phase = *ctx.phase;
    match phase {
        QuestTrackingCheck::OpenLogForEviction => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::VerifyInitialLog;
        }
        QuestTrackingCheck::VerifyInitialLog if ctx.menu.is_on(MenuTab::Quest) => {
            assert!(
                ctx.hud.displayed_pairs().is_empty(),
                "HUD tracked quests must hide while Quest Log is open"
            );
            assert_eq!(ctx.selection.selected(), Some(LAST_LIGHT));
            assert_active_rows(&ctx.rows, &ALL_ACTIVE_FOUR);
            assert_toggles(
                &ctx.toggles,
                &[
                    (LAST_LIGHT, true),
                    (OLD_RELAY, false),
                    (WORM_NEST, false),
                    (AUDITOR_MEETING, false),
                ],
            );
            *ctx.phase = QuestTrackingCheck::ClickEvictionToggle {
                quest: WORM_NEST,
                click: ClickPhase::Move,
            };
        }
        QuestTrackingCheck::ClickEvictionToggle { quest, click }
            if send_ui_click(
                ctx.toggles
                    .iter()
                    .map(|(_, toggle, layout, transform)| (toggle, layout, transform)),
                *ctx.window,
                &mut ctx.pointer,
                click,
                |toggle| toggle.id == quest,
            ) =>
        {
            *ctx.phase = click.next().map_or(
                QuestTrackingCheck::VerifyEvictionToggle(quest),
                |next_click| QuestTrackingCheck::ClickEvictionToggle {
                    quest,
                    click: next_click,
                },
            );
        }
        QuestTrackingCheck::VerifyEvictionToggle(quest) => {
            assert_eq!(
                ctx.selection.selected(),
                Some(LAST_LIGHT),
                "checking rows must never change the displayed details"
            );
            if quest == WORM_NEST {
                assert_eq!(ctx.journal.tracked_quests(), [LAST_LIGHT, WORM_NEST]);
                assert_toggles(
                    &ctx.toggles,
                    &[
                        (LAST_LIGHT, true),
                        (OLD_RELAY, false),
                        (WORM_NEST, true),
                        (AUDITOR_MEETING, false),
                    ],
                );
                *ctx.phase = QuestTrackingCheck::ClickEvictionToggle {
                    quest: OLD_RELAY,
                    click: ClickPhase::Move,
                };
            } else if quest == OLD_RELAY {
                assert_eq!(
                    ctx.journal.tracked_quests(),
                    [LAST_LIGHT, WORM_NEST, OLD_RELAY]
                );
                assert_toggles(
                    &ctx.toggles,
                    &[
                        (LAST_LIGHT, true),
                        (OLD_RELAY, true),
                        (WORM_NEST, true),
                        (AUDITOR_MEETING, false),
                    ],
                );
                *ctx.phase = QuestTrackingCheck::ClickEvictionToggle {
                    quest: AUDITOR_MEETING,
                    click: ClickPhase::Move,
                };
            } else {
                assert_eq!(
                    ctx.journal.tracked_quests(),
                    [WORM_NEST, OLD_RELAY, AUDITOR_MEETING],
                    "tracking a fourth quest must evict the oldest tracked quest"
                );
                assert_toggles(
                    &ctx.toggles,
                    &[
                        (LAST_LIGHT, false),
                        (OLD_RELAY, true),
                        (WORM_NEST, true),
                        (AUDITOR_MEETING, true),
                    ],
                );
                *ctx.phase = QuestTrackingCheck::CaptureLog;
            }
        }
        QuestTrackingCheck::CaptureLog => {
            let shot = capture(&mut ctx.commands, "quest-tracking-log");
            *ctx.phase = QuestTrackingCheck::WaitLogCapture(shot);
        }
        QuestTrackingCheck::WaitLogCapture(shot) if !ctx.captures.contains(shot) => {
            *ctx.phase = QuestTrackingCheck::CloseLogAfterEviction;
        }
        QuestTrackingCheck::CloseLogAfterEviction => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::SettleHudAfterEviction;
        }
        QuestTrackingCheck::SettleHudAfterEviction if !ctx.menu.is_open() => {
            *ctx.phase = QuestTrackingCheck::VerifyHudAfterEviction;
        }
        QuestTrackingCheck::VerifyHudAfterEviction => {
            assert!(!ctx.journal.expects(QuestAction::EnteredRelay));
            assert_hud_matches(
                &ctx.hud,
                &ctx.journal,
                &[AUDITOR_MEETING, OLD_RELAY, WORM_NEST],
            );
            *ctx.phase = QuestTrackingCheck::CaptureHud;
        }
        QuestTrackingCheck::CaptureHud => {
            let shot = capture(&mut ctx.commands, "quest-tracking-hud");
            *ctx.phase = QuestTrackingCheck::WaitHudCapture(shot);
        }
        QuestTrackingCheck::WaitHudCapture(shot) if !ctx.captures.contains(shot) => {
            *ctx.phase = QuestTrackingCheck::GoToTentBed;
        }
        _ => {}
    }
}

fn drive_bed_and_diverge(ctx: &mut PlayingContext) {
    let phase = *ctx.phase;
    match phase {
        QuestTrackingCheck::GoToTentBed => {
            ctx.player.3.translation = world::TENT_APPROACH;
            *ctx.phase = QuestTrackingCheck::OpenTentBedMenu;
        }
        QuestTrackingCheck::OpenTentBedMenu | QuestTrackingCheck::SleepMenuSave { .. }
            if matches!(*ctx.next, NextState::Unchanged) =>
        {
            if ctx.dialogue.is_open() {
                ctx.keys.press(KeyCode::Escape);
            } else if ctx.player.1.grounded && world::at_bed(&ctx.nearby) {
                ctx.keys.press(KeyCode::KeyE);
                *ctx.phase = QuestTrackingCheck::SleepMenuSave {
                    day_before: ctx.clock.day(),
                };
            }
        }
        QuestTrackingCheck::WaitingBedSave { day_before } => {
            world::assert_checkpoint_bed(&ctx.run_save, STARTING_TENT_BED);
            let saved = ctx
                .run_save
                .checkpoint()
                .expect("Sleep and Save must write a tent checkpoint");
            assert_eq!(
                saved.journal().tracked,
                [WORM_NEST.key(), OLD_RELAY.key(), AUDITOR_MEETING.key()]
            );
            assert_eq!(
                ctx.journal.tracked_quests(),
                [WORM_NEST, OLD_RELAY, AUDITOR_MEETING]
            );
            assert_eq!(ctx.clock.day(), day_before + 1);
            *ctx.phase = QuestTrackingCheck::OpenLogToDiverge;
        }
        QuestTrackingCheck::OpenLogToDiverge => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::VerifyLogBeforeDiverge;
        }
        QuestTrackingCheck::VerifyLogBeforeDiverge if ctx.menu.is_on(MenuTab::Quest) => {
            *ctx.phase = QuestTrackingCheck::ClickDivergeToggle {
                quest: AUDITOR_MEETING,
                click: ClickPhase::Move,
            };
        }
        QuestTrackingCheck::ClickDivergeToggle { quest, click }
            if send_ui_click(
                ctx.toggles
                    .iter()
                    .map(|(_, toggle, layout, transform)| (toggle, layout, transform)),
                *ctx.window,
                &mut ctx.pointer,
                click,
                |toggle| toggle.id == quest,
            ) =>
        {
            *ctx.phase = click.next().map_or(
                QuestTrackingCheck::VerifyDivergeToggle(quest),
                |next_click| QuestTrackingCheck::ClickDivergeToggle {
                    quest,
                    click: next_click,
                },
            );
        }
        QuestTrackingCheck::VerifyDivergeToggle(quest) => {
            if quest == AUDITOR_MEETING {
                assert_eq!(ctx.journal.tracked_quests(), [WORM_NEST, OLD_RELAY]);
                *ctx.phase = QuestTrackingCheck::ClickDivergeToggle {
                    quest: OLD_RELAY,
                    click: ClickPhase::Move,
                };
            } else if quest == OLD_RELAY {
                assert_eq!(ctx.journal.tracked_quests(), [WORM_NEST]);
                *ctx.phase = QuestTrackingCheck::ClickDivergeToggle {
                    quest: LAST_LIGHT,
                    click: ClickPhase::Move,
                };
            } else {
                assert_eq!(ctx.journal.tracked_quests(), [WORM_NEST, LAST_LIGHT]);
                *ctx.phase = QuestTrackingCheck::CloseLogAfterDiverge;
            }
        }
        QuestTrackingCheck::CloseLogAfterDiverge => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::SettleHudAfterDiverge;
        }
        QuestTrackingCheck::SettleHudAfterDiverge if !ctx.menu.is_open() => {
            *ctx.phase = QuestTrackingCheck::VerifyHudAfterDiverge;
        }
        QuestTrackingCheck::VerifyHudAfterDiverge => {
            assert_hud_matches(&ctx.hud, &ctx.journal, &[LAST_LIGHT, WORM_NEST]);
            *ctx.phase = QuestTrackingCheck::PlaceAtNemiToAttack;
        }
        _ => {}
    }
}

fn drive_fail_and_restore(ctx: &mut PlayingContext) {
    let phase = *ctx.phase;
    match phase {
        QuestTrackingCheck::PlaceAtNemiToAttack => {
            let (nemi_entity, nemi_transform) = *ctx.nemi;
            place_player_at(
                ctx,
                &[nemi_entity],
                nemi_transform.translation
                    + Vec3::Z * NEMI_APPROACH_OFFSET_M
                    + Vec3::Y * GROUND_PROBE_HEIGHT_M,
                GROUND_PROBE_RANGE_M,
            );
            ctx.orbit.pitch = 0.0;
            aim_polearm(
                &mut ctx.orbit,
                ctx.player.3.translation,
                nemi_transform.translation,
            );
            *ctx.phase = QuestTrackingCheck::AimAndAttackNemi;
        }
        QuestTrackingCheck::AimAndAttackNemi if ctx.player.1.grounded && !ctx.player.4.active() => {
            ctx.orbit.pitch = 0.0;
            aim_polearm(
                &mut ctx.orbit,
                ctx.player.3.translation,
                ctx.nemi.1.translation,
            );
            ctx.mouse.press(MouseButton::Left);
            *ctx.phase = QuestTrackingCheck::WaitNemiFailed;
        }
        QuestTrackingCheck::WaitNemiFailed => {
            if ctx.journal.status(LAST_LIGHT) == Some(QuestStatus::Failed) {
                *ctx.phase = QuestTrackingCheck::SettleAfterFailure;
            } else {
                aim_polearm(
                    &mut ctx.orbit,
                    ctx.player.3.translation,
                    ctx.nemi.1.translation,
                );
            }
        }
        QuestTrackingCheck::SettleAfterFailure => {
            *ctx.phase = QuestTrackingCheck::VerifyFailedDisappeared;
        }
        QuestTrackingCheck::VerifyFailedDisappeared => {
            assert!(!ctx.journal.is_tracked(LAST_LIGHT));
            assert_eq!(
                ctx.journal.status(RELIGHT_BEACON),
                Some(QuestStatus::Active)
            );
            assert!(
                !ctx.journal.is_tracked(RELIGHT_BEACON),
                "auto-tracking off must not track Relight the Beacon"
            );
            assert_eq!(ctx.journal.tracked_quests(), [WORM_NEST]);
            assert_hud_matches(&ctx.hud, &ctx.journal, &[WORM_NEST]);
            *ctx.phase = QuestTrackingCheck::DefeatForContinue;
        }
        QuestTrackingCheck::DefeatForContinue => {
            let player_entity = ctx.player.0;
            world::defeat(&mut ctx.hits, player_entity);
            *ctx.phase = QuestTrackingCheck::GoToGameOver {
                defeated: player_entity,
                click: ClickPhase::Move,
                released_at: None,
            };
        }
        QuestTrackingCheck::GoToGameOver {
            defeated,
            released_at: Some(_),
            ..
        } if ctx.player.0 != defeated && ctx.player.1.grounded => {
            place_in_courtyard(ctx);
            *ctx.phase = QuestTrackingCheck::SettleAfterContinue;
        }
        QuestTrackingCheck::SettleAfterContinue => {
            *ctx.phase = QuestTrackingCheck::VerifyRestoredOrder;
        }
        QuestTrackingCheck::VerifyRestoredOrder => {
            assert_eq!(ctx.journal.status(LAST_LIGHT), Some(QuestStatus::Active));
            assert_eq!(ctx.journal.status(RELIGHT_BEACON), None);
            assert!(!ctx.journal.auto_track_enabled());
            assert_eq!(
                ctx.journal.tracked_quests(),
                [WORM_NEST, OLD_RELAY, AUDITOR_MEETING],
                "Continue must restore the checkpoint's exact non-catalog tracked order"
            );
            assert_hud_matches(
                &ctx.hud,
                &ctx.journal,
                &[AUDITOR_MEETING, OLD_RELAY, WORM_NEST],
            );
            *ctx.phase = QuestTrackingCheck::CaptureRestored;
        }
        QuestTrackingCheck::CaptureRestored => {
            let shot = capture(&mut ctx.commands, "quest-tracking-restored");
            *ctx.phase = QuestTrackingCheck::WaitRestoredCapture(shot);
        }
        QuestTrackingCheck::WaitRestoredCapture(shot) if !ctx.captures.contains(shot) => {
            *ctx.phase = QuestTrackingCheck::OpenLogAfterContinue;
        }
        _ => {}
    }
}

fn drive_post_reload_log(ctx: &mut PlayingContext) {
    let phase = *ctx.phase;
    match phase {
        QuestTrackingCheck::OpenLogAfterContinue => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::VerifyRestoredLog;
        }
        QuestTrackingCheck::VerifyRestoredLog if ctx.menu.is_on(MenuTab::Quest) => {
            assert_active_rows(&ctx.rows, &ALL_ACTIVE_FOUR);
            assert_toggles(
                &ctx.toggles,
                &[
                    (LAST_LIGHT, false),
                    (OLD_RELAY, true),
                    (WORM_NEST, true),
                    (AUDITOR_MEETING, true),
                ],
            );
            *ctx.phase = QuestTrackingCheck::RetrackLastLight(ClickPhase::Move);
        }
        QuestTrackingCheck::RetrackLastLight(click)
            if send_ui_click(
                ctx.toggles
                    .iter()
                    .map(|(_, toggle, layout, transform)| (toggle, layout, transform)),
                *ctx.window,
                &mut ctx.pointer,
                click,
                |toggle| toggle.id == LAST_LIGHT,
            ) =>
        {
            *ctx.phase = click.next().map_or(
                QuestTrackingCheck::VerifyRetrackLastLight,
                QuestTrackingCheck::RetrackLastLight,
            );
        }
        QuestTrackingCheck::VerifyRetrackLastLight => {
            assert_eq!(
                ctx.journal.tracked_quests(),
                [OLD_RELAY, AUDITOR_MEETING, LAST_LIGHT]
            );
            assert_toggles(
                &ctx.toggles,
                &[
                    (LAST_LIGHT, true),
                    (OLD_RELAY, true),
                    (WORM_NEST, false),
                    (AUDITOR_MEETING, true),
                ],
            );
            *ctx.phase = QuestTrackingCheck::CloseLogAfterRetrack;
        }
        QuestTrackingCheck::CloseLogAfterRetrack => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::SettleHudBeforeCore;
        }
        QuestTrackingCheck::SettleHudBeforeCore if !ctx.menu.is_open() => {
            *ctx.phase = QuestTrackingCheck::VerifyHudBeforeCore;
        }
        QuestTrackingCheck::VerifyHudBeforeCore => {
            assert_hud_matches(
                &ctx.hud,
                &ctx.journal,
                &[LAST_LIGHT, AUDITOR_MEETING, OLD_RELAY],
            );
            *ctx.phase = QuestTrackingCheck::PlaceAtCore;
        }
        _ => {}
    }
}

fn drive_completion(ctx: &mut PlayingContext) {
    let phase = *ctx.phase;
    match phase {
        QuestTrackingCheck::PlaceAtCore => {
            let core_pos = ctx
                .targets
                .iter()
                .find_map(|(target, transform)| {
                    (*target == Target::Core).then_some(transform.translation)
                })
                .expect("shipped outpost must spawn the Beacon Core target");
            place_player_at(
                ctx,
                &[],
                core_pos + Vec3::Z * CORE_APPROACH_OFFSET_M + Vec3::Y * GROUND_PROBE_HEIGHT_M,
                GROUND_PROBE_RANGE_M,
            );
            *ctx.phase = QuestTrackingCheck::CollectCore;
        }
        QuestTrackingCheck::CollectCore
            if matches!(
                ctx.nearby.0,
                Some((_, InteractionTarget::Quest(Target::Core)))
            ) =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = QuestTrackingCheck::DismissCoreNotice;
        }
        QuestTrackingCheck::DismissCoreNotice
            if ctx.dialogue.is_open()
                && ctx
                    .journal
                    .expects_fact(crate::quest::FactId::new("returned_beacon_core")) =>
        {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = QuestTrackingCheck::PlaceAtNemiForCore;
        }
        QuestTrackingCheck::PlaceAtNemiForCore if !ctx.dialogue.is_open() => {
            let (nemi_entity, nemi_transform) = *ctx.nemi;
            place_player_at(
                ctx,
                &[nemi_entity],
                nemi_transform.translation
                    + Vec3::Z * NEMI_APPROACH_OFFSET_M
                    + Vec3::Y * GROUND_PROBE_HEIGHT_M,
                GROUND_PROBE_RANGE_M,
            );
            *ctx.phase = QuestTrackingCheck::TalkNemiForCore;
        }
        QuestTrackingCheck::TalkNemiForCore
            if matches!(ctx.nearby.0, Some((_, InteractionTarget::Talk))) =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = QuestTrackingCheck::ChooseCoreTopic;
        }
        QuestTrackingCheck::ChooseCoreTopic if ctx.dialogue.is_open() => {
            assert_eq!(ctx.dialogue.selected_topic(), Some("return_beacon_core"));
            ctx.keys.press(KeyCode::Enter);
            *ctx.phase = QuestTrackingCheck::DismissCoreReply;
        }
        QuestTrackingCheck::DismissCoreReply
            if ctx.dialogue.is_open() && ctx.journal.is_complete(LAST_LIGHT) =>
        {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = QuestTrackingCheck::SettleAfterCompletion;
        }
        QuestTrackingCheck::SettleAfterCompletion if !ctx.dialogue.is_open() => {
            place_in_courtyard(ctx);
            *ctx.phase = QuestTrackingCheck::VerifyCompletedDisappeared;
        }
        QuestTrackingCheck::VerifyCompletedDisappeared => {
            assert!(ctx.journal.is_complete(LAST_LIGHT));
            assert!(!ctx.journal.is_tracked(LAST_LIGHT));
            assert_eq!(
                ctx.journal.status(REST_BEFORE_THE_RELAY),
                Some(QuestStatus::Active)
            );
            assert!(
                !ctx.journal.is_tracked(REST_BEFORE_THE_RELAY),
                "auto-tracking off must not track Rest Before the Relay"
            );
            assert!(
                !ctx.journal.is_tracked(WORM_NEST),
                "completing a tracked quest must not backfill the vacant slot"
            );
            assert_objective_advanced(&ctx.journal, OLD_RELAY, QuestAction::EnteredRelay);
            assert_hud_matches(&ctx.hud, &ctx.journal, &[AUDITOR_MEETING, OLD_RELAY]);
            *ctx.phase = QuestTrackingCheck::CaptureTerminal;
        }
        QuestTrackingCheck::CaptureTerminal => {
            let shot = capture(&mut ctx.commands, "quest-tracking-terminal");
            *ctx.phase = QuestTrackingCheck::WaitTerminalCapture(shot);
        }
        QuestTrackingCheck::WaitTerminalCapture(shot) if !ctx.captures.contains(shot) => {
            *ctx.phase = QuestTrackingCheck::OpenLogAfterCompletion;
        }
        QuestTrackingCheck::OpenLogAfterCompletion
        | QuestTrackingCheck::VerifyActiveLogAfterCompletion
        | QuestTrackingCheck::ClickCompletedSubtab(_)
        | QuestTrackingCheck::VerifyCompletedLog
        | QuestTrackingCheck::CaptureCompletedLog
        | QuestTrackingCheck::WaitCompletedLogCapture(_) => drive_completed_log(ctx, phase),
        _ => {}
    }
}

fn drive_completed_log(ctx: &mut PlayingContext, phase: QuestTrackingCheck) {
    match phase {
        QuestTrackingCheck::OpenLogAfterCompletion => {
            ctx.keys.press(KeyCode::KeyL);
            *ctx.phase = QuestTrackingCheck::VerifyActiveLogAfterCompletion;
        }
        QuestTrackingCheck::VerifyActiveLogAfterCompletion if ctx.menu.is_on(MenuTab::Quest) => {
            assert_active_rows(
                &ctx.rows,
                &[OLD_RELAY, REST_BEFORE_THE_RELAY, WORM_NEST, AUDITOR_MEETING],
            );
            assert_toggles(
                &ctx.toggles,
                &[
                    (OLD_RELAY, true),
                    (REST_BEFORE_THE_RELAY, false),
                    (WORM_NEST, false),
                    (AUDITOR_MEETING, true),
                ],
            );
            *ctx.phase = QuestTrackingCheck::ClickCompletedSubtab(ClickPhase::Move);
        }
        QuestTrackingCheck::ClickCompletedSubtab(click)
            if send_ui_click(
                ctx.subtabs.iter(),
                *ctx.window,
                &mut ctx.pointer,
                click,
                |button| button.0 == QuestSubtab::Completed,
            ) =>
        {
            *ctx.phase = click.next().map_or(
                QuestTrackingCheck::VerifyCompletedLog,
                QuestTrackingCheck::ClickCompletedSubtab,
            );
        }
        QuestTrackingCheck::VerifyCompletedLog => {
            assert!(
                ctx.rows
                    .iter()
                    .any(|row| row.id == LAST_LIGHT && row.status == QuestStatus::Completed),
                "completed Last Light must appear on the Completed subtab"
            );
            assert!(
                ctx.toggles.is_empty(),
                "completed quest rows must have no tracking checkboxes"
            );
            *ctx.phase = QuestTrackingCheck::CaptureCompletedLog;
        }
        QuestTrackingCheck::CaptureCompletedLog => {
            let shot = capture(&mut ctx.commands, "quest-tracking-completed-log");
            *ctx.phase = QuestTrackingCheck::WaitCompletedLogCapture(shot);
        }
        QuestTrackingCheck::WaitCompletedLogCapture(shot) if !ctx.captures.contains(shot) => {
            info!(
                "QUEST TRACKING SMOKE PASS: verified default tracking, objective updates, settings auto-track toggle, manual tracking, oldest-first eviction, bed-checkpoint restoration, and terminal removal in {:.2}s",
                ctx.run.0.elapsed().as_secs_f64()
            );
            *ctx.phase = QuestTrackingCheck::Done;
            ctx.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

pub(super) fn drive_paused(
    mut phase: ResMut<QuestTrackingCheck>,
    settings_menu: Res<SettingsMenu>,
    auto_track: Res<AutoTrackNewQuests>,
    journal: Res<QuestJournal>,
    config: Res<ConfigFile>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    pause_panel: Single<&Visibility, With<PausePanel>>,
    settings_panel: Single<&Visibility, With<SettingsPanel>>,
    pause_buttons: Query<(&PauseAction, &ComputedNode, &UiGlobalTransform)>,
    settings_buttons: Query<(&SettingsAction, &ComputedNode, &UiGlobalTransform)>,
    settings_labels: Query<(&SettingsActionLabel, &Text)>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    captures: Query<(), With<Screenshot>>,
    mut pointer: MessageWriter<PointerInput>,
    mut commands: SmokeCommands,
) {
    keys.reset_all();
    match *phase {
        QuestTrackingCheck::ClickPauseSettings(click)
            if !settings_menu.is_open() && **pause_panel == Visibility::Visible =>
        {
            if send_ui_click(pause_buttons, *window, &mut pointer, click, |kind| {
                **kind == PauseAction::Settings
            }) {
                *phase = click.next().map_or(
                    QuestTrackingCheck::WaitSettingsOpen,
                    QuestTrackingCheck::ClickPauseSettings,
                );
            }
        }
        QuestTrackingCheck::WaitSettingsOpen
            if settings_menu.is_open() && **settings_panel == Visibility::Inherited =>
        {
            *phase = QuestTrackingCheck::OpenGameplay(ClickPhase::Move);
        }
        QuestTrackingCheck::OpenGameplay(click)
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::OpenGameplay
            }) =>
        {
            *phase = click.next().map_or(
                QuestTrackingCheck::WaitGameplayOpen,
                QuestTrackingCheck::OpenGameplay,
            );
        }
        QuestTrackingCheck::WaitGameplayOpen => {
            *phase = QuestTrackingCheck::VerifyAutoTrackOn;
        }
        QuestTrackingCheck::VerifyAutoTrackOn => {
            assert!(auto_track.0);
            assert!(journal.auto_track_enabled());
            assert_eq!(
                auto_track_label(&settings_labels),
                "Auto-track new quests: On"
            );
            *phase = QuestTrackingCheck::ToggleAutoTrackOff(ClickPhase::Move);
        }
        QuestTrackingCheck::ToggleAutoTrackOff(click)
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::ToggleAutoTrack
            }) =>
        {
            *phase = click.next().map_or(
                QuestTrackingCheck::VerifyAutoTrackOff,
                QuestTrackingCheck::ToggleAutoTrackOff,
            );
        }
        QuestTrackingCheck::VerifyAutoTrackOff => {
            assert!(!auto_track.0);
            assert!(!journal.auto_track_enabled());
            assert_eq!(
                auto_track_label(&settings_labels),
                "Auto-track new quests: Off"
            );
            assert!(
                !load_auto_track_new_quests(config.0.as_deref()),
                "Settings must persist auto_track_new_quests = false to the isolated config file"
            );
            assert_eq!(
                journal.tracked_quests(),
                [LAST_LIGHT],
                "turning auto-tracking off must not rewrite already tracked quests"
            );
            *phase = QuestTrackingCheck::CaptureSettings;
        }
        QuestTrackingCheck::CaptureSettings => {
            let shot = capture(&mut commands, "quest-tracking-settings");
            *phase = QuestTrackingCheck::WaitSettingsCapture(shot);
        }
        QuestTrackingCheck::WaitSettingsCapture(shot) if !captures.contains(shot) => {
            *phase = QuestTrackingCheck::BackFromGameplay(ClickPhase::Move);
        }
        QuestTrackingCheck::BackFromGameplay(click)
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::Back
            }) =>
        {
            *phase = click.next().map_or(
                QuestTrackingCheck::WaitSettingsListAfterGameplay,
                QuestTrackingCheck::BackFromGameplay,
            );
        }
        QuestTrackingCheck::WaitSettingsListAfterGameplay => {
            *phase = QuestTrackingCheck::CloseSettings(ClickPhase::Move);
        }
        QuestTrackingCheck::CloseSettings(click)
            if send_ui_click(settings_buttons, *window, &mut pointer, click, |kind| {
                **kind == SettingsAction::Back
            }) =>
        {
            *phase = click.next().map_or(
                QuestTrackingCheck::WaitPauseAfterSettings,
                QuestTrackingCheck::CloseSettings,
            );
        }
        QuestTrackingCheck::WaitPauseAfterSettings
            if !settings_menu.is_open() && **pause_panel == Visibility::Visible =>
        {
            *phase = QuestTrackingCheck::ResumeFromPause(ClickPhase::Move);
        }
        QuestTrackingCheck::ResumeFromPause(click)
            if send_ui_click(pause_buttons, *window, &mut pointer, click, |kind| {
                **kind == PauseAction::Resume
            }) =>
        {
            *phase = click.next().map_or(
                QuestTrackingCheck::PlaceAtHatch,
                QuestTrackingCheck::ResumeFromPause,
            );
        }
        _ => {}
    }
}

pub(super) fn drive_sleep_menu(
    mut phase: ResMut<QuestTrackingCheck>,
    texts: Query<&Text>,
    allocation: Res<SleepAllocation>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    keys.reset_all();
    // A positive balance in either projected budget offers the allocation screen for Sleep
    // and Save instead of entering Sleeping directly. Spend Later is its
    // initial focus, so accepting input there means Enter continues the
    // chosen sleep with every point banked.
    if allocation.is_open() {
        if allocation.accepts_input() {
            keys.press(KeyCode::Enter);
        }
        return;
    }
    match *phase {
        QuestTrackingCheck::SleepMenuSave { day_before } => {
            world::assert_bed_menu_offers_save(&texts);
            keys.press(KeyCode::Enter);
            *phase = QuestTrackingCheck::WaitingBedSave { day_before };
        }
        QuestTrackingCheck::WaitingBedSave { .. } => {}
        ref other => panic!("quest tracking smoke entered sleep menu unexpectedly in {other:?}"),
    }
}

pub(super) fn drive_game_over(
    mut phase: ResMut<QuestTrackingCheck>,
    player: Single<(Entity, &DeathAnimation), (With<Player>, With<Dead>)>,
    animations: Query<&AnimationPlayer>,
    button: Single<(&Visibility, &ComputedNode, &UiGlobalTransform), With<ContinueAfterDeath>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
    time: Res<Time<Virtual>>,
) {
    let QuestTrackingCheck::GoToGameOver {
        defeated,
        click,
        released_at,
    } = *phase
    else {
        panic!(
            "quest tracking smoke entered GameOver unexpectedly in {:?}",
            *phase
        );
    };
    let (entity, death) = *player;
    assert_eq!(entity, defeated);
    let animation = animations
        .get(death.players[0])
        .expect("player animation must stay bound during GameOver")
        .animation(death.clip)
        .expect("collapse clip must remain active during GameOver");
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
        || !send_click_at(*window, &mut pointer, layout, transform, click)
    {
        return;
    }
    let next_click = click.next();
    *phase = QuestTrackingCheck::GoToGameOver {
        defeated,
        click: next_click.unwrap_or(click),
        released_at: next_click.is_none().then(|| time.elapsed()),
    };
}

fn place_player_at(
    ctx: &mut PlayingContext,
    extra_excluded: &[Entity],
    probe: Vec3,
    max_distance: f32,
) {
    let player_entity = ctx.player.0;
    let mut excluded = Vec::with_capacity(1 + extra_excluded.len());
    excluded.push(player_entity);
    excluded.extend_from_slice(extra_excluded);
    let filter = SpatialQueryFilter::from_excluded_entities(excluded);
    let ground = walkable_height(&ctx.spatial, &filter, probe, max_distance, 0.0)
        .unwrap_or_else(|| panic!("smoke fixture needs walkable ground below {probe:?}"));
    let pos = Vec3::new(probe.x, ground + PLAYER_GROUND_OFFSET, probe.z);
    let (_, player, dodge, transform, _) = &mut *ctx.player;
    player.respawn(dodge, transform, pos);
}

fn place_in_courtyard(ctx: &mut PlayingContext) {
    place_player_at(ctx, &[], COURTYARD_PROBE, GROUND_PROBE_RANGE_M);
    let delta = COURTYARD_LOOK_TARGET - ctx.player.3.translation;
    let yaw = (-delta.x).atan2(-delta.z);
    ctx.player.3.rotation = Quat::from_rotation_y(yaw);
    ctx.orbit.yaw = yaw;
    ctx.orbit.pitch = COURTYARD_PITCH_RAD;
}

fn aim_polearm(orbit: &mut Orbit, from: Vec3, target: Vec3) {
    let delta = (target - from).with_y(0.0);
    let offset = (-GRIP_SIDE / delta.length()).clamp(0.0, 1.0).asin();
    orbit.yaw = delta.x.atan2(delta.z) + offset - std::f32::consts::PI;
}

fn active_hud_pair(journal: &QuestJournal, id: QuestId) -> (&str, &str) {
    let (quest, progress) = journal
        .entries()
        .find(|(quest, _)| quest.id == id)
        .unwrap_or_else(|| panic!("expected active quest entry {id} in journal"));
    let QuestOutcome::Active(index) = progress.outcome else {
        panic!("expected quest {id} to be active for HUD display");
    };
    (quest.title.as_str(), quest.objectives[index].title.as_str())
}

fn assert_objective_advanced(journal: &QuestJournal, id: QuestId, expected_action: QuestAction) {
    assert!(
        journal.expects(expected_action),
        "expected quest {id} to advance to {expected_action:?}"
    );
    let (quest, progress) = journal
        .entries()
        .find(|(quest, _)| quest.id == id)
        .unwrap_or_else(|| panic!("expected active quest entry {id} in journal"));
    let QuestOutcome::Active(current) = progress.outcome else {
        panic!("expected quest {id} to remain active after advancing");
    };
    let previous = *progress
        .completed
        .last()
        .unwrap_or_else(|| panic!("expected quest {id} to credit its previous objective"));
    assert_ne!(
        quest.objectives[previous].title, quest.objectives[current].title,
        "quest {id} objective title must change when advancing so HUD refresh is observable"
    );
}

fn assert_hud_matches(
    hud: &TrackedQuestHudRead<'_, '_>,
    journal: &QuestJournal,
    expected_newest_first: &[QuestId],
) {
    let tracked_newest_first: Vec<QuestId> =
        journal.tracked_quests().iter().rev().copied().collect();
    assert_eq!(tracked_newest_first, expected_newest_first);
    let expected_pairs: Vec<(&str, &str)> = expected_newest_first
        .iter()
        .map(|&id| active_hud_pair(journal, id))
        .collect();
    let expected_owned: Vec<(String, String)> = expected_pairs
        .iter()
        .map(|&(quest, objective)| (quest.to_owned(), objective.to_owned()))
        .collect();
    assert_eq!(tracked_pairs(journal), expected_pairs);
    assert_eq!(hud.displayed_pairs(), expected_owned);
}

fn assert_active_rows(rows: &Query<&QuestRow>, expected: &[QuestId]) {
    let actual: Vec<QuestId> = rows
        .iter()
        .filter(|row| row.status == QuestStatus::Active)
        .map(|row| row.id)
        .collect();
    for id in expected {
        assert!(actual.contains(id), "missing active quest row {id}");
    }
    assert_eq!(actual.len(), expected.len());
}

fn assert_toggles(
    toggles: &Query<(Entity, &QuestTrackToggle, &ComputedNode, &UiGlobalTransform)>,
    expected: &[(QuestId, bool)],
) {
    let actual: Vec<(QuestId, bool)> = toggles
        .iter()
        .map(|(_, toggle, _, _)| (toggle.id, toggle.tracked))
        .collect();
    for &(id, tracked) in expected {
        assert!(
            actual.contains(&(id, tracked)),
            "expected checkbox ({id}, {tracked}) in {actual:?}"
        );
    }
    assert_eq!(actual.len(), expected.len());
}

fn auto_track_label(labels: &Query<(&SettingsActionLabel, &Text)>) -> String {
    labels
        .iter()
        .find(|(label, _)| label.0 == SettingsAction::ToggleAutoTrack)
        .expect("Settings must show the Auto-track new quests label")
        .1
        .0
        .clone()
}
