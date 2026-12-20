use super::{encounter, outpost::place_player, playing_game, step_until, tap_key};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    combat::{Dead, Health, Hit},
    content::ContentId,
    dialogue::{Dialogue, DialogueCatalog},
    dungeon::{
        ARCHIVE_LOG, ArchiveGate, DungeonProgress, DungeonTarget, HATCH, HATCH_MARKINGS, ORIGIN,
        SEALED_HATCH,
    },
    experience::{
        Experience, ExperienceNotice, ExperienceReward, LevelGained, test_support::earned,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby, SkillInspect, pointer_click},
    inventory::{Inventory, ItemKind},
    level::Level,
    nemi::dialogue::REPORT_ARCHIVE_HUSHCAP,
    player::{CharacterProgress, Player, PlayerName, PlayerWorldExt},
    quest::{
        CONTAIN_THE_HUSHCAPS, OLD_RELAY, QuestAction, QuestJournal, QuestStatus,
        REST_BEFORE_THE_RELAY,
    },
    save::{EncounterId, RespawnClock, RunSave},
    skills::SkillRanks,
    ui::loot_ui::LootAction,
    ui::sleep_allocation::{AllocationAction, AllocationControl, SleepAllocation, SleepChoice},
    weapon::{GRIP_SIDE, WeaponAttack},
    world::{Area, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};

const ROACH: EncounterId = EncounterId::Added(ContentId::new("relay_roach"));
const HUSHCAP: EncounterId = EncounterId::Added(ContentId::new("relay_archive_hushcap"));

#[test]
fn old_relay_hatch_gate_and_log_follow_quest_progression() {
    let mut app = playing_game();
    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    assert!(matches!(
        app.world().resource::<Nearby>().0,
        Some((_, InteractionTarget::Dungeon(DungeonTarget::Hatch)))
    ));
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    assert_notice(app.world(), SEALED_HATCH);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::InspectedSealedHatch)
    );
    tap_key(&mut app, KeyCode::KeyE, "e");

    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
    super::use_dungeon(&mut app, DungeonTarget::Hatch);
    super::wait_for_transfer(&mut app, Area::OldRelay);
    let relay_landing = app.world().actor_data::<Transform>().translation;
    assert_eq!(app.world().actor_data::<Player>().area, Area::OldRelay);
    assert!((relay_landing.y - (ORIGIN.y + 0.9)).abs() < 0.1);
    assert_eq!(
        gate_passage(&mut app),
        Some(
            app.world_mut()
                .query_filtered::<Entity, With<ArchiveGate>>()
                .single(app.world())
                .expect("one archive gate")
        )
    );

    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
    super::use_dungeon(&mut app, DungeonTarget::Switch);
    assert!(!app.world().resource::<DungeonProgress>().gate_open());
    step_until(&mut app, 100, |world| {
        world.resource::<DungeonProgress>().gate_open()
    });
    app.update();
    assert_eq!(
        gate_passage(&mut app),
        None,
        "the lifted gate must clear the capsule"
    );

    let before = earned_xp(app.world());
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(OLD_RELAY)
        .expect("the relay has a completion reward");
    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    app.update();
    assert_notice(app.world(), ARCHIVE_LOG);
    assert_eq!(earned_xp(app.world()), before + reward);
    assert!(
        app.world()
            .resource::<ExperienceNotice>()
            .text
            .as_deref()
            .is_some_and(|text| text.contains(&format!("+{reward} XP")))
    );
    let hushcap = encounter(app.world_mut(), HUSHCAP);
    assert!(
        app.world().get::<Dead>(hushcap).is_none(),
        "reading the log must not require killing the Hushcap"
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(CONTAIN_THE_HUSHCAPS),
        None
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    app.update();
    assert_eq!(
        earned_xp(app.world()),
        before + reward,
        "rereading does not pay XP twice"
    );
    tap_key(&mut app, KeyCode::KeyE, "e");

    defeat_and_loot_relay_encounters(&mut app, hushcap);
    leave_and_revisit_relay(&mut app);
}

#[test]
fn qualified_player_can_inspect_the_shipped_hatch_markings_before_the_sealed_route() {
    let mut app = playing_game();
    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    let (hatch, site) = {
        let world = app.world_mut();
        world
            .query::<(Entity, &DungeonTarget, &SkillInspect)>()
            .iter(world)
            .find_map(|(entity, target, site)| {
                (*target == DungeonTarget::Hatch).then_some((entity, *site))
            })
            .expect("the shipped hatch carries its skill inspection")
    };
    assert!(matches!(
        app.world().resource::<Nearby>().0,
        Some((_, InteractionTarget::Dungeon(DungeonTarget::Hatch)))
    ));
    app.world_mut()
        .actor_data_mut::<SkillRanks>()
        .set_rank(site.requires.id, site.requires.minimum_rank);
    step_until(&mut app, 60, |world| {
        world.resource::<Nearby>().0 == Some((hatch, InteractionTarget::Inspect))
    });
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_notice(app.world(), HATCH_MARKINGS);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::InspectedSealedHatch),
        "the markings clue must not consume the sealed-hatch route"
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    step_until(&mut app, 60, |world| {
        world.resource::<Nearby>().0
            == Some((hatch, InteractionTarget::Dungeon(DungeonTarget::Hatch)))
            && world.get::<SkillInspect>(hatch).is_none()
    });
}

