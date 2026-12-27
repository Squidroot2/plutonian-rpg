use super::*;
use crate::{
    content::{CollectedPickups, PlacedPickup, Placements},
    inventory::{Pickup, PickupArea, pickup_scene, spawn_pickup_with_scene},
    loading::{GameAssets, PendingScene},
    quest::Beacon,
    save::{LiveRestoreMode, capture_area_records},
    storage::{RackDisplay, WeaponRackStorage},
    world::{
        AreaInstance, AreaMember, AreaMembers, SessionEntity, build_area, own_in_area, remove_area,
    },
};
use bevy::gltf::Gltf;

pub(super) fn prepare_area(app: &mut App, area: Area) {
    let server = app.world().resource::<AssetServer>().clone();
    app.world_mut()
        .resource_mut::<GameAssets>()
        .request_area(area, &server);
    step_until(app, 10_000, |world| {
        crate::world::transfer::assets_ready(world, area).expect("valid Area assets")
    });
}

pub(super) fn break_destination(world: &mut World, area: Area) {
    // Built dynamically so `crates/plutonian-assets/src/references.rs` does not
    // scan this test fixture as a shipped `models/*.glb` reference.
    let missing = world
        .resource::<AssetServer>()
        .load::<Gltf>(std::path::Path::new("missing_destination").with_extension("glb"));
    let mut assets = world.resource_mut::<GameAssets>();
    let pair = Some((missing.clone(), missing));
    match area {
        Area::OldRelay => assets.relay = pair,
        Area::Surface => assets.outpost = pair,
        _ => panic!("unsupported failure fixture"),
    }
}

fn playing_campaign() -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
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
    prepare_area(&mut app, Area::OldRelay);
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
    // A member that leaves before teardown must leave the reverse
    // collection too, so teardown neither resurrects nor errors on it.
    assert!(world.despawn(transient));
    let members = world
        .get::<AreaMembers>(relay)
        .expect("the instance tracks its members");
    assert!(members.iter().any(|member| member == loose));
    assert!(!members.iter().any(|member| member == transient));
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
fn surface_scene_ownership_survives_detachment_and_region_edits() {
    use crate::{
        content::{Locations, RegionBounds, SurfaceScene},
        world::{CellManifest, Coverage, PlacementKey},
    };
    let mut app = campaign();
    let world = app.world_mut();
    let surface = instance(world, Area::Surface);
    let coverage = |world: &World, entity| {
        world
            .get::<CellManifest>(entity)
            .expect("campaign manifest")
            .coverage(32.0)
            .expect("grid")
    };
    let before = coverage(world, surface);
    let placements = world.resource::<Placements>();
    for scene in [SurfaceScene::Outpost, SurfaceScene::SouthBasin] {
        assert_eq!(
            before[&PlacementKey::Scene(scene)] == Coverage::AreaWide,
            placements.scene_bounds(scene).is_none(),
            "only scenes without authored bounds stay Area-wide: {scene:?}"
        );
    }
    let child = world
        .query_filtered::<(Entity, &SurfaceScene), (With<ChildOf>, With<Collider>)>()
        .iter(world)
        .find(|(_, scene)| **scene == SurfaceScene::SouthBasin)
        .expect("Basin collision descendant")
        .0;
    world.entity_mut(child).remove::<ChildOf>();
    assert_eq!(
        world.get::<SurfaceScene>(child),
        Some(&SurfaceScene::SouthBasin)
    );
    assert_eq!(world.get::<AreaMember>(child), Some(&AreaMember(surface)));
    capture_area_records(world, Area::Surface);
    remove_area(world, surface);
    assert!(world.get_entity(child).is_err());
    let mut locations = world.resource_mut::<Locations>();
    locations.regions.reverse();
    for region in &mut locations.regions {
        if let RegionBounds::Polygon(vertices) = &mut region.bounds {
            for vertex in vertices {
                vertex[0] += 1000.0;
            }
        }
    }
    let rebuilt =
        build_area(world, Area::Surface, LiveRestoreMode::Reentry).expect("Surface rebuild");
    assert_eq!(before, coverage(world, rebuilt));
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
    world.write_message(SaveAtBed::new(bed));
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
pub(super) fn failed_preparation_and_duplicate_requests_keep_the_resident_run_consistent() {
    let mut app = playing_campaign();
    let world = app.world_mut();
    power_relay(world);
    let source = instance(world, Area::Surface);
    let hatch = dungeon_entity(world, DungeonTarget::Hatch);
    assert!(world.resource::<GameAssets>().relay.is_none());
    break_destination(world, Area::OldRelay);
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
                .notice_text(crate::dialogue::NoticeId::OldRelayHatchObstructed)
        ),
    );
    assert!(world.resource::<GameAssets>().relay.is_none());
    tap_key(&mut app, KeyCode::KeyE, "e");
    let shot = outgoing_shot(app.world_mut());
    let (caster, caster_shot) = outgoing_caster_shot(&mut app);
    app.world_mut().trigger(UseDungeonTarget(hatch));
    app.world_mut().trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, Area::OldRelay);
    assert!(app.world().get_entity(source).is_err());
    assert!(app.world().get_entity(shot).is_err());
    assert!(app.world().get_entity(caster).is_err());
    assert!(app.world().get_entity(caster_shot).is_err());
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
    let catalog = crate::content::test_statuses();
    let slow = catalog
        .get(crate::content::ContentId::new("timed_movement_slow"))
        .expect("shipped slow");
    let slow_group = catalog.group(slow.group).expect("slow group");
    app.world_mut()
        .get_mut::<crate::statuses::ActorStatuses>(player)
        .expect("player statuses")
        .admit(
            slow,
            slow_group,
            crate::statuses::StatusSourceKey {
                effect_id: slow.id,
                grant_id: crate::content::ContentId::new("lethal_departure_test"),
                source_actor: player,
            },
        )
        .expect("slow admitted");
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
    assert!(
        app.world()
            .get::<crate::statuses::ActorStatuses>(player)
            .expect("player statuses")
            .is_empty(),
        "lethal departure frame clears statuses before GameOver"
    );
}

