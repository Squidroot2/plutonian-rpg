use super::{
    super::{playing_game, queue_key, sprint_to_waypoint},
    crossing::defeat,
};
use crate::{
    GameState,
    attributes::PriceMultiplier,
    combat::{Dead, Health, Hit},
    content::{ContentId, Items, Locations, NpcId},
    crafting::KnownRecipes,
    dialogue::{Dialogue, DialogueCatalog, DialogueContextMut, NoticeId, Page, ReplyId, Screen},
    experience::{DiscoveredLocations, Experience},
    food::{EatFood, Meal},
    headless_harness::{
        SleepMenuChoice, confirm_sleep_choice, encounter, open_sleep_menu, place_player,
        sleep_through_menu, step_until, tap_key, wait_for_playable_area,
    },
    interaction::{
        CorpseLoot, INN_BED_CELLAR_REMAINS, INN_BED_KEEPER_GONE, INN_BED_RETURN_TO_KEEPER,
        INN_BED_STOREROOM_REMAINS, INN_BED_TALK_TO_KEEPER, InteractionTarget, Nearby,
        pointer_click,
    },
    inventory::{Inventory, ItemKind, Pickup},
    player::{CharacterProgress, PLAYER_GROUND_OFFSET, Player, PlayerName, PlayerWorldExt},
    quest::{INN_INFESTATION, QuestAction, QuestJournal, QuestStatus},
    save::{
        Bed, CROSSING_INN_BED, CheckpointBed, EncounterId, LiveAreaRecords, RespawnClock, RunSave,
        STARTING_TENT_BED, SaveAtBed, SaveNotice, SaveSlot, SleepWithoutSaving, TEST_WORM_NEST_BED,
        checkpoint_origin,
    },
    trading::{Merchant, Scrip, ShopUnlocks},
    ui::loot_ui::LootAction,
    world::{Area, WorldLayout},
};
use bevy::{input::ButtonState, prelude::*};
use std::{
    fs,
    path::{Path, PathBuf},
    ptr,
};

#[test]
fn tent_save_inn_plain_sleep_death_then_inn_save_and_death_recovery() {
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
    stage_completed_inn_handover(&mut app);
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

    // A successful save at the inn makes it the rollback target, in its
    // own file, without touching the tent save.
    let inn_save = save_at_inn_and_die_to_it(&mut app, &directory, &save_path, &save_bytes, day);
    let inn_day = app.world().resource::<RespawnClock>().day();

    // Loading the older tent file and then the newer inn file each
    // selects that file's own bed and snapshot.
    load_save_file(&mut app, &directory, &save_path);
    assert_at_origin(&app, STARTING_TENT_BED);
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), day);
    assert_ne!(world.actor_data::<Scrip>().0, 77);
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("tent checkpoint")
            .checkpoint_bed,
        STARTING_TENT_BED
    );
    load_save_file(&mut app, &directory, &inn_save);
    assert_at_origin(&app, CROSSING_INN_BED);
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), inn_day);
    assert_eq!(world.actor_data::<Scrip>().0, 77);
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("inn checkpoint")
            .checkpoint_bed,
        CROSSING_INN_BED
    );
    fs::remove_dir_all(directory).expect("remove test saves");
}

/// Rediscover the inn after the tent rollback, stage distinctive state,
/// save it at the inn bed, diverge live, then die and recover at the inn
/// with the saved state. Returns the inn save file.
fn save_at_inn_and_die_to_it(
    app: &mut App,
    directory: &Path,
    tent_save: &Path,
    tent_bytes: &[u8],
    tent_day: u32,
) -> PathBuf {
    discover_inn(app);
    stage_completed_inn_handover(app);
    app.world_mut().actor_data_mut::<Scrip>().0 = 77;
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::Scrap,
        2,
        crate::content::test_items(),
    ));
    sleep_through_menu(
        app,
        checkpoint_origin(CROSSING_INN_BED)
            .expect("inn checkpoint")
            .arrival,
        "inn bed",
        SleepMenuChoice::SleepAndSave,
    );
    let saved_day = app.world().resource::<RespawnClock>().day();
    assert_eq!(saved_day, tent_day + 1);
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("inn checkpoint")
        .clone();
    assert_eq!(checkpoint.checkpoint_bed, CROSSING_INN_BED);
    assert_eq!(checkpoint.player_scrip(), Scrip(77));
    assert_eq!(fs::read(tent_save).expect("tent save file"), tent_bytes);
    let inn_save = fs::read_dir(directory)
        .expect("save directory")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "save"))
        .find(|path| path != tent_save)
        .expect("one inn save beside the tent save");

    // Diverge live state after the save; death must discard it.
    app.world_mut().actor_data_mut::<Scrip>().0 = 999;
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::Battery,
        1,
        crate::content::test_items(),
    ));
    let player = app.world().player_entity();
    defeat(app, player);
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(app);
    assert_at_origin(app, CROSSING_INN_BED);
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), saved_day);
    assert_eq!(world.actor_data::<Scrip>().0, 77);
    assert!(world.actor_data::<Inventory>().count(ItemKind::Scrap) >= 2);
    assert_eq!(world.actor_data::<Inventory>().count(ItemKind::Battery), 0);
    assert!(
        world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&ContentId::new("inn"))
    );
    inn_save
}