#[test]
fn plain_sleep_through_the_tent_menu_completes_rest_before_the_relay_without_spending_points() {
    let mut app = playing_game();
    let approach = Vec3::new(9.45, 0.08, -3.55);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
    }
    step_until(&mut app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let baseline_xp = earned_xp(app.world());
    let baseline_unspent = app.world().actor_data::<CharacterProgress>().unspent;
    let baseline_ranks = app.world().actor_data::<AttributeRanks>().clone();
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
        assert!(
            journal.expects(QuestAction::EnteredRelay),
            "the powered hatch stays usable at once, before any rest"
        );
    }
    // Complete the quest untracked and with every earned point banked:
    // tracking and spending are preferences, never gates on resting.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .untrack_quest(REST_BEFORE_THE_RELAY);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_tracked(REST_BEFORE_THE_RELAY)
    );

    // Cancelling the sleep menu changes nothing at all.
    let day_before = crate::headless_harness::open_sleep_menu(&mut app, approach, "tent cot");
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
    });
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active),
        "cancelling the sleep menu must not complete the rest quest"
    );
    assert_eq!(earned_xp(app.world()), baseline_xp);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day_before);
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());

    // Plain Sleep through the real menu completes the quest live,
    // awards its XP once, and writes no checkpoint.
    crate::headless_harness::sleep_through_menu(
        &mut app,
        approach,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::Sleep,
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(earned_xp(app.world()), baseline_xp + reward);
    assert!(
        app.world().actor_data::<CharacterProgress>().unspent >= baseline_unspent,
        "resting must not spend banked points; a level earned by resting may add more"
    );
    assert_eq!(
        app.world().actor_data::<AttributeRanks>(),
        &baseline_ranks,
        "resting must not change attribute ranks"
    );
    assert!(
        app.world().resource::<RunSave>().checkpoint().is_none(),
        "plain Sleep writes no checkpoint"
    );

    // A repeated sleep grants no additional reward.
    crate::headless_harness::sleep_through_menu(
        &mut app,
        approach,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::Sleep,
    );
    assert_eq!(earned_xp(app.world()), baseline_xp + reward);
}

const TENT_BED_APPROACH: Vec3 = Vec3::new(9.45, 0.08, -3.55);

fn click_allocation_control(app: &mut App, control: AllocationControl) {
    let entity = {
        let world = app.world_mut();
        let mut controls = world.query::<(Entity, &AllocationControl)>();
        controls
            .iter(world)
            .find_map(|(entity, &found)| (found == control).then_some(entity))
            .unwrap_or_else(|| panic!("missing allocation control {control:?}"))
    };
    app.world_mut().trigger(pointer_click(entity));
    app.update();
}

/// Open the tent bed menu, choose Sleep (when `plain_sleep`) or the
/// preselected Sleep and Save, and wait for the allocation screen the
/// projected balance offers. Returns the respawn day before sleeping.
fn open_allocation_at_tent(app: &mut App, plain_sleep: bool) -> u32 {
    let day_before = crate::headless_harness::open_sleep_menu(app, TENT_BED_APPROACH, "tent cot");
    if plain_sleep {
        tap_key(app, KeyCode::ArrowUp, "");
    }
    tap_key(app, KeyCode::Enter, "");
    step_until(app, 50, |world| {
        world.resource::<SleepAllocation>().is_open()
    });
    app.update();
    day_before
}

#[derive(Resource, Default)]
struct LevelGains(Vec<LevelGained>);

struct StagedRestingAllocation {
    baseline_ranks: AttributeRanks,
    staged_progress: CharacterProgress,
    staged_xp: Experience,
    expected_xp: Experience,
    expected_progress: CharacterProgress,
    reward: u64,
}

fn stage_resting_allocation(app: &mut App) -> StagedRestingAllocation {
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
    }
    step_until(app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    // Several banked levels, with this rest crossing one more threshold.
    let staged_level = Level::new(3).expect("valid test level");
    let required = Experience::required(staged_level).expect("level three has a threshold");
    let staged_progress = CharacterProgress {
        level: staged_level,
        unspent: 6,
    };
    let staged_xp = Experience(required - reward / 2);
    app.world_mut()
        .set_player_data((PlayerName("Test Player".into()), staged_progress, staged_xp));
    let baseline_ranks = app.world().actor_data::<AttributeRanks>().clone();
    let mut expected_xp = staged_xp;
    let mut expected_progress = staged_progress;
    expected_xp.gain(reward, &mut expected_progress);
    assert!(expected_progress.unspent > staged_progress.unspent);
    StagedRestingAllocation {
        baseline_ranks,
        staged_progress,
        staged_xp,
        expected_xp,
        expected_progress,
        reward,
    }
}

