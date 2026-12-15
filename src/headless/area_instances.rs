use super::*;
use crate::{
    content::{CollectedPickups, PlacedPickup, Placements},
    inventory::{Pickup, PickupArea, pickup_scene, spawn_pickup_with_scene},
    loading::{GameAssets, PendingScene},
    quest::Beacon,
    save::{LiveRestoreMode, capture_area_records},
    storage::{RackDisplay, WeaponRackStorage},
    world::{AreaInstance, AreaMember, SessionEntity, build_area, own_in_area, remove_area},
};
use bevy::gltf::Gltf;

fn playing_campaign() -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<crate::player::NewPlayerName>()
        .0 = "Area test".into();
    load_session(&mut app);
    app
}

fn campaign() -> App {
    let mut app = playing_campaign();
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Paused);
    app.update();
    app
}

fn instance(world: &mut World, area: Area) -> Entity {
    world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
        .expect("the requested Area is built")
}

fn wait_for_area(app: &mut App, instance: Entity) {
    step_until(app, 5_000, |world| {
        world
            .get::<AreaInstance>(instance)
            .is_some_and(AreaInstance::ready)
    });
}

#[test]
fn relay_builds_independently_and_owns_detached_children_and_loose_pickups() {
    let mut app = campaign();
    let world = app.world_mut();
    let player = world
        .query_filtered::<Entity, With<Player>>()
        .single(world)
        .expect("player");
    let surface = instance(world, Area::Surface);
    // Leave an unrelated scene permanently pending to exercise the local wait.
    let pending = world
        .spawn((PendingScene, SessionEntity, AreaMember(surface)))
        .id();
    let canceled = build_area(world, Area::OldRelay, LiveRestoreMode::Reentry)
        .expect("Relay can build with warm assets");
    remove_area(world, canceled);
    let relay = build_area(world, Area::OldRelay, LiveRestoreMode::Reentry)
        .expect("Relay can build after cancellation");
    assert_ne!(relay, canceled);
    wait_for_area(&mut app, relay);

    let world = app.world_mut();
    assert_eq!(
        build_area(world, Area::OldRelay, LiveRestoreMode::Reentry),
        Some(relay)
    );
    let (child, light, collider, actor) = relay_members(world, relay);
    world.entity_mut(child).remove::<ChildOf>();
    let loose = spawn_loose_stack(world);
    assert_eq!(world.get::<AreaMember>(loose), Some(&AreaMember(relay)));
    let transient = world
        .spawn((Name::new("Temporary Area effect"), SessionEntity))
        .id();
    own_in_area(&mut world.commands(), transient, Area::OldRelay);
    world.flush();
    capture_area_records(world, Area::OldRelay);
    remove_area(world, relay);
    for removed in [relay, child, light, collider, actor, loose, transient] {
        assert!(world.get_entity(removed).is_err());
    }
    assert!(world.get::<Player>(player).is_some());
    assert!(world.get::<PendingScene>(pending).is_some());
    assert!(world.get::<AreaInstance>(surface).is_some());

    let rebuilt =
        build_area(world, Area::OldRelay, LiveRestoreMode::Reentry).expect("Relay can rebuild");
    wait_for_area(&mut app, rebuilt);
    let world = app.world_mut();
    let mut pickups = world.query::<(&Pickup, &PickupArea, &AreaMember)>();
    assert_eq!(
        pickups
            .iter(world)
            .filter(|(stack, area, owner)| {
                stack.item == ItemKind::Battery && area.0 == Area::OldRelay && owner.0 == rebuilt
            })
            .count(),
        1
    );
}

