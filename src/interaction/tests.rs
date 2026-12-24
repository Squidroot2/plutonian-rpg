use super::*;
use crate::interaction::InteractionPlugin;
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{ActorDefeated, ConfirmedHit, Dead, Hit},
    content::{
        CollectedPickups, ContentId, Locations, NpcId, PlacedPickup, Recipe, RecipeStation,
        Recipes, test_recipes,
    },
    controls::{Binding, Control, KeybindSlot, Keybinds},
    crafting::{
        ActiveCraftingStation, BRAISED_WORM_RECIPE, CraftAmount, CraftRequest, Crafted,
        CraftingPlugin, HEALING_POTION_RECIPE, KnownRecipes, METHANE_POUCH_RECIPE,
    },
    dialogue::{self, Dialogue, DialogueCatalog, DialogueClick, NoticeId, Speaker},
    experience::{Experience, ExperiencePlugin},
    food::{EatFood, Meal},
    guard::OutpostSecurity,
    headless_harness::{
        SleepMenuChoice, place_player, sleep_through_menu, step_until, tap_key, tent_bed,
    },
    inventory::{Inventory, ItemKind, Pickup},
    nemi,
    player::{CharacterProgress, Player, PlayerWorldExt as _},
    quest::{
        AUDITOR_MEETING, CONTAIN_THE_HUSHCAPS, FIND_YOUR_FOOTING, FIND_YOUR_FOOTING_HOSTILE_REASON,
        GREET_THE_CARAVAN, INN_DEBRIEF, LAST_LIGHT, LEARN_TO_COOK, MYCELIUM_GOAL, QuestAction,
        QuestDefinition, QuestJournal, QuestOutcome, QuestPlugin, QuestProgress, QuestStatus,
        REST_BEFORE_THE_RELAY, SECOND_LIGHT, TOVANS_CRAFTING, TOVANS_MYCELIUM,
        restore_test_journal, test_relay_journal,
    },
    save::{ActiveBed, Bed, CheckpointBed, RespawnClock, STARTING_TENT_BED, TEST_WORM_NEST_BED},
    storage::{ChestId, ChestStorage, StoragePlugin},
    test_app::finish_app,
    trading::{ActiveMerchant, BuyFromMerchant, Scrip, ShopUnlocks, TradingPlugin, item_prices},
    ui::{
        menu_ui::PlayerMenu,
        storage_ui::{
            StorageAction, StorageRow, StorageSide, StorageUiPlugin, StorageUiState, TransferAmount,
        },
    },
    world::Area,
};
use avian3d::prelude::*;
use bevy::{
    asset::AssetPlugin, input::mouse::AccumulatedMouseScroll, mesh::MeshPlugin, prelude::*,
    state::app::StatesPlugin, time::TimeUpdateStrategy, transform::TransformPlugin,
};
use std::time::Duration;

/// A shipped topic ID and the ID of one of its outcomes.
type Reached = (&'static str, &'static str);

const ACCEPT_TOPIC: &str = "accept_footing_drill";
const REPORT_TOPIC: &str = "report_footing_drill";
const DRILL_ACCEPTED: Reached = (ACCEPT_TOPIC, "footing_drill_accepted");
const DRILL_REPORTED: Reached = (REPORT_TOPIC, "footing_drill_reported");

const BRIEFING_TOPIC: &str = "last_light";
const BEACON_BRIEFING: Reached = (BRIEFING_TOPIC, "beacon_briefing");
const CORE_DIRECTIONS: Reached = (BRIEFING_TOPIC, "core_directions");
const CORE_MISSING: Reached = (BRIEFING_TOPIC, "core_missing");
const EARLY_CORE_STORED: Reached = (BRIEFING_TOPIC, "early_core_stored");
const RETURN_BEACON_CORE: &str = "return_beacon_core";
const CORE_RETURNED: Reached = (RETURN_BEACON_CORE, "core_returned");
const EARLY_CORE_RETURNED: Reached = (RETURN_BEACON_CORE, "early_core_returned");
const OUT_OF_PRACTICE: &str = "out_of_practice";
const OUT_OF_PRACTICE_ORREN: Reached = (OUT_OF_PRACTICE, "out_of_practice_orren");
const REPORT_CAVERN_HUSHCAPS: &str = "report_cavern_hushcaps";
const CAVERN_REPORTED: Reached = (REPORT_CAVERN_HUSHCAPS, "cavern_reported");
const CAVERN_REPORTED_NO_GREETING: Reached =
    (REPORT_CAVERN_HUSHCAPS, "cavern_reported_no_greeting");

#[test]
fn turn_in_requires_and_consumes_the_core() {
    for (meet_first, expected_reply) in [(true, CORE_MISSING), (false, EARLY_CORE_STORED)] {
        let mut app = test_app();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        if meet_first {
            press_interact(&mut app);
            press_key(&mut app, KeyCode::Enter);
        }

        let world = app.world_mut();
        world
            .resource_mut::<QuestJournal>()
            .record(QuestAction::RecoveredCore);
        let mut inventory = world.actor_data_mut::<Inventory>();
        assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
        let mut chest = ChestStorage::default();
        let supplies = chest.get_mut(ChestId::Supply);
        let key = inventory
            .entries_of(ItemKind::BeaconCore)
            .next()
            .expect("carried Core")
            .key;
        assert!(inventory.transfer_entry(supplies, key, 1));

        press_interact(&mut app);
        press_key(&mut app, KeyCode::Enter);
        assert_nemi_reply(app.world(), expected_reply);
        assert_shown_text_does_not_teach_rest(app.world());
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.expects(QuestAction::ReturnedCore));
        assert!(!journal.beacon_powered());
        assert_eq!(supplies.count(ItemKind::BeaconCore), 1);

        return_stored_core(&mut app, supplies);
    }
}

fn return_stored_core(app: &mut App, supplies: &mut Inventory) {
    let key = supplies
        .entries_of(ItemKind::BeaconCore)
        .next()
        .expect("stored Core")
        .key;
    assert!(supplies.transfer_entry(&mut app.world_mut().actor_data_mut::<Inventory>(), key, 1,));
    press_interact(app);
    press_key(app, KeyCode::Enter);
    let world = app.world();
    assert_nemi_reply(world, CORE_RETURNED);
    assert_shown_text_teaches_rest(world);
    assert!(world.resource::<QuestJournal>().is_complete(LAST_LIGHT));
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
        0
    );
}

const FOOTING_STEPS: [QuestAction; 7] = [
    QuestAction::AcceptedFindYourFooting,
    QuestAction::RanToBeacon,
    QuestAction::SprintedToDummy,
    QuestAction::DodgedBesideDummy,
    QuestAction::ReachedTrainingGround,
    QuestAction::JumpedNarrowFissure,
    QuestAction::SprintJumpedWideFissure,
];

fn footing_journal_to_report(journal: &mut QuestJournal) {
    for action in FOOTING_STEPS {
        journal.record(action);
    }
    assert!(journal.expects(QuestAction::ReportedFindYourFooting));
}

#[test]
fn nemi_first_briefing_is_plain_and_never_starts_orren_drill() {
    let cases: Vec<(&str, Reached)> = vec![
        ("available", BEACON_BRIEFING),
        ("orren_first_declined", BEACON_BRIEFING),
        ("orren_dead", BEACON_BRIEFING),
        ("hostile", BEACON_BRIEFING),
        ("drill_active", BEACON_BRIEFING),
        ("drill_complete", BEACON_BRIEFING),
        ("repeat_visit", CORE_DIRECTIONS),
        ("early_core_carried", EARLY_CORE_RETURNED),
        ("early_core_stored", EARLY_CORE_STORED),
    ];
    for (case, expected) in cases {
        let mut app = test_app();
        if case == "orren_first_declined" {
            // Meet Orren first and decline by reading only his lore and
            // leaving: nothing is recorded, and Nemi's later briefing
            // stays the plain one while the drill remains available
            // through the separate out-of-practice choice.
            let orren = spawn_orren(&mut app);
            press_interact(&mut app);
            app.world_mut()
                .resource_mut::<Dialogue>()
                .select_topic(Some("the_trail".to_owned()));
            press_key(&mut app, KeyCode::Enter);
            assert!(app.world().resource::<Dialogue>().text().is_some());
            press_key(&mut app, KeyCode::Enter);
            close_dialogue(&mut app);
            assert_eq!(
                app.world()
                    .resource::<QuestJournal>()
                    .status(FIND_YOUR_FOOTING),
                None,
                "declining Orren's lore must record nothing"
            );
            app.world_mut().despawn(orren);
        }
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            match case {
                "available" | "orren_first_declined" => {}
                "orren_dead" => journal.sync_dead_npcs([NpcId::Orren]),
                "hostile" => journal.sync_guard_hostility(true),
                "drill_active" => journal.record(QuestAction::AcceptedFindYourFooting),
                "drill_complete" => {
                    for action in FOOTING_STEPS {
                        journal.record(action);
                    }
                    journal.record(QuestAction::ReportedFindYourFooting);
                }
                "repeat_visit" => journal.record(QuestAction::TalkedToNemi),
                "early_core_carried" | "early_core_stored" => {
                    journal.record(QuestAction::RecoveredCore);
                }
                _ => panic!("unknown nemi briefing case {case}"),
            }
        }
        if case == "early_core_carried" {
            assert!(app.world_mut().actor_data_mut::<Inventory>().add(
                ItemKind::BeaconCore,
                1,
                crate::content::test_items()
            ));
        }
        let footing_before = app
            .world()
            .resource::<QuestJournal>()
            .status(FIND_YOUR_FOOTING);
        press_interact(&mut app);
        press_key(&mut app, KeyCode::Enter);
        assert_nemi_reply(app.world(), expected);
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(FIND_YOUR_FOOTING),
            footing_before,
            "{case}: the briefing must neither start nor change the drill"
        );
    }
}

#[test]
fn nemi_out_of_practice_option_sends_the_player_to_orren_and_starts_the_drill() {
    let mut app = test_app();
    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    press_interact(&mut app);
    assert!(shows_topic(&mut app, OUT_OF_PRACTICE));
    app.world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some(OUT_OF_PRACTICE.to_owned()));
    press_key(&mut app, KeyCode::Enter);
    assert_nemi_reply(app.world(), OUT_OF_PRACTICE_ORREN);
    {
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.has_occurred(QuestAction::TalkedToNemi));
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::RanToBeacon));
    }
    press_key(&mut app, KeyCode::Enter);
    assert!(
        !shows_topic(&mut app, OUT_OF_PRACTICE),
        "the spent choice disappears once the drill is under way"
    );
    close_dialogue(&mut app);

    for case in ["orren_dead", "hostile", "drill_active", "drill_complete"] {
        let mut app = test_app();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            match case {
                "orren_dead" => journal.sync_dead_npcs([NpcId::Orren]),
                "hostile" => journal.sync_guard_hostility(true),
                "drill_active" => journal.record(QuestAction::AcceptedFindYourFooting),
                _ => {
                    for action in FOOTING_STEPS {
                        journal.record(action);
                    }
                    journal.record(QuestAction::ReportedFindYourFooting);
                }
            }
        }
        let footing_before = app
            .world()
            .resource::<QuestJournal>()
            .status(FIND_YOUR_FOOTING);
        press_interact(&mut app);
        assert!(
            !shows_topic(&mut app, OUT_OF_PRACTICE),
            "{case}: no offer while the drill cannot be taken"
        );
        stale_topic_choice(&mut app, OUT_OF_PRACTICE);
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(FIND_YOUR_FOOTING),
            footing_before,
            "{case}: a stale choice starts nothing"
        );
    }
}

fn orren_profile(world: &World) -> &dialogue::Profile {
    world
        .resource::<DialogueCatalog>()
        .profile(NpcId::Orren)
        .expect("Orren's profile must be loaded")
}

fn assert_reply(world: &World, npc: NpcId, (topic, outcome): Reached) {
    let profile = world
        .resource::<DialogueCatalog>()
        .profile(npc)
        .unwrap_or_else(|| panic!("{npc:?} profile must be loaded"));
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(profile.outcome_text(topic, outcome))
    );
}

fn assert_orren_reply(world: &World, reached: Reached) {
    assert_reply(world, NpcId::Orren, reached);
}

fn spawn_orren(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            Speaker::new(NpcId::Orren, Area::Surface, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ))
        .id()
}

fn orren_topic_shown(app: &mut App, topic: &str) -> bool {
    let label = orren_profile(app.world())
        .topic(topic)
        .expect("a checked topic ID must exist in Orren's profile")
        .label
        .clone();
    label_is_shown(app, &label)
}

fn close_dialogue(app: &mut App) {
    press_key(app, KeyCode::Escape);
    assert!(!app.world().resource::<Dialogue>().is_open());
}

fn stale_topic_choice(app: &mut App, topic: &str) {
    let revision = app.world().resource::<Dialogue>().revision();
    app.world_mut().resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic(topic.into())));
    app.update();
}

#[test]
fn orren_drill_needs_explicit_acceptance_and_pays_the_report_once() {
    let mut app = test_app();
    spawn_orren(&mut app);

    // Reading the trail lore and leaving alone accepts nothing: the
    // offer stays open for a later visit.
    press_interact(&mut app);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some(ACCEPT_TOPIC)
    );
    app.world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some("the_trail".to_owned()));
    press_key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<Dialogue>().text().is_some());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(FIND_YOUR_FOOTING),
        None,
        "lore alone must not start the drill"
    );
    press_key(&mut app, KeyCode::Enter);
    close_dialogue(&mut app);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(FIND_YOUR_FOOTING),
        None,
        "leaving the conversation alone must not start the drill"
    );

    // Explicit acceptance starts the drill and explains the route.
    press_interact(&mut app);
    press_key(&mut app, KeyCode::Enter);
    assert_orren_reply(app.world(), DRILL_ACCEPTED);
    {
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::RanToBeacon));
    }
    press_key(&mut app, KeyCode::Enter);

    // Mid-drill neither topic is offered: the accept topic is spent and
    // the report is not due, so a stale report choice does nothing.
    assert!(!orren_topic_shown(&mut app, ACCEPT_TOPIC));
    assert!(!orren_topic_shown(&mut app, REPORT_TOPIC));
    stale_topic_choice(&mut app, REPORT_TOPIC);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        assert!(!journal.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(journal.take_completion_xp(), 0);
    }
    close_dialogue(&mut app);

    // The report, once the journal expects it, pays the catalog reward
    // exactly once; neither topic returns afterwards.
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(FIND_YOUR_FOOTING)
        .expect("the drill carries a completion reward");
    footing_journal_to_report(&mut app.world_mut().resource_mut::<QuestJournal>());
    press_interact(&mut app);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some(REPORT_TOPIC)
    );
    press_key(&mut app, KeyCode::Enter);
    assert_orren_reply(app.world(), DRILL_REPORTED);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        assert!(journal.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(journal.take_completion_xp(), reward);
    }
    press_key(&mut app, KeyCode::Enter);
    close_dialogue(&mut app);

    press_interact(&mut app);
    assert!(!orren_topic_shown(&mut app, ACCEPT_TOPIC));
    assert!(!orren_topic_shown(&mut app, REPORT_TOPIC));
    stale_topic_choice(&mut app, REPORT_TOPIC);
    stale_topic_choice(&mut app, ACCEPT_TOPIC);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        assert!(journal.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(journal.take_completion_xp(), 0, "no duplicate reward");
    }
    close_dialogue(&mut app);
}