/// Load `path` through a freshly opened slot and reload the session
/// from it, the way the title and pause pickers load a selected file.
fn load_save_file(app: &mut App, directory: &Path, path: &Path) {
    let mut slot = SaveSlot::open(Some(directory.to_owned()));
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == path)
        .expect("save file is listed");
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
        "saved file loads through the slot"
    );
    *app.world_mut().resource_mut::<RunSave>() = run;
    reload_checkpoint(app);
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
    // Keep each target within the frame budget even after sprint stamina runs out.
    const MAX_LEG_M: f32 = 20.0;
    for waypoint in [
        (-104.0, 103.0),
        (-103.0, 114.0),
        (-104.0, 126.0),
        (-104.0, 150.0),
        (-94.0, 171.0),
        (-70.0, 189.0),
        (-48.0, 210.0),
        (-39.0, 233.0),
        (-50.0, 253.0),
        (-74.0, 271.0),
        (-95.0, 291.0),
        (-104.0, 315.0),
        (-102.0, 339.0),
        (-87.0, 359.0),
        (-63.0, 375.0),
        (-51.0, 395.0),
        (-57.0, 415.0),
        (-77.0, 433.0),
        (-98.0, 453.0),
        (-109.0, 474.0),
        (entrance.x, entrance.z),
    ] {
        let start = app.world().actor_data::<Transform>().translation.xz();
        for target in crate::route_probe::segment_samples(start, waypoint.into(), MAX_LEG_M).skip(1)
        {
            sprint_to_waypoint(app, target, 0.55, entrance.y);
        }
        let world = app.world();
        let position = world.actor_data::<Transform>().translation;
        assert_eq!(
            world
                .resource::<Locations>()
                .region_at(Area::Surface, position)
                .map(|region| region.id),
            Some(ContentId::new("listening_flats")),
            "the inn road left the Flats at {position}"
        );
    }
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
fn tent_checkpoint_restores_full_health_without_god_mode() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "God Mode Test".into();
    let day = open_sleep_menu(&mut app, Vec3::new(9.45, 0.08, -3.55), "tent cot");
    // Set this after opening the menu so passive recovery cannot tick before saving.
    {
        let mut health = app.world_mut().actor_data_mut::<Health>();
        health.god_mode = true;
        health.set_current(0.0);
    }
    confirm_sleep_choice(&mut app, "tent cot", SleepMenuChoice::SleepAndSave, day);
    assert!(app.world().actor_data::<Health>().god_mode);

    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("save directory")
        .to_owned();
    let slot = SaveSlot::open(Some(directory.clone()));
    load_save_file(&mut app, &directory, &slot.entries[0].path);
    let world = app.world();
    let health = world.actor_data::<Health>();
    assert!(health.is_full());
    assert!(!health.god_mode);
    assert!(world.get::<Dead>(world.player_entity()).is_none());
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

fn save_with_displaced_keeper(app: &mut App) -> (Vec3, PathBuf) {
    // Simulate a saved post that no longer matches the authored inn.
    let keeper = innkeeper(app.world_mut());
    let post = app
        .world()
        .get::<Transform>(keeper)
        .expect("keeper pose")
        .translation;
    app.world_mut()
        .get_mut::<Transform>(keeper)
        .expect("keeper pose")
        .translation
        .x += 2.0;
    sleep_through_menu(
        app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    (post, directory)
}

fn assert_keeper_at_post(app: &mut App, post: Vec3) {
    let restored = innkeeper(app.world_mut());
    let pose = app
        .world()
        .get::<Transform>(restored)
        .expect("restored keeper");
    assert!(pose.translation.xz().distance(post.xz()) < 0.1);
}

#[test]
fn interior_checkpoint_returns_an_undisturbed_keeper_to_the_current_inn() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Interior Keeper".into();
    let (post, directory) = save_with_displaced_keeper(&mut app);
    checkpoint_at_bed(&mut app, TEST_WORM_NEST_BED);
    reload_checkpoint(&mut app);
    assert_at_origin(&app, TEST_WORM_NEST_BED);
    assert!(
        app.world()
            .resource::<LiveAreaRecords>()
            .is_absent(Area::Surface)
    );
    transfer_to_area(
        &mut app,
        Area::Surface,
        crate::worm_nest::surface_return_probe(),
    );
    assert_keeper_at_post(&mut app, post);
    fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn checkpoint_at_the_inn_bed_loads_and_recovers_at_the_inn_bed() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Inn Checkpoint".into();
    let (post, directory) = save_with_displaced_keeper(&mut app);
    let day = app.world().resource::<RespawnClock>().day();
    checkpoint_at_bed(&mut app, CROSSING_INN_BED);

    reload_checkpoint(&mut app);
    assert_at_origin(&app, CROSSING_INN_BED);
    assert_keeper_at_post(&mut app, post);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);
    let mut checkpoints: Vec<_> = app
        .world_mut()
        .query::<&CheckpointBed>()
        .iter(app.world())
        .map(|bed| bed.0)
        .collect();
    checkpoints.sort();
    assert_eq!(checkpoints, [CROSSING_INN_BED, STARTING_TENT_BED]);
    let sleep_only_beds = app
        .world_mut()
        .query_filtered::<Entity, (With<Bed>, Without<CheckpointBed>)>()
        .iter(app.world())
        .count();
    assert_eq!(sleep_only_beds, 0, "every shipped bed is a checkpoint bed");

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
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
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

