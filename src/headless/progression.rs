//! End-to-end headless checks for joint sleep progression (#742, #800).
//!
//! Exercises the shipped Character tab, starting tent bed, eligible Crossing
//! Inn bed, *Rest Before the Relay* leveling rest, failed saves, disk reloads,
//! death rollback via **Continue**, and multi-level no-spending challenge runs.

use super::{game, load_session, playing_game, step_until, tap_key};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{Health, Hit, Uumma},
    content::{ContentId, test_items, test_placements, test_powers, test_recipes, test_skills},
    experience::{DiscoveredLocations, Experience, ExperienceNotice, test_support::earned},
    headless_harness::{
        LevelGains, SleepMenuChoice, click_allocation_control, open_allocation_at_bed,
        open_sleep_menu, place_player, record_level_gains, save_at_checkpoint_bed,
        sleep_through_menu,
    },
    interaction::pointer_click,
    level::Level,
    player::{CharacterProgress, Player, PlayerName, PlayerWorldExt, Stamina},
    player_menu::{MenuTab, PlayerMenu},
    quest::{QuestAction, QuestJournal, QuestStatus, REST_BEFORE_THE_RELAY},
    save::{
        CROSSING_INN_BED, RespawnClock, RunSave, STARTING_TENT_BED, SaveNotice, SaveSlot, Weekday,
        checkpoint_origin,
    },
    skills::{SkillRanks, earned_skill_points},
    ui::{
        character_ui::{CharacterPane, CharacterSubtab, SkillTreeOpen},
        death_screen::ContinueAfterDeath,
        level_up::LevelBanner,
        map_ui::{DateText, WeekdayChip},
        menu_ui::{MENU_SELECTED_BORDER, SELECTED},
        sleep::{Fade, WakeDate},
        sleep_allocation::{
            AllocationAction, AllocationControl, AllocationTab, SleepAllocation, SleepChoice,
        },
        tutorial::TutorialTips,
    },
};
use bevy::prelude::*;
use plutonian_game::save::test_support::{record_unknown_fact, write_edited_save};
use std::{fs, path::PathBuf};

const TENT_BED_APPROACH: Vec3 = Vec3::new(9.45, 0.08, -3.55);
const GOLDEN_FIXTURES: [&str; 5] = [
    "before-broodmother",
    "after-old-relay",
    "after-broodmother",
    "caravan-arrived",
    "after-inn-cellar",
];

struct TempSaveDir(PathBuf);

impl TempSaveDir {
    fn of(app: &App) -> Self {
        Self(
            app.world()
                .resource::<SaveSlot>()
                .directory()
                .expect("headless test save directory")
                .to_owned(),
        )
    }
}

impl Drop for TempSaveDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn record_and_drain_quests(app: &mut App, actions: &[QuestAction]) {
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        for &action in actions {
            journal.record(action);
        }
    }
    step_until(app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
}

fn record_and_drain_fact(app: &mut App, fact: &str) {
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::FactId::new(fact))
        .expect("shipped fact");
    step_until(app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
}

fn wait_for_playing(app: &mut App) {
    step_until(app, 250, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn wait_for_grounded_playing(app: &mut App) {
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(app, 1_000, |world| world.actor_data::<Player>().grounded);
    app.update();
}

fn reload_latest_save_from_disk(app: &mut App) {
    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let mut slot = SaveSlot::open(Some(save_dir));
    assert!(slot.available(), "expected a saved checkpoint file on disk");
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(
        slot.load_into(
            0,
            &mut run,
            crate::content::SaveCatalogs {
                areas: &crate::content::test_areas(),
                items: test_items(),
                shops: plutonian_game::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: test_placements(),
                powers: test_powers(),
                recipes: test_recipes(),
                skills: test_skills(),
                quests: crate::content::test_quests(),
                facts: crate::content::test_facts(),
            },
        ),
        "latest saved checkpoint must load cleanly from disk"
    );
    *app.world_mut().resource_mut::<RunSave>() = run;
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    wait_for_grounded_playing(app);
}

fn die_and_continue(app: &mut App) {
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    let button = {
        step_until(app, 200, |world| {
            world
                .query_filtered::<&Visibility, With<ContinueAfterDeath>>()
                .iter(world)
                .any(|vis| matches!(vis, Visibility::Inherited))
        });
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<ContinueAfterDeath>>()
            .single(world)
            .expect("one Continue button on Game Over")
    };
    app.world_mut().trigger(pointer_click(button));
    wait_for_grounded_playing(app);
}

fn assert_checkpoint_bed(app: &App, bed: ContentId) {
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("expected active checkpoint")
            .checkpoint_bed(),
        bed,
        "checkpoint bed must match {bed}"
    );
}

fn assert_at_checkpoint_bed(app: &App, bed: ContentId) {
    assert_checkpoint_bed(app, bed);
    let world = app.world();
    let origin =
        checkpoint_origin(&crate::content::test_areas(), bed).expect("valid checkpoint bed origin");
    assert_eq!(world.actor_data::<Player>().area, origin.area);
    assert!(world.actor_data::<Player>().grounded);
    let pos = world.actor_data::<Transform>().translation;
    assert!(
        pos.xz().distance(origin.arrival.xz()) < 0.1,
        "{bed} arrival must land near {:?}, got {pos:?}",
        origin.arrival
    );
}

fn assert_live_progression(
    app: &App,
    expected_ranks: &AttributeRanks,
    expected_progress: &CharacterProgress,
    expected_xp: Experience,
    expected_day: u32,
) {
    let world = app.world();
    let effects = expected_ranks.effects();
    assert_eq!(world.actor_data::<AttributeRanks>(), expected_ranks);
    assert_eq!(world.actor_data::<CharacterProgress>(), expected_progress);
    assert_eq!(*world.actor_data::<Experience>(), expected_xp);
    assert_eq!(world.resource::<RespawnClock>().day(), expected_day);
    assert_eq!(
        world.actor_data::<Health>().maximum(),
        effects.health,
        "Health maximum must match confirmed Vitality rank"
    );
    assert_eq!(
        world.actor_data::<Stamina>().maximum(),
        effects.stamina,
        "Stamina maximum must match confirmed Endurance rank"
    );
    assert_eq!(
        world.actor_data::<Uumma>().maximum(),
        effects.uumma,
        "Uumma maximum must match confirmed Focus rank"
    );
}

/// Assert the stored pool rests at `expected` unspent skill points for
/// `level`: the pool itself, never a balance recomputed from ranks.
fn assert_skill_balance(app: &App, level: Level, expected: u32) {
    let progress = app.world().actor_data::<CharacterProgress>();
    assert_eq!(progress.level, level, "skill balance level must match");
    assert_eq!(
        progress.skill_unspent, expected,
        "banked skill balance must survive the night"
    );
}

fn banner_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut children_query = world.query_filtered::<&Children, With<LevelBanner>>();
    let children: Vec<Entity> = children_query
        .iter(world)
        .flat_map(|list| list.iter())
        .collect();
    children
        .into_iter()
        .filter_map(|child| world.get::<Text>(child).map(|text| text.0.clone()))
        .collect()
}

