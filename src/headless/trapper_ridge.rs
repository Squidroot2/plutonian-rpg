//! The branch at the Crossing Inn, the walk to the Trapper's camp and the
//! Clan's snare site, and the camp's cot, station, and material sources.

use super::{
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    camera::Orbit,
    content::{ContentId, RecipeStation},
    crafting::{
        ActiveCraftingStation, CraftAmount, CraftRequest, KnownRecipes, METHANE_POUCH_RECIPE,
    },
    dialogue::NoticeId,
    enemy::clear_path,
    experience::DiscoveredLocations,
    headless_harness::{
        SleepMenuChoice, gather_pickup, place_player, placed_pickups, sleep_through_menu,
    },
    interaction::{INTERACT_HEIGHT, InteractionTarget, Nearby},
    navigation::AgentSize,
    player::PLAYER_GROUND_OFFSET,
    quest::QuestJournal,
    save::{RESPAWN_DAYS, RespawnClock, RunSave, STARTING_TENT_BED},
    trapper_ridge::{
        BURROW_MOUTH_LOCAL, CAMP_LIGHT_ESCAPE_DURATION_S, CAMP_LIGHT_HOVER_LOCAL,
        CAMP_LIGHT_TRIGGER_DISTANCE_M, CAMP_LOCAL, PASS_EXIT_LOCAL, PASS_LANDING_LOCAL,
        SAW_TRAPPER_CAMP_LIGHT, SNARE_RIG_LOCAL, SnareRig, SnareRigVisual, TrapperCampLight,
    },
};
use std::f32::consts::FRAC_PI_2;

const TRAPPER_CAMP_BED: ContentId = ContentId::new("trapper_camp_bed");

pub(super) const RIDGE: Pass = Pass {
    area: AreaId::TrapperRidge,
    entrance: "trapper_pass_entrance",
    entrance_stand_offset: Vec3::new(-1.2, 0.0, 0.0),
    arrival_local: PASS_LANDING_LOCAL,
    arrival_yaw: -FRAC_PI_2,
    exit: "trapper_pass_exit",
    exit_stand_local: Vec3::new(
        PASS_EXIT_LOCAL.x + 1.2,
        PASS_EXIT_LOCAL.y,
        PASS_EXIT_LOCAL.z,
    ),
    home_yaw: FRAC_PI_2,
    obstructed: NoticeId::TrapperPassObstructed,
    bed: TRAPPER_CAMP_BED,
};

const SOURCES: [(ContentId, ItemKind); 4] = [
    (
        ContentId::new("trapper_camp_methane_ice_west"),
        ItemKind::MethaneIce,
    ),
    (
        ContentId::new("trapper_camp_methane_ice_east"),
        ItemKind::MethaneIce,
    ),
    (ContentId::new("trapper_camp_scrap_north"), ItemKind::Scrap),
    (ContentId::new("trapper_camp_scrap_south"), ItemKind::Scrap),
];

/// Open basin floor beside the rig, on the side the haul trail comes in.
const SNARE_FLOOR_LOCAL: Vec3 = Vec3::new(
    SNARE_RIG_LOCAL.x - 12.0,
    SNARE_RIG_LOCAL.y,
    SNARE_RIG_LOCAL.z,
);

#[test]
fn the_cutting_carries_the_player_both_ways_and_rolls_back_an_obstructed_landing() {
    RIDGE.assert_crossings_and_rollback();
}

#[test]
fn entering_the_ridge_charts_it_until_an_earlier_checkpoint_loads() {
    RIDGE.assert_charted_by_visiting();
}

#[test]
fn the_camp_cot_saves_on_arrival_and_recovers_the_player_at_the_camp() {
    RIDGE.assert_bed_saves_and_recovers();
}