struct SeededTransferStatuses {
    discount_id: crate::statuses::StatusInstanceId,
    discount_uses: Option<u32>,
    player_slow_key: crate::statuses::StatusSourceKey,
    nemi_slow_key: crate::statuses::StatusSourceKey,
    player_slow_remaining: f64,
    player_cooldown_remaining: f64,
    nemi_slow_remaining: f64,
    nemi_cooldown_remaining: f64,
    meal: crate::food::Meal,
    health: f64,
    uumma: f64,
    checkpoint_addr: Option<usize>,
}

fn nemi_entity(world: &mut World) -> Entity {
    world
        .query::<(Entity, &crate::content::NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == crate::content::NpcId::Nemi).then_some(entity))
        .expect("Nemi exists on Surface")
}

fn seed_transfer_statuses(
    world: &mut World,
    player: Entity,
    nemi: Entity,
) -> SeededTransferStatuses {
    let meal = crate::food::Meal::eaten(crate::food::MealEffects {
        health: Some(crate::food::PoolBonus::Fortify(5)),
        stamina: None,
        uumma: None,
    });
    world.entity_mut(player).insert(meal);
    let mut health = world
        .get::<Health>(player)
        .expect("player health")
        .current();
    if health > 10.0 {
        health -= 5.0;
        world
            .get_mut::<Health>(player)
            .expect("player health")
            .set_current(health);
    }
    let mut uumma = world
        .get::<crate::combat::Uumma>(player)
        .expect("player uumma")
        .current();
    if uumma > 10.0 {
        uumma -= 5.0;
        world
            .get_mut::<crate::combat::Uumma>(player)
            .expect("player uumma")
            .set_current(uumma);
    }
    let catalog = crate::content::test_statuses();
    let discount = catalog
        .get(crate::content::ContentId::new("next_cast_discount"))
        .expect("shipped discount");
    let discount_group = catalog.group(discount.group).expect("discount group");
    let slow = catalog
        .get(crate::content::ContentId::new("timed_movement_slow"))
        .expect("shipped slow");
    let slow_group = catalog.group(slow.group).expect("slow group");

    let discount_key = crate::statuses::StatusSourceKey {
        effect_id: discount.id,
        grant_id: crate::content::ContentId::new("transfer_discount"),
        source_actor: player,
    };
    let player_slow_key = crate::statuses::StatusSourceKey {
        effect_id: slow.id,
        grant_id: crate::content::ContentId::new("nemi_slow"),
        source_actor: nemi,
    };
    let nemi_slow_key = crate::statuses::StatusSourceKey {
        effect_id: slow.id,
        grant_id: crate::content::ContentId::new("player_slow"),
        source_actor: player,
    };

    let (discount_id, player_slow_id) = {
        let mut statuses = world
            .get_mut::<crate::statuses::ActorStatuses>(player)
            .expect("player statuses");
        let discount_id = statuses
            .admit(discount, discount_group, discount_key)
            .expect("discount admitted");
        assert!(statuses.reserve_use(discount_id));
        let slow_id = statuses
            .admit(slow, slow_group, player_slow_key)
            .expect("player slow admitted");
        for power in ["crystalline_ward", "mending"] {
            let status = catalog
                .get(crate::content::ContentId::new(power))
                .expect("shipped cast status");
            statuses
                .admit(
                    status,
                    catalog.group(status.group).expect("cast status group"),
                    crate::statuses::StatusSourceKey {
                        effect_id: status.id,
                        grant_id: status.id,
                        source_actor: player,
                    },
                )
                .expect("cast status admitted");
        }
        (discount_id, slow_id)
    };
    let nemi_slow_id = world
        .get_mut::<crate::statuses::ActorStatuses>(nemi)
        .expect("Nemi statuses")
        .admit(slow, slow_group, nemi_slow_key)
        .expect("Nemi slow admitted");

    world
        .entity_mut(player)
        .insert(crate::powers::CastCycle::Casting {
            power: crate::content::ContentId::new("heal"),
            aim: crate::powers::CastAim::Caster,
            elapsed: 0.0,
            duration: 1.0,
            cost: 20.0,
            status_uses: vec![discount_id],
        });
    assert!(
        world
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(42)))
    );
    // Advance timers once before recording the baseline so rollback tests
    // distinguish preserved remaining time from a fresh full-duration reset.
    world
        .get_mut::<crate::statuses::ActorStatuses>(player)
        .expect("player statuses")
        .advance(0.5);
    world
        .get_mut::<crate::statuses::ActorStatuses>(nemi)
        .expect("Nemi statuses")
        .advance(0.5);

    let player_statuses = world
        .get::<crate::statuses::ActorStatuses>(player)
        .expect("player statuses");
    let nemi_statuses = world
        .get::<crate::statuses::ActorStatuses>(nemi)
        .expect("Nemi statuses");
    SeededTransferStatuses {
        discount_id,
        discount_uses: discount.uses,
        player_slow_key,
        nemi_slow_key,
        player_slow_remaining: player_statuses
            .instance(player_slow_id)
            .expect("player slow")
            .remaining_s
            .expect("timed slow"),
        player_cooldown_remaining: player_statuses
            .cooldown_remaining(&player_slow_key)
            .expect("player cooldown"),
        nemi_slow_remaining: nemi_statuses
            .instance(nemi_slow_id)
            .expect("Nemi slow")
            .remaining_s
            .expect("timed slow"),
        nemi_cooldown_remaining: nemi_statuses
            .cooldown_remaining(&nemi_slow_key)
            .expect("Nemi cooldown"),
        meal,
        health,
        uumma,
        checkpoint_addr: world
            .resource::<RunSave>()
            .checkpoint()
            .map(|snapshot| std::ptr::from_ref(snapshot).addr()),
    }
}