fn assert_allocation_cancel_preserves_night(
    app: &mut App,
    baseline_ranks: &AttributeRanks,
    staged_progress: &CharacterProgress,
    staged_xp: Experience,
    projected_unspent: u32,
) -> u32 {
    // Cancelling the allocation returns to the bed choices untouched.
    let day_before = open_allocation_at_tent(app, false);
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("allocation draft")
            .available_points(),
        projected_unspent,
        "the draft budget includes the level earned by resting"
    );
    tap_key(app, KeyCode::Escape, "");
    assert_eq!(
        *app.world().resource::<State<crate::GameState>>().get(),
        crate::GameState::SleepMenu,
        "cancelling allocation must return to the bed choices"
    );
    assert!(!app.world().resource::<SleepAllocation>().is_open());
    assert_eq!(app.world().actor_data::<AttributeRanks>(), baseline_ranks);
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        staged_progress
    );
    assert_eq!(*app.world().actor_data::<Experience>(), staged_xp);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day_before);
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    day_before
}

fn confirm_partial_bed_allocation(
    app: &mut App,
    baseline_ranks: &AttributeRanks,
    expected_xp: Experience,
    expected_progress: CharacterProgress,
    projected_unspent: u32,
    day_before: u32,
) -> (AttributeRanks, CharacterProgress) {
    // Confirm a partial allocation through Sleep and Save: the checkpoint
    // and the live morning agree, with the remainder banked.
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
    let saved_ranks = baseline_ranks
        .clone()
        .with_rank(
            AttributeId::Vitality,
            baseline_ranks.rank(AttributeId::Vitality) + 1,
        )
        .with_rank(
            AttributeId::Focus,
            baseline_ranks.rank(AttributeId::Focus) + 1,
        );
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("allocation draft after edits")
            .proposed_ranks(),
        saved_ranks,
        "pointer edits must land in the draft before confirming"
    );
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    step_until(app, 250, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
    });
    let saved_progress = CharacterProgress {
        level: expected_progress.level,
        unspent: projected_unspent - 2,
    };
    assert_eq!(app.world().actor_data::<AttributeRanks>(), &saved_ranks);
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        &saved_progress
    );
    assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day_before + 1);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .pending_completion_xp(),
        0,
        "the rest XP must not queue a second award"
    );
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep and save checkpoint")
        .clone();
    assert_eq!(checkpoint.progression.ranks(), saved_ranks);
    assert_eq!(checkpoint.progression.level(), saved_progress.level);
    assert_eq!(checkpoint.player_experience(), expected_xp);
    (saved_ranks, saved_progress)
}

#[test]
fn bed_allocation_cancel_preserves_the_night_and_confirm_commits_it() {
    let mut app = playing_game();
    let StagedRestingAllocation {
        baseline_ranks,
        staged_progress,
        staged_xp,
        expected_xp,
        expected_progress,
        reward,
    } = stage_resting_allocation(&mut app);
    // Count celebrations from here on: staging already drained the
    // play-earned level, so only the rest commit may add one.
    app.init_resource::<LevelGains>();
    app.add_observer(|gain: On<LevelGained>, mut gains: ResMut<LevelGains>| gains.0.push(*gain));
    let projected_unspent = expected_progress.unspent;
    let day_before = assert_allocation_cancel_preserves_night(
        &mut app,
        &baseline_ranks,
        &staged_progress,
        staged_xp,
        projected_unspent,
    );
    assert!(
        app.world().resource::<LevelGains>().0.is_empty(),
        "cancelling the allocation must not celebrate a level"
    );
    let (saved_ranks, saved_progress) = confirm_partial_bed_allocation(
        &mut app,
        &baseline_ranks,
        expected_xp,
        expected_progress,
        projected_unspent,
        day_before,
    );
    let gains = &app.world().resource::<LevelGains>().0;
    assert_eq!(gains.len(), 1, "the rest commit celebrates exactly once");
    assert_eq!(gains[0].level, expected_progress.level);
    assert_eq!(
        gains[0].points,
        projected_unspent - staged_progress.unspent,
        "the celebration reports only the points newly earned that night"
    );
    assert_eq!(
        app.world()
            .resource::<crate::experience::ExperienceNotice>()
            .text,
        Some(format!("+{reward} XP")),
        "the waking notice reports the rest XP once"
    );

    // A plain-Sleep allocation commits live only; reloading the checkpoint
    // (the death Continue path) rolls it back without replaying a level.
    let day_before_plain = open_allocation_at_tent(&mut app, true);
    assert_eq!(
        app.world().resource::<SleepAllocation>().action(),
        Some(SleepChoice::Sleep)
    );
    click_allocation_control(
        &mut app,
        AllocationControl::IncreaseAttribute(AttributeId::Vitality),
    );
    click_allocation_control(
        &mut app,
        AllocationControl::Action(AllocationAction::Confirm),
    );
    step_until(&mut app, 250, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
    });
    assert_eq!(
        app.world()
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Vitality),
        baseline_ranks.rank(AttributeId::Vitality) + 2
    );
    assert_eq!(
        app.world().resource::<RespawnClock>().day(),
        day_before_plain + 1
    );
    assert_eq!(
        app.world().resource::<LevelGains>().0.len(),
        1,
        "the plain night crosses no threshold and must not celebrate again"
    );
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(&mut app, 1_000, |world| {
        world.actor_data::<Player>().grounded
    });
    assert_eq!(app.world().actor_data::<AttributeRanks>(), &saved_ranks);
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        &saved_progress
    );
    assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day_before + 1);
    assert_eq!(
        app.world().resource::<LevelGains>().0.len(),
        1,
        "checkpoint reload must not replay the rest celebration"
    );
}