fn character_pane_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let pane = world
        .query::<(Entity, &CharacterPane)>()
        .iter(world)
        .find(|(_, pane)| pane.0 == CharacterSubtab::Attributes)
        .map(|(entity, _)| entity)
        .expect("the Character tab has an Attributes pane");
    let mut children_query = world.query::<&Children>();
    let descendants: Vec<Entity> = children_query.query(world).iter_descendants(pane).collect();
    descendants
        .into_iter()
        .filter_map(|entity| {
            let visible = world
                .get::<Visibility>(entity)
                .is_none_or(|vis| !matches!(vis, Visibility::Hidden));
            visible
                .then(|| world.get::<Text>(entity).map(|text| text.0.clone()))
                .flatten()
        })
        .collect()
}

fn inspect_character_tab_read_only(
    app: &mut App,
    baseline_ranks: &AttributeRanks,
    expected_progress: &CharacterProgress,
) {
    tap_key(app, KeyCode::KeyH, "h");
    assert!(
        app.world()
            .resource::<PlayerMenu>()
            .is_on(MenuTab::Character)
    );
    assert_eq!(
        *app.world().resource::<CharacterSubtab>(),
        CharacterSubtab::Attributes
    );
    let vitality_next = baseline_ranks
        .clone()
        .with_rank(
            AttributeId::Vitality,
            baseline_ranks.rank(AttributeId::Vitality) + 1,
        )
        .effects()
        .describe(AttributeId::Vitality);
    let initial_texts = character_pane_texts(app);
    assert!(
        initial_texts
            .iter()
            .any(|text| text.contains("bed")
                && text.contains(&expected_progress.unspent.to_string())),
        "Character tab must remind about banked points and resting at a bed: {initial_texts:?}"
    );
    assert!(
        initial_texts
            .iter()
            .any(|text| text.contains(&vitality_next)),
        "Character tab must show Vitality next-rank preview: {initial_texts:?}"
    );

    // Keyboard route through the subtabs and the tree, with no spend control
    // anywhere on it. Escape closes the tree before it would close the menu.
    let view = |app: &App| {
        (
            *app.world().resource::<CharacterSubtab>(),
            app.world().resource::<SkillTreeOpen>().0,
        )
    };
    tap_key(app, KeyCode::ArrowRight, "");
    assert_eq!(view(app), (CharacterSubtab::Skills, false));
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(view(app), (CharacterSubtab::Skills, true));
    tap_key(app, KeyCode::Space, " ");
    tap_key(app, KeyCode::Escape, "");
    assert_eq!(view(app), (CharacterSubtab::Skills, false));
    assert!(app.world().resource::<PlayerMenu>().is_open());
    tap_key(app, KeyCode::ArrowLeft, "");
    assert_eq!(view(app), (CharacterSubtab::Attributes, false));
    assert_eq!(app.world().actor_data::<AttributeRanks>(), baseline_ranks);
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        expected_progress
    );

    tap_key(app, KeyCode::Escape, "");
    assert!(!app.world().resource::<PlayerMenu>().is_open());
}

/// Choose the tent's preselected Sleep and Save and wait out the fade to the
/// allocation screen, during which the bed choices take no input. Returns the
/// respawn day before sleeping.
fn open_allocation_behind_blackout(app: &mut App) -> u32 {
    let day_before = open_sleep_menu(app, TENT_BED_APPROACH, "tent cot");
    tap_key(app, KeyCode::Enter, "");
    assert!(
        !app.world().resource::<SleepAllocation>().is_open(),
        "the screen fades to black before the allocation screen opens"
    );
    tap_key(app, KeyCode::Escape, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu,
        "bed choices must ignore input during the fade"
    );
    step_until(app, 50, |world| {
        world.resource::<SleepAllocation>().is_open()
    });
    app.update();
    day_before
}

fn confirm_tent_allocation_and_compare_paths(
    app: &mut App,
    baseline_ranks: &AttributeRanks,
    starting_progress: &CharacterProgress,
) -> (
    AttributeRanks,
    CharacterProgress,
    SkillRanks,
    Experience,
    u32,
) {
    let baseline_skills = app.world().actor_data::<SkillRanks>().clone();
    let day_before = open_allocation_behind_blackout(app);
    assert_eq!(
        app.world().resource::<SleepAllocation>().action(),
        Some(SleepChoice::SleepAndSave)
    );
    let available = app
        .world()
        .resource::<SleepAllocation>()
        .draft()
        .expect("tent allocation draft")
        .available_points();
    assert!(available >= starting_progress.unspent);

    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Vitality),
    );
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Vitality),
    );
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Focus),
    );
    assert_eq!(
        app.world().actor_data::<AttributeRanks>(),
        baseline_ranks,
        "draft edits must not alter live ranks"
    );
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        starting_progress,
        "draft edits must not alter live unspent points"
    );
    assert_eq!(
        app.world().actor_data::<Health>().maximum(),
        baseline_ranks.effects().health,
        "draft edits must not alter live Health maximum"
    );

    // Undo one increase and then reset the whole draft before confirming.
    click_allocation_control(
        app,
        AllocationControl::DecreaseAttribute(AttributeId::Vitality),
    );
    {
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("draft after undo");
        assert_eq!(draft.added(AttributeId::Vitality), 1);
        assert_eq!(draft.remaining_points(), available - 2);
    }
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Reset));
    {
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("draft after reset");
        assert!(!draft.has_changes());
        assert_eq!(draft.remaining_points(), draft.available_points());
    }

    // Confirm a partial attribute spend: Vitality +1 and Focus +1 with
    // the attribute remainder banked. The joint draft banks the skill
    // balance untouched for the plain nights below to spend.
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Vitality),
    );
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Focus),
    );
    let tent_skills = baseline_skills;
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    let world = app.world_mut();
    let fade = world
        .query_filtered::<&BackgroundColor, With<Fade>>()
        .single(world)
        .expect("confirming starts the sleep fade");
    assert_eq!(
        fade.0.alpha(),
        1.0,
        "the sleep fade must continue from black, not reveal the bed"
    );
    wait_for_playing(app);

    let tent_ranks = baseline_ranks
        .clone()
        .with_rank(
            AttributeId::Vitality,
            baseline_ranks.rank(AttributeId::Vitality) + 1,
        )
        .with_rank(
            AttributeId::Focus,
            baseline_ranks.rank(AttributeId::Focus) + 1,
        );
    let tent_level = app.world().actor_data::<CharacterProgress>().level;
    let tent_progress = CharacterProgress {
        level: tent_level,
        unspent: available - 2,
        // No skill ranks were bought that night, so the pool is the
        // starting bank plus any points the rest itself earned.
        skill_unspent: starting_progress.skill_unspent.saturating_add(
            earned_skill_points(tent_level)
                .saturating_sub(earned_skill_points(starting_progress.level)),
        ),
        granted_skill_points: starting_progress.granted_skill_points,
    };
    let tent_xp = *app.world().actor_data::<Experience>();
    let day_tent = day_before + 1;
    assert_live_progression(app, &tent_ranks, &tent_progress, tent_xp, day_tent);
    assert_eq!(
        app.world().actor_data::<SkillRanks>(),
        &tent_skills,
        "live skill ranks must be the confirmed ranks"
    );
    assert_skill_balance(app, tent_progress.level, tent_progress.skill_unspent);
    assert_checkpoint_bed(app, STARTING_TENT_BED);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    let gains_after_tent = app.world().resource::<LevelGains>().0.len();

    reload_latest_save_from_disk(app);
    assert_live_progression(app, &tent_ranks, &tent_progress, tent_xp, day_tent);
    assert_eq!(
        app.world().actor_data::<SkillRanks>(),
        &tent_skills,
        "loaded skill ranks must match the checkpoint"
    );
    assert_skill_balance(app, tent_progress.level, tent_progress.skill_unspent);
    assert_at_checkpoint_bed(app, STARTING_TENT_BED);
    assert_eq!(
        app.world().resource::<LevelGains>().0.len(),
        gains_after_tent,
        "disk reload must not replay a level celebration"
    );

    die_and_continue(app);
    assert_live_progression(app, &tent_ranks, &tent_progress, tent_xp, day_tent);
    assert_eq!(
        app.world().actor_data::<SkillRanks>(),
        &tent_skills,
        "Continue after death must restore the checkpoint skill ranks"
    );
    assert_at_checkpoint_bed(app, STARTING_TENT_BED);
    assert_eq!(
        app.world().resource::<LevelGains>().0.len(),
        gains_after_tent,
        "Continue after death must not replay a level celebration"
    );

    (tent_ranks, tent_progress, tent_skills, tent_xp, day_tent)
}

