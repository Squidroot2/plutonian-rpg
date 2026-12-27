use super::{
    super::{
        playing_game,
        transfer::{power_relay, use_dungeon, wait_for_transfer},
    },
    assert_profile_pieces,
    crossing::defeat,
};
use crate::{
    GameState,
    combat::{Dead, Hit},
    content::{
        CollectedPickups, ContentId, ItemKind, Items, Locations, NpcId, PlacedPickup, Placements,
        RecipeStation, Recipes, test_npcs,
    },
    crafting::{CraftAmount, CraftRequest, ILO_BENCH_SITE, KnownRecipes},
    crossing::{ILO_COUNT_BOOK_POS, ILO_POST},
    dialogue::{Dialogue, DialogueCatalog, NoticeId, Screen},
    dungeon::DungeonTarget,
    experience::{DiscoveredLocations, Experience, test_support::earned},
    headless_harness::{
        SleepMenuChoice, encounter, gather_pickup, load_session, place_player, sleep_through_menu,
        tap_key,
    },
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, Pickup},
    player::{CharacterProgress, PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    player_menu::{MenuTab, PlayerMenu},
    quest::QuestJournal,
    save::{EncounterId, ILO_CAMP_BED, RunSave, checkpoint_origin},
    skills::SkillRanks,
    ui::{compass::CompassPin, map_ui::MapSheet},
    world::Area,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;

const ILO_CAMP_LOCATION_ID: ContentId = ContentId::new("ilos_camp");
const FLATS_FLOOR_Y: f32 = -1.46;

fn cot_approach() -> Vec3 {
    checkpoint_origin(ILO_CAMP_BED)
        .expect("Ilo's camp cot resolves to a Surface origin")
        .arrival
}

fn assert_at_cot_origin(app: &App) {
    let origin = checkpoint_origin(ILO_CAMP_BED).expect("Ilo's camp cot origin");
    assert_eq!(app.world().actor_data::<Player>().area, origin.area);
    let pose = app.world().actor_data::<Transform>().translation;
    assert!(
        pose.distance(origin.arrival) < 0.75,
        "expected player beside Ilo's camp cot at {}, found {pose}",
        origin.arrival
    );
}

fn find_ilo(world: &mut World) -> (Entity, bool, bool) {
    let mut found = None;
    for (entity, &id, dead, has_collider) in world
        .query::<(Entity, &NpcId, Has<Dead>, Has<Collider>)>()
        .iter(world)
    {
        if id == NpcId::Ilo {
            assert!(found.is_none(), "expected exactly one Ilo on the Surface");
            found = Some((entity, dead, has_collider));
        }
    }
    found.expect("Ilo must spawn at his camp on the Surface")
}

fn map_shows_location(app: &mut App, location_name: &str) -> bool {
    let sheet = {
        let world = app.world_mut();
        let mut sheets = world.query::<(Entity, &MapSheet, &mut ComputedNode)>();
        let (sheet, _, mut computed) = sheets
            .iter_mut(world)
            .find(|(_, sheet, _)| sheet.0 == Area::Surface)
            .expect("the Map tab spawns a Surface sheet");
        *computed = ComputedNode {
            size: Vec2::new(640.0, 400.0),
            inverse_scale_factor: 1.0,
            ..default()
        };
        world.resource_mut::<PlayerMenu>().show(MenuTab::Map);
        sheet
    };
    app.update();
    let visible = app.world().get::<Children>(sheet).is_some_and(|children| {
        children.iter().any(|child| {
            app.world()
                .get::<Text>(child)
                .is_some_and(|text| text.0 == location_name)
        })
    });
    app.world_mut().resource_mut::<PlayerMenu>().hide();
    app.update();
    visible
}

fn compass_has_pin(app: &mut App, id: ContentId) -> bool {
    app.world_mut()
        .query::<&CompassPin>()
        .iter(app.world())
        .any(|pin| pin.0 == id)
}

fn player_xp(app: &App) -> u64 {
    earned(
        app.world().actor_data::<Experience>(),
        app.world().actor_data::<CharacterProgress>(),
    )
}

fn look_north_at(app: &mut App, target: Vec3, south_m: f32) {
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    let spot = Vec3::new(
        target.x,
        FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET,
        target.z - crate::camera::orbit_forward(0.0).z * south_m,
    );
    place_player(app, spot);
}

fn seam_pickup_ids(world: &mut World) -> Vec<ContentId> {
    let renewing: Vec<ContentId> = world
        .resource::<Placements>()
        .renewing_pickups(Area::Surface)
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
}

fn live_seam_pickups(world: &mut World, expected: &[ContentId]) -> Vec<ContentId> {
    world
        .query::<(&PlacedPickup, &Pickup)>()
        .iter(world)
        .filter(|(placed, pickup)| {
            pickup.item == ItemKind::MethaneIce && expected.contains(&placed.id)
        })
        .map(|(placed, _)| placed.id)
        .collect()
}

#[test]
fn ilo_camp_discovery_awards_xp_once_pins_map_and_compass_and_survives_cot_reload() {
    let mut app = playing_game();
    let location = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|entry| entry.id == ILO_CAMP_LOCATION_ID)
        .expect("Ilo's camp is catalogued in locations")
        .clone();
    let camp_center = Vec3::from_array(location.position);

    // Outside the camp radius beforehand: undiscovered, no compass pin, no map label.
    look_north_at(&mut app, camp_center, location.radius_m * 2.0);
    assert!(
        !app.world()
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&ILO_CAMP_LOCATION_ID)
    );
    assert!(!compass_has_pin(&mut app, ILO_CAMP_LOCATION_ID));
    assert!(!map_shows_location(&mut app, &location.name));
    let camp_xp = u64::from(location.xp);
    let xp_before = player_xp(&app);

    // Entering the camp discovers it once, awards catalog XP once, and adds compass & map pins.
    look_north_at(&mut app, camp_center, location.radius_m * 0.5);
    assert!(
        app.world()
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&ILO_CAMP_LOCATION_ID)
    );
    assert_eq!(player_xp(&app), xp_before + camp_xp);
    assert!(compass_has_pin(&mut app, ILO_CAMP_LOCATION_ID));
    assert!(map_shows_location(&mut app, &location.name));

    // Leaving and re-entering must not award XP again.
    look_north_at(&mut app, camp_center, location.radius_m * 2.0);
    look_north_at(&mut app, camp_center, location.radius_m * 0.5);
    assert_eq!(player_xp(&app), xp_before + camp_xp);

    // Save at the travelers' cot without speaking to Ilo, then reload.
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "travelers' cot",
        SleepMenuChoice::SleepAndSave,
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("cot checkpoint")
            .checkpoint_bed,
        ILO_CAMP_BED
    );
    load_session(&mut app);
    assert_at_cot_origin(&app);
    assert!(
        app.world()
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&ILO_CAMP_LOCATION_ID)
    );
    assert_eq!(player_xp(&app), xp_before + camp_xp);
    assert!(map_shows_location(&mut app, &location.name));
    look_north_at(&mut app, camp_center, location.radius_m * 2.0);
    assert!(compass_has_pin(&mut app, ILO_CAMP_LOCATION_ID));
}

