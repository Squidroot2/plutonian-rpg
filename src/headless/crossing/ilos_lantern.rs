//! Headless integration checks for Ilo's belt lantern (#1075).

use super::{super::playing_game, FLATS_FLOOR, crossing::defeat, ilo_camp::ILO_CAMP_BED};
use crate::{
    GameState,
    attributes::PriceMultiplier,
    combat::CombatState,
    content::{ContentId, ItemKind, Items, NpcId, PlacedPickup},
    dialogue::{Dialogue, Screen},
    headless_harness::{
        SleepMenuChoice, encounter, gather_pickup, load_session, place_player, sleep_through_menu,
        step_until, tap_key,
    },
    interaction::pointer_click,
    inventory::{DropRequest, Inventory},
    lantern::{LANTERN_LIGHT_RANGE_M, LanternLight, LanternState, RestoreLantern, WornLantern},
    player::{PLAYER_GROUND_OFFSET, PlayerWorldExt},
    quest::{QuestAction, QuestJournal, WAYSTONE_REPAIR},
    save::{EncounterId, checkpoint_origin},
    storage::{ChestId, ChestStorage},
    trading::item_prices,
    ui::{
        lantern_tips::LANTERN_TIP_ID,
        settings::TutorialsEnabled,
        storage_ui::{StorageAction, StorageRow, StorageSide, TransferAmount},
        tutorial::TutorialTips,
        tutorial_popup::TutorialPopupRow,
    },
};
use bevy::prelude::*;

const LANTERN_PICKUP_ID: ContentId = ContentId::new("deep_roost_ilos_lantern");

fn cot_approach() -> Vec3 {
    checkpoint_origin(&crate::content::test_areas(), ILO_CAMP_BED)
        .expect("Ilo's camp cot resolves to a Nivalis Basin origin")
        .arrival
}

fn ilo_approach(world: &mut World) -> Vec3 {
    let pos = world
        .query::<(&NpcId, &Transform)>()
        .iter(world)
        .find_map(|(&id, transform)| (id == NpcId::Ilo).then_some(transform.translation))
        .expect("Ilo spawns in Nivalis Basin");
    Vec3::new(pos.x + 1.2, FLATS_FLOOR + PLAYER_GROUND_OFFSET, pos.z - 1.2)
}

fn find_ilo(world: &mut World) -> Entity {
    world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, &id)| (id == NpcId::Ilo).then_some(entity))
        .expect("Ilo spawns in Nivalis Basin")
}

fn close_dialogue(app: &mut App) {
    if app.world().resource::<Dialogue>().is_open() {
        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
    }
}

fn offer_topic_and_select(app: &mut App, approach: Vec3, topic: &str, select: bool) -> bool {
    close_dialogue(app);
    place_player(app, approach);
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    let mut seen = Vec::new();
    let mut found = false;
    for _ in 0..16 {
        let Some(current) = app.world().resource::<Dialogue>().selected_topic() else {
            break;
        };
        if current == topic {
            found = true;
            if select {
                tap_key(app, KeyCode::Enter, "");
                app.update();
            }
            break;
        }
        if seen.iter().any(|existing| existing == current) {
            break;
        }
        seen.push(current.to_owned());
        tap_key(app, KeyCode::ArrowDown, "");
        app.update();
    }
    if !select {
        close_dialogue(app);
    }
    found
}

fn worn_lantern_count(world: &mut World) -> usize {
    world.query::<&WornLantern>().iter(world).count()
}

fn active_lantern_lights(world: &mut World) -> Vec<(f32, bool)> {
    world
        .query_filtered::<&PointLight, With<LanternLight>>()
        .iter(world)
        .map(|light| (light.range, light.shadow_maps_enabled))
        .collect()
}