#[test]
fn interior_bed_sleep_save_load_and_death_recovery_preserve_the_absent_surface() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Interior Test".into();
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let (keeper, nemi) = stage_defeated_surface(&mut app);

    // Enter the Worm Nest through the cove burrow, leaving the Surface
    // absent, and clear the vestibule worms so the landing stays quiet
    // for the sleep menu.
    place_player(
        &mut app,
        crate::worm_nest::SURFACE_RETURN_LEDGE + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(
            crate::dungeon::DungeonTarget::WormNestEntrance
        ))
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    wait_for_playable_area(&mut app, Area::WormNest);
    assert!(
        app.world()
            .resource::<LiveAreaRecords>()
            .is_absent(Area::Surface)
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<crate::nemi::Nemi>>()
            .iter(app.world())
            .count(),
        0,
        "Nemi is absent with the Surface"
    );
    for id in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_vestibule_east_worm",
    ] {
        let worm = encounter(app.world_mut(), EncounterId::Added(ContentId::new(id)));
        defeat_eventually(&mut app, worm);
    }
    app.world_mut().actor_data_mut::<Health>().set_current(1.0);

    // Plain Sleep at the interior bed advances the day and heals
    // without creating a checkpoint or a file.
    let day = app.world().resource::<RespawnClock>().day();
    let approach = spawn_interior_test_bed(app.world_mut());
    sleep_through_menu(
        &mut app,
        approach,
        "interior test bed",
        SleepMenuChoice::Sleep,
    );
    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), day + 1);
    assert!(world.actor_data::<Health>().is_full());
    assert!(!world.actor_data::<Meal>().has_eaten());
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    // The smoke directory is created lazily by the first write, so a
    // missing directory also proves plain sleep wrote nothing.
    let save_files = fs::read_dir(&directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "save"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(save_files, 0, "plain interior sleep writes no save file");

    // Sleep and Save captures the full world, absent Surface included.
    sleep_through_menu(
        &mut app,
        approach,
        "interior test bed",
        SleepMenuChoice::SleepAndSave,
    );
    let saved_day = app.world().resource::<RespawnClock>().day();
    assert_eq!(saved_day, day + 2);
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("interior checkpoint")
        .clone();
    assert_eq!(checkpoint.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(checkpoint.player_scrip(), Scrip(42));
    assert!(checkpoint.player_loadout().0.count(ItemKind::Scrap) >= 2);
    let dead_npcs: Vec<_> = checkpoint.dead_npcs().collect();
    assert!(dead_npcs.contains(&NpcId::Nemi), "absent Nemi defeat saved");
    assert!(
        dead_npcs.contains(&NpcId::Innkeeper),
        "absent innkeeper defeat saved"
    );

    // Loading the interior checkpoint returns to the interior bed, and
    // combat death recovers there too, with the Surface still absent.
    reload_checkpoint(&mut app);
    assert_at_origin(&app, TEST_WORM_NEST_BED);
    assert_eq!(app.world().resource::<RespawnClock>().day(), saved_day);
    let records = app.world().resource::<LiveAreaRecords>();
    assert!(records.is_absent(Area::Surface));
    assert!(!records.is_absent(Area::WormNest));
    assert_eq!(app.world().actor_data::<Scrip>().0, 42);
    assert!(app.world().actor_data::<Inventory>().count(ItemKind::Scrap) >= 2);
    let player = app.world().player_entity();
    defeat(&mut app, player);
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(&mut app);
    assert_at_origin(&app, TEST_WORM_NEST_BED);
    assert_eq!(app.world().resource::<RespawnClock>().day(), saved_day);

    // Returning to the Surface rebuilds it from the absent records the
    // interior checkpoint carried.
    transfer_to_area(
        &mut app,
        Area::Surface,
        crate::worm_nest::surface_return_probe(),
    );
    let restored_keeper = innkeeper(app.world_mut());
    assert_ne!(restored_keeper, keeper);
    assert!(
        app.world().get::<Dead>(restored_keeper).is_some(),
        "innkeeper defeat survives the interior checkpoint"
    );
    let restored_nemi = nemi_entity(app.world_mut());
    assert_ne!(restored_nemi, nemi);
    assert!(
        app.world().get::<Dead>(restored_nemi).is_some(),
        "Nemi defeat survives the interior checkpoint"
    );
    assert!(
        app.world()
            .resource::<crate::guard::OutpostSecurity>()
            .hostile,
        "guard hostility survives the interior checkpoint"
    );
    fs::remove_dir_all(directory).expect("remove test saves");
}

/// Defeat a moving encounter, stepping until the lethal Hit resolves
/// instead of requiring it to land in a single frame.
fn defeat_eventually(app: &mut App, target: Entity) {
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 50, |world| world.get::<Dead>(target).is_some());
}

