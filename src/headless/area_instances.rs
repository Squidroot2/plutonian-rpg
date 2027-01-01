use super::*;
use crate::{
    content::{Areas, BedDefinition, CollectedPickups, ContentId, PlacedPickup, Placements},
    headless_harness::{SleepMenuChoice, confirm_sleep_choice, open_sleep_menu},
    inventory::{Pickup, PickupArea, pickup_scene, spawn_pickup_with_scene},
    loading::{GameAssets, PendingScene},
    save::{ActiveBed, CheckpointBed, EncounterId, LiveRestoreMode, RunSave, capture_area_records},
    storage::{RackDisplay, WeaponRackStorage},
    world::{
        AreaInstance, AreaMember, AreaMembers, Beacon, SessionEntity, build_area, own_in_area,
        remove_area,
    },
};
use bevy::gltf::Gltf;

pub(super) fn prepare_area(app: &mut App, area: AreaId) {
    let server = app.world().resource::<AssetServer>().clone();
    let areas = app.world().resource::<crate::content::Areas>().clone();
    app.world_mut()
        .resource_mut::<GameAssets>()
        .request_area(&areas, area, &server);
    step_until(app, 10_000, |world| {
        crate::world::transfer::assets_ready(world, area).expect("valid Area assets")
    });
}