#[test]
fn lantern_full_lifecycle_pick_up_dead_toggle_restore_toggle_save_reload_and_refusals() {
    let mut app = playing_game();

    // Before pickup: not owned, no belt visual, no light, toggle does nothing.
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState::default()
    );
    assert_eq!(worn_lantern_count(app.world_mut()), 0);
    assert!(active_lantern_lights(app.world_mut()).is_empty());
    tap_key(&mut app, KeyCode::KeyT, "t");
    app.update();
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState::default()
    );

    // Pick up the dead lantern from the deep roost floor among the shed membranes.
    gather_pickup(&mut app, LANTERN_PICKUP_ID, 0.8);
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::IlosLantern),
        1
    );
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: false,
            ever_lit: false,
            lit: false,
        }
    );
    // Belt model spawns once picked up, but stays dark with no PointLight.
    step_until(&mut app, 60, |world| worn_lantern_count(world) == 1);
    assert!(active_lantern_lights(app.world_mut()).is_empty());

    // Cannot find or add a second copy.
    let items = app.world().resource::<Items>().clone();
    assert!(
        !app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::IlosLantern, 1, &items),
        "unique lantern cannot be added twice"
    );

    // Try to toggle while dead: stays off and never lit.
    tap_key(&mut app, KeyCode::KeyT, "t");
    app.update();
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: false,
            ever_lit: false,
            lit: false,
        }
    );
    assert!(active_lantern_lights(app.world_mut()).is_empty());

    assert_lantern_refuses_drop_sale_and_storage(&mut app, &items);

    // With no battery in the bag, restoring is refused and the lantern stays dead.
    let batteries_before = app
        .world()
        .actor_data::<Inventory>()
        .count(ItemKind::Battery);
    app.world_mut().trigger(RestoreLantern);
    app.update();
    assert!(
        !app.world().actor_data::<LanternState>().restored,
        "restoring without a battery must be refused"
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        batteries_before,
        "a refused restore spends nothing"
    );

    // Give two batteries and restore: spends exactly one battery, still dark, cannot repeat.
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 2, &items)
    );
    app.world_mut().trigger(RestoreLantern);
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        1,
        "restoring must spend exactly one battery"
    );
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: true,
            ever_lit: false,
            lit: false,
        },
        "lantern must start dark when first restored"
    );
    assert!(active_lantern_lights(app.world_mut()).is_empty());

    // Repeating RestoreLantern spends no extra battery.
    app.world_mut().trigger(RestoreLantern);
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Battery),
        1
    );

    // Toggle on (works in combat too): spawns warm 8 m PointLight with no shadow maps.
    *app.world_mut().resource_mut::<CombatState>() = CombatState::Engaged;
    tap_key(&mut app, KeyCode::KeyT, "t");
    app.update();
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: true,
            ever_lit: true,
            lit: true,
        }
    );
    let lights = active_lantern_lights(app.world_mut());
    assert_eq!(lights, vec![(LANTERN_LIGHT_RANGE_M, false)]);

    // Toggle off while still in combat.
    tap_key(&mut app, KeyCode::KeyT, "t");
    app.update();
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: true,
            ever_lit: true,
            lit: false,
        }
    );
    assert!(active_lantern_lights(app.world_mut()).is_empty());
    *app.world_mut().resource_mut::<CombatState>() = CombatState::Clear;

    assert_lantern_persists_across_saves(&mut app);
}

