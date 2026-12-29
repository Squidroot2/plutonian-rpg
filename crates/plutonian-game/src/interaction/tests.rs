use super::test_support::{
    choose_topic, interaction_app_with, leave_modal, press_interact, press_key,
};
use super::*;
use crate::{
    GameState,
    combat::{ActorDefeated, ConfirmedHit, Dead},
    content::{
        CollectedPickups, ContentId, Items, NpcId, PlacedPickup, Recipe, RecipeStation,
        test_recipes,
    },
    crafting::{
        ActiveCraftingStation, CraftAmount, CraftRequest, CraftingPlugin, HEALING_POTION_RECIPE,
        KnownRecipes, METHANE_POUCH_RECIPE,
    },
    dialogue::{self, Dialogue, DialogueCatalog, DialogueClick, NoticeId, Speaker},
    experience::{Experience, ExperiencePlugin},
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    inventory::{Inventory, ItemKind, Pickup},
    nemi,
    player::{CharacterProgress, Player, PlayerWorldExt as _},
    player_menu::PlayerMenu,
    quest::{
        CONTAIN_THE_HUSHCAPS, FIND_YOUR_FOOTING, FactId, GREET_THE_CARAVAN, LAST_LIGHT,
        MYCELIUM_GOAL, QuestAction, QuestDefinition, QuestEvent, QuestJournal, QuestOutcome,
        QuestPlugin, QuestProgress, QuestStatus, TOVANS_CRAFTING, TOVANS_MYCELIUM,
        restore_test_journal, test_relay_journal,
    },
    save::{
        ActiveBed, Bed, CROSSING_INN_BED, CheckpointBed, RespawnClock, STARTING_TENT_BED,
        TEST_WORM_NEST_BED,
    },
    storage::{ChestId, ChestStorage},
    test_app::finish_app,
    trading::{ActiveMerchant, BuyFromMerchant, Scrip, ShopUnlocks, TradingPlugin, item_prices},
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::prelude::*;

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
        assert!(journal.expects_fact(FactId::new("returned_beacon_core")));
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

const FOOTING_STEPS: [QuestAction; 6] = [
    QuestAction::RanToBeacon,
    QuestAction::SprintedToDummy,
    QuestAction::DodgedBesideDummy,
    QuestAction::ReachedTrainingGround,
    QuestAction::JumpedNarrowFissure,
    QuestAction::SprintJumpedWideFissure,
];

fn footing_journal_to_report(journal: &mut QuestJournal) {
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    for action in FOOTING_STEPS {
        journal.record(action);
    }
    assert!(journal.expects_fact(FactId::new("reported_find_your_footing")));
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
                "drill_active" => journal.record_fact(FactId::new("accepted_find_your_footing")),
                "drill_complete" => footing_journal_to_report(&mut journal),
                "repeat_visit" => journal.record_fact(crate::quest::TALKED_TO_NEMI),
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
        assert!(journal.has_fact(crate::quest::TALKED_TO_NEMI));
        assert!(journal.has_fact(FactId::new("referred_to_orren")));
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(
            journal.expects_fact(FactId::new("accepted_find_your_footing")),
            "Nemi's referral should start on the Speak to Orren objective"
        );
        assert!(
            !journal.expects(QuestAction::RanToBeacon),
            "the beacon run must wait until the player speaks with Orren"
        );
    }
    press_key(&mut app, KeyCode::Enter);
    assert!(
        !shows_topic(&mut app, OUT_OF_PRACTICE),
        "the spent choice disappears once Nemi has sent the player to Orren"
    );
    close_dialogue(&mut app);

    // Speaking with Orren after Nemi's referral gives the drill briefing and
    // advances Find Your Footing to the first exercise.
    let mut referred = test_app();
    referred
        .world_mut()
        .resource_mut::<QuestJournal>()
        .record_fact(FactId::new("referred_to_orren"));
    spawn_orren(&mut referred);
    press_interact(&mut referred);
    assert!(
        topic_offered(referred.world(), NpcId::Orren, ACCEPT_TOPIC),
        "Orren must offer the drill briefing when the player is on Speak to Orren"
    );
    referred
        .world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some(ACCEPT_TOPIC.to_owned()));
    press_key(&mut referred, KeyCode::Enter);
    assert_orren_reply(referred.world(), DRILL_ACCEPTED);
    {
        let journal = referred.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::RanToBeacon));
    }
    close_dialogue(&mut referred);

    for case in ["orren_dead", "hostile", "drill_active", "drill_complete"] {
        let mut app = test_app();
        app.world_mut()
            .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            match case {
                "orren_dead" => journal.sync_dead_npcs([NpcId::Orren]),
                "hostile" => journal.sync_guard_hostility(true),
                "drill_active" => journal.record_fact(FactId::new("accepted_find_your_footing")),
                _ => footing_journal_to_report(&mut journal),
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

pub(super) fn assert_reply(world: &World, npc: NpcId, (topic, outcome): Reached) {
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
            Speaker::new(NpcId::Orren, AreaId::NivalisBasin, 0.35),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ))
        .id()
}