#[test]
fn every_ridge_destination_is_walkable_both_ways() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    let sources = placed_pickups(app.world_mut());
    let world = app.world_mut();
    let instance = instance_of(world, AreaId::TrapperRidge);
    let arrival = RIDGE.arrival(world);
    let landing = ground(world, instance, arrival + Vec3::Y * 2.0);
    let ledges = [("north ledge", 19.0), ("south ledge", 72.0)];
    let places: Vec<_> = [
        ("camp", CAMP_LOCAL),
        (
            "burrow mouth",
            BURROW_MOUTH_LOCAL + Vec3::new(-0.4, 0.0, 1.6),
        ),
        ("haul trail", Vec3::new(134.0, 2.6, 36.0)),
        ("snare rig", SNARE_RIG_LOCAL + Vec3::NEG_X * 5.0),
    ]
    .into_iter()
    .chain(ledges.map(|(name, z)| (name, Vec3::new(189.0, 3.4, z))))
    .map(|(name, local)| {
        (
            name.to_owned(),
            area_point(world, AreaId::TrapperRidge, local),
        )
    })
    .collect();
    // The nodes themselves are solid, so walk to the floor an arm's length in front.
    let sources = SOURCES.map(|(id, _)| {
        let (.., position) = sources
            .iter()
            .find(|(placement, ..)| placement.id == id)
            .unwrap_or_else(|| panic!("{id} is placed"));
        (id.to_string(), *position)
    });
    for (name, place) in places.into_iter().chain(sources) {
        let goal = ground(world, instance, place + Vec3::Y * 2.0);
        assert!(
            (goal.y - place.y).abs() < 1.5,
            "{name} floor is at {goal}, not {place}"
        );
        for (from, to) in [(landing, goal), (goal, landing)] {
            route(world, AreaId::TrapperRidge, AgentSize::Humanoid, from, to);
        }
    }
}

fn hud_label(app: &App) -> String {
    let world = app.world();
    world
        .resource::<Locations>()
        .hud_label(
            world.resource::<crate::content::Areas>(),
            world.actor_data::<Player>().area,
            world.actor_data::<Transform>().translation.to_array(),
        )
        .to_owned()
}

#[test]
fn the_ridge_camp_and_snare_site_are_one_walk_that_discovers_each_place_once() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    let place = |world: &World, id: &str| {
        let locations = &world.resource::<Locations>().locations;
        let place = locations.iter().find(|place| place.id.as_str() == id);
        let place = place.expect("shipped location").clone();
        assert!(place.xp > 0, "{id} rewards discovery");
        place
    };
    let camp = place(app.world(), "trapper_camp");
    let snare = place(app.world(), "clan_snare_site");
    let discovered = |app: &App| {
        let known = &app.world().actor_data::<DiscoveredLocations>().0;
        [known.contains(&camp.id), known.contains(&snare.id)]
    };
    let start_xp = super::inn_cellar::earned_xp(app.world());
    let approach_label = hud_label(&app);

    let camp_floor = area_point(
        app.world(),
        AreaId::TrapperRidge,
        CAMP_LOCAL + Vec3::Y * 2.0,
    );
    let snare_floor = area_point(
        app.world(),
        AreaId::TrapperRidge,
        SNARE_FLOOR_LOCAL + Vec3::Y * 2.0,
    );
    assert_eq!(discovered(&app), [false, false]);
    sprint_route(&mut app, camp_floor);
    assert_eq!(discovered(&app), [true, false]);
    sprint_route(&mut app, snare_floor);
    assert_eq!(discovered(&app), [true, true]);
    assert_ne!(
        hud_label(&app),
        approach_label,
        "each end is its own Region"
    );
    let both = start_xp + u64::from(camp.xp) + u64::from(snare.xp);
    assert_eq!(super::inn_cellar::earned_xp(app.world()), both);

    let names = sheet_names(&mut app);
    assert!(names.contains(&camp.name) && names.contains(&snare.name));

    // Neither a second visit nor a reload pays again.
    sprint_route(&mut app, camp_floor);
    RIDGE.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    reload(&mut app);
    assert_eq!(discovered(&app), [true, true]);
    sprint_route(&mut app, snare_floor);
    sprint_route(&mut app, camp_floor);
    assert_eq!(super::inn_cellar::earned_xp(app.world()), both);

    // The compass is checked from the pass, with both sites ahead of the player.
    let pass_landing = RIDGE.arrival(app.world()) + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05);
    place_player(&mut app, pass_landing);
    app.world_mut().resource_mut::<Orbit>().yaw = RIDGE.arrival_yaw;
    app.update();
    let pinned = pins(app.world_mut());
    assert!(pinned.contains(&camp.id) && pinned.contains(&snare.id));
    assert!(
        app.world()
            .resource::<Locations>()
            .locations
            .iter()
            .filter(|place| place.area != AreaId::TrapperRidge)
            .all(|place| !pinned.contains(&place.id)),
        "other Areas' places stay off this compass"
    );
    RIDGE.leave(&mut app);
    let pinned = pins(app.world_mut());
    assert!(!pinned.contains(&camp.id) && !pinned.contains(&snare.id));
}

