use super::{
    super::{playing_game, queue_key, sprint_to_waypoint},
    crossing::defeat,
};
use crate::{
    GameState,
    combat::{Dead, Health},
    content::{ContentId, Locations, NpcId},
    dialogue::{Dialogue, Page, Screen},
    experience::{DiscoveredLocations, Experience},
    food::{EatFood, Meal},
    headless_harness::{
        SleepMenuChoice, confirm_sleep_choice, open_sleep_menu, place_player, sleep_through_menu,
        step_until, tap_key,
    },
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind},
    player::{PLAYER_GROUND_OFFSET, Player, PlayerName, PlayerWorldExt},
    save::{
        Bed, CROSSING_INN_BED, CheckpointBed, LiveAreaRecords, RespawnClock, RunSave,
        STARTING_TENT_BED, SaveAtBed, SaveSlot, TEST_WORM_NEST_BED, checkpoint_origin,
    },
    trading::Merchant,
    world::{Area, WorldLayout},
};
use bevy::{input::ButtonState, prelude::*};
use std::{
    fs,
    path::{Path, PathBuf},
    ptr,
};

#[test]
fn crossing_inn_discovers_once_and_sleep_preserves_the_tent_checkpoint() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Inn Test".into();
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let world = app.world();
    let directory = world
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let saved = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("tent checkpoint");
    assert_eq!(saved.checkpoint_bed, STARTING_TENT_BED);
    let checkpoint = ptr::from_ref(saved);
    let day = world.resource::<RespawnClock>().day();
    let mut files = fs::read_dir(&directory).expect("tent save directory");
    let save_path = files
        .next()
        .expect("one tent save")
        .expect("save entry")
        .path();
    assert!(files.next().is_none());
    let save_bytes = fs::read(&save_path).expect("tent save file");

    discover_inn(&mut app);
    talk_to_keeper(&mut app);
    sleep_at_inn(&mut app);
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), day + 1);
    assert!(world.actor_data::<Health>().is_full());
    assert!(!world.actor_data::<Meal>().has_eaten());
    assert!(ptr::eq(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("tent checkpoint"),
        checkpoint
    ));
    assert_eq!(fs::read_dir(&directory).expect("save directory").count(), 1);
    assert_eq!(fs::read(&save_path).expect("tent save file"), save_bytes);
    assert_death_restores_tent(&mut app, day);
    fs::remove_dir_all(directory).expect("remove test saves");
}

fn discover_inn(app: &mut App) {
    let inn = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == ContentId::new("inn"))
        .expect("shipped inn")
        .clone();
    let entrance = Vec3::from(inn.position);
    let ground_offset = Vec3::Y * PLAYER_GROUND_OFFSET;
    place_player(app, Vec3::new(-107.5, -1.46, 89.0) + ground_offset);
    let world = app.world();
    assert!(
        !world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&inn.id)
    );
    let xp = world.actor_data::<Experience>().0;
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Pressed);
    for waypoint in [
        (-104.0, 103.0),
        (-103.0, 114.0),
        (-104.0, 126.0),
        (-106.0, 138.0),
    ] {
        sprint_to_waypoint(app, Vec2::from(waypoint), 0.55, entrance.y);
    }
    sprint_to_waypoint(app, entrance.xz(), 0.55, entrance.y);
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    queue_key(app, KeyCode::ShiftLeft, "", ButtonState::Released);
    app.update();
    let world = app.world();
    assert!(
        world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&inn.id)
    );
    assert_eq!(world.actor_data::<Experience>().0, xp + u64::from(inn.xp));
    place_player(app, Vec3::new(-104.0, entrance.y, 126.0) + ground_offset);
    place_player(app, entrance + ground_offset);
    assert_eq!(
        app.world().actor_data::<Experience>().0,
        xp + u64::from(inn.xp)
    );
}

#[test]
fn tent_checkpoint_restores_the_innkeepers_defeated_state() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Keeper Test".into();
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );

    let world = app.world_mut();
    let directory = world
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let mut slot = SaveSlot::open(Some(directory.clone()));
    assert!(slot.load_into(
        0,
        &mut world.resource_mut::<RunSave>(),
        crate::content::test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    reload_checkpoint(&mut app);
    let restored = innkeeper(app.world_mut());
    assert_ne!(restored, keeper);
    assert!(app.world().get::<Dead>(restored).is_some());
    assert_at_origin(&app, STARTING_TENT_BED);
    fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn fresh_run_death_before_first_save_reloads_at_the_starting_point() {
    let mut app = playing_game();
    assert!(
        app.world().resource::<RunSave>().checkpoint().is_none(),
        "fresh run has no checkpoint"
    );
    let player = app.world().player_entity();
    defeat(&mut app, player);
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(&mut app);
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), 0);
    assert_eq!(world.actor_data::<Player>().area, Area::Surface);
    assert!(world.actor_data::<Player>().grounded);
    assert!(
        world
            .actor_data::<Transform>()
            .translation
            .distance(WorldLayout::Campaign.initial_spawn())
            < 0.1
    );
}