pub(super) fn break_destination(world: &mut World, area: AreaId) {
    // Built dynamically so `crates/plutonian-assets/src/references.rs` does not
    // scan this test fixture as a shipped `models/*.glb` reference.
    let missing = world
        .resource::<AssetServer>()
        .load::<Gltf>(std::path::Path::new("missing_destination").with_extension("glb"));
    let mut assets = world.resource_mut::<GameAssets>();
    match area {
        AreaId::OldRelay | AreaId::NivalisBasin => {
            assets.set_test_scenes(area, vec![(missing.clone(), missing)]);
        }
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

fn instance(world: &mut World, area: AreaId) -> Entity {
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

const TEST_CATALOG_BED: ContentId = ContentId::new("test_catalog_checkpoint_bed");
const TEST_CATALOG_BED_NAME: &str = "Test catalog cot";
const TEST_CATALOG_BED_ANCHOR: [f32; 3] = [10.5, -0.12, -4.4];
const TEST_CATALOG_BED_ARRIVAL_OFFSET: [f32; 3] = [0.25, 0.20, 1.68];
const TEST_CATALOG_BED_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, 0.20, 0.85);

fn add_test_catalog_bed(areas: &mut Areas) {
    areas
        .areas
        .iter_mut()
        .find(|area| area.id == AreaId::NivalisBasin)
        .expect("Nivalis Basin definition")
        .beds
        .push(BedDefinition {
            id: TEST_CATALOG_BED,
            name: TEST_CATALOG_BED_NAME.to_owned(),
            // Near, but not on top of, the shipped tent cot so the real
            // interaction query selects this test-only catalog definition.
            anchor_local: TEST_CATALOG_BED_ANCHOR,
            arrival_offset: TEST_CATALOG_BED_ARRIVAL_OFFSET,
        });
}

fn catalog_bed_entity(world: &mut World) -> Entity {
    world
        .query::<(Entity, &CheckpointBed)>()
        .iter(world)
        .find_map(|(entity, bed)| (bed.0 == TEST_CATALOG_BED).then_some(entity))
        .expect("test catalog bed is spawned")
}

fn assert_catalog_bed_owned_by(world: &mut World, bed: Entity, owner: Entity) {
    assert_eq!(
        world.get::<AreaMember>(bed),
        Some(&AreaMember(owner)),
        "catalog bed belongs to the live Area build"
    );
    assert_eq!(
        world.get::<Name>(bed).map(Name::as_str),
        Some(TEST_CATALOG_BED_NAME)
    );
    let expected_anchor = world
        .resource::<Areas>()
        .bed(TEST_CATALOG_BED)
        .expect("test catalog bed resolves")
        .anchor;
    assert_eq!(
        world
            .get::<Transform>(bed)
            .expect("bed transform")
            .translation,
        Vec3::from_array(expected_anchor)
    );
}

#[test]
fn catalog_checkpoint_bed_sleeps_saves_recovers_and_tracks_area_lifecycle() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    add_test_catalog_bed(&mut app.world_mut().resource_mut::<Areas>());
    load_session(&mut app);

    let initial_area = instance(app.world_mut(), AreaId::NivalisBasin);
    wait_for_area(&mut app, initial_area);
    let bed = catalog_bed_entity(app.world_mut());
    assert_catalog_bed_owned_by(app.world_mut(), bed, initial_area);
    let (approach, arrival) = {
        let areas = app.world().resource::<Areas>();
        let bed = areas
            .bed(TEST_CATALOG_BED)
            .expect("test catalog bed resolves");
        let anchor = Vec3::from_array(bed.anchor);
        (
            anchor + TEST_CATALOG_BED_APPROACH_OFFSET,
            Vec3::from_array(bed.arrival),
        )
    };

    // Both checkpoint-menu actions remain available: plain sleep advances
    // the day without replacing the rollback snapshot, then save publishes
    // this dynamically cataloged identity as the checkpoint.
    let day_before = open_sleep_menu(&mut app, approach, TEST_CATALOG_BED_NAME);
    assert_eq!(app.world().resource::<ActiveBed>().0, Some(bed));
    confirm_sleep_choice(
        &mut app,
        TEST_CATALOG_BED_NAME,
        SleepMenuChoice::Sleep,
        day_before,
    );
    assert!(
        app.world().resource::<RunSave>().checkpoint().is_none(),
        "plain sleep at a checkpoint bed must not create a checkpoint"
    );

    let day_before = open_sleep_menu(&mut app, approach, TEST_CATALOG_BED_NAME);
    assert_eq!(app.world().resource::<ActiveBed>().0, Some(bed));
    confirm_sleep_choice(
        &mut app,
        TEST_CATALOG_BED_NAME,
        SleepMenuChoice::SleepAndSave,
        day_before,
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("Sleep and Save writes a checkpoint")
            .checkpoint_bed(),
        TEST_CATALOG_BED
    );

    // Reloading resolves the saved bed through the catalog and makes its
    // arrival the player's fall-recovery pose.
    load_session(&mut app);
    let loaded_area = instance(app.world_mut(), AreaId::NivalisBasin);
    wait_for_area(&mut app, loaded_area);
    let loaded_bed = catalog_bed_entity(app.world_mut());
    assert_catalog_bed_owned_by(app.world_mut(), loaded_bed, loaded_area);
    let position = app.world().actor_data::<Transform>().translation;
    assert!(
        position.xz().distance(arrival.xz()) < 0.15,
        "checkpoint reload must arrive beside the test bed: {position} vs {arrival}"
    );

    app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(&mut app, 200, |world| {
        let player = world.actor_data::<Player>();
        let position = world.actor_data::<Transform>().translation;
        player.area == AreaId::NivalisBasin
            && player.grounded
            && position.xz().distance(arrival.xz()) < 0.15
    });

    // A real absent-then-reentered Area takes the pickup-free build path.
    // Its bed is still recreated, owned by the new instance, and removed
    // by the old instance's linked membership.
    let bed = catalog_bed_entity(app.world_mut());
    capture_area_records(app.world_mut(), AreaId::NivalisBasin);
    remove_area(app.world_mut(), loaded_area);
    assert!(
        app.world().get_entity(bed).is_err(),
        "removing the Area must remove its catalog bed"
    );
    let rebuilt = build_area(
        app.world_mut(),
        AreaId::NivalisBasin,
        LiveRestoreMode::Reentry,
    )
    .expect("Nivalis Basin rebuilds from its live record");
    wait_for_area(&mut app, rebuilt);
    let rebuilt_bed = catalog_bed_entity(app.world_mut());
    assert_ne!(rebuilt_bed, bed);
    assert_catalog_bed_owned_by(app.world_mut(), rebuilt_bed, rebuilt);
}

#[test]
fn relay_builds_independently_and_owns_detached_children_and_loose_pickups() {
    let mut app = campaign();
    prepare_area(&mut app, AreaId::OldRelay);
    let world = app.world_mut();
    let player = world
        .query_filtered::<Entity, With<Player>>()
        .single(world)
        .expect("player");
    let surface = instance(world, AreaId::NivalisBasin);
    // Leave an unrelated scene permanently pending to exercise the local wait.
    let pending = world
        .spawn((PendingScene, SessionEntity, AreaMember(surface)))
        .id();
    let canceled = build_area(world, AreaId::OldRelay, LiveRestoreMode::Reentry)
        .expect("Relay can build with warm assets");
    remove_area(world, canceled);
    let relay = build_area(world, AreaId::OldRelay, LiveRestoreMode::Reentry)
        .expect("Relay can build after cancellation");
    assert_ne!(relay, canceled);
    wait_for_area(&mut app, relay);

    let world = app.world_mut();
    assert_eq!(
        build_area(world, AreaId::OldRelay, LiveRestoreMode::Reentry),
        Some(relay)
    );
    let (child, light, collider, actor) = relay_members(world, relay);
    world.entity_mut(child).remove::<ChildOf>();
    let loose = spawn_loose_stack(world);
    assert_eq!(world.get::<AreaMember>(loose), Some(&AreaMember(relay)));
    let transient = world
        .spawn((Name::new("Temporary Area effect"), SessionEntity))
        .id();
    own_in_area(&mut world.commands(), transient, AreaId::OldRelay);
    world.flush();
    // A member that leaves before teardown must leave the reverse
    // collection too, so teardown neither resurrects nor errors on it.
    assert!(world.despawn(transient));
    let members = world
        .get::<AreaMembers>(relay)
        .expect("the instance tracks its members");
    assert!(members.iter().any(|member| member == loose));
    assert!(!members.iter().any(|member| member == transient));
    capture_area_records(world, AreaId::OldRelay);
    remove_area(world, relay);
    for removed in [relay, child, light, collider, actor, loose, transient] {
        assert!(world.get_entity(removed).is_err());
    }
    assert!(world.get::<Player>(player).is_some());
    assert!(world.get::<PendingScene>(pending).is_some());
    assert!(world.get::<AreaInstance>(surface).is_some());

    let rebuilt =
        build_area(world, AreaId::OldRelay, LiveRestoreMode::Reentry).expect("Relay can rebuild");
    wait_for_area(&mut app, rebuilt);
    let world = app.world_mut();
    let mut pickups = world.query_filtered::<
        (&Pickup, &PickupArea, &AreaMember),
        Without<crate::content::PlacedPickup>,
    >();
    assert_eq!(
        pickups
            .iter(world)
            .filter(|(stack, area, owner)| {
                stack.item == ItemKind::Battery && area.0 == AreaId::OldRelay && owner.0 == rebuilt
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
    let origin = super::area_origin(world, AreaId::OldRelay);
    let pickup = spawn_pickup_with_scene(
        &mut world.commands(),
        scene,
        "Test loose stack".to_owned(),
        stack,
        AreaId::OldRelay,
        origin,
    );
    world.flush();
    pickup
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
    let surface = instance(world, AreaId::NivalisBasin);
    let placement = world
        .resource::<Placements>()
        .pickups()
        .find(|placement| placement.area == AreaId::NivalisBasin)
        .expect("Nivalis Basin placement")
        .id;
    world.resource_mut::<CollectedPickups>().0.insert(placement);
    let mut journal = world.resource_mut::<QuestJournal>();
    journal
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    journal.record(QuestAction::RecoveredCore);
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
    assert!(journal.beacon_powered());
    capture_area_records(world, AreaId::NivalisBasin);
    remove_area(world, surface);
    let rebuilt = build_area(world, AreaId::NivalisBasin, LiveRestoreMode::Reentry)
        .expect("Nivalis Basin can rebuild");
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
    capture_area_records(world, AreaId::OldRelay);
    let pickup = world
        .query_filtered::<(Entity, &PickupArea), Without<crate::content::PlacedPickup>>()
        .iter(world)
        .find_map(|(entity, area)| (area.0 == AreaId::OldRelay).then_some(entity))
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
            .pickups()
            .iter()
            .any(|pickup| pickup.area == AreaId::OldRelay)
    );
    load_session(&mut app);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
    let world = app.world_mut();
    let relay = instance(world, AreaId::OldRelay);
    let mut pickups =
        world.query_filtered::<(&Pickup, &AreaMember), Without<crate::content::PlacedPickup>>();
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
    let source = instance(world, AreaId::NivalisBasin);
    let hatch = portal_entity(world, AreaId::NivalisBasin, "hatch");
    assert!(
        world
            .resource::<GameAssets>()
            .area_scenes(AreaId::OldRelay)
            .is_none()
    );
    break_destination(world, AreaId::OldRelay);
    world.trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    let world = app.world_mut();
    assert_eq!(instance(world, AreaId::NivalisBasin), source);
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
    assert!(
        world
            .resource::<GameAssets>()
            .area_scenes(AreaId::OldRelay)
            .is_none()
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    let shot = outgoing_shot(app.world_mut());
    let (caster, caster_shot) = outgoing_caster_shot(&mut app);
    app.world_mut().trigger(UseDungeonTarget(hatch));
    app.world_mut().trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, AreaId::OldRelay);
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
    use_portal(&mut app, AreaId::OldRelay, "exit");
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
    assert_resident(app.world_mut(), AreaId::OldRelay);
    assert!(
        app.world()
            .get::<crate::statuses::ActorStatuses>(player)
            .expect("player statuses")
            .is_empty(),
        "lethal departure frame clears statuses before GameOver"
    );
}

fn encounter_entity(world: &mut World, id: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == id).then_some(entity))
        .expect("the encounter is resident")
}

/// A checkpoint seed applies to the first visit only: once the Area is
/// captured, its wounds follow the live rules through a failed transfer.
#[test]
fn a_wound_taken_after_a_checkpoint_first_visit_survives_a_failed_transfer_back() {
    let mut app = playing_campaign();
    power_relay(app.world_mut());
    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
    use_portal(&mut app, AreaId::OldRelay, "exit");
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    let bed = tent_bed(app.world_mut());
    app.world_mut().write_message(SaveAtBed::new(bed));
    app.update();
    load_session(&mut app);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);

    let roach_id = EncounterId::Added(crate::content::ContentId::new("relay_roach"));
    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
    let world = app.world_mut();
    let roach = encounter_entity(world, roach_id);
    let mut health = world
        .get_mut::<crate::combat::Health>(roach)
        .expect("roach health");
    assert_eq!(health.current(), health.maximum(), "seeded at full pools");
    let wounded = health.maximum() - 1.0;
    health.set_current(wounded);
    use_portal(&mut app, AreaId::OldRelay, "exit");
    wait_for_transfer(&mut app, AreaId::NivalisBasin);

    let departed = instance(app.world_mut(), AreaId::NivalisBasin);
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: AreaId::OldRelay,
            probe: Vec3::new(999.0, 999.0, 999.0),
            yaw: None,
            notice: crate::dialogue::NoticeId::OldRelayHatchObstructed,
            effect: None,
        });
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert_ne!(
        instance(app.world_mut(), AreaId::NivalisBasin),
        departed,
        "the failure came after teardown"
    );

    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
    let world = app.world_mut();
    let roach = encounter_entity(world, roach_id);
    assert_eq!(
        world
            .get::<crate::combat::Health>(roach)
            .expect("roach health")
            .current(),
        wounded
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
        .expect("Nemi exists in Nivalis Basin")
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
fn fall_outside_map_on_a_new_run_returns_to_the_start() {
    let mut app = playing_campaign();
    let start = crate::world::WorldLayout::Campaign.initial_spawn(&crate::content::test_areas());
    app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(&mut app, 200, |world| {
        world.actor_data::<Player>().area == AreaId::NivalisBasin
            && world.actor_data::<Player>().grounded
            && !world.resource::<crate::world::transfer::Transfer>().busy()
            && world
                .actor_data::<Transform>()
                .translation
                .xz()
                .distance(start.xz())
                < 0.15
    });
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
}

#[test]
fn transfer_rollback_preserves_statuses_and_success_discards_them() {
    let mut app = playing_campaign();
    // A checkpoint on disk for every transfer outcome below to leave alone.
    crate::headless_harness::sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    let save = only_save_file(app.world());
    let saved_bytes = std::fs::read(&save).expect("tent save");
    let world = app.world_mut();
    power_relay(world);
    let source = instance(world, AreaId::NivalisBasin);
    let player = world.player_entity();
    let old_nemi = nemi_entity(world);
    let hatch = portal_entity(world, AreaId::NivalisBasin, "hatch");
    let seeded = seed_transfer_statuses(world, player, old_nemi);

    // Phase 1: failed preparation before teardown.
    break_destination(world, AreaId::OldRelay);
    world.trigger(UseDungeonTarget(hatch));
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert_eq!(instance(app.world_mut(), AreaId::NivalisBasin), source);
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
            area: AreaId::OldRelay,
            probe: Vec3::new(999.0, 999.0, 999.0),
            yaw: None,
            notice: crate::dialogue::NoticeId::OldRelayHatchObstructed,
            effect: None,
        });
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    let rebuilt_surface = instance(app.world_mut(), AreaId::NivalisBasin);
    let rebuilt_nemi = nemi_entity(app.world_mut());
    assert_ne!(rebuilt_surface, source);
    assert_ne!(rebuilt_nemi, old_nemi);
    assert_restored_statuses(app.world(), player, rebuilt_nemi, &seeded, "failed landing");
    assert_meal_pools_checkpoint(app.world(), player, &seeded);

    // Phase 3: successful transfer and return discard all temporary status state.
    use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(&mut app, AreaId::OldRelay);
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

    use_portal(&mut app, AreaId::OldRelay, "exit");
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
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
    assert_eq!(only_save_file(app.world()), save);
    assert_eq!(std::fs::read(&save).expect("tent save"), saved_bytes);
}

