//! Desktop coverage for the shipped outpost, hatch inspection, death screen, and joint Orbit progression (#801).
//!
//! The run starts as a Mystic, levels up from quest XP, inspects the
//! read-only Character tab, then rehearses a Powers-side route to the
//! Alchemist hybrid at the tent bed (rejected undo, Reset All, Spend
//! Later), cancels a second draft, confirms the alternate Noncombat route
//! with plain Sleep, casts with the discounted cost, unlocks Nemi's survey
//! topic, rolls the plain night back through death, confirms the same
//! build with Sleep and Save, and finally restores it through death.
//! Invalid writes and failed-save projection stay covered by the focused
//! headless tests in `headless::progression`; this driver keeps only the
//! real window, picking, keyboard, and rendering behaviour.
use super::{
    ClickPhase, SmokeCommands, capture,
    input::{send_click_at, ui_pointer_location},
    inventory::walk,
};
use crate::{
    GameState,
    attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks},
    camera::Orbit,
    combat::{Dead, Hit, Uumma},
    combat_feedback::DeathAnimation,
    content::{ContentId, Powers, Skills, Statuses},
    dialogue::{Dialogue, Page, Screen},
    dungeon::{HATCH, HATCH_INSPECT},
    interaction::{InteractionTarget, Nearby},
    nemi::Nemi,
    player::{CharacterProgress, Player, PlayerRead},
    player_menu::{MenuTab, PlayerMenu},
    powers::{CastCycle, KnownPowers, power_cast_context, quote_power_cost},
    quest::{QuestAction, QuestJournal, REST_BEFORE_THE_RELAY},
    save::{RespawnClock, RunSave, STARTING_TENT_BED, checkpoint_origin},
    skills::{SkillModifiers, SkillRanks},
    statuses::ActorStatuses,
    ui::{
        character_ui::{
            CharacterOrbit, CharacterPane, CharacterSubtab, SkillTreeOpen,
            unspent_skill_points_label,
        },
        death_screen::ContinueAfterDeath,
        level_up::LevelBanner,
        orbit_ui::{OrbitNodeButton, OrbitTarget, OrbitView},
        sleep_allocation::{
            AllocationAction, AllocationControl, AllocationFocus, AllocationTab, SleepAllocation,
            SleepChoice,
        },
        tutorial::TutorialTips,
    },
    world::{SmokeRun, WorldLayout},
};
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    picking::{
        hover::PickingInteraction,
        pointer::{PointerAction, PointerId, PointerInput},
    },
    prelude::*,
    render::view::screenshot::Screenshot,
    window::PrimaryWindow,
};
use std::time::Duration;

const CONTINUE_RESPONSE_DEADLINE: Duration = Duration::from_millis(500);
// 16 fixed 20ms steps (320ms) puts the banner past its 280ms enter animation.
const LEVEL_UP_BANNER_SETTLE_FRAMES: u8 = 16;
const UI_SETTLE_FRAMES: u8 = 2;
pub(super) const TENT_APPROACH: Vec3 = Vec3::new(9.45, 0.08, -3.55);

const CONCENTRATION: ContentId = ContentId::new("concentration");
const COMPOSURE: ContentId = ContentId::new("composure");
const GATHERER: ContentId = ContentId::new("gatherer");
const SURVEYOR: ContentId = ContentId::new("surveyor");
const ALCHEMIST: ContentId = ContentId::new("alchemist");
const SURVEY_TOPIC: &str = "survey_records";

/// Quest actions recorded after the first death recovery, in dependency
/// order, so the run levels up from real completion XP (the same shortcut
/// the earlier world check used for its three Last Light actions).
const QUEST_CHAIN: &[QuestAction] = &[
    QuestAction::TalkedToNemi,
    QuestAction::RecoveredCore,
    QuestAction::ReturnedCore,
    QuestAction::EnteredRelay,
    QuestAction::OpenedArchiveGate,
    QuestAction::ReadSurveyLog,
    QuestAction::ReturnedThroughRelayHatch,
    QuestAction::ReportedArchiveHushcap,
    QuestAction::DefeatedFiveCavernHushcaps,
    QuestAction::ReportedCavernHushcaps,
    QuestAction::AcceptedGreetCaravan,
    QuestAction::GreetedIsera,
    QuestAction::GreetedVey,
    QuestAction::GreetedTovan,
    QuestAction::GreetedOrla,
    QuestAction::AcceptedTovanMycelium,
    QuestAction::ShowedTovanMycelium,
    QuestAction::AcceptedFindYourFooting,
    QuestAction::RanToBeacon,
    QuestAction::SprintedToDummy,
    QuestAction::DodgedBesideDummy,
    QuestAction::ReachedTrainingGround,
    QuestAction::JumpedNarrowFissure,
    QuestAction::SprintJumpedWideFissure,
    QuestAction::ReportedFindYourFooting,
    QuestAction::DiscoveredWormNest,
    QuestAction::EnteredWormNest,
    QuestAction::SightedBroodmother,
    QuestAction::DefeatedBroodmother,
    QuestAction::AcceptedIseraWalk,
    QuestAction::DiscoveredOverlook,
    QuestAction::ReportedIseraWalk,
    QuestAction::SpokeToAuditor,
    QuestAction::DiscoveredInn,
    QuestAction::AuditorAtInn,
    QuestAction::DebriefedAuditor,
    QuestAction::AcceptedInnInfestation,
    QuestAction::DefeatedInnStoreroomRoach,
    QuestAction::ClearedInnCellarRoaches,
    QuestAction::ReportedInnInfestation,
];