#[test]
fn unavailable_orren_shows_no_drill_topics_and_hostility_fails_a_due_report() {
    for case in [
        "dead_before",
        "hostile_before",
        "hostile_report_due",
        "dead_report_due",
    ] {
        let mut app = test_app();
        spawn_orren(&mut app);
        match case {
            "dead_before" => app
                .world_mut()
                .resource_mut::<QuestJournal>()
                .sync_dead_npcs([NpcId::Orren]),
            "hostile_before" => app
                .world_mut()
                .resource_mut::<QuestJournal>()
                .sync_guard_hostility(true),
            "hostile_report_due" => {
                footing_journal_to_report(&mut app.world_mut().resource_mut::<QuestJournal>());
                app.world_mut()
                    .insert_resource(OutpostSecurity { hostile: true });
            }
            "dead_report_due" => {
                let mut journal = app.world_mut().resource_mut::<QuestJournal>();
                footing_journal_to_report(&mut journal);
                journal.record_npc_death(NpcId::Orren);
            }
            _ => panic!("unknown unavailable-Orren case {case}"),
        }

        press_interact(&mut app);
        assert!(
            !orren_topic_shown(&mut app, ACCEPT_TOPIC),
            "{case}: no offer while Orren is unavailable"
        );
        assert!(
            !orren_topic_shown(&mut app, REPORT_TOPIC),
            "{case}: no report while Orren is unavailable"
        );
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("the_trail"),
            "{case}: ordinary lore remains the opening choice"
        );
        stale_topic_choice(&mut app, REPORT_TOPIC);
        {
            let journal = app.world().resource::<QuestJournal>();
            assert!(!journal.is_complete(FIND_YOUR_FOOTING), "{case}");
        }

        if case == "hostile_report_due" {
            // The direct alarm alone suppresses the report while the
            // journal still expects it; mirroring the alarm then fails
            // the drill with no reward.
            {
                let journal = app.world().resource::<QuestJournal>();
                assert!(journal.expects(QuestAction::ReportedFindYourFooting));
                assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
            }
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            journal.sync_guard_hostility(true);
            assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
            assert!(matches!(
                &journal
                    .entries()
                    .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
                    .expect("failed drill")
                    .1
                    .outcome,
                QuestOutcome::Failed(reason) if reason.as_str() == FIND_YOUR_FOOTING_HOSTILE_REASON
            ));
            assert_eq!(journal.take_completion_xp(), 0);
        }
        if case == "dead_report_due" {
            let journal = app.world().resource::<QuestJournal>();
            assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
            assert!(!journal.expects(QuestAction::ReportedFindYourFooting));
        }
        close_dialogue(&mut app);
    }
}

#[test]
fn installing_the_core_consumes_it_once_and_requires_the_solo_objective() {
    let mut journal = crate::quest::test_journal();
    let mut inventory = Inventory::default();
    journal.record(QuestAction::TalkedToNemi);
    assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
    journal.record(QuestAction::RecoveredCore);
    install_core(&mut journal, &mut inventory);
    assert_eq!(inventory.count(ItemKind::BeaconCore), 1);
    journal.record(QuestAction::AttackedNemi);
    assert_eq!(
        install_core(&mut journal, &mut inventory),
        NoticeId::BeaconRestored
    );
    assert_teaches_rest_at_the_tent_cot(
        dialogue::test_catalog().notice_text(NoticeId::BeaconRestored),
    );
    assert!(journal.beacon_powered());
    assert_eq!(inventory.count(ItemKind::BeaconCore), 0);
    assert!(inventory.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
    install_core(&mut journal, &mut inventory);
    assert_eq!(inventory.count(ItemKind::BeaconCore), 1);
}

fn test_app() -> App {
    let mut app = interaction_app();
    finish_app(&mut app, 3);
    app
}

fn interaction_app() -> App {
    let mut app = App::new();
    app.insert_resource(crate::content::test_items().clone());
    app.insert_resource(
        crate::content::test_placements()
            .stock(crate::content::test_items())
            .expect("starter stock"),
    );
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .init_state::<GameState>()
    .insert_resource(crate::quest::test_journal())
    .init_resource::<Dialogue>()
    .init_resource::<Keybinds>()
    .init_resource::<PlayerMenu>()
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<AccumulatedMouseScroll>()
    .add_plugins((
        InteractionPlugin,
        crate::ui::loot_ui::LootUiPlugin,
        crate::ui::dialogue_ui::DialogueUiPlugin,
        StoragePlugin,
        StorageUiPlugin,
    ));
    app.insert_resource(dialogue::test_catalog());
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.world_mut()
        .spawn((Player::default(), Transform::default()));
    app
}
fn press_interact(app: &mut App) {
    press_key(app, KeyCode::KeyE);
}

fn press_pointer(app: &mut App) {
    let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    input.reset_all();
    input.press(MouseButton::Middle);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    app.update();
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

fn press_key(app: &mut App, key: KeyCode) {
    let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    input.reset_all();
    input.press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
}

#[test]
fn bed_refuses_combat_on_the_alarm_frame_and_opens_after_disengagement() {
    use crate::{combat::CombatPlugin, guard::GuardPost, save::SaveNotice};
    let mut app = interaction_app();
    app.add_plugins(CombatPlugin)
        .init_resource::<OutpostSecurity>();
    let bed = app
        .world_mut()
        .spawn((Bed, Transform::from_xyz(0., 0.45, -2.)))
        .id();
    let guard = app.world_mut().spawn(GuardPost::West).id();
    finish_app(&mut app, 3);
    app.world_mut().resource_mut::<OutpostSecurity>().hostile = true;
    press_interact(&mut app);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert!(app.world().resource::<ActiveBed>().0.is_none());
    assert!(app.world().resource::<SaveNotice>().text.is_some());
    app.world_mut().entity_mut(guard).insert(Dead);
    press_interact(&mut app);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    assert_eq!(app.world().resource::<ActiveBed>().0, Some(bed));
}

#[test]
fn bed_requires_the_interact_key_and_clear_reach() {
    let mut app = test_app();
    let bed = app
        .world_mut()
        .spawn((Bed, Transform::from_xyz(0.0, 0.45, -4.0)))
        .id();
    press_interact(&mut app);

    app.world_mut()
        .get_mut::<Transform>(bed)
        .expect("bed position")
        .translation
        .z = -2.0;
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 3.0, 0.2),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    press_interact(&mut app);

    app.world_mut().despawn(wall);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((bed, InteractionTarget::Bed))
    );
    press_interact(&mut app);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
}

#[test]
fn checkpoint_beds_from_other_areas_are_not_interaction_candidates() {
    let mut app = test_app();
    // The player stands on the Surface: an interior checkpoint bed and
    // a bed with an unknown identity must never be offered, matching
    // the sleep systems' refusal, while the tent bed still is.
    app.world_mut().spawn((
        CheckpointBed(TEST_WORM_NEST_BED),
        Transform::from_xyz(0.0, 0.45, -2.0),
    ));
    app.world_mut().spawn((
        CheckpointBed(ContentId::new("no_such_bed")),
        Transform::from_xyz(2.0, 0.45, 0.0),
    ));
    let tent_bed = app
        .world_mut()
        .spawn((
            CheckpointBed(STARTING_TENT_BED),
            Transform::from_xyz(-2.0, 0.45, 0.0),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }

    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((tent_bed, InteractionTarget::Bed)),
        "only the bed resolving to the player's Area is offered"
    );
}

#[test]
fn menu_action_alone_starts_dialogue_but_does_not_collect_pickups_or_loot_corpses() {
    // Talk responds to Menu Action alone (Enter is its default secondary).
    let mut app = test_app();
    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
    // The Menu Action primary selects the highlighted topic,
    // and advances past the reply back to the topics.
    assert!(app.world().resource::<Dialogue>().text().is_none());
    press_key(&mut app, KeyCode::KeyE);
    assert!(app.world().resource::<Dialogue>().text().is_some());
    press_key(&mut app, KeyCode::KeyE);
    assert!(app.world().resource::<Dialogue>().text().is_none());

    // A ground pickup needs the Interact binding, not Menu Action alone.
    let mut app = test_app();
    let pickup = app
        .world_mut()
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 2,
            },
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id();
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        0
    );
    assert!(app.world().get_entity(pickup).is_ok());
    press_interact(&mut app);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        2
    );
    assert!(app.world().get_entity(pickup).is_err());

    // A corpse needs the Interact binding, not Menu Action alone.
    let mut app = test_app();
    app.world_mut().spawn((
        Name::new("Ice worm"),
        Transform::from_xyz(0.0, 0.0, -2.0),
        CorpseLoot::new(ItemKind::WormMeat, Area::Surface),
        Dead,
    ));
    press_key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<LootTarget>().0.is_none());
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
    press_interact(&mut app);
    assert!(app.world().resource::<LootTarget>().0.is_some());
}

#[test]
fn reachable_crafting_stations_require_the_interact_key_to_open() {
    for kind in [RecipeStation::CookingPot, RecipeStation::CraftingStation] {
        let mut app = test_app();
        let station = app
            .world_mut()
            .spawn((
                kind,
                Transform::from_xyz(0.0, INTERACT_HEIGHT, -(INTERACT_RANGE + 1.0)),
            ))
            .id();
        press_interact(&mut app);
        assert_eq!(app.world().resource::<Nearby>().0, None);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );

        app.world_mut()
            .get_mut::<Transform>(station)
            .expect("station position")
            .translation
            .z = -INTERACT_RANGE / 2.0;
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((station, InteractionTarget::Craft(kind)))
        );
        assert_eq!(app.world().resource::<ActiveCraftingStation>().0, None);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );

        press_interact(&mut app);
        assert_eq!(
            app.world().resource::<ActiveCraftingStation>().0,
            Some(station)
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Crafting
        );
    }
}

#[test]
fn the_player_can_collect_the_core_and_turn_it_in_at_the_first_meeting() {
    let mut app = test_app();
    let core = app
        .world_mut()
        .spawn((Target::Core, Transform::from_xyz(0.0, 0.45, -1.0)))
        .id();
    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));

    press_interact(&mut app);
    let world = app.world();
    let journal = world.resource::<QuestJournal>();
    assert!(journal.has_occurred(QuestAction::RecoveredCore));
    assert!(journal.expects(QuestAction::TalkedToNemi));
    assert!(!journal.beacon_powered());
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
        1
    );
    assert!(world.get_entity(core).is_err());
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(
            world
                .resource::<DialogueCatalog>()
                .notice_text(NoticeId::BeaconCoreRecoveredBeforeMeeting)
        )
    );

    press_interact(&mut app);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    press_key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<Dialogue>().is_open());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
    press_key(&mut app, KeyCode::Enter);
    let world = app.world();
    let journal = world.resource::<QuestJournal>();
    assert!(journal.has_occurred(QuestAction::TalkedToNemi));
    assert!(journal.is_complete(LAST_LIGHT));
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
        0
    );
    assert_nemi_reply(world, EARLY_CORE_RETURNED);
    assert_shown_text_teaches_rest(world);
}

fn shows_topic(app: &mut App, id: &str) -> bool {
    let world = app.world_mut();
    let mut texts = world.query::<&Text>();
    let label = &nemi_profile(world)
        .topic(id)
        .expect("a checked topic ID must exist in the Nemi profile")
        .label;
    texts.iter(world).any(|text| text.0 == *label)
}

fn nemi_profile(world: &World) -> &dialogue::Profile {
    world
        .resource::<DialogueCatalog>()
        .profile(NpcId::Nemi)
        .expect("Nemi's profile must be loaded")
}

fn assert_nemi_reply(world: &World, reached: Reached) {
    assert_reply(world, NpcId::Nemi, reached);
}

fn assert_teaches_rest_at_the_tent_cot(text: &str) {
    let lower = text.to_ascii_lowercase();
    assert!(
        lower.contains("cot") && lower.contains("starting tent"),
        "a successful beacon route must teach resting at the cot in the starting tent: {text}"
    );
}

fn assert_shown_text_teaches_rest(world: &World) {
    assert_teaches_rest_at_the_tent_cot(
        world
            .resource::<Dialogue>()
            .text()
            .expect("the shown reply text"),
    );
}

fn assert_shown_text_does_not_teach_rest(world: &World) {
    let text = world
        .resource::<Dialogue>()
        .text()
        .expect("the shown reply text");
    assert!(
        !text.to_ascii_lowercase().contains("starting tent"),
        "an unsuccessful beacon reply must not teach resting yet: {text}"
    );
}

#[test]
fn a_removed_turn_in_choice_does_not_redirect_enter_to_a_different_topic() {
    let mut app = test_app();
    let world = app.world_mut();
    world.spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::BeaconCore,
        1,
        crate::content::test_items()
    ));
    press_interact(&mut app);
    assert!(shows_topic(&mut app, RETURN_BEACON_CORE));

    assert!(app.world_mut().actor_data_mut::<Inventory>().consume_core());
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(!shows_topic(&mut app, RETURN_BEACON_CORE));
    assert!(shows_topic(&mut app, LAST_LIGHT));
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::ReturnedCore)
    );
}

#[test]
fn charm_gated_topic_cannot_be_chosen_below_requirement_and_succeeds_at_or_above() {
    let mut app = test_app();
    let catalog: DialogueCatalog = ron::from_str(
        r#"(profiles: [
        (id: nemi, name: "Traveller", topics: [
            (id: "persuade", label: "Tell me the truth", min_charm: Some(10), reply: Text("Fine, here is the truth.")),
            (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
        ]),
    ])"#,
    )
    .expect("the traveller profile with min_charm must parse");
    let world = app.world_mut();
    world.insert_resource(catalog);
    *world.actor_data_mut::<AttributeRanks>() =
        AttributeRanks::default().with_rank(AttributeId::Charm, 5);
    world.spawn((
        Speaker::new(NpcId::Nemi, Area::Surface, 0.35),
        Transform::from_xyz(0.0, 0.0, -2.0),
    ));

    press_interact(&mut app);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("route")
    );

    let world = app.world_mut();
    let gated_button = world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .find_map(|(text, parent)| {
            (text.0 == "[Charm 10] Tell me the truth").then_some(parent.parent())
        })
        .expect("the gated topic must render with its Charm requirement");
    world.trigger(crate::interaction::pointer_click(gated_button));
    app.update();
    assert!(app.world().resource::<Dialogue>().is_open());
    assert_eq!(app.world().resource::<Dialogue>().text(), None);

    let revision = app.world().resource::<Dialogue>().revision();
    app.world_mut().resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic("persuade".into())));
    app.update();
    assert_eq!(app.world().resource::<Dialogue>().text(), None);

    press_key(&mut app, KeyCode::ArrowUp);
    assert_eq!(app.world().resource::<Dialogue>().selected_topic(), None);

    *app.world_mut().actor_data_mut::<AttributeRanks>() =
        AttributeRanks::default().with_rank(AttributeId::Charm, 10);
    app.update();
    let world = app.world_mut();
    let gated_button = world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .find_map(|(text, parent)| {
            (text.0 == "[Charm 10] Tell me the truth").then_some(parent.parent())
        })
        .expect("the gated topic must still render at Charm 10");
    world.trigger(crate::interaction::pointer_click(gated_button));
    app.update();
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some("Fine, here is the truth.")
    );
}

fn label_is_shown(app: &mut App, label: &str) -> bool {
    let world = app.world_mut();
    let mut texts = world.query::<&Text>();
    texts.iter(world).any(|text| text.0 == label)
}

fn labelled_topic_button(app: &mut App, label: &str) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .find_map(|(text, parent)| (text.0 == label).then_some(parent.parent()))
}

const ALPHA: &str = "alpha";
const QUEST_LABEL: &str = "I can settle this your way";
const SECRET_LABEL: &str = "Ask about the side trail";
const SECRET_TEXT: &str = "The side trail keeps to the lee of the ridge.";
const SOLUTION_TEXT: &str = "Then we settle it that way. Done.";

/// The skill-gate fixture: a traveller whose quest topic is an alternative
/// solution to *Mycelium for the Workshop*, gated with the text topic on
/// rank two of the synthetic `alpha` perk.
fn skill_gate_app() -> (App, ContentId) {
    let mut app = test_app();
    let catalog: DialogueCatalog = ron::from_str(
        r#"(profiles: [
        (id: nemi, name: "Traveller", topics: [
            (id: "offer_solution", label: "I can settle this your way", requires_skill: Some((id: "alpha", minimum_rank: 2)),
                when: [Expects(ShowedTovanMycelium), HasItem(item: "mycelium", count: 1)],
                reply: Outcomes([(
                    id: "solution_accepted",
                    effects: [SellItem(item: "mycelium", count: 1), Record(ShowedTovanMycelium)],
                    text: "Then we settle it that way. Done.",
                )])),
            (id: "secret", label: "Ask about the side trail", requires_skill: Some((id: "alpha", minimum_rank: 2)), reply: Text("The side trail keeps to the lee of the ridge.")),
            (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
        ]),
    ])"#,
    )
    .expect("the traveller profile with skill-gated topics must parse");
    let world = app.world_mut();
    world.insert_resource(catalog);
    // Two samples, so a repeated solution could sell again.
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::Mycelium,
        2,
        crate::content::test_items()
    ));
    // Complete *The Last Light* so the beacon-gated mycelium objective
    // can start, then accept it: the fixture reply records the same
    // action the samples topic records.
    let mut journal = world.resource_mut::<QuestJournal>();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
        QuestAction::AcceptedTovanMycelium,
    ] {
        journal.record(action);
    }
    assert!(journal.expects(QuestAction::ShowedTovanMycelium));
    world.spawn((
        Speaker::new(NpcId::Nemi, Area::Surface, 0.35),
        Transform::from_xyz(0.0, 0.0, -2.0),
    ));
    (app, ContentId::new(ALPHA))
}