fn check_tent_plain_sleep_rolls_back(
    app: &mut App,
    tent_ranks: &AttributeRanks,
    tent_progress: &CharacterProgress,
    tent_skills: &SkillRanks,
    tent_xp: Experience,
    day_tent: u32,
) {
    #[derive(Clone, Copy)]
    enum Rollback {
        Reload,
        DeathContinue,
        FallRecovery,
    }
    let plain_ranks = tent_ranks.clone().with_rank(
        AttributeId::Endurance,
        tent_ranks.rank(AttributeId::Endurance) + 1,
    );
    let plain_progress = CharacterProgress {
        level: tent_progress.level,
        unspent: tent_progress.unspent - 1,
        // The plain night buys one skill rank and earns no level.
        skill_unspent: tent_progress.skill_unspent - 1,
        granted_skill_points: tent_progress.granted_skill_points,
    };
    for rollback in [
        Rollback::Reload,
        Rollback::DeathContinue,
        Rollback::FallRecovery,
    ] {
        assert_eq!(
            app.world().actor_data::<SkillRanks>(),
            tent_skills,
            "each plain night must start from the checkpoint skill ranks"
        );
        let day_before =
            open_allocation_at_bed(app, TENT_BED_APPROACH, "tent cot", SleepMenuChoice::Sleep);
        assert_eq!(
            app.world().resource::<SleepAllocation>().action(),
            Some(SleepChoice::Sleep)
        );
        click_allocation_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Endurance),
        );
        assert!(
            app.world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("plain draft before skill purchase")
                .available_skill_points()
                > 0,
            "the plain scenario must bank a skill point to spend"
        );
        click_allocation_control(app, AllocationControl::SelectTab(AllocationTab::Skills));
        tap_key(app, KeyCode::ArrowUp, "");
        click_allocation_control(app, AllocationControl::BuySkill);
        let plain_skills = {
            let draft = app
                .world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("plain draft after skill purchase");
            assert_eq!(
                draft.spent_skill_points(),
                1,
                "one skill rank must be proposed before confirming"
            );
            draft.proposed_skills()
        };
        assert_ne!(plain_skills, *tent_skills);
        click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
        wait_for_playing(app);
        assert_live_progression(app, &plain_ranks, &plain_progress, tent_xp, day_before + 1);
        assert_eq!(
            app.world().actor_data::<SkillRanks>(),
            &plain_skills,
            "plain sleep must install the confirmed skill ranks live"
        );
        assert_skill_balance(app, plain_progress.level, plain_progress.skill_unspent);
        assert_eq!(
            app.world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("tent checkpoint survives plain sleep")
                .progression()
                .ranks(),
            *tent_ranks
        );
        assert_eq!(
            app.world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("tent checkpoint survives plain sleep")
                .progression()
                .progress(),
            *tent_progress
        );
        assert_eq!(
            app.world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("tent checkpoint survives plain sleep")
                .progression()
                .skill_ranks(),
            *tent_skills,
            "plain sleep must leave the checkpoint skill ranks untouched"
        );

        match rollback {
            Rollback::Reload => reload_latest_save_from_disk(app),
            Rollback::DeathContinue => die_and_continue(app),
            Rollback::FallRecovery => {
                // Fall recovery preserves the live run: the plain night's
                // ranks and balances survive it, unlike death rollback.
                let player = app.world().player_entity();
                app.world_mut()
                    .get_mut::<Transform>(player)
                    .expect("player transform")
                    .translation = Vec3::new(0.0, -100.0, 0.0);
                step_until(app, 500, |world| {
                    world.actor_data::<Player>().grounded
                        && world.actor_data::<Transform>().translation.y > -50.0
                });
                app.update();
                assert_live_progression(
                    app,
                    &plain_ranks,
                    &plain_progress,
                    tent_xp,
                    day_before + 1,
                );
                assert_eq!(
                    app.world().actor_data::<SkillRanks>(),
                    &plain_skills,
                    "fall recovery must preserve the live skill ranks"
                );
                assert_skill_balance(app, plain_progress.level, plain_progress.skill_unspent);
                reload_latest_save_from_disk(app);
            }
        }
        assert_live_progression(app, tent_ranks, tent_progress, tent_xp, day_tent);
        assert_eq!(
            app.world().actor_data::<SkillRanks>(),
            tent_skills,
            "rollback must restore the checkpoint skill ranks"
        );
        assert_skill_balance(app, tent_progress.level, tent_progress.skill_unspent);
        assert_at_checkpoint_bed(app, STARTING_TENT_BED);
    }
}