fn orren_topic_shown(app: &mut App, topic: &str) -> bool {
    topic_offered(app.world(), NpcId::Orren, topic)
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
                    .get_resource_or_init::<Hostility>()
                    .raise(OUTPOST_GROUP);
            }
            "dead_report_due" => {
                let mut journal = app.world_mut().resource_mut::<QuestJournal>();
                footing_journal_to_report(&mut journal);
                journal.record_npc_death(NpcId::Orren, "Orren");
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
                assert!(journal.expects_fact(FactId::new("reported_find_your_footing")));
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
                QuestOutcome::Failed(_)
            ));
            assert_eq!(journal.take_completion_xp(), 0);
        }
        if case == "dead_report_due" {
            let journal = app.world().resource::<QuestJournal>();
            assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
            assert!(!journal.expects_fact(FactId::new("reported_find_your_footing")));
        }
        close_dialogue(&mut app);
    }
}

#[test]
fn installing_the_core_consumes_it_once_and_requires_the_solo_objective() {
    let mut journal = crate::quest::test_journal();
    let mut inventory = Inventory::default();
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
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
    interaction_app_with(|_| {})
}

#[test]
fn bed_refuses_combat_on_the_alarm_frame_and_opens_after_disengagement() {
    use crate::{combat::CombatPlugin, guard::GuardPost, save::SaveNotice};
    let mut app = interaction_app();
    app.add_plugins(CombatPlugin).init_resource::<Hostility>();
    let bed = app
        .world_mut()
        .spawn((Bed, Transform::from_xyz(0., 0.45, -2.)))
        .id();
    let guard = app.world_mut().spawn(GuardPost::West).id();
    finish_app(&mut app, 3);
    app.world_mut()
        .resource_mut::<Hostility>()
        .raise(OUTPOST_GROUP);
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
    // The player stands in Nivalis Basin: an interior checkpoint bed and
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

/// The inn bed prompt is offered while its authored refusals refuse,
/// but executing the prompt rechecks the same decision from the live
/// journal, so a change between prompt and use is honored.
#[test]
fn inn_bed_rechecks_the_authored_refusal_at_use_not_at_the_prompt() {
    let mut app = test_app();
    let bed = app
        .world_mut()
        .spawn((
            CheckpointBed(CROSSING_INN_BED),
            Transform::from_xyz(0.0, 0.45, -2.0),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((bed, InteractionTarget::Bed))
    );

    let use_prompt = |app: &mut App| {
        app.world_mut().resource_mut::<Nearby>().0 = Some((bed, InteractionTarget::Bed));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        run_interact_once(app.world_mut());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    };

    // Accepting the hunt after the prompt was offered changes the
    // refusal the use shows, instead of the unstarted one.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_fact(FactId::new("accepted_inn_infestation"));
    use_prompt(&mut app);
    let expected = app
        .world()
        .resource::<DialogueCatalog>()
        .notice_text(NoticeId::InnBedStoreroomRemains)
        .to_owned();
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(expected.as_str())
    );
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert_eq!(app.world().resource::<ActiveBed>().0, None);

    // Completing the hunt after the prompt was offered opens the menu
    // instead of showing the refusal the prompt carried.
    app.world_mut().resource_mut::<Dialogue>().clear();
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .complete_inn_infestation();
    use_prompt(&mut app);
    assert!(app.world().resource::<Dialogue>().text().is_none());
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    assert_eq!(app.world().resource::<ActiveBed>().0, Some(bed));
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
            .expects_fact(crate::quest::TALKED_TO_NEMI)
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
        CorpseLoot::new(ItemKind::WormMeat, AreaId::NivalisBasin),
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
    assert!(journal.expects_fact(crate::quest::TALKED_TO_NEMI));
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
            .expects_fact(crate::quest::TALKED_TO_NEMI)
    );
    press_key(&mut app, KeyCode::Enter);
    let world = app.world();
    let journal = world.resource::<QuestJournal>();
    assert!(journal.has_fact(crate::quest::TALKED_TO_NEMI));
    assert!(journal.is_complete(LAST_LIGHT));
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
        0
    );
    assert_nemi_reply(world, EARLY_CORE_RETURNED);
    assert_shown_text_teaches_rest(world);
}