/// A rest draft proposing the second `alpha` rank over a confirmed first
/// rank, against a two-rank synthetic catalog so shipped tuning cannot
/// break the fixture in either direction. Returns the draft itself with
/// its proposed ranks, so a test can stage the draft in the world state
/// an interaction path could read before committing it.
fn proposed_second_alpha_rank(
    alpha: ContentId,
) -> (
    crate::attributes::AttributeAllocationDraft,
    crate::skills::SkillRanks,
) {
    use crate::{
        attributes::AttributeAllocationDraft,
        content::{
            ModifierPolicy, SkillBuilder, SkillModifierTarget, SkillsBuilder, test_modifier,
            test_requirement,
        },
        level::Level,
        skills::SkillRanks,
    };

    let rank = || {
        (
            vec![test_requirement(AttributeId::Strength, 5)],
            vec![test_modifier(
                SkillModifierTarget::MovementSpeed,
                "movement_speed",
                5,
            )],
        )
    };
    let skill_catalog = SkillsBuilder::new()
        .centre_link(ALPHA)
        .modifier_group(
            "movement_speed",
            SkillModifierTarget::MovementSpeed,
            ModifierPolicy::Additive,
        )
        .skill(
            SkillBuilder::new(ALPHA)
                .rank(rank().0, rank().1)
                .rank(rank().0, rank().1),
        )
        .build_validated();
    let mut draft = AttributeAllocationDraft::new_with_skills(
        AttributeRanks::default().with_rank(AttributeId::Strength, 5),
        0,
        SkillRanks::default().with_rank(alpha, 1),
        Level::new(4).expect("level four exists"),
        1,
        0,
        &skill_catalog,
    )
    .expect("the draft starts from a legal build");
    draft
        .buy_skill(&skill_catalog, alpha)
        .expect("the second rank is affordable in the draft");
    assert_eq!(draft.proposed_skill_rank(alpha), 2);
    let proposed = draft.proposed_skills();
    (draft, proposed)
}

/// Stage `draft` as the opened sleep-allocation draft in the world, so a
/// draft-proposal assertion exercises state an interaction path could
/// read instead of a value nothing was handed.
fn stage_open_draft(app: &mut App, draft: crate::attributes::AttributeAllocationDraft) {
    use crate::ui::sleep_allocation::{SleepAllocation, SleepChoice};

    let mut allocation = SleepAllocation::default();
    allocation.open(SleepChoice::SleepAndSave, draft);
    app.world_mut().insert_resource(allocation);
}

/// Stage an opened draft proposing the qualifying `alpha` rank, confirm
/// the staged draft really proposes it, and check the offered target is
/// still `expected`. Returns the draft's proposed ranks for committing.
fn stage_draft_and_assert_still_hidden(
    app: &mut App,
    alpha: ContentId,
    expected: Option<(Entity, InteractionTarget)>,
) -> crate::skills::SkillRanks {
    use crate::ui::sleep_allocation::SleepAllocation;

    let (draft, proposed) = proposed_second_alpha_rank(alpha);
    stage_open_draft(app, draft);
    app.update();
    assert_eq!(
        app.world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("the staged draft is open")
            .proposed_skill_rank(alpha),
        2,
        "the staged draft proposes the qualifying rank"
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        expected,
        "a draft proposal unlocks nothing"
    );
    proposed
}

fn set_confirmed_skills(app: &mut App, ranks: crate::skills::SkillRanks) {
    *app.world_mut()
        .actor_data_mut::<crate::skills::SkillRanks>() = ranks;
    app.update();
}

fn assert_skill_gated_topics_hidden(app: &mut App) {
    assert!(
        !label_is_shown(app, QUEST_LABEL) && !label_is_shown(app, SECRET_LABEL),
        "gated topics stay hidden below the confirmed minimum rank"
    );
}

/// Inject a pointer choice for the quest topic at the shown revision,
/// as a click landing after its row has disappeared would.
fn stale_quest_choice(app: &mut App) {
    let revision = app.world().resource::<Dialogue>().revision();
    app.world_mut().resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic("offer_solution".into())));
    app.update();
}

#[test]
fn skill_gated_topics_hide_below_the_confirmed_rank_and_reveal_on_commit() {
    use crate::skills::SkillRanks;

    let (mut app, alpha) = skill_gate_app();

    press_interact(&mut app);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("route"),
        "hidden gated topics are never the opening selection"
    );
    assert_skill_gated_topics_hidden(&mut app);

    // A stale pointer choice for the hidden quest topic, and a forced
    // keyboard selection of the hidden text topic, invoke nothing.
    stale_quest_choice(&mut app);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(TOVANS_MYCELIUM)
    );
    assert_eq!(app.world().actor_data::<Scrip>().get(), 0);

    app.world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some("secret".to_owned()));
    press_key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(app.world().resource::<Dialogue>().is_open());

    // Keyboard navigation cycles only between the visible topic and Goodbye.
    app.world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some("route".to_owned()));
    press_key(&mut app, KeyCode::ArrowDown);
    assert_eq!(app.world().resource::<Dialogue>().selected_topic(), None);
    press_key(&mut app, KeyCode::ArrowDown);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("route")
    );

    // A committed lower rank still hides both gated topics.
    set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
    assert_skill_gated_topics_hidden(&mut app);

    // Proposing the second rank in a rest draft changes nothing: only a
    // commit writes confirmed ranks for dialogue to read.
    let (draft, proposed) = proposed_second_alpha_rank(alpha);
    stage_open_draft(&mut app, draft);
    app.update();
    assert_skill_gated_topics_hidden(&mut app);

    // Committing the proposed ranks reveals both topics mid-conversation.
    set_confirmed_skills(&mut app, proposed);
    assert!(
        label_is_shown(&mut app, SECRET_LABEL) && label_is_shown(&mut app, QUEST_LABEL),
        "the confirmed minimum rank reveals gated topics"
    );

    // Keyboard selection reaches the text topic and reads its reply.
    press_key(&mut app, KeyCode::ArrowUp);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("secret")
    );
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(app.world().resource::<Dialogue>().text(), Some(SECRET_TEXT));
    press_key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<Dialogue>().text().is_none());

    // Pointer selection accepts the quest solution exactly once.
    let button =
        labelled_topic_button(&mut app, QUEST_LABEL).expect("the revealed quest topic renders");
    app.world_mut()
        .trigger(crate::interaction::pointer_click(button));
    app.update();
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(SOLUTION_TEXT)
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(TOVANS_MYCELIUM)
    );
    let sale = item_prices(
        crate::content::test_items(),
        ItemKind::Mycelium,
        *app.world()
            .actor_data::<crate::attributes::PriceMultiplier>(),
    )
    .expect("Mycelium is tradable")
    .sell;
    assert_eq!(app.world().actor_data::<Scrip>().get(), sale);
    press_key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(
        !label_is_shown(&mut app, QUEST_LABEL),
        "the completed solution topic disappears"
    );

    stale_quest_choice(&mut app);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert_eq!(
        app.world().actor_data::<Scrip>().get(),
        sale,
        "a stale repeat must not invoke the reply again"
    );

    // Loading an earlier build hides the text topic again.
    set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
    assert_skill_gated_topics_hidden(&mut app);

    press_key(&mut app, KeyCode::Escape);
    assert!(!app.world().resource::<Dialogue>().is_open());
}

#[test]
fn skill_inspect_hides_below_the_confirmed_rank_and_yields_to_the_default_action() {
    use crate::skills::{HasSkill, SkillRanks};

    let mut app = test_app();
    let alpha = ContentId::new(ALPHA);
    let site = SkillInspect {
        area: Area::Surface,
        height: 0.0,
        label: "Inspect the crate",
        requires: HasSkill {
            id: alpha,
            minimum_rank: 2,
        },
        notice: NoticeId::BeaconSocketEmpty,
    };
    let chest = app
        .world_mut()
        .spawn((ChestId::Lamp, site, Transform::from_xyz(0.0, 0.0, -2.0)))
        .id();
    let nearby = |app: &App| app.world().resource::<Nearby>().0;
    let default = Some((chest, InteractionTarget::Chest(ChestId::Lamp)));
    let inspect = Some((chest, InteractionTarget::Inspect));
    // A stale prompt cannot survive an ordinary update, because
    // `find_target` recomputes `Nearby` first, so drive `interact`
    // directly with the forced prompt: the execution recheck it shares
    // with the offering side must still refuse it.
    let force_stale_inspect = |app: &mut App| {
        app.world_mut().resource_mut::<Nearby>().0 = inspect;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        super::run_interact_once(app.world_mut());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert!(
            app.world().resource::<Dialogue>().text().is_none(),
            "a stale inspect request must show no clue"
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing,
            "a stale inspect request must not reach the default action"
        );
        assert_eq!(app.world().resource::<ActiveChest>().0, None);
    };

    // Without the rank the default action is offered, and a stale inspect
    // request cannot be forced through execution.
    settle(&mut app);
    assert_eq!(nearby(&app), default);
    force_stale_inspect(&mut app);

    // A committed lower rank and a draft proposing the qualifying rank
    // change nothing: only confirmed ranks are read.
    set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
    assert_eq!(nearby(&app), default);
    let proposed = stage_draft_and_assert_still_hidden(&mut app, alpha, default);

    // Committing the qualifying rank offers the inspection instead.
    set_confirmed_skills(&mut app, proposed.clone());
    assert_eq!(nearby(&app), inspect);
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world().resource::<Dialogue>().text().is_none(),
        "Menu Action alone must not execute a world inspection"
    );
    assert_eq!(nearby(&app), inspect);

    // Ordinary reach rules apply: out of range and behind a wall the
    // inspection is not offered, and returning restores it.
    app.world_mut()
        .get_mut::<Transform>(chest)
        .expect("chest position")
        .translation
        .z = -(INTERACT_RANGE + 2.0);
    settle(&mut app);
    assert_eq!(nearby(&app), None);
    app.world_mut()
        .get_mut::<Transform>(chest)
        .expect("chest position")
        .translation
        .z = -2.0;
    settle(&mut app);
    assert_eq!(nearby(&app), inspect);
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 3.0, 0.2),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id();
    settle(&mut app);
    assert_eq!(nearby(&app), None, "a wall hides the inspection");
    app.world_mut().despawn(wall);
    settle(&mut app);
    assert_eq!(nearby(&app), inspect);

    // Ordinary Area rules apply: a site authored for another Area hides
    // the inspection while the default remains.
    app.world_mut()
        .get_mut::<SkillInspect>(chest)
        .expect("the inspection site")
        .area = Area::OldRelay;
    settle(&mut app);
    assert_eq!(nearby(&app), default);
    app.world_mut()
        .get_mut::<SkillInspect>(chest)
        .expect("the inspection site")
        .area = Area::Surface;
    settle(&mut app);
    assert_eq!(nearby(&app), inspect);

    // Losing eligibility, as on loading an earlier checkpoint, hides the
    // inspection and a stale request still cannot force it.
    set_confirmed_skills(&mut app, SkillRanks::default().with_rank(alpha, 1));
    assert_eq!(nearby(&app), default);
    force_stale_inspect(&mut app);
    set_confirmed_skills(&mut app, proposed);
    assert_eq!(nearby(&app), inspect);

    // Pointer input through a mouse Interact binding executes the same
    // inspection as the keyboard, records no quest progress, and is
    // consumed so the default action resumes.
    app.world_mut()
        .resource_mut::<Keybinds>()
        .assign(
            Control::Interact,
            KeybindSlot::Secondary,
            Binding::Mouse(MouseButton::Middle),
        )
        .expect("the pointer binding assigns");
    let journal_revision = app.world().resource::<QuestJournal>().revision();
    let batteries = app
        .world()
        .actor_data::<Inventory>()
        .count(ItemKind::Battery);
    press_pointer(&mut app);
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(
            app.world()
                .resource::<DialogueCatalog>()
                .notice_text(NoticeId::BeaconSocketEmpty)
        )
    );
    assert_eq!(
        app.world().resource::<QuestJournal>().revision(),
        journal_revision,
        "inspecting records no quest progress"
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        batteries,
        "inspecting grants no items"
    );
    assert!(app.world().get::<SkillInspect>(chest).is_none());
    press_interact(&mut app);
    settle(&mut app);
    assert_eq!(nearby(&app), default);

    // Repeating the inspection cannot be forced, and the default action
    // then opens the chest through the keyboard as before.
    force_stale_inspect(&mut app);
    press_interact(&mut app);
    assert_eq!(app.world().resource::<ActiveChest>().0, Some(chest));
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Storage
    );
}

#[test]
fn skill_inspect_references_validate_against_the_catalog() {
    use crate::skills::HasSkill;

    let catalog = crate::content::test_skills();
    let definition = catalog
        .get(crate::dungeon::HATCH_INSPECT.requires.id)
        .expect("the shipped hatch inspection names a catalog perk");
    let max_rank = u8::try_from(definition.max_rank()).expect("shipped rank counts fit in u8");
    assert_eq!(
        crate::dungeon::validate_skill_inspects(catalog),
        Ok(()),
        "the shipped hatch inspection validates"
    );
    let cases: Vec<(&str, HasSkill)> = vec![
        (
            "an unknown perk",
            HasSkill {
                id: ContentId::new("missing_perk"),
                minimum_rank: 1,
            },
        ),
        (
            "a zero minimum",
            HasSkill {
                id: definition.id,
                minimum_rank: 0,
            },
        ),
        (
            "a minimum above the cap",
            HasSkill {
                id: definition.id,
                minimum_rank: max_rank.saturating_add(1),
            },
        ),
    ];
    for (case, requirement) in cases {
        let mut site = crate::dungeon::HATCH_INSPECT;
        site.requires = requirement;
        let error = site.validate(catalog).expect_err(case);
        assert!(
            error.contains(site.label),
            "{case} must name the inspection: {error}"
        );
    }
}

#[test]
fn a_catalogue_only_speaker_repeats_replies_through_mouse_and_keyboard() {
    let mut app = test_app();
    let catalog: DialogueCatalog = ron::from_str(
        r#"(profiles: [
        (id: nemi, name: "Traveller", topics: [
            (id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps.")),
        ]),
    ])"#,
    )
    .expect("the traveller profile must parse");
    let world = app.world_mut();
    world.insert_resource(catalog);
    world.spawn((
        Speaker::new(NpcId::Nemi, Area::Surface, 0.35),
        Transform::from_xyz(0.0, 0.0, -2.0),
    ));

    press_interact(&mut app);
    let world = app.world_mut();
    let button = world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .find_map(|(text, parent)| (text.0 == "Ask about the route").then_some(parent.parent()))
        .expect("the authored topic must render as a button");
    app.update();
    let world = app.world_mut();
    assert!(
        world.get_entity(button).is_ok(),
        "an idle topic list must preserve its buttons between mouse press and release"
    );
    world.trigger(crate::interaction::pointer_click(button));
    app.update();
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some("Follow the blue lamps.")
    );
    press_interact(&mut app);
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some("Follow the blue lamps.")
    );
    press_interact(&mut app);
    press_key(&mut app, KeyCode::KeyS);
    press_key(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
}

