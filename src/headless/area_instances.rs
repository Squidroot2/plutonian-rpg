use super::*;
use crate::{
    content::{CollectedPickups, PlacedPickup, Placements},
    inventory::{Pickup, PickupArea, pickup_scene, spawn_pickup_with_scene},
    loading::{GameAssets, PendingScene},
    quest::Beacon,
    world::{AreaInstance, AreaMember, SessionEntity, build_area, own_in_area, remove_area},
};
use bevy::gltf::Gltf;

fn campaign() -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    load_session(&mut app);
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
        .expect("startup builds every campaign Area")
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
    let relay = instance(world, Area::OldRelay);
    let nest = instance(world, Area::WormNest);
    let surface = instance(world, Area::Surface);
    remove_area(world, relay);
    remove_area(world, nest);
    // Leave an unrelated scene permanently pending to exercise the local wait.
    let pending = world
        .spawn((PendingScene, SessionEntity, AreaMember(surface)))
        .id();
    let canceled = build_area(world, Area::OldRelay).expect("Relay can build with warm assets");
    remove_area(world, canceled);
    let relay = build_area(world, Area::OldRelay).expect("Relay can build after cancellation");
    assert_ne!(relay, canceled);
    wait_for_area(&mut app, relay);

    let world = app.world_mut();
    assert_eq!(build_area(world, Area::OldRelay), Some(relay));
    let (child, light, collider, actor) = relay_members(world, relay);
    world.entity_mut(child).remove::<ChildOf>();
    let loose = spawn_loose_stack(world);
    assert_eq!(world.get::<AreaMember>(loose), Some(&AreaMember(relay)));
    let transient = world
        .spawn((Name::new("Temporary Area effect"), SessionEntity))
        .id();
    own_in_area(&mut world.commands(), transient, Area::OldRelay);
    world.flush();
    remove_area(world, relay);
    for removed in [relay, child, light, collider, actor, loose, transient] {
        assert!(world.get_entity(removed).is_err());
    }
    assert!(world.get::<Player>(player).is_some());
    assert!(world.get::<PendingScene>(pending).is_some());
    assert!(world.get::<AreaInstance>(surface).is_some());

    let rebuilt = build_area(world, Area::OldRelay).expect("Relay can rebuild");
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
fn rebuilding_surface_applies_the_existing_journal_and_collected_pickups() {
    let mut app = campaign();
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
    remove_area(world, surface);
    let rebuilt = build_area(world, Area::Surface).expect("Surface can rebuild");
    wait_for_area(&mut app, rebuilt);
    let world = app.world_mut();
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