fn relay_members(world: &mut World, instance: Entity) -> (Entity, Entity, Entity, Entity) {
    let mut query = world.query::<(
        Entity,
        &AreaMember,
        Has<ChildOf>,
        Has<PointLight>,
        Has<Collider>,
        Has<EncounterId>,
    )>();
    let mut child = None;
    let mut light = None;
    let mut collider = None;
    let mut actor = None;
    for (entity, owner, is_child, is_light, is_collider, is_actor) in query.iter(world) {
        if owner.0 != instance {
            continue;
        }
        if is_collider && is_child {
            child = Some(entity);
        }
        if is_light {
            light = Some(entity);
        }
        if is_collider && !is_child {
            collider = Some(entity);
        }
        if is_actor {
            actor = Some(entity);
        }
    }
    (
        child.expect("imported collider descendant"),
        light.expect("local light"),
        collider.expect("local fixture collider"),
        actor.expect("local encounter"),
    )
}

fn spawn_loose_stack(world: &mut World) -> Entity {
    let stack = Pickup {
        item: ItemKind::Battery,
        quantity: 2,
    };
    let scene = pickup_scene(
        world.resource::<GameAssets>(),
        world.resource::<Assets<Gltf>>(),
        stack.item,
    );
    let pickup = spawn_pickup_with_scene(
        &mut world.commands(),
        scene,
        "Test loose stack".to_owned(),
        stack,
        Area::OldRelay,
        crate::dungeon::ORIGIN,
    );
    world.flush();
    pickup
}

#[test]
fn surface_lights_follow_the_imported_waystones_and_doors() {
    let mut app = playing_campaign();
    let world = app.world_mut();
    let mut fixtures = world.query::<(&Name, Option<&PointLight>)>();
    for prefix in [
        "Waystone lamp",
        "Crossing waystone glass",
        "Cave spar glow",
        "Roost glow",
        "Overlook marker",
        "Village trim Keeper hatch tracer",
        "Guest light strip",
        "Survey light strip",
        "Keeper light strip",
        "Storeroom light strip",
    ] {
        let mut found = false;
        for (name, light) in fixtures
            .iter(world)
            .filter(|(name, _)| name.starts_with(prefix))
        {
            found = true;
            assert!(
                light.is_some_and(|light| light.intensity > 0.0 && !light.shadow_maps_enabled),
                "{name} should cast local light without a shadow map"
            );
        }
        assert!(found, "missing Surface fixture {prefix}");
    }
}

#[test]
fn rebuilding_surface_restores_the_rack_and_existing_quest_effects() {
    let mut app = campaign();
    assert!(
        app.world_mut()
            .resource_mut::<WeaponRackStorage>()
            .deposit(ItemKind::FieldSpear, false)
    );
    app.update();
    assert_racked_spear(app.world_mut(), None);
    let world = app.world_mut();
    let surface = instance(world, Area::Surface);
    let placement = world
        .resource::<Placements>()
        .pickups()
        .find(|placement| placement.area == Area::Surface)
        .expect("Surface placement")
        .id;
    world.resource_mut::<CollectedPickups>().0.insert(placement);
    let mut journal = world.resource_mut::<QuestJournal>();
    journal.record(QuestAction::TalkedToNemi);
    journal.record(QuestAction::RecoveredCore);
    journal.record(QuestAction::ReturnedCore);
    assert!(journal.beacon_powered());
    capture_area_records(world, Area::Surface);
    remove_area(world, surface);
    let rebuilt =
        build_area(world, Area::Surface, LiveRestoreMode::Reentry).expect("Surface can rebuild");
    wait_for_area(&mut app, rebuilt);
    let world = app.world_mut();
    assert_racked_spear(world, Some(AreaMember(rebuilt)));
    let mut beacons = world.query_filtered::<(&AreaMember, &PointLight), With<Beacon>>();
    let (owner, light) = beacons.single(world).expect("one beacon light");
    assert_eq!(owner.0, rebuilt);
    assert!(light.intensity > 0.0);
    assert!(
        !world
            .query::<&crate::interaction::Target>()
            .iter(world)
            .any(|target| matches!(target, crate::interaction::Target::Core))
    );
    assert!(
        !world
            .query::<&PlacedPickup>()
            .iter(world)
            .any(|pickup| pickup.id == placement)
    );
}