/// Collecting the core after the Nemi meeting is recorded (the
/// ordinary briefing-first path) reports the after-meeting notice:
/// the pending-vs-recorded distinction the milestone fact carries.
#[test]
fn collecting_the_core_after_meeting_nemi_reports_the_after_meeting_notice() {
    let mut app = test_app();
    let core = app
        .world_mut()
        .spawn((Target::Core, Transform::from_xyz(0.0, 0.45, -1.0)))
        .id();
    app.world_mut()
        .spawn((nemi::speaker(), Transform::from_xyz(0.0, 0.0, -2.0)));
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_fact(crate::quest::TALKED_TO_NEMI);

    press_interact(&mut app);
    let world = app.world();
    let journal = world.resource::<QuestJournal>();
    assert!(journal.has_occurred(QuestAction::RecoveredCore));
    assert!(journal.has_fact(crate::quest::TALKED_TO_NEMI));
    assert!(!journal.expects_fact(crate::quest::TALKED_TO_NEMI));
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
                .notice_text(NoticeId::BeaconCoreRecoveredAfterMeeting)
        ),
        "recovering the core after meeting Nemi reports the after-meeting notice"
    );
}

fn topic_offered(world: &World, npc: NpcId, id: &str) -> bool {
    let profile = world
        .resource::<DialogueCatalog>()
        .profile(npc)
        .expect("NPC profile must be loaded");
    assert!(
        profile.topic(id).is_some(),
        "a checked topic ID must exist in {npc:?}'s profile"
    );
    offered_topics(world, npc).iter().any(|topic| topic == id)
}

/// The topic IDs `npc` lists for the player right now, in authored order.
pub(super) fn offered_topics(world: &World, npc: NpcId) -> Vec<String> {
    let profile = world
        .resource::<DialogueCatalog>()
        .profile(npc)
        .expect("NPC profile must be loaded");
    let empty_skills = crate::skills::SkillRanks::default();
    let skills = world
        .get::<crate::skills::SkillRanks>(world.player_entity())
        .unwrap_or(&empty_skills);
    let can_trade = match world.resource::<Dialogue>().screen() {
        Some(dialogue::Screen::Conversation { speaker, .. }) => world
            .get::<crate::trading::Merchant>(*speaker)
            .is_some_and(|merchant| {
                world
                    .get_resource::<ShopUnlocks>()
                    .is_some_and(|unlocks| unlocks.is_unlocked(merchant.id()))
            }),
        _ => false,
    };
    let guards_hostile = world
        .get_resource::<Hostility>()
        .is_some_and(|hostility| hostility.is_hostile(OUTPOST_GROUP));
    let context = dialogue::DialogueContextRef {
        journal: world.resource::<QuestJournal>(),
        inventory: world.actor_data::<Inventory>(),
        items: world.resource::<Items>(),
        skills,
        known_powers: world.actor_data::<crate::powers::KnownPowers>(),
        order_rank: *world.actor_data::<crate::order::OrderRank>(),
        background: None,
        can_trade,
        guards_hostile,
    };
    profile
        .available_topics(&context)
        .map(|topic| topic.id.clone())
        .collect()
}