#[test]
fn ilo_camp_cot_book_dialogue_and_ilos_death_persist_across_saves_and_areas() {
    let mut app = playing_game();

    // The cot works before ever speaking to Ilo.
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "travelers' cot",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    assert_at_cot_origin(&app);

    // The count book inside the tent reads as a notice.
    place_player(
        &mut app,
        Vec3::new(
            ILO_COUNT_BOOK_POS.x - 1.0,
            FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET,
            ILO_COUNT_BOOK_POS.z,
        ),
    );
    assert!(
        matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Read))
        ),
        "standing beside the count book must offer reading it, found {:?}",
        app.world().resource::<Nearby>().0
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    app.update();
    let expected_notice = app
        .world()
        .resource::<DialogueCatalog>()
        .notice_text(NoticeId::IloCountBook)
        .to_owned();
    assert!(
        matches!(
            app.world().resource::<Dialogue>().screen(),
            Some(Screen::Notice(text)) if text == &expected_notice
        ),
        "reading the count book must display NoticeId::IloCountBook"
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    // Ilo spawns with his catalog profile and offers ordinary topics without starting a quest.
    let (ilo, dead, has_collider) = find_ilo(app.world_mut());
    assert!(!dead && has_collider);
    assert_profile_pieces(
        app.world_mut(),
        ilo,
        &test_npcs().appearance(NpcId::Ilo),
        NpcId::Ilo.key(),
    );
    let journal_revision = app.world().resource::<QuestJournal>().revision();
    place_player(
        &mut app,
        Vec3::new(
            ILO_POST.x + 1.2,
            FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET,
            ILO_POST.z - 1.2,
        ),
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((ilo, InteractionTarget::Talk))
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    app.update();
    assert!(app.world().resource::<Dialogue>().is_open());
    app.world_mut().resource_mut::<Dialogue>().clear();
    assert_eq!(
        app.world().resource::<QuestJournal>().revision(),
        journal_revision,
        "talking to Ilo must not start an unimplemented quest"
    );

    // Kill Ilo and confirm his death persists across Area changes and cot save/reload.
    defeat(&mut app, ilo);
    let (_, dead, has_collider) = find_ilo(app.world_mut());
    assert!(dead && !has_collider);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_npc_dead(NpcId::Ilo)
    );

    power_relay(app.world_mut());
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    use_dungeon(&mut app, DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    let (_, dead, has_collider) = find_ilo(app.world_mut());
    assert!(
        dead && !has_collider,
        "Ilo must stay dead after Area round trip"
    );

    // The cot stays open after Ilo dies, and reloading keeps Ilo dead.
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "travelers' cot with Ilo dead",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    assert_at_cot_origin(&app);
    let (_, dead, has_collider) = find_ilo(app.world_mut());
    assert!(dead && !has_collider, "Ilo must stay dead after reload");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_npc_dead(NpcId::Ilo)
    );

    power_relay(app.world_mut());
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    use_dungeon(&mut app, DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    let (_, dead, has_collider) = find_ilo(app.world_mut());
    assert!(
        dead && !has_collider,
        "Ilo must stay dead across Area changes after reload"
    );
}

#[test]
fn ilo_camp_bench_crafts_every_learned_crafting_station_recipe() {
    let mut app = playing_game();
    let recipes: Vec<_> = app
        .world()
        .resource::<Recipes>()
        .all()
        .filter(|recipe| recipe.station == RecipeStation::CraftingStation)
        .cloned()
        .collect();
    assert!(!recipes.is_empty(), "shipped catalog has bench recipes");

    // Learn every bench recipe, grant required skills, and stock ingredients.
    let items = app.world().resource::<Items>().clone();
    {
        let world = app.world_mut();
        for recipe in &recipes {
            world.actor_data_mut::<KnownRecipes>().learn(recipe.id);
            if let Some(requirement) = recipe.requires_skill {
                let mut ranks = world.actor_data_mut::<SkillRanks>();
                if ranks.rank(requirement.id) < requirement.minimum_rank {
                    ranks.set_rank(requirement.id, requirement.minimum_rank);
                }
            }
            for ingredient in &recipe.ingredients {
                assert!(world.actor_data_mut::<Inventory>().add(
                    ingredient.item,
                    ingredient.quantity,
                    &items
                ));
            }
        }
    }

    place_player(
        &mut app,
        Vec3::new(
            ILO_BENCH_SITE.x + 1.3,
            FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET,
            ILO_BENCH_SITE.z,
        ),
    );
    assert!(
        matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Craft(RecipeStation::CraftingStation)))
        ),
        "standing beside Ilo's bench must offer the crafting station, found {:?}",
        app.world().resource::<Nearby>().0
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Crafting
    );

    for recipe in &recipes {
        let before = app
            .world()
            .actor_data::<Inventory>()
            .count(recipe.output.item);
        app.world_mut().trigger(CraftRequest {
            recipe: recipe.id,
            amount: CraftAmount::One,
        });
        app.update();
        let after = app
            .world()
            .actor_data::<Inventory>()
            .count(recipe.output.item);
        assert_eq!(
            after,
            before + recipe.output.quantity,
            "Ilo's bench must craft {}",
            recipe.id
        );
    }
}

