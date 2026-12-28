//! Follows docs/contributing/content_authoring.md: installs the data-only
//! example over a copy of the shipped catalogs and plays it in the real game.

use crate::{
    GameState,
    content::{
        ContentId, NpcId, ShopId,
        test_support::{TempDataRoot, validate_data_root},
    },
    dialogue::{Dialogue, DialogueCatalog},
    experience::Experience,
    headless_harness::{
        SleepMenuChoice, encounter, game_with_data_root, load_session, place_player,
        sleep_through_menu, step_until, tap_key,
    },
    interaction::test_support::{choose_topic, leave_modal},
    inventory::{Inventory, ItemKind},
    player::PlayerWorldExt as _,
    quest::{QuestId, QuestJournal, QuestStatus},
    save::EncounterId,
    trading::{ActiveMerchant, Scrip, ShopUnlocks},
};
use bevy::prelude::*;
use std::path::Path;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/docs/contributing/content_example"
);
const BRISA: NpcId = NpcId::new("brisa");
const QUEST: QuestId = QuestId::new("brisa_stores");

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

/// The entries of an example list file, without its brackets.
fn entries(name: &str) -> String {
    let file = read(&Path::new(EXAMPLE).join(name));
    let (_, list) = file.split_once("\n[\n").expect("the list opens");
    let list = list.trim_end().strip_suffix(']').expect("the list closes");
    list.to_owned()
}

/// Insert `text` right after or before the last `marker` in a catalog.
fn splice(root: &Path, catalog: &str, marker: &str, text: &str, after: bool) {
    let path = root.join(catalog);
    let file = read(&path);
    let at = file
        .rfind(marker)
        .unwrap_or_else(|| panic!("{catalog} must contain {marker:?}"))
        + if after { marker.len() } else { 0 };
    let (head, tail) = file.split_at(at);
    std::fs::write(path, format!("{head}{text}{tail}")).expect("catalog writes");
}

/// The steps of the authoring guide, in order.
fn install_example(root: &Path) {
    for (folder, extension, last_listed) in [
        ("quests", "quest.ron", "\"waystone_road.quest.ron\",\n"),
        (
            "dialogue",
            "dialogue.ron",
            "\"waystone_road.dialogue.ron\",\n",
        ),
    ] {
        let module = format!("brisa.{extension}");
        std::fs::copy(
            Path::new(EXAMPLE).join(&module),
            root.join(folder).join(&module),
        )
        .expect("module copies");
        splice(
            root,
            &format!("{folder}/catalog.{extension}"),
            last_listed,
            &format!("    \"{module}\",\n"),
            true,
        );
    }
    for (catalog, fragment) in [
        ("npcs/catalog.npc.ron", "npc.ron"),
        ("shops/catalog.shop.ron", "shop.ron"),
        ("facts/catalog.fact.ron", "fact.ron"),
    ] {
        splice(root, catalog, "]", &entries(fragment), false);
    }
    let placements = "world/catalog.placement.ron";
    splice(
        root,
        placements,
        "    encounters: [\n",
        &entries("encounter.ron"),
        true,
    );
    let npc_placements = format!(
        "    npc_placements: [\n{}    ],\n",
        entries("npc_placement.ron")
    );
    splice(root, placements, ")", &npc_placements, false);
    // Merge the example's condition into the shipped rule that owns the door.
    let condition = |file: &str| {
        file.lines()
            .find(|line| line.trim_start().starts_with("when:") && line.contains("AuditorAtInn"))
            .expect("a door condition")
            .to_owned()
    };
    let rules = root.join("world/catalog.world.ron");
    let shipped = read(&rules);
    let merged = condition(&entries("world.ron"));
    std::fs::write(rules, shipped.replacen(&condition(&shipped), &merged, 1))
        .expect("world rules write");
}

fn door(world: &mut World) -> Vec3 {
    world
        .query::<(&Name, &Transform)>()
        .iter(world)
        .find_map(|(name, pose)| (name.as_str() == "Auditor room door").then_some(pose.translation))
        .expect("the inn door is spawned")
}

fn brisa(world: &mut World) -> Entity {
    world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == BRISA).then_some(entity))
        .expect("the placed NPC is spawned")
}

fn open_shop(world: &World) -> bool {
    world
        .resource::<ShopUnlocks>()
        .is_unlocked(ShopId::new("brisa"))
}

/// Choose a topic in the open conversation, check the outcome it reached,
/// and return to the topic list.
fn say(app: &mut App, topic: &str, outcome: &str) {
    choose_topic(app, topic);
    let world = app.world();
    let profile = world
        .resource::<DialogueCatalog>()
        .profile(BRISA)
        .expect("the example profile");
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(profile.outcome_text(topic, outcome))
    );
    tap_key(app, KeyCode::Enter, "");
}

#[test]
fn the_data_only_example_plays_through_the_real_game() {
    let root = TempDataRoot::copy_shipped("authoring-example");
    install_example(root.path());
    validate_data_root(root.path()).expect("the example validates with the shipped catalogs");

    let mut app = game_with_data_root(root.path());
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    load_session(&mut app);
    let worm = EncounterId::Added(ContentId::new("brisa_stores_worm"));
    encounter(app.world_mut(), worm);
    let door_closed = door(app.world_mut());

    let placed = brisa(app.world_mut());
    let at = app
        .world()
        .get::<Transform>(placed)
        .expect("placed pose")
        .translation;
    place_player(&mut app, at + Vec3::new(-1.3, 0.905, 0.0));
    tap_key(&mut app, KeyCode::KeyE, "e");
    say(&mut app, "offer_stores", "stores_accepted");
    say(&mut app, "deliver_scrap", "scrap_needed");
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::Scrap,
        3,
        crate::content::test_items()
    ));
    let scrip = app.world().actor_data::<Scrip>().get();
    say(&mut app, "deliver_scrap", "scrap_bought");
    assert!(app.world().actor_data::<Scrip>().get() > scrip);
    assert!(open_shop(app.world()));
    assert_eq!(door(app.world_mut()), door_closed);

    let xp = *app.world().actor_data::<Experience>();
    say(&mut app, "report_stores", "stores_reported");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(QUEST),
        Some(QuestStatus::Completed)
    );
    step_until(&mut app, 100, |world| {
        *world.actor_data::<Experience>() != xp && door(world) != door_closed
    });

    choose_topic(&mut app, "trade");
    app.update();
    assert_eq!(app.world().resource::<ActiveMerchant>().0, Some(placed));
    leave_modal(&mut app);

    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    assert_eq!(
        app.world().resource::<QuestJournal>().status(QUEST),
        Some(QuestStatus::Completed)
    );
    assert!(open_shop(app.world()));
    step_until(&mut app, 100, |world| door(world) != door_closed);
    brisa(app.world_mut());
    encounter(app.world_mut(), worm);
}