/// Durable Surface state that must survive as absent records while the
/// player sleeps in the Worm Nest: a dead innkeeper and Nemi, hostile
/// guards, scrip, and a fed player carrying scrap. Returns the
/// innkeeper and Nemi entities defeated here.
fn stage_defeated_surface(app: &mut App) -> (Entity, Entity) {
    let keeper = innkeeper(app.world_mut());
    defeat(app, keeper);
    let nemi = nemi_entity(app.world_mut());
    defeat(app, nemi);
    app.world_mut()
        .resource_mut::<crate::guard::OutpostSecurity>()
        .hostile = true;
    app.world_mut().actor_data_mut::<Scrip>().0 = 42;
    let world = app.world_mut();
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::Scrap,
        2,
        crate::content::test_items()
    ));
    let food = ItemKind::Tuber;
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(food, 1, crate::content::test_items())
    );
    let key = world
        .actor_data::<Inventory>()
        .entries_of(food)
        .next()
        .expect("staged tuber")
        .key;
    world.trigger(EatFood(key));
    assert!(world.actor_data::<Meal>().has_eaten());
    (keeper, nemi)
}

fn transfer_to_area(app: &mut App, area: Area, probe: Vec3) {
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area,
            probe,
            yaw: None,
            notice: crate::world::transfer::FALL_RECOVERY_UNAVAILABLE,
            portal: None,
        });
    wait_for_playable_area(app, area);
}

/// Spawn the test-only interior checkpoint bed on the Worm Nest landing
/// and return the player approach beside it. The shipped world exposes
/// no interior bed; this entity exists only for the test.
fn spawn_interior_test_bed(world: &mut World) -> Vec3 {
    let instance = world
        .query::<(Entity, &crate::world::AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == Area::WormNest).then_some(entity))
        .expect("the Worm Nest instance is built");
    let bed_point =
        crate::worm_nest::ORIGIN + crate::worm_nest::INTERIOR_LANDING_LOCAL + Vec3::Y * 0.45;
    world.spawn((
        CheckpointBed(TEST_WORM_NEST_BED),
        crate::world::AreaMember(instance),
        Name::new("Interior test bed"),
        Transform::from_translation(bed_point),
    ));
    bed_point + Vec3::new(1.2, 0.0, 0.0)
}

fn nemi_entity(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<crate::nemi::Nemi>>()
        .single(world)
        .expect("shipped Nemi")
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
    place_player(app, Vec3::new(-105.0, -0.24, 506.0));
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

/// Stage the completed *Something in the Stores* hand-in so fixtures
/// can use the inn bed. The hunt and hand-in themselves are covered by
/// `inn_infestation_full_hunt_hand_in_checkpoint_and_completed_survival`;
/// this only puts the journal where that road ends.
fn stage_completed_inn_handover(app: &mut App) {
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .complete_inn_infestation();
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
    let approach = checkpoint_origin(CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;
    place_player(app, approach);
    assert!(
        matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Bed))
        ),
        "inn bed must be reachable from the aisle"
    );

    let day_before = open_sleep_menu(app, approach, "inn bed");
    let world = app.world_mut();
    assert!(
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == "Sleep and Save"),
        "the inn bed menu must offer Sleep and Save"
    );
    confirm_sleep_choice(app, "inn bed", SleepMenuChoice::Sleep, day_before);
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

/// Run a keeper dialogue handler against the live player and journal,
/// exactly as the dialogue selection path will.
fn with_keeper_dialogue<R>(app: &mut App, run: impl FnOnce(&mut DialogueContextMut<'_>) -> R) -> R {
    let mut result = None;
    app.world_mut()
        .resource_scope(|world, journal: Mut<QuestJournal>| {
            world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
                world.resource_scope(|world: &mut World, items: Mut<Items>| {
                    let mut query =
                        world.query::<(&mut Inventory, &mut Scrip, &mut KnownRecipes)>();
                    let (inventory, scrip, known_recipes) = query
                        .single_mut(world)
                        .expect("the player carries the dialogue state");
                    let mut context = DialogueContextMut {
                        journal,
                        inventory,
                        scrip,
                        known_recipes,
                        items: &items,
                        charm: PriceMultiplier::default(),
                        shop_unlocks,
                        can_trade: false,
                    };
                    result = Some(run(&mut context));
                });
            });
        });
    result.expect("the keeper dialogue handler ran")
}

/// Run the acceptance-dialogue handover operation against the live
/// player and journal, exactly as the dialogue handler will.
fn handover_cellar_key(app: &mut App) -> bool {
    with_keeper_dialogue(app, crate::crossing::handover_cellar_key)
}

fn assert_keeper_bag_keyless(world: &World, keeper: Entity) {
    assert_eq!(
        world
            .get::<Inventory>(keeper)
            .expect("keeper bag")
            .count(ItemKind::CellarKey),
        0,
        "the rebuilt corpse hides no second key in the keeper's bag"
    );
}

