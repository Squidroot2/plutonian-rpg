//! Desktop coverage for the shipped outpost, hatch inspection, death screen, and sleep-only progression.
use super::{SmokeCommands, capture, input::ui_pointer_location, inventory::walk};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, CharacterInspection, CharacterListPane},
    camera::Orbit,
    combat::{Dead, Hit},
    combat_feedback::DeathAnimation,
    content::ContentId,
    dialogue::Dialogue,
    dungeon::{HATCH, HATCH_INSPECT},
    interaction::{InteractionTarget, Nearby},
    level_up::LevelBanner,
    player::{CharacterProgress, Player},
    quest::{QuestAction, QuestJournal, REST_BEFORE_THE_RELAY},
    save::{RespawnClock, RunSave, STARTING_TENT_BED},
    skills::SkillRanks,
    ui::{
        death_screen::ContinueAfterDeath,
        menu_ui::{MenuTab, PlayerMenu},
        sleep_allocation::{AllocationAction, AllocationFocus, SleepAllocation, SleepChoice},
    },
    world::{SmokeRun, WorldLayout},
};
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    picking::pointer::{PointerAction, PointerButton, PointerId, PointerInput},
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

#[derive(Resource, Default)]
pub(super) struct ProgressionBaseline(Option<AttributeRanks>);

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
    },
    WaitLevelUpBanner {
        settled: u8,
    },
    WaitLevelUpBannerCapture(Entity),
    WaitLevelUpBannerClear,
    OpenCharacterTab,
    InspectCharacterDown,
    CaptureCharacterBanked {
        settle: u8,
    },
    CloseCharacterTab(Entity),
    ApproachTentBed,
    OpenTentBedMenu,
    BedMenuSelectSave {
        day_before: u32,
    },
    AllocationInitialFocus {
        day_before: u32,
        settle: u8,
    },
    AllocationFocusAttribute {
        day_before: u32,
        photo: Entity,
    },
    AllocationIncreasePreview {
        day_before: u32,
    },
    AllocationCapturePreview {
        day_before: u32,
        settle: u8,
    },
    AllocationUndoPreview {
        day_before: u32,
        photo: Entity,
    },
    AllocationRefocusSpendLater {
        day_before: u32,
    },
    AllocationCaptureNoSpend {
        day_before: u32,
        settle: u8,
    },
    AllocationConfirmNoSpend {
        day_before: u32,
        photo: Entity,
    },
    WaitNoSpendSleep {
        day_before: u32,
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
        Without<Dead>,
    >,
    orbit: ResMut<'w, Orbit>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    dialogue: Res<'w, Dialogue>,
    skill_ranks: Query<'w, 's, &'static mut SkillRanks, With<Player>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    banners: Query<'w, 's, &'static Children, With<LevelBanner>>,
    character_panes: Query<'w, 's, Entity, With<CharacterListPane>>,
    children: Query<'w, 's, &'static Children>,
    texts: Query<'w, 's, (&'static Text, Option<&'static Visibility>)>,
    menu: Res<'w, PlayerMenu>,
    inspection: Res<'w, CharacterInspection>,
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
        | WorldCheck::CaptureCharacterBanked { .. }
        | WorldCheck::CloseCharacterTab(_) => drive_banner_and_character(&mut ctx),
        WorldCheck::ApproachTentBed
        | WorldCheck::OpenTentBedMenu
        | WorldCheck::WaitNoSpendSleep { .. } => drive_bed_and_verify(&mut ctx),
        _ => {}
    }
}