fn shows_topic(app: &mut App, id: &str) -> bool {
    topic_offered(app.world(), NpcId::Nemi, id)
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
            .expects_fact(crate::quest::TALKED_TO_NEMI)
    );
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(!shows_topic(&mut app, RETURN_BEACON_CORE));
    assert!(shows_topic(&mut app, LAST_LIGHT.key()));
    press_key(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects_fact(FactId::new("returned_beacon_core"))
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
            .expects_fact(crate::quest::TALKED_TO_NEMI)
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
            .expects_fact(crate::quest::TALKED_TO_NEMI)
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::BeaconCore),
        1
    );
}

#[test]
fn corpse_selection_checks_sight_and_reach_and_looting_rejects_the_wrong_area() {
    let mut app = test_app();
    let corpse = app
        .world_mut()
        .spawn((
            Name::new("Ice worm"),
            Transform::from_xyz(0.0, 0.0, -2.0),
            CorpseLoot::new(ItemKind::WormMeat, AreaId::NivalisBasin),
        ))
        .id();

    press_interact(&mut app);
    assert!(app.world().resource::<Nearby>().0.is_none());

    app.world_mut().entity_mut(corpse).insert(Dead);
    app.world_mut()
        .get_mut::<CorpseLoot>(corpse)
        .expect("loot")
        .area = AreaId::OldRelay;
    press_interact(&mut app);
    assert!(app.world().resource::<LootTarget>().0.is_none());

    app.world_mut()
        .get_mut::<CorpseLoot>(corpse)
        .expect("loot")
        .area = AreaId::NivalisBasin;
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
fn dead_tovan_leaves_no_interaction_or_trade_before_or_after_unlock() {
    use crate::content::NpcId;
    use crate::quest::{TOVANS_MYCELIUM, test_relay_journal};

    let mut app = test_app();
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    for id in journal
        .defeat_requirement(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("cavern defeat requirement")
        .placements
    {
        journal.record_defeat(id);
    }
    journal.record(QuestAction::CaravanArrived);
    app.insert_resource(journal);
    let world = app.world_mut();
    for id in NpcId::CARAVAN.into_iter().filter(|id| *id != NpcId::Tovan) {
        world.spawn((id, Dead));
    }
    world.spawn((
        NpcId::Tovan,
        Speaker::new(NpcId::Tovan, AreaId::NivalisBasin, 1.0),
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

    app.world_mut()
        .resource_mut::<ShopUnlocks>()
        .unlock(crate::content::ShopId::new("tovan"));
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
        assert!(journal.expects_fact(FactId::new("showed_tovan_mycelium")));
    }
    assert!(
        !app.world()
            .resource::<ShopUnlocks>()
            .is_unlocked(crate::content::ShopId::new("tovan"))
    );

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
    assert!(
        app.world()
            .resource::<ShopUnlocks>()
            .is_unlocked(crate::content::ShopId::new("tovan"))
    );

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
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    for id in journal
        .defeat_requirement(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("cavern defeat requirement")
        .placements
    {
        journal.record_defeat(id);
    }
    assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
    journal.take_completion_xp();
    journal
}

fn spawn_named_speaker(app: &mut App, npc: NpcId) -> Entity {
    app.world_mut()
        .spawn((
            npc,
            Speaker::new(npc, AreaId::NivalisBasin, 1.0),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id()
}

fn greet_member(app: &mut App, npc: NpcId, outcome: &'static str) {
    let speaker = spawn_named_speaker(app, npc);
    app.update();
    press_interact(app);
    choose_topic(app, "greetings");
    {
        let world = app.world();
        assert_reply(world, npc, ("greetings", outcome));
        assert!(
            world
                .resource::<QuestJournal>()
                .remembers(QuestEvent::Greeted(npc))
        );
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
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .remembers(QuestEvent::Greeted(npc))
    );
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
            assert!(!journal.record_npc_death(NpcId::Orla, "Orla"));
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
            assert!(journal.has_fact(FactId::new("reported_cavern_hushcaps")));
            assert_eq!(
                journal.has_fact(FactId::new("accepted_greet_caravan")),
                !orla_dead
            );
            if !orla_dead {
                assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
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
fn caravan_greetings_settle_in_order_across_checkpoint_restore() {
    let mut app = test_app();
    let mut journal = cavern_return_journal();
    journal.record_fact(FactId::new("reported_cavern_hushcaps"));
    journal.record_fact(FactId::new("accepted_greet_caravan"));
    journal.record(QuestAction::CaravanArrived);
    journal.take_completion_xp();
    app.insert_resource(journal);

    greet_member(&mut app, NpcId::Orla, "orla_greeted");
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(GREET_THE_CARAVAN),
        Some("greet_isera")
    );
    greet_member(&mut app, NpcId::Tovan, "mycelium_offered");
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.status(TOVANS_MYCELIUM), Some(QuestStatus::Active));
    assert!(journal.is_tracked(TOVANS_MYCELIUM));
    let tracked = journal.tracked_quests().to_vec();
    let snapshot = journal.snapshot();
    app.insert_resource(restore_test_journal(&snapshot));
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.tracked_quests(), tracked);
    assert_eq!(journal.pending_completion_xp(), 0);
    assert!(journal.remembers(QuestEvent::Greeted(NpcId::Orla)));
    assert!(journal.remembers(QuestEvent::Greeted(NpcId::Tovan)));

    greet_member(&mut app, NpcId::Isera, "isera_greeted");
    greet_member(&mut app, NpcId::Vey, "vey_greeted");
    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    assert!(journal.is_complete(GREET_THE_CARAVAN));
    assert!(!journal.is_tracked(GREET_THE_CARAVAN));
    assert!(journal.is_tracked(TOVANS_MYCELIUM));
    let reward = journal
        .completion_reward(GREET_THE_CARAVAN)
        .expect("greeting reward");
    assert_eq!(journal.take_completion_xp(), reward);
    let restored = restore_test_journal(&journal.snapshot());
    assert!(restored.is_complete(GREET_THE_CARAVAN));
    assert_eq!(restored.pending_completion_xp(), 0);
}

#[test]
fn unavailable_topics_cannot_record_greetings_or_meeting_facts() {
    let mut app = test_app();
    let speaker = spawn_named_speaker(&mut app, NpcId::Orla);
    app.update();
    press_interact(&mut app);
    stale_topic_choice(&mut app, "greetings");
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .remembers(QuestEvent::Greeted(NpcId::Orla))
    );
    close_dialogue(&mut app);
    app.world_mut().despawn(speaker);

    let met_ilo = FactId::new("met_ilo");
    spawn_named_speaker(&mut app, NpcId::Ilo);
    app.update();
    press_interact(&mut app);
    stale_topic_choice(&mut app, "accept_waystones");
    assert!(app.world().resource::<Dialogue>().text().is_none());
    assert!(!app.world().resource::<QuestJournal>().has_fact(met_ilo));
    choose_topic(&mut app, "ask_waystones");
    assert_reply(
        app.world(),
        NpcId::Ilo,
        ("ask_waystones", "waystones_briefed"),
    );
    assert!(app.world().resource::<QuestJournal>().has_fact(met_ilo));
}

#[test]
fn tovans_late_greeting_still_counts_after_his_mycelium_quest_turns_in() {
    let mut app = test_app();
    let mut journal = cavern_return_journal();
    journal.record_fact(FactId::new("reported_cavern_hushcaps"));
    journal.record_fact(FactId::new("accepted_greet_caravan"));
    journal.record(QuestAction::CaravanArrived);
    journal.record_fact(FactId::new("accepted_tovan_mycelium"));
    journal.record_fact(FactId::new("showed_tovan_mycelium"));
    assert!(journal.is_complete(TOVANS_MYCELIUM));
    journal.take_completion_xp();
    app.insert_resource(journal);

    greet_member(&mut app, NpcId::Tovan, "tovan_greeted");
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
    assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
}

#[test]
fn tovans_early_greeting_is_credited_when_greet_the_caravan_starts() {
    let mut app = test_app();
    let mut journal = cavern_return_journal();
    journal.record(QuestAction::CaravanArrived);
    app.insert_resource(journal);

    greet_member(&mut app, NpcId::Tovan, "mycelium_offered");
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
    assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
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
        .insert_resource(crate::content::test_npcs())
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
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    for id in journal
        .defeat_requirement(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("cavern defeat requirement")
        .placements
    {
        journal.record_defeat(id);
    }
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
            Speaker::new(NpcId::Tovan, AreaId::NivalisBasin, 1.0),
            crate::crossing::tovan_merchant(),
            Transform::from_xyz(0.0, 0.0, -1.0),
        ))
        .id()
}

pub(crate) fn crafting_entry(app: &App) -> (&QuestDefinition, &QuestProgress) {
    app.world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
        .expect("accepted crafting quest")
}

pub(crate) fn buy_pouches(app: &mut App, tovan: Entity, quantity: u32) {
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

fn use_workshop_station(app: &mut App, tovan: Entity, recipe: &Recipe, runs: u32) {
    let world = app.world_mut();
    let station_x = INTERACT_RANGE + 1.0;
    let station = crate::test_app::spawn_crafting_station(
        world,
        recipe.station,
        AreaId::default(),
        Vec3::new(station_x, INTERACT_HEIGHT, -1.0),
    );
    let member = *world
        .get::<crate::world::AreaMember>(station)
        .expect("station owner");
    world.entity_mut(tovan).insert(member);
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
    assert!(
        app.world()
            .resource::<ShopUnlocks>()
            .is_unlocked(crate::content::ShopId::new("tovan"))
    );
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
    use_workshop_station(&mut app, tovan, recipe, runs);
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
            .expects_fact(FactId::new("reported_tovan_crafting"))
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
fn killing_tovan_before_trade_unlock_never_offers_crafting() {
    let (mut app, tovan) = crafting_quest_app();
    press_interact(&mut app);
    app.world_mut().entity_mut(tovan).insert(Dead);
    app.world_mut().write_message(ActorDefeated(tovan));
    press_key(&mut app, KeyCode::Enter);
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert!(
        !app.world()
            .resource::<ShopUnlocks>()
            .is_unlocked(crate::content::ShopId::new("tovan"))
    );
    let journal = app.world().resource::<QuestJournal>();
    // The greeting was never accepted, so the mycelium quest never started.
    assert_eq!(journal.status(TOVANS_MYCELIUM), None);
    assert_eq!(journal.status(TOVANS_CRAFTING), None);
    assert!(!journal.can_start_on_fact(TOVANS_CRAFTING, FactId::new("accepted_tovan_crafting")));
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
    // Simulate a renewing placement: the component copies the flag from
    // the placement at spawn, and gathering must stamp its cooldown.
    app.world_mut()
        .insert_resource(crate::save::RespawnClock::default());
    let mut marker = PlacedPickup {
        id: placement.id,
        area: AreaId::OldRelay,
        renews: true,
    };
    let entity = app
        .world_mut()
        .spawn((stack, marker, Transform::from_xyz(0.0, 0.0, -1.0)))
        .id();

    press_interact(&mut app);
    assert!(app.world().resource::<CollectedPickups>().0.is_empty());
    assert!(app.world().get_entity(entity).is_ok());

    marker.area = AreaId::NivalisBasin;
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
    // The gather day starts the regrowth cooldown: the clock still sits
    // on its starting day, so the stamp is that day.
    let clock_day = app.world().resource::<RespawnClock>().day();
    assert_eq!(
        app.world()
            .resource::<RespawnClock>()
            .gathered_pickup_day(marker.id),
        Some(clock_day)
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
            .expects_fact(crate::quest::TALKED_TO_NEMI)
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
        .show(crate::player_menu::MenuTab::Inventory);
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
    RootOutOfReachContactInReach,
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
        // The root is beyond prompt reach of the player origin, but the
        // contact point on the Vellik's head is inside it (#1170).
        PetVellikCase::RootOutOfReachContactInReach => Vec3::new(
            0.0,
            0.905,
            PET_VELLIK.contact_point_m.z + INTERACT_RANGE - 0.32,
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
            .show(crate::player_menu::MenuTab::Inventory);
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
        PetVellikCase::RootOutOfReachContactInReach,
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
            PetVellikCase::RootOutOfReachContactInReach => {
                assert_eq!(
                    nearby,
                    Some((vellik, InteractionTarget::PetVellik)),
                    "the contact point in reach offers petting even when the root is not"
                );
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

fn single_threaded_interaction_app() -> App {
    use bevy::ecs::schedule::SingleThreadedExecutor;

    let mut app = interaction_app_with(|_| {});
    for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
    finish_app(&mut app, 3);
    app
}

#[test]
#[ignore = "measurement harness for #1170 comparing interaction candidate work; run with --features workload-counters -- --ignored --nocapture"]
fn measure_interaction_candidate_work() {
    use crate::workload::{Counter, record, take};
    use std::time::Instant;
    use strum::VariantArray as _;

    let mut app = single_threaded_interaction_app();
    let world = app.world_mut();
    let mut x = 50.0_f32;
    for _ in 0..300 {
        world.spawn((
            Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 1.0),
            Transform::from_xyz(x, 0.0, -50.0),
        ));
        world.spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_xyz(x, 0.27, 50.0),
        ));
        x += 10.0;
    }
    let near = world
        .spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_xyz(0.0, 0.27, -2.0),
        ))
        .id();
    world.flush();
    record(true);
    for _ in 0..10 {
        app.update();
    }
    record(false);
    let counts = take();
    let get = |counter: Counter| {
        counts[Counter::VARIANTS
            .iter()
            .position(|known| *known == counter)
            .expect("counter exists")]
    };
    eprintln!(
        "interaction candidates/frame={} eligibility checks/frame={} line probes/frame={}",
        get(Counter::InteractionCandidates) / 10,
        get(Counter::InteractionEligibilityChecks) / 10,
        get(Counter::LineProbes) / 10
    );
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(entity, _)| entity),
        Some(near),
        "the near pickup stays selected among distant candidates"
    );
    let start = Instant::now();
    for _ in 0..200 {
        app.update();
    }
    eprintln!("interaction update per frame={:?}", start.elapsed() / 200);
}

#[cfg(feature = "workload-counters")]
#[test]
fn distant_candidates_skip_eligibility_checks() {
    use crate::workload::{Counter, record, take};
    use bevy::ecs::system::RunSystemOnce as _;
    use strum::VariantArray as _;

    let mut app = single_threaded_interaction_app();
    let world = app.world_mut();
    let mut x = 50.0_f32;
    for _ in 0..120 {
        world.spawn((
            Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 1.0),
            Transform::from_xyz(x, 0.0, -50.0),
        ));
        world.spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_xyz(x, 0.27, 50.0),
        ));
        x += 10.0;
    }
    let speaker = world
        .spawn((
            Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, 1.0),
            Transform::from_xyz(0.0, 0.0, -2.0),
        ))
        .id();
    world.flush();
    record(true);
    app.world_mut()
        .run_system_once(find_target)
        .expect("targeting runs");
    record(false);
    let counts = take();
    let get = |counter: Counter| {
        counts[Counter::VARIANTS
            .iter()
            .position(|known| *known == counter)
            .expect("counter exists")]
    };
    assert_eq!(
        get(Counter::InteractionCandidates),
        241,
        "every candidate is still visited by the distance pre-check"
    );
    assert_eq!(
        get(Counter::InteractionEligibilityChecks),
        1,
        "only the near speaker reaches catalog eligibility"
    );
    assert_eq!(get(Counter::LineProbes), 1);
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((speaker, InteractionTarget::Talk))
    );
}