fn unlock_and_arrive_at_inn(app: &mut App) -> (Vec3, CharacterProgress, Experience) {
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .complete_inn_infestation();
    step_until(app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    let inn_approach = checkpoint_origin(&crate::content::test_areas(), CROSSING_INN_BED)
        .expect("inn checkpoint origin")
        .arrival;
    place_player(app, inn_approach);
    step_until(app, 100, |world| {
        world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&ContentId::new("inn"))
            && world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    let progress = *app.world().actor_data::<CharacterProgress>();
    let xp = *app.world().actor_data::<Experience>();
    (inn_approach, progress, xp)
}

fn check_inn_bed_dismissal_plain_sleep_and_save(
    app: &mut App,
    tent_ranks: &AttributeRanks,
    tent_progress: &CharacterProgress,
    tent_xp: Experience,
    day_tent: u32,
) {
    let (inn_approach, before_inn_progress, _before_inn_xp) = unlock_and_arrive_at_inn(app);

    // Dismissal via Cancel returns to bed choices without spending or advancing the day.
    open_allocation_at_bed(app, inn_approach, "inn bed", SleepMenuChoice::SleepAndSave);
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Strength),
    );
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Cancel));
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    assert!(!app.world().resource::<SleepAllocation>().is_open());
    assert_eq!(app.world().actor_data::<AttributeRanks>(), tent_ranks);
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        &before_inn_progress
    );
    assert_eq!(app.world().resource::<RespawnClock>().day(), day_tent);
    tap_key(app, KeyCode::Escape, "");
    wait_for_playing(app);
    assert_checkpoint_bed(app, STARTING_TENT_BED);

    // Ordinary Sleep at the inn bed commits live only; death rolls back to the tent checkpoint.
    let inn_plain_ranks = tent_ranks.clone().with_rank(
        AttributeId::Strength,
        tent_ranks.rank(AttributeId::Strength) + 1,
    );
    let inn_plain_progress = CharacterProgress {
        level: before_inn_progress.level,
        unspent: before_inn_progress.unspent - 1,
        skill_unspent: before_inn_progress.skill_unspent,
        granted_skill_points: before_inn_progress.granted_skill_points,
    };
    let inn_plain_xp = *app.world().actor_data::<Experience>();
    open_allocation_at_bed(app, inn_approach, "inn bed", SleepMenuChoice::Sleep);
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Strength),
    );
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    wait_for_playing(app);
    assert_live_progression(
        app,
        &inn_plain_ranks,
        &inn_plain_progress,
        inn_plain_xp,
        day_tent + 1,
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("tent checkpoint stays active")
            .checkpoint_bed(),
        STARTING_TENT_BED
    );
    die_and_continue(app);
    assert_live_progression(app, tent_ranks, tent_progress, tent_xp, day_tent);
    assert_at_checkpoint_bed(app, STARTING_TENT_BED);

    // Sleep and Save at the inn bed persists across both disk reload and death Continue.
    let (inn_approach, before_inn_save_progress, before_inn_save_xp) =
        unlock_and_arrive_at_inn(app);
    open_allocation_at_bed(app, inn_approach, "inn bed", SleepMenuChoice::SleepAndSave);
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Strength),
    );
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Agility),
    );
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    wait_for_playing(app);

    let inn_ranks = tent_ranks
        .clone()
        .with_rank(
            AttributeId::Strength,
            tent_ranks.rank(AttributeId::Strength) + 1,
        )
        .with_rank(
            AttributeId::Agility,
            tent_ranks.rank(AttributeId::Agility) + 1,
        );
    let inn_progress = CharacterProgress {
        level: before_inn_save_progress.level,
        unspent: before_inn_save_progress.unspent - 2,
        skill_unspent: before_inn_save_progress.skill_unspent,
        granted_skill_points: before_inn_save_progress.granted_skill_points,
    };
    let day_inn = day_tent + 1;
    assert_live_progression(app, &inn_ranks, &inn_progress, before_inn_save_xp, day_inn);
    assert_checkpoint_bed(app, CROSSING_INN_BED);
    let gains_after_inn = app.world().resource::<LevelGains>().0.len();

    reload_latest_save_from_disk(app);
    assert_live_progression(app, &inn_ranks, &inn_progress, before_inn_save_xp, day_inn);
    assert_at_checkpoint_bed(app, CROSSING_INN_BED);
    assert_eq!(
        app.world().resource::<LevelGains>().0.len(),
        gains_after_inn
    );

    die_and_continue(app);
    assert_live_progression(app, &inn_ranks, &inn_progress, before_inn_save_xp, day_inn);
    assert_at_checkpoint_bed(app, CROSSING_INN_BED);
    assert_eq!(
        app.world().resource::<LevelGains>().0.len(),
        gains_after_inn
    );
}

#[test]
pub(super) fn sleep_progression_loop_covers_character_tent_inn_reload_and_death_continue() {
    let mut app = playing_game();
    let _temp_dir = TempSaveDir::of(&app);
    record_level_gains(&mut app);

    let baseline_ranks = app.world().actor_data::<AttributeRanks>().clone();
    record_and_drain_fact(&mut app, "talked_to_nemi");
    record_and_drain_quests(&mut app, &[QuestAction::RecoveredCore]);
    record_and_drain_fact(&mut app, "returned_beacon_core");
    record_and_drain_quests(
        &mut app,
        &[
            QuestAction::EnteredRelay,
            QuestAction::OpenedArchiveGate,
            QuestAction::ReadSurveyLog,
        ],
    );
    let starting_progress = *app.world().actor_data::<CharacterProgress>();
    // Nothing has been spent yet, so the balance must equal everything
    // production grants for the reached level, whatever tuning sets that to.
    let mut fresh_progress = CharacterProgress::default();
    fresh_progress.advance_to(starting_progress.level);
    assert_eq!(
        starting_progress.unspent, fresh_progress.unspent,
        "completing The Last Light and Old Relay must bank every granted point, got {starting_progress:?}"
    );
    assert_eq!(
        starting_progress.skill_unspent, fresh_progress.skill_unspent,
        "completing The Last Light and Old Relay must bank every earned skill point, got {starting_progress:?}"
    );
    assert!(
        starting_progress.unspent >= 3,
        "the tent draft scenario drafts three increases before undoing one, got {starting_progress:?}"
    );
    assert_eq!(app.world().actor_data::<AttributeRanks>(), &baseline_ranks);
    assert!(
        app.world()
            .resource::<LevelGains>()
            .0
            .iter()
            .any(|gain| !gain.from_rest),
        "gameplay XP must fire a non-rest level celebration"
    );
    let play_banner = banner_texts(&mut app);
    assert!(
        play_banner.iter().any(|line| line.contains("bed")),
        "play-earned level-up banner must direct the player to a bed: {play_banner:?}"
    );

    inspect_character_tab_read_only(&mut app, &baseline_ranks, &starting_progress);
    let (tent_ranks, tent_progress, tent_skills, tent_xp, day_tent) =
        confirm_tent_allocation_and_compare_paths(&mut app, &baseline_ranks, &starting_progress);
    check_tent_plain_sleep_rolls_back(
        &mut app,
        &tent_ranks,
        &tent_progress,
        &tent_skills,
        tent_xp,
        day_tent,
    );
    check_inn_bed_dismissal_plain_sleep_and_save(
        &mut app,
        &tent_ranks,
        &tent_progress,
        tent_xp,
        day_tent,
    );
}

#[derive(Resource, Default)]
struct WakeDates(Vec<String>);

fn track_wake_dates(app: &mut App) {
    app.init_resource::<WakeDates>().add_systems(
        Last,
        |dates: Query<&Text, Added<WakeDate>>,
         clock: Res<RespawnClock>,
         mut seen: ResMut<WakeDates>| {
            for date in &dates {
                assert_eq!(
                    date.0,
                    crate::save::PlutonianDate::from_day(clock.day()).to_string()
                );
                seen.0.push(date.0.clone());
            }
        },
    );
}

fn assert_wake_dates(app: &mut App, expected: &[&str]) {
    let world = app.world_mut();
    assert!(world.query::<&WakeDate>().iter(world).next().is_none());
    assert_eq!(
        std::mem::take(&mut world.resource_mut::<WakeDates>().0),
        expected
    );
}

fn assert_failed_save_preserves_prior_checkpoint(
    app: &mut App,
    baseline_ranks: &AttributeRanks,
    staged_progress: CharacterProgress,
    staged_xp: Experience,
    prior_day: u32,
) {
    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save dir")
        .to_owned();
    track_wake_dates(app);
    app.world_mut().insert_resource(SaveSlot::open(None));

    // Re-enter the allocation screen from SleepMenu after the prior Cancel.
    tap_key(app, KeyCode::Enter, "");
    step_until(app, 50, |world| {
        world.resource::<SleepAllocation>().is_open()
    });
    app.update();
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Vitality),
    );
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Focus),
    );
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    wait_for_playing(app);
    assert_wake_dates(app, &[]);

    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Could not save.")
    );
    assert_eq!(app.world().actor_data::<AttributeRanks>(), baseline_ranks);
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        &staged_progress
    );
    assert_eq!(*app.world().actor_data::<Experience>(), staged_xp);
    assert_eq!(app.world().resource::<RespawnClock>().day(), prior_day);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert!(app.world().resource::<LevelGains>().0.is_empty());
    assert_eq!(app.world().resource::<ExperienceNotice>().text, None);
    let prior_checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("prior Day 1 checkpoint must survive failed write");
    assert_eq!(prior_checkpoint.progression().ranks(), *baseline_ranks);
    assert_eq!(prior_checkpoint.progression().progress().unspent, 0);

    app.world_mut()
        .insert_resource(SaveSlot::open(Some(save_dir)));
}