fn assert_lantern_refuses_drop_sale_and_storage(app: &mut App, items: &Items) {
    // Dropping is refused.
    let lantern_key = app
        .world()
        .actor_data::<Inventory>()
        .entries_of(ItemKind::IlosLantern)
        .next()
        .expect("lantern in bag")
        .key;
    tap_key(app, KeyCode::KeyI, "i");
    app.update();
    app.world_mut().trigger(DropRequest {
        key: lantern_key,
        quantity: 1,
    });
    app.update();
    tap_key(app, KeyCode::Escape, "");
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::IlosLantern),
        1,
        "dropping Ilo's lantern must be refused"
    );

    // Selling is refused (no trade price in catalog).
    assert_eq!(
        item_prices(items, ItemKind::IlosLantern, PriceMultiplier::default()),
        None,
        "Ilo's lantern must have no trade price"
    );

    // Storing in a chest is carrying: stand beside the Lamp chest,
    // open it, store the lantern, and retrieve it again.
    place_player(app, Vec3::new(8.0, 0.08, -3.55));
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Storage,
        "interacting with Lamp chest must open storage"
    );
    let store_button = app
        .world_mut()
        .query::<(Entity, &StorageAction)>()
        .iter(app.world())
        .find_map(|(entity, &action)| {
            (action
                == StorageAction::Transfer(
                    StorageRow::Entry(StorageSide::Backpack, ItemKind::IlosLantern, lantern_key),
                    TransferAmount::One,
                ))
            .then_some(entity)
        })
        .expect("backpack lantern transfer button exists in storage UI");
    app.world_mut().trigger(pointer_click(store_button));
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::IlosLantern),
        0,
        "storing Ilo's lantern moves it out of the backpack"
    );
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::IlosLantern),
        1,
        "the chest holds the single lantern copy"
    );
    let retrieve_button = app
        .world_mut()
        .query::<(Entity, &StorageAction)>()
        .iter(app.world())
        .find_map(|(entity, &action)| match action {
            StorageAction::Transfer(
                StorageRow::Entry(StorageSide::Chest, ItemKind::IlosLantern, _),
                TransferAmount::One,
            ) => Some(entity),
            _ => None,
        })
        .expect("chest lantern transfer button exists in storage UI");
    app.world_mut().trigger(pointer_click(retrieve_button));
    app.update();
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::IlosLantern),
        1,
        "retrieving returns the lantern to the backpack"
    );
    assert_eq!(
        app.world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::IlosLantern),
        0,
        "the chest no longer holds a copy"
    );
    let close_button = app
        .world_mut()
        .query::<(Entity, &StorageAction)>()
        .iter(app.world())
        .find_map(|(entity, &action)| (action == StorageAction::Close).then_some(entity))
        .expect("storage close button");
    app.world_mut().trigger(pointer_click(close_button));
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
}

fn assert_lantern_persists_across_saves(app: &mut App) {
    // Toggle back on, save at Ilo's cot, and reload: state, belt model, and light persist,
    // and the deep roost pickup does not respawn.
    tap_key(app, KeyCode::KeyT, "t");
    app.update();
    sleep_through_menu(
        app,
        cot_approach(),
        "cot save with lit lantern",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(app);
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: true,
            ever_lit: true,
            lit: true,
        }
    );
    step_until(app, 60, |world| {
        worn_lantern_count(world) == 1 && !active_lantern_lights(world).is_empty()
    });
    assert!(
        !app.world_mut()
            .query::<&PlacedPickup>()
            .iter(app.world())
            .any(|pickup| pickup.id == LANTERN_PICKUP_ID),
        "collected lantern must not respawn on reload"
    );

    // Also confirm saving with the lantern turned off preserves ever_lit=true, lit=false.
    tap_key(app, KeyCode::KeyT, "t");
    app.update();
    sleep_through_menu(
        app,
        cot_approach(),
        "cot save with unlit restored lantern",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(app);
    assert_eq!(
        *app.world().actor_data::<LanternState>(),
        LanternState {
            owned: true,
            restored: true,
            ever_lit: true,
            lit: false,
        }
    );
    step_until(app, 60, |world| worn_lantern_count(world) == 1);
    assert!(active_lantern_lights(app.world_mut()).is_empty());
}