#[test]
fn the_camp_station_crafts_on_a_first_visit() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    let camp = area_point(app.world(), AreaId::TrapperRidge, CAMP_LOCAL);
    let ridge_instance = instance_of(app.world_mut(), AreaId::TrapperRidge);
    let bench = app
        .world_mut()
        .query::<(&RecipeStation, &Transform, &crate::world::AreaMember)>()
        .iter(app.world())
        .filter(|(kind, _, member)| {
            **kind == RecipeStation::CraftingStation && member.0 == ridge_instance
        })
        .map(|(_, transform, _)| transform.translation)
        .min_by(|a, b| {
            a.distance_squared(camp)
                .total_cmp(&b.distance_squared(camp))
        })
        .expect("Trapper's Ridge has a live crafting station");
    let stand = Vec3::new(bench.x, camp.y + PLAYER_GROUND_OFFSET + 0.05, bench.z + 1.3);
    place_player(&mut app, stand);
    let nearby = app.world().resource::<Nearby>().0;
    let Some((station, InteractionTarget::Craft(RecipeStation::CraftingStation))) = nearby else {
        panic!("the camp station must be in reach from {stand}: {nearby:?}");
    };
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Crafting
    );
    assert_eq!(
        app.world().resource::<ActiveCraftingStation>().0,
        Some(station)
    );

    let recipe = crate::content::test_recipes()
        .get(METHANE_POUCH_RECIPE)
        .expect("shipped methane pouch recipe");
    let items = app.world().resource::<crate::content::Items>().clone();
    app.world_mut()
        .actor_data_mut::<KnownRecipes>()
        .learn(recipe.id);
    for ingredient in &recipe.ingredients {
        let mut bag = app.world_mut().actor_data_mut::<Inventory>();
        assert!(bag.add(ingredient.item, ingredient.quantity, &items));
    }
    let crafted = |app: &App| {
        let bag = app.world().actor_data::<Inventory>();
        bag.count(recipe.output.item)
    };
    let before = crafted(&app);
    app.world_mut().trigger(CraftRequest {
        recipe: recipe.id,
        amount: CraftAmount::One,
    });
    app.world_mut().flush();
    assert_eq!(crafted(&app), before + recipe.output.quantity);
}

/// Every camp source is standing `count` times.
fn assert_sources(app: &mut App, count: usize, when: &str) {
    for (id, _) in SOURCES {
        assert_eq!(placed_count(app, id), count, "{id} {when}");
    }
}

/// Where each camp source stands, in `SOURCES` order.
fn source_sites(app: &mut App) -> Vec<Vec3> {
    let placed = placed_pickups(app.world_mut());
    SOURCES
        .iter()
        .map(|(id, _)| {
            placed
                .iter()
                .find(|(placement, ..)| placement.id == *id)
                .map(|(.., position)| *position)
                .expect("camp source stands")
        })
        .collect()
}

fn gather_sources(app: &mut App) {
    for (id, item) in SOURCES {
        let before = app.world().actor_data::<Inventory>().count(item);
        gather_pickup(app, id, -1.2);
        assert!(app.world().actor_data::<Inventory>().count(item) > before);
    }
}

