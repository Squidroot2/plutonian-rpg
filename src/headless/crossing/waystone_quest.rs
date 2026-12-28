use super::{super::playing_game, FLATS_FLOOR, crossing::defeat, waystones};
use crate::{
    GameState,
    combat::{CombatState, Dead, Hit},
    content::{
        ContentId, ItemKind, Items, NpcId, PlacedPickup, Placements, RecipeStation, test_items,
        test_placements,
    },
    crafting::{CraftAmount, CraftRequest, ILO_BENCH_SITE, KnownRecipes},
    crossing::{REPAIRABLE_WAYSTONES, WaystoneRepairs, WaystoneState},
    dialogue::{Dialogue, DialogueCatalog, NoticeId, Screen},
    experience::{Experience, test_support::earned},
    headless_harness::{
        SleepMenuChoice, encounter, gather_pickup, load_session, place_player, sleep_through_menu,
        step_until, tap_key,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby, pointer_click},
    inventory::{Inventory, Pickup},
    player::{CharacterProgress, PLAYER_GROUND_OFFSET, PlayerWorldExt},
    quest::{QuestJournal, QuestStatus, WAYSTONE_REPAIR},
    save::{EncounterId, ILO_CAMP_BED, checkpoint_origin},
    ui::loot_ui::LootAction,
    world::{AreaId, WorldLayout},
};
use bevy::prelude::*;

const BATTERY_RECIPE_ID: ContentId = ContentId::new("battery");

fn cot_approach() -> Vec3 {
    checkpoint_origin(ILO_CAMP_BED)
        .expect("Ilo's camp cot resolves to a Nivalis Basin origin")
        .arrival
}

fn ilo_approach() -> Vec3 {
    Vec3::new(
        ilo_post().x + 1.2,
        FLATS_FLOOR + PLAYER_GROUND_OFFSET,
        ilo_post().z - 1.2,
    )
}

fn nemi_approach() -> Vec3 {
    WorldLayout::Campaign.keeper() + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 1.4)
}

fn player_xp(app: &App) -> u64 {
    earned(
        app.world().actor_data::<Experience>(),
        app.world().actor_data::<CharacterProgress>(),
    )
}

fn waystone_quest_xp(app: &App) -> u64 {
    app.world()
        .resource::<QuestJournal>()
        .completion_reward(WAYSTONE_REPAIR)
        .expect("waystone_repair is catalogued")
}

fn find_ilo(world: &mut World) -> Entity {
    world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, &id)| (id == NpcId::Ilo).then_some(entity))
        .expect("Ilo spawns at his camp in Nivalis Basin")
}

fn close_dialogue(app: &mut App) {
    if app.world().resource::<Dialogue>().is_open() {
        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
    }
}

/// Stand at `approach`, open dialogue with the NPC there, and report whether
/// `topic` appears in their offered topic list.
fn npc_offers_topic(app: &mut App, approach: Vec3, topic: &str) -> bool {
    close_dialogue(app);
    place_player(app, approach);
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    let offered = {
        let mut seen = Vec::new();
        let mut found = false;
        for _ in 0..16 {
            let Some(current) = app.world().resource::<Dialogue>().selected_topic() else {
                break;
            };
            if current == topic {
                found = true;
                break;
            }
            if seen.iter().any(|existing| existing == current) {
                break;
            }
            seen.push(current.to_owned());
            tap_key(app, KeyCode::ArrowDown, "");
            app.update();
        }
        found
    };
    close_dialogue(app);
    offered
}

/// Open dialogue at `approach`, pick `topic`, and close dialogue after the reply.
fn choose_topic(app: &mut App, approach: Vec3, topic: &str) {
    close_dialogue(app);
    place_player(app, approach);
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    let mut found = false;
    for _ in 0..16 {
        if app.world().resource::<Dialogue>().selected_topic() == Some(topic) {
            tap_key(app, KeyCode::Enter, "");
            app.update();
            found = true;
            break;
        }
        tap_key(app, KeyCode::ArrowDown, "");
        app.update();
    }
    assert!(
        found,
        "expected topic {topic:?} to be offered at {approach}"
    );
    close_dialogue(app);
}

fn pull_spent_cell(app: &mut App, id: ContentId) {
    assert_eq!(
        waystones::approach(app, id),
        Some(WaystoneState::Spent),
        "waystone {id} must offer pulling its spent cell"
    );
    waystones::interact(app);
    assert_eq!(waystones::state(app, id), WaystoneState::Empty);
}

fn light_waystone(app: &mut App, id: ContentId) {
    if waystones::state(app, id) == WaystoneState::Spent {
        pull_spent_cell(app, id);
    }
    assert_eq!(
        waystones::approach(app, id),
        Some(WaystoneState::Empty),
        "waystone {id} must offer inserting a battery"
    );
    waystones::interact(app);
    assert_eq!(waystones::state(app, id), WaystoneState::Lit);
}