#[test]
fn checkpoint_at_the_inn_bed_loads_and_recovers_at_the_inn_without_a_new_save_point() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Inn Checkpoint".into();
    save_at_cot(&mut app);
    let day = app.world().resource::<RespawnClock>().day();
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    checkpoint_at_bed(&mut app, CROSSING_INN_BED);

    reload_checkpoint(&mut app);
    assert_at_origin(&app, CROSSING_INN_BED);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);
    let checkpoints: Vec<_> = app
        .world_mut()
        .query::<&CheckpointBed>()
        .iter(app.world())
        .map(|bed| bed.0)
        .collect();
    assert_eq!(checkpoints, [STARTING_TENT_BED]);
    let sleep_only_beds = app
        .world_mut()
        .query_filtered::<Entity, (With<Bed>, Without<CheckpointBed>)>()
        .iter(app.world())
        .count();
    assert_eq!(sleep_only_beds, 1, "the inn bed stays sleep-only");

    let player = app.world().player_entity();
    defeat(&mut app, player);
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(&mut app);
    assert_at_origin(&app, CROSSING_INN_BED);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);
    fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn checkpoint_at_an_interior_bed_loads_and_recovers_in_its_area() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Interior Test".into();
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    app.world_mut()
        .resource_mut::<crate::guard::OutpostSecurity>()
        .hostile = true;
    save_at_cot(&mut app);
    let day = app.world().resource::<RespawnClock>().day();
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    checkpoint_at_bed(&mut app, TEST_WORM_NEST_BED);

    reload_checkpoint(&mut app);
    assert_at_origin(&app, TEST_WORM_NEST_BED);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);
    let records = app.world().resource::<LiveAreaRecords>();
    assert!(
        !records.is_absent(Area::WormNest),
        "startup Area is resident"
    );
    assert!(
        records.is_absent(Area::Surface),
        "Surface reconstructs as absent"
    );
    let checkpoint_beds = app
        .world_mut()
        .query_filtered::<Entity, With<CheckpointBed>>()
        .iter(app.world())
        .count();
    assert_eq!(
        checkpoint_beds, 0,
        "no save point is exposed in the test Area"
    );

    let player = app.world().player_entity();
    defeat(&mut app, player);
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(&mut app);
    assert_at_origin(&app, TEST_WORM_NEST_BED);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);

    // Entering the Surface rebuilds it from the absent checkpoint records:
    // the defeated innkeeper stays defeated and the guards stay hostile.
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: Area::Surface,
            probe: crate::worm_nest::surface_return_probe(),
            yaw: None,
            notice: crate::world::transfer::FALL_RECOVERY_UNAVAILABLE,
            portal: None,
        });
    step_until(&mut app, 2000, |world| {
        world.actor_data::<Player>().area == Area::Surface && world.actor_data::<Player>().grounded
    });
    let restored_keeper = innkeeper(app.world_mut());
    assert_ne!(restored_keeper, keeper);
    assert!(
        app.world().get::<Dead>(restored_keeper).is_some(),
        "checkpointed innkeeper defeat survives the interior load"
    );
    assert!(
        app.world()
            .resource::<crate::guard::OutpostSecurity>()
            .hostile,
        "checkpointed guard hostility survives the interior load"
    );
    fs::remove_dir_all(directory).expect("remove test saves");
}

/// Rewrite the tent save with another bed identity, through the save
/// tool's create path, and load the fabricated file through the slot,
/// so the persisted `checkpoint_bed` is validated end to end.
fn checkpoint_at_bed(app: &mut App, bed: ContentId) {
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let tent_save = newest_save(&directory);
    let mut json = crate::save_inspector::inspect(Some(&tent_save)).expect("inspect tent save");
    json["checkpoint_bed"] = serde_json::json!(bed.as_str());
    let input = directory.join("fabricated-checkpoint.json");
    fs::write(&input, json.to_string()).expect("write fabricated checkpoint");
    let output = directory.join(format!("fabricated-{bed}.save"));
    crate::save_inspector::create(&input, &output)
        .expect("fabricated checkpoint validates and writes");
    let mut slot = SaveSlot::open(Some(directory));
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == output)
        .expect("fabricated save is listed");
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(
        slot.load_into(
            index,
            &mut run,
            crate::content::test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ),
        "fabricated checkpoint loads through the slot"
    );
    assert_eq!(
        run.checkpoint().expect("loaded checkpoint").checkpoint_bed,
        bed
    );
    *app.world_mut().resource_mut::<RunSave>() = run;
}