fn only_save_file(world: &World) -> std::path::PathBuf {
    let directory = world
        .resource::<crate::save::SaveSlot>()
        .directory()
        .expect("test save directory");
    let mut saves = std::fs::read_dir(directory)
        .expect("save directory")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "save"));
    let save = saves.next().expect("one save");
    assert!(saves.next().is_none(), "a transfer writes no save");
    save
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

/// A Nivalis Basin caster's bolt, released through the shared cast cycle.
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
                AreaId::NivalisBasin,
            ),
            SessionEntity,
            Transform::from_xyz(0.0, 30.0, 0.0),
        ))
        .id();
    own_in_area(&mut world.commands(), caster, AreaId::NivalisBasin);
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

fn interior_fixture_snapshot(world: &mut World, instance: Entity) -> Vec<(String, Vec3)> {
    let mut query = world.query::<(
        &AreaMember,
        &Transform,
        Option<&Name>,
        Option<&DungeonTarget>,
        Option<&PortalMouth>,
        Has<crate::dungeon::ArchiveGate>,
        Has<PointLight>,
        Has<crate::world::AreaTerrain>,
        Has<ChildOf>,
    )>();
    let mut rows = Vec::new();
    for (owner, transform, name, target, mouth, is_gate, is_light, is_terrain, is_child) in
        query.iter(world)
    {
        if owner.0 != instance || is_child {
            continue;
        }
        let name = name
            .map(|name| name.as_str().to_owned())
            .unwrap_or_default();
        let label = if is_gate {
            "archive-gate".to_owned()
        } else if let Some(target) = target {
            format!("dungeon-target:{target:?}")
        } else if let Some(mouth) = mouth {
            format!("portal-mouth:{}", mouth.key.as_str())
        } else if is_light {
            "point-light".to_owned()
        } else if is_terrain {
            "terrain-collision".to_owned()
        } else if name.ends_with("visuals") {
            name
        } else {
            continue;
        };
        rows.push((label, transform.translation));
    }
    rows.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.x.total_cmp(&b.1.x))
            .then_with(|| a.1.y.total_cmp(&b.1.y))
            .then_with(|| a.1.z.total_cmp(&b.1.z))
    });
    rows
}