fn assert_preserved_time(actual: f64, expected: f64, label: &str) {
    assert!(
        actual > 0.0 && actual <= expected + 1e-6 && expected - actual <= 0.12,
        "{label}: expected remaining ~{expected:.3}s (within departure/return steps), got {actual:.3}s"
    );
}

fn assert_restored_statuses(
    world: &World,
    player: Entity,
    nemi: Entity,
    seeded: &SeededTransferStatuses,
    phase: &str,
) {
    assert!(
        matches!(
            world.get::<crate::powers::CastCycle>(player),
            Some(crate::powers::CastCycle::Idle)
        ),
        "{phase}: cancelled cast does not restart"
    );
    let expected_player_key = crate::statuses::StatusSourceKey {
        source_actor: nemi,
        ..seeded.player_slow_key
    };
    let player_statuses = world
        .get::<crate::statuses::ActorStatuses>(player)
        .expect("player statuses");
    let discount = player_statuses
        .instance(seeded.discount_id)
        .expect("discount remains live");
    assert_eq!(
        discount.remaining_uses, seeded.discount_uses,
        "{phase}: uses kept"
    );
    assert_eq!(discount.reserved_uses, 0, "{phase}: reservation released");
    let player_slow = player_statuses
        .instances()
        .iter()
        .find(|inst| inst.key == expected_player_key)
        .expect("player slow restored with remapped source_actor");
    assert_preserved_time(
        player_slow.remaining_s.expect("timed slow"),
        seeded.player_slow_remaining,
        &format!("{phase}: player slow remaining time"),
    );
    let player_cd = player_statuses
        .cooldown_remaining(&expected_player_key)
        .expect("player cooldown restored with remapped source_actor");
    assert_preserved_time(
        player_cd,
        seeded.player_cooldown_remaining,
        &format!("{phase}: player cooldown remaining time"),
    );

    let nemi_statuses = world
        .get::<crate::statuses::ActorStatuses>(nemi)
        .expect("Nemi statuses");
    let nemi_slow = nemi_statuses
        .instances()
        .iter()
        .find(|inst| inst.key == seeded.nemi_slow_key)
        .expect("Nemi slow restored");
    assert_preserved_time(
        nemi_slow.remaining_s.expect("timed slow"),
        seeded.nemi_slow_remaining,
        &format!("{phase}: Nemi slow remaining time"),
    );
    let nemi_cd = nemi_statuses
        .cooldown_remaining(&seeded.nemi_slow_key)
        .expect("Nemi cooldown restored");
    assert_preserved_time(
        nemi_cd,
        seeded.nemi_cooldown_remaining,
        &format!("{phase}: Nemi cooldown remaining time"),
    );
}

fn assert_meal_pools_checkpoint(world: &World, player: Entity, seeded: &SeededTransferStatuses) {
    assert_eq!(world.get::<crate::food::Meal>(player), Some(&seeded.meal));
    let health = world.get::<Health>(player).expect("health");
    assert!(
        health.current() >= seeded.health - 1e-6 && health.current() < health.maximum(),
        "health pool must stay wounded without reset or extra loss (was {}, now {}/{})",
        seeded.health,
        health.current(),
        health.maximum()
    );
    let uumma = world.get::<crate::combat::Uumma>(player).expect("uumma");
    assert!(
        uumma.current() >= seeded.uumma - 1e-6 && uumma.current() < uumma.maximum(),
        "uumma pool must neither pay the cancelled cast nor reset (was {}, now {}/{})",
        seeded.uumma,
        uumma.current(),
        uumma.maximum()
    );
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .map(|snapshot| std::ptr::from_ref(snapshot).addr()),
        seeded.checkpoint_addr,
        "Area transfer must not modify the saved checkpoint"
    );
}

#[test]
fn transfer_rollback_preserves_statuses_and_success_discards_them() {
    let mut app = playing_campaign();
    let world = app.world_mut();
    power_relay(world);
    let source = instance(world, Area::Surface);
    let player = world.player_entity();
    let old_nemi = nemi_entity(world);
    let hatch = dungeon_entity(world, DungeonTarget::Hatch);
    let seeded = seed_transfer_statuses(world, player, old_nemi);

    // Phase 1: failed preparation before teardown.
    break_destination(world, Area::OldRelay);
    world.trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, Area::Surface);
    assert_eq!(instance(app.world_mut(), Area::Surface), source);
    assert_restored_statuses(app.world(), player, old_nemi, &seeded, "failed preparation");
    assert_meal_pools_checkpoint(app.world(), player, &seeded);

    // Phase 2: failed landing after teardown and source reconstruction.
    assert!(
        app.world_mut()
            .get_mut::<crate::statuses::ActorStatuses>(player)
            .expect("player statuses")
            .reserve_use(seeded.discount_id)
    );
    app.world_mut()
        .entity_mut(player)
        .insert(crate::powers::CastCycle::Casting {
            power: crate::content::ContentId::new("heal"),
            aim: crate::powers::CastAim::Caster,
            elapsed: 0.0,
            duration: 1.0,
            cost: 20.0,
            status_uses: vec![seeded.discount_id],
        });
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: Area::OldRelay,
            probe: Vec3::new(999.0, 999.0, 999.0),
            yaw: None,
            notice: crate::dialogue::NoticeId::OldRelayHatchObstructed,
            portal: Some(DungeonTarget::Hatch),
        });
    wait_for_transfer(&mut app, Area::Surface);
    let rebuilt_surface = instance(app.world_mut(), Area::Surface);
    let rebuilt_nemi = nemi_entity(app.world_mut());
    assert_ne!(rebuilt_surface, source);
    assert_ne!(rebuilt_nemi, old_nemi);
    assert_restored_statuses(app.world(), player, rebuilt_nemi, &seeded, "failed landing");
    assert_meal_pools_checkpoint(app.world(), player, &seeded);

    // Phase 3: successful transfer and return discard all temporary status state.
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    assert!(
        app.world()
            .get::<crate::statuses::ActorStatuses>(player)
            .expect("player statuses")
            .is_empty(),
        "successful transfer discards player statuses"
    );
    assert!(
        app.world_mut()
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(42))),
        "successful transfer clears StatusEventLog"
    );
    assert_meal_pools_checkpoint(app.world(), player, &seeded);

    use_dungeon(&mut app, DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    let final_nemi = nemi_entity(app.world_mut());
    assert!(
        app.world()
            .get::<crate::statuses::ActorStatuses>(player)
            .expect("player statuses")
            .is_empty(),
        "return transfer keeps player statuses empty"
    );
    assert!(
        app.world()
            .get::<crate::statuses::ActorStatuses>(final_nemi)
            .expect("Nemi statuses")
            .is_empty(),
        "return transfer restores no temporary statuses on source actors"
    );
    assert_meal_pools_checkpoint(app.world(), player, &seeded);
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
                let (origin, aim) =
                    crate::ranged::crosshair_release(&spatial, &cameras, source, pose, 10.0);
                crate::ranged::spawn_power_projectile(
                    &mut commands,
                    None,
                    source,
                    player.area,
                    origin,
                    aim,
                    crate::ranged::PowerShot {
                        power: crate::content::ContentId::new("crystal_bolt"),
                        damage: 1,
                        speed_mps: 0.0,
                        travel_m: 10.0,
                    },
                );
            },
        )
        .expect("spawn a player-owned projectile through the real shot path");
    world
        .query_filtered::<Entity, With<crate::ranged::RangedShot>>()
        .single(world)
        .expect("one outgoing projectile")
}