fn retry_rest_spending_all_points(
    app: &mut App,
    baseline_ranks: &AttributeRanks,
    expected_xp: Experience,
    expected_progress: CharacterProgress,
    staged_progress: CharacterProgress,
    reward: u64,
    prior_day: u32,
) -> (AttributeRanks, CharacterProgress, u32) {
    open_allocation_at_bed(
        app,
        TENT_BED_APPROACH,
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    click_allocation_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Focus),
    );
    for _ in 0..(expected_progress.unspent - 1) {
        click_allocation_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Vitality),
        );
    }
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("rest allocation draft after spending all points")
            .remaining_points(),
        0
    );
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    wait_for_playing(app);

    let confirmed_ranks = baseline_ranks
        .clone()
        .with_rank(
            AttributeId::Focus,
            baseline_ranks.rank(AttributeId::Focus) + 1,
        )
        .with_rank(
            AttributeId::Vitality,
            baseline_ranks.rank(AttributeId::Vitality)
                + u8::try_from(expected_progress.unspent - 1).expect("points fit in u8"),
        );
    let confirmed_progress = CharacterProgress {
        unspent: 0,
        ..expected_progress
    };
    let day_after_rest = prior_day + 1;
    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Game saved.")
    );
    assert_live_progression(
        app,
        &confirmed_ranks,
        &confirmed_progress,
        expected_xp,
        day_after_rest,
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .pending_completion_xp(),
        0
    );
    assert_eq!(
        app.world().resource::<ExperienceNotice>().text,
        Some(format!("+{reward} XP"))
    );
    let gains = &app.world().resource::<LevelGains>().0;
    assert_eq!(gains.len(), 1);
    assert_eq!(gains[0].level, expected_progress.level);
    assert_eq!(gains[0].points, expected_progress.unspent);
    assert_eq!(
        gains[0].skill_points,
        expected_progress
            .skill_unspent
            .saturating_sub(staged_progress.skill_unspent),
        "the rest celebration must report skill points newly earned that night"
    );
    assert!(gains[0].from_rest);
    let rest_banner = banner_texts(app);
    assert!(
        !rest_banner.is_empty(),
        "rest-earned level must show banner"
    );
    assert!(
        rest_banner.iter().all(|line| !line.contains("bed")),
        "rest-earned banner must not direct another rest: {rest_banner:?}"
    );
    (confirmed_ranks, confirmed_progress, day_after_rest)
}

/// A second sleep with every attribute point spent but a skill point
/// banked opens the allocation screen for the skill balance alone;
/// Spend Later continues the night with both balances intact, and the
/// banked point survives disk reload and death Continue.
fn check_banked_skill_point_second_night(
    app: &mut App,
    confirmed_ranks: &AttributeRanks,
    confirmed_progress: &CharacterProgress,
    expected_xp: Experience,
    day_after_rest: u32,
) {
    let banked_skill_balance = confirmed_progress.skill_unspent;
    assert!(
        banked_skill_balance > 0,
        "the rest must bank a skill point for the skill-only second night"
    );
    open_allocation_at_bed(
        app,
        TENT_BED_APPROACH,
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    {
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("skill-only allocation draft");
        assert_eq!(draft.available_points(), 0);
        assert_eq!(draft.available_skill_points(), banked_skill_balance);
    }
    click_allocation_control(app, AllocationControl::Action(AllocationAction::SpendLater));
    wait_for_playing(app);
    assert_live_progression(
        app,
        confirmed_ranks,
        confirmed_progress,
        expected_xp,
        day_after_rest + 1,
    );
    assert_eq!(app.world().resource::<LevelGains>().0.len(), 1);
    assert_skill_balance(app, confirmed_progress.level, banked_skill_balance);

    reload_latest_save_from_disk(app);
    assert_live_progression(
        app,
        confirmed_ranks,
        confirmed_progress,
        expected_xp,
        day_after_rest + 1,
    );
    assert_eq!(app.world().resource::<LevelGains>().0.len(), 1);
    assert_skill_balance(app, confirmed_progress.level, banked_skill_balance);

    die_and_continue(app);
    assert_live_progression(
        app,
        confirmed_ranks,
        confirmed_progress,
        expected_xp,
        day_after_rest + 1,
    );
    assert_eq!(app.world().resource::<LevelGains>().0.len(), 1);
    assert_skill_balance(app, confirmed_progress.level, banked_skill_balance);
}

/// A selection with an unresolved journal key leaves the run on the
/// checkpoint it had, which death then restores without paying XP again.
#[test]
fn a_rejected_selection_leaves_death_restoring_the_previous_checkpoint() {
    let mut app = playing_game();
    let dir = TempSaveDir::of(&app);
    record_and_drain_fact(&mut app, "talked_to_nemi");
    record_and_drain_quests(&mut app, &[QuestAction::RecoveredCore]);
    record_and_drain_fact(&mut app, "returned_beacon_core");
    save_at_checkpoint_bed(&mut app);
    let saved = |app: &App| {
        let world = app.world();
        let progress = world.actor_data::<CharacterProgress>();
        (
            world.actor_data::<Experience>().0,
            progress.level,
            world.resource::<QuestJournal>().tracked_quests().to_vec(),
        )
    };
    let at_checkpoint = saved(&app);
    assert!(at_checkpoint.0 > 0, "the checkpoint holds a quest reward");

    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let good = slot.entries[0].path.clone();
    let bad = dir.0.join("unresolved.save");
    write_edited_save(&good, &bad, |save| {
        record_unknown_fact(save, "retired_fact");
    });
    slot.refresh();
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == bad)
        .expect("the edited save is listed");
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    let before = run.checkpoint().map(std::ptr::from_ref);
    assert!(!slot.load_into(
        index,
        &mut run,
        crate::content::SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: plutonian_game::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: test_placements(),
            powers: test_powers(),
            recipes: test_recipes(),
            skills: test_skills(),
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    assert_eq!(run.checkpoint().map(std::ptr::from_ref), before);
    *app.world_mut().resource_mut::<RunSave>() = run;

    record_and_drain_quests(&mut app, &[QuestAction::InspectedSealedHatch]);
    die_and_continue(&mut app);
    assert_eq!(saved(&app), at_checkpoint);
}

#[test]
fn leveling_rest_awards_once_handles_failed_save_and_banks_unspent_skill_points() {
    let mut app = playing_game();
    let _temp_dir = TempSaveDir::of(&app);
    // Establish a Day 1 checkpoint before the rest quest becomes active.
    sleep_through_menu(
        &mut app,
        TENT_BED_APPROACH,
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let prior_day = app.world().resource::<RespawnClock>().day();
    record_and_drain_fact(&mut app, "talked_to_nemi");
    record_and_drain_quests(&mut app, &[QuestAction::RecoveredCore]);
    record_and_drain_fact(&mut app, "returned_beacon_core");
    step_until(&mut app, 400, |world| {
        world
            .query_filtered::<Entity, With<LevelBanner>>()
            .iter(world)
            .next()
            .is_none()
    });
    app.update();

    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let staged_level = Level::new(2).expect("valid test level");
    let required = Experience::required(staged_level).expect("level two has a threshold");
    let staged_progress = CharacterProgress {
        level: staged_level,
        unspent: 0,
        skill_unspent: 1,
        granted_skill_points: 0,
    };
    let staged_xp = Experience(required - reward / 2);
    app.world_mut()
        .set_player_data((PlayerName("Test Player".into()), staged_progress, staged_xp));
    let baseline_ranks = app.world().actor_data::<AttributeRanks>().clone();
    let mut expected_xp = staged_xp;
    let mut expected_progress = staged_progress;
    expected_xp.gain(reward, &mut expected_progress);
    assert!(
        expected_progress.unspent > staged_progress.unspent
            && expected_progress.level > staged_progress.level,
        "rest-earned level must grant points to allocate"
    );

    record_level_gains(&mut app);
    *app.world_mut().resource_mut::<ExperienceNotice>() = ExperienceNotice::default();

    // Dismissal via Escape returns to bed choices without spending, celebrating, or resting.
    open_allocation_at_bed(
        &mut app,
        TENT_BED_APPROACH,
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("rest allocation draft")
            .available_points(),
        expected_progress.unspent
    );
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("rest allocation draft")
            .available_skill_points(),
        expected_progress.skill_unspent,
        "points earned by resting must be available the same night"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    assert!(!app.world().resource::<SleepAllocation>().is_open());
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        &staged_progress
    );
    assert_eq!(
        app.world().actor_data::<SkillRanks>(),
        &SkillRanks::default(),
        "Cancel must change neither balance"
    );
    assert_eq!(*app.world().actor_data::<Experience>(), staged_xp);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert!(app.world().resource::<LevelGains>().0.is_empty());

    assert_failed_save_preserves_prior_checkpoint(
        &mut app,
        &baseline_ranks,
        staged_progress,
        staged_xp,
        prior_day,
    );

    let (confirmed_ranks, confirmed_progress, day_after_rest) = retry_rest_spending_all_points(
        &mut app,
        &baseline_ranks,
        expected_xp,
        expected_progress,
        staged_progress,
        reward,
        prior_day,
    );

    check_banked_skill_point_second_night(
        &mut app,
        &confirmed_ranks,
        &confirmed_progress,
        expected_xp,
        day_after_rest,
    );
}

fn verify_golden_fixtures_keep_all_points_unspent() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for name in GOLDEN_FIXTURES {
        let path = manifest_dir
            .join("golden-saves")
            .join(name)
            .join(format!("{name}.json"));
        let raw = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let json: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()));
        let progress = &json["progression"]["progress"];
        let raw_level = progress["level"]
            .as_u64()
            .unwrap_or_else(|| panic!("{name}: missing level"));
        let level = Level::new(
            u32::try_from(raw_level)
                .unwrap_or_else(|_| panic!("{name}: invalid level {raw_level}")),
        )
        .unwrap_or_else(|| panic!("{name}: invalid level {raw_level}"));
        let unspent = progress["unspent"]
            .as_u64()
            .unwrap_or_else(|| panic!("{name}: missing unspent"));
        assert!(unspent > 0, "{name} must keep meaningful unspent points");
        // Derive the expected balance from production progression rather
        // than restating the points-per-level tuning value here.
        let mut fresh_progress = CharacterProgress::default();
        fresh_progress.advance_to(level);
        assert_eq!(
            unspent,
            u64::from(fresh_progress.unspent),
            "{name} must keep every level-up attribute point unspent"
        );
        let skill_unspent = progress["skill_unspent"]
            .as_u64()
            .unwrap_or_else(|| panic!("{name}: missing skill_unspent"));
        assert_eq!(
            skill_unspent,
            u64::from(fresh_progress.skill_unspent),
            "{name} must keep every earned skill point banked in the stored pool"
        );
        assert_eq!(
            progress["granted_skill_points"].as_u64(),
            Some(0),
            "{name} must record no granted skill points"
        );
    }
}