#[test]
fn an_old_choice_cannot_turn_in_the_core_in_a_new_conversation() {
    let mut app = test_app();
    let world = app.world_mut();
    let speaker = world
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)))
        .id();
    let mut journal = world.resource_mut::<QuestJournal>();
    journal.record(QuestAction::RecoveredCore);
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::BeaconCore,
        1,
        crate::content::test_items()
    ));

    press_interact(&mut app);
    let revision = app.world().resource::<Dialogue>().revision();
    press_key(&mut app, KeyCode::Escape);
    press_interact(&mut app);
    let world = app.world_mut();
    world.resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic(RETURN_BEACON_CORE.into())));
    app.update();
    assert!(app.world().resource::<Dialogue>().is_open());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );

    let world = app.world_mut();
    let revision = world.resource::<Dialogue>().revision();
    world.resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic(RETURN_BEACON_CORE.into())));
    world.despawn(speaker);
    app.update();
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::BeaconCore),
        1
    );
}

#[test]
fn each_chest_keeps_its_own_contents_and_does_not_restock_on_reopen() {
    let mut app = test_app();
    let world = app.world_mut();
    let lamp = world
        .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)))
        .id();
    let gear = world
        .spawn((ChestId::Gear, Transform::from_xyz(0.0, 0.0, -2.0)))
        .id();
    let click = |app: &mut App, action| {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &StorageAction)>()
            .iter(world)
            .find(|(_, current)| **current == action)
            .expect("storage action")
            .0;
        world.trigger(crate::interaction::pointer_click(button));
        world.flush();
    };
    press_interact(&mut app);
    assert_eq!(app.world().resource::<ActiveChest>().0, Some(lamp));
    let item = ItemKind::Battery;
    let key = app
        .world()
        .resource::<ChestStorage>()
        .get(ChestId::Lamp)
        .entries_of(item)
        .next()
        .expect("lamp chest batteries")
        .key;
    let take = StorageAction::Transfer(
        StorageRow::Entry(StorageSide::Chest, item, key),
        TransferAmount::Stack,
    );
    click(&mut app, take);
    // The old button can still be clicked before the next UI refresh.
    click(&mut app, take);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        2
    );
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::Battery),
        0
    );
    click(&mut app, StorageAction::Close);
    app.update();
    assert_eq!(app.world().resource::<ActiveChest>().0, None);
    press_interact(&mut app);
    let world = app.world_mut();
    assert!(
        !world
            .query::<&StorageAction>()
            .iter(world)
            .any(|action| *action == take)
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        2
    );
    click(&mut app, StorageAction::Close);
    app.update();

    app.world_mut()
        .get_mut::<Transform>(lamp)
        .expect("lamp position")
        .translation
        .z = -4.0;
    press_interact(&mut app);
    assert_eq!(app.world().resource::<ActiveChest>().0, Some(gear));
    let key = app
        .world()
        .actor_data::<Inventory>()
        .entries_of(item)
        .next()
        .expect("backpack batteries")
        .key;
    let store = StorageAction::Transfer(
        StorageRow::Entry(StorageSide::Backpack, item, key),
        TransferAmount::One,
    );
    click(&mut app, store);
    let storage = app.world().resource::<ChestStorage>();
    assert_eq!(storage.get(ChestId::Gear).count(ItemKind::Battery), 1);
    assert_eq!(storage.get(ChestId::Gear).count(ItemKind::FieldHelmet), 1);
    assert_eq!(storage.get(ChestId::Lamp).count(ItemKind::Battery), 0);
}

#[test]
fn chest_rows_keep_identical_items_separate_and_transfer_the_chosen_pistol() {
    let mut app = test_app();
    let world = app.world_mut();
    world.spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
    let item = ItemKind::ScatterPistol;
    let material = ItemKind::Mycelium;
    let items = crate::content::test_items();
    let mut storage = world.resource_mut::<ChestStorage>();
    let chest = storage.get_mut(ChestId::Lamp);
    assert!(chest.deposit(item, 2, 1, items));
    assert!(chest.add(material, 2, items));
    let loaded = chest
        .entries_of(item)
        .find(|entry| entry.loaded())
        .expect("loaded pistol")
        .key;
    let empty = chest
        .entries_of(item)
        .find(|entry| !entry.loaded())
        .expect("empty pistol")
        .key;
    let stack = chest
        .entries_of(material)
        .next()
        .expect("mycelium stack")
        .key;

    let button = |world: &mut World, row, amount| {
        world
            .query::<(Entity, &StorageAction)>()
            .iter(world)
            .find_map(|(entity, &action)| {
                (action == StorageAction::Transfer(row, amount)).then_some(entity)
            })
    };
    let click = |world: &mut World, entity| {
        world.trigger(pointer_click(entity));
        world.flush();
    };
    let chest_row = |item, key| StorageRow::Entry(StorageSide::Chest, item, key);
    press_interact(&mut app);
    let world = app.world_mut();
    let take_loaded =
        button(world, chest_row(item, loaded), TransferAmount::One).expect("loaded chest row");
    let take_empty =
        button(world, chest_row(item, empty), TransferAmount::One).expect("empty chest row");
    assert_ne!(take_loaded, take_empty);
    assert!(button(world, chest_row(item, loaded), TransferAmount::Stack).is_none());
    assert!(button(world, chest_row(item, empty), TransferAmount::Stack).is_none());
    assert!(button(world, chest_row(material, stack), TransferAmount::Stack).is_some());

    click(world, take_empty);
    click(world, take_empty);
    app.update();
    let world = app.world_mut();
    assert_eq!(
        button(world, chest_row(item, loaded), TransferAmount::One),
        Some(take_loaded)
    );
    assert!(world.get_entity(take_empty).is_err());
    let bag = world.actor_data::<Inventory>();
    assert_eq!(bag.loaded_count(item), 0);
    let key = bag.entries_of(item).next().expect("withdrawn pistol").key;
    let store = button(
        world,
        StorageRow::Entry(StorageSide::Backpack, item, key),
        TransferAmount::One,
    )
    .expect("pistol backpack row");
    click(world, store);
    let chest = world.resource::<ChestStorage>().get(ChestId::Lamp);
    assert_eq!(chest.count(item), 2);
    assert!(
        chest
            .entry(loaded)
            .expect("original loaded pistol")
            .loaded()
    );
    assert!(chest.entry(empty).is_none());
    assert_eq!(chest.entry(stack).expect("untouched stack").quantity(), 2);
}

#[test]
fn weapon_rack_only_accepts_weapons_and_holds_one_per_slot() {
    use crate::storage::{WeaponRack, WeaponRackStorage};

    let mut app = test_app();
    let world = app.world_mut();
    world.spawn((WeaponRack, Transform::from_xyz(0.0, 0.0, -1.0)));
    {
        let mut inventory = world.actor_data_mut::<Inventory>();
        assert!(inventory.add(ItemKind::Battery, 1, crate::content::test_items()));
        assert!(inventory.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
        assert!(inventory.add(ItemKind::Trident, 1, crate::content::test_items()));
        assert!(inventory.add(ItemKind::Shortsword, 1, crate::content::test_items()));
    }
    let click = |app: &mut App, action| {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &StorageAction)>()
            .iter(world)
            .find(|(_, current)| **current == action)
            .expect("storage action")
            .0;
        world.trigger(crate::interaction::pointer_click(button));
        world.flush();
    };
    let store = |app: &App, item| {
        let key = app
            .world()
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("backpack item")
            .key;
        StorageAction::Transfer(
            StorageRow::Entry(StorageSide::Backpack, item, key),
            TransferAmount::One,
        )
    };

    press_interact(&mut app);
    assert!(app.world().resource::<ActiveRack>().0.is_some());
    let battery = store(&app, ItemKind::Battery);
    let spear = store(&app, ItemKind::FieldSpear);
    let trident = store(&app, ItemKind::Trident);
    let sword = store(&app, ItemKind::Shortsword);
    click(&mut app, battery);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        1,
        "a non-weapon must stay in the backpack"
    );
    assert!(
        app.world()
            .resource::<WeaponRackStorage>()
            .slots
            .iter()
            .all(Option::is_none)
    );

    click(&mut app, spear);
    click(&mut app, trident);
    assert_eq!(
        app.world().resource::<WeaponRackStorage>().slots,
        [Some(ItemKind::FieldSpear), Some(ItemKind::Trident)]
    );
    click(&mut app, sword);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Shortsword),
        1,
        "a third weapon must stay in the backpack while both slots are full"
    );

    app.update();
    click(
        &mut app,
        StorageAction::Transfer(
            StorageRow::Rack(0, ItemKind::FieldSpear),
            TransferAmount::One,
        ),
    );
    assert_eq!(
        app.world().resource::<WeaponRackStorage>().slots,
        [None, Some(ItemKind::Trident)]
    );
    click(&mut app, sword);
    assert_eq!(
        app.world().resource::<WeaponRackStorage>().slots,
        [Some(ItemKind::Shortsword), Some(ItemKind::Trident)]
    );
    click(&mut app, StorageAction::Close);
    app.update();
    assert_eq!(app.world().resource::<ActiveRack>().0, None);
}

#[test]
fn storage_keyboard_navigation_moves_between_panes_and_transfers_one() {
    let mut app = test_app();
    let items = crate::content::test_items();
    app.world_mut()
        .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
    {
        let mut chest = app.world_mut().resource_mut::<ChestStorage>();
        let lamp = chest.get_mut(ChestId::Lamp);
        *lamp = Inventory::default();
        assert!(lamp.add(ItemKind::Mycelium, 2, items));
        assert!(lamp.add(ItemKind::Scrap, 1, items));
    }
    {
        let mut bag = app.world_mut().actor_data_mut::<Inventory>();
        assert!(bag.add(ItemKind::WormMeat, 3, items));
        assert!(bag.add(ItemKind::FieldSpear, 1, items));
    }
    let rows = |inventory: &Inventory, side: StorageSide| {
        inventory
            .entries()
            .map(|entry| StorageRow::Entry(side, entry.item, entry.key))
            .collect::<Vec<_>>()
    };
    let chest_rows = |app: &App| {
        rows(
            app.world().resource::<ChestStorage>().get(ChestId::Lamp),
            StorageSide::Chest,
        )
    };
    let backpack_rows =
        |app: &App| rows(app.world().actor_data::<Inventory>(), StorageSide::Backpack);
    let selected = |app: &App| app.world().resource::<StorageUiState>().selected();

    press_interact(&mut app);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Storage
    );
    let chest = chest_rows(&app);
    assert_eq!(chest.len(), 2);
    // Opening focuses the first container row.
    assert_eq!(selected(&app), Some(chest[0]));

    press_key(&mut app, KeyCode::KeyS);
    assert_eq!(selected(&app), Some(chest[1]));
    // Movement wraps at both ends of the container list.
    press_key(&mut app, KeyCode::KeyS);
    assert_eq!(selected(&app), Some(chest[0]));
    press_key(&mut app, KeyCode::KeyW);
    assert_eq!(selected(&app), Some(chest[1]));

    // Menu Action takes one from the focused container row; its last
    // unit leaves focus on the row that took its place.
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::Scrap),
        0
    );
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
        1
    );
    let chest = chest_rows(&app);
    assert_eq!(selected(&app), Some(chest[0]));

    // A stack row keeps focus while units remain.
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::Mycelium),
        1
    );
    assert_eq!(selected(&app), Some(chest[0]));

    // Left moves to the backpack's first row, right back to the chest.
    press_key(&mut app, KeyCode::KeyA);
    assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
    press_key(&mut app, KeyCode::KeyD);
    assert_eq!(selected(&app), Some(chest[0]));

    // Taking the container's last item falls back to the backpack,
    // where Menu Action stores one of the focused row back.
    press_key(&mut app, KeyCode::Enter);
    assert!(chest_rows(&app).is_empty());
    assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
    let stored = selected(&app).expect("focused backpack row").item();
    let carried = app.world().actor_data::<Inventory>().count(stored);
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(stored),
        carried - 1
    );
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(stored),
        1
    );
    assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
}

#[test]
fn storage_hover_and_click_focus_the_row_without_overriding_keyboard_selection() {
    let mut app = test_app();
    let items = crate::content::test_items();
    app.world_mut()
        .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
    {
        let mut chest = app.world_mut().resource_mut::<ChestStorage>();
        let lamp = chest.get_mut(ChestId::Lamp);
        *lamp = Inventory::default();
        assert!(lamp.add(ItemKind::Mycelium, 2, items));
        assert!(lamp.add(ItemKind::Scrap, 1, items));
    }
    {
        let mut bag = app.world_mut().actor_data_mut::<Inventory>();
        assert!(bag.add(ItemKind::WormMeat, 3, items));
    }
    let chest_row = |app: &App, index: usize| {
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .entries()
            .nth(index)
            .map(|entry| StorageRow::Entry(StorageSide::Chest, entry.item, entry.key))
            .expect("chest row")
    };
    let selected = |app: &App| app.world().resource::<StorageUiState>().selected();
    let button = |app: &mut App, row: StorageRow, amount: TransferAmount| {
        let world = app.world_mut();
        world
            .query::<(Entity, &StorageAction)>()
            .iter(world)
            .find_map(|(entity, &action)| {
                (action == StorageAction::Transfer(row, amount)).then_some(entity)
            })
            .expect("storage button")
    };

    press_interact(&mut app);
    let second = chest_row(&app, 1);
    let second_button = button(&mut app, second, TransferAmount::One);
    app.world_mut()
        .entity_mut(second_button)
        .insert(bevy::picking::hover::PickingInteraction::Hovered);
    crate::ui::menu_ui::move_pointer(&mut app, second_button);
    app.update();
    assert_eq!(selected(&app), Some(second));

    // Moving with the keyboard wraps to the first row and a stationary
    // pointer over the second row does not steal the focus back.
    press_key(&mut app, KeyCode::KeyW);
    assert_eq!(selected(&app), Some(chest_row(&app, 0)));

    // Clicking a backpack row focuses it and stores one.
    let backpack_row = {
        let bag = app.world().actor_data::<Inventory>();
        let entry = bag.entries().next().expect("backpack row");
        StorageRow::Entry(StorageSide::Backpack, entry.item, entry.key)
    };
    let store_button = button(&mut app, backpack_row, TransferAmount::One);
    app.world_mut().trigger(pointer_click(store_button));
    app.update();
    assert_eq!(selected(&app), Some(backpack_row));
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::WormMeat),
        2
    );
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::WormMeat),
        1
    );
}

#[test]
fn storage_hover_does_not_steal_focus_when_the_hovered_row_leaves_the_list() {
    let mut app = test_app();
    let items = crate::content::test_items();
    app.world_mut()
        .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
    {
        let mut chest = app.world_mut().resource_mut::<ChestStorage>();
        let lamp = chest.get_mut(ChestId::Lamp);
        *lamp = Inventory::default();
        assert!(lamp.add(ItemKind::Mycelium, 2, items));
        assert!(lamp.add(ItemKind::Scrap, 1, items));
        assert!(lamp.add(ItemKind::MethanePouch, 1, items));
    }
    let chest_row = |app: &App, index: usize| {
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .entries()
            .nth(index)
            .map(|entry| StorageRow::Entry(StorageSide::Chest, entry.item, entry.key))
            .expect("chest row")
    };
    let selected = |app: &App| app.world().resource::<StorageUiState>().selected();
    let button = |app: &mut App, row: StorageRow| {
        let world = app.world_mut();
        world
            .query::<(Entity, &StorageAction)>()
            .iter(world)
            .find_map(|(entity, &action)| {
                (action == StorageAction::Transfer(row, TransferAmount::One)).then_some(entity)
            })
            .expect("storage button")
    };

    press_interact(&mut app);
    let first = chest_row(&app, 0);
    let second = chest_row(&app, 1);
    let third = chest_row(&app, 2);
    let second_button = button(&mut app, second);
    app.world_mut()
        .entity_mut(second_button)
        .insert(bevy::picking::hover::PickingInteraction::Hovered);
    crate::ui::menu_ui::move_pointer(&mut app, second_button);
    app.update();
    assert_eq!(selected(&app), Some(second));

    // The hovered row leaves the container and the first row's button
    // is the one under the stationary pointer now. Reconciliation
    // lands focus on the row taking the second row's place, and the
    // row under the pointer must not steal it.
    let second_key = {
        let chest = app.world().resource::<ChestStorage>();
        chest
            .get(ChestId::Lamp)
            .entries_of(ItemKind::Scrap)
            .next()
            .expect("scrap row")
            .key
    };
    app.world_mut()
        .resource_mut::<ChestStorage>()
        .get_mut(ChestId::Lamp)
        .take_entry(second_key, 1)
        .expect("scrap entry");
    let first_button = button(&mut app, first);
    app.world_mut()
        .entity_mut(first_button)
        .insert(bevy::picking::hover::PickingInteraction::Hovered);
    app.update();
    app.update();
    assert_eq!(selected(&app), Some(third));
}