fn keeper_corpse_stacks(world: &World, keeper: Entity) -> Vec<Pickup> {
    world
        .get::<CorpseLoot>(keeper)
        .expect("the keeper carries corpse loot")
        .stacks
        .clone()
}

fn take_corpse_stack(app: &mut App, keeper: Entity, window: Entity, camera: Entity, index: usize) {
    let pose = *app.world().get::<Transform>(keeper).expect("keeper pose");
    place_player(app, pose.translation + Vec3::new(0.0, 1.5, -1.0));
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Looting,
        "standing at the keeper's corpse opens looting"
    );
    let click = |app: &mut App, action: LootAction| {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &LootAction)>()
            .iter(world)
            .find(|(_, current)| **current == action)
            .expect("loot action")
            .0;
        world.trigger(pointer_click(button, window, camera));
    };
    click(app, LootAction::Take(index));
    click(app, LootAction::Close);
    app.update();
}

#[test]
fn inn_cellar_key_handover_first_survives_keeper_death_and_checkpoint() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Key Handover".into();
    let keeper = innkeeper(app.world_mut());
    assert_eq!(
        app.world()
            .get::<Inventory>(keeper)
            .expect("keeper bag")
            .count(ItemKind::CellarKey),
        1,
        "the keeper starts with the guaranteed cellar key"
    );

    assert!(handover_cellar_key(&mut app));
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReceivedCellarKey)
    );
    step_until(&mut app, 50, |world| {
        world
            .get::<Inventory>(keeper)
            .expect("keeper bag")
            .count(ItemKind::CellarKey)
            == 0
    });
    assert!(
        !handover_cellar_key(&mut app),
        "a repeated handover request is refused"
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1,
        "the refused request retains the issued key"
    );

    // Other possessions still reach the corpse; the issued key does not.
    let scrap = Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    };
    assert!(
        app.world_mut()
            .get_mut::<Inventory>(keeper)
            .expect("keeper bag")
            .add(ItemKind::Scrap, 2, crate::content::test_items())
    );
    defeat(&mut app, keeper);
    step_until(&mut app, 50, |world| {
        !keeper_corpse_stacks(world, keeper).is_empty()
    });
    assert_eq!(keeper_corpse_stacks(app.world(), keeper), [scrap]);

    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    reload_checkpoint(&mut app);

    let restored = innkeeper(app.world_mut());
    assert!(app.world().get::<Dead>(restored).is_some());
    assert_eq!(
        keeper_corpse_stacks(app.world(), restored),
        [scrap],
        "the checkpointed corpse keeps its other contents and no key"
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1,
        "the handed-over key survives the checkpoint exactly once"
    );
    assert_eq!(
        app.world()
            .get::<Inventory>(restored)
            .expect("keeper bag")
            .count(ItemKind::CellarKey),
        0
    );
    fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn inn_cellar_key_corpse_loot_survives_partial_travel_sleep_and_checkpoint() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Key Corpse Test".into();
    // The window needs its component: picking traversal stops at a
    // Window entity, and a bare entity would propagate clicks forever.
    let window = app.world_mut().spawn(Window::default()).id();
    let camera = app.world_mut().spawn_empty().id();
    let keeper = innkeeper(app.world_mut());
    let key = Pickup {
        item: ItemKind::CellarKey,
        quantity: 1,
    };
    let scrap = Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    };
    assert!(
        app.world_mut()
            .get_mut::<Inventory>(keeper)
            .expect("keeper bag")
            .add(ItemKind::Scrap, 2, crate::content::test_items())
    );
    defeat(&mut app, keeper);
    step_until(&mut app, 50, |world| {
        keeper_corpse_stacks(world, keeper).len() == 2
    });
    assert_eq!(
        keeper_corpse_stacks(app.world(), keeper),
        [key, scrap],
        "dying before handover leaves the key in normal corpse loot"
    );

    // Partial looting: take the other contents, leave the key behind.
    let scrap_before = app.world().actor_data::<Inventory>().count(ItemKind::Scrap);
    take_corpse_stack(&mut app, keeper, window, camera, 1);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
        scrap_before + 2
    );
    assert_eq!(keeper_corpse_stacks(app.world(), keeper), [key]);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        0
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReceivedCellarKey)
    );

    // Travel away and back with the Surface absent; the unlooted key
    // waits in the corpse exactly as left.
    place_player(
        &mut app,
        crate::worm_nest::SURFACE_RETURN_LEDGE + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    wait_for_playable_area(&mut app, Area::WormNest);
    place_player(
        &mut app,
        crate::worm_nest::ORIGIN
            + crate::worm_nest::INTERIOR_EXIT_LOCAL
            + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8),
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    wait_for_playable_area(&mut app, Area::Surface);
    let keeper = innkeeper(app.world_mut());
    assert_eq!(keeper_corpse_stacks(app.world(), keeper), [key]);
    assert_keeper_bag_keyless(app.world(), keeper);

    // Plain sleep does not sweep the keeper's corpse.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
    assert_eq!(keeper_corpse_stacks(app.world(), keeper), [key]);

    // A bed checkpoint saved before taking the key reloads with the
    // key still in the corpse and still absent from the bag.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let mut slot = SaveSlot::open(Some(directory.clone()));
    assert!(slot.load_into(
        0,
        &mut app.world_mut().resource_mut::<RunSave>(),
        crate::content::test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    reload_checkpoint(&mut app);
    let restored = innkeeper(app.world_mut());
    assert_ne!(restored, keeper);
    assert!(app.world().get::<Dead>(restored).is_some());
    assert_eq!(keeper_corpse_stacks(app.world(), restored), [key]);
    assert_keeper_bag_keyless(app.world(), restored);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        0
    );

    // Deferred looting now takes the key through the normal interaction.
    take_corpse_stack(&mut app, restored, window, camera, 0);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReceivedCellarKey)
    );
    assert!(keeper_corpse_stacks(app.world(), restored).is_empty());

    // Saving after taking the key keeps exactly one copy, with the
    // player, after a checkpoint reload.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    reload_checkpoint(&mut app);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1
    );
    let restored = innkeeper(app.world_mut());
    assert!(keeper_corpse_stacks(app.world(), restored).is_empty());
    assert_eq!(
        app.world()
            .get::<Inventory>(restored)
            .expect("keeper bag")
            .count(ItemKind::CellarKey),
        0
    );
    fs::remove_dir_all(directory).expect("remove test saves");
}