/// A Surface caster's bolt, released through the shared cast cycle.
/// It hangs at the muzzle, so only teardown can remove it.
fn outgoing_caster_shot(app: &mut App) -> (Entity, Entity) {
    let power = crate::content::ContentId::new("crystal_bolt");
    app.insert_resource(
        ron::from_str::<crate::content::Powers>(
            r#"[(
                id: "crystal_bolt",
                name: "Crystal Bolt",
                targeting: Projectile(damage: 1, speed_mps: 0.0, travel_m: 10.0),
                cost: 25,
                cast_s: 0.1,
                min_focus: 1,
            )]"#,
        )
        .expect("stationary bolt catalog"),
    );
    let mut known = crate::powers::KnownPowers::default();
    known.learn(power);
    let world = app.world_mut();
    let caster = world
        .spawn((
            crate::powers::caster_components(
                crate::attributes::AttributeRanks::default(),
                known,
                Area::Surface,
            ),
            SessionEntity,
            Transform::from_xyz(0.0, 30.0, 0.0),
        ))
        .id();
    own_in_area(&mut world.commands(), caster, Area::Surface);
    world.flush();
    let mut shots = world.query_filtered::<Entity, With<crate::ranged::RangedShot>>();
    let earlier: Vec<Entity> = shots.iter(world).collect();
    world.trigger(crate::powers::RequestCast {
        caster,
        power,
        heading: Dir3::Y,
    });
    step_until(app, 100, |world| {
        !world
            .get::<crate::powers::CastCycle>(caster)
            .expect("caster cycle")
            .is_casting()
    });
    let world = app.world_mut();
    let shot = shots
        .iter(world)
        .find(|shot| !earlier.contains(shot))
        .expect("the caster's cast released a bolt");
    (caster, shot)
}

const TEST_CELL_WIDTH_M: f32 = 32.0;

fn surface_encounter(world: &mut World, id: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == id).then_some(entity))
        .expect("encounter exists on Surface")
}

fn spawn_surface_drop(world: &mut World, item: ItemKind, position: Vec3) -> Entity {
    let stack = Pickup { item, quantity: 1 };
    let scene = pickup_scene(
        world.resource::<GameAssets>(),
        world.resource::<Assets<Gltf>>(),
        stack.item,
    );
    let pickup = spawn_pickup_with_scene(
        &mut world.commands(),
        scene,
        format!("Dropped {item:?}"),
        stack,
        Area::Surface,
        position,
    );
    world.flush();
    pickup
}

fn spawn_fresh_guard(
    world: &mut World,
    id: EncounterId,
    position: Vec3,
    max_hp: f64,
    xp: u16,
) -> Entity {
    let entity = world
        .spawn((
            SessionEntity,
            id,
            crate::enemy::EncounterClass::Consequential,
            Transform::from_translation(position),
            Health::new(max_hp),
            crate::interaction::CorpseLoot::empty(Area::Surface),
            crate::experience::ExperienceReward::new(xp),
            Collider::sphere(0.5),
        ))
        .id();
    own_in_area(&mut world.commands(), entity, Area::Surface);
    world.flush();
    entity
}

fn spawn_fresh_disposable(
    world: &mut World,
    id: EncounterId,
    position: Vec3,
    max_hp: f64,
    xp: u16,
) -> Entity {
    let entity = world
        .spawn((
            SessionEntity,
            id,
            crate::enemy::EncounterClass::Disposable,
            Transform::from_translation(position),
            Health::new(max_hp),
            crate::interaction::CorpseLoot::empty(Area::Surface),
            crate::experience::ExperienceReward::new(xp),
            Collider::sphere(0.5),
        ))
        .id();
    own_in_area(&mut world.commands(), entity, Area::Surface);
    world.flush();
    entity
}