fn hunt_sawjaw_and_loot_membrane(app: &mut App, encounter_id: &str) {
    let sawjaw = encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new(encounter_id)),
    );
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: sawjaw,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 200, |world| {
        world.get::<Dead>(sawjaw).is_some()
            && world
                .get::<Transform>(sawjaw)
                .is_some_and(|pose| pose.translation.y < FLATS_FLOOR + 0.8)
    });
    let corpse_pos = app
        .world()
        .get::<Transform>(sawjaw)
        .expect("dead Sawjaw transform")
        .translation;
    assert!(
        app.world()
            .get::<CorpseLoot>(sawjaw)
            .expect("Sawjaw corpse loot")
            .stacks
            .iter()
            .any(|stack| stack.item == ItemKind::GulletMembrane),
        "{encounter_id} must drop a gullet membrane"
    );
    place_player(
        app,
        Vec3::new(
            corpse_pos.x,
            FLATS_FLOOR + PLAYER_GROUND_OFFSET,
            corpse_pos.z + 1.0,
        ),
    );
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Looting
    );
    let take_first = app
        .world_mut()
        .query::<(Entity, &LootAction)>()
        .iter(app.world())
        .find_map(|(entity, action)| matches!(action, LootAction::Take(0)).then_some(entity))
        .expect("Loot UI exposes Take(0)");
    app.world_mut().trigger(pointer_click(take_first));
    tap_key(app, KeyCode::Escape, "");
    step_until(app, 60, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn craft_batteries_at_ilos_bench(app: &mut App, count: u32) {
    place_player(
        app,
        Vec3::new(
            ILO_BENCH_SITE.x + 1.3,
            FLATS_FLOOR + PLAYER_GROUND_OFFSET,
            ILO_BENCH_SITE.z,
        ),
    );
    assert!(
        matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Craft(RecipeStation::CraftingStation)))
        ),
        "Ilo's crafting bench must be reachable"
    );
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Crafting
    );
    for _ in 0..count {
        app.world_mut().trigger(CraftRequest {
            recipe: BATTERY_RECIPE_ID,
            amount: CraftAmount::One,
        });
        app.update();
    }
    tap_key(app, KeyCode::Escape, "");
    step_until(app, 60, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn wait_for_combat_clear(app: &mut App) {
    step_until(app, 1_500, |world| {
        *world.resource::<CombatState>() == CombatState::Clear
    });
}

fn gather_seam_methane_ice(app: &mut App) {
    let seam_ids: Vec<ContentId> = {
        let world = app.world_mut();
        let renewing: Vec<ContentId> = world
            .resource::<Placements>()
            .renewing_pickups(AreaId::NivalisBasin)
            .map(|entry| entry.id)
            .collect();
        world
            .query::<(&PlacedPickup, &Pickup)>()
            .iter(world)
            .filter(|(placed, pickup)| {
                pickup.item == ItemKind::MethaneIce && renewing.contains(&placed.id)
            })
            .map(|(placed, _)| placed.id)
            .collect()
    };
    for id in seam_ids {
        gather_pickup(app, id, 0.25);
    }
}

fn save_and_reload_at_cot(app: &mut App) {
    wait_for_combat_clear(app);
    sleep_through_menu(
        app,
        cot_approach(),
        "travelers' cot",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(app);
}

/// A journal driven through the relay story with the cavern defeat
/// requirement satisfied, for tests that seed an open southwest gate.
fn journal_with_cavern_gate_open() -> QuestJournal {
    let mut journal = crate::quest::test_relay_journal();
    journal.offer_cavern_report();
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("reported_archive_hushcap"),
        )
        .expect("shipped fact");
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
    journal
}

#[test]
fn waystone_quest_full_road_loop_with_saves_at_each_objective() {
    let mut app = playing_game();
    let reward_xp = waystone_quest_xp(&app);

    // Nemi's waystone-keeper topic appears only once the southwest gate is open and before meeting Ilo.
    assert!(!npc_offers_topic(
        &mut app,
        nemi_approach(),
        "waystone_keeper"
    ));
    app.world_mut()
        .insert_resource(journal_with_cavern_gate_open());
    app.update();
    assert!(npc_offers_topic(
        &mut app,
        nemi_approach(),
        "waystone_keeper"
    ));

    // Carry one battery beforehand to prove Ilo still hands over his spare battery.
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 1, test_items())
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        1
    );

    // Hearing Ilo's briefing starts nothing, retires Nemi's worry, and unlocks acceptance.
    choose_topic(&mut app, ilo_approach(), "ask_waystones");
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(WAYSTONE_REPAIR),
        None
    );
    assert!(!npc_offers_topic(
        &mut app,
        nemi_approach(),
        "waystone_keeper"
    ));

    // Accepting gives one battery (on top of the carried one), teaches the recipe, and starts the quest.
    choose_topic(&mut app, ilo_approach(), "accept_waystones");
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        2
    );
    assert!(
        app.world()
            .actor_data::<KnownRecipes>()
            .knows(BATTERY_RECIPE_ID)
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(WAYSTONE_REPAIR),
        Some(QuestStatus::Active)
    );

    // Save and reload at the first objective: quest, recipe, and waystones stay in agreement.
    save_and_reload_at_cot(&mut app);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(WAYSTONE_REPAIR),
        Some(QuestStatus::Active)
    );
    assert!(
        app.world()
            .actor_data::<KnownRecipes>()
            .knows(BATTERY_RECIPE_ID)
    );
    assert!(
        REPAIRABLE_WAYSTONES
            .iter()
            .all(|&id| app.world().resource::<WaystoneRepairs>().state(id) == WaystoneState::Spent)
    );

    // Pull spent cells for scrap, gather methane ice from the seam, and loot Sawjaw membranes.
    for id in REPAIRABLE_WAYSTONES {
        pull_spent_cell(&mut app, id);
    }
    gather_seam_methane_ice(&mut app);
    for sawjaw in [
        "bat_cave_west_sawjaw",
        "bat_cave_center_sawjaw",
        "bat_cave_east_sawjaw",
    ] {
        hunt_sawjaw_and_loot_membrane(&mut app, sawjaw);
    }

    // Craft three batteries at Ilo's bench, then light every dead waystone along the road.
    craft_batteries_at_ilos_bench(&mut app, 3);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        5
    );
    for id in REPAIRABLE_WAYSTONES {
        light_waystone(&mut app, id);
    }
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("reported_waystone_repair"))
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        1
    );

    // Save and reload at the report objective.
    save_and_reload_at_cot(&mut app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("reported_waystone_repair"))
    );
    assert!(
        app.world()
            .actor_data::<KnownRecipes>()
            .knows(BATTERY_RECIPE_ID)
    );
    assert!(app.world().resource::<WaystoneRepairs>().all_lit());

    // Report back to Ilo, then confirm completion survives reload.
    let xp_before = player_xp(&app);
    choose_topic(&mut app, ilo_approach(), "report_waystones");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(WAYSTONE_REPAIR)
    );
    assert_eq!(player_xp(&app), xp_before + reward_xp);

    save_and_reload_at_cot(&mut app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(WAYSTONE_REPAIR)
    );
    assert!(
        app.world()
            .actor_data::<KnownRecipes>()
            .knows(BATTERY_RECIPE_ID)
    );
    assert!(app.world().resource::<WaystoneRepairs>().all_lit());
}