fn assert_notice(world: &World, id: crate::dialogue::NoticeId) {
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(world.resource::<DialogueCatalog>().notice_text(id))
    );
}

fn earned_xp(world: &World) -> u64 {
    earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    )
}

pub(super) fn gate_passage(app: &mut App) -> Option<Entity> {
    app.world_mut()
        .run_system_once(
            |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (entity, capsule) = *player;
                spatial
                    .cast_shape(
                        capsule,
                        ORIGIN + Vec3::new(0.0, 0.91, -16.1),
                        Quat::IDENTITY,
                        Dir3::NEG_Z,
                        &ShapeCastConfig::from_max_distance(3.4),
                        &SpatialQueryFilter::from_excluded_entities([entity]),
                    )
                    .map(|hit| hit.entity)
            },
        )
        .expect("archive gate probe must run")
}

fn defeat_and_loot_relay_encounters(app: &mut App, hushcap: Entity) {
    let roach = encounter(app.world_mut(), ROACH);
    let source = app.world().player_entity();
    let before = earned_xp(app.world());
    let reward = kill_reward(app.world(), roach);
    app.world_mut().write_message(Hit {
        source,
        target: roach,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(roach).is_some());
    assert_eq!(earned_xp(app.world()), before + reward);
    loot(app, roach, Vec3::Z * 1.35, ItemKind::RoachMeat);

    let before = earned_xp(app.world());
    let reward = kill_reward(app.world(), hushcap);
    spear_archive_hushcap(app, hushcap);
    assert_eq!(earned_xp(app.world()), before + reward);
    assert!(app.world().get::<Collider>(hushcap).is_none());
    loot(app, hushcap, Vec3::NEG_X * 1.4, ItemKind::Mycelium);
}

fn kill_reward(world: &World, entity: Entity) -> u64 {
    world
        .get::<ExperienceReward>(entity)
        .expect("encounter has an XP reward")
        .amount_at(world.actor_data::<CharacterProgress>().level)
}

fn spear_archive_hushcap(app: &mut App, hushcap: Entity) {
    use crate::{content::Items, equipment::Equipment};

    let world = app.world_mut();
    let home = world
        .get::<Transform>(hushcap)
        .expect("Hushcap pose")
        .translation;
    let items = world.resource::<Items>().clone();
    let (mut bag, mut equipment) = world
        .query_filtered::<(&mut Inventory, &mut Equipment), With<Player>>()
        .single_mut(world)
        .expect("one player with equipment");
    assert!(bag.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
    assert_eq!(
        equipment.equip(&mut bag, ItemKind::FieldSpear, 5, 5, &items),
        Ok(true)
    );
    // An empty-handed spawn starts holstered, so drawing the spear is
    // the player's next action before it can thrust.
    app.world_mut()
        .set_player_data(crate::weapon::WeaponStance::Drawn);
    place_player(app, home + Vec3::new(-1.8, 0.905, 0.0));
    let delta = home - app.world().actor_data::<Transform>().translation;
    app.world_mut().resource_mut::<Orbit>().yaw =
        delta.x.atan2(delta.z) + (-GRIP_SIDE / delta.xz().length()).asin() - std::f32::consts::PI;
    app.update();
    for _ in 0..10 {
        assert_eq!(
            app.world()
                .get::<Transform>(hushcap)
                .expect("Hushcap pose")
                .translation,
            home
        );
        if app.world().get::<Dead>(hushcap).is_some() {
            return;
        }
        super::trigger_mouse_click(app, MouseButton::Left);
        step_until(app, 150, |world| {
            !world.actor_data::<WeaponAttack>().active()
        });
    }
    panic!(
        "the spear did not defeat the archive Hushcap: {:?}",
        app.world().get::<Health>(hushcap).map(Health::current)
    );
}

fn loot(app: &mut App, entity: Entity, offset: Vec3, item: ItemKind) {
    let pose = app
        .world()
        .get::<Transform>(entity)
        .expect("corpse pose")
        .translation;
    let height = if item == ItemKind::Mycelium {
        0.905
    } else {
        0.0
    };
    place_player(app, pose + offset + Vec3::Y * height);
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((entity, InteractionTarget::Corpse))
    );
    let before = app.world().actor_data::<Inventory>().count(item);
    tap_key(app, KeyCode::KeyE, "e");
    let world = app.world_mut();
    let button = world
        .query::<(Entity, &LootAction)>()
        .iter(world)
        .find(|(_, action)| **action == LootAction::Take(0))
        .expect("corpse loot button")
        .0;
    world.trigger(pointer_click(button));
    assert!(world.actor_data::<Inventory>().count(item) > before);
    assert!(
        world
            .get::<CorpseLoot>(entity)
            .expect("corpse loot")
            .is_empty()
    );
    tap_key(app, KeyCode::Escape, "");
}

fn leave_and_revisit_relay(app: &mut App) {
    super::use_dungeon(app, DungeonTarget::Exit);
    super::wait_for_transfer(app, Area::Surface);
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    assert!(
        (app.world()
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance(HATCH.xz())
            - 2.1)
            .abs()
            < 0.1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::ReportedArchiveHushcap)
    );
    place_player(
        app,
        WorldLayout::Campaign.keeper() + Vec3::new(0.0, 0.905, 1.65),
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some(REPORT_ARCHIVE_HUSHCAP)
    );
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    tap_key(app, KeyCode::Escape, "");

    super::use_dungeon(app, DungeonTarget::Hatch);
    super::wait_for_transfer(app, Area::OldRelay);
    assert_eq!(app.world().actor_data::<Player>().area, Area::OldRelay);
    assert_eq!(gate_passage(app), None);
    for (id, item) in [(ROACH, ItemKind::RoachMeat), (HUSHCAP, ItemKind::Mycelium)] {
        let entity = encounter(app.world_mut(), id);
        assert!(app.world().get::<Dead>(entity).is_some());
        assert!(
            app.world()
                .get::<CorpseLoot>(entity)
                .expect("corpse loot")
                .is_empty()
        );
        assert!(app.world().actor_data::<Inventory>().count(item) > 0);
    }
    app.world_mut().actor_data_mut::<Transform>().translation.y = -20.0;
    super::wait_for_transfer(app, Area::Surface);
    assert!(
        app.world()
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance(WorldLayout::Campaign.start().xz())
            < 0.1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
}

#[derive(Clone, Copy, Debug)]
enum BeaconRoute {
    NemiAfterMeeting,
    NemiEarlyHandIn,
    SoloSocket,
}

fn give_beacon_core(app: &mut App) {
    let items = app.world().resource::<crate::content::Items>().clone();
    let mut bag = app.world_mut().actor_data_mut::<Inventory>();
    assert!(bag.add(ItemKind::BeaconCore, 1, &items));
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
}

fn stage_level_up_on_beacon_restore(app: &mut App) {
    let level = Level::new(1).expect("valid starting level");
    let required = Experience::required(level).expect("level 1 has a threshold");
    app.world_mut().set_player_data((
        PlayerName("Test Player".into()),
        CharacterProgress { level, unspent: 0 },
        Experience(required - 1),
    ));
}

fn restore_beacon_via(app: &mut App, route: BeaconRoute) {
    let nemi_spot = WorldLayout::Campaign.keeper() + Vec3::new(0.0, 0.905, 1.65);
    match route {
        BeaconRoute::NemiAfterMeeting => {
            place_player(app, nemi_spot);
            tap_key(app, KeyCode::KeyE, "e");
            tap_key(app, KeyCode::Enter, "");
            tap_key(app, KeyCode::Escape, "");
            give_beacon_core(app);
            tap_key(app, KeyCode::KeyE, "e");
            assert_eq!(
                app.world().resource::<Dialogue>().selected_topic(),
                Some(crate::nemi::dialogue::RETURN_BEACON_CORE)
            );
            tap_key(app, KeyCode::Enter, "");
        }
        BeaconRoute::NemiEarlyHandIn => {
            give_beacon_core(app);
            place_player(app, nemi_spot);
            tap_key(app, KeyCode::KeyE, "e");
            assert_eq!(
                app.world().resource::<Dialogue>().selected_topic(),
                Some(crate::nemi::dialogue::RETURN_BEACON_CORE)
            );
            tap_key(app, KeyCode::Enter, "");
        }
        BeaconRoute::SoloSocket => {
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .record(QuestAction::AttackedNemi);
            give_beacon_core(app);
            let socket = {
                let world = app.world_mut();
                let mut query = world.query::<(&crate::interaction::Target, &Transform)>();
                query
                    .iter(world)
                    .find_map(|(target, transform)| {
                        (*target == crate::interaction::Target::BeaconSocket)
                            .then_some(transform.translation)
                    })
                    .expect("beacon socket target")
            };
            place_player(app, socket + Vec3::new(0.0, 0.905, 1.35));
            assert!(matches!(
                app.world().resource::<Nearby>().0,
                Some((
                    _,
                    InteractionTarget::Quest(crate::interaction::Target::BeaconSocket)
                ))
            ));
            tap_key(app, KeyCode::KeyE, "e");
        }
    }
    app.update();
    assert!(app.world().resource::<Dialogue>().is_open());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(REST_BEFORE_THE_RELAY),
        Some(crate::quest::REST_BEFORE_THE_RELAY_OBJECTIVE)
    );
}