/// One catalog site snapshot from a fresh campaign: its stable placement
/// identity, live label and owning Area with its world position and the
/// Area origin it resolved against.
struct ShiftedSite {
    position: Vec3,
    origin: Vec3,
    name: String,
    owner_area: AreaId,
}

/// The Relay sites a shifted origin must carry with it, plus the named
/// region holding the encounter home and the unchanged neighbor bed.
struct RelaySiteSnapshot {
    encounter: ShiftedSite,
    pickup: ShiftedSite,
    neighbor_bed_position: Vec3,
    region: (ContentId, String),
}

const SHIFTED_SITE_TOLERANCE_M: f32 = 0.15;

fn site_owner_area(world: &World, entity: Entity) -> AreaId {
    let owner = world
        .get::<AreaMember>(entity)
        .expect("the site is owned by a live Area build");
    world
        .get::<AreaInstance>(owner.0)
        .expect("the owning instance is an Area")
        .area
}

fn relay_campaign(delta: Option<Vec3>) -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    if let Some(delta) = delta {
        crate::content::shift_area_origin(
            &mut app.world_mut().resource_mut::<crate::content::Areas>(),
            AreaId::OldRelay,
            delta,
        );
    }
    load_session(&mut app);
    app
}

fn enter_relay(app: &mut App) {
    power_relay(app.world_mut());
    use_portal(app, AreaId::NivalisBasin, "hatch");
    wait_for_transfer(app, AreaId::OldRelay);
}