fn spawn_fresh_tovan(
    world: &mut World,
    position: Vec3,
    max_hp: f64,
    stock: std::collections::BTreeMap<ItemKind, u32>,
    purse: u64,
) -> Entity {
    let tovan_id = crate::content::ContentId::new("tovan");
    let entity = world
        .spawn((
            SessionEntity,
            crate::content::NpcId::Tovan,
            Transform::from_translation(position),
            Health::new(max_hp),
            crate::trading::Merchant::new(tovan_id, stock, purse),
        ))
        .id();
    own_in_area(&mut world.commands(), entity, Area::Surface);
    world.flush();
    entity
}

fn wound_and_advance_setup(app: &mut App) -> (EncounterId, Vec3, Vec3, u32) {
    use crate::storage::{ChestId, ChestStorage};
    let world = app.world_mut();
    let guard_id = EncounterId::Guard(crate::guard::GuardPost::West);
    let guard = surface_encounter(world, guard_id);
    let guard_pos = world
        .get::<Transform>(guard)
        .expect("guard transform")
        .translation;
    let player = world.player_entity();
    world.write_message(Hit {
        source: player,
        target: guard,
        damage: 30,
        contact: None,
    });
    let drop_pos = guard_pos + Vec3::new(1.5, 0.0, 0.0);
    spawn_surface_drop(world, ItemKind::FieldSpear, drop_pos);
    let before_chest = world
        .resource::<ChestStorage>()
        .get(ChestId::Supply)
        .count(ItemKind::Battery);
    if before_chest > 0 {
        world
            .resource_mut::<ChestStorage>()
            .get_mut(ChestId::Supply)
            .remove(ItemKind::Battery, before_chest);
    }
    let after_chest = world
        .resource::<ChestStorage>()
        .get(ChestId::Supply)
        .count(ItemKind::Battery);
    app.update();
    // Clear hostility alarm so the uninterrupted control run stays in Playing
    // while measuring pure elapsed health recovery rather than dying to guards.
    *app.world_mut()
        .resource_mut::<crate::hostility::Hostility>() = crate::hostility::Hostility::default();
    (guard_id, guard_pos, drop_pos, after_chest)
}

fn assert_shot_retains_target(world: &mut World, shot_pos: Vec3, max_hp: f64, xp: u16) {
    use crate::{save::evict_cell, world::cell_of};
    let shot_cell = cell_of(shot_pos, TEST_CELL_WIDTH_M).expect("shot cell");
    let target_id = EncounterId::Added(crate::content::ContentId::new("shot_target_fixture"));
    let target = spawn_fresh_disposable(world, target_id, shot_pos + Vec3::X * 0.5, max_hp, xp);
    let shot = outgoing_shot(world);
    world
        .get_mut::<Transform>(shot)
        .expect("shot transform")
        .translation = shot_pos;
    let report =
        evict_cell(world, Area::Surface, shot_cell, TEST_CELL_WIDTH_M).expect("evict shot cell");
    assert!(
        report.retained >= 2,
        "both projectile and eligible swept-path target must stay resident"
    );
    assert!(world.get_entity(shot).is_ok());
    assert!(world.get_entity(target).is_ok());
}

#[test]
fn cell_eviction_matches_uninterrupted_recovery_loot_and_chest_state() {
    use crate::{
        save::{evict_cell, reload_cell_records},
        storage::{ChestId, ChestStorage},
        world::cell_of,
    };
    let mut control = playing_campaign();
    let mut evicted = playing_campaign();

    let (guard_id, guard_pos, drop_pos, expected_chest) = wound_and_advance_setup(&mut control);
    let _ = wound_and_advance_setup(&mut evicted);
    let c_guard = surface_encounter(control.world_mut(), guard_id);
    let wounded_hp = control
        .world()
        .get::<Health>(c_guard)
        .expect("wounded health")
        .current();
    let max_hp = control
        .world()
        .get::<Health>(c_guard)
        .expect("max health")
        .maximum();
    let guard_xp = 1u16;

    let guard_cell = cell_of(guard_pos, TEST_CELL_WIDTH_M).expect("guard cell");
    let drop_cell = cell_of(drop_pos, TEST_CELL_WIDTH_M).expect("drop cell");

    // In-flight projectile retention: a shot in a separate remote Cell must
    // retain both itself AND an eligible target along its swept corridor.
    assert_shot_retains_target(
        evicted.world_mut(),
        guard_pos + Vec3::new(TEST_CELL_WIDTH_M * 6.0, 0.0, 0.0),
        max_hp,
        guard_xp,
    );

    let _ = evict_cell(
        evicted.world_mut(),
        Area::Surface,
        guard_cell,
        TEST_CELL_WIDTH_M,
    )
    .expect("evict guard cell");
    if drop_cell != guard_cell {
        let _ = evict_cell(
            evicted.world_mut(),
            Area::Surface,
            drop_cell,
            TEST_CELL_WIDTH_M,
        )
        .expect("evict drop cell");
    }

    // Advance both worlds with exactly one FixedUpdate tick per frame:
    // async loading in `playing_campaign` can leave the two apps' fixed-time
    // accumulators out of phase, causing one extra or fewer recovery tick
    // when stepping by a 20 ms manual duration.
    control.insert_resource(bevy::time::TimeUpdateStrategy::FixedTimesteps(1));
    evicted.insert_resource(bevy::time::TimeUpdateStrategy::FixedTimesteps(1));

    // Advance both worlds in lockstep until the uninterrupted control guard
    // has genuinely begun recovering (strictly between wounded and max HP).
    let mut recovered = false;
    for _ in 0..2_000 {
        control.update();
        evicted.update();
        let control_guard = surface_encounter(control.world_mut(), guard_id);
        let hp = control
            .world()
            .get::<Health>(control_guard)
            .expect("control health")
            .current();
        if hp > wounded_hp && hp < max_hp {
            recovered = true;
            break;
        }
    }
    assert!(recovered, "control guard must begin natural recovery");

    // Reload the evicted cells with a fresh guard entity using the real max HP.
    let fresh_guard = spawn_fresh_guard(
        evicted.world_mut(),
        guard_id,
        guard_pos + Vec3::X * 5.0,
        max_hp,
        guard_xp,
    );
    let restored = reload_cell_records(
        evicted.world_mut(),
        Area::Surface,
        guard_cell,
        TEST_CELL_WIDTH_M,
        &[fresh_guard],
    )
    .expect("reload guard cell");
    assert!(restored >= 1);
    if drop_cell != guard_cell {
        let _ = reload_cell_records(
            evicted.world_mut(),
            Area::Surface,
            drop_cell,
            TEST_CELL_WIDTH_M,
            &[],
        )
        .expect("reload drop cell");
    }

    let control_guard = surface_encounter(control.world_mut(), guard_id);
    let control_hp = control
        .world()
        .get::<Health>(control_guard)
        .expect("control health")
        .current();
    let evicted_hp = evicted
        .world()
        .get::<Health>(fresh_guard)
        .expect("evicted health")
        .current();
    assert!(
        evicted_hp > wounded_hp && evicted_hp < max_hp,
        "expected partial recovery between {wounded_hp} and {max_hp}, got {evicted_hp}"
    );
    assert!(
        (control_hp - evicted_hp).abs() < 1e-4,
        "evicted regen must match uninterrupted run: control={control_hp}, evicted={evicted_hp}"
    );
    assert_eq!(
        evicted
            .world()
            .get::<Transform>(fresh_guard)
            .expect("guard pose")
            .translation,
        guard_pos,
        "Cell reload must keep captured pose instead of resetting to authored post"
    );
    assert_eq!(
        evicted
            .world_mut()
            .query::<(&Pickup, &PickupArea)>()
            .iter(evicted.world())
            .filter(|(stack, owner)| stack.item == ItemKind::FieldSpear && owner.0 == Area::Surface)
            .count(),
        1,
        "dropped sword must exist exactly once after eviction and return"
    );
    assert_eq!(
        evicted
            .world()
            .resource::<ChestStorage>()
            .get(ChestId::Supply)
            .count(ItemKind::Battery),
        expected_chest,
        "looted chest must stay looted"
    );
}