fn rest_tip_visible(app: &App) -> bool {
    app.world()
        .resource::<crate::ui::tutorial::TutorialTips>()
        .visible_tip()
        .is_some_and(|tip| tip.id == crate::ui::sleep::REST_TIP_ID)
}

fn has_level_banner(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<crate::level_up::LevelBanner>>()
        .iter(world)
        .next()
        .is_some()
}

fn wait_for_level_banner_to_finish(app: &mut App) {
    step_until(app, 400, |world| {
        world
            .query_filtered::<Entity, With<crate::level_up::LevelBanner>>()
            .iter(world)
            .next()
            .is_none()
    });
    app.update();
}

fn advance_seconds(app: &mut App, seconds: f32) {
    use az::CheckedAs;
    let step_ms = u64::try_from(crate::headless_harness::STEP.as_millis())
        .expect("headless step fits in u64");
    let ms = (f64::from(seconds) * 1000.0)
        .ceil()
        .checked_as::<u64>()
        .expect("duration fits in u64 ms");
    for _ in 0..ms.div_ceil(step_ms) {
        app.update();
    }
}

fn reload_current_checkpoint(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(app, 1_000, |world| world.actor_data::<Player>().grounded);
    app.update();
}

#[test]
fn rest_tip_waits_for_dialogue_and_level_up_across_every_beacon_route() {
    use crate::ui::tutorial::{TIP_VISIBLE_SECONDS, TutorialTips};
    let interact_key = crate::ui::menu_ui::binding_label(
        &crate::controls::Keybinds::default(),
        crate::controls::Control::Interact,
    );

    for route in [
        BeaconRoute::NemiAfterMeeting,
        BeaconRoute::NemiEarlyHandIn,
        BeaconRoute::SoloSocket,
    ] {
        let mut app = playing_game();
        stage_level_up_on_beacon_restore(&mut app);
        restore_beacon_via(&mut app, route);

        assert!(
            has_level_banner(&mut app),
            "route {route:?}: beacon restoration must trigger a concurrent level-up"
        );
        assert!(
            !rest_tip_visible(&app),
            "route {route:?}: rest tip must wait while dialogue/notice is open"
        );

        // Close dialogue immediately while the level-up banner is still playing.
        tap_key(&mut app, KeyCode::Escape, "");
        app.update();
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert!(
            has_level_banner(&mut app),
            "route {route:?}: level-up banner should still be playing right after closing dialogue"
        );
        assert!(
            !rest_tip_visible(&app),
            "route {route:?}: rest tip must wait until the level-up celebration finishes"
        );

        // Wait for the banner to finish; the tip now gets its full reading window.
        wait_for_level_banner_to_finish(&mut app);
        let (_, opacity) = app
            .world()
            .resource::<TutorialTips>()
            .visible_tip_view()
            .expect("rest tip must show after dialogue and level-up banner finish");
        assert!(
            (opacity - 1.0).abs() < f32::EPSILON,
            "route {route:?}: rest tip must start with full opacity, got {opacity}"
        );
        let displayed = crate::ui::tutorial_popup::format_tip_text(
            &app.world()
                .resource::<TutorialTips>()
                .visible_tip()
                .expect("rest tip visible"),
            app.world().resource::<crate::controls::Keybinds>(),
        );
        assert!(
            displayed.contains(&interact_key),
            "route {route:?}: tip must name current Interact binding: {displayed}"
        );

        // Almost the whole reading window keeps it visible, then it times out cleanly.
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 0.5);
        assert!(
            rest_tip_visible(&app),
            "route {route:?}: reading time must not have burned during dialogue or level-up"
        );
        advance_seconds(&mut app, 1.0);
        assert!(
            !rest_tip_visible(&app),
            "route {route:?}: rest tip must time out without input"
        );
    }
}