#[test]
fn corpse_selection_checks_sight_and_reach_and_looting_rejects_the_wrong_area() {
    let mut app = test_app();
    let corpse = app
        .world_mut()
        .spawn((
            Name::new("Ice worm"),
            Transform::from_xyz(0.0, 0.0, -2.0),
            CorpseLoot::new(ItemKind::WormMeat, Area::Surface),
        ))
        .id();

    press_interact(&mut app);
    assert!(app.world().resource::<Nearby>().0.is_none());

    app.world_mut().entity_mut(corpse).insert(Dead);
    app.world_mut()
        .get_mut::<CorpseLoot>(corpse)
        .expect("loot")
        .area = Area::OldRelay;
    press_interact(&mut app);
    assert!(app.world().resource::<LootTarget>().0.is_none());

    app.world_mut()
        .get_mut::<CorpseLoot>(corpse)
        .expect("loot")
        .area = Area::Surface;
    app.world_mut()
        .get_mut::<Transform>(corpse)
        .expect("position")
        .translation
        .z = -4.0;
    press_interact(&mut app);
    assert!(app.world().resource::<Nearby>().0.is_none());

    app.world_mut()
        .get_mut::<Transform>(corpse)
        .expect("position")
        .translation
        .z = -2.0;
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 3.0, 0.2),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    press_interact(&mut app);
    assert!(app.world().resource::<Nearby>().0.is_none());

    app.world_mut().despawn(wall);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((corpse, InteractionTarget::Corpse))
    );
}

#[test]
fn loot_panel_transfers_stacks_and_fades_only_after_the_last_stack() {
    use crate::{combat::LootedCorpseFade, interaction::pointer_click, ui::loot_ui::LootAction};

    let mut app = test_app();
    let click = |app: &mut App, action| {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &LootAction)>()
            .iter(world)
            .find(|(_, current)| **current == action)
            .expect("loot action")
            .0;
        world.trigger(pointer_click(button));
    };

    let empty_corpse = app
        .world_mut()
        .spawn((
            Dead,
            Name::new("Empty corpse"),
            Transform::from_xyz(0.0, 0.0, -2.0),
            CorpseLoot::empty(Area::Surface),
        ))
        .id();
    app.update();
    assert!(
        app.world().resource::<Nearby>().0.is_none(),
        "zero-stack corpse must not offer an interaction prompt"
    );
    app.world_mut().despawn(empty_corpse);

    let corpse = app
        .world_mut()
        .spawn((
            Dead,
            Name::new("Multi-stack corpse"),
            Transform::from_xyz(0.0, 0.0, -2.0),
            CorpseLoot {
                stacks: vec![
                    Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 2,
                    },
                    Pickup {
                        item: ItemKind::RoachMeat,
                        quantity: 1,
                    },
                ],
                area: Area::Surface,
            },
        ))
        .id();

    press_interact(&mut app);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Looting
    );
    click(&mut app, LootAction::Close);
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::WormMeat),
        0
    );

    // A full stack must leave the loot available for a later attempt.
    press_interact(&mut app);
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::WormMeat,
        u32::MAX,
        crate::content::test_items()
    ));
    click(&mut app, LootAction::Take(0));
    assert!(
        !app.world()
            .get::<CorpseLoot>(corpse)
            .expect("loot")
            .is_empty()
    );
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .remove(ItemKind::WormMeat, u32::MAX)
    );

    // Taking the first stack leaves the corpse lootable and not fading.
    click(&mut app, LootAction::Take(0));
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::WormMeat),
        2
    );
    assert!(
        app.world().get::<LootedCorpseFade>(corpse).is_none(),
        "corpse with remaining loot must not start fading"
    );
    click(&mut app, LootAction::Close);
    app.update();

    press_interact(&mut app);
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((corpse, InteractionTarget::Corpse)),
        "closing with remaining loot must leave the corpse lootable"
    );
    click(&mut app, LootAction::Take(0));
    app.world_mut().flush();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::RoachMeat),
        1
    );
    assert!(
        app.world()
            .get::<CorpseLoot>(corpse)
            .expect("corpse remains")
            .is_empty()
    );
    assert!(
        app.world().get::<LootedCorpseFade>(corpse).is_some(),
        "taking the last stack must start the fade"
    );
    click(&mut app, LootAction::Close);
    app.update();
    press_interact(&mut app);
    assert!(app.world().resource::<Nearby>().0.is_none());
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::RoachMeat),
        1
    );
}

#[test]
fn dead_tovan_leaves_no_interaction_or_trade_before_or_after_unlock() {
    use crate::content::NpcId;
    use crate::quest::{TOVANS_MYCELIUM, test_relay_journal};

    let mut app = test_app();
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record(QuestAction::ReportedArchiveHushcap);
    journal.record(QuestAction::DefeatedFiveCavernHushcaps);
    journal.record(QuestAction::CaravanArrived);
    app.insert_resource(journal);
    let world = app.world_mut();
    for id in NpcId::CARAVAN.into_iter().filter(|id| *id != NpcId::Tovan) {
        world.spawn((id, Dead));
    }
    world.spawn((
        NpcId::Tovan,
        Speaker::new(NpcId::Tovan, Area::Surface, 1.0),
        crate::crossing::tovan_merchant(),
        Dead,
        Transform::from_xyz(0.0, 0.0, -1.0),
    ));
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::Mycelium,
        5,
        crate::content::test_items()
    ));
    app.update();
    assert!(app.world().resource::<Nearby>().0.is_none());
    press_interact(&mut app);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(TOVANS_MYCELIUM)
    );

    app.world_mut().resource_mut::<ShopUnlocks>().tovan = true;
    press_interact(&mut app);
    assert!(app.world().resource::<Nearby>().0.is_none());
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
}

#[test]
fn living_tovan_unlocks_trade_after_buying_five_samples() {
    let mut app = test_app();
    let tovan = setup_tovan_tutorial(app.world_mut());
    app.update();

    // Speak to Tovan -> first eligible topic is greetings, which starts the quest.
    press_interact(&mut app);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("greetings")
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(TOVANS_MYCELIUM),
        None
    );
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world().resource::<Dialogue>().text().is_some(),
        "Tovan greetings reply must be shown"
    );
    {
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(TOVANS_MYCELIUM), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::ShowedTovanMycelium));
    }
    assert!(!app.world().resource::<ShopUnlocks>().tovan);

    // Advance past the reply back to topics -> greetings is gone, show_mycelium is first.
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("show_mycelium")
    );
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(TOVANS_MYCELIUM)
    );
    assert!(app.world().resource::<ShopUnlocks>().tovan);

    // Advance past the reply back to topics -> Trade is now first eligible topic.
    press_key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("trade")
    );

    // Activate Trade -> closes dialogue, sets ActiveMerchant, enters GameState::Trading.
    press_key(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert_eq!(app.world().resource::<ActiveMerchant>().0, Some(tovan));
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Trading
    );
}

fn cavern_return_journal() -> QuestJournal {
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record(QuestAction::ReportedArchiveHushcap);
    journal.record(QuestAction::DefeatedFiveCavernHushcaps);
    assert!(journal.expects(QuestAction::ReportedCavernHushcaps));
    journal.take_completion_xp();
    journal
}

fn spawn_named_speaker(app: &mut App, npc: NpcId) -> Entity {
    app.world_mut()
        .spawn((
            npc,
            Speaker::new(npc, Area::Surface, 1.0),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id()
}

fn greet_member(app: &mut App, npc: NpcId, action: QuestAction, outcome: &'static str) {
    let speaker = spawn_named_speaker(app, npc);
    app.update();
    press_interact(app);
    choose_topic(app, "greetings");
    {
        let world = app.world();
        assert_reply(world, npc, ("greetings", outcome));
        assert!(world.resource::<QuestJournal>().has_occurred(action));
    }
    // Back at the topics, greetings has disappeared from the list:
    // it is no longer the selected (first) topic, and choosing it again
    // shows no reply. Both fail if the topic lingers after greeting.
    press_key(app, KeyCode::Enter);
    assert_ne!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("greetings")
    );
    choose_topic(app, "greetings");
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(app.world().resource::<QuestJournal>().has_occurred(action));
    app.world_mut().resource_mut::<Dialogue>().clear();
    app.world_mut().despawn(speaker);
}

#[test]
fn reporting_the_cavern_hushcaps_gates_greeting_on_living_caravan() {
    for (orla_dead, expected_reply, expected_greeting_status) in [
        (false, CAVERN_REPORTED, Some(QuestStatus::Active)),
        (true, CAVERN_REPORTED_NO_GREETING, None),
    ] {
        let mut app = test_app();
        let mut journal = cavern_return_journal();
        if orla_dead {
            assert!(!journal.record_npc_death(NpcId::Orla));
        }
        app.insert_resource(journal);
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        press_interact(&mut app);
        choose_topic(&mut app, REPORT_CAVERN_HUSHCAPS);
        assert_nemi_reply(app.world(), expected_reply);
        {
            let journal = app.world().resource::<QuestJournal>();
            assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
            assert_eq!(journal.status(GREET_THE_CARAVAN), expected_greeting_status);
            assert!(journal.has_occurred(QuestAction::ReportedCavernHushcaps));
            assert_eq!(
                journal.has_occurred(QuestAction::AcceptedGreetCaravan),
                !orla_dead
            );
            if !orla_dead {
                assert!(journal.expects(QuestAction::GreetedIsera));
            }
        }
        if !orla_dead {
            press_key(&mut app, KeyCode::Enter);
            // The report topic has disappeared with the completed quest.
            assert_ne!(
                app.world().resource::<Dialogue>().selected_topic(),
                Some(REPORT_CAVERN_HUSHCAPS)
            );
            choose_topic(&mut app, REPORT_CAVERN_HUSHCAPS);
            assert!(app.world().resource::<Dialogue>().text().is_none());
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            let reward = journal
                .completion_reward(CONTAIN_THE_HUSHCAPS)
                .expect("contain reward");
            assert_eq!(journal.take_completion_xp(), reward);
        }
    }
}

#[test]
fn caravan_greetings_credit_each_member_in_any_order_and_pay_once() {
    let mut app = test_app();
    let mut journal = cavern_return_journal();
    journal.record(QuestAction::ReportedCavernHushcaps);
    journal.record(QuestAction::AcceptedGreetCaravan);
    journal.record(QuestAction::CaravanArrived);
    journal.take_completion_xp();
    app.insert_resource(journal);

    greet_member(
        &mut app,
        NpcId::Orla,
        QuestAction::GreetedOrla,
        "orla_greeted",
    );
    greet_member(
        &mut app,
        NpcId::Isera,
        QuestAction::GreetedIsera,
        "isera_greeted",
    );
    greet_member(
        &mut app,
        NpcId::Tovan,
        QuestAction::GreetedTovan,
        "mycelium_offered",
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(TOVANS_MYCELIUM),
        Some(QuestStatus::Active)
    );
    greet_member(&mut app, NpcId::Vey, QuestAction::GreetedVey, "vey_greeted");
    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    assert!(journal.is_complete(GREET_THE_CARAVAN));
    let reward = journal
        .completion_reward(GREET_THE_CARAVAN)
        .expect("greeting reward");
    assert_eq!(journal.take_completion_xp(), reward);
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn tovans_late_greeting_still_counts_after_his_mycelium_quest_turns_in() {
    let mut app = test_app();
    let mut journal = cavern_return_journal();
    journal.record(QuestAction::ReportedCavernHushcaps);
    journal.record(QuestAction::AcceptedGreetCaravan);
    journal.record(QuestAction::CaravanArrived);
    journal.record(QuestAction::AcceptedTovanMycelium);
    journal.record(QuestAction::ShowedTovanMycelium);
    assert!(journal.is_complete(TOVANS_MYCELIUM));
    journal.take_completion_xp();
    app.insert_resource(journal);

    greet_member(
        &mut app,
        NpcId::Tovan,
        QuestAction::GreetedTovan,
        "tovan_greeted",
    );
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
    assert!(journal.expects(QuestAction::GreetedIsera));
}

#[test]
fn tovans_early_greeting_is_credited_when_greet_the_caravan_starts() {
    let mut app = test_app();
    let mut journal = cavern_return_journal();
    journal.record(QuestAction::CaravanArrived);
    app.insert_resource(journal);

    greet_member(
        &mut app,
        NpcId::Tovan,
        QuestAction::GreetedTovan,
        "mycelium_offered",
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(GREET_THE_CARAVAN),
        None
    );

    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    app.update();
    press_interact(&mut app);
    choose_topic(&mut app, REPORT_CAVERN_HUSHCAPS);
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
    assert!(journal.expects(QuestAction::GreetedIsera));
    let completed = journal
        .entries()
        .find(|(quest, _)| quest.id == GREET_THE_CARAVAN)
        .expect("started greeting quest")
        .1
        .completed
        .clone();
    assert!(
        completed.contains(&2),
        "Tovan's objective was credited early"
    );
}

fn crafting_quest_app() -> (App, Entity) {
    let mut app = interaction_app();
    app.insert_resource(test_recipes().clone())
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<RespawnClock>()
        .add_message::<ActorDefeated>()
        .add_message::<ConfirmedHit>()
        .add_plugins((QuestPlugin, ExperiencePlugin, CraftingPlugin, TradingPlugin));
    let tovan = setup_tovan_tutorial(app.world_mut());
    finish_app(&mut app, 3);
    (app, tovan)
}

fn setup_tovan_tutorial(world: &mut World) -> Entity {
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record(QuestAction::ReportedArchiveHushcap);
    journal.record(QuestAction::DefeatedFiveCavernHushcaps);
    journal.record(QuestAction::CaravanArrived);
    journal.take_completion_xp();
    world.insert_resource(journal);
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::Mycelium,
        MYCELIUM_GOAL,
        crate::content::test_items()
    ));
    world
        .spawn((
            NpcId::Tovan,
            Speaker::new(NpcId::Tovan, Area::Surface, 1.0),
            crate::crossing::tovan_merchant(),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id()
}

fn choose_topic(app: &mut App, id: &str) {
    let revision = app.world().resource::<Dialogue>().revision();
    app.world_mut().resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic(id.into())));
    app.update();
}

fn crafting_entry(app: &App) -> (&QuestDefinition, &QuestProgress) {
    app.world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
        .expect("accepted crafting quest")
}

fn leave_modal(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.update();
}

fn buy_pouches(app: &mut App, tovan: Entity, quantity: u32) {
    let world = app.world_mut();
    let item = ItemKind::MethanePouch;
    let price = item_prices(
        world.resource::<crate::content::Items>(),
        item,
        *world.actor_data::<crate::attributes::PriceMultiplier>(),
    )
    .expect("pouches are tradable")
    .buy;
    world.actor_data_mut::<Scrip>().0 += price * u64::from(quantity);
    world.trigger(BuyFromMerchant {
        merchant: tovan,
        item,
        quantity,
    });
    assert_eq!(world.actor_data::<Inventory>().count(item), quantity);
}

fn use_workshop_station(app: &mut App, recipe: &Recipe, runs: u32) {
    let world = app.world_mut();
    let station_x = INTERACT_RANGE + 1.0;
    world.spawn((
        recipe.station,
        Transform::from_xyz(station_x, INTERACT_HEIGHT, -1.0),
    ));
    world.actor_data_mut::<Transform>().translation.x = station_x;
    for ingredient in &recipe.ingredients {
        assert!(world.actor_data_mut::<Inventory>().add(
            ingredient.item,
            ingredient.quantity * runs,
            crate::content::test_items()
        ));
    }
    press_interact(app);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Crafting
    );
}

fn craft_potions(app: &mut App, amount: CraftAmount) {
    app.world_mut().trigger(CraftRequest {
        recipe: HEALING_POTION_RECIPE,
        amount,
    });
    app.world_mut().flush();
}