fn assert_racked_spear(world: &mut World, expected_owner: Option<AreaMember>) {
    let mut displays = world.query::<(&RackDisplay, &AreaMember)>();
    let (display, owner) = displays.single(world).expect("one displayed weapon");
    assert_eq!(display.item, ItemKind::FieldSpear);
    if let Some(expected) = expected_owner {
        assert_eq!(*owner, expected);
    }
}

#[test]
fn first_entry_after_checkpoint_load_restores_absent_pickups() {
    let mut app = playing_campaign();
    let world = app.world_mut();
    spawn_loose_stack(world);
    capture_area_records(world, Area::OldRelay);
    let pickup = world
        .query::<(Entity, &PickupArea)>()
        .iter(world)
        .find_map(|(entity, area)| (area.0 == Area::OldRelay).then_some(entity))
        .expect("one Relay loose stack");
    world.despawn(pickup);
    let bed = tent_bed(world);
    world.write_message(SaveAtBed(bed));
    app.update();
    let world = app.world_mut();
    let checkpoint = world.resource::<RunSave>().checkpoint().unwrap_or_else(|| {
        panic!(
            "bed save failed: {:?}",
            world.resource::<crate::save::SaveNotice>().text
        )
    });
    assert!(
        checkpoint
            .pickups
            .iter()
            .any(|pickup| pickup.area == Area::OldRelay)
    );
    load_session(&mut app);
    assert_resident(app.world_mut(), Area::Surface);
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .record(action);
    }
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    let world = app.world_mut();
    let relay = instance(world, Area::OldRelay);
    let mut pickups = world.query::<(&Pickup, &AreaMember)>();
    let (stack, _) = pickups
        .iter(world)
        .find(|(stack, owner)| stack.item == ItemKind::Battery && owner.0 == relay)
        .expect("first build restores the Relay checkpoint stack");
    assert_eq!(stack.quantity, 2);
}

#[test]
fn failed_preparation_and_duplicate_requests_keep_the_resident_run_consistent() {
    let mut app = playing_campaign();
    let world = app.world_mut();
    power_relay(world);
    let source = instance(world, Area::Surface);
    let hatch = dungeon_entity(world, DungeonTarget::Hatch);
    let relay = world.resource_mut::<GameAssets>().relay.take();
    world.trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, Area::Surface);
    let world = app.world_mut();
    assert_eq!(instance(world, Area::Surface), source);
    assert!(
        !world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay)
    );
    assert_eq!(
        world.resource::<crate::dialogue::Dialogue>().text(),
        Some(
            world
                .resource::<crate::dialogue::DialogueCatalog>()
                .notice_text(crate::dungeon::HATCH_OBSTRUCTED)
        ),
    );
    world.resource_mut::<GameAssets>().relay = relay;
    tap_key(&mut app, KeyCode::KeyE, "e");
    let shot = outgoing_shot(app.world_mut());
    app.world_mut().trigger(UseDungeonTarget(hatch));
    app.world_mut().trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, Area::OldRelay);
    assert!(app.world().get_entity(source).is_err());
    assert!(app.world().get_entity(shot).is_err());
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay)
    );
    app.world_mut().trigger(UseDungeonTarget(hatch));
    app.update();
    assert!(
        !app.world()
            .resource::<crate::world::transfer::Transfer>()
            .busy()
    );
    use_dungeon(&mut app, DungeonTarget::Exit);
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 10, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    assert_resident(app.world_mut(), Area::OldRelay);
}

fn outgoing_shot(world: &mut World) -> Entity {
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once(
            |mut commands: Commands,
             spatial: SpatialQuery,
             cameras: Query<&Transform, With<crate::camera::FollowCamera>>,
             player: Single<(Entity, &Player, &Transform)>| {
                let (source, player, pose) = *player;
                crate::ranged::spawn_power_projectile(
                    &mut commands,
                    &spatial,
                    &cameras,
                    None,
                    source,
                    player.area,
                    pose,
                    1,
                    0.0,
                    10.0,
                );
            },
        )
        .expect("spawn a player-owned projectile through the real shot path");
    world
        .query_filtered::<Entity, With<crate::ranged::RangedShot>>()
        .single(world)
        .expect("one outgoing projectile")
}