fn assert_moved_lookup_and_stale_origin_drops(
    world: &mut World,
    guard_id: EncounterId,
    origin_pos: Vec3,
    origin_cell: [i64; 2],
    dest_cell: [i64; 2],
    max_hp: f64,
) {
    let tovan_id = crate::content::ContentId::new("tovan");
    let dest_actors =
        crate::save::evicted_actors_in_cell(world, Area::Surface, dest_cell, TEST_CELL_WIDTH_M)
            .expect("dest actors");
    assert!(dest_actors.encounters.contains(&guard_id));
    assert!(dest_actors.merchants.contains(&tovan_id));
    let origin_actors =
        crate::save::evicted_actors_in_cell(world, Area::Surface, origin_cell, TEST_CELL_WIDTH_M)
            .expect("origin actors");
    assert!(!origin_actors.encounters.contains(&guard_id));
    assert!(!origin_actors.merchants.contains(&tovan_id));

    let stale_guard = spawn_fresh_guard(world, guard_id, origin_pos, max_hp, 1);
    let stale_tovan = spawn_fresh_tovan(
        world,
        origin_pos,
        max_hp,
        std::collections::BTreeMap::from([(ItemKind::MethanePouch, 4)]),
        250,
    );
    let _ = crate::save::reload_cell_records(
        world,
        Area::Surface,
        origin_cell,
        TEST_CELL_WIDTH_M,
        &[stale_guard, stale_tovan],
    )
    .expect("reload origin cell while evicted elsewhere");
    assert!(world.get_entity(stale_guard).is_err());
    assert!(world.get_entity(stale_tovan).is_err());
}

fn assert_moved_cell_state(
    world: &mut World,
    fresh_guard: Entity,
    moved_pos: Vec3,
    sword_id: crate::inventory::LoosePickupId,
    fresh_corpse: Entity,
    remaining_loot: &[Pickup],
    fresh_tovan: Entity,
    player: Entity,
    xp_before: crate::experience::Experience,
    discovery_before: &crate::experience::DiscoveredLocations,
    defeats: &mut bevy::ecs::message::MessageCursor<crate::combat::ActorDefeated>,
) {
    use crate::{
        combat::ActorDefeated,
        experience::{DiscoveredLocations, Experience},
        trading::Merchant,
    };
    assert_eq!(
        world
            .get::<Transform>(fresh_guard)
            .expect("moved guard")
            .translation,
        moved_pos
    );
    let restored_sword = world
        .query::<(&crate::inventory::LoosePickupId, &Transform)>()
        .iter(world)
        .filter(|(id, _)| **id == sword_id)
        .collect::<Vec<_>>();
    assert_eq!(restored_sword.len(), 1);
    assert_eq!(restored_sword[0].1.translation, moved_pos + Vec3::Z);
    assert!(world.get::<Dead>(fresh_corpse).is_some());
    assert_eq!(
        world
            .get::<crate::interaction::CorpseLoot>(fresh_corpse)
            .expect("corpse loot")
            .stacks,
        remaining_loot
    );
    let restored_merchant = world
        .get::<Merchant>(fresh_tovan)
        .expect("restored merchant");
    assert_eq!(restored_merchant.stock_of(ItemKind::MethanePouch), 1);
    assert_eq!(restored_merchant.purse(), 123);
    assert_eq!(
        *world.get::<Experience>(player).expect("player XP"),
        xp_before
    );
    assert_eq!(
        world
            .get::<DiscoveredLocations>(player)
            .expect("player discoveries"),
        discovery_before
    );
    assert_eq!(
        defeats
            .read(world.resource::<Messages<ActorDefeated>>())
            .count(),
        0,
        "reloading a corpse must never emit ActorDefeated"
    );
}