#[test]
fn waystone_quest_partial_early_found_batteries_and_all_early_completion() {
    // Part 1: light two waystones before accepting, then finish using found batteries only.
    {
        let mut app = playing_game();
        let reward_xp = waystone_quest_xp(&app);
        let items = app.world().resource::<Items>().clone();
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 3, &items)
        );
        light_waystone(&mut app, REPAIRABLE_WAYSTONES[0]);
        light_waystone(&mut app, REPAIRABLE_WAYSTONES[2]);

        choose_topic(&mut app, ilo_approach(), "ask_waystones");
        choose_topic(&mut app, ilo_approach(), "accept_waystones");
        // Found 3 - 2 used + 1 from Ilo = 2 batteries, enough for the remaining 2 without crafting.
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            2
        );
        light_waystone(&mut app, REPAIRABLE_WAYSTONES[1]);
        light_waystone(&mut app, REPAIRABLE_WAYSTONES[3]);
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .expects_fact(crate::quest::FactId::new("reported_waystone_repair"))
        );
        let xp_before = player_xp(&app);
        choose_topic(&mut app, ilo_approach(), "report_waystones");
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(WAYSTONE_REPAIR)
        );
        assert_eq!(player_xp(&app), xp_before + reward_xp);
    }

    // Part 2: light every waystone before ever meeting Ilo -> immediate completion on first talk.
    {
        let mut app = playing_game();
        let reward_xp = waystone_quest_xp(&app);
        let items = app.world().resource::<Items>().clone();
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 4, &items)
        );
        for id in REPAIRABLE_WAYSTONES {
            light_waystone(&mut app, id);
        }
        assert!(!npc_offers_topic(&mut app, ilo_approach(), "ask_waystones"));
        assert!(!npc_offers_topic(
            &mut app,
            ilo_approach(),
            "accept_waystones"
        ));
        assert!(npc_offers_topic(
            &mut app,
            ilo_approach(),
            "waystones_already_lit"
        ));

        let xp_before = player_xp(&app);
        choose_topic(&mut app, ilo_approach(), "waystones_already_lit");
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .is_complete(WAYSTONE_REPAIR)
        );
        assert!(
            app.world()
                .actor_data::<KnownRecipes>()
                .knows(BATTERY_RECIPE_ID)
        );
        assert_eq!(player_xp(&app), xp_before + reward_xp);
        assert!(!npc_offers_topic(
            &mut app,
            ilo_approach(),
            "waystones_already_lit"
        ));
    }
}