fn boot_from_golden_fixture(name: &str, tutorials_enabled: bool) -> (App, TempSaveDir) {
    let mut app = game();
    let temp_dir = TempSaveDir::of(&app);
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<TutorialTips>()
        .set_enabled(tutorials_enabled);
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("golden-saves")
        .join(name)
        .join(format!("{name}.json"));
    let save_path = temp_dir.0.join(format!("{name}.save"));
    crate::save::create_from_json(&fixture, &save_path)
        .unwrap_or_else(|error| panic!("could not stage {name}: {error}"));
    let mut slot = SaveSlot::open(Some(temp_dir.0.clone()));
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(
        slot.load_into(
            0,
            &mut run,
            crate::content::SaveCatalogs {
                areas: &crate::content::test_areas(),
                items: test_items(),
                shops: plutonian_game::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: test_placements(),
                powers: test_powers(),
                recipes: test_recipes(),
                skills: test_skills(),
                quests: crate::content::test_quests(),
                facts: crate::content::test_facts(),
            },
        ),
        "{name} fixture must load through SaveSlot"
    );
    *app.world_mut().resource_mut::<RunSave>() = run;
    app.world_mut().insert_resource(slot);
    load_session(&mut app);
    step_until(&mut app, 1_000, |world| {
        world.actor_data::<Player>().grounded
    });
    app.update();
    (app, temp_dir)
}

fn assert_all_points_banked(app: &App, baseline_ranks: &AttributeRanks) {
    let world = app.world();
    assert_eq!(world.actor_data::<AttributeRanks>(), baseline_ranks);
    let _ = earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    );
}

fn sleep_later_at_tent(
    app: &mut App,
    choice: SleepMenuChoice,
    expected_available: u32,
    edit_draft: bool,
) -> u32 {
    let day_before = open_allocation_at_bed(app, TENT_BED_APPROACH, "tent cot", choice);
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("spend-later draft")
            .available_points(),
        expected_available
    );
    if edit_draft {
        click_allocation_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Vitality),
        );
        click_allocation_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Endurance),
        );
        assert!(
            app.world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("draft after edits")
                .has_changes()
        );
    }
    click_allocation_control(app, AllocationControl::Action(AllocationAction::SpendLater));
    wait_for_playing(app);
    day_before + 1
}