/// Run one keeper topic handler against the live player and journal.
fn keeper_dialogue(app: &mut App, handler: fn(&mut DialogueContextMut<'_>) -> ReplyId) -> ReplyId {
    with_keeper_dialogue(app, handler)
}

fn journal(app: &App) -> &QuestJournal {
    app.world().resource::<QuestJournal>()
}

fn earned_xp(world: &World) -> u64 {
    crate::experience::test_support::earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    )
}

#[test]
fn inn_infestation_full_hunt_hand_in_checkpoint_and_completed_survival() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Infestation Test".into();
    let roster = crate::content::test_placements()
        .inn_infestation_roster()
        .expect("shipped inn infestation roster");
    assert_eq!(journal(&app).status(INN_INFESTATION), None);

    // Refusal first: the briefing alone starts nothing and issues
    // no key. Acceptance then starts the hunt and hands the key over.
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::ask_about_infestation),
        ReplyId("infestation_briefed")
    );
    assert_eq!(journal(&app).status(INN_INFESTATION), None);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        0
    );
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::accept_infestation),
        ReplyId("infestation_accepted")
    );
    assert_eq!(
        journal(&app).status(INN_INFESTATION),
        Some(QuestStatus::Active)
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1
    );

    // An incomplete report only redirects; nothing completes and no
    // XP is paid before the hand-in.
    let xp_before = earned_xp(app.world());
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::report_infestation),
        ReplyId("infestation_still_storeroom")
    );
    assert_eq!(earned_xp(app.world()), xp_before);

    clear_inn_storeroom_roach(&mut app);
    assert!(!journal(&app).has_occurred(QuestAction::ClearedInnCellarRoaches));

    clear_inn_cellar_roaches(&mut app);
    assert_eq!(
        journal(&app).status(INN_INFESTATION),
        Some(QuestStatus::Active),
        "the last kill prompts a return instead of completing the quest"
    );
    // Hand in to the living keeper: the catalog XP lands once, with
    // the hand-in.
    let reward = journal(&app)
        .completion_reward(INN_INFESTATION)
        .expect("inn infestation reward");
    let xp_at_report = earned_xp(app.world());
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::report_infestation),
        ReplyId("infestation_reported")
    );
    assert!(journal(&app).is_complete(INN_INFESTATION));
    step_until(&mut app, 50, |world| {
        earned_xp(world) == xp_at_report + reward
    });
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::report_infestation),
        ReplyId("infestation_still_cellar"),
        "a repeated conversation pays nothing further"
    );
    assert_eq!(earned_xp(app.world()), xp_at_report + reward);

    // A bed checkpoint restores the completed quest, and the credited
    // defeats rebuild from the persistent encounter facts.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    reload_checkpoint(&mut app);
    assert!(journal(&app).is_complete(INN_INFESTATION));
    assert_eq!(journal(&app).inn_defeat_count(), roster.total());

    // Death after hand-in leaves the completed quest intact.
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    step_until(&mut app, 50, |world| {
        world
            .query_filtered::<Entity, With<Dead>>()
            .iter(world)
            .count()
            > 0
    });
    assert!(journal(&app).is_complete(INN_INFESTATION));
    fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn inn_infestation_corpse_key_opens_no_quest_when_the_keeper_dies_first() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Corpse Key Quest".into();
    let window = app.world_mut().spawn(Window::default()).id();
    let camera = app.world_mut().spawn_empty().id();
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    let key = Pickup {
        item: ItemKind::CellarKey,
        quantity: 1,
    };
    step_until(&mut app, 50, |world| {
        keeper_corpse_stacks(world, keeper) == [key]
    });

    // The key is still lootable when it was never handed over, but
    // taking it cannot restore the quest the keeper's death hid.
    take_corpse_stack(&mut app, keeper, window, camera, 0);
    let world = app.world();
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::CellarKey),
        1
    );
    let journal = world.resource::<QuestJournal>();
    assert!(journal.has_occurred(QuestAction::ReceivedCellarKey));
    assert_eq!(journal.status(INN_INFESTATION), None);
    assert!(!journal.can_start(INN_INFESTATION, QuestAction::AcceptedInnInfestation));
}