fn drive_outpost_and_death(ctx: &mut WorldDrive, press_frames: &mut Local<u32>) {
    let (entity, controller, transform, ranks, _) = &mut *ctx.player;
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
            };
        }
        WorldCheck::DismissMarkings => {
            if ctx.dialogue.is_open() && press_frames.is_multiple_of(15) {
                ctx.keys.press(KeyCode::KeyE);
            }
        }
        WorldCheck::ContinueAfterDeath { defeated, origin }
            if *entity != defeated && controller.grounded =>
        {
            assert!(
                position.xz().distance(origin.xz()) < 0.1,
                "death must recover at the starting spawn {origin:?}, got {position:?}"
            );
            ctx.baseline.0 = Some((*ranks).clone());
            for action in [
                QuestAction::TalkedToNemi,
                QuestAction::RecoveredCore,
                QuestAction::ReturnedCore,
            ] {
                ctx.journal.record(action);
            }
            *ctx.phase = WorldCheck::WaitLevelUpBanner { settled: 0 };
        }
        _ => {}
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
                assert!(progress.level.get() >= 2 && progress.unspent > 0);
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
            assert_eq!(ctx.inspection.selected, AttributeId::Vitality);
            ctx.keys.press(KeyCode::ArrowDown);
            *ctx.phase = WorldCheck::CaptureCharacterBanked {
                settle: UI_SETTLE_FRAMES,
            };
        }
        WorldCheck::CaptureCharacterBanked { settle } => {
            if settle > 0 {
                *ctx.phase = WorldCheck::CaptureCharacterBanked { settle: settle - 1 };
            } else {
                let starting = ctx.baseline.0.as_ref().expect("starting ranks captured");
                assert!(ctx.menu.is_on(MenuTab::Character));
                assert_eq!(ctx.inspection.selected, AttributeId::Endurance);
                assert_eq!(ranks, starting);
                assert!(progress.unspent > 0);
                let pane = ctx
                    .character_panes
                    .single()
                    .expect("one Character tab pane");
                let has_bed_reminder = ctx.children.iter_descendants(pane).any(|entity| {
                    ctx.texts.get(entity).is_ok_and(|(text, vis)| {
                        vis.is_none_or(|v| !matches!(v, Visibility::Hidden))
                            && text.0.contains("bed")
                    })
                });
                assert!(
                    has_bed_reminder,
                    "Character tab must remind the player to rest at a bed when points are banked"
                );
                *ctx.phase =
                    WorldCheck::CloseCharacterTab(capture(&mut ctx.commands, "character-banked"));
            }
        }
        WorldCheck::CloseCharacterTab(photo) if !ctx.captures.contains(photo) => {
            ctx.keys.press(KeyCode::Escape);
            *ctx.phase = WorldCheck::ApproachTentBed;
        }
        _ => {}
    }
}