#[test]
fn no_spending_challenge_run_accumulates_points_across_levels_and_checkpoints() {
    verify_golden_fixtures_keep_all_points_unspent();
    for tutorials_enabled in [true, false] {
        let (mut app, _temp_dir) =
            boot_from_golden_fixture("before-broodmother", tutorials_enabled);
        let baseline_ranks = app.world().actor_data::<AttributeRanks>().clone();
        let initial_progress = *app.world().actor_data::<CharacterProgress>();
        assert!(initial_progress.level > Level::FIRST && initial_progress.unspent > 0);
        assert_all_points_banked(&app, &baseline_ranks);

        // Character tab rest reminder stays visible even when tutorials are off.
        tap_key(&mut app, KeyCode::KeyH, "h");
        let texts = character_pane_texts(&mut app);
        assert!(
            texts.iter().any(|text| {
                text.contains("bed") && text.contains(&initial_progress.unspent.to_string())
            }),
            "tutorials={tutorials_enabled}: Character tab must remind about banked points: {texts:?}"
        );
        tap_key(&mut app, KeyCode::Escape, "");

        // Checkpoint 1: cross another level, edit the draft, then discard via Spend Later.
        record_and_drain_fact(&mut app, "talked_to_nemi");
        record_and_drain_quests(&mut app, &[QuestAction::RecoveredCore]);
        record_and_drain_fact(&mut app, "returned_beacon_core");
        record_and_drain_quests(
            &mut app,
            &[
                QuestAction::EnteredRelay,
                QuestAction::OpenedArchiveGate,
                QuestAction::ReadSurveyLog,
            ],
        );
        let mid_progress = *app.world().actor_data::<CharacterProgress>();
        assert!(mid_progress.level > initial_progress.level);
        assert_all_points_banked(&app, &baseline_ranks);
        if !tutorials_enabled {
            assert!(
                app.world()
                    .resource::<TutorialTips>()
                    .visible_tip()
                    .is_none()
            );
        }
        sleep_later_at_tent(
            &mut app,
            SleepMenuChoice::SleepAndSave,
            mid_progress.unspent,
            true,
        );
        assert_eq!(
            app.world().resource::<SaveNotice>().text,
            Some("Game saved.")
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(REST_BEFORE_THE_RELAY)
        );
        assert_all_points_banked(&app, &baseline_ranks);

        // Checkpoint 2: advance across more levels and bank everything again.
        record_and_drain_quests(
            &mut app,
            &[
                QuestAction::DefeatedBroodmother,
                QuestAction::ReturnedThroughRelayHatch,
            ],
        );
        record_and_drain_fact(&mut app, "reported_archive_hushcap");
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            let placements = journal
                .defeat_requirement(
                    crate::quest::CONTAIN_THE_HUSHCAPS,
                    crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
                )
                .expect("cavern defeat requirement")
                .placements;
            for id in placements {
                journal.record_defeat(id);
            }
        }
        step_until(&mut app, 100, |world| {
            world.resource::<QuestJournal>().pending_completion_xp() == 0
        });
        record_and_drain_fact(&mut app, "reported_cavern_hushcaps");
        let late_progress = *app.world().actor_data::<CharacterProgress>();
        assert!(
            late_progress.level > mid_progress.level
                && late_progress.unspent > mid_progress.unspent,
            "expected further levels worth of banked points before second checkpoint: {mid_progress:?} -> {late_progress:?}"
        );
        assert_all_points_banked(&app, &baseline_ranks);
        let checkpoint_day = sleep_later_at_tent(
            &mut app,
            SleepMenuChoice::SleepAndSave,
            late_progress.unspent,
            false,
        );
        assert_eq!(app.world().resource::<RespawnClock>().day(), checkpoint_day);
        assert_all_points_banked(&app, &baseline_ranks);

        // Reload from disk, take an ordinary Sleep with Spend Later, and roll back via Continue.
        reload_latest_save_from_disk(&mut app);
        assert_eq!(
            app.world().actor_data::<CharacterProgress>(),
            &late_progress
        );
        assert_all_points_banked(&app, &baseline_ranks);
        let plain_day = sleep_later_at_tent(
            &mut app,
            SleepMenuChoice::Sleep,
            late_progress.unspent,
            false,
        );
        assert_eq!(app.world().resource::<RespawnClock>().day(), plain_day);
        assert_all_points_banked(&app, &baseline_ranks);

        die_and_continue(&mut app);
        assert_eq!(app.world().resource::<RespawnClock>().day(), checkpoint_day);
        assert_eq!(
            app.world().actor_data::<CharacterProgress>(),
            &late_progress
        );
        assert_all_points_banked(&app, &baseline_ranks);
        if !tutorials_enabled {
            assert!(
                app.world()
                    .resource::<TutorialTips>()
                    .visible_tip()
                    .is_none()
            );
        }
    }
}

fn read_map_calendar(app: &mut App) -> (String, Vec<Weekday>) {
    app.world_mut()
        .resource_mut::<PlayerMenu>()
        .show(MenuTab::Map);
    app.update();
    app.update();
    let world = app.world_mut();
    let label = world
        .query_filtered::<&Text, With<DateText>>()
        .single(world)
        .expect("one Map tab date label")
        .0
        .clone();
    let highlighted = world
        .query::<(&WeekdayChip, &BackgroundColor, &BorderColor)>()
        .iter(world)
        .filter(|(_, bg, border)| {
            bg.0 == SELECTED && **border == BorderColor::all(MENU_SELECTED_BORDER)
        })
        .map(|(chip, _, _)| chip.0)
        .collect();
    world
        .resource_mut::<PlayerMenu>()
        .shortcuts(true, false, false, false, false, false, false, false);
    app.update();
    (label, highlighted)
}

#[test]
fn map_tab_tracks_six_day_week_across_sleep_reload_and_death_rollback() {
    let mut app = playing_game();
    track_wake_dates(&mut app);
    let _dir = TempSaveDir::of(&app);
    assert_eq!(
        read_map_calendar(&mut app),
        ("Pluna · Day 1".into(), vec![Weekday::Pluna])
    );

    // Save an early checkpoint on Day 2 (Chara), then advance through plain sleeps.
    let bed = STARTING_TENT_BED.as_str();
    let before_cancel = open_sleep_menu(&mut app, TENT_BED_APPROACH, bed);
    tap_key(&mut app, KeyCode::Escape, "");
    wait_for_playing(&mut app);
    assert_eq!(app.world().resource::<RespawnClock>().day(), before_cancel);
    assert_wake_dates(&mut app, &[]);
    sleep_through_menu(
        &mut app,
        TENT_BED_APPROACH,
        bed,
        SleepMenuChoice::SleepAndSave,
    );
    assert_wake_dates(&mut app, &["Chara · Day 2"]);
    assert_eq!(
        read_map_calendar(&mut app),
        ("Chara · Day 2".into(), vec![Weekday::Chara])
    );

    for expected in [
        ("Stygia · Day 3", Weekday::Stygia),
        ("Kerros · Day 4", Weekday::Kerros),
        ("Nix · Day 5", Weekday::Nix),
        ("Hydra · Day 6", Weekday::Hydra),
        ("Pluna · Day 7", Weekday::Pluna),
        ("Chara · Day 8", Weekday::Chara),
        ("Stygia · Day 9", Weekday::Stygia),
        ("Kerros · Day 10", Weekday::Kerros),
    ] {
        sleep_through_menu(&mut app, TENT_BED_APPROACH, bed, SleepMenuChoice::Sleep);
        assert_wake_dates(&mut app, &[expected.0]);
        assert_eq!(
            read_map_calendar(&mut app),
            (expected.0.into(), vec![expected.1])
        );
    }

    // Loading the saved checkpoint restores its date and highlight.
    reload_latest_save_from_disk(&mut app);
    assert_wake_dates(&mut app, &[]);
    assert_eq!(
        read_map_calendar(&mut app),
        ("Chara · Day 2".into(), vec![Weekday::Chara])
    );

    // Sleeping without saving updates the map, and Continue after death rolls back.
    sleep_through_menu(&mut app, TENT_BED_APPROACH, bed, SleepMenuChoice::Sleep);
    assert_wake_dates(&mut app, &["Stygia · Day 3"]);
    assert_eq!(
        read_map_calendar(&mut app),
        ("Stygia · Day 3".into(), vec![Weekday::Stygia])
    );

    die_and_continue(&mut app);
    assert_wake_dates(&mut app, &[]);
    assert_eq!(
        read_map_calendar(&mut app),
        ("Chara · Day 2".into(), vec![Weekday::Chara])
    );
}

#[derive(Resource, Default)]
struct RecordedTransitions(Vec<crate::quest::QuestTransition>);