/// Defeat the Surface storeroom roach and wait for the journal credit.
fn clear_inn_storeroom_roach(app: &mut App) {
    let roster = crate::content::test_placements()
        .inn_infestation_roster()
        .expect("shipped inn infestation roster");
    let storeroom = encounter(app.world_mut(), EncounterId::Added(roster.storeroom()));
    defeat_eventually(app, storeroom);
    step_until(app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::DefeatedInnStoreroomRoach)
    });
}

/// Descend through the hatch, defeat every cellar roach in roster
/// order, and climb back to the Surface.
fn clear_inn_cellar_roaches(app: &mut App) {
    let roster = crate::content::test_placements()
        .inn_infestation_roster()
        .expect("shipped inn infestation roster");
    place_player(
        app,
        crate::crossing::INN_CELLAR_HATCH_RETURN + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_playable_area(app, Area::InnCellar);
    for id in roster.cellar().iter().copied() {
        app.world_mut().actor_data_mut::<Health>().restore();
        let cellar_roach = encounter(app.world_mut(), EncounterId::Added(id));
        defeat_eventually(app, cellar_roach);
    }
    step_until(app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ClearedInnCellarRoaches)
    });
    place_player(
        app,
        crate::inn_cellar::ORIGIN
            + crate::inn_cellar::HATCH_EXIT_LOCAL
            + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_playable_area(app, Area::Surface);
}

fn inn_save_files(app: &App) -> usize {
    let Some(directory) = app.world().resource::<SaveSlot>().directory() else {
        return 0;
    };
    fs::read_dir(directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "save"))
                .count()
        })
        .unwrap_or(0)
}

/// Hurt and fed, so a sleep would visibly heal and clear the meal:
/// the refusal assertions can tell a refused night from a slept one.
fn stage_hurt_and_fed(app: &mut App) {
    app.world_mut().actor_data_mut::<Health>().set_current(1.0);
    if app.world().actor_data::<Meal>().has_eaten() {
        return;
    }
    let food = ItemKind::Tuber;
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        food,
        1,
        crate::content::test_items()
    ));
    let key = app
        .world()
        .actor_data::<Inventory>()
        .entries_of(food)
        .next()
        .expect("staged tuber")
        .key;
    app.world_mut().trigger(EatFood(key));
    assert!(app.world().actor_data::<Meal>().has_eaten());
}

/// Attempt the inn bed both ways at the current stage: interacting
/// must show `expected` and open no menu, and direct sleep requests
/// must change nothing — no day, healing, meal, journal rest, notice,
/// checkpoint, or save file.
fn assert_inn_bed_refused(app: &mut App, expected: NoticeId) {
    stage_hurt_and_fed(app);
    let approach = checkpoint_origin(CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;
    place_player(app, approach);
    assert!(
        matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Bed))
        ),
        "the guest room stays accessible before completion"
    );
    // Arriving at the inn settles its discovery record; capture the
    // baseline only after that one-off journal change has landed.
    step_until(app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::DiscoveredInn)
    });
    let (day, revision, rested, checkpoint, save_notice, files) = {
        let world = app.world();
        (
            world.resource::<RespawnClock>().day(),
            world.resource::<QuestJournal>().revision(),
            world
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::RestedAtBed),
            world.resource::<RunSave>().checkpoint().map(ptr::from_ref),
            world.resource::<SaveNotice>().text,
            inn_save_files(app),
        )
    };
    let expected_text = app
        .world()
        .resource::<DialogueCatalog>()
        .notice_text(expected)
        .to_owned();
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing,
        "a refused inn bed opens no sleep menu"
    );
    assert!(
        matches!(
            app.world().resource::<Dialogue>().screen(),
            Some(Screen::Notice(text)) if text == &expected_text
        ),
        "the refusal shows the contextual notice for this stage"
    );
    tap_key(app, KeyCode::Escape, "");
    step_until(app, 50, |world| !world.resource::<Dialogue>().is_open());

    // Execution enforces the same rule if a request gets that far.
    let bed = app
        .world_mut()
        .query::<(Entity, &CheckpointBed)>()
        .iter(app.world())
        .find_map(|(entity, bed)| (bed.0 == CROSSING_INN_BED).then_some(entity))
        .expect("the shipped inn bed");
    app.world_mut().write_message(SaveAtBed(bed));
    app.update();
    app.update();
    // Plain Sleep only executes in the Sleeping state, so enter it
    // the way the menu would and send that request there.
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Sleeping);
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Sleeping
    });
    app.world_mut().write_message(SleepWithoutSaving(bed));
    app.update();
    app.update();
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });

    let world = app.world();
    assert_eq!(world.resource::<RespawnClock>().day(), day, "no day passes");
    assert_eq!(
        world.resource::<QuestJournal>().revision(),
        revision,
        "no quest rest is recorded"
    );
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::RestedAtBed),
        rested
    );
    assert_eq!(
        world.resource::<RunSave>().checkpoint().map(ptr::from_ref),
        checkpoint,
        "the checkpoint is untouched"
    );
    assert_eq!(world.resource::<SaveNotice>().text, save_notice);
    assert_eq!(inn_save_files(app), files, "no save file is written");
    assert!(
        !world.actor_data::<Health>().is_full(),
        "no healing from a refused night"
    );
    assert!(
        world.actor_data::<Meal>().has_eaten(),
        "the meal is not cleared by a refused night"
    );
}