fn drive_bed_and_verify(ctx: &mut WorldDrive) {
    let (_, controller, transform, ranks, progress) = &mut *ctx.player;
    match ctx.phase.clone() {
        WorldCheck::ApproachTentBed if !ctx.menu.is_open() => {
            transform.translation = TENT_APPROACH;
            *ctx.phase = WorldCheck::OpenTentBedMenu;
        }
        WorldCheck::OpenTentBedMenu
            if controller.grounded
                && at_bed(&ctx.nearby)
                && matches!(*ctx.next, NextState::Unchanged) =>
        {
            ctx.keys.press(KeyCode::KeyE);
            *ctx.phase = WorldCheck::BedMenuSelectSave {
                day_before: ctx.clock.day(),
            };
        }
        WorldCheck::WaitNoSpendSleep { day_before } => {
            let starting = ctx.baseline.0.as_ref().expect("starting ranks captured");
            assert_eq!(ctx.clock.day(), day_before + 1);
            assert_checkpoint_bed(&ctx.run_save, STARTING_TENT_BED);
            assert!(ctx.journal.is_complete(REST_BEFORE_THE_RELAY));
            assert_eq!(*ranks, starting);
            assert!(progress.unspent > 0);
            let checkpoint = ctx
                .run_save
                .checkpoint()
                .expect("Sleep and Save checkpoint recorded");
            assert_eq!(checkpoint.progression.ranks(), *starting);
            assert_eq!(checkpoint.progression.progress().unspent, progress.unspent);
            info!(
                "WORLD SMOKE PASS: walked out of the starting tent, inspected the hatch markings with a learned perk, continued through death, inspected progression, and saved without spending in {:.2}s",
                ctx.run.0.elapsed().as_secs_f64()
            );
            ctx.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

pub(super) fn drive_sleep_menu(
    mut phase: ResMut<WorldCheck>,
    baseline: Res<ProgressionBaseline>,
    ranks: Single<&AttributeRanks, (With<Player>, Without<Dead>)>,
    allocation: Res<SleepAllocation>,
    texts: Query<&Text>,
    captures: Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
) {
    keys.reset_all();
    match *phase {
        WorldCheck::BedMenuSelectSave { day_before } => {
            assert_bed_menu_offers_save(&texts);
            assert!(!allocation.is_open());
            keys.press(KeyCode::Enter);
            *phase = WorldCheck::AllocationInitialFocus {
                day_before,
                settle: UI_SETTLE_FRAMES,
            };
        }
        WorldCheck::AllocationInitialFocus { day_before, settle }
            if allocation.is_open() && allocation.accepts_input() =>
        {
            if settle > 0 {
                *phase = WorldCheck::AllocationInitialFocus {
                    day_before,
                    settle: settle - 1,
                };
            } else {
                assert_eq!(allocation.action(), Some(SleepChoice::SleepAndSave));
                assert_eq!(
                    allocation.focus(),
                    Some(AllocationFocus::Action(AllocationAction::SpendLater))
                );
                *phase = WorldCheck::AllocationFocusAttribute {
                    day_before,
                    photo: capture(&mut commands, "sleep-allocation-focus"),
                };
            }
        }
        WorldCheck::AllocationFocusAttribute { day_before, photo } if !captures.contains(photo) => {
            keys.press(KeyCode::ArrowDown);
            *phase = WorldCheck::AllocationIncreasePreview { day_before };
        }
        WorldCheck::AllocationIncreasePreview { day_before } => {
            assert_eq!(
                allocation.focus(),
                Some(AllocationFocus::Attribute(AttributeId::Vitality))
            );
            keys.press(KeyCode::ArrowRight);
            *phase = WorldCheck::AllocationCapturePreview {
                day_before,
                settle: UI_SETTLE_FRAMES,
            };
        }
        WorldCheck::AllocationCapturePreview { day_before, settle } => {
            if settle > 0 {
                *phase = WorldCheck::AllocationCapturePreview {
                    day_before,
                    settle: settle - 1,
                };
            } else {
                let starting = baseline.0.as_ref().expect("starting ranks captured");
                assert_eq!(
                    allocation
                        .draft()
                        .expect("allocation draft")
                        .added(AttributeId::Vitality),
                    1
                );
                assert_eq!(*ranks, starting);
                *phase = WorldCheck::AllocationUndoPreview {
                    day_before,
                    photo: capture(&mut commands, "sleep-allocation-preview"),
                };
            }
        }
        WorldCheck::AllocationUndoPreview { day_before, photo } if !captures.contains(photo) => {
            keys.press(KeyCode::ArrowLeft);
            *phase = WorldCheck::AllocationRefocusSpendLater { day_before };
        }
        WorldCheck::AllocationRefocusSpendLater { day_before } => {
            let draft = allocation.draft().expect("allocation draft");
            assert_eq!(draft.added(AttributeId::Vitality), 0);
            assert!(!draft.has_changes());
            keys.press(KeyCode::ArrowUp);
            *phase = WorldCheck::AllocationCaptureNoSpend {
                day_before,
                settle: UI_SETTLE_FRAMES,
            };
        }
        WorldCheck::AllocationCaptureNoSpend { day_before, settle } => {
            if settle > 0 {
                *phase = WorldCheck::AllocationCaptureNoSpend {
                    day_before,
                    settle: settle - 1,
                };
            } else {
                assert_eq!(
                    allocation.focus(),
                    Some(AllocationFocus::Action(AllocationAction::SpendLater))
                );
                *phase = WorldCheck::AllocationConfirmNoSpend {
                    day_before,
                    photo: capture(&mut commands, "sleep-allocation-no-spend"),
                };
            }
        }
        WorldCheck::AllocationConfirmNoSpend { day_before, photo } if !captures.contains(photo) => {
            keys.press(KeyCode::Enter);
            *phase = WorldCheck::WaitNoSpendSleep { day_before };
        }
        _ => {}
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
    let location = || ui_pointer_location(*window, layout, transform);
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
        DeathScreenCheck::WaitForCapture(screenshot) if !captures.contains(screenshot) => {
            pointer.write(PointerInput::new(
                PointerId::Mouse,
                location(),
                PointerAction::Move { delta: Vec2::ZERO },
            ));
            *check = DeathScreenCheck::PressContinue;
        }
        DeathScreenCheck::PressContinue => {
            pointer.write(PointerInput::new(
                PointerId::Mouse,
                location(),
                PointerAction::Press(PointerButton::Primary),
            ));
            *check = DeathScreenCheck::ReleaseContinue;
        }
        DeathScreenCheck::ReleaseContinue => {
            pointer.write(PointerInput::new(
                PointerId::Mouse,
                location(),
                PointerAction::Release(PointerButton::Primary),
            ));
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