#[test]
fn ilo_camp_methane_ice_seam_empties_persists_across_reload_and_renews() {
    let max_sleeps =
        usize::try_from(crate::trading::RESTOCK_DAYS).expect("renewal period fits in usize") * 4;
    let mut app = playing_game();
    let expected = seam_pickup_ids(app.world_mut());
    assert!(
        !expected.is_empty(),
        "Ilo's camp seam has renewing methane ice"
    );
    let expected_count = u32::try_from(expected.len()).expect("seam count fits in u32");
    assert_eq!(
        live_seam_pickups(app.world_mut(), &expected).len(),
        expected.len()
    );

    let starting_ice = app
        .world()
        .actor_data::<Inventory>()
        .count(ItemKind::MethaneIce);
    for id in &expected {
        gather_pickup(&mut app, *id, 0.25);
    }
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::MethaneIce),
        starting_ice + expected_count
    );
    assert!(live_seam_pickups(app.world_mut(), &expected).is_empty());

    // Saving at the cot and reloading keeps the seam empty.
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "travelers' cot",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    assert!(
        live_seam_pickups(app.world_mut(), &expected).is_empty(),
        "emptied methane ice seam must stay empty after reload"
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::MethaneIce),
        starting_ice + expected_count
    );

    // Start the Surface renewal clock with a disposable kill, then sleep until renewal.
    let player = app.world().player_entity();
    let worm = encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    app.world_mut().write_message(Hit {
        source: player,
        target: worm,
        damage: u16::MAX,
        contact: None,
    });
    app.update();

    let mut sleeps = 0;
    while live_seam_pickups(app.world_mut(), &expected).len() < expected.len() {
        assert!(
            sleeps < max_sleeps,
            "methane ice seam must refill when the Surface renews"
        );
        sleep_through_menu(
            &mut app,
            cot_approach(),
            "travelers' cot renewal sleep",
            SleepMenuChoice::SleepAndSave,
        );
        sleeps += 1;
    }
    let collected = &app.world().resource::<CollectedPickups>().0;
    assert!(
        expected.iter().all(|id| !collected.contains(id)),
        "renewed seam pickups must clear from CollectedPickups"
    );
}