fn neighbor_bed_position(app: &mut App) -> Vec3 {
    let world = app.world_mut();
    let bed = tent_bed(world);
    world
        .get::<Transform>(bed)
        .expect("neighbor bed pose")
        .translation
}

fn relay_site_snapshot(
    app: &mut App,
    encounter_id: ContentId,
    pickup_id: ContentId,
    neighbor_bed_position: Vec3,
) -> RelaySiteSnapshot {
    use bevy::ecs::system::RunSystemOnce;

    let world = app.world_mut();
    let origin = area_origin(world, AreaId::OldRelay);
    let encounter_entity = encounter_entity(world, EncounterId::Added(encounter_id));
    let encounter = ShiftedSite {
        position: world
            .get::<Transform>(encounter_entity)
            .expect("encounter pose")
            .translation,
        origin,
        name: world
            .get::<Name>(encounter_entity)
            .expect("encounter label")
            .as_str()
            .to_owned(),
        owner_area: site_owner_area(world, encounter_entity),
    };
    let (placement, pickup) = {
        let mut query = world.query::<(&PlacedPickup, &Transform, &AreaMember, Option<&Name>)>();
        let (placement, position, name, owner) = query
            .iter(world)
            .find_map(|(placed, transform, owner, name)| {
                (placed.id == pickup_id).then_some((
                    *placed,
                    transform.translation,
                    name.expect("placed pickup label").as_str().to_owned(),
                    owner.0,
                ))
            })
            .unwrap_or_else(|| panic!("{pickup_id} must spawn in the Relay"));
        let owner_area = world
            .get::<AreaInstance>(owner)
            .expect("the owning instance is an Area")
            .area;
        (
            placement,
            ShiftedSite {
                position,
                origin,
                name,
                owner_area,
            },
        )
    };
    world
        .run_system_once(
            move |spatial: SpatialQuery, locations: Res<Locations>, areas: Res<Areas>| {
                assert_pickup_grounded(&spatial, &locations, &areas, placement, pickup.position);
            },
        )
        .expect("the pickup grounding probe must run");

    let areas = world.resource::<Areas>().clone();
    let locations = world.resource::<Locations>().clone();
    let placements = world.resource::<Placements>().clone();
    let authored_home = Vec3::from_array(
        placements
            .encounters()
            .find(|entry| entry.id == encounter_id)
            .expect("the encounter resolves in the placements catalog")
            .position_world(&areas)
            .expect("the encounter home resolves against the Areas")
            .to_owned(),
    );
    assert!(
        (encounter.position - authored_home).length() < SHIFTED_SITE_TOLERANCE_M,
        "fresh rooted encounter spawns at its authored home {authored_home}, got {}",
        encounter.position
    );
    let region = locations
        .region_at(&areas, AreaId::OldRelay, encounter.position.to_array())
        .map(|region| (region.id, region.label.clone()))
        .expect("the encounter home stands in a named Relay region");

    RelaySiteSnapshot {
        encounter,
        pickup,
        neighbor_bed_position,
        region,
    }
}

fn assert_relay_sites_moved(before: &RelaySiteSnapshot, after: &RelaySiteSnapshot, delta: Vec3) {
    for (label, before_site, after_site) in [
        ("encounter", &before.encounter, &after.encounter),
        ("placed pickup", &before.pickup, &after.pickup),
    ] {
        assert_eq!(
            before_site.name, after_site.name,
            "{label} label follows its stable placement"
        );
        assert_eq!(before_site.owner_area, AreaId::OldRelay, "{label} owner");
        assert_eq!(after_site.owner_area, AreaId::OldRelay, "{label} owner");
        let moved = after_site.position - before_site.position;
        assert!(
            (moved - delta).length() < SHIFTED_SITE_TOLERANCE_M,
            "{label} moved by {moved:?}, expected the Area shift {delta:?}"
        );
        let local_before = before_site.position - before_site.origin;
        let local_after = after_site.position - after_site.origin;
        assert!(
            (local_after - local_before).length() < SHIFTED_SITE_TOLERANCE_M,
            "{label} local offset changed across the shift: {local_before:?} vs {local_after:?}"
        );
    }
    assert_eq!(
        before.region, after.region,
        "the world region query follows the shifted site"
    );
    assert!(
        (after.neighbor_bed_position - before.neighbor_bed_position).length() < 0.01,
        "the neighboring Nivalis bed stays in its own frame: {} vs {}",
        before.neighbor_bed_position,
        after.neighbor_bed_position
    );
}

