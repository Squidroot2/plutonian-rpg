use super::{
    super::{
        playing_game,
        transfer::{power_relay, use_portal, wait_for_transfer},
    },
    assert_profile_pieces,
    crossing::defeat,
};
use crate::{
    GameState,
    combat::Dead,
    content::{
        Areas, ContentId, Items, Locations, NpcId, RecipeStation, Recipes, test_npcs,
        test_placements,
    },
    crafting::{CraftAmount, CraftRequest, KnownRecipes},
    dialogue::{Dialogue, DialogueCatalog, Screen},
    experience::{DiscoveredLocations, Experience, test_support::earned},
    headless_harness::{SleepMenuChoice, load_session, place_player, sleep_through_menu, tap_key},
    interaction::{InteractionTarget, Nearby, ReadableNotice},
    inventory::Inventory,
    player::{CharacterProgress, PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    player_menu::{MenuTab, PlayerMenu},
    quest::QuestJournal,
    save::{RunSave, checkpoint_origin},
    skills::SkillRanks,
    ui::{compass::CompassPin, map_ui::MapSheet},
    world::AreaId,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;

const ILO_CAMP_LOCATION_ID: ContentId = ContentId::new("ilos_camp");
pub(super) const ILO_CAMP_BED: ContentId = ContentId::new("ilo_camp_bed");
const ILO_COUNT_BOOK_ID: ContentId = ContentId::new("ilo_count_book");
const FLATS_FLOOR_Y: f32 = -1.46;

fn cot_approach() -> Vec3 {
    checkpoint_origin(&crate::content::test_areas(), ILO_CAMP_BED)
        .expect("Ilo's camp cot resolves to a Nivalis Basin origin")
        .arrival
}

fn basin_count_book(app: &App) -> (crate::content::ReadableNoticeDefinition, Vec3) {
    let areas = app.world().resource::<Areas>();
    let site = areas
        .get(AreaId::NivalisBasin)
        .expect("Nivalis Basin is catalogued")
        .readable_notices
        .iter()
        .find(|site| site.id == ILO_COUNT_BOOK_ID)
        .expect("the count book is a Basin readable site")
        .clone();
    let point = Vec3::from_array(
        areas
            .local_to_world(AreaId::NivalisBasin, site.anchor_local)
            .expect("the count book anchor resolves to a world point"),
    );
    (site, point)
}

fn assert_single_count_book(app: &mut App, site: &crate::content::ReadableNoticeDefinition) {
    let mut query = app.world_mut().query::<&ReadableNotice>();
    let mut books = query
        .iter(app.world())
        .filter(|notice| notice.id == site.id && notice.area == AreaId::NivalisBasin);
    let book = books
        .next()
        .expect("the catalog count book spawns in Nivalis Basin");
    assert_eq!(
        book.label, site.prompt,
        "the book offers the catalog prompt"
    );
    assert_eq!(
        book.notice, site.notice,
        "the book shows the catalog notice"
    );
    assert!(
        books.next().is_none(),
        "exactly one count book fixture spawns"
    );
}

fn assert_at_cot_origin(app: &App) {
    let origin = checkpoint_origin(&crate::content::test_areas(), ILO_CAMP_BED)
        .expect("Ilo's camp cot origin");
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
            assert!(found.is_none(), "expected exactly one Ilo in Nivalis Basin");
            found = Some((entity, dead, has_collider));
        }
    }
    found.expect("Ilo must spawn at his camp in Nivalis Basin")
}

fn map_shows_location(app: &mut App, location_name: &str) -> bool {
    let sheet = {
        let world = app.world_mut();
        let mut sheets = world.query::<(Entity, &MapSheet, &mut ComputedNode)>();
        let (sheet, _, mut computed) = sheets
            .iter_mut(world)
            .find(|(_, sheet, _)| sheet.0 == AreaId::NivalisBasin)
            .expect("the Map tab spawns a Nivalis Basin sheet");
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
    let camp_center = Vec3::from_array(
        location
            .position_world(app.world().resource::<crate::content::Areas>())
            .expect("camp center"),
    );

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
            .checkpoint_bed(),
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
    let (site, book) = basin_count_book(&app);
    assert_single_count_book(&mut app, &site);
    place_player(
        &mut app,
        Vec3::new(book.x - 1.0, FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET, book.z),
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
        .notice_text(site.notice)
        .to_owned();
    assert!(
        matches!(
            app.world().resource::<Dialogue>().screen(),
            Some(Screen::Notice(text)) if text == &expected_notice
        ),
        "reading the count book must display the catalog site's notice"
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    // Ilo spawns with his catalog profile and ordinary conversation does not start the waystone repair quest.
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
            ilo_post().x + 1.2,
            FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET,
            ilo_post().z - 1.2,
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
        "ordinary conversation must not start the waystone repair quest"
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
    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
    use_portal(&mut app, AreaId::OldRelay, "exit");
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert_single_count_book(&mut app, &site);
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
    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
    use_portal(&mut app, AreaId::OldRelay, "exit");
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert_single_count_book(&mut app, &site);
    let (_, dead, has_collider) = find_ilo(app.world_mut());
    assert!(
        dead && !has_collider,
        "Ilo must stay dead across Area changes after reload"
    );
}

#[test]
fn ilo_camp_bench_crafts_a_recipe() {
    let mut app = playing_game();
    let recipe = app
        .world()
        .resource::<Recipes>()
        .all()
        .find(|recipe| recipe.station == RecipeStation::CraftingStation)
        .expect("shipped catalog has bench recipes")
        .clone();

    // Learn the recipe, grant its required skills, and stock its ingredients.
    // (Recipe catalog/validation and generic crafting are covered elsewhere;
    // this test only proves Ilo's bench is reachable and opens crafting.)
    let items = app.world().resource::<Items>().clone();
    {
        let world = app.world_mut();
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

    let cot = cot_approach();
    let bench = app
        .world_mut()
        .query::<(&RecipeStation, &Transform)>()
        .iter(app.world())
        .filter(|(kind, _)| **kind == RecipeStation::CraftingStation)
        .map(|(_, transform)| transform.translation)
        .min_by(|a, b| a.distance_squared(cot).total_cmp(&b.distance_squared(cot)))
        .expect("Ilo's camp has a live crafting station");
    place_player(
        &mut app,
        Vec3::new(bench.x + 1.3, FLATS_FLOOR_Y + PLAYER_GROUND_OFFSET, bench.z),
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

fn ilo_post() -> Vec3 {
    test_placements()
        .npc_post(NpcId::Ilo, &crate::content::test_areas())
        .expect("Ilo is placed")
}