#[test]
fn inn_bed_refuses_until_hand_in_then_allows_both_choices_forever() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Inn Bed Gate".into();
    let approach = checkpoint_origin(CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival;

    // Before acceptance the keeper has not been asked yet.
    assert_inn_bed_refused(&mut app, INN_BED_TALK_TO_KEEPER);

    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::ask_about_infestation),
        ReplyId("infestation_briefed")
    );
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::accept_infestation),
        ReplyId("infestation_accepted")
    );
    // During the hunt the storeroom roach still stands.
    assert_inn_bed_refused(&mut app, INN_BED_STOREROOM_REMAINS);

    clear_inn_storeroom_roach(&mut app);
    // With the storeroom clear the cellar still stands.
    assert_inn_bed_refused(&mut app, INN_BED_CELLAR_REMAINS);

    clear_inn_cellar_roaches(&mut app);
    // After the final kill only the return conversation is missing.
    assert_inn_bed_refused(&mut app, INN_BED_RETURN_TO_KEEPER);

    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::report_infestation),
        ReplyId("infestation_reported")
    );
    assert!(journal(&app).is_complete(INN_INFESTATION));

    // Both choices now work, and plain sleep moves no checkpoint.
    sleep_through_menu(&mut app, approach, "inn bed", SleepMenuChoice::Sleep);
    let world = app.world();
    assert!(world.actor_data::<Health>().is_full());
    assert!(!world.actor_data::<Meal>().has_eaten());
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    sleep_through_menu(&mut app, approach, "inn bed", SleepMenuChoice::SleepAndSave);
    let saved = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("inn checkpoint")
        .clone();
    assert_eq!(saved.checkpoint_bed, CROSSING_INN_BED);
    let checkpoint = ptr::from_ref(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("inn checkpoint"),
    );

    // Repeated visits stay free, including after loading the save.
    sleep_through_menu(&mut app, approach, "inn bed", SleepMenuChoice::Sleep);
    assert!(ptr::eq(
        checkpoint,
        ptr::from_ref(
            app.world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("inn checkpoint")
        )
    ));
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    load_save_file(&mut app, &directory, &newest_save(&directory));
    assert_at_origin(&app, CROSSING_INN_BED);
    assert!(journal(&app).is_complete(INN_INFESTATION));
    sleep_through_menu(&mut app, approach, "inn bed", SleepMenuChoice::Sleep);

    // Keeper death after hand-in leaves the room open.
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    step_until(&mut app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .is_npc_dead(NpcId::Innkeeper)
    });
    assert!(journal(&app).is_complete(INN_INFESTATION));
    sleep_through_menu(&mut app, approach, "inn bed", SleepMenuChoice::Sleep);

    // Death recovery returns to the inn checkpoint, still complete,
    // with the bed still open.
    let player = app.world().player_entity();
    defeat(&mut app, player);
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload_checkpoint(&mut app);
    assert_at_origin(&app, CROSSING_INN_BED);
    assert!(journal(&app).is_complete(INN_INFESTATION));
    sleep_through_menu(&mut app, approach, "inn bed", SleepMenuChoice::Sleep);
    fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn inn_bed_refuses_when_the_keeper_dies_before_acceptance() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Inn Bed Keeperless".into();
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    step_until(&mut app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .is_npc_dead(NpcId::Innkeeper)
    });
    assert_eq!(journal(&app).status(INN_INFESTATION), None);
    assert_inn_bed_refused(&mut app, INN_BED_KEEPER_GONE);
    // The tent bed stays open on its own terms.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
}

#[test]
fn inn_bed_refuses_when_keeper_death_fails_the_hunt() {
    let mut app = playing_game();
    app.world_mut().actor_data_mut::<PlayerName>().0 = "Inn Bed Failed".into();
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::ask_about_infestation),
        ReplyId("infestation_briefed")
    );
    assert_eq!(
        keeper_dialogue(&mut app, crate::crossing::accept_infestation),
        ReplyId("infestation_accepted")
    );
    let keeper = innkeeper(app.world_mut());
    defeat(&mut app, keeper);
    step_until(&mut app, 50, |world| {
        world.resource::<QuestJournal>().status(INN_INFESTATION) == Some(QuestStatus::Failed)
    });
    assert_inn_bed_refused(&mut app, INN_BED_KEEPER_GONE);
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
}