#[test]
fn sawjaw_behaves_identically_with_lantern_on_and_off() {
    fn run_probe(lit: bool) -> (bool, usize, Vec3) {
        let mut app = playing_game();
        // One fixed tick per frame: otherwise the leftover fixed-step time from asset
        // loading decides which frame gets a second tick, shifting `woke_tick` by one.
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .set_timestep(crate::test_app::STEP);
        let items = app.world().resource::<Items>().clone();
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::IlosLantern,
            1,
            &items
        ));
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 1, &items)
        );
        app.update();
        app.world_mut().trigger(RestoreLantern);
        app.update();
        if lit {
            tap_key(&mut app, KeyCode::KeyT, "t");
        } else {
            // `tap_key` spends two frames, one for the press and one for the release.
            app.update();
            app.update();
        }
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            !active_lantern_lights(app.world_mut()).is_empty(),
            lit,
            "lantern light state must match lit={lit}"
        );

        let sawjaw = encounter(
            app.world_mut(),
            EncounterId::Added(ContentId::new("bat_cave_west_sawjaw")),
        );
        let initial_pos = app
            .world()
            .get::<Transform>(sawjaw)
            .expect("sawjaw pose")
            .translation;

        // Stand just outside the bat_cave mouth (x < -27): Sawjaw must stay asleep either way.
        place_player(
            &mut app,
            Vec3::new(-31.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 198.0),
        );
        for _ in 0..40 {
            app.update();
        }
        let stayed_asleep_outside = app
            .world()
            .get::<Transform>(sawjaw)
            .expect("sawjaw pose")
            .translation
            .distance(initial_pos)
            < 0.05;

        // Step inside the mouth chamber and record the exact tick the Sawjaw leaves its roost.
        place_player(
            &mut app,
            Vec3::new(-19.0, FLATS_FLOOR + PLAYER_GROUND_OFFSET, 198.0),
        );
        let mut woke_tick = None;
        for tick in 1..=120 {
            app.update();
            let pos = app
                .world()
                .get::<Transform>(sawjaw)
                .expect("sawjaw pose")
                .translation;
            if pos.distance(initial_pos) > 0.1 {
                woke_tick = Some(tick);
                break;
            }
        }
        for _ in 0..30 {
            app.update();
        }
        let final_pos = app
            .world()
            .get::<Transform>(sawjaw)
            .expect("sawjaw pose")
            .translation;
        (
            stayed_asleep_outside,
            woke_tick.expect("sawjaw must wake inside chamber"),
            final_pos,
        )
    }

    let (off_asleep, off_tick, off_pos) = run_probe(false);
    let (on_asleep, on_tick, on_pos) = run_probe(true);
    assert!(
        off_asleep && on_asleep,
        "lantern must never wake Sawjaws outside their chamber"
    );
    assert_eq!(
        on_tick, off_tick,
        "Sawjaw must wake on the exact same tick with lantern on vs off"
    );
    assert!(
        on_pos.distance(off_pos) < 0.05,
        "Sawjaw flight must match with lantern on ({on_pos}) vs off ({off_pos})"
    );
}