#[test]
fn rest_tip_rearms_after_leaving_nivalis_and_survives_cancel_and_failed_save() {
    use crate::save::{SaveNotice, SaveSlot};
    use crate::ui::tutorial::TIP_VISIBLE_SECONDS;

    let mut app = playing_game();
    // Save an earlier active checkpoint before restoring the beacon so we can verify
    // checkpoint replacement behavior on both active and completed saves.
    restore_beacon_via(&mut app, BeaconRoute::NemiAfterMeeting);
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    wait_for_level_banner_to_finish(&mut app);
    assert!(rest_tip_visible(&app));

    // Timeout, then leave Nivalis and return after the re-arm cooldown.
    advance_seconds(&mut app, TIP_VISIBLE_SECONDS + 0.5);
    assert!(!rest_tip_visible(&app));
    place_player(&mut app, Vec3::new(0.0, 0.5, 32.0));
    advance_seconds(&mut app, 2.5);
    assert!(
        !rest_tip_visible(&app),
        "outside Nivalis the tip stays withdrawn"
    );
    place_player(&mut app, TENT_BED_APPROACH);
    app.update();
    assert!(
        rest_tip_visible(&app),
        "returning to Nivalis after cooldown must re-arm the rest tip"
    );

    // Opening the tent bed menu hides the tip; cancelling returns cleanly.
    crate::headless_harness::open_sleep_menu(&mut app, TENT_BED_APPROACH, "tent cot");
    assert!(!rest_tip_visible(&app));
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert!(
        rest_tip_visible(&app),
        "cancelling the bed menu must resume the rest tip"
    );

    // A failed Sleep and Save write shows an error, leaves the quest active, and writes no save.
    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save dir")
        .to_path_buf();
    app.world_mut().insert_resource(SaveSlot::open(None));
    let staged_progress = {
        let mut progress = *app.world().actor_data::<CharacterProgress>();
        progress.unspent = progress.unspent.max(3);
        app.world_mut().set_player_data(progress);
        progress
    };
    let unspent_before = staged_progress.unspent;
    open_allocation_at_tent(&mut app, false);
    click_allocation_control(
        &mut app,
        AllocationControl::Action(AllocationAction::SpendLater),
    );
    step_until(&mut app, 250, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Could not save.")
    );
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert!(
        rest_tip_visible(&app),
        "a failed save must not retire the rest tip"
    );

    // Restore a writable slot, bank every point via Spend Later, and save cleanly.
    app.world_mut()
        .insert_resource(SaveSlot::open(Some(save_dir)));
    let ranks_before = app.world().actor_data::<AttributeRanks>().clone();
    open_allocation_at_tent(&mut app, false);
    click_allocation_control(
        &mut app,
        AllocationControl::Action(AllocationAction::SpendLater),
    );
    step_until(&mut app, 250, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Game saved.")
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(app.world().actor_data::<AttributeRanks>(), &ranks_before);
    assert!(
        app.world().actor_data::<CharacterProgress>().unspent >= unspent_before,
        "Spend Later must bank every earned point"
    );
    assert!(
        !rest_tip_visible(&app),
        "successful Sleep and Save must retire the rest tip"
    );

    // Reloading the completed checkpoint must never replay the lesson.
    reload_current_checkpoint(&mut app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert!(
        !rest_tip_visible(&app),
        "completed quest loaded from checkpoint must not replay the rest tip"
    );
}

#[test]
fn rest_tip_and_tracking_are_independent_across_all_combinations() {
    use crate::save::SaveNotice;
    use crate::ui::tutorial::TutorialTips;

    for (tutorials_enabled, tracking_enabled) in
        [(true, true), (true, false), (false, true), (false, false)]
    {
        let mut app = playing_game();
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(tutorials_enabled);
        restore_beacon_via(&mut app, BeaconRoute::NemiAfterMeeting);
        if !tracking_enabled {
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .untrack_quest(REST_BEFORE_THE_RELAY);
        }
        tap_key(&mut app, KeyCode::Escape, "");
        app.update();
        if tutorials_enabled {
            wait_for_level_banner_to_finish(&mut app);
        }
        assert_eq!(
            rest_tip_visible(&app),
            tutorials_enabled,
            "tutorials={tutorials_enabled}, tracking={tracking_enabled}"
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .is_tracked(REST_BEFORE_THE_RELAY),
            tracking_enabled,
            "tutorials={tutorials_enabled}, tracking={tracking_enabled}"
        );

        match (tutorials_enabled, tracking_enabled) {
            (false, false) => {
                // Both disabled: banking all points and Sleep and Save still work.
                let unspent_before = app.world().actor_data::<CharacterProgress>().unspent;
                let ranks_before = app.world().actor_data::<AttributeRanks>().clone();
                if unspent_before > 0 {
                    open_allocation_at_tent(&mut app, false);
                    click_allocation_control(
                        &mut app,
                        AllocationControl::Action(AllocationAction::SpendLater),
                    );
                    step_until(&mut app, 250, |world| {
                        *world.resource::<State<GameState>>().get() == GameState::Playing
                    });
                } else {
                    crate::headless_harness::sleep_through_menu(
                        &mut app,
                        TENT_BED_APPROACH,
                        "tent cot",
                        crate::headless_harness::SleepMenuChoice::SleepAndSave,
                    );
                }
                assert_eq!(
                    app.world().resource::<SaveNotice>().text,
                    Some("Game saved.")
                );
                assert!(app.world().resource::<RunSave>().checkpoint().is_some());
                assert_eq!(app.world().actor_data::<AttributeRanks>(), &ranks_before);
                assert!(
                    app.world()
                        .resource::<QuestJournal>()
                        .is_complete(REST_BEFORE_THE_RELAY)
                );
            }
            (true, false) => {
                // Plain Sleep must not report a saved checkpoint and must retire the tip.
                crate::headless_harness::sleep_through_menu(
                    &mut app,
                    TENT_BED_APPROACH,
                    "tent cot",
                    crate::headless_harness::SleepMenuChoice::Sleep,
                );
                assert_eq!(
                    app.world().resource::<SaveNotice>().text,
                    Some("A new day dawns.")
                );
                assert!(app.world().resource::<RunSave>().checkpoint().is_none());
                assert!(!rest_tip_visible(&app));
                assert!(
                    app.world()
                        .resource::<QuestJournal>()
                        .is_complete(REST_BEFORE_THE_RELAY)
                );
            }
            _ => {}
        }
    }

    // Replacing an active session with an earlier pre-rest checkpoint clears
    // the tip and leaves the quest unstarted until the beacon is restored again.
    let mut rollback_app = playing_game();
    crate::headless_harness::sleep_through_menu(
        &mut rollback_app,
        TENT_BED_APPROACH,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    restore_beacon_via(&mut rollback_app, BeaconRoute::NemiAfterMeeting);
    tap_key(&mut rollback_app, KeyCode::Escape, "");
    rollback_app.update();
    wait_for_level_banner_to_finish(&mut rollback_app);
    assert!(rest_tip_visible(&rollback_app));
    reload_current_checkpoint(&mut rollback_app);
    assert_eq!(
        rollback_app
            .world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        None
    );
    assert!(
        !rest_tip_visible(&rollback_app),
        "loading an earlier pre-rest checkpoint must clear the tip"
    );
}

fn assert_restored_skills(
    app: &App,
    expected_skills: &crate::skills::SkillRanks,
    expected_modifiers: &crate::skills::SkillModifiers,
    expected_progress: &CharacterProgress,
    expected_balance: u32,
) {
    use crate::{
        food::Meal,
        skills::{SkillModifiers, SkillRanks, available_skill_points},
    };
    assert_eq!(app.world().actor_data::<SkillRanks>(), expected_skills);
    assert_eq!(
        app.world().actor_data::<SkillModifiers>(),
        expected_modifiers
    );
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        expected_progress
    );
    assert_eq!(
        available_skill_points(
            app.world().actor_data::<CharacterProgress>().level,
            app.world().actor_data::<SkillRanks>()
        ),
        expected_balance
    );
    assert_eq!(app.world().actor_data::<Meal>(), &Meal::default());
    assert!(app.world().resource::<LevelGains>().0.is_empty());
}

#[test]
fn confirmed_perk_ranks_survive_checkpoint_load_and_combat_death_without_duplicate_points() {
    use crate::{
        content::Skills,
        food::{Meal, MealEffects, PoolBonus},
        save::SaveSlot,
        skills::{SkillModifiers, SkillRanks, available_skill_points},
    };

    let mut app = playing_game();
    let skills = app.world().resource::<Skills>().clone();
    let footwork = ContentId::new("footwork");
    let wide_sweep = ContentId::new("wide_sweep");
    assert_eq!(
        app.world().actor_data::<SkillRanks>(),
        &SkillRanks::default()
    );
    assert_eq!(
        available_skill_points(
            app.world().actor_data::<CharacterProgress>().level,
            app.world().actor_data::<SkillRanks>()
        ),
        0
    );
    assert_eq!(
        app.world().actor_data::<SkillModifiers>(),
        &SkillModifiers::default()
    );

    let mut ranks = app.world().actor_data::<AttributeRanks>().clone();
    for id in [footwork, wide_sweep] {
        for req in &skills.get(id).expect("catalog skill").ranks[0].requirements {
            let needed = ranks.rank(req.attribute).max(req.minimum);
            ranks = ranks.with_rank(req.attribute, needed);
        }
    }
    let staged_progress = CharacterProgress {
        level: Level::new(6).expect("valid test level"),
        unspent: 4,
    };
    let staged_skills = SkillRanks::default()
        .with_rank(footwork, 1)
        .with_rank(wide_sweep, 1);
    let expected_modifiers =
        SkillModifiers::derive(&skills, &staged_skills).expect("staged build derives modifiers");
    let expected_balance = available_skill_points(staged_progress.level, &staged_skills);
    let active_meal = Meal::eaten(MealEffects {
        health: Some(PoolBonus::Fortify(5)),
        stamina: None,
        uumma: None,
    });
    app.world_mut().set_player_data((
        ranks,
        staged_progress,
        Experience(0),
        staged_skills.clone(),
        active_meal,
    ));
    app.update();

    app.init_resource::<LevelGains>();
    app.add_observer(|gain: On<LevelGained>, mut gains: ResMut<LevelGains>| gains.0.push(*gain));
    crate::headless_harness::sleep_through_menu(
        &mut app,
        TENT_BED_APPROACH,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    assert_restored_skills(
        &app,
        &staged_skills,
        &expected_modifiers,
        &staged_progress,
        expected_balance,
    );

    // Diverge live skills and reapply a temporary meal, then die in combat.
    let diverged = staged_skills.clone().with_rank(footwork, 2);
    app.world_mut().set_player_data((diverged, active_meal));
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    crate::headless_harness::load_session(&mut app);
    assert_restored_skills(
        &app,
        &staged_skills,
        &expected_modifiers,
        &staged_progress,
        expected_balance,
    );

    // Confirm reloading the saved file from disk restores the same build and
    // balances with no duplicate points or celebration.
    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save dir")
        .to_path_buf();
    let mut slot = SaveSlot::open(Some(save_dir));
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(slot.load_into(
        0,
        &mut run,
        crate::content::test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
        &skills,
    ));
    *app.world_mut().resource_mut::<RunSave>() = run;
    crate::headless_harness::load_session(&mut app);
    assert_restored_skills(
        &app,
        &staged_skills,
        &expected_modifiers,
        &staged_progress,
        expected_balance,
    );
}