/// Fresh unshifted and fresh shifted campaigns agree on the Relay's rooted
/// encounter, grounded pickup, discovery and region once the shifted
/// catalog is in place before loading, and a checkpoint created in the
/// shifted campaign reloads to the same shifted sites.
fn assert_shifted_relay_sites_follow_origin() {
    let delta = Vec3::new(120.0, 35.0, -240.0);

    let mut baseline_app = relay_campaign(None);
    let encounter_id = {
        let placements = baseline_app.world().resource::<Placements>().clone();
        let enemies = baseline_app
            .world()
            .resource::<crate::content::Enemies>()
            .clone();
        // The archive hushcap is rooted (kinematic), so its fresh spawn
        // stays at its authored home instead of wandering off it.
        let entry = placements
            .encounters()
            .find(|entry| {
                entry.area == AreaId::OldRelay && entry.id.as_str() == "relay_archive_hushcap"
            })
            .expect("the Relay catalogs an archive hushcap encounter");
        assert_eq!(
            enemies
                .get(entry.enemy)
                .expect("the encounter enemy resolves")
                .archetype(),
            crate::content::EnemyArchetype::Hushcap,
            "the chosen encounter is the rooted hushcap"
        );
        entry.id
    };
    let pickup_id = {
        let placements = baseline_app.world().resource::<Placements>().clone();
        let healing: Vec<_> = placements
            .pickups()
            .filter(|entry| {
                entry.area == AreaId::OldRelay && entry.stack.item == ItemKind::HealingPotion
            })
            .collect();
        assert_eq!(
            healing.len(),
            1,
            "the Relay catalogs one healing consumable pickup to sample"
        );
        healing[0].id
    };
    let discovery = baseline_app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.area == AreaId::OldRelay)
        .expect("the Relay catalogs a discovery location")
        .clone();
    let neighbor_before = neighbor_bed_position(&mut baseline_app);
    assert!(
        !baseline_app
            .world()
            .resource::<QuestJournal>()
            .is_location_discovered(discovery.id),
        "the Relay location starts undiscovered"
    );
    enter_relay(&mut baseline_app);
    step_until(&mut baseline_app, 200, |world| {
        world
            .resource::<QuestJournal>()
            .is_location_discovered(discovery.id)
    });
    let before = relay_site_snapshot(&mut baseline_app, encounter_id, pickup_id, neighbor_before);

    let mut shifted_app = relay_campaign(Some(delta));
    let neighbor_after = neighbor_bed_position(&mut shifted_app);
    assert!(
        !shifted_app
            .world()
            .resource::<QuestJournal>()
            .is_location_discovered(discovery.id),
        "the shifted campaign starts with the Relay location undiscovered"
    );
    enter_relay(&mut shifted_app);
    step_until(&mut shifted_app, 200, |world| {
        world
            .resource::<QuestJournal>()
            .is_location_discovered(discovery.id)
    });
    let after = relay_site_snapshot(&mut shifted_app, encounter_id, pickup_id, neighbor_after);
    assert_relay_sites_moved(&before, &after, delta);
    {
        let world = shifted_app.world();
        let areas = world.resource::<Areas>().clone();
        let locations = world.resource::<Locations>().clone();
        assert!(
            locations
                .region_at(
                    &areas,
                    AreaId::OldRelay,
                    before.encounter.position.to_array()
                )
                .is_none_or(|region| region.id != before.region.0),
            "the unshifted home no longer resolves to the shifted region"
        );
        let shifted_center = Vec3::from_array(
            discovery
                .position_world(&areas)
                .expect("the discovery center resolves against the shifted Areas"),
        );
        assert!(
            (shifted_center
                - (Vec3::from_array(discovery.position_local,)
                    + area_origin(world, AreaId::OldRelay)))
            .length()
                < 0.01,
            "the discovery center follows the shifted origin"
        );
    }

    assert_shifted_relay_checkpoint_reloads(
        &mut shifted_app,
        &before,
        delta,
        encounter_id,
        pickup_id,
        discovery.id,
    );
}

/// A checkpoint made under the shifted catalog (never a rebased old
/// save) reloads beside the unchanged tent bed and re-enters the Relay
/// at the same shifted sites.
fn assert_shifted_relay_checkpoint_reloads(
    app: &mut App,
    before: &RelaySiteSnapshot,
    delta: Vec3,
    encounter_id: ContentId,
    pickup_id: ContentId,
    discovery_id: ContentId,
) {
    use_portal(app, AreaId::OldRelay, "exit");
    wait_for_transfer(app, AreaId::NivalisBasin);
    let (tent_arrival, tent_name) = {
        let tent = app
            .world()
            .resource::<Areas>()
            .bed(crate::content::STARTING_TENT_BED)
            .expect("the starting tent bed resolves");
        (tent.arrival, tent.name.to_owned())
    };
    crate::headless_harness::sleep_through_menu(
        app,
        Vec3::from_array(tent_arrival),
        &tent_name,
        SleepMenuChoice::SleepAndSave,
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("Sleep and Save writes a checkpoint in the shifted campaign")
            .checkpoint_bed(),
        crate::content::STARTING_TENT_BED
    );
    load_session(app);
    assert!(
        app.world().resource::<QuestJournal>().beacon_powered(),
        "the shifted checkpoint retains the powered hatch"
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_location_discovered(discovery_id),
        "the shifted checkpoint retains the Relay discovery"
    );
    let neighbor_reloaded = neighbor_bed_position(app);
    enter_relay(app);
    let reloaded = relay_site_snapshot(app, encounter_id, pickup_id, neighbor_reloaded);
    assert_relay_sites_moved(before, &reloaded, delta);
}