#[test]
fn tovan_teaches_crafting_and_rewards_crafted_potions_once_at_turn_in() {
    let (mut app, tovan) = crafting_quest_app();
    press_interact(&mut app);
    choose_topic(&mut app, "learn_crafting");
    assert!(
        !app.world()
            .actor_data::<KnownRecipes>()
            .knows(HEALING_POTION_RECIPE)
    );
    assert!(
        !app.world()
            .actor_data::<KnownRecipes>()
            .knows(METHANE_POUCH_RECIPE)
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(TOVANS_CRAFTING),
        None
    );

    press_key(&mut app, KeyCode::Enter); // Accept the greeting, starting the quest.
    press_key(&mut app, KeyCode::Enter); // Continue to topics.
    press_key(&mut app, KeyCode::Enter); // Sell the samples.
    press_key(&mut app, KeyCode::Enter); // Continue to topics.
    assert!(app.world().resource::<ShopUnlocks>().tovan);
    choose_topic(&mut app, "learn_crafting");
    assert!(
        app.world()
            .actor_data::<KnownRecipes>()
            .knows(HEALING_POTION_RECIPE)
    );
    assert!(
        !app.world()
            .actor_data::<KnownRecipes>()
            .knows(METHANE_POUCH_RECIPE)
    );
    let (quest, _) = crafting_entry(&app);
    let (item, goal) = quest.objectives[0].craft_goal().expect("craft goal");
    assert_eq!(item, ItemKind::HealingPotion);
    let reward = u64::from(quest.completion_xp);
    let mut expected_xp = *app.world().actor_data::<Experience>();
    let mut expected_progress = *app.world().actor_data::<CharacterProgress>();
    press_key(&mut app, KeyCode::Enter);
    choose_topic(&mut app, "report_crafting");
    assert_eq!(crafting_entry(&app).1.status(), QuestStatus::Active);
    choose_topic(&mut app, "trade");
    app.update();
    assert_eq!(app.world().resource::<ActiveMerchant>().0, Some(tovan));
    buy_pouches(&mut app, tovan, goal);
    let (_, progress) = crafting_entry(&app);
    assert_eq!(progress.crafted, 0);
    assert!(progress.completed.is_empty());
    let gained_potions = 1;
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::HealingPotion,
        gained_potions,
        crate::content::test_items()
    ));
    assert_eq!(crafting_entry(&app).1.crafted, 0);
    leave_modal(&mut app);

    let recipe = test_recipes()
        .get(HEALING_POTION_RECIPE)
        .expect("healing potion recipe");
    let runs = goal.div_ceil(recipe.output.quantity);
    assert!(
        runs > 1,
        "the lesson should exercise a partly completed craft goal"
    );
    use_workshop_station(&mut app, recipe, runs);
    craft_potions(&mut app, CraftAmount::One);
    assert_eq!(crafting_entry(&app).1.crafted, recipe.output.quantity);
    let snapshot = app.world().resource::<QuestJournal>().snapshot();
    let decoded = bitcode::decode(&bitcode::encode(&snapshot)).expect("saved quest journal");
    app.insert_resource(restore_test_journal(&decoded));
    assert_eq!(crafting_entry(&app).1.crafted, recipe.output.quantity);
    craft_potions(&mut app, CraftAmount::All);
    assert!(!crafting_entry(&app).1.completed.is_empty());
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::HealingPotion),
        gained_potions + runs * recipe.output.quantity
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::ReportedTovanCrafting)
    );
    leave_modal(&mut app);

    app.world_mut().actor_data_mut::<Transform>().translation.x = 0.0;
    assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
    assert_eq!(
        *app.world().actor_data::<CharacterProgress>(),
        expected_progress
    );
    expected_xp.gain(reward, &mut expected_progress);
    press_interact(&mut app);
    choose_topic(&mut app, "report_crafting");
    assert_eq!(crafting_entry(&app).1.status(), QuestStatus::Completed);
    assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
    press_key(&mut app, KeyCode::Enter);
    choose_topic(&mut app, "report_crafting");
    assert_eq!(*app.world().actor_data::<Experience>(), expected_xp);
    assert_eq!(
        *app.world().actor_data::<CharacterProgress>(),
        expected_progress
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::HealingPotion),
        gained_potions + runs * recipe.output.quantity
    );
}

#[test]
fn orla_teaches_cooking_and_rewards_the_meal_once_after_sleep_and_report() {
    let mut app = crate::headless::playing_game();
    let recipe = app
        .world()
        .resource::<Recipes>()
        .get(BRAISED_WORM_RECIPE)
        .expect("shipped braised worm recipe")
        .clone();
    let item = recipe.output.item;
    let world = app.world_mut();
    let origin = world.actor_data::<Transform>().translation + Vec3::Y * INTERACT_HEIGHT;
    let orla = world
        .spawn((
            NpcId::Orla,
            Speaker::new(NpcId::Orla, Area::Surface, 0.0),
            Transform::from_translation(origin + Vec3::X * 0.3),
        ))
        .id();
    crate::world::own_in_area(&mut world.commands(), orla, Area::Surface);
    world.flush();
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert!(app.world().resource::<Dialogue>().is_open());
    choose_topic(&mut app, "learn_cooking");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(LEARN_TO_COOK),
        None
    );
    assert!(!app.world().actor_data::<KnownRecipes>().knows(recipe.id));

    complete_crafting_prerequisite(&mut app);
    choose_topic(&mut app, "learn_cooking");
    assert!(app.world().actor_data::<KnownRecipes>().knows(recipe.id));
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "learn_cooking");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("home")
    );
    choose_topic(&mut app, "report_cooking");
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReportedOrlaCooking)
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    let before_eating = cook_braised_worm(&mut app, &recipe);

    stock_cooking_inventory(&mut app, ItemKind::Tuber, 1);
    eat_cooking_item(&mut app, ItemKind::Tuber);
    assert!(app.world().actor_data::<Meal>().has_eaten());
    eat_cooking_item(&mut app, item);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(item),
        before_eating
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::AteBraisedWorm)
    );
    sleep_during_cooking_lesson(&mut app);
    assert!(!app.world().actor_data::<Meal>().has_eaten());
    // The sleep also completes Rest Before the Relay, whose prerequisite
    // relay journal has a lit beacon; account for its live XP award.
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    let rest_reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest XP reward");
    xp.gain(rest_reward, &mut progress);
    eat_cooking_item(&mut app, item);
    eat_cooking_item(&mut app, item);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(item),
        before_eating - 1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::ReportedOrlaCooking)
    );

    let world = app.world();
    assert_eq!(*world.actor_data::<Experience>(), xp);
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(LEARN_TO_COOK)
        .expect("Orla's catalog XP reward");
    xp.gain(reward, &mut progress);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "report_cooking");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(LEARN_TO_COOK)
    );
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "report_cooking");
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(item),
        before_eating - 1
    );
}

fn catalog_location(app: &App, id: &str) -> (Vec3, u64) {
    let location = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == ContentId::new(id))
        .unwrap_or_else(|| panic!("shipped {id} location"));
    (Vec3::from_array(location.position), u64::from(location.xp))
}

fn walk_entry_completed(app: &App) -> Vec<usize> {
    app.world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == SECOND_LIGHT)
        .expect("accepted walk")
        .1
        .completed
        .clone()
}

#[test]
fn isera_sends_the_player_west_to_the_overlook_and_rewards_the_report_once() {
    let mut app = crate::headless::playing_game();
    let home = app.world().actor_data::<Transform>().translation;
    let spawn_speaker = |app: &mut App, npc: NpcId| {
        let world = app.world_mut();
        let entity = world
            .spawn((
                npc,
                Speaker::new(npc, Area::Surface, 0.0),
                Transform::from_translation(home + Vec3::Y * INTERACT_HEIGHT + Vec3::X * 0.3),
            ))
            .id();
        crate::world::own_in_area(&mut world.commands(), entity, Area::Surface);
        world.flush();
        entity
    };
    let isera = spawn_speaker(&mut app, NpcId::Isera);

    // Before the caravan parks the walk is not offered.
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "second_light");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(SECOND_LIGHT),
        None
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::CaravanArrived);
    place_player(&mut app, home);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "second_light");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(SECOND_LIGHT),
        Some(QuestStatus::Active)
    );
    assert!(walk_entry_completed(&app).is_empty());
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "report_second_light");
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReportedIseraWalk)
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(SECOND_LIGHT)
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    // Standing the overlook pays its discovery XP and fires the notice once.
    let (overlook, overlook_xp) = catalog_location(&app, "overlook");
    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    xp.gain(overlook_xp, &mut progress);
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert!(journal.has_occurred(QuestAction::DiscoveredOverlook));
        assert!(journal.expects(QuestAction::ReportedIseraWalk));
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
        assert!(!world.resource::<Dialogue>().is_open());
    }
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);

    // Nemi frames the phenomenon once the overlook has been stood.
    app.world_mut().despawn(isera);
    let nemi = spawn_speaker(&mut app, NpcId::Nemi);
    place_player(&mut app, home);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "footsteps_ahead");
    assert!(
        app.world().resource::<Dialogue>().text().is_some(),
        "Nemi footsteps_ahead reply must be shown"
    );
    app.world_mut().resource_mut::<Dialogue>().clear();
    app.world_mut().despawn(nemi);
    let _isera = spawn_speaker(&mut app, NpcId::Isera);

    // Reporting completes the walk and pays the catalog reward once.
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(SECOND_LIGHT)
        .expect("walk catalog reward");
    xp.gain(reward, &mut progress);
    place_player(&mut app, home);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "report_second_light");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(SECOND_LIGHT)
    );
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "report_second_light");
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
}

fn auditor_in(app: &mut App) -> (Entity, Vec3) {
    let mut query = app.world_mut().query::<(Entity, &NpcId, &Transform)>();
    query
        .iter(app.world())
        .find_map(|(entity, id, transform)| {
            (*id == NpcId::Auditor).then_some((entity, transform.translation))
        })
        .expect("the surface owns the auditor")
}

fn second_light(world: &mut World) -> (Vec3, Visibility) {
    world
        .query::<(&Name, &Transform, &Visibility, &PointLight)>()
        .iter(world)
        .find_map(|(name, pose, visibility, _)| {
            (name.as_str() == "Second light").then_some((pose.translation, *visibility))
        })
        .expect("the Surface owns a single second light")
}

#[test]
fn the_auditor_walks_up_only_after_the_player_looks_and_the_light_moves_first() {
    let mut app = crate::headless::playing_game();
    let (auditor, _) = auditor_in(&mut app);
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Hidden)
    );
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = std::f32::consts::PI;
    let (overlook, overlook_xp) = catalog_location(&app, "overlook");
    place_player(
        &mut app,
        overlook + Vec3::Z * 6.0 + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    assert_ne!(second_light(app.world_mut()).1, Visibility::Hidden);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::DiscoveredOverlook)
    );
    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    xp.gain(overlook_xp, &mut progress);
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert!(journal.has_occurred(QuestAction::DiscoveredOverlook));
        assert_eq!(journal.status(AUDITOR_MEETING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::SpokeToAuditor));
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
    }
    for _ in 0..250 {
        app.update();
    }
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Hidden)
    );
    let (source, visibility) = second_light(app.world_mut());
    assert_ne!(visibility, Visibility::Hidden);
    let obstruction = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(12.0, 12.0, 1.0),
            Transform::from_translation(overlook.lerp(source, 0.5)),
        ))
        .id();
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    for _ in 0..150 {
        app.update();
    }
    assert_eq!(second_light(app.world_mut()).0.x, source.x);
    app.world_mut().despawn(obstruction);
    step_until(&mut app, 350, |world| {
        (second_light(world).0.x - source.x).abs() > 0.1
    });
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Hidden)
    );
    // Leaving the overlook mid-lesson cancels it rather than summoning
    // the auditor wherever the player went.
    let (inn, _) = catalog_location(&app, "inn");
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    assert_eq!(second_light(app.world_mut()).1, Visibility::Hidden);
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    xp = *app.world().actor_data::<Experience>();
    progress = *app.world().actor_data::<CharacterProgress>();
    step_until(&mut app, 350, |world| {
        (second_light(world).0.x - source.x).abs() > 0.1
    });
    step_until(&mut app, 150, |world| {
        world.get::<Visibility>(auditor) != Some(&Visibility::Hidden)
    });
    let (_, start) = auditor_in(&mut app);
    assert!(start.z > overlook.z);
    wait_for_auditor(&mut app);
    let (_, end) = auditor_in(&mut app);
    assert!(end.distance(overlook) < start.distance(overlook));
    assert!(
        crate::camera::orbit_forward(app.world().resource::<crate::camera::Orbit>().yaw)
            .dot((end - overlook).normalize())
            > 0.8
    );

    // Speaking with the auditor completes the meeting for the catalog XP, once.
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(AUDITOR_MEETING)
        .expect("auditor meeting catalog reward");
    xp.gain(reward, &mut progress);
    choose_topic(&mut app, "auditor_meeting");
    {
        let world = app.world();
        assert!(
            world.resource::<Dialogue>().text().is_some(),
            "auditor reply must be shown"
        );
        assert!(
            world
                .resource::<QuestJournal>()
                .is_complete(AUDITOR_MEETING)
        );
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
    }
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "auditor_meeting");
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    assert_ne!(second_light(app.world_mut()).1, Visibility::Hidden);
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 10, |world| {
        second_light(world).1 == Visibility::Hidden
    });
    assert!(!app.world().resource::<Dialogue>().is_open());
    for _ in 0..10 {
        app.update();
    }
    let (auditor, walking_pos) = auditor_in(&mut app);
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Inherited),
        "the auditor stays visible after closing the meeting dialogue"
    );
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some(),
        "the auditor starts walking to Nivalis instead of disappearing"
    );
    assert!(
        walking_pos
            .xz()
            .distance(crate::crossing::COURTYARD_AUDITOR_POST.xz())
            > 20.0
    );
}

#[test]
fn a_dead_auditor_does_not_force_dialogue() {
    let mut app = crate::headless::playing_game();
    let (auditor, _) = auditor_in(&mut app);
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: auditor,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    step_until(&mut app, 50, |world| world.get::<Dead>(auditor).is_some());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(AUDITOR_MEETING),
        None
    );

    let (overlook, _) = catalog_location(&app, "overlook");
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    for _ in 0..250 {
        app.update();
    }
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(AUDITOR_MEETING),
        None,
        "no figure waits behind the player, and the quest never starts"
    );
}

fn wait_for_auditor(app: &mut App) {
    step_until(app, 600, |world| {
        world.resource::<Dialogue>().selected_topic() == Some(AUDITOR_MEETING)
    });
}

#[test]
fn dropping_into_the_valley_before_looking_still_brings_the_auditor() {
    let mut app = crate::headless::playing_game();
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = std::f32::consts::PI;
    let (overlook, _) = catalog_location(&app, "overlook");
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    app.world_mut().actor_data_mut::<Player>().grounded = false;
    app.world_mut().actor_data_mut::<Transform>().translation = Vec3::new(-117.0, 15.0, 51.0);
    step_until(&mut app, 250, |world| world.actor_data::<Player>().grounded);
    let floor = app.world().actor_data::<Transform>().translation;
    assert!(floor.y < 0.0);
    assert!(!app.world().resource::<Dialogue>().is_open());
    {
        let mut orbit = app.world_mut().resource_mut::<crate::camera::Orbit>();
        orbit.yaw = -0.15;
        orbit.pitch = -0.1;
    }
    wait_for_auditor(&mut app);
    let (_, post) = auditor_in(&mut app);
    assert!(post.z > floor.z && post.y < floor.y);
}

fn meet_the_auditor(app: &mut App) -> (Entity, u32) {
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    let (overlook, _) = catalog_location(app, "overlook");
    place_player(
        app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(AUDITOR_MEETING),
        Some(QuestStatus::Active)
    );
    wait_for_auditor(app);
    let (auditor, _) = auditor_in(app);
    choose_topic(app, "auditor_meeting");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(AUDITOR_MEETING)
    );
    tap_key(app, KeyCode::Escape, "");
    (auditor, app.world().resource::<RespawnClock>().day())
}