#[test]
fn targeting_keeps_offset_and_transformed_child_points() {
    use crate::crossing::RepairableWaystone;

    let mut app = test_app();
    let settle = |app: &mut App| {
        for _ in 0..3 {
            app.update();
        }
    };

    // The pickup point sits PICKUP_INTERACTION_OFFSET above its
    // translation: place the point inside INTERACT_RANGE at prompt
    // height while the translation itself is outside it, deriving both
    // distances from the constants so retuning them keeps the case.
    // Moving out of reach and back, then collecting, exercises
    // approach, removal and execution.
    let pickup_offset = PICKUP_INTERACTION_OFFSET;
    let point_distance =
        (INTERACT_RANGE * INTERACT_RANGE - pickup_offset * pickup_offset / 2.0).sqrt();
    let pickup_position = Vec3::new(0.0, INTERACT_HEIGHT - pickup_offset, -point_distance);
    let pickup = app
        .world_mut()
        .spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            Transform::from_translation(pickup_position),
        ))
        .id();
    settle(&mut app);
    assert!(
        matches!(app.world().resource::<Nearby>().0, Some((e, InteractionTarget::Pickup(_))) if e == pickup),
        "offset pickup point in reach must be selected"
    );
    app.world_mut()
        .get_mut::<Transform>(pickup)
        .expect("pickup position")
        .translation
        .z = -(INTERACT_RANGE + pickup_offset);
    settle(&mut app);
    assert_eq!(app.world().resource::<Nearby>().0, None);
    app.world_mut()
        .get_mut::<Transform>(pickup)
        .expect("pickup position")
        .translation = pickup_position;
    settle(&mut app);
    assert!(
        matches!(app.world().resource::<Nearby>().0, Some((e, InteractionTarget::Pickup(_))) if e == pickup),
        "returning into reach must reselect the pickup"
    );
    let before = app.world().actor_data::<Inventory>().count(ItemKind::Scrap);
    press_interact(&mut app);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
        before + 1,
        "executing the selected pickup collects it"
    );
    assert!(app.world().get_entity(pickup).is_err());

    // A waystone is a scene child: its local translation is far away
    // while its global glass point is in reach, and moving the parent
    // moves the offered point with it.
    let parent = app
        .world_mut()
        .spawn(Transform::from_xyz(100.0, 0.0, -2.0))
        .id();
    let waystone = app
        .world_mut()
        .spawn((
            RepairableWaystone(ContentId::new("waystone_west_bend")),
            ChildOf(parent),
            Transform::from_xyz(-100.0, 0.45, 0.0),
        ))
        .id();
    settle(&mut app);
    assert!(
        matches!(app.world().resource::<Nearby>().0, Some((e, InteractionTarget::Waystone(_))) if e == waystone),
        "global waystone point in reach must be selected"
    );
    app.world_mut()
        .get_mut::<Transform>(parent)
        .expect("parent position")
        .translation
        .x = 120.0;
    settle(&mut app);
    assert_eq!(
        app.world().resource::<Nearby>().0,
        None,
        "moving the parent out of reach removes the waystone prompt"
    );
    app.world_mut()
        .get_mut::<Transform>(parent)
        .expect("parent position")
        .translation
        .x = 100.0;
    settle(&mut app);
    assert!(
        matches!(app.world().resource::<Nearby>().0, Some((e, InteractionTarget::Waystone(_))) if e == waystone),
        "moving the parent back restores the waystone prompt"
    );
    app.world_mut().despawn(parent);
    settle(&mut app);
    assert_eq!(app.world().resource::<Nearby>().0, None);

    // Non-global branches keep their local point for transformed
    // children, exactly as `interaction` computes it today.
    let parent = app
        .world_mut()
        .spawn(Transform::from_xyz(50.0, 0.0, 50.0))
        .id();
    let child_pickup = app
        .world_mut()
        .spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            ChildOf(parent),
            Transform::from_translation(pickup_position),
        ))
        .id();
    settle(&mut app);
    assert!(
        matches!(app.world().resource::<Nearby>().0, Some((e, InteractionTarget::Pickup(_))) if e == child_pickup),
        "child pickup keeps its local interaction point"
    );
    app.world_mut().despawn(parent);
    settle(&mut app);
    assert_eq!(app.world().resource::<Nearby>().0, None);
}