#[test]
fn shifted_interior_origins_move_fixtures_and_landing_probes_once() {
    for (area, delta) in [
        (AreaId::OldRelay, Vec3::new(120.0, 35.0, -240.0)),
        (AreaId::WormNest, Vec3::new(240.0, 45.0, -210.0)),
        (AreaId::InnCellar, Vec3::new(175.0, -45.0, 320.0)),
    ] {
        let mut app = campaign();
        prepare_area(&mut app, area);
        let first =
            build_area(app.world_mut(), area, LiveRestoreMode::Reentry).expect("interior builds");
        wait_for_area(&mut app, first);
        let before = interior_fixture_snapshot(app.world_mut(), first);
        assert!(
            !before.is_empty(),
            "{area:?} must spawn interior fixtures to snapshot"
        );
        let before_probe = (area == AreaId::WormNest).then(|| {
            crate::worm_nest::interior_landing_probe(
                app.world().resource::<crate::content::Areas>(),
            )
        });
        remove_area(app.world_mut(), first);

        crate::content::shift_area_origin(
            &mut app.world_mut().resource_mut::<crate::content::Areas>(),
            area,
            delta,
        );
        let second =
            build_area(app.world_mut(), area, LiveRestoreMode::Reentry).expect("interior rebuilds");
        wait_for_area(&mut app, second);
        let after = interior_fixture_snapshot(app.world_mut(), second);

        assert_eq!(
            before.len(),
            after.len(),
            "{area:?} fixture count changed after shifting its origin: {before:?} vs {after:?}"
        );
        for ((before_label, before_pos), (after_label, after_pos)) in
            before.iter().zip(after.iter())
        {
            assert_eq!(before_label, after_label, "{area:?} fixture order changed");
            let moved = *after_pos - *before_pos;
            assert!(
                (moved - delta).length() < 0.01,
                "{area:?} fixture {before_label} moved by {moved:?}, expected exactly {delta:?} \
                 (before {before_pos:?}, after {after_pos:?})"
            );
        }
        if let Some(before_probe) = before_probe {
            let after_probe = crate::worm_nest::interior_landing_probe(
                app.world().resource::<crate::content::Areas>(),
            );
            assert!(
                ((after_probe - before_probe) - delta).length() < 0.01,
                "Worm Nest landing probe moved by {:?}, expected exactly {delta:?}",
                after_probe - before_probe
            );
        }
    }

    assert_shifted_relay_sites_follow_origin();
}

#[test]
fn area_stations_craft_walk_away_and_round_trip_without_ghost_colliders() {
    use crate::{
        content::{Items, RecipeStation, Recipes},
        crafting::{BRAISED_WORM_RECIPE, KnownRecipes, METHANE_POUCH_RECIPE},
        inventory::Inventory,
        player::PlayerWorldExt,
        save::STARTING_TENT_BED,
    };
    use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
    use bevy::ecs::system::RunSystemOnce;

    let mut app = playing_campaign();
    let recipes = app.world().resource::<Recipes>().clone();
    let items = app.world().resource::<Items>().clone();
    let tent_pos = Vec3::from_array(
        app.world()
            .resource::<crate::content::Areas>()
            .bed(STARTING_TENT_BED)
            .expect("starting tent bed")
            .arrival,
    );
    let expected_station_count = app
        .world()
        .resource::<crate::content::Areas>()
        .expect(AreaId::NivalisBasin)
        .stations
        .len();
    let pairs = [
        (
            RecipeStation::CraftingStation,
            METHANE_POUCH_RECIPE,
            BRAISED_WORM_RECIPE,
            Vec3::new(0.0, 0.0, 1.15),
        ),
        (
            RecipeStation::CookingPot,
            BRAISED_WORM_RECIPE,
            METHANE_POUCH_RECIPE,
            Vec3::new(0.0, 0.0, -1.0),
        ),
    ];

    {
        let world = app.world_mut();
        for (_, allowed, _, _) in pairs {
            let recipe = recipes.get(allowed).expect("shipped recipe");
            world.actor_data_mut::<KnownRecipes>().learn(recipe.id);
            for ingredient in &recipe.ingredients {
                assert!(world.actor_data_mut::<Inventory>().add(
                    ingredient.item,
                    ingredient.quantity * 2,
                    &items,
                ));
            }
        }
    }

    let (initial_positions, initial_parts) = exercise_camp_stations(
        &mut app,
        &recipes,
        tent_pos,
        expected_station_count,
        &pairs,
        "initial",
    );

    // Unload Nivalis Basin and confirm neither stations nor ghost colliders remain.
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Paused);
    app.update();
    let surface = instance(app.world_mut(), AreaId::NivalisBasin);
    capture_area_records(app.world_mut(), AreaId::NivalisBasin);
    remove_area(app.world_mut(), surface);
    app.update();
    assert_eq!(
        app.world_mut()
            .query::<&RecipeStation>()
            .iter(app.world())
            .count(),
        0,
        "unloading removes every station entity"
    );
    let player = app
        .world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .expect("player");
    for pos in initial_positions {
        let hits = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                spatial
                    .point_intersections(pos, &SpatialQueryFilter::from_excluded_entities([player]))
            })
            .expect("spatial query runs");
        assert!(
            hits.is_empty(),
            "unloaded station left ghost collider(s) {hits:?} at {pos}"
        );
    }

    // Restore Nivalis Basin and repeat the full crafting pass.
    let restored = build_area(
        app.world_mut(),
        AreaId::NivalisBasin,
        LiveRestoreMode::Reentry,
    )
    .expect("Nivalis Basin rebuilds");
    wait_for_area(&mut app, restored);
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.update();
    let (_, restored_parts) = exercise_camp_stations(
        &mut app,
        &recipes,
        tent_pos,
        expected_station_count,
        &pairs,
        "restored",
    );
    assert_eq!(
        restored_parts, initial_parts,
        "restored stations must not duplicate child parts"
    );
}