fn open_crossing_gate(app: &mut App) {
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::DefeatedFiveCavernHushcaps);
    step_until(app, 200, |world| {
        world
            .query::<&crate::crossing::CrossingGate>()
            .single(world)
            .is_ok_and(crate::crossing::CrossingGate::open)
    });
}

fn auditor_within(app: &App, auditor: Entity, post: Vec3, radius_m: f32) -> bool {
    app.world()
        .get::<Transform>(auditor)
        .is_some_and(|transform| transform.translation.xz().distance(post.xz()) < radius_m)
}

fn auditor_at(app: &App, auditor: Entity, post: Vec3) -> bool {
    auditor_within(app, auditor, post, 0.01)
}

fn reload_checkpoint(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world.actor_data::<Player>().grounded
    });
}

fn assert_auditor_access(app: &mut App, open: bool) {
    use bevy::ecs::system::RunSystemOnce;
    let (entry, _) = catalog_location(app, "inn");
    let post = crate::crossing::INN_AUDITOR_POST;
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (player, capsule) = *player;
                let filter = SpatialQueryFilter::from_excluded_entities([player]);
                // Stop within talking distance without hitting the auditor's capsule.
                let end = post - Vec3::Z * 1.3;
                let delta = end - entry;
                let obstruction = spatial.cast_shape(
                    capsule,
                    entry + Vec3::Y * (crate::player::PLAYER_GROUND_OFFSET + 0.1),
                    Quat::IDENTITY,
                    Dir3::new(delta).expect("room beyond the entrance"),
                    &ShapeCastConfig::from_max_distance(delta.length()),
                    &filter,
                );
                assert_eq!(
                    obstruction.is_none(),
                    open,
                    "auditor room approach: {obstruction:?}"
                );
            },
        )
        .expect("campaign physics ready");
}

#[test]
fn auditor_moves_to_the_inn_after_sleep_and_the_debrief_pays_once() {
    let mut app = crate::headless::playing_game();
    open_crossing_gate(&mut app);
    let (auditor, meeting_day) = meet_the_auditor(&mut app);
    for _ in 0..100 {
        app.update();
    }
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some()
    );
    assert!(!auditor_within(
        &app,
        auditor,
        crate::crossing::COURTYARD_AUDITOR_POST,
        20.0
    ));
    assert_eq!(
        app.world().resource::<RespawnClock>().auditor_meeting_day(),
        Some(meeting_day)
    );
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Active)
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::DebriefedAuditor),
        "the inn has not been found yet"
    );

    // Finding the inn on the meeting day does not open the debrief
    // while the auditor is still standing in the courtyard.
    let (inn, _) = catalog_location(&app, "inn");
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    step_until(&mut app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::DiscoveredInn)
    });
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::DebriefedAuditor),
        "the debrief waits for the day boundary"
    );

    assert_auditor_access(&mut app, false);
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
    assert_eq!(
        app.world().resource::<RespawnClock>().day(),
        meeting_day + 1
    );
    step_until(&mut app, 100, |world| {
        world.get::<Transform>(auditor).is_some_and(|transform| {
            transform
                .translation
                .xz()
                .distance(crate::crossing::INN_AUDITOR_POST.xz())
                < 0.01
        })
    });
    assert!(
        auditor_at(&app, auditor, crate::crossing::INN_AUDITOR_POST),
        "sleeping mid-walk moves the auditor to the inn station"
    );
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_none()
    );
    assert_eq!(
        app.world().get::<crate::player::NpcGait>(auditor),
        Some(&crate::player::NpcGait::Idle)
    );

    let (inn, _) = catalog_location(&app, "inn");
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    step_until(&mut app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .expects(QuestAction::DebriefedAuditor)
    });

    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(INN_DEBRIEF)
        .expect("inn debrief catalog reward");
    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    xp.gain(reward, &mut progress);
    assert_auditor_access(&mut app, true);
    let (_, post) = auditor_in(&mut app);
    place_player(
        &mut app,
        post + Vec3::new(0.0, crate::player::PLAYER_GROUND_OFFSET, -1.3),
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "inn_debrief");
    {
        let world = app.world();
        assert!(
            world.resource::<Dialogue>().text().is_some(),
            "debrief reply must be shown"
        );
        assert!(world.resource::<QuestJournal>().is_complete(INN_DEBRIEF));
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
    }
    tap_key(&mut app, KeyCode::Escape, "");
    let (_, post) = auditor_in(&mut app);
    place_player(
        &mut app,
        post + Vec3::new(0.5, crate::player::PLAYER_GROUND_OFFSET, 0.0),
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "inn_debrief");
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
}

#[test]
fn a_bed_save_reload_keeps_the_auditor_at_the_inn() {
    let mut app = crate::headless::playing_game();
    open_crossing_gate(&mut app);
    let (auditor, meeting_day) = meet_the_auditor(&mut app);
    for _ in 0..100 {
        app.update();
    }
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some()
    );
    assert!(!auditor_within(
        &app,
        auditor,
        crate::crossing::COURTYARD_AUDITOR_POST,
        20.0
    ));
    // Sleep and Save captures the courtyard pose with the next day;
    // the persisted meeting day must still place the auditor at the inn.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    reload_checkpoint(&mut app);
    let (auditor, _) = auditor_in(&mut app);
    step_until(&mut app, 200, |world| {
        world.get::<Transform>(auditor).is_some_and(|transform| {
            transform
                .translation
                .xz()
                .distance(crate::crossing::INN_AUDITOR_POST.xz())
                < 0.01
        })
    });
    assert!(
        auditor_at(&app, auditor, crate::crossing::INN_AUDITOR_POST),
        "across reloads the auditor stands at the inn once the meeting day has passed"
    );
    assert_auditor_access(&mut app, true);
    let grounded = app
        .world()
        .get::<Transform>(auditor)
        .expect("restored auditor")
        .translation;
    assert!(
        (grounded.y - crate::crossing::INN_AUDITOR_POST.y).abs() < 0.25,
        "auditor grounded at the inn station height, not lifted: {grounded}"
    );
    assert_eq!(
        app.world().resource::<RespawnClock>().auditor_meeting_day(),
        Some(meeting_day)
    );
    assert!(app.world().resource::<RespawnClock>().day() > meeting_day);
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Active)
    );
}

#[test]
fn auditor_resumes_walking_to_nivalis_after_an_area_round_trip() {
    let mut app = crate::headless::playing_game();
    open_crossing_gate(&mut app);
    let (auditor, _) = meet_the_auditor(&mut app);
    for _ in 0..250 {
        app.update();
    }
    let (_, mid_walk) = auditor_in(&mut app);
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some()
    );
    assert!(
        mid_walk
            .xz()
            .distance(crate::crossing::COURTYARD_AUDITOR_POST.xz())
            > 20.0
    );

    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: Area::WormNest,
            probe: crate::worm_nest::interior_landing_probe(),
            yaw: None,
            notice: crate::dialogue::NoticeId::WormNestBurrowObstructed,
            portal: Some(crate::dungeon::DungeonTarget::WormNestEntrance),
        });
    crate::headless_harness::wait_for_playable_area(&mut app, Area::WormNest);
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: Area::Surface,
            probe: crate::world::WorldLayout::Campaign.initial_spawn(),
            yaw: None,
            notice: crate::dialogue::NoticeId::WormNestBurrowObstructed,
            portal: Some(crate::dungeon::DungeonTarget::WormNestExit),
        });
    crate::headless_harness::wait_for_playable_area(&mut app, Area::Surface);

    let (restored, resumed) = auditor_in(&mut app);
    assert_ne!(restored, auditor);
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(restored)
            .is_some()
    );
    assert!(
        resumed.xz().distance(mid_walk.xz()) < 2.0,
        "resumed at {resumed} near captured {mid_walk}, without teleporting"
    );
    step_until(&mut app, 8_000, |world| {
        world
            .get::<crate::crossing::village::Homebound>(restored)
            .is_none()
            && world.get::<Transform>(restored).is_some_and(|transform| {
                transform
                    .translation
                    .xz()
                    .distance(crate::crossing::COURTYARD_AUDITOR_POST.xz())
                    < 0.25
            })
    });
    assert!(auditor_within(
        &app,
        restored,
        crate::crossing::COURTYARD_AUDITOR_POST,
        0.25
    ));
}

#[test]
fn auditor_death_after_the_meeting_fails_the_debrief_without_doom() {
    let mut app = crate::headless::playing_game();
    let (auditor, _) = meet_the_auditor(&mut app);
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Active)
    );
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: auditor,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    step_until(&mut app, 50, |world| world.get::<Dead>(auditor).is_some());
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Failed)
    );
    assert!(
        !app.world()
            .resource::<Dialogue>()
            .text()
            .is_some_and(|text| text.contains("THREAD IS BROKEN")),
        "an ordinary depended-on death fires no doom notice"
    );
    let corpse = app
        .world()
        .get::<Transform>(auditor)
        .expect("auditor corpse")
        .translation;
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(
        app.world()
            .get::<Transform>(auditor)
            .expect("auditor corpse")
            .translation,
        corpse,
        "sleep does not move a dead auditor"
    );
}

fn cook_braised_worm(app: &mut App, recipe: &Recipe) -> u32 {
    let item = recipe.output.item;
    let goal = app
        .world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == LEARN_TO_COOK)
        .and_then(|(quest, _)| quest.objectives[0].craft_goal())
        .expect("Orla's craft objective")
        .1;
    stock_cooking_inventory(app, item, 2);
    eat_cooking_item(app, item);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::AteBraisedWorm)
    );
    sleep_during_cooking_lesson(app);
    assert!(!app.world().actor_data::<Meal>().has_eaten());

    let runs = goal.div_ceil(recipe.output.quantity);
    for ingredient in &recipe.ingredients {
        stock_cooking_inventory(app, ingredient.item, ingredient.quantity * runs);
    }
    let world = app.world_mut();
    let position = world.actor_data::<Transform>().translation;
    let station = world
        .spawn((
            RecipeStation::CraftingStation,
            Transform::from_translation(position + Vec3::Y * INTERACT_HEIGHT - Vec3::X),
        ))
        .id();
    world.resource_mut::<ActiveCraftingStation>().0 = Some(station);
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Crafting);
    app.update();
    request_braised_worm(app);
    assert_eq!(app.world().actor_data::<Inventory>().count(item), 1);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::AteBraisedWorm)
    );
    app.world_mut().entity_mut(station).insert(recipe.station);
    request_braised_worm(app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::AteBraisedWorm)
    );
    leave_modal(app);
    1 + recipe.output.quantity * runs
}

fn complete_crafting_prerequisite(app: &mut App) {
    let mut journal = test_relay_journal();
    for action in [
        QuestAction::CaravanArrived,
        QuestAction::AcceptedTovanMycelium,
        QuestAction::ShowedTovanMycelium,
        QuestAction::AcceptedTovanCrafting,
    ] {
        journal.record(action);
    }
    let (item, quantity) = journal
        .entries()
        .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
        .and_then(|(quest, _)| quest.objectives[0].craft_goal())
        .expect("Tovan's craft objective");
    app.insert_resource(journal);
    let world = app.world_mut();
    world.trigger(Crafted { item, quantity });
    let mut journal = world.resource_mut::<QuestJournal>();
    journal.record(QuestAction::ReportedTovanCrafting);
    assert!(journal.is_complete(TOVANS_CRAFTING));
    journal.take_completion_xp();
}

fn stock_cooking_inventory(app: &mut App, item: ItemKind, quantity: u32) {
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        item,
        quantity,
        crate::content::test_items()
    ));
}

fn request_braised_worm(app: &mut App) {
    app.world_mut().trigger(CraftRequest {
        recipe: BRAISED_WORM_RECIPE,
        amount: CraftAmount::All,
    });
    app.world_mut().flush();
}

fn sleep_during_cooking_lesson(app: &mut App) {
    let world = app.world_mut();
    world.resource_mut::<ActiveBed>().0 = Some(tent_bed(world));
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::SleepMenu);
    app.update();
    tap_key(app, KeyCode::ArrowUp, "");
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Sleeping
    );
    step_until(app, 300, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn eat_cooking_item(app: &mut App, item: ItemKind) {
    let world = app.world_mut();
    let key = world
        .actor_data::<Inventory>()
        .entries_of(item)
        .next()
        .expect("food in backpack")
        .key;
    world.trigger(EatFood(key));
    app.update();
}

#[test]
fn killing_tovan_before_trade_unlock_never_offers_crafting() {
    let (mut app, tovan) = crafting_quest_app();
    press_interact(&mut app);
    app.world_mut().entity_mut(tovan).insert(Dead);
    app.world_mut().write_message(ActorDefeated(tovan));
    press_key(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert!(!app.world().resource::<ShopUnlocks>().tovan);
    let journal = app.world().resource::<QuestJournal>();
    // The greeting was never accepted, so the mycelium quest never started.
    assert_eq!(journal.status(TOVANS_MYCELIUM), None);
    assert_eq!(journal.status(TOVANS_CRAFTING), None);
    assert!(!journal.can_start(TOVANS_CRAFTING, QuestAction::AcceptedTovanCrafting));
    assert!(
        !app.world()
            .actor_data::<KnownRecipes>()
            .knows(HEALING_POTION_RECIPE)
    );
    assert!(
        !app.world()
            .actor_data::<KnownRecipes>()
            .knows(METHANE_POUCH_RECIPE)
    );
}

#[test]
fn authored_pickup_records_its_id_only_after_collection_in_the_right_area() {
    use crate::content::tests::{variant_enemies, variant_items, variant_placements};

    let mut app = test_app();
    let items = variant_items();
    let enemies = variant_enemies(&items);
    let placements = variant_placements(&items, &enemies);
    let placement = placements.pickups().next().expect("authored pickup");
    app.insert_resource(items);
    let stack = Pickup {
        quantity: 2,
        ..placement.stack
    };
    let mut marker = PlacedPickup {
        id: placement.id,
        area: Area::OldRelay,
    };
    let entity = app
        .world_mut()
        .spawn((stack, marker, Transform::from_xyz(0.0, 0.0, -1.0)))
        .id();

    press_interact(&mut app);
    assert!(app.world().resource::<CollectedPickups>().0.is_empty());
    assert!(app.world().get_entity(entity).is_ok());

    marker.area = Area::Surface;
    app.world_mut().entity_mut(entity).insert(marker);
    let next_key = {
        let mut bag = app.world_mut().actor_data_mut::<Inventory>();
        std::mem::replace(&mut bag.next_key, u32::MAX - 1)
    };
    press_interact(&mut app);
    assert!(app.world().resource::<CollectedPickups>().0.is_empty());
    assert!(app.world().get_entity(entity).is_ok());

    assert_eq!(app.world().actor_data::<Inventory>().count(stack.item), 0);
    app.world_mut().actor_data_mut::<Inventory>().next_key = next_key;
    press_interact(&mut app);
    let bag = app.world().actor_data::<Inventory>();
    assert_eq!(bag.count(stack.item), stack.quantity);
    assert_eq!(
        bag.entries()
            .filter(|entry| entry.item == stack.item)
            .count(),
        2
    );
    assert!(
        app.world()
            .resource::<CollectedPickups>()
            .0
            .contains(&marker.id)
    );
    assert!(app.world().get_entity(entity).is_err());
}

#[test]
fn one_press_performs_one_interaction_and_dialogue_dismissal_takes_precedence() {
    let mut app = test_app();
    let item = app
        .world_mut()
        .spawn((
            Pickup {
                item: crate::inventory::ItemKind::Battery,
                quantity: 2,
            },
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id();
    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(crate::inventory::ItemKind::Battery),
        2
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
    assert!(app.world().get_entity(item).is_err());
    // Dismissal must not collect another nearby stack on the same key press.
    app.world_mut()
        .resource_mut::<Dialogue>()
        .show_notice_text("A conversation");
    app.world_mut().spawn((
        Pickup {
            item: crate::inventory::ItemKind::Battery,
            quantity: 1,
        },
        Transform::from_xyz(0.0, 0.0, -1.0),
    ));
    app.update();
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(crate::inventory::ItemKind::Battery),
        2
    );
}
#[test]
fn inventory_tab_blocks_collection() {
    let mut app = test_app();
    let item = app
        .world_mut()
        .spawn((
            Pickup {
                item: crate::inventory::ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_xyz(0.0, 0.0, -2.0),
        ))
        .id();
    app.world_mut()
        .resource_mut::<PlayerMenu>()
        .show(crate::ui::menu_ui::MenuTab::Inventory);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    assert!(app.world().get_entity(item).is_ok());
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(crate::inventory::ItemKind::Scrap),
        0
    );
}
#[test]
fn drop_requires_support_and_cannot_pass_through_walls() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = test_app();
    let player = app.world_mut().spawn_empty().id();
    let transform = Transform::from_xyz(0.0, 0.905, 0.0);
    let check = move |spatial: SpatialQuery| {
        crate::inventory::find_drop_position(
            crate::content::test_items(),
            &spatial,
            player,
            &transform,
            crate::inventory::ItemKind::Battery,
        )
    };
    assert!(
        app.world_mut()
            .run_system_once(check)
            .expect("test_app must initialize the physics resources required to run the drop query")
            .is_none()
    );
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(20.0, 1.0, 20.0),
        Transform::from_xyz(0.0, -0.5, 0.0),
    ));
    for _ in 0..3 {
        app.update();
    }
    let position = app
        .world_mut()
        .run_system_once(check)
        .expect("test_app must initialize the physics resources required to run the drop query")
        .expect("clear floor should allow dropping");
    assert!((position.y - 0.012).abs() < 0.001);
    for (position, size) in [
        (Vec3::new(0.0, 1.0, 0.65), Vec3::new(2.0, 3.0, 0.2)),
        (Vec3::new(0.0, 1.0, -0.65), Vec3::new(2.0, 3.0, 0.2)),
        (Vec3::new(0.65, 1.0, 0.0), Vec3::new(0.2, 3.0, 2.0)),
        (Vec3::new(-0.65, 1.0, 0.0), Vec3::new(0.2, 3.0, 2.0)),
    ] {
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(position),
        ));
    }
    for _ in 0..3 {
        app.update();
    }
    assert!(
        app.world_mut()
            .run_system_once(check)
            .expect("test_app must initialize the physics resources required to run the drop query")
            .is_none()
    );
}