#[test]
fn camp_materials_stay_gathered_until_quiet_nights_renew_them_for_regathering() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    let gathered_day = app.world().resource::<RespawnClock>().day();
    let day = |app: &App| app.world().resource::<RespawnClock>().day();
    assert_sources(&mut app, 1, "stands on arrival");
    let sites = source_sites(&mut app);
    gather_sources(&mut app);

    RIDGE.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    assert!(day(&app) < gathered_day + RESPAWN_DAYS);
    assert_sources(&mut app, 0, "stays gathered overnight");
    RIDGE.leave(&mut app);
    RIDGE.enter(&mut app);
    assert_sources(&mut app, 0, "stays gathered across a visit home");
    let carried = |app: &App| {
        let bag = app.world().actor_data::<Inventory>();
        [ItemKind::MethaneIce, ItemKind::Scrap].map(|item| bag.count(item))
    };
    let before = carried(&app);
    reload(&mut app);
    assert_sources(&mut app, 0, "stays gathered across a reload");
    assert_eq!(carried(&app), before);

    // Nothing is killed at any point: sleep alone brings the sources back.
    while day(&app) < gathered_day + RESPAWN_DAYS {
        assert_sources(&mut app, 0, "waits for its renewal day");
        RIDGE.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    }
    assert_sources(&mut app, 1, "renews once");
    for (regrown, site) in source_sites(&mut app).into_iter().zip(sites) {
        assert!(
            regrown.abs_diff_eq(site, 0.01),
            "regrows at {regrown}, not {site}"
        );
    }
    reload(&mut app);
    assert_sources(&mut app, 1, "stands once in the renewing checkpoint");
    gather_sources(&mut app);
    assert_sources(&mut app, 0, "can be gathered again");
}

#[test]
fn the_rig_shows_one_state_at_a_time_and_stands_intact_in_play() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    let shown = |app: &mut App| -> Vec<SnareRig> {
        let world = app.world_mut();
        world
            .query::<(&SnareRigVisual, &Visibility)>()
            .iter(world)
            .filter(|(_, visibility)| **visibility != Visibility::Hidden)
            .map(|(visual, _)| visual.0)
            .collect()
    };
    assert_eq!(shown(&mut app), [SnareRig::Intact]);
    let world = app.world_mut();
    *world
        .query::<&mut SnareRig>()
        .single_mut(world)
        .expect("one snare rig") = SnareRig::Shattered;
    app.update();
    assert_eq!(shown(&mut app), [SnareRig::Shattered]);
}

fn camp_lights(app: &mut App) -> Vec<(TrapperCampLight, Vec3)> {
    let world = app.world_mut();
    world
        .query::<(&TrapperCampLight, &Transform)>()
        .iter(world)
        .map(|(state, transform)| (*state, transform.translation))
        .collect()
}

fn has_clear_sight(app: &mut App, from: Vec3, to: Vec3) -> bool {
    let world = app.world_mut();
    let player = world
        .query_filtered::<Entity, With<Player>>()
        .single(world)
        .expect("one player");
    let mut state = bevy::ecs::system::SystemState::<avian3d::prelude::SpatialQuery>::new(world);
    let spatial = state.get(world).expect("spatial query available");
    let filter = avian3d::prelude::SpatialQueryFilter::from_excluded_entities([player]);
    clear_path(&spatial, &filter, from, to)
}