fn exercise_camp_stations(
    app: &mut App,
    recipes: &crate::content::Recipes,
    tent_pos: Vec3,
    expected_station_count: usize,
    pairs: &[(
        crate::content::RecipeStation,
        crate::content::ContentId,
        crate::content::ContentId,
        Vec3,
    )],
    pass: &str,
) -> (Vec<Vec3>, Vec<usize>) {
    use crate::{
        content::{Areas, ContentId, RecipeStation},
        crafting::{ActiveCraftingStation, CraftAmount, CraftRequest},
        headless_harness::place_player,
        interaction::{InteractionTarget, Nearby},
        inventory::Inventory,
        player::{PLAYER_GROUND_OFFSET, PlayerWorldExt},
        ui::crafting_ui::RecipeCounts,
    };

    let surface = instance(app.world_mut(), AreaId::NivalisBasin);
    let all_stations: Vec<(Entity, RecipeStation, Vec3, usize)> = app
        .world_mut()
        .query::<(Entity, &RecipeStation, &Transform, &AreaMember, &Children)>()
        .iter(app.world())
        .filter(|(_, _, _, member, _)| member.0 == surface)
        .map(|(entity, kind, transform, _, children)| {
            (entity, *kind, transform.translation, children.len())
        })
        .collect();
    assert_eq!(
        all_stations.len(),
        expected_station_count,
        "{pass}: expected {expected_station_count} live Nivalis stations"
    );
    let mut part_counts: Vec<usize> = all_stations.iter().map(|(_, _, _, count)| *count).collect();
    part_counts.sort_unstable();

    let mut exercised_positions = Vec::new();
    for &(kind, allowed_id, disallowed_id, approach_offset) in pairs {
        let ground = {
            let areas = app.world().resource::<Areas>();
            areas
                .expect(AreaId::NivalisBasin)
                .stations
                .iter()
                .filter(|site| site.kind == kind)
                .map(|site| {
                    Vec3::from_array(
                        areas
                            .local_to_world(AreaId::NivalisBasin, site.ground_local)
                            .expect("catalog station resolves"),
                    )
                })
                .min_by(|a, b| {
                    a.distance_squared(tent_pos)
                        .total_cmp(&b.distance_squared(tent_pos))
                })
                .unwrap_or_else(|| panic!("{pass}: missing catalog {kind:?}"))
        };
        let (station, _, station_pos, _) = all_stations
            .iter()
            .copied()
            .filter(|(_, station_kind, _, _)| *station_kind == kind)
            .min_by(|a, b| {
                a.2.distance_squared(tent_pos)
                    .total_cmp(&b.2.distance_squared(tent_pos))
            })
            .unwrap_or_else(|| panic!("{pass}: missing live {kind:?}"));
        exercised_positions.push(station_pos);

        let stand = Vec3::new(
            ground.x + approach_offset.x,
            ground.y + PLAYER_GROUND_OFFSET,
            ground.z + approach_offset.z,
        );
        place_player(app, stand);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((station, InteractionTarget::Craft(kind))),
            "{pass}: approaching {kind:?} at {stand} must offer crafting"
        );

        tap_key(app, KeyCode::KeyE, "e");
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Crafting,
            "{pass}: pressing E opens crafting at {kind:?}"
        );
        assert_eq!(
            app.world().resource::<ActiveCraftingStation>().0,
            Some(station),
            "{pass}: active crafting station matches {kind:?}"
        );

        let visible: Vec<ContentId> = app
            .world_mut()
            .query::<&RecipeCounts>()
            .iter(app.world())
            .map(|row| row.0)
            .collect();
        assert!(
            visible.contains(&allowed_id),
            "{pass}: {kind:?} lists allowed recipe {allowed_id}, saw {visible:?}"
        );
        assert!(
            !visible.contains(&disallowed_id),
            "{pass}: {kind:?} hides disallowed recipe {disallowed_id}, saw {visible:?}"
        );

        let disallowed = recipes.get(disallowed_id).expect("disallowed recipe");
        let disallowed_before = app
            .world()
            .actor_data::<Inventory>()
            .count(disallowed.output.item);
        app.world_mut().trigger(CraftRequest {
            recipe: disallowed_id,
            amount: CraftAmount::One,
        });
        app.update();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(disallowed.output.item),
            disallowed_before,
            "{pass}: {kind:?} rejects disallowed recipe {disallowed_id}"
        );

        let allowed = recipes.get(allowed_id).expect("allowed recipe");
        let allowed_before = app
            .world()
            .actor_data::<Inventory>()
            .count(allowed.output.item);
        app.world_mut().trigger(CraftRequest {
            recipe: allowed_id,
            amount: CraftAmount::One,
        });
        app.update();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(allowed.output.item),
            allowed_before + allowed.output.quantity,
            "{pass}: {kind:?} crafts allowed recipe {allowed_id}"
        );

        tap_key(app, KeyCode::Escape, "");
        step_until(app, 60, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
        assert_eq!(
            app.world().resource::<ActiveCraftingStation>().0,
            None,
            "{pass}: closing crafting clears active station"
        );

        place_player(app, tent_pos + Vec3::new(-4.0, 0.0, 6.0));
        assert!(
            !matches!(
                app.world().resource::<Nearby>().0,
                Some((entity, InteractionTarget::Craft(_))) if entity == station
            ),
            "{pass}: walking away ends interaction with {kind:?}"
        );
    }
    (exercised_positions, part_counts)
}