fn newest_save(directory: &Path) -> PathBuf {
    fs::read_dir(directory)
        .expect("test save directory")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "save"))
        .max_by_key(|path| {
            (
                fs::metadata(path).and_then(|m| m.modified()).ok(),
                path.clone(),
            )
        })
        .expect("tent save exists")
}

fn assert_at_origin(app: &App, bed: ContentId) {
    let origin = checkpoint_origin(bed).expect("checkpoint bed resolves");
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, origin.area);
    assert!(
        world.actor_data::<Player>().grounded,
        "player is grounded at the checkpoint bed in {:?}",
        origin.area
    );
    let translation = world.actor_data::<Transform>().translation;
    assert!(
        (translation.xz() - origin.arrival.xz()).length() < 0.1,
        "{bed} arrival should place the player at {:?}, got {translation:?}",
        origin.arrival
    );
}

fn innkeeper(world: &mut World) -> Entity {
    world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == NpcId::Innkeeper).then_some(entity))
        .expect("shipped innkeeper")
}

fn talk_to_keeper(app: &mut App) {
    let world = app.world_mut();
    let keeper = innkeeper(world);
    assert!(world.get::<Merchant>(keeper).is_none());
    world
        .query_filtered::<Entity, With<crate::crossing::InnAuditorStation>>()
        .single(world)
        .expect("one station reserved for the auditor");
    place_player(app, Vec3::new(-108.1, -0.24, 149.8));
    for _ in 0..2 {
        tap_key(app, KeyCode::KeyE, "e");
        assert_eq!(
            app.world().resource::<Dialogue>().selected_topic(),
            Some("sightings")
        );
        tap_key(app, KeyCode::Enter, "");
        assert!(matches!(
            app.world().resource::<Dialogue>().screen(),
            Some(Screen::Conversation { speaker, page: Page::Reply(_), .. }) if *speaker == keeper
        ));
        tap_key(app, KeyCode::Escape, "");
    }
}

fn sleep_at_inn(app: &mut App) {
    let world = app.world_mut();
    let food = ItemKind::Tuber;
    let items = crate::content::test_items();
    assert!(world.actor_data_mut::<Inventory>().add(food, 1, items));
    let key = world
        .actor_data::<Inventory>()
        .entries_of(food)
        .next()
        .expect("tuber")
        .key;
    world.trigger(EatFood(key));
    assert!(world.actor_data::<Meal>().has_eaten());
    world.actor_data_mut::<Health>().set_current(1.0);
    let approach = Vec3::new(-110.1, -0.24, 151.3);
    place_player(app, approach);
    let Some((bed, InteractionTarget::Bed)) = app.world().resource::<Nearby>().0 else {
        panic!("inn bed must be reachable from the aisle");
    };

    let day = app.world().resource::<RespawnClock>().day();
    app.world_mut().write_message(SaveAtBed(bed));
    app.update();
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);

    let day_before = open_sleep_menu(app, approach, "inn bed");
    assert_eq!(day_before, day);
    let world = app.world_mut();
    assert!(
        !world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == "Sleep and Save"),
        "the inn bed menu must not offer Sleep and Save"
    );
    confirm_sleep_choice(app, "inn bed", SleepMenuChoice::Sleep, day_before);
}

#[test]
#[should_panic(expected = "Sleep and Save is not offered at the inn bed")]
fn sleep_and_save_at_the_inn_bed_fails_loudly() {
    let mut app = playing_game();
    sleep_through_menu(
        &mut app,
        Vec3::new(-110.1, -0.24, 151.3),
        "inn bed",
        SleepMenuChoice::SleepAndSave,
    );
}

fn assert_death_restores_tent(app: &mut App, day: u32) {
    let player = app.world().player_entity();
    defeat(app, player);
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(app);
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), day);
    assert!(
        !world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&ContentId::new("inn"))
    );
    assert!(
        world
            .actor_data::<Transform>()
            .translation
            .distance(WorldLayout::Campaign.initial_spawn())
            < 0.1
    );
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