fn record_transitions(
    mut reader: MessageReader<crate::quest::QuestTransition>,
    mut recorded: ResMut<RecordedTransitions>,
) {
    recorded.0.extend(reader.read().cloned());
}

fn quest_title(app: &App, id: crate::quest::QuestId) -> String {
    app.world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == id)
        .map(|(quest, _)| quest.title.clone())
        .expect("quest exists in journal")
}

fn open_nemi_and_select(app: &mut App, topic: &str) {
    use crate::{
        camera::Orbit,
        content::NpcId,
        dialogue::{Dialogue, Speaker},
        interaction::{InteractionTarget, Nearby},
        player::PLAYER_GROUND_OFFSET,
    };
    let (nemi, pose) = {
        let world = app.world_mut();
        world
            .query::<(Entity, &Speaker, &Transform)>()
            .iter(world)
            .find(|(_, speaker, _)| speaker.profile == NpcId::Nemi)
            .map(|(entity, _, transform)| (entity, *transform))
            .expect("Nemi speaker is present")
    };
    let front = pose.translation + Vec3::new(2.0, PLAYER_GROUND_OFFSET, -0.5);
    place_player(app, front);
    app.world_mut().resource_mut::<Orbit>().yaw =
        (front.x - pose.translation.x).atan2(front.z - pose.translation.z);
    for _ in 0..5 {
        app.update();
    }
    if !app.world().resource::<Dialogue>().is_open() {
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((nemi, InteractionTarget::Talk))
        );
        tap_key(app, KeyCode::KeyE, "e");
        app.update();
    }
    let mut selected = false;
    for _ in 0..24 {
        if app.world().resource::<Dialogue>().selected_topic() == Some(topic) {
            tap_key(app, KeyCode::Enter, "");
            app.update();
            selected = true;
            break;
        }
        tap_key(app, KeyCode::ArrowDown, "");
        app.update();
    }
    assert!(selected, "expected Nemi topic {topic:?}");
}

fn wait_for_quest_banners_clear(app: &mut App) {
    use crate::ui::quest_banner::{QuestBanner, QuestBannerQueue};
    step_until(app, 600, |world| {
        world
            .query_filtered::<Entity, With<LevelBanner>>()
            .iter(world)
            .next()
            .is_none()
            && world
                .query_filtered::<Entity, With<QuestBanner>>()
                .iter(world)
                .next()
                .is_none()
            && world.resource::<QuestBannerQueue>().is_empty()
    });
}

fn assert_and_clear_transitions(
    app: &mut App,
    expected: &[(crate::quest::QuestId, crate::quest::QuestTransitionKind)],
) {
    let expected: Vec<_> = expected
        .iter()
        .map(|&(quest_id, kind)| crate::quest::QuestTransition {
            quest_id,
            title: quest_title(app, quest_id),
            kind,
        })
        .collect();
    assert_eq!(app.world().resource::<RecordedTransitions>().0, expected);
    app.world_mut()
        .resource_mut::<RecordedTransitions>()
        .0
        .clear();
}

#[test]
fn quest_transition_banners_fire_once_across_dialogue_world_failure_and_save_reload() {
    use crate::{
        guard::OUTPOST_GROUP,
        hostility::Hostility,
        quest::{
            FIND_YOUR_FOOTING, LAST_LIGHT, OLD_RELAY, QuestTransitionKind, QuestTransitionSystems,
            WORM_NEST,
        },
        ui::quest_banner::{
            BANNER_BELOW_LEVEL_TOP_PERCENT, QuestBanner, QuestBannerOverlay, QuestBannerQueue,
        },
    };

    let mut app = playing_game();
    let _temp_dir = TempSaveDir::of(&app);
    app.init_resource::<RecordedTransitions>().add_systems(
        Update,
        record_transitions
            .after(QuestTransitionSystems)
            .run_if(in_state(GameState::Playing)),
    );
    for _ in 0..3 {
        app.update();
    }
    assert!(
        app.world().resource::<RecordedTransitions>().0.is_empty(),
        "SessionStart quests must not emit banners on a new game"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<QuestBanner>>()
            .iter(app.world())
            .count(),
        0
    );

    // 1. Dialogue-triggered start (Nemi's out_of_practice starts Find Your Footing).
    open_nemi_and_select(&mut app, "out_of_practice");
    assert_and_clear_transitions(
        &mut app,
        &[(FIND_YOUR_FOOTING, QuestTransitionKind::Started)],
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<QuestBanner>>()
            .iter(app.world())
            .count(),
        1,
        "dialogue-triggered start must display a QuestBanner over the conversation"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();

    // 2. Non-dialogue start via discovering a location.
    app.world_mut()
        .actor_data_mut::<DiscoveredLocations>()
        .0
        .insert(ContentId::new("worm_nest"));
    app.update();
    assert_and_clear_transitions(&mut app, &[(WORM_NEST, QuestTransitionKind::Started)]);

    // 3. Completion with chained starts and simultaneous LevelBanner shifts QuestBanner downward.
    wait_for_quest_banners_clear(&mut app);
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
    app.update();
    assert_and_clear_transitions(
        &mut app,
        &[
            (LAST_LIGHT, QuestTransitionKind::Completed),
            (OLD_RELAY, QuestTransitionKind::Started),
            (REST_BEFORE_THE_RELAY, QuestTransitionKind::Started),
        ],
    );
    assert!(
        app.world_mut()
            .query_filtered::<Entity, With<LevelBanner>>()
            .iter(app.world())
            .next()
            .is_some(),
        "completing The Last Light at level 1 should open a LevelBanner"
    );
    let overlay_top = app
        .world_mut()
        .query_filtered::<&Node, With<QuestBannerOverlay>>()
        .single(app.world())
        .expect("one QuestBannerOverlay should be showing")
        .top;
    assert_eq!(
        overlay_top,
        percent(BANNER_BELOW_LEVEL_TOP_PERCENT),
        "QuestBannerOverlay must shift below LevelBanner"
    );

    // 4. Completing Rest Before the Relay via sleep emits Completed upon waking to Playing.
    wait_for_quest_banners_clear(&mut app);
    sleep_through_menu(
        &mut app,
        TENT_BED_APPROACH,
        STARTING_TENT_BED.as_str(),
        SleepMenuChoice::SleepAndSave,
    );
    wait_for_playing(&mut app);
    app.update();
    assert_and_clear_transitions(
        &mut app,
        &[(REST_BEFORE_THE_RELAY, QuestTransitionKind::Completed)],
    );
    let checkpoint_xp = *app.world().actor_data::<Experience>();

    // 5. Non-dialogue failure via guard hostility.
    app.world_mut()
        .resource_mut::<Hostility>()
        .raise(OUTPOST_GROUP);
    app.update();
    assert_and_clear_transitions(
        &mut app,
        &[(FIND_YOUR_FOOTING, QuestTransitionKind::Failed)],
    );

    // 6. Reloading the saved checkpoint emits no transitions and leaves no banner queued.
    reload_latest_save_from_disk(&mut app);
    for _ in 0..5 {
        app.update();
    }
    assert!(
        app.world().resource::<RecordedTransitions>().0.is_empty(),
        "reloading a checkpoint must not re-fire quest transitions"
    );
    assert_eq!(
        *app.world().actor_data::<Experience>(),
        checkpoint_xp,
        "reloading a checkpoint must not repay quest rewards"
    );
    assert!(app.world().resource::<QuestBannerQueue>().is_empty());
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<QuestBanner>>()
            .iter(app.world())
            .count(),
        0
    );
}