#[test]
fn waystone_quest_full_backpack_and_ilo_death_before_during_and_after() {
    // Full backpack on accepting keeps the offer open until space is freed.
    {
        let mut app = playing_game();
        let items = app.world().resource::<Items>().clone();
        let limit = Inventory::<ItemKind>::kind_limit(ItemKind::Battery);
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::Battery,
            limit,
            &items
        ));
        choose_topic(&mut app, ilo_approach(), "ask_waystones");
        choose_topic(&mut app, ilo_approach(), "accept_waystones");
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(WAYSTONE_REPAIR),
            None
        );
        assert!(
            !app.world()
                .actor_data::<KnownRecipes>()
                .knows(BATTERY_RECIPE_ID)
        );
        assert!(npc_offers_topic(
            &mut app,
            ilo_approach(),
            "accept_waystones"
        ));

        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(ItemKind::Battery, 1)
        );
        choose_topic(&mut app, ilo_approach(), "accept_waystones");
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .status(WAYSTONE_REPAIR),
            Some(QuestStatus::Active)
        );
        assert!(
            app.world()
                .actor_data::<KnownRecipes>()
                .knows(BATTERY_RECIPE_ID)
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            limit
        );
    }

    // Ilo dying before, during (both objectives), and after completion.
    enum Phase {
        Before,
        DuringLighting,
        DuringReport,
        After,
    }
    for phase in [
        Phase::Before,
        Phase::DuringLighting,
        Phase::DuringReport,
        Phase::After,
    ] {
        let mut app = playing_game();
        let items = app.world().resource::<Items>().clone();
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 4, &items)
        );
        if !matches!(phase, Phase::Before) {
            choose_topic(&mut app, ilo_approach(), "ask_waystones");
            choose_topic(&mut app, ilo_approach(), "accept_waystones");
        }
        if matches!(phase, Phase::DuringReport | Phase::After) {
            for id in REPAIRABLE_WAYSTONES {
                light_waystone(&mut app, id);
            }
        }
        if matches!(phase, Phase::After) {
            choose_topic(&mut app, ilo_approach(), "report_waystones");
        }

        let ilo = find_ilo(app.world_mut());
        defeat(&mut app, ilo);
        app.update();

        // Ilo's quest is not critical, so his death never raises the broken-thread notice.
        let doom_text = app
            .world()
            .resource::<DialogueCatalog>()
            .notice_text(NoticeId::QuestMainThreadBroken)
            .to_owned();
        assert!(
            !matches!(
                app.world().resource::<Dialogue>().screen(),
                Some(Screen::Notice(text)) if text == &doom_text
            ),
            "Ilo's death must not trigger QuestMainThreadBroken"
        );

        let journal = app.world().resource::<QuestJournal>();
        match phase {
            Phase::Before => {
                assert_eq!(journal.status(WAYSTONE_REPAIR), None);
                assert!(!journal.can_start_on_fact(
                    WAYSTONE_REPAIR,
                    crate::quest::FactId::new("accepted_waystone_repair")
                ));
                // Dead waystones still accept batteries after Ilo dies.
                light_waystone(&mut app, REPAIRABLE_WAYSTONES[0]);
            }
            Phase::DuringLighting => {
                assert_eq!(journal.status(WAYSTONE_REPAIR), Some(QuestStatus::Failed));
                assert!(!journal.is_tracked(WAYSTONE_REPAIR));
                light_waystone(&mut app, REPAIRABLE_WAYSTONES[0]);
            }
            Phase::DuringReport => {
                assert_eq!(journal.status(WAYSTONE_REPAIR), Some(QuestStatus::Failed));
                assert!(!journal.is_tracked(WAYSTONE_REPAIR));
            }
            Phase::After => {
                assert!(journal.is_complete(WAYSTONE_REPAIR));
            }
        }
    }
}

fn ilo_post() -> Vec3 {
    test_placements()
        .npc_post(NpcId::Ilo)
        .expect("Ilo is placed")
}