#[derive(Resource, Default)]
pub(super) struct ProgressionBaseline {
    ranks: Option<AttributeRanks>,
    skills: Option<SkillRanks>,
    checkpoint_progress: Option<CharacterProgress>,
    checkpoint_day: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Night {
    Rehearsal,
    CancelRehearsal,
    ConfirmPlain,
    ConfirmSave,
}

impl Night {
    fn choice(self) -> SleepChoice {
        match self {
            Self::Rehearsal | Self::ConfirmSave => SleepChoice::SleepAndSave,
            Self::CancelRehearsal | Self::ConfirmPlain => SleepChoice::Sleep,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Recovery {
    LevelUp,
    PlainRollback,
    SaveRollback {
        ranks: AttributeRanks,
        skills: SkillRanks,
        progress: CharacterProgress,
    },
}

/// One scripted allocation-screen action. Input steps land on their own
/// frames and expectations run on the following frame, so assertions never
/// race the system that reacts to the input.
#[derive(Clone, Debug)]
pub(super) enum AllocStep {
    Press(KeyCode),
    CtrlTab,
    ClickControl(AllocationControl),
    ClickSkill(ContentId),
    Capture(&'static str),
    Expect(ExpectDraft),
}

#[derive(Clone, Debug, Default)]
pub(super) struct ExpectDraft {
    action: Option<SleepChoice>,
    focus: Option<AllocationFocus>,
    tab: Option<AllocationTab>,
    selected_skill: Option<ContentId>,
    added: Option<(AttributeId, u8)>,
    remaining_attr: Option<u32>,
    remaining_skill: Option<u32>,
    proposed: Option<SkillRanks>,
    no_changes: Option<bool>,
    feedback: Option<bool>,
    live_unchanged: bool,
}

#[derive(Resource, Debug, Default, Clone)]
pub(super) enum WorldCheck {
    #[default]
    StartingTent,
    TentPhoto(Entity),
    WalkOutside,
    OutpostPhoto(Entity),
    WalkToHatch,
    MarkingsClue,
    MarkingsPhoto(Entity),
    DismissMarkings,
    ContinueAfterDeath {
        defeated: Entity,
        origin: Vec3,
        after: Recovery,
    },
    WaitLevelUpBanner {
        settled: u8,
    },
    WaitLevelUpBannerCapture(Entity),
    WaitLevelUpBannerClear,
    OpenCharacterTab,
    InspectCharacterDown,
    OpenSkillTree,
    OrbitInspectGatherer,
    CaptureCharacterBanked {
        settle: u8,
    },
    CloseCharacterTab(Entity),
    CloseSkillTree,
    ApproachTentBed {
        night: Night,
    },
    OpenTentBedMenu {
        night: Night,
    },
    BedMenuChoose {
        night: Night,
        choice: SleepChoice,
        day_before: u32,
        navigated: bool,
    },
    Allocating {
        night: Night,
        day_before: u32,
        plan: Vec<AllocStep>,
        index: usize,
        click: Option<ClickPhase>,
        capture: Option<Entity>,
        expected_ranks: AttributeRanks,
        expected_skills: SkillRanks,
        expected_progress: CharacterProgress,
        expected_skill_balance: u32,
    },
    WakeCheck {
        night: Night,
        day_before: u32,
        expected_ranks: AttributeRanks,
        expected_skills: SkillRanks,
        expected_progress: CharacterProgress,
        expected_skill_balance: u32,
    },
    CastPress,
    CastWait {
        before: f64,
        expected: f64,
        saw_casting: bool,
    },
    ApproachNemi {
        placed: bool,
    },
    NemiOpened,
    NemiCycle {
        /// First topic seen while cycling; returning to it means a full
        /// pass over the visible topics found no Surveyor topic.
        first: Option<String>,
    },
    NemiReply {
        photo: Option<Entity>,
    },
    NemiClosing,
    DefeatPlayer {
        after: Recovery,
    },
}

#[derive(SystemParam)]
pub(super) struct WorldDrive<'w, 's> {
    phase: ResMut<'w, WorldCheck>,
    baseline: ResMut<'w, ProgressionBaseline>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static Player,
            &'static mut Transform,
            &'static AttributeRanks,
            &'static CharacterProgress,
        ),
        (Without<Dead>, Without<Nemi>),
    >,
    orbit: ResMut<'w, Orbit>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    dialogue: Res<'w, Dialogue>,
    skill_ranks: Query<'w, 's, &'static mut SkillRanks, With<Player>>,
    known_powers: Single<'w, 's, &'static mut KnownPowers, With<Player>>,
    uumma: Single<'w, 's, &'static Uumma, (With<Player>, Without<Dead>)>,
    cast_cycle: Single<'w, 's, &'static CastCycle, (With<Player>, Without<Dead>)>,
    nemi: Single<'w, 's, &'static Transform, With<Nemi>>,
    modifiers: PlayerRead<'w, 's, SkillModifiers>,
    actor_statuses: PlayerRead<'w, 's, ActorStatuses>,
    powers: Option<Res<'w, Powers>>,
    status_catalog: Option<Res<'w, Statuses>>,
    allocation: Res<'w, SleepAllocation>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    banners: Query<'w, 's, &'static Children, With<LevelBanner>>,
    character_panes: Query<'w, 's, (Entity, &'static CharacterPane)>,
    character_orbit: Query<'w, 's, &'static OrbitView, With<CharacterOrbit>>,
    children: Query<'w, 's, &'static Children>,
    texts: Query<'w, 's, (&'static Text, Option<&'static Visibility>)>,
    menu: Res<'w, PlayerMenu>,
    subtab: Res<'w, CharacterSubtab>,
    tree: Res<'w, SkillTreeOpen>,
    tutorials: ResMut<'w, TutorialTips>,
    nearby: Res<'w, Nearby>,
    next: Res<'w, NextState<GameState>>,
    clock: Res<'w, RespawnClock>,
    run_save: Res<'w, RunSave>,
    journal: ResMut<'w, QuestJournal>,
    commands: SmokeCommands<'w, 's>,
    hits: MessageWriter<'w, Hit>,
    run: Res<'w, SmokeRun>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn drive(mut ctx: WorldDrive, mut press_frames: Local<u32>) {
    ctx.keys.reset_all();
    *press_frames = press_frames.wrapping_add(1);
    match ctx.phase.clone() {
        WorldCheck::StartingTent
        | WorldCheck::TentPhoto(_)
        | WorldCheck::WalkOutside
        | WorldCheck::OutpostPhoto(_)
        | WorldCheck::WalkToHatch
        | WorldCheck::MarkingsClue
        | WorldCheck::MarkingsPhoto(_)
        | WorldCheck::DismissMarkings
        | WorldCheck::ContinueAfterDeath { .. } => {
            drive_outpost_and_death(&mut ctx, &mut press_frames)
        }
        WorldCheck::WaitLevelUpBanner { .. }
        | WorldCheck::WaitLevelUpBannerCapture(_)
        | WorldCheck::WaitLevelUpBannerClear
        | WorldCheck::OpenCharacterTab
        | WorldCheck::InspectCharacterDown
        | WorldCheck::OpenSkillTree
        | WorldCheck::OrbitInspectGatherer
        | WorldCheck::CaptureCharacterBanked { .. }
        | WorldCheck::CloseCharacterTab(_)
        | WorldCheck::CloseSkillTree => drive_banner_and_character(&mut ctx),
        WorldCheck::Allocating { .. } => drive_allocating_closed(&mut ctx),
        WorldCheck::ApproachTentBed { .. }
        | WorldCheck::OpenTentBedMenu { .. }
        | WorldCheck::WakeCheck { .. }
        | WorldCheck::CastPress
        | WorldCheck::CastWait { .. }
        | WorldCheck::ApproachNemi { .. }
        | WorldCheck::NemiOpened
        | WorldCheck::NemiCycle { .. }
        | WorldCheck::NemiReply { .. }
        | WorldCheck::NemiClosing
        | WorldCheck::DefeatPlayer { .. } => drive_bed_wake_and_after(&mut ctx),
        _ => {}
    }
}

fn drive_outpost_and_death(ctx: &mut WorldDrive, press_frames: &mut Local<u32>) {
    let (entity, controller, transform, _, _) = &mut *ctx.player;
    let position = transform.translation;
    match ctx.phase.clone() {
        WorldCheck::StartingTent if controller.grounded => {
            assert!(position.distance(WorldLayout::Campaign.initial_spawn()) < 0.04);
            assert!((ctx.orbit.yaw - std::f32::consts::FRAC_PI_2).abs() < 0.01);
            *ctx.phase = WorldCheck::TentPhoto(capture(&mut ctx.commands, "starting-tent"));
        }
        WorldCheck::TentPhoto(photo) if !ctx.captures.contains(photo) => {
            *ctx.phase = WorldCheck::WalkOutside;
        }
        WorldCheck::WalkOutside if position.x < 5.55 && controller.grounded => {
            ctx.keys.release(KeyCode::KeyW);
            if ctx.dialogue.is_open() {
                // Dismiss Nemi's opening greeting before capturing the courtyard.
                ctx.keys.press(KeyCode::Escape);
                return;
            }
            ctx.orbit.yaw = -std::f32::consts::FRAC_PI_2;
            *ctx.phase = WorldCheck::OutpostPhoto(capture(&mut ctx.commands, "outpost"));
        }
        WorldCheck::WalkOutside => ctx.keys.press(KeyCode::KeyW),
        WorldCheck::OutpostPhoto(photo) if !ctx.captures.contains(photo) => {
            if let Ok(mut learned) = ctx.skill_ranks.single_mut() {
                learned.set_rank(
                    HATCH_INSPECT.requires.id,
                    HATCH_INSPECT.requires.minimum_rank,
                );
            }
            *ctx.phase = WorldCheck::WalkToHatch;
        }
        WorldCheck::WalkToHatch
            if matches!(ctx.nearby.0, Some((_, InteractionTarget::Inspect))) =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = WorldCheck::MarkingsClue;
        }
        WorldCheck::WalkToHatch => {
            walk(
                &mut ctx.keys,
                &mut ctx.orbit,
                position,
                HATCH + Vec3::new(0.0, 0.0, 2.2),
            );
        }
        WorldCheck::MarkingsClue if ctx.dialogue.text().is_some() => {
            *ctx.phase = WorldCheck::MarkingsPhoto(capture(&mut ctx.commands, "hatch-markings"));
        }
        WorldCheck::MarkingsClue => {
            if press_frames.is_multiple_of(15) {
                ctx.keys.press(KeyCode::KeyE);
            }
        }
        WorldCheck::MarkingsPhoto(photo) if !ctx.captures.contains(photo) => {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = WorldCheck::DismissMarkings;
        }
        WorldCheck::DismissMarkings
            if !ctx.dialogue.is_open()
                && matches!(
                    ctx.nearby.0,
                    Some((
                        _,
                        InteractionTarget::Dungeon(crate::dungeon::DungeonTarget::Hatch)
                    ))
                ) =>
        {
            defeat(&mut ctx.hits, *entity);
            *ctx.phase = WorldCheck::ContinueAfterDeath {
                defeated: *entity,
                origin: WorldLayout::Campaign.initial_spawn(),
                after: Recovery::LevelUp,
            };
        }
        WorldCheck::DismissMarkings => {
            if ctx.dialogue.is_open() && press_frames.is_multiple_of(15) {
                ctx.keys.press(KeyCode::KeyE);
            }
        }
        WorldCheck::ContinueAfterDeath {
            defeated,
            origin,
            after,
        } if *entity != defeated && controller.grounded => {
            assert!(
                position.xz().distance(origin.xz()) < 0.1,
                "recovery must land at {origin:?}, got {position:?}"
            );
            recover_after_death(ctx, after);
        }
        _ => {}
    }
}

fn recover_after_death(ctx: &mut WorldDrive, after: Recovery) {
    let (_, _, _, ranks, progress) = *ctx.player;
    let skills = ctx
        .skill_ranks
        .single()
        .expect("one player's confirmed skills")
        .clone();
    match after {
        Recovery::LevelUp => {
            ctx.baseline.ranks = Some(ranks.clone());
            ctx.baseline.skills = Some(skills);
            for &action in QUEST_CHAIN {
                ctx.journal.record(action);
            }
            *ctx.phase = WorldCheck::WaitLevelUpBanner { settled: 0 };
        }
        Recovery::PlainRollback => {
            assert_eq!(Some(ranks), ctx.baseline.ranks.as_ref());
            assert_eq!(Some(&skills), ctx.baseline.skills.as_ref());
            assert_eq!(
                Some(progress),
                ctx.baseline.checkpoint_progress.as_ref(),
                "plain Sleep must roll back to the Sleep and Save checkpoint"
            );
            assert_eq!(ctx.clock.day(), ctx.baseline.checkpoint_day);
            *ctx.phase = WorldCheck::ApproachTentBed {
                night: Night::ConfirmSave,
            };
        }
        Recovery::SaveRollback {
            ranks: expected_ranks,
            skills: expected_skills,
            progress: expected_progress,
        } => {
            assert_eq!(*ranks, expected_ranks);
            assert_eq!(skills, expected_skills);
            assert_eq!(*progress, expected_progress);
            info!(
                "WORLD SMOKE PASS: walked out of the starting tent, inspected the hatch markings with a learned perk, continued through death, levelled up, inspected Orbit read-only, rehearsed joint allocation with Reset All and Spend Later, cancelled and confirmed the alternate route with plain Sleep, cast at the discounted cost, unlocked Nemi's survey topic with tutorials off, rolled the plain night back, then confirmed with Sleep and Save and restored that build through death in {:.2}s",
                ctx.run.0.elapsed().as_secs_f64()
            );
            ctx.exit.write(AppExit::Success);
        }
    }
}

fn drive_banner_and_character(ctx: &mut WorldDrive) {
    let (_, _, _, ranks, progress) = *ctx.player;
    match ctx.phase.clone() {
        WorldCheck::WaitLevelUpBanner { settled } if !ctx.banners.is_empty() => {
            if settled < LEVEL_UP_BANNER_SETTLE_FRAMES {
                *ctx.phase = WorldCheck::WaitLevelUpBanner {
                    settled: settled + 1,
                };
            } else {
                let skill_balance = progress.skill_unspent;
                assert!(
                    progress.level.get() >= 6 && skill_balance >= 3 && progress.unspent > 0,
                    "quest chain must bank a level-6 grant (level {}, {} skill points, {} attribute points)",
                    progress.level.get(),
                    skill_balance,
                    progress.unspent
                );
                let banner_has_bed = ctx.banners.iter().any(|list| {
                    list.iter().any(|child| {
                        ctx.texts
                            .get(child)
                            .is_ok_and(|(text, _)| text.0.contains("bed"))
                    })
                });
                assert!(
                    banner_has_bed,
                    "level-up banner must direct the player to a bed"
                );
                *ctx.phase = WorldCheck::WaitLevelUpBannerCapture(capture(
                    &mut ctx.commands,
                    "world-level-up",
                ));
            }
        }
        WorldCheck::WaitLevelUpBannerCapture(photo) if !ctx.captures.contains(photo) => {
            *ctx.phase = WorldCheck::WaitLevelUpBannerClear;
        }
        WorldCheck::WaitLevelUpBannerClear if ctx.banners.is_empty() => {
            *ctx.phase = WorldCheck::OpenCharacterTab;
        }
        WorldCheck::OpenCharacterTab => {
            ctx.keys.press(KeyCode::KeyH);
            *ctx.phase = WorldCheck::InspectCharacterDown;
        }
        WorldCheck::InspectCharacterDown if ctx.menu.is_on(MenuTab::Character) => {
            assert_eq!(*ctx.subtab, CharacterSubtab::Attributes);
            ctx.keys.press(KeyCode::ArrowRight);
            *ctx.phase = WorldCheck::OpenSkillTree;
        }
        WorldCheck::OpenSkillTree if *ctx.subtab == CharacterSubtab::Skills => {
            ctx.keys.press(KeyCode::Enter);
            *ctx.phase = WorldCheck::OrbitInspectGatherer;
        }
        WorldCheck::OrbitInspectGatherer if ctx.tree.0 => {
            assert!(
                ctx.character_orbit.single().is_ok(),
                "Character tab must embed a read-only skill graph"
            );
            ctx.keys.press(KeyCode::ArrowDown);
            *ctx.phase = WorldCheck::CaptureCharacterBanked {
                settle: UI_SETTLE_FRAMES,
            };
        }
        WorldCheck::CaptureCharacterBanked { settle } => {
            if settle > 0 {
                *ctx.phase = WorldCheck::CaptureCharacterBanked { settle: settle - 1 };
            } else {
                assert_character_banked(ctx, ranks, progress);
                *ctx.phase =
                    WorldCheck::CloseCharacterTab(capture(&mut ctx.commands, "character-banked"));
            }
        }
        WorldCheck::CloseCharacterTab(photo) if !ctx.captures.contains(photo) => {
            // The first Escape closes only the skill tree.
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = WorldCheck::CloseSkillTree;
        }
        WorldCheck::CloseSkillTree if !ctx.tree.0 => {
            assert!(ctx.menu.is_on(MenuTab::Character));
            ctx.keys.press(KeyCode::Escape);
            ctx.tutorials.set_enabled(false);
            assert!(!ctx.tutorials.is_enabled());
            *ctx.phase = WorldCheck::ApproachTentBed {
                night: Night::Rehearsal,
            };
        }
        _ => {}
    }
}

fn assert_character_banked(ctx: &WorldDrive, ranks: &AttributeRanks, progress: &CharacterProgress) {
    let starting = ctx
        .baseline
        .ranks
        .as_ref()
        .expect("starting ranks captured");
    let starting_skills = ctx
        .baseline
        .skills
        .as_ref()
        .expect("starting skills captured");
    assert!(ctx.menu.is_on(MenuTab::Character));
    assert_eq!(*ctx.subtab, CharacterSubtab::Skills);
    assert_eq!(ranks, starting);
    let skills = ctx.skill_ranks.single().expect("confirmed skills");
    assert_eq!(skills, starting_skills);
    assert!(progress.unspent > 0);
    let skill_balance = progress.skill_unspent;
    let pane = ctx
        .character_panes
        .iter()
        .find(|(_, pane)| pane.0 == CharacterSubtab::Attributes)
        .map(|(entity, _)| entity)
        .expect("the Character tab has an Attributes pane");
    let visible_texts: Vec<String> = ctx
        .children
        .iter_descendants(pane)
        .filter_map(|entity| {
            let (text, vis) = ctx.texts.get(entity).ok()?;
            (!vis.is_some_and(|v| matches!(v, Visibility::Hidden))).then(|| text.0.clone())
        })
        .collect();
    assert!(
        visible_texts
            .iter()
            .any(|text| text.contains("bed") && text.contains(&progress.unspent.to_string())),
        "Character tab must remind the player to rest at a bed when points are banked: {visible_texts:?}"
    );
    let skills_pane = ctx
        .character_panes
        .iter()
        .find(|(_, pane)| pane.0 == CharacterSubtab::Skills)
        .map(|(entity, _)| entity)
        .expect("the Character tab has a Skills pane");
    assert!(
        ctx.children.iter_descendants(skills_pane).any(|entity| {
            ctx.texts
                .get(entity)
                .is_ok_and(|(text, _)| text.0.contains(&unspent_skill_points_label(skill_balance)))
        }),
        "the Skills subtab must show the banked skill balance"
    );
    let view = ctx
        .character_orbit
        .single()
        .expect("read-only Character Orbit view");
    assert_eq!(view.selected(), OrbitTarget::Skill(GATHERER));
    assert_eq!(view.data().confirmed_ranks, *starting_skills);
    assert_eq!(view.data().attributes, *starting);
    assert_eq!(view.data().level, progress.level);
    assert_eq!(
        view.data().remaining_skill_points(),
        skill_balance,
        "read-only inspection must not spend the skill balance"
    );
}

/// A confirming or Spend Later click resolves the allocation and leaves
/// `SleepMenu` on the same frame, so the plan runner may never observe the
/// exhausted plan. Once play resumes with the allocation closed, hand the
/// wake expectations to the wake check.
fn drive_allocating_closed(ctx: &mut WorldDrive) {
    if ctx.allocation.is_open() {
        return;
    }
    let WorldCheck::Allocating {
        night,
        day_before,
        expected_ranks,
        expected_skills,
        expected_progress,
        expected_skill_balance,
        ..
    } = ctx.phase.clone()
    else {
        return;
    };
    if night == Night::CancelRehearsal {
        return;
    }
    *ctx.phase = WorldCheck::WakeCheck {
        night,
        day_before,
        expected_ranks,
        expected_skills,
        expected_progress,
        expected_skill_balance,
    };
}

fn drive_bed_wake_and_after(ctx: &mut WorldDrive) {
    match ctx.phase.clone() {
        WorldCheck::ApproachTentBed { night } if !ctx.menu.is_open() => {
            let (_, _, transform, _, _) = &mut *ctx.player;
            transform.translation = TENT_APPROACH;
            *ctx.phase = WorldCheck::OpenTentBedMenu { night };
        }
        WorldCheck::OpenTentBedMenu { night } => drive_open_tent_bed(ctx, night),
        WorldCheck::WakeCheck { .. } => drive_wake_check(ctx),
        WorldCheck::CastPress => drive_cast_press(ctx),
        WorldCheck::CastWait { .. } => drive_cast_wait(ctx),
        WorldCheck::ApproachNemi { .. } => drive_approach_nemi(ctx),
        WorldCheck::NemiOpened => {
            if ctx.dialogue.is_open() {
                *ctx.phase = WorldCheck::NemiCycle { first: None };
            }
        }
        WorldCheck::NemiCycle { first } => drive_nemi_cycle(ctx, first),
        WorldCheck::NemiReply { .. } => drive_nemi_reply(ctx),
        WorldCheck::NemiClosing if !ctx.dialogue.is_open() => {
            *ctx.phase = WorldCheck::DefeatPlayer {
                after: Recovery::PlainRollback,
            };
        }
        WorldCheck::DefeatPlayer { after } => drive_defeat_player(ctx, after),
        _ => {}
    }
}

fn drive_open_tent_bed(ctx: &mut WorldDrive, night: Night) {
    let (_, controller, _, _, _) = &*ctx.player;
    if controller.grounded && at_bed(&ctx.nearby) && matches!(*ctx.next, NextState::Unchanged) {
        ctx.keys.press(KeyCode::KeyE);
        *ctx.phase = WorldCheck::BedMenuChoose {
            night,
            choice: night.choice(),
            day_before: ctx.clock.day(),
            navigated: false,
        };
    }
}

fn assert_wake_checkpoint(
    ctx: &WorldDrive,
    night: Night,
    expected_ranks: &AttributeRanks,
    expected_skills: &SkillRanks,
    expected_progress: &CharacterProgress,
) {
    let checkpoint = ctx
        .run_save
        .checkpoint()
        .expect("a successful night must leave a checkpoint expectation");
    assert_checkpoint_bed(&ctx.run_save, STARTING_TENT_BED);
    let (ranks, skills, progress) = match night {
        Night::Rehearsal | Night::ConfirmSave => (
            expected_ranks.clone(),
            expected_skills.clone(),
            *expected_progress,
        ),
        Night::ConfirmPlain | Night::CancelRehearsal => (
            ctx.baseline.ranks.clone().expect("baseline ranks"),
            ctx.baseline.skills.clone().expect("baseline skills"),
            ctx.baseline
                .checkpoint_progress
                .expect("Sleep and Save checkpoint progress"),
        ),
    };
    assert_eq!(checkpoint.progression.ranks(), ranks);
    assert_eq!(checkpoint.progression.skill_ranks(), skills);
    assert_eq!(checkpoint.progression.progress(), progress);
}

fn drive_wake_check(ctx: &mut WorldDrive) {
    let WorldCheck::WakeCheck {
        night,
        day_before,
        expected_ranks,
        expected_skills,
        expected_progress,
        expected_skill_balance,
    } = ctx.phase.clone()
    else {
        return;
    };
    let (_, controller, _, ranks, progress) = *ctx.player;
    if !controller.grounded || ctx.clock.day() != day_before + 1 {
        return;
    }
    let skills = ctx.skill_ranks.single().expect("confirmed skills").clone();
    assert_eq!(*ranks, expected_ranks, "live ranks after {night:?}");
    assert_eq!(skills, expected_skills, "live skills after {night:?}");
    assert_eq!(
        *progress, expected_progress,
        "live progress after {night:?}"
    );
    assert_eq!(
        progress.skill_unspent, expected_skill_balance,
        "banked skill balance after {night:?}"
    );
    if night == Night::Rehearsal {
        assert!(ctx.journal.is_complete(REST_BEFORE_THE_RELAY));
        ctx.baseline.checkpoint_progress = Some(*progress);
        ctx.baseline.checkpoint_day = day_before + 1;
    }
    assert!(
        !ctx.tutorials.is_enabled(),
        "allocation nights run with tips off"
    );
    assert_wake_checkpoint(
        ctx,
        night,
        &expected_ranks,
        &expected_skills,
        &expected_progress,
    );
    *ctx.phase = match night {
        Night::Rehearsal => WorldCheck::ApproachTentBed {
            night: Night::CancelRehearsal,
        },
        Night::CancelRehearsal => WorldCheck::CastPress,
        Night::ConfirmPlain => WorldCheck::CastPress,
        Night::ConfirmSave => WorldCheck::DefeatPlayer {
            after: Recovery::SaveRollback {
                ranks: expected_ranks,
                skills: expected_skills,
                progress: expected_progress,
            },
        },
    };
}

fn drive_cast_press(ctx: &mut WorldDrive) {
    let (_, controller, _, _, _) = &*ctx.player;
    if !controller.grounded || ctx.menu.is_open() || ctx.dialogue.is_open() {
        return;
    }
    let known = &mut *ctx.known_powers;
    if known.active().is_none() {
        let first = *known
            .known
            .iter()
            .next()
            .expect("Mystic starts with a known Power");
        known
            .set_active(Some(first))
            .expect("first known Power can be active");
    }
    let active = known.active().expect("an active Power");
    let powers = ctx.powers.as_deref().expect("shipped Powers catalog");
    let definition = powers.get(active).expect("active Power in catalog");
    let expected = quote_power_cost(
        definition,
        Some(&ctx.modifiers),
        &power_cast_context(controller),
        Some(&ctx.actor_statuses),
        ctx.status_catalog.as_deref(),
    )
    .cost;
    let before = (*ctx.uumma).current();
    assert!(
        expected > 0.0 && before >= expected,
        "player must afford the discounted cast ({before} Uumma, cost {expected})"
    );
    assert!(
        expected < f64::from(definition.cost),
        "confirmed Alchemist rank must discount the cast ({} vs catalog {})",
        expected,
        definition.cost
    );
    ctx.keys.press(KeyCode::KeyQ);
    *ctx.phase = WorldCheck::CastWait {
        before,
        expected,
        saw_casting: false,
    };
}

fn drive_cast_wait(ctx: &mut WorldDrive) {
    let WorldCheck::CastWait {
        before,
        expected,
        saw_casting,
    } = ctx.phase.clone()
    else {
        return;
    };
    match &**ctx.cast_cycle {
        CastCycle::Casting { cost, .. } => {
            assert!(
                (cost - expected).abs() < 0.001,
                "cast must quote the discounted cost {expected}, got {cost}"
            );
            if !saw_casting {
                *ctx.phase = WorldCheck::CastWait {
                    before,
                    expected,
                    saw_casting: true,
                };
            }
        }
        CastCycle::Idle if saw_casting => {
            let after = (*ctx.uumma).current();
            assert!(
                after < before,
                "completed cast must spend Uumma ({before} -> {after})"
            );
            *ctx.phase = WorldCheck::ApproachNemi { placed: false };
        }
        CastCycle::Idle => {}
    }
}

fn drive_approach_nemi(ctx: &mut WorldDrive) {
    let WorldCheck::ApproachNemi { placed } = ctx.phase.clone() else {
        return;
    };
    if !placed {
        let nemi = ctx.nemi.translation;
        let (_, _, transform, _, _) = &mut *ctx.player;
        transform.translation = nemi + Vec3::new(0.0, 0.1, 1.5);
        *ctx.phase = WorldCheck::ApproachNemi { placed: true };
        return;
    }
    let (_, controller, _, _, _) = &*ctx.player;
    if controller.grounded && matches!(ctx.nearby.0, Some((_, InteractionTarget::Talk))) {
        ctx.keys.press(KeyCode::KeyE);
        *ctx.phase = WorldCheck::NemiOpened;
    }
}

fn drive_nemi_cycle(ctx: &mut WorldDrive, first: Option<String>) {
    assert!(
        ctx.dialogue.is_open(),
        "Nemi dialogue must stay open while cycling"
    );
    let selected = ctx.dialogue.selected_topic().map(str::to_owned);
    if selected.as_deref() == Some(SURVEY_TOPIC) {
        ctx.keys.press(KeyCode::KeyE);
        *ctx.phase = WorldCheck::NemiReply { photo: None };
        return;
    }
    if let (Some(first), Some(selected)) = (&first, &selected) {
        assert_ne!(
            selected, first,
            "Surveyor topic never became selectable: a full topic cycle returned to {first}"
        );
    }
    ctx.keys.press(KeyCode::ArrowDown);
    *ctx.phase = WorldCheck::NemiCycle {
        first: first.or(selected),
    };
}

fn drive_nemi_reply(ctx: &mut WorldDrive) {
    let WorldCheck::NemiReply { photo } = ctx.phase.clone() else {
        return;
    };
    match photo {
        Some(entity) if !ctx.captures.contains(entity) => {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = WorldCheck::NemiClosing;
        }
        Some(_) => {}
        None => {
            assert!(
                matches!(
                    ctx.dialogue.screen(),
                    Some(Screen::Conversation {
                        page: Page::Reply(_),
                        ..
                    })
                ),
                "choosing the unlocked survey topic must reach its reply page"
            );
            assert!(
                ctx.dialogue.text().is_some(),
                "the survey reply page must carry its reply text"
            );
            *ctx.phase = WorldCheck::NemiReply {
                photo: Some(capture(&mut ctx.commands, "orbit-survey-topic")),
            };
        }
    }
}

fn drive_defeat_player(ctx: &mut WorldDrive, after: Recovery) {
    let (entity, controller, _, _, _) = &*ctx.player;
    if !controller.grounded || ctx.menu.is_open() || ctx.dialogue.is_open() {
        return;
    }
    defeat(&mut ctx.hits, *entity);
    let origin = checkpoint_origin(STARTING_TENT_BED)
        .expect("tent checkpoint origin")
        .arrival;
    *ctx.phase = WorldCheck::ContinueAfterDeath {
        defeated: *entity,
        origin,
        after,
    };
}

/// Charm points needed to buy Surveyor rank one from the draft's starting
/// ranks, read from the shipped catalog instead of restating its tuning.
fn surveyor_charm_shortfall(catalog: &Skills, draft: &AttributeAllocationDraft) -> u8 {
    let surveyor = catalog.get(SURVEYOR).expect("Surveyor in shipped catalog");
    let required = surveyor.ranks[0]
        .requirements
        .iter()
        .find(|req| req.attribute == AttributeId::Charm)
        .expect("Surveyor Charm requirement")
        .minimum;
    required.saturating_sub(draft.starting_rank(AttributeId::Charm))
}

struct PlanOutcome {
    steps: Vec<AllocStep>,
    ranks: AttributeRanks,
    skills: SkillRanks,
    progress: CharacterProgress,
    skill_balance: u32,
}

fn build_plan(
    night: Night,
    choice: SleepChoice,
    draft: &AttributeAllocationDraft,
    catalog: &Skills,
    baseline: &ProgressionBaseline,
) -> PlanOutcome {
    let available_attr = draft.available_points();
    let available_skill = draft.available_skill_points();
    assert!(
        available_skill >= 3,
        "joint allocation rehearsal needs three banked skill points, draft has {available_skill}"
    );
    let baseline_ranks = baseline.ranks.clone().expect("baseline ranks");
    let baseline_skills = baseline.skills.clone().expect("baseline skills");
    match night {
        Night::Rehearsal => PlanOutcome {
            steps: rehearsal_steps(choice, available_attr, available_skill),
            ranks: baseline_ranks,
            skills: baseline_skills,
            progress: CharacterProgress {
                level: draft.projected_level(),
                unspent: available_attr,
                skill_unspent: available_skill,
                granted_skill_points: draft.granted_skill_points(),
            },
            skill_balance: available_skill,
        },
        Night::CancelRehearsal | Night::ConfirmPlain | Night::ConfirmSave => {
            let shortfall = surveyor_charm_shortfall(catalog, draft);
            let confirm = night != Night::CancelRehearsal;
            let ranks = baseline_ranks.clone().with_rank(
                AttributeId::Charm,
                baseline_ranks
                    .rank(AttributeId::Charm)
                    .saturating_add(shortfall),
            );
            let skills = SkillRanks::default()
                .with_rank(GATHERER, 1)
                .with_rank(SURVEYOR, 1)
                .with_rank(ALCHEMIST, 1);
            PlanOutcome {
                steps: final_route_steps(
                    choice,
                    available_attr,
                    available_skill,
                    shortfall,
                    confirm,
                ),
                ranks,
                skills,
                progress: CharacterProgress {
                    level: draft.projected_level(),
                    unspent: available_attr.saturating_sub(u32::from(shortfall)),
                    skill_unspent: available_skill.saturating_sub(3),
                    granted_skill_points: draft.granted_skill_points(),
                },
                skill_balance: available_skill.saturating_sub(3),
            }
        }
    }
}

fn push_buy(
    steps: &mut Vec<AllocStep>,
    proposed: &mut SkillRanks,
    skill: ContentId,
    remaining_attr: u32,
    remaining_skill: u32,
) {
    steps.push(AllocStep::ClickSkill(skill));
    steps.push(AllocStep::Expect(ExpectDraft {
        selected_skill: Some(skill),
        ..Default::default()
    }));
    steps.push(AllocStep::ClickControl(AllocationControl::BuySkill));
    proposed.set_rank(skill, proposed.rank(skill) + 1);
    steps.push(AllocStep::Expect(ExpectDraft {
        proposed: Some(proposed.clone()),
        remaining_attr: Some(remaining_attr),
        remaining_skill: Some(remaining_skill),
        live_unchanged: true,
        ..Default::default()
    }));
}

fn rehearsal_steps(
    choice: SleepChoice,
    available_attr: u32,
    available_skill: u32,
) -> Vec<AllocStep> {
    let mut steps = vec![
        AllocStep::Expect(ExpectDraft {
            action: Some(choice),
            focus: Some(AllocationFocus::Action(AllocationAction::SpendLater)),
            ..Default::default()
        }),
        AllocStep::Capture("sleep-allocation-focus"),
        AllocStep::Press(KeyCode::ArrowDown),
        AllocStep::Expect(ExpectDraft {
            focus: Some(AllocationFocus::Attribute(AttributeId::Vitality)),
            ..Default::default()
        }),
        AllocStep::Press(KeyCode::ArrowRight),
        AllocStep::Expect(ExpectDraft {
            added: Some((AttributeId::Vitality, 1)),
            remaining_attr: Some(available_attr - 1),
            remaining_skill: Some(available_skill),
            live_unchanged: true,
            ..Default::default()
        }),
        AllocStep::Capture("sleep-allocation-preview"),
        AllocStep::Press(KeyCode::ArrowLeft),
        AllocStep::Expect(ExpectDraft {
            added: Some((AttributeId::Vitality, 0)),
            remaining_attr: Some(available_attr),
            remaining_skill: Some(available_skill),
            no_changes: Some(true),
            ..Default::default()
        }),
        AllocStep::Press(KeyCode::ArrowUp),
        AllocStep::Expect(ExpectDraft {
            focus: Some(AllocationFocus::Action(AllocationAction::SpendLater)),
            ..Default::default()
        }),
        AllocStep::Capture("sleep-allocation-no-spend"),
        AllocStep::CtrlTab,
        AllocStep::Expect(ExpectDraft {
            tab: Some(AllocationTab::Skills),
            focus: Some(AllocationFocus::SkillGraph),
            ..Default::default()
        }),
    ];
    let mut proposed = SkillRanks::default();
    push_buy(
        &mut steps,
        &mut proposed,
        CONCENTRATION,
        available_attr,
        available_skill - 1,
    );
    push_buy(
        &mut steps,
        &mut proposed,
        COMPOSURE,
        available_attr,
        available_skill - 2,
    );
    push_buy(
        &mut steps,
        &mut proposed,
        ALCHEMIST,
        available_attr,
        available_skill - 3,
    );
    steps.extend([
        AllocStep::Capture("sleep-allocation-joint-skills"),
        AllocStep::ClickSkill(COMPOSURE),
        AllocStep::Expect(ExpectDraft {
            selected_skill: Some(COMPOSURE),
            ..Default::default()
        }),
        // Undoing Composure would strand the proposed Alchemist hybrid.
        AllocStep::Press(KeyCode::Backspace),
        AllocStep::Expect(ExpectDraft {
            proposed: Some(proposed),
            remaining_attr: Some(available_attr),
            remaining_skill: Some(available_skill - 3),
            feedback: Some(true),
            live_unchanged: true,
            ..Default::default()
        }),
        AllocStep::ClickControl(AllocationControl::Action(AllocationAction::Reset)),
        AllocStep::Expect(ExpectDraft {
            remaining_attr: Some(available_attr),
            remaining_skill: Some(available_skill),
            proposed: Some(SkillRanks::default()),
            no_changes: Some(true),
            live_unchanged: true,
            ..Default::default()
        }),
        AllocStep::Capture("sleep-allocation-reset"),
        AllocStep::ClickControl(AllocationControl::Action(AllocationAction::SpendLater)),
    ]);
    steps
}

fn final_route_steps(
    choice: SleepChoice,
    available_attr: u32,
    available_skill: u32,
    charm_shortfall: u8,
    confirm: bool,
) -> Vec<AllocStep> {
    let remaining_attr = available_attr - u32::from(charm_shortfall);
    let mut steps = vec![AllocStep::Expect(ExpectDraft {
        action: Some(choice),
        focus: Some(AllocationFocus::Action(AllocationAction::SpendLater)),
        ..Default::default()
    })];
    // Charm can be clipped below the list on short windows. Focus it from
    // the footer, then let layout apply the scroll before aiming the mouse.
    steps.push(AllocStep::Press(KeyCode::ArrowUp));
    steps.push(AllocStep::Expect(ExpectDraft {
        focus: Some(AllocationFocus::Attribute(AttributeId::Charm)),
        ..Default::default()
    }));
    for _ in 0..charm_shortfall {
        steps.push(AllocStep::ClickControl(
            AllocationControl::IncreaseAttribute(AttributeId::Charm),
        ));
    }
    steps.push(AllocStep::Expect(ExpectDraft {
        added: Some((AttributeId::Charm, charm_shortfall)),
        remaining_attr: Some(remaining_attr),
        remaining_skill: Some(available_skill),
        live_unchanged: true,
        ..Default::default()
    }));
    steps.push(AllocStep::CtrlTab);
    steps.push(AllocStep::Expect(ExpectDraft {
        tab: Some(AllocationTab::Skills),
        focus: Some(AllocationFocus::SkillGraph),
        ..Default::default()
    }));
    let mut proposed = SkillRanks::default();
    push_buy(
        &mut steps,
        &mut proposed,
        GATHERER,
        remaining_attr,
        available_skill - 1,
    );
    push_buy(
        &mut steps,
        &mut proposed,
        SURVEYOR,
        remaining_attr,
        available_skill - 2,
    );
    push_buy(
        &mut steps,
        &mut proposed,
        ALCHEMIST,
        remaining_attr,
        available_skill - 3,
    );
    steps.push(AllocStep::Capture(if confirm {
        "sleep-allocation-joint-final"
    } else {
        "sleep-allocation-cancel-draft"
    }));
    if confirm {
        steps.extend([
            AllocStep::CtrlTab,
            AllocStep::Expect(ExpectDraft {
                tab: Some(AllocationTab::Attributes),
                ..Default::default()
            }),
            // Lowering Charm below the Surveyor minimum would invalidate
            // the proposed route, so the edit is rejected by name.
            AllocStep::ClickControl(AllocationControl::DecreaseAttribute(AttributeId::Charm)),
            AllocStep::Expect(ExpectDraft {
                added: Some((AttributeId::Charm, charm_shortfall)),
                remaining_attr: Some(remaining_attr),
                remaining_skill: Some(available_skill - 3),
                proposed: Some(proposed),
                feedback: Some(true),
                live_unchanged: true,
                ..Default::default()
            }),
            AllocStep::CtrlTab,
            AllocStep::Expect(ExpectDraft {
                tab: Some(AllocationTab::Skills),
                ..Default::default()
            }),
            AllocStep::ClickSkill(SURVEYOR),
            AllocStep::Expect(ExpectDraft {
                selected_skill: Some(SURVEYOR),
                ..Default::default()
            }),
            AllocStep::ClickControl(AllocationControl::Action(AllocationAction::Confirm)),
        ]);
    } else {
        steps.push(AllocStep::Press(KeyCode::Escape));
    }
    steps
}

#[derive(SystemParam)]
pub(super) struct AllocDrive<'w, 's> {
    baseline: Res<'w, ProgressionBaseline>,
    catalog: Option<Res<'w, Skills>>,
    allocation: Res<'w, SleepAllocation>,
    ranks: Single<'w, 's, &'static AttributeRanks, (With<Player>, Without<Dead>)>,
    confirmed: Single<'w, 's, &'static SkillRanks, (With<Player>, Without<Dead>)>,
    texts: Query<'w, 's, &'static Text>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    controls: Query<
        'w,
        's,
        (
            &'static AllocationControl,
            Option<&'static PickingInteraction>,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    nodes: Query<
        'w,
        's,
        (
            &'static OrbitNodeButton,
            Option<&'static PickingInteraction>,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    draft_views: Query<'w, 's, Entity, (With<OrbitView>, Without<CharacterOrbit>)>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    window: Single<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    pointer: MessageWriter<'w, PointerInput>,
    commands: SmokeCommands<'w, 's>,
}

pub(super) fn drive_sleep_menu(mut phase: ResMut<WorldCheck>, mut drive: AllocDrive) {
    drive.keys.reset_all();
    match phase.clone() {
        WorldCheck::BedMenuChoose {
            night,
            choice,
            day_before,
            navigated,
        } => drive_bed_menu_choose(&mut phase, &mut drive, night, choice, day_before, navigated),
        WorldCheck::Allocating { .. } => run_alloc_step(&mut phase, &mut drive),
        _ => {}
    }
}

fn drive_bed_menu_choose(
    phase: &mut ResMut<WorldCheck>,
    drive: &mut AllocDrive,
    night: Night,
    choice: SleepChoice,
    day_before: u32,
    navigated: bool,
) {
    if drive.allocation.is_open() {
        start_allocating(phase, drive, night, day_before);
        return;
    }
    assert_bed_menu_offers_save(&drive.texts);
    if choice == SleepChoice::Sleep && !navigated {
        drive.keys.press(KeyCode::ArrowUp);
        **phase = WorldCheck::BedMenuChoose {
            night,
            choice,
            day_before,
            navigated: true,
        };
        return;
    }
    drive.keys.press(KeyCode::Enter);
}

fn start_allocating(
    phase: &mut ResMut<WorldCheck>,
    drive: &AllocDrive,
    night: Night,
    day_before: u32,
) {
    let draft = drive
        .allocation
        .draft()
        .expect("open allocation must carry a draft")
        .clone();
    let catalog = drive.catalog.as_deref().expect("shipped Skills catalog");
    let outcome = build_plan(night, night.choice(), &draft, catalog, &drive.baseline);
    **phase = WorldCheck::Allocating {
        night,
        day_before,
        plan: outcome.steps,
        index: 0,
        click: None,
        capture: None,
        expected_ranks: outcome.ranks,
        expected_skills: outcome.skills,
        expected_progress: outcome.progress,
        expected_skill_balance: outcome.skill_balance,
    };
}

fn run_alloc_step(phase: &mut ResMut<WorldCheck>, drive: &mut AllocDrive) {
    let WorldCheck::Allocating {
        night,
        day_before,
        plan,
        index,
        click,
        capture: pending,
        expected_ranks,
        expected_skills,
        expected_progress,
        expected_skill_balance,
    } = &mut **phase
    else {
        return;
    };
    if *index >= plan.len() {
        let wake = WorldCheck::WakeCheck {
            night: *night,
            day_before: *day_before,
            expected_ranks: expected_ranks.clone(),
            expected_skills: expected_skills.clone(),
            expected_progress: *expected_progress,
            expected_skill_balance: *expected_skill_balance,
        };
        **phase = match night {
            Night::CancelRehearsal => WorldCheck::BedMenuChoose {
                night: Night::ConfirmPlain,
                choice: SleepChoice::Sleep,
                day_before: *day_before,
                navigated: true,
            },
            _ => wake,
        };
        return;
    }
    let step = plan[*index].clone();
    match step {
        AllocStep::Press(key) => {
            drive.keys.press(key);
            *index += 1;
        }
        AllocStep::CtrlTab => {
            drive.keys.press(KeyCode::ControlLeft);
            drive.keys.press(KeyCode::Tab);
            *index += 1;
        }
        AllocStep::Expect(expect) => {
            assert_draft(drive, &expect);
            *index += 1;
        }
        AllocStep::Capture(name) => {
            if pending.is_none() {
                *pending = Some(capture(&mut drive.commands, name));
            } else if !drive.captures.contains(pending.expect("pending capture")) {
                *pending = None;
                *index += 1;
            }
        }
        AllocStep::ClickControl(control) => {
            let target = drive
                .controls
                .iter()
                .find(|(kind, ..)| **kind == control)
                .map(|(_, interaction, node, pose)| (interaction.copied(), *node, *pose));
            if let Some(target) = target {
                drive_allocation_click(drive, target, click, index);
            }
        }
        AllocStep::ClickSkill(skill) => {
            let Ok(view) = drive.draft_views.single() else {
                return;
            };
            let target = drive
                .nodes
                .iter()
                .find(|(button, ..)| {
                    button.view == view && button.target == OrbitTarget::Skill(skill)
                })
                .map(|(_, interaction, node, pose)| (interaction.copied(), *node, *pose));
            if let Some(target) = target {
                drive_allocation_click(drive, target, click, index);
            }
        }
    }
}

fn drive_allocation_click(
    drive: &mut AllocDrive,
    (interaction, node, pose): (Option<PickingInteraction>, ComputedNode, UiGlobalTransform),
    click: &mut Option<ClickPhase>,
    index: &mut usize,
) {
    if node.size().min_element() <= 0.0 {
        return;
    }
    // A resize can move the footer or rebuild Orbit between input frames.
    // Press coordinates alone don't move the pointer. Re-aim until picking
    // confirms the intended target, then check the press before releasing.
    let phase = match click.unwrap_or(ClickPhase::Move) {
        ClickPhase::Press if interaction != Some(PickingInteraction::Hovered) => ClickPhase::Move,
        ClickPhase::Release if interaction != Some(PickingInteraction::Pressed) => {
            // Cancel the missed press before lifting the button so a control
            // that slid under the pointer can't receive an unintended click.
            drive.pointer.write(PointerInput::new(
                PointerId::Mouse,
                ui_pointer_location(*drive.window, &node, &pose),
                PointerAction::Cancel,
            ));
            send_click_at(
                *drive.window,
                &mut drive.pointer,
                &node,
                &pose,
                ClickPhase::Release,
            );
            *click = None;
            return;
        }
        phase => phase,
    };
    if send_click_at(*drive.window, &mut drive.pointer, &node, &pose, phase) {
        *click = phase.next();
        if click.is_none() {
            *index += 1;
        }
    }
}

fn assert_draft(drive: &AllocDrive, expect: &ExpectDraft) {
    let allocation = &drive.allocation;
    let draft = allocation.draft().expect("allocation draft");
    if let Some(action) = expect.action {
        assert_eq!(allocation.action(), Some(action));
    }
    if let Some(focus) = expect.focus {
        assert_eq!(allocation.focus(), Some(focus));
    }
    if let Some(tab) = expect.tab {
        assert_eq!(allocation.tab(), Some(tab));
    }
    if let Some(skill) = expect.selected_skill {
        assert_eq!(
            allocation.selected_skill(),
            Some(OrbitTarget::Skill(skill)),
            "draft must select {skill}"
        );
    }
    if let Some((attribute, added)) = expect.added {
        assert_eq!(
            draft.added(attribute),
            added,
            "draft {attribute:?} increase"
        );
    }
    if let Some(remaining) = expect.remaining_attr {
        assert_eq!(draft.remaining_points(), remaining, "attribute balance");
    }
    if let Some(remaining) = expect.remaining_skill {
        assert_eq!(draft.remaining_skill_points(), remaining, "skill balance");
    }
    if let Some(proposed) = &expect.proposed {
        assert_eq!(&draft.proposed_skills(), proposed, "proposed skill ranks");
    }
    if let Some(no_changes) = expect.no_changes {
        assert_eq!(draft.has_changes(), !no_changes, "draft change state");
    }
    if let Some(feedback) = expect.feedback {
        assert_eq!(
            allocation.feedback().is_some(),
            feedback,
            "allocation feedback must {} be shown",
            if feedback { "now" } else { "not" }
        );
    }
    if expect.live_unchanged {
        let ranks = drive.baseline.ranks.as_ref().expect("baseline ranks");
        let skills = drive.baseline.skills.as_ref().expect("baseline skills");
        assert_eq!(
            &**drive.ranks, ranks,
            "draft edits must not alter live attribute ranks"
        );
        assert_eq!(
            &**drive.confirmed, skills,
            "draft edits must not alter live skill ranks"
        );
    }
}

pub(super) fn at_bed(nearby: &Nearby) -> bool {
    matches!(nearby.0, Some((_, InteractionTarget::Bed)))
}

pub(super) fn defeat(hits: &mut MessageWriter<Hit>, entity: Entity) {
    hits.write(Hit {
        source: entity,
        target: entity,
        damage: u16::MAX,
        contact: None,
    });
}

pub(super) fn assert_checkpoint_bed(run_save: &RunSave, bed: ContentId) {
    assert_eq!(
        run_save
            .checkpoint()
            .expect("a bed save must record a checkpoint")
            .checkpoint_bed,
        bed,
        "the rollback target must be the {bed} checkpoint"
    );
}

pub(super) fn assert_bed_menu_offers_save(texts: &Query<&Text>) {
    for label in ["Sleep", "Sleep and Save", "Cancel"] {
        assert!(
            texts.iter().any(|text| text.0 == label),
            "the bed menu must offer {label}"
        );
    }
}

#[derive(Default)]
pub(super) enum DeathScreenCheck {
    #[default]
    WatchCollapse,
    WaitForBlack,
    WaitForCapture(Entity),
    PressContinue,
    ReleaseContinue,
    WaitForReload(Duration),
}

pub(super) fn check_death_screen(
    phase: Res<WorldCheck>,
    mut check: Local<DeathScreenCheck>,
    mut checked_defeated: Local<Option<Entity>>,
    player: Single<(Entity, &DeathAnimation), (With<Player>, With<Dead>)>,
    animations: Query<&AnimationPlayer>,
    button: Single<(&Visibility, &ComputedNode, &UiGlobalTransform), With<ContinueAfterDeath>>,
    captures: Query<(), With<Screenshot>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
    mut commands: SmokeCommands,
    time: Res<Time<Virtual>>,
) {
    let WorldCheck::ContinueAfterDeath { defeated, .. } = &*phase else {
        panic!("world smoke entered GameOver from {phase:?}");
    };
    let (entity, death) = *player;
    assert_eq!(entity, *defeated, "Continue must precede world reset");
    // The scenario dies more than once; restart the click sequence for
    // each new defeated player instead of resuming the last reload wait.
    if *checked_defeated != Some(*defeated) {
        *checked_defeated = Some(*defeated);
        *check = DeathScreenCheck::default();
    }
    let animation = animations
        .get(death.players[0])
        .expect("player animation must remain bound during GameOver")
        .animation(death.clip)
        .expect("the collapse must be the active death clip");
    let (visibility, layout, transform) = *button;
    match *check {
        DeathScreenCheck::WatchCollapse => {
            assert_eq!(*visibility, Visibility::Hidden);
            assert!(!animation.is_finished());
            if animation.seek_time() >= 0.5 {
                capture(&mut commands, "fresh-death-fade");
                *check = DeathScreenCheck::WaitForBlack;
            }
        }
        DeathScreenCheck::WaitForBlack if *visibility == Visibility::Inherited => {
            assert!(animation.is_finished());
            *check = DeathScreenCheck::WaitForCapture(capture(&mut commands, "fresh-game-over"));
        }
        DeathScreenCheck::WaitForCapture(screenshot)
            if !captures.contains(screenshot)
                && send_click_at(*window, &mut pointer, layout, transform, ClickPhase::Move) =>
        {
            *check = DeathScreenCheck::PressContinue;
        }
        DeathScreenCheck::PressContinue
            if send_click_at(*window, &mut pointer, layout, transform, ClickPhase::Press) =>
        {
            *check = DeathScreenCheck::ReleaseContinue;
        }
        DeathScreenCheck::ReleaseContinue
            if send_click_at(
                *window,
                &mut pointer,
                layout,
                transform,
                ClickPhase::Release,
            ) =>
        {
            *check = DeathScreenCheck::WaitForReload(time.elapsed());
        }
        DeathScreenCheck::WaitForReload(released_at) => {
            assert!(
                time.elapsed() - released_at < CONTINUE_RESPONSE_DEADLINE,
                "the window-coordinate click on Continue did not leave Game Over"
            );
        }
        _ => {}
    }
}