#[test]
fn cell_eviction_preserves_moved_actors_pickups_merchants_corpses_and_idempotence() {
    use crate::{
        combat::ActorDefeated,
        experience::{DiscoveredLocations, Experience},
        save::{evict_cell, reload_cell_records},
        world::cell_of,
    };
    let mut app = playing_campaign();
    let world = app.world_mut();
    let player = world.player_entity();
    let guard_id = EncounterId::Guard(crate::guard::GuardPost::West);
    let guard = surface_encounter(world, guard_id);
    let guard_max = world.get::<Health>(guard).expect("guard hp").maximum();
    let guard_xp = 1u16;
    let origin_pos = world
        .get::<Transform>(guard)
        .expect("guard transform")
        .translation;
    let moved_pos = origin_pos + Vec3::new(TEST_CELL_WIDTH_M * 3.0, 0.0, 0.0);
    let origin_cell = cell_of(origin_pos, TEST_CELL_WIDTH_M).expect("origin cell");
    let dest_cell = cell_of(moved_pos, TEST_CELL_WIDTH_M).expect("dest cell");
    assert_ne!(origin_cell, dest_cell);

    // Move both an enemy and a dropped loose pickup across a Cell boundary.
    world
        .get_mut::<Transform>(guard)
        .expect("guard transform")
        .translation = moved_pos;
    let sword = spawn_surface_drop(world, ItemKind::FieldSpear, origin_pos);
    let sword_id = *world
        .get::<crate::inventory::LoosePickupId>(sword)
        .expect("loose pickup gets in-run ID");
    world
        .get_mut::<Transform>(sword)
        .expect("sword transform")
        .translation = moved_pos + Vec3::Z;

    // Stage a partially looted corpse and a modified merchant in `dest_cell`.
    let corpse_id = EncounterId::Added(crate::content::ContentId::new("cell_test_corpse"));
    let remaining_loot = vec![Pickup {
        item: ItemKind::Scrap,
        quantity: 1,
    }];
    let corpse = spawn_fresh_disposable(world, corpse_id, moved_pos + Vec3::X, guard_max, 1);
    world.entity_mut(corpse).insert((
        Dead,
        crate::interaction::CorpseLoot {
            stacks: remaining_loot.clone(),
            area: Area::Surface,
        },
    ));
    let tovan = spawn_fresh_tovan(
        world,
        moved_pos + Vec3::Z * 2.0,
        guard_max,
        std::collections::BTreeMap::from([(ItemKind::MethanePouch, 1)]),
        123,
    );

    let xp_before = *world.get::<Experience>(player).expect("player XP");
    let discovery_before = world
        .get::<DiscoveredLocations>(player)
        .expect("player discoveries")
        .clone();
    let mut defeats = world
        .resource::<Messages<ActorDefeated>>()
        .get_cursor_current();

    // Evicting the original cell leaves moved actors and pickups resident.
    let _ = evict_cell(world, Area::Surface, origin_cell, TEST_CELL_WIDTH_M)
        .expect("evict origin cell");
    assert!(world.get_entity(guard).is_ok());
    assert!(world.get_entity(sword).is_ok());

    // Reloading the original cell while the guard is live despawns duplicates.
    let dup_guard = spawn_fresh_guard(world, guard_id, origin_pos, guard_max, guard_xp);
    let _ = reload_cell_records(
        world,
        Area::Surface,
        origin_cell,
        TEST_CELL_WIDTH_M,
        &[dup_guard],
    )
    .expect("reload origin cell");
    assert!(world.get_entity(dup_guard).is_err());

    // Evicting the destination cell captures moved entities, corpse, and merchant.
    let dest_evict =
        evict_cell(world, Area::Surface, dest_cell, TEST_CELL_WIDTH_M).expect("evict dest cell");
    assert_eq!(dest_evict.evicted, 4);
    assert!(world.get_entity(guard).is_err());
    assert!(world.get_entity(sword).is_err());
    assert!(world.get_entity(corpse).is_err());
    assert!(world.get_entity(tovan).is_err());

    assert_moved_lookup_and_stale_origin_drops(
        world,
        guard_id,
        origin_pos,
        origin_cell,
        dest_cell,
        guard_max,
    );

    // Reload destination cell WITHOUT hand-spawning the moved guard: encounters
    // reconstruct automatically from catalogs; repeat reload is idempotent.
    let fresh_corpse = spawn_fresh_disposable(world, corpse_id, origin_pos, guard_max, 1);
    let fresh_tovan = spawn_fresh_tovan(
        world,
        origin_pos,
        guard_max,
        std::collections::BTreeMap::from([(ItemKind::MethanePouch, 4)]),
        250,
    );
    let _ = reload_cell_records(
        world,
        Area::Surface,
        dest_cell,
        TEST_CELL_WIDTH_M,
        &[fresh_corpse, fresh_tovan],
    )
    .expect("first dest reload");
    let fresh_guard = surface_encounter(world, guard_id);
    let second = reload_cell_records(world, Area::Surface, dest_cell, TEST_CELL_WIDTH_M, &[])
        .expect("second dest reload");
    assert_eq!(second, 0);

    assert_moved_cell_state(
        world,
        fresh_guard,
        moved_pos,
        sword_id,
        fresh_corpse,
        &remaining_loot,
        fresh_tovan,
        player,
        xp_before,
        &discovery_before,
        &mut defeats,
    );
}