#[test]
fn telling_ilo_works_before_or_after_repair_quest_and_death_blocks_nothing() {
    // 1. Before the repair quest starts: mention_lantern is one-time and keeps the lantern.
    {
        let mut app = playing_game();
        let approach = ilo_approach(app.world_mut());
        assert!(
            !offer_topic_and_select(&mut app, approach, "mention_lantern", false),
            "topic must not appear before picking up the lantern"
        );
        gather_pickup(&mut app, LANTERN_PICKUP_ID, 0.8);
        app.update();

        assert!(offer_topic_and_select(
            &mut app,
            approach,
            "mention_lantern",
            true
        ));
        assert!(matches!(
            app.world().resource::<Dialogue>().screen(),
            Some(Screen::Conversation {
                page: crate::dialogue::Page::Reply(_),
                ..
            })
        ));
        close_dialogue(&mut app);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::IlosLantern),
            1,
            "telling Ilo must not remove the lantern"
        );
        assert!(
            app.world()
                .resource::<QuestJournal>()
                .has_fact(crate::quest::FactId::new("mentioned_ilos_lantern"))
        );
        assert!(
            !offer_topic_and_select(&mut app, approach, "mention_lantern", false),
            "lantern conversation must be one-time"
        );
    }

    // 2. After completing the repair quest: still offered once.
    {
        let mut app = playing_game();
        {
            let mut journal = app.world_mut().resource_mut::<QuestJournal>();
            journal
                .record_declared_fact(
                    &crate::quest::test_facts(),
                    crate::quest::FactId::new("accepted_waystone_repair"),
                )
                .expect("shipped fact");
            journal.record(QuestAction::LitRoadWaystones);
            journal
                .record_declared_fact(
                    &crate::quest::test_facts(),
                    crate::quest::FactId::new("reported_waystone_repair"),
                )
                .expect("shipped fact");
            assert!(journal.is_complete(WAYSTONE_REPAIR));
        }
        gather_pickup(&mut app, LANTERN_PICKUP_ID, 0.8);
        app.update();
        let approach = ilo_approach(app.world_mut());
        assert!(offer_topic_and_select(
            &mut app,
            approach,
            "mention_lantern",
            true
        ));
        close_dialogue(&mut app);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::IlosLantern),
            1
        );
    }

    // 3. With Ilo dead: lantern pickup, restore, and toggle work with nothing blocked.
    {
        let mut app = playing_game();
        let ilo = find_ilo(app.world_mut());
        defeat(&mut app, ilo);
        app.update();
        gather_pickup(&mut app, LANTERN_PICKUP_ID, 0.8);
        let items = app.world().resource::<Items>().clone();
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 1, &items)
        );
        app.update();
        app.world_mut().trigger(RestoreLantern);
        app.update();
        tap_key(&mut app, KeyCode::KeyT, "t");
        app.update();
        assert!(app.world().actor_data::<LanternState>().lit);
        assert!(!active_lantern_lights(app.world_mut()).is_empty());
    }
}

#[test]
fn lantern_tutorial_tip_returns_on_reload_only_if_never_lit_and_respects_tutorials_toggle() {
    let mut app = playing_game();
    let items = app.world().resource::<Items>().clone();
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::IlosLantern, 1, &items)
    );
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 1, &items)
    );
    app.update();

    // With tutorials disabled, restoring the lantern shows no tip.
    app.world_mut().resource_mut::<TutorialsEnabled>().0 = false;
    app.update();
    app.world_mut().trigger(RestoreLantern);
    app.update();
    app.update();
    assert_eq!(
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id),
        None,
        "lantern tip must not appear when tutorials are disabled"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<&Node, With<TutorialPopupRow>>()
            .single(app.world())
            .expect("tutorial popup row")
            .display,
        Display::None,
        "no tutorial popup may be displayed while tutorials are disabled"
    );

    // Re-enabling tutorials makes the tip appear because the lantern is still unlit.
    app.world_mut().resource_mut::<TutorialsEnabled>().0 = true;
    app.update();
    app.update();
    assert_eq!(
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id),
        Some(LANTERN_TIP_ID),
        "lantern tip must appear once tutorials are enabled for an unlit restored lantern"
    );

    // Save and reload before ever lighting the lantern: tip returns.
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "cot save with restored unlit lantern",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    app.update();
    assert!(
        !app.world().actor_data::<LanternState>().ever_lit,
        "lantern must still be never-lit after reload"
    );
    assert_eq!(
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id),
        Some(LANTERN_TIP_ID),
        "lantern tip must return after reload when never lit"
    );

    // Light the lantern, save, and reload: tip does not return.
    tap_key(&mut app, KeyCode::KeyT, "t");
    app.update();
    assert!(app.world().actor_data::<LanternState>().ever_lit);
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "cot save after lighting lantern",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    app.update();
    assert!(app.world().actor_data::<LanternState>().ever_lit);
    assert_eq!(
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id),
        None,
        "lantern tip must not return after reload once ever lit"
    );
}
