use crate::{
    GameState,
    attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks},
    combat::{Health, Uumma},
    content::{ContentId, Skills},
    dialogue::Dialogue,
    food::{Meal, MealEffects, PoolBonus},
    headless::playing_game,
    headless_harness::{open_sleep_menu, tap_key},
    level::Level,
    player::{CharacterProgress, PlayerWorldExt, Stamina},
    quest::QuestJournal,
    save::{RespawnClock, RunSave, SaveSlot},
    skills::SkillRanks,
    ui::{
        sleep_allocation::{
            AllocationAction, AllocationControl, AllocationTab, SleepAllocation, SleepChoice,
            test_support::{
                click_control, provide_orbit_layout, select_skill_pointer, skill_min_attr,
            },
        },
        tutorial::TutorialTips,
    },
};
use bevy::prelude::*;

#[test]
fn screen_works_with_tutorials_disabled_and_never_mutates_live_state_files_or_day() {
    let mut app = playing_game();

    // Disable tutorial popups and seed banked points + an active meal on the live player.
    app.world_mut()
        .resource_mut::<TutorialTips>()
        .set_enabled(false);
    let starting_ranks = AttributeRanks::default().with_rank(AttributeId::Vitality, 13);
    let starting_skills = SkillRanks::default();
    let live_progress = CharacterProgress {
        level: Level::new(4).expect("valid test level"),
        unspent: 6,
        skill_unspent: 2,
        granted_skill_points: 0,
    };
    let active_meal = Meal::eaten(MealEffects {
        health: Some(PoolBonus::Fortify(20)),
        stamina: Some(PoolBonus::Fortify(15)),
        uumma: None,
    });
    {
        let world = app.world_mut();
        let player = world.player_entity();
        *world.get_mut::<AttributeRanks>(player).expect("ranks") = starting_ranks.clone();
        *world.get_mut::<SkillRanks>(player).expect("skills") = starting_skills.clone();
        *world
            .get_mut::<CharacterProgress>(player)
            .expect("progress") = live_progress;
        *world.get_mut::<Meal>(player).expect("meal") = active_meal;
    }
    app.update();

    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save dir")
        .to_path_buf();
    let snapshot_files = || {
        let mut entries: Vec<_> = std::fs::read_dir(&save_dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| {
                let meta = entry.metadata().ok();
                (
                    entry.file_name(),
                    meta.as_ref().map(std::fs::Metadata::len),
                    meta.and_then(|m| m.modified().ok()),
                )
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    };
    let snapshot_live = |world: &World| {
        let player = world.player_entity();
        (
            world.get::<AttributeRanks>(player).expect("ranks").clone(),
            world.get::<SkillRanks>(player).expect("skills").clone(),
            *world.get::<CharacterProgress>(player).expect("progress"),
            *world.get::<Meal>(player).expect("meal"),
            world.get::<Health>(player).expect("health").maximum(),
            world.get::<Stamina>(player).expect("stamina").tuning(),
            world.get::<Uumma>(player).expect("uumma").tuning(),
            world.resource::<QuestJournal>().revision(),
            world.get_resource::<Dialogue>().map(Dialogue::revision),
            world.resource::<RespawnClock>().day(),
            world.resource::<RunSave>().checkpoint().is_some(),
            snapshot_files(),
        )
    };
    let before = snapshot_live(app.world());

    // Open the real tent bed menu, then stage the allocation screen while tutorials are off.
    let tent_approach = Vec3::new(9.45, 0.08, -3.55);
    open_sleep_menu(&mut app, tent_approach, "tent cot");
    let draft = AttributeAllocationDraft::new(starting_ranks.clone(), live_progress.unspent + 3)
        .expect("valid draft");
    app.world_mut()
        .resource_mut::<SleepAllocation>()
        .open(SleepChoice::SleepAndSave, draft);
    app.update();
    assert!(
        app.world().resource::<SleepAllocation>().is_open(),
        "allocation screen must open when tutorial popups are disabled"
    );

    // Edit, undo, reset, and cancel while verifying live progression, saves, and time stay untouched.
    tap_key(&mut app, KeyCode::ArrowDown, "");
    tap_key(&mut app, KeyCode::ArrowRight, "");
    tap_key(&mut app, KeyCode::ArrowRight, "");
    tap_key(&mut app, KeyCode::ArrowLeft, "");
    assert_eq!(snapshot_live(app.world()), before);

    // Navigate from Vitality to Reset All (ArrowUp -> SpendLater, ArrowRight -> Reset All, Enter).
    tap_key(&mut app, KeyCode::ArrowUp, "");
    tap_key(&mut app, KeyCode::ArrowRight, "");
    tap_key(&mut app, KeyCode::Enter, "");
    let after_reset = app
        .world()
        .resource::<SleepAllocation>()
        .draft()
        .expect("Reset keeps the allocation screen open");
    assert_eq!(after_reset.proposed_ranks(), starting_ranks);
    assert_eq!(after_reset.remaining_points(), live_progress.unspent + 3);
    assert_eq!(snapshot_live(app.world()), before);

    // Make one more edit, then cancel via Escape and confirm live state stayed untouched.
    tap_key(&mut app, KeyCode::ArrowDown, "");
    tap_key(&mut app, KeyCode::ArrowRight, "");
    tap_key(&mut app, KeyCode::Escape, "");
    assert!(!app.world().resource::<SleepAllocation>().is_open());
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    assert_eq!(snapshot_live(app.world()), before);

    exercise_joint_live_isolation_phase(
        &mut app,
        starting_ranks,
        starting_skills,
        live_progress.unspent,
        &snapshot_live,
    );
}

fn exercise_joint_live_isolation_phase<T: std::fmt::Debug + PartialEq>(
    app: &mut App,
    starting_ranks: AttributeRanks,
    starting_skills: SkillRanks,
    unspent: u32,
    snapshot_live: &impl Fn(&World) -> T,
) {
    // Joint Attributes + Skills phase: edits, blocked undos, Reset All, and Cancel never mutate
    // live attributes, skills, journal, dialogue, clock, checkpoint, or save files.
    let catalog = app.world().resource::<Skills>().clone();
    let concentration = ContentId::new("concentration");
    let still_focus = ContentId::new("still_focus");
    let battlemage = ContentId::new("battlemage");
    let str_req = skill_min_attr(&catalog, "battlemage", AttributeId::Strength);
    let focus_req = skill_min_attr(&catalog, "battlemage", AttributeId::Focus).max(skill_min_attr(
        &catalog,
        "still_focus",
        AttributeId::Focus,
    ));
    let joint_ranks = starting_ranks
        .with_rank(AttributeId::Strength, str_req - 1)
        .with_rank(AttributeId::Focus, focus_req);
    {
        let world = app.world_mut();
        let player = world.player_entity();
        *world.get_mut::<AttributeRanks>(player).expect("ranks") = joint_ranks.clone();
    }
    app.update();
    let before_joint = snapshot_live(app.world());
    let projected_level = Level::new(8).expect("projected level");
    let skill_pool = crate::skills::earned_skill_points(projected_level)
        .saturating_sub(starting_skills.spent_points());
    let joint_draft = AttributeAllocationDraft::new_with_skills(
        joint_ranks,
        unspent,
        starting_skills,
        projected_level,
        skill_pool,
        0,
        &catalog,
    )
    .expect("valid staged joint draft");
    app.world_mut()
        .resource_mut::<SleepAllocation>()
        .open_with_skills(SleepChoice::SleepAndSave, joint_draft);
    app.update();
    provide_orbit_layout(app);

    click_control(
        app,
        AllocationControl::IncreaseAttribute(AttributeId::Strength),
    );
    click_control(app, AllocationControl::SelectTab(AllocationTab::Skills));
    select_skill_pointer(app, concentration);
    click_control(app, AllocationControl::BuySkill);
    select_skill_pointer(app, still_focus);
    click_control(app, AllocationControl::BuySkill);
    select_skill_pointer(app, battlemage);
    click_control(app, AllocationControl::BuySkill);
    click_control(app, AllocationControl::SelectTab(AllocationTab::Attributes));
    click_control(
        app,
        AllocationControl::DecreaseAttribute(AttributeId::Strength),
    );
    assert_eq!(snapshot_live(app.world()), before_joint);

    click_control(app, AllocationControl::Action(AllocationAction::Reset));
    assert_eq!(snapshot_live(app.world()), before_joint);

    click_control(app, AllocationControl::Action(AllocationAction::Cancel));
    assert!(!app.world().resource::<SleepAllocation>().is_open());
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    assert_eq!(snapshot_live(app.world()), before_joint);
}