#[test]
fn dialogue_panel_persists_through_hover_click_reply_continue_and_goodbye() {
    use bevy::picking::hover::PickingInteraction;

    fn panel_state(app: &mut App) -> (Entity, Entity, Vec<(Entity, dialogue::Choice)>) {
        let world = app.world_mut();
        let panel = {
            let mut panels = world.query_filtered::<Entity, With<crate::ui::dialogue_ui::Panel>>();
            panels.single(world).expect("the dialogue panel is showing")
        };
        let pane = {
            let mut panes =
                world.query_filtered::<Entity, With<crate::ui::dialogue_ui::ScrollPane>>();
            panes.single(world).expect("the scroll pane is showing")
        };
        let mut buttons = world.query::<(Entity, &crate::ui::dialogue_ui::ButtonChoice)>();
        let mut buttons: Vec<(Entity, dialogue::Choice)> = buttons
            .iter(world)
            .map(|(entity, choice)| (entity, choice.choice.clone()))
            .collect();
        buttons.sort_by_key(|(entity, _)| entity.to_bits());
        (panel, pane, buttons)
    }

    fn choice_names(buttons: &[(Entity, dialogue::Choice)]) -> Vec<String> {
        let mut names: Vec<String> = buttons
            .iter()
            .map(|(_, choice)| format!("{choice:?}"))
            .collect();
        names.sort();
        names
    }

    let mut app = test_app();
    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    press_interact(&mut app);
    assert!(
        app.world().resource::<Dialogue>().is_open(),
        "interacting must open the conversation"
    );
    assert!(app.world().resource::<Dialogue>().text().is_none());
    let (panel, pane, buttons) = panel_state(&mut app);
    let topic = dialogue::Choice::Topic("about_nemi".into());
    let (topic_entity, _) = buttons
        .iter()
        .find(|(_, choice)| *choice == topic)
        .map(|(entity, choice)| (*entity, choice.clone()))
        .expect("the about-Nemi topic must be offered");
    let initial_choices = choice_names(&buttons);

    // Hover the topic: the highlight follows, and neither the panel,
    // the scroll pane, nor any button entity changes.
    app.world_mut()
        .entity_mut(topic_entity)
        .insert(PickingInteraction::Hovered);
    crate::ui::menu_ui::move_pointer(&mut app, topic_entity);
    app.update();
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("about_nemi")
    );
    assert_eq!(
        app.world()
            .get::<BackgroundColor>(topic_entity)
            .map(|c| c.0),
        Some(crate::ui::menu_ui::SELECTED),
        "the hovered topic must be highlighted"
    );
    assert_eq!(panel_state(&mut app), (panel, pane, buttons.clone()));

    // Press in one update: nothing is chosen yet.
    *app.world_mut()
        .get_mut::<PickingInteraction>(topic_entity)
        .expect("the topic interaction") = PickingInteraction::Pressed;
    app.update();
    assert!(
        app.world().resource::<Dialogue>().text().is_none(),
        "a press without a release must not choose the topic yet"
    );
    assert_eq!(panel_state(&mut app), (panel, pane, buttons.clone()));

    // Release in the next update: the click lands on the same entity,
    // the reply appears, and the panel and scroll pane persist onto it.
    app.world_mut()
        .trigger(crate::interaction::pointer_click(topic_entity));
    app.update();
    app.update();
    assert!(
        app.world().resource::<Dialogue>().text().is_some(),
        "the release must choose the hovered topic and show its reply"
    );
    let (reply_panel, reply_pane, reply_buttons) = panel_state(&mut app);
    assert_eq!((reply_panel, reply_pane), (panel, pane));
    let (continue_entity, _) = reply_buttons
        .iter()
        .find(|(_, choice)| *choice == dialogue::Choice::Continue)
        .map(|(entity, choice)| (*entity, choice.clone()))
        .expect("the reply must offer Continue");

    // Continue returns to a fresh topics page on the same panel.
    app.world_mut()
        .trigger(crate::interaction::pointer_click(continue_entity));
    app.update();
    app.update();
    assert!(app.world().resource::<Dialogue>().text().is_none());
    let (topics_panel, topics_pane, topic_buttons) = panel_state(&mut app);
    assert_eq!((topics_panel, topics_pane), (panel, pane));
    assert_eq!(choice_names(&topic_buttons), initial_choices);

    // Goodbye closes the dialogue and despawns the panel.
    let (goodbye_entity, _) = topic_buttons
        .iter()
        .find(|(_, choice)| *choice == dialogue::Choice::Goodbye)
        .map(|(entity, choice)| (*entity, choice.clone()))
        .expect("the topics must offer Goodbye");
    app.world_mut()
        .trigger(crate::interaction::pointer_click(goodbye_entity));
    app.update();
    app.update();
    assert!(!app.world().resource::<Dialogue>().is_open());
    let mut panels = app
        .world_mut()
        .query_filtered::<Entity, With<crate::ui::dialogue_ui::Panel>>();
    assert!(
        panels.single(app.world()).is_err(),
        "closing the dialogue must despawn the panel"
    );
}

#[test]
fn pointer_click_terminates_bubbles_and_stops_propagation_with_window_registered() {
    // Regression guard (#806): when `Window` is registered in a world,
    // `PointerTraversal` walks `ChildOf` ancestors and then jumps to a
    // `NormalizedRenderTarget::Window` target whenever the current entity lacks
    // a `Window` component, looping forever on an unchecked bare entity.
    // `pointer_click` uses `NormalizedRenderTarget::None`, so root termination
    // is guaranteed while preserving `ChildOf` bubbling and `propagate(false)`.
    #[derive(Resource, Default)]
    struct Hits(Vec<&'static str>);

    for (attach_observers, stop_on_child, expected) in [
        (false, false, &[][..]),
        (true, false, &["child", "parent"][..]),
        (true, true, &["child"][..]),
    ] {
        let mut world = World::new();
        world.register_component::<Window>();
        world.init_resource::<Hits>();

        let parent = world.spawn_empty().id();
        let child = world.spawn(ChildOf(parent)).id();
        if attach_observers {
            world
                .entity_mut(parent)
                .observe(|_click: On<PointerClick>, mut hits: ResMut<Hits>| {
                    hits.0.push("parent");
                });
            world.entity_mut(child).observe(
                move |mut click: On<PointerClick>, mut hits: ResMut<Hits>| {
                    hits.0.push("child");
                    if stop_on_child {
                        click.propagate(false);
                    }
                },
            );
        }

        world.trigger(pointer_click(child));

        assert_eq!(
            world.resource::<Hits>().0,
            expected,
            "case (attach_observers={attach_observers}, stop_on_child={stop_on_child})"
        );
    }
}

#[derive(Clone, Copy)]
enum PetVellikCase {
    WaitingCaravan,
    MovingCaravan,
    NonTameRig,
    TooFar,
    FlankBehindNose,
    Obstructed,
    MenuOpen,
    MenuActionOnly,
    CloserPickupWins,
    OverMovementLimit,
    EligibleHolstersAndIgnoresRepeat,
}

fn setup_pet_vellik_case(case: PetVellikCase) -> (App, Entity) {
    use crate::{
        crossing::{Arrival, Caravan, TameVellik, VELLIK_COLLIDER_SIZE},
        equipment::Equipment,
        player::{PET_VELLIK, Petting},
        weapon::WeaponStance,
    };

    let mut app = test_app();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(40.0, 0.2, 40.0),
        Transform::from_xyz(0.0, -0.1, 0.0),
    ));
    let arrival = match case {
        PetVellikCase::WaitingCaravan => Arrival::Waiting,
        PetVellikCase::MovingCaravan => Arrival::Moving,
        _ => Arrival::Parked,
    };
    app.world_mut().spawn(Caravan::new(arrival, 0.0));
    let mut vellik_cmd = app.world_mut().spawn((
        Name::new("Vellik"),
        Transform::from_xyz(0.0, 0.0, 0.0),
        RigidBody::Static,
        Collider::compound(vec![(
            Vec3::Y * VELLIK_COLLIDER_SIZE.y * 0.5,
            Quat::IDENTITY,
            Collider::cuboid(
                VELLIK_COLLIDER_SIZE.x,
                VELLIK_COLLIDER_SIZE.y,
                VELLIK_COLLIDER_SIZE.z,
            ),
        )]),
    ));
    if !matches!(case, PetVellikCase::NonTameRig) {
        vellik_cmd.insert(TameVellik);
    }
    let vellik = vellik_cmd.id();

    let player_pos = match case {
        PetVellikCase::TooFar => Vec3::new(
            0.0,
            0.905,
            PET_VELLIK.contact_point_m.z + INTERACT_RANGE + 0.5,
        ),
        PetVellikCase::FlankBehindNose => Vec3::new(VELLIK_COLLIDER_SIZE.x * 0.5 + 0.5, 0.905, 0.8),
        _ => Vec3::new(0.0, 0.905, PET_VELLIK.stance_offset_m.z),
    };
    let mut bag = Inventory::default();
    assert!(bag.add(ItemKind::Shortsword, 1, crate::content::test_items()));
    let mut gear = Equipment::default();
    assert_eq!(
        gear.equip(
            &mut bag,
            ItemKind::Shortsword,
            10,
            10,
            crate::content::test_items()
        ),
        Ok(true)
    );
    let player = app.world().player_entity();
    app.world_mut().entity_mut(player).insert((
        Transform::from_translation(player_pos),
        gear,
        WeaponStance::Drawn,
        Petting::Idle,
    ));
    app.world_mut().actor_data_mut::<Player>().grounded = true;

    if matches!(case, PetVellikCase::Obstructed) {
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(2.0, 2.5, 0.2),
            Transform::from_xyz(0.0, 1.0, PET_VELLIK.contact_point_m.z + 0.3),
        ));
    }
    if matches!(case, PetVellikCase::CloserPickupWins) {
        app.world_mut().spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_xyz(0.0, 1.0, PET_VELLIK.stance_offset_m.z - 0.3),
        ));
    }
    if matches!(case, PetVellikCase::OverMovementLimit) {
        let items = crate::content::test_items();
        let limits = *app.world().actor_data::<crate::attributes::CarryLimits>();
        let gear = app.world().actor_data::<Equipment>().clone();
        let mut bag = app.world_mut().actor_data_mut::<Inventory>();
        while limits.allows_movement(bag.carried_weight_hg(&gear, items)) {
            assert!(bag.add(ItemKind::LargeBoulder, 1, items));
        }
    }
    if matches!(case, PetVellikCase::MenuOpen) {
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(crate::ui::menu_ui::MenuTab::Inventory);
    }
    for _ in 0..3 {
        app.update();
    }
    (app, vellik)
}

#[test]
fn pet_vellik_guards_eligibility_and_requires_fresh_interact_press() {
    use crate::{equipment::Equipment, player::Petting, weapon::WeaponStance};

    for case in [
        PetVellikCase::WaitingCaravan,
        PetVellikCase::MovingCaravan,
        PetVellikCase::NonTameRig,
        PetVellikCase::TooFar,
        PetVellikCase::FlankBehindNose,
        PetVellikCase::Obstructed,
        PetVellikCase::MenuOpen,
        PetVellikCase::MenuActionOnly,
        PetVellikCase::CloserPickupWins,
        PetVellikCase::OverMovementLimit,
        PetVellikCase::EligibleHolstersAndIgnoresRepeat,
    ] {
        let (mut app, vellik) = setup_pet_vellik_case(case);
        let nearby = app.world().resource::<Nearby>().0;
        match case {
            PetVellikCase::WaitingCaravan
            | PetVellikCase::MovingCaravan
            | PetVellikCase::NonTameRig
            | PetVellikCase::TooFar
            | PetVellikCase::FlankBehindNose
            | PetVellikCase::Obstructed
            | PetVellikCase::MenuOpen => {
                assert_ne!(
                    nearby,
                    Some((vellik, InteractionTarget::PetVellik)),
                    "guarded case must not offer Pet Vellik"
                );
                press_interact(&mut app);
                assert!(!app.world().actor_data::<Petting>().is_active());
            }
            PetVellikCase::CloserPickupWins => {
                assert!(matches!(nearby, Some((_, InteractionTarget::Pickup(_)))));
            }
            PetVellikCase::MenuActionOnly => {
                assert_eq!(nearby, Some((vellik, InteractionTarget::PetVellik)));
                press_key(&mut app, KeyCode::Enter);
                assert!(!app.world().actor_data::<Petting>().is_active());
                assert_eq!(
                    *app.world().actor_data::<WeaponStance>(),
                    WeaponStance::Drawn
                );
            }
            PetVellikCase::OverMovementLimit => {
                assert_eq!(nearby, Some((vellik, InteractionTarget::PetVellik)));
                press_interact(&mut app);
                assert!(!app.world().actor_data::<Petting>().is_active());
                assert_eq!(
                    *app.world().actor_data::<WeaponStance>(),
                    WeaponStance::Drawn
                );
            }
            PetVellikCase::EligibleHolstersAndIgnoresRepeat => {
                assert_eq!(nearby, Some((vellik, InteractionTarget::PetVellik)));
                press_interact(&mut app);
                let first = *app.world().actor_data::<Petting>();
                assert!(
                    matches!(first, Petting::Active { target, elapsed: 0.0, .. } if target == vellik)
                );
                assert_eq!(
                    *app.world().actor_data::<WeaponStance>(),
                    WeaponStance::Holstered
                );
                assert_eq!(
                    app.world()
                        .actor_data::<Equipment>()
                        .get(crate::equipment::EquipmentSlot::MainHand),
                    Some(ItemKind::Shortsword)
                );
                assert!(app.world().resource::<Nearby>().0.is_none());

                if let Petting::Active { elapsed, .. } =
                    &mut *app.world_mut().actor_data_mut::<Petting>()
                {
                    *elapsed = 0.5;
                }
                press_interact(&mut app);
                assert!(
                    matches!(*app.world().actor_data::<Petting>(), Petting::Active { elapsed, .. } if elapsed >= 0.5),
                    "repeated interact press must not restart petting"
                );
            }
        }
    }
}