#[test]
fn camp_light_hovers_above_camp_darts_behind_cover_and_persists_once() {
    let mut app = playing_game();

    // Save an earlier checkpoint before visiting Trapper's Ridge.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        STARTING_TENT_BED.as_str(),
        SleepMenuChoice::SleepAndSave,
    );
    let earlier_save = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("earlier checkpoint saved")
        .clone();

    // First visit: light hovers above the camp and is visible from the outer ridge.
    RIDGE.enter(&mut app);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT)
    );
    let lights = camp_lights(&mut app);
    assert_eq!(lights.len(), 1);
    let (state, hover_world) = lights[0];
    assert!(matches!(state, TrapperCampLight::Hovering { .. }));
    let expected_hover = area_point(app.world(), AreaId::TrapperRidge, CAMP_LIGHT_HOVER_LOCAL);
    assert!(hover_world.distance(expected_hover) < 0.5);

    let outer_ridge_eye = area_point(
        app.world(),
        AreaId::TrapperRidge,
        Vec3::new(62.0, 5.4 + INTERACT_HEIGHT, -10.0),
    );
    assert!(
        has_clear_sight(&mut app, outer_ridge_eye, hover_world),
        "hovering light must be unobstructed from the approach ridge"
    );

    // Leaving before triggering cleans up the light without spending the sighting.
    RIDGE.leave(&mut app);
    assert!(camp_lights(&mut app).is_empty());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT)
    );

    // Re-entering restores the hovering light.
    RIDGE.enter(&mut app);
    assert_eq!(camp_lights(&mut app).len(), 1);

    // Advance along the approach ridge until the light startles and darts away.
    let trigger_spot = area_point(
        app.world(),
        AreaId::TrapperRidge,
        Vec3::new(
            CAMP_LIGHT_HOVER_LOCAL.x - CAMP_LIGHT_TRIGGER_DISTANCE_M + 2.0,
            6.3 + PLAYER_GROUND_OFFSET + 0.05,
            -11.0,
        ),
    );
    place_player(&mut app, trigger_spot);
    let trigger_eye = app.world().actor_data::<Transform>().translation + Vec3::Y * INTERACT_HEIGHT;

    let lights = camp_lights(&mut app);
    assert_eq!(lights.len(), 1);
    assert!(
        matches!(lights[0].0, TrapperCampLight::Fleeing { .. }),
        "approaching within closing range must startle the light"
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT),
        "sighting fact must be recorded immediately on trigger"
    );

    // Watch the light dart behind ridge cover and despawn within its flight duration.
    let max_ticks =
        az::CheckedAs::checked_as::<usize>((CAMP_LIGHT_ESCAPE_DURATION_S / 0.02).ceil())
            .expect("escape duration ticks fit in usize")
            + 20;
    let mut last_world = lights[0].1;
    let mut despawned = false;
    for _ in 0..max_ticks {
        app.update();
        let current = camp_lights(&mut app);
        if current.is_empty() {
            despawned = true;
            break;
        }
        last_world = current[0].1;
    }
    assert!(despawned, "fleeing light must despawn once out of sight");
    assert!(
        last_world.distance(hover_world) > 10.0,
        "fleeing light must dart away from the camp"
    );
    assert!(
        !has_clear_sight(&mut app, trigger_eye, last_world),
        "fleeing light must finish behind ridge cover"
    );

    // Area re-entry and reloading a later checkpoint never respawn the light.
    RIDGE.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    RIDGE.leave(&mut app);
    RIDGE.enter(&mut app);
    assert!(camp_lights(&mut app).is_empty());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT)
    );
    reload(&mut app);
    assert!(camp_lights(&mut app).is_empty());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT)
    );

    // An earlier checkpoint still allows the sighting, and leaving mid-flight
    // cleans up the visual while keeping the sighting spent.
    app.world_mut()
        .resource_mut::<RunSave>()
        .set_checkpoint(earlier_save);
    reload(&mut app);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT)
    );
    RIDGE.enter(&mut app);
    assert_eq!(camp_lights(&mut app).len(), 1);
    place_player(&mut app, trigger_spot);
    assert!(matches!(
        camp_lights(&mut app)[0].0,
        TrapperCampLight::Fleeing { .. }
    ));
    RIDGE.leave(&mut app);
    assert!(
        camp_lights(&mut app).is_empty(),
        "leaving mid-flight must clean up the light with the Area"
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(SAW_TRAPPER_CAMP_LIGHT)
    );
    RIDGE.enter(&mut app);
    assert!(camp_lights(&mut app).is_empty());
}