fn stage_evicted_merge_cell(
    world: &mut World,
    remote: Vec3,
    cell: [i64; 2],
) -> (EncounterId, Vec<Pickup>, EncounterId, f64) {
    use crate::save::evict_cell;
    let guard_id = EncounterId::Guard(crate::guard::GuardPost::West);
    let guard = surface_encounter(world, guard_id);
    let guard_loot = vec![Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    }];
    world
        .get_mut::<Transform>(guard)
        .expect("guard transform")
        .translation = remote;
    world
        .get_mut::<Health>(guard)
        .expect("guard hp")
        .set_current(0.0);
    world.entity_mut(guard).insert((
        Dead,
        crate::interaction::CorpseLoot {
            stacks: guard_loot.clone(),
            area: Area::Surface,
        },
    ));
    let worm_id = EncounterId::Added(crate::content::ContentId::new("near_trail_worm"));
    let worm = surface_encounter(world, worm_id);
    let worm_max = world.get::<Health>(worm).expect("worm hp").maximum();
    world
        .get_mut::<Transform>(worm)
        .expect("worm transform")
        .translation = remote + Vec3::X;
    world
        .get_mut::<Health>(worm)
        .expect("worm hp")
        .set_current(12.0);
    spawn_surface_drop(world, ItemKind::FieldSpear, remote + Vec3::Z);
    spawn_fresh_tovan(
        world,
        remote + Vec3::X * 2.0,
        worm_max,
        std::collections::BTreeMap::from([(ItemKind::MethanePouch, 1)]),
        77,
    );

    let report = evict_cell(world, Area::Surface, cell, TEST_CELL_WIDTH_M).expect("evict cell");
    assert_eq!(report.evicted, 4);
    assert!(
        world
            .resource::<crate::save::LiveAreaRecords>()
            .has_evicted(Area::Surface)
    );
    (guard_id, guard_loot, worm_id, worm_max)
}

fn count_surface_spears(world: &mut World) -> usize {
    world
        .query::<(&Pickup, &PickupArea)>()
        .iter(world)
        .filter(|(stack, owner)| stack.item == ItemKind::FieldSpear && owner.0 == Area::Surface)
        .count()
}

fn assert_dead_guard_loot(world: &mut World, guard_id: EncounterId, expected: &[Pickup]) {
    let guard = surface_encounter(world, guard_id);
    assert!(world.get::<Dead>(guard).is_some());
    assert_eq!(
        world
            .get::<crate::interaction::CorpseLoot>(guard)
            .expect("guard loot")
            .stacks,
        expected
    );
}

#[test]
fn absent_cells_merge_through_sleep_bed_save_load_rollback_and_transfers() {
    use crate::{
        save::{evict_cell, reload_cell_records},
        world::cell_of,
    };
    let mut app = playing_campaign();
    let world = app.world_mut();
    power_relay(world);
    let remote = Vec3::new(TEST_CELL_WIDTH_M * 4.0, 1.0, TEST_CELL_WIDTH_M * 2.0);
    let cell = cell_of(remote, TEST_CELL_WIDTH_M).expect("remote cell");
    let (guard_id, guard_loot, worm_id, worm_max) = stage_evicted_merge_cell(world, remote, cell);

    // 1. Failed transfer before teardown keeps both source and evicted records intact.
    let source = instance(world, Area::Surface);
    let hatch = dungeon_entity(world, DungeonTarget::Hatch);
    break_destination(world, Area::OldRelay);
    world.trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, Area::Surface);
    assert_eq!(instance(app.world_mut(), Area::Surface), source);
    assert!(
        app.world()
            .resource::<crate::save::LiveAreaRecords>()
            .has_evicted(Area::Surface)
    );

    // 2. Sleep (non-renewal) merges evicted state into the bed checkpoint.
    let bed = tent_bed(app.world_mut());
    app.world_mut().write_message(SaveAtBed::new(bed));
    app.update();
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save merges absent cells")
        .clone();
    assert_eq!(
        checkpoint
            .pickups
            .iter()
            .filter(|p| p.area == Area::Surface && p.stack.item == ItemKind::FieldSpear)
            .count(),
        1,
        "bed save must include the evicted loose sword exactly once"
    );

    // Sleep healed the evicted living worm record.
    let fresh_worm =
        spawn_fresh_disposable(app.world_mut(), worm_id, remote + Vec3::X, worm_max, 1);
    let _ = reload_cell_records(
        app.world_mut(),
        Area::Surface,
        cell,
        TEST_CELL_WIDTH_M,
        &[fresh_worm],
    )
    .expect("reload worm after sleep");
    assert!(
        app.world()
            .get::<Health>(fresh_worm)
            .expect("worm health")
            .is_full(),
        "sleep must heal evicted living actors"
    );

    // 3. Failed transfer after teardown merges resident + evicted and recovers exact state.
    app.world_mut()
        .get_mut::<Health>(fresh_worm)
        .expect("worm health")
        .set_current(9.0);
    let _ =
        evict_cell(app.world_mut(), Area::Surface, cell, TEST_CELL_WIDTH_M).expect("re-evict worm");
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: Area::OldRelay,
            probe: Vec3::new(999.0, 999.0, 999.0),
            yaw: None,
            notice: crate::dialogue::NoticeId::OldRelayHatchObstructed,
            portal: Some(DungeonTarget::Hatch),
        });
    wait_for_transfer(&mut app, Area::Surface);
    assert!(
        !app.world()
            .resource::<crate::save::LiveAreaRecords>()
            .has_evicted(Area::Surface),
        "departure capture merges evicted records into whole-Area state"
    );
    assert_eq!(count_surface_spears(app.world_mut()), 1);

    // 4. Successful transfer and return preserve merged evicted state.
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    use_dungeon(&mut app, DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    assert_dead_guard_loot(app.world_mut(), guard_id, &guard_loot);

    // 5. Death rollback / checkpoint load resets all evicted state and rebuilds cleanly.
    let _ = evict_cell(app.world_mut(), Area::Surface, cell, TEST_CELL_WIDTH_M);
    load_session(&mut app);
    assert!(
        !app.world()
            .resource::<crate::save::LiveAreaRecords>()
            .has_evicted(Area::Surface)
    );
    assert_dead_guard_loot(app.world_mut(), guard_id, &guard_loot);
    assert_eq!(count_surface_spears(app.world_mut()), 1);
}
