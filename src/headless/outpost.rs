use super::{
    area_origin, area_point, playing_game, queue_key, shifted_playing_game, sprint_to_waypoint,
    step_until, tap_key,
};
use crate::guard::guard_home;
use crate::headless_harness::{deposit_to_storage, withdraw_from_storage};
use crate::{
    GameState,
    combat::Hit,
    content::Placements,
    guard::{GuardPost, OUTPOST_GROUP},
    hostility::Hostility,
    interaction::Target,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind},
    loading::PendingScene,
    player::{Player, PlayerWorldExt},
    quest::{QuestAction, QuestJournal},
    save::LiveRestoreMode,
    storage::{
        ChestId, ChestStorage, RACK_POSITION, RackDisplay, WeaponRack, WeaponRackStorage,
        rack_display_transform,
    },
    world::{AreaId, AreaInstance, Beacon, build_area, remove_area},
    worm::{GROUND_OFFSET, Worm},
};
use crate::{headless_harness::campaign_site, world::WorldSite};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use std::time::Duration;

#[test]
fn the_starting_tent_has_solid_walls_and_blocks_use_from_outside() {
    let mut app = playing_game();
    let world = app.world_mut();
    world
        .run_system_once(check_tent_collision)
        .expect("the starting tent collision must be loaded");

    place_player(&mut app, Vec3::new(9.43, 0.08, 1.0));
    let world = app.world_mut();
    let chest = world
        .query::<(&ChestId, &Transform)>()
        .iter(world)
        .find(|(id, _)| **id == ChestId::Gear)
        .expect("gear chest in the starting tent")
        .1
        .translation;
    assert!(
        (world.actor_data::<Transform>().translation + Vec3::Y * INTERACT_HEIGHT).distance(chest)
            < INTERACT_RANGE,
        "fixture must be in range of the chest across the wall"
    );
    assert!(!matches!(
        world.resource::<Nearby>().0,
        Some((_, InteractionTarget::Chest(_)))
    ));
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<State<GameState>>().get(),
        &GameState::Playing
    );
}

fn check_tent_collision(
    spatial: SpatialQuery,
    player: Single<(Entity, &Transform), With<Player>>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
) {
    let (entity, transform) = *player;
    let position = transform.translation;
    let filter = SpatialQueryFilter::from_excluded_entities([entity]);
    for (origin, direction, part) in [
        (position, Dir3::NEG_Y, "deck"),
        (position, Dir3::Y, "roof"),
        (position, Dir3::X, "rear wall"),
        (position, Dir3::Z, "sidewall"),
        (position - Vec3::Y * 0.55, Dir3::NEG_Z, "cot base"),
        (
            position - Vec3::X * 2.05 - Vec3::Y * 0.55,
            Dir3::Z,
            "supply crate",
        ),
    ] {
        let hit = spatial
            .cast_ray(origin, direction, 5.0, true, &filter)
            .unwrap_or_else(|| panic!("starting tent {part} should have collision"));
        let name = names
            .get(
                parents
                    .get(hit.entity)
                    .expect("tent collider mesh parent")
                    .parent(),
            )
            .expect("named tent node");
        assert!(
            name.as_str()
                .starts_with(&format!("Starting tent solid {part}")),
            "expected to hit tent {part}, got {name}"
        );
    }
}

#[test]
fn all_three_tent_chests_are_reachable_and_keep_their_contents() {
    let mut app = playing_game();
    for (chest, item, point) in [
        (
            ChestId::Gear,
            ItemKind::FieldHelmet,
            Vec3::new(9.7, 0.08, -2.4),
        ),
        (
            ChestId::Supply,
            ItemKind::Scrap,
            Vec3::new(8.3, 0.08, -2.55),
        ),
        (
            ChestId::Lamp,
            ItemKind::Battery,
            Vec3::new(8.0, 0.08, -3.55),
        ),
    ] {
        place_player(&mut app, point);
        assert!(matches!(
            app.world().resource::<Nearby>().0,
            Some((_, InteractionTarget::Chest(current))) if current == chest
        ));
        tap_key(&mut app, KeyCode::KeyE, "e");
        let world = app.world();
        assert_eq!(
            world.resource::<State<GameState>>().get(),
            &GameState::Storage
        );
        let stock = world.resource::<ChestStorage>().get(chest).count(item);
        let bag = world.actor_data::<Inventory>().count(item);
        assert!(stock > 0, "{chest:?} must start with {item:?}");
        withdraw_from_storage(&mut app, item);
        assert_eq!(app.world().actor_data::<Inventory>().count(item), bag + 1);
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(chest)
                .count(item),
            stock - 1
        );
        tap_key(&mut app, KeyCode::Escape, "");
        tap_key(&mut app, KeyCode::KeyE, "e");
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(chest)
                .count(item),
            stock - 1
        );
        deposit_to_storage(&mut app, item);
        assert_eq!(app.world().actor_data::<Inventory>().count(item), bag);
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(chest)
                .count(item),
            stock
        );
        tap_key(&mut app, KeyCode::Escape, "");
    }
}

#[test]
fn the_barracks_rack_opens_from_the_aisle_and_shows_only_deposited_weapons() {
    let mut app = playing_game();
    // Stand close enough on the aisle side for the rack to win over nearby pickups.
    let rack_point = area_point(app.world(), AreaId::NivalisBasin, RACK_POSITION);
    place_player(&mut app, rack_point + Vec3::new(0.0, 0.15, -0.8));
    let rack = app
        .world_mut()
        .query_filtered::<Entity, With<WeaponRack>>()
        .single(app.world())
        .expect("one Barracks rack");
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((rack, InteractionTarget::WeaponRack)),
        "the shipped rack must be reachable from the Barracks aisle"
    );
    let world = app.world_mut();
    let mut bag = world.actor_data_mut::<Inventory>();
    assert!(bag.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
    assert!(bag.add(ItemKind::Trident, 1, crate::content::test_items()));
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<State<GameState>>().get(),
        &GameState::Storage
    );

    for item in [ItemKind::FieldSpear, ItemKind::Trident] {
        deposit_to_storage(&mut app, item);
    }
    step_until(&mut app, 100, |world| {
        rack_displays(world, rack) == [(0, ItemKind::FieldSpear), (1, ItemKind::Trident)]
    });
    withdraw_from_storage(&mut app, ItemKind::FieldSpear);
    app.update();
    assert_eq!(
        rack_displays(app.world_mut(), rack),
        [(1, ItemKind::Trident)]
    );
    assert_eq!(
        app.world().resource::<WeaponRackStorage>().slots,
        [None, Some(ItemKind::Trident)]
    );

    rebuild_shifted_basin(&mut app);
}

#[derive(Resource, Default)]
struct BeaconSpawns(Vec<Vec3>);

/// Campaign fixtures follow the Basin's catalog origin when the Area is rebuilt.
fn rebuild_shifted_basin(app: &mut App) {
    let shift = Vec3::new(3.0, 0.0, -2.0);
    let world = app.world_mut();
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
    crate::content::shift_area_origin(&mut world.resource_mut(), AreaId::NivalisBasin, shift);
    let surface = world
        .query_filtered::<Entity, With<AreaInstance>>()
        .single(world)
        .expect("one resident Area");
    remove_area(world, surface);
    // Grounding later moves the beacon onto the scene's spindle, so observe the spawn point.
    world.init_resource::<BeaconSpawns>();
    world.add_observer(
        |event: On<Add<Beacon>>, poses: Query<&Transform>, mut spawns: ResMut<BeaconSpawns>| {
            let pose = poses.get(event.entity).expect("beacons spawn with a pose");
            spawns.0.push(pose.translation);
        },
    );
    let rebuilt = build_area(world, AreaId::NivalisBasin, LiveRestoreMode::Reentry)
        .expect("the Basin rebuilds");
    step_until(app, 5_000, |world| {
        world
            .get::<AreaInstance>(rebuilt)
            .is_some_and(AreaInstance::ready)
    });

    // One light and one lens.
    assert_eq!(
        app.world().resource::<BeaconSpawns>().0,
        [campaign_site(app.world(), WorldSite::Beacon); 2]
    );
    let world = app.world_mut();
    let (rack, position) = world
        .query_filtered::<(Entity, &Transform), With<WeaponRack>>()
        .single(world)
        .map(|(rack, pose)| (rack, pose.translation))
        .expect("one Barracks rack");
    assert!(position.abs_diff_eq(
        area_point(world, AreaId::NivalisBasin, RACK_POSITION),
        0.001
    ));
    step_until(app, 100, |world| {
        rack_displays(world, rack) == [(1, ItemKind::Trident)]
    });
    let world = app.world_mut();
    let (display, pose) = world
        .query::<(&RackDisplay, &Transform)>()
        .single(world)
        .expect("one racked weapon");
    assert_eq!(*pose, rack_display_transform(display.slot));

    let socket_site = campaign_site(world, WorldSite::BeaconSocket);
    let (socket, children) = world
        .query::<(&Target, &Transform, &Children)>()
        .iter(world)
        .find(|(target, ..)| **target == Target::BeaconSocket)
        .map(|(_, pose, children)| (pose.translation, children.to_vec()))
        .expect("beacon socket");
    // Grounding owns the height.
    assert!(socket.xz().abs_diff_eq(socket_site.xz(), 0.001));
    assert!(children.iter().any(|&child| {
        world
            .get::<Transform>(child)
            .is_some_and(|pose| pose.translation.xz() == Vec2::ZERO)
    }));
    assert!(
        world
            .query::<&Target>()
            .iter(world)
            .all(|target| *target != Target::Core),
        "a recovered core must not respawn"
    );
}

fn rack_displays(world: &mut World, rack: Entity) -> Vec<(usize, ItemKind)> {
    let mut displays: Vec<_> = world
        .query_filtered::<(&RackDisplay, &ChildOf, &WorldAssetRoot), Without<PendingScene>>()
        .iter(world)
        .map(|(display, parent, _)| {
            assert_eq!(parent.parent(), rack);
            (display.slot, display.item)
        })
        .collect();
    displays.sort_unstable();
    displays
}

pub(super) use crate::headless_harness::place_player;

pub(super) const GATE_FACE_Z: f32 = 26.65;

#[test]
fn sprinting_and_jumping_into_the_sealed_gate_stays_on_the_shelf() {
    use bevy::input::ButtonState::{Pressed, Released};

    const GATE_STOP_Z: f32 = GATE_FACE_Z - crate::player::PLUTONIAN_COLLIDER_RADIUS_M;
    let mut app = playing_game();
    place_player(&mut app, Vec3::new(-30.0, 0.2, 23.0));
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = std::f32::consts::PI;
    queue_key(&mut app, KeyCode::ShiftLeft, "", Pressed);
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    step_until(&mut app, 100, |world| {
        let position = world.actor_data::<Transform>().translation;
        assert!(
            position.z <= GATE_STOP_Z + 0.03,
            "sprinting crossed the gate"
        );
        world.actor_data::<Player>().grounded && position.z >= GATE_STOP_Z - 0.025
    });
    let takeoff_y = app.world().actor_data::<Transform>().translation.y;
    queue_key(&mut app, KeyCode::ShiftLeft, "", Released);
    queue_key(&mut app, KeyCode::Space, " ", Pressed);
    app.update();
    queue_key(&mut app, KeyCode::Space, " ", Released);
    let mut rose = false;
    for _ in 0..100 {
        app.update();
        let world = app.world();
        let position = world.actor_data::<Transform>().translation;
        assert!(position.z <= GATE_STOP_Z + 0.03, "jumping crossed the gate");
        rose |= position.y > takeoff_y + 0.4;
        if rose && world.actor_data::<Player>().grounded {
            assert!((position.y - takeoff_y).abs() < 0.08);
            assert!((position.z - GATE_STOP_Z).abs() < 0.06);
            return;
        }
    }
    panic!("the player did not jump and land against the gate");
}

#[test]
fn power_core_cavern_route_reaches_the_plinth_and_the_east_side_blocks() {
    use bevy::input::ButtonState::{Pressed, Released};

    let mut app = playing_game();
    // Probe the talus apron and the wall behind it in isolation, the same
    // way the waystone pillars are probed: a held sprint would slide around
    // the curved apron face and never settle against it.
    app.world_mut()
        .run_system_once(check_cavern_east_side)
        .expect("the shipped cavern east side must be ready to probe");

    // Sprint from Nivalis's northern shelf across the curving northeast mountain
    // trail, through the summit cavern entrance (west of the cavern worm's
    // perch), to the plinth front, and collect the beacon core.
    place_player(&mut app, Vec3::new(0.0, 1.0, -47.0));
    queue_key(&mut app, KeyCode::ShiftLeft, "", Pressed);
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    for waypoint in [
        Vec2::new(8.0, -58.0),
        Vec2::new(22.0, -65.0),
        Vec2::new(36.0, -70.0),
        Vec2::new(48.0, -72.0),
        Vec2::new(66.0, -77.0),
        Vec2::new(88.0, -88.0),
        Vec2::new(110.0, -104.0),
        Vec2::new(124.0, -128.0),
        Vec2::new(122.0, -152.0),
        Vec2::new(118.0, -172.0),
        Vec2::new(132.0, -190.0),
        Vec2::new(146.0, -203.0),
        Vec2::new(144.5, -211.0),
        Vec2::new(144.5, -219.0),
        Vec2::new(145.5, -225.0),
        Vec2::new(146.0, -227.2),
    ] {
        sprint_to_waypoint(&mut app, waypoint, 0.55, 0.0);
    }
    queue_key(&mut app, KeyCode::ShiftLeft, "", Released);
    queue_key(&mut app, KeyCode::KeyW, "w", Released);
    app.update();
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::RecoveredCore),
        "the core must be collectible from the plinth front"
    );
}

/// Probe the cavern's east apron and wall as isolated collider sets.
///
/// Each probe starts the player capsule west of the obstacle and slides it
/// east for a full second; the stop bands document the authored faces at
/// the probe lines (apron face near x=151.0 at its centre z=-223.2, east wall
/// inner face near x=152.7 at z=-222, capsule radius off each), wide enough
/// for the slanted faces and capsule shape without pinning them exactly.
/// The apron band extends past first contact because the capsule slides up
/// the sloped face during the sweep; with the apron missing it would travel
/// the full attempted distance instead. Isolating one set at a time keeps
/// the apron from masking a missing wall and vice versa, the same trick
/// the waystone probe uses.
fn check_cavern_east_side(
    nodes: Query<(&Name, &GlobalTransform)>,
    parents: Query<&ChildOf>,
    colliders: Query<Entity, With<Collider>>,
    capsule: Single<&Collider, With<Player>>,
    mover: MoveAndSlide,
) {
    const CAVERN_OFFSET_X_M: f32 = 146.0;
    const CAVERN_OFFSET_Z_M: f32 = -107.0;
    const CAVERN_PROBE_Y_M: f32 = 17.5;
    const APRON_STOP_MIN_X_M: f32 = CAVERN_OFFSET_X_M + 4.3;
    const APRON_STOP_MAX_X_M: f32 = CAVERN_OFFSET_X_M + 5.3;
    const WALL_STOP_MIN_X_M: f32 = CAVERN_OFFSET_X_M + 6.0;
    const WALL_STOP_MAX_X_M: f32 = CAVERN_OFFSET_X_M + 6.7;
    for (prefix, start_z, min_x, max_x) in [
        (
            "Cavern apron",
            -116.2 + CAVERN_OFFSET_Z_M,
            APRON_STOP_MIN_X_M,
            APRON_STOP_MAX_X_M,
        ),
        (
            "Cavern wall east",
            -115.0 + CAVERN_OFFSET_Z_M,
            WALL_STOP_MIN_X_M,
            WALL_STOP_MAX_X_M,
        ),
    ] {
        let filter =
            SpatialQueryFilter::from_excluded_entities(colliders.iter().filter(|entity| {
                !std::iter::once(*entity)
                    .chain(parents.iter_ancestors(*entity))
                    .any(|ancestor| {
                        nodes
                            .get(ancestor)
                            .is_ok_and(|(node, _)| node.as_str().starts_with(prefix))
                    })
            }));
        let output = mover.move_and_slide(
            *capsule,
            Vec3::new(CAVERN_OFFSET_X_M + 3.4, CAVERN_PROBE_Y_M, start_z),
            Quat::IDENTITY,
            Vec3::X * 5.0,
            Duration::from_secs(1),
            &MoveAndSlideConfig::default(),
            &filter,
            |_| MoveAndSlideHitResponse::Accept,
        );
        assert!(
            (min_x..max_x).contains(&output.position.x),
            "{prefix}: capsule must stop at the cavern east side; final position {:?}",
            output.position
        );
    }
}

pub(super) fn provoke_guards_and_wait_for_defeat(app: &mut App) {
    let keeper = campaign_site(app.world(), WorldSite::Keeper);
    place_player(app, keeper + Vec3::new(0.0, 0.905, 1.65));
    let world = app.world_mut();
    let nemi = world
        .query_filtered::<Entity, With<crate::nemi::Nemi>>()
        .single(world)
        .expect("outpost has Nemi");
    let player = world.player_entity();
    world.write_message(Hit {
        source: player,
        target: nemi,
        damage: 1,
        contact: None,
    });
    app.update();
    assert!(
        app.world()
            .resource::<Hostility>()
            .is_hostile(OUTPOST_GROUP)
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::AttackedNemi)
    );
    step_until(app, 600, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    let world = app.world_mut();
    let guards: Vec<_> = world
        .query::<(&GuardPost, &Transform)>()
        .iter(world)
        .map(|(post, pose)| (*post, pose.translation))
        .collect();
    assert_eq!(
        guards.len(),
        <GuardPost as strum::VariantArray>::VARIANTS.len()
    );
    let placements = world.resource::<Placements>();
    assert!(
        guards.iter().all(|&(post, position)| {
            let home = guard_home(
                world.resource::<plutonian_game::content::Areas>(),
                placements.guard_post(post),
            );
            position.xz().distance(home.translation.xz()) > 1.0
        }),
        "both guards must leave their posts when Nemi is attacked"
    );
}

#[test]
fn guards_spawn_at_authored_posts_and_return_after_the_shared_alarm() {
    use crate::{
        content::{Items, Npcs, test_relocated_guard_post},
        dialogue::Speaker,
        equipment::{Equipment, EquipmentSlot},
    };

    let mut app = playing_game();
    app.insert_resource(test_relocated_guard_post());
    super::load_session(&mut app);
    let world = app.world_mut();
    let guards: Vec<_> = world
        .query::<(Entity, &GuardPost, &Transform, &Speaker, &Equipment)>()
        .iter(world)
        .map(|(entity, post, pose, speaker, equipment)| {
            let entry = world.resource::<Placements>().guard_post(*post);
            let home = guard_home(world.resource::<plutonian_game::content::Areas>(), entry);
            assert!(pose.translation.xz().distance(home.translation.xz()) < 0.05);
            assert!(pose.rotation.angle_between(home.rotation).abs() < 0.01);
            assert_eq!(speaker.profile, entry.npc());
            assert_eq!(
                speaker.point(pose),
                pose.translation + Vec3::Y * entry.interaction_height_m
            );
            let (_, _, authored_gear) = plutonian_game::content::npc_loadout(
                world.resource::<Npcs>(),
                entry.npc(),
                world.resource::<Items>(),
            );
            assert_eq!(
                equipment.get(EquipmentSlot::MainHand),
                authored_gear.get(EquipmentSlot::MainHand)
            );
            (entity, home)
        })
        .collect();
    assert_eq!(
        guards.len(),
        <GuardPost as strum::VariantArray>::VARIANTS.len()
    );

    let keeper = campaign_site(app.world(), WorldSite::Keeper);
    place_player(&mut app, keeper + Vec3::new(0.0, 0.905, 1.65));
    let world = app.world_mut();
    let player = world.player_entity();
    let nemi = world
        .query_filtered::<Entity, With<crate::nemi::Nemi>>()
        .single(world)
        .expect("outpost has Nemi");
    world.write_message(Hit {
        source: player,
        target: nemi,
        damage: 1,
        contact: None,
    });
    step_until(&mut app, 150, |world| {
        world.resource::<Hostility>().is_hostile(OUTPOST_GROUP)
            && guards.iter().all(|&(entity, home)| {
                let pose = world.get::<Transform>(entity).expect("pursuing guard");
                pose.translation.xz().distance(home.translation.xz()) > 1.0
            })
    });

    place_player(&mut app, Vec3::new(0.0, 0.9, 19.0));
    step_until(&mut app, 200, |world| {
        guards.iter().all(|&(entity, home)| {
            let pose = world.get::<Transform>(entity).expect("returning guard");
            pose.translation.xz().distance(home.translation.xz()) < 0.25
                && pose.rotation.angle_between(home.rotation).abs() < 0.01
        })
    });
}

/// The spawned guards and Nemi each declare outpost protection, whichever
/// path built them: a new session, an Area return or a session reload.
#[test]
fn hitting_any_outpost_actor_raises_the_alarm_after_every_way_of_spawning_them() {
    let mut app = playing_game();
    assert_each_outpost_actor_raises_the_alarm(&mut app);

    // Combat from those hits would block the hatch, so leave from a clean session.
    super::load_session(&mut app);
    super::power_relay(app.world_mut());
    super::use_portal(&mut app, crate::world::AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, crate::world::AreaId::OldRelay);
    super::use_portal(&mut app, crate::world::AreaId::OldRelay, "exit");
    super::wait_for_transfer(&mut app, crate::world::AreaId::NivalisBasin);
    assert_each_outpost_actor_raises_the_alarm(&mut app);

    super::load_session(&mut app);
    assert_each_outpost_actor_raises_the_alarm(&mut app);
}

fn assert_each_outpost_actor_raises_the_alarm(app: &mut App) {
    let world = app.world_mut();
    let player = world.player_entity();
    let mut actors: Vec<_> = world
        .query_filtered::<Entity, With<GuardPost>>()
        .iter(world)
        .collect();
    assert_eq!(actors.len(), 2);
    actors.push(
        world
            .query_filtered::<Entity, With<crate::nemi::Nemi>>()
            .single(world)
            .expect("outpost has Nemi"),
    );
    for target in actors {
        app.insert_resource(Hostility::default());
        app.world_mut().write_message(Hit {
            source: player,
            target,
            damage: 1,
            contact: None,
        });
        app.update();
        assert!(
            app.world()
                .resource::<Hostility>()
                .is_hostile(OUTPOST_GROUP)
        );
    }
    app.insert_resource(Hostility::default());
}

#[test]
fn shipped_worms_are_grounded_and_leave_the_surface_route_clear() {
    let mut app = playing_game();
    app.world_mut()
        .run_system_once_with(
            check_worm_sites,
            ["near_trail_worm", "far_trail_worm", "cavern_worm"],
        )
        .expect("shipped worm sites must be ready to probe");
    super::power_relay(app.world_mut());
    super::use_portal(&mut app, crate::world::AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, crate::world::AreaId::OldRelay);
    app.world_mut()
        .run_system_once_with(check_worm_sites, ["relay_junction_worm"])
        .expect("the Relay worm site must be ready to probe");
}

fn check_worm_sites<const N: usize>(
    In(sites): In<[&'static str; N]>,
    worms: Query<(Entity, &Transform, &Collider, &crate::save::EncounterId), With<Worm>>,
    spatial: SpatialQuery,
) {
    for key in sites {
        let (entity, pose, body, _) = worms
            .iter()
            .find(|(_, _, _, id)| id.key().as_str() == key)
            .unwrap_or_else(|| panic!("missing shipped worm {key}"));
        let origin = pose.translation + Vec3::Y;
        let support = spatial
            .cast_ray(
                origin,
                Dir3::NEG_Y,
                2.0,
                true,
                &SpatialQueryFilter::from_excluded_entities([entity]),
            )
            .unwrap_or_else(|| panic!("{key} must have support"));
        assert!(
            (support.distance - 1.0 - GROUND_OFFSET).abs() < 0.03,
            "{key} is not grounded"
        );
        if key == "relay_junction_worm" {
            continue;
        }
        assert!(
            spatial
                .shape_intersections(
                    body,
                    pose.translation,
                    pose.rotation,
                    &SpatialQueryFilter::from_excluded_entities([entity, support.entity]),
                )
                .is_empty(),
            "{key} overlaps an obstacle"
        );
        let lane_x = if key == "cavern_worm" { 146.0 } else { 0.0 };
        let lane = Vec3::new(lane_x, origin.y, pose.translation.z + 2.0);
        assert!(
            spatial
                .cast_ray(lane, Dir3::NEG_Z, 4.0, true, &SpatialQueryFilter::default())
                .is_none(),
            "{key} must leave the central route clear"
        );
        // Paired waystones follow the curving northeast shelf and mountain centerline
        // from Nivalis's north exit to the last pair at the High Cut (132, -190),
        // flanked by +/-4.0 m on the shelf and +/-3.5 m on the mountain climb.
        const CORRIDOR: [(Vec2, f32); 14] = [
            (Vec2::new(0.0, -17.0), 4.0),
            (Vec2::new(-1.0, -32.0), 4.0),
            (Vec2::new(-0.5, -47.0), 4.0),
            (Vec2::new(8.0, -58.0), 4.0),
            (Vec2::new(22.0, -65.0), 4.0),
            (Vec2::new(36.0, -70.0), 4.0),
            (Vec2::new(48.0, -72.0), 3.5),
            (Vec2::new(66.0, -77.0), 3.5),
            (Vec2::new(88.0, -88.0), 3.5),
            (Vec2::new(110.0, -104.0), 3.5),
            (Vec2::new(124.0, -128.0), 3.5),
            (Vec2::new(122.0, -152.0), 3.5),
            (Vec2::new(118.0, -172.0), 3.5),
            (Vec2::new(132.0, -190.0), 3.5),
        ];
        let worm_xz = pose.translation.xz();
        let min_corridor_distance = CORRIDOR
            .windows(2)
            .map(|leg| {
                let (a, wa) = leg[0];
                let (b, wb) = leg[1];
                let ab = b - a;
                let t = ((worm_xz - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let center = a.lerp(b, t);
                let half_width = wa + (wb - wa) * t;
                (worm_xz.distance(center) - half_width).max(0.0)
            })
            .fold(f32::INFINITY, f32::min);
        assert!(
            min_corridor_distance > crate::worm::SIGHT_RANGE_M,
            "{key} at {:?} sits {min_corridor_distance:.2} m from the marked waystone corridor, \
             within ice worm sight range ({} m)",
            pose.translation,
            crate::worm::SIGHT_RANGE_M
        );
    }
}

#[test]
fn shipped_ridge_frost_puffs_are_grounded_and_flee_along_the_climb() {
    use crate::frost_puff::{FrostPuff, FrostPuffBehavior, FrostPuffPhase, GROUND_OFFSET};

    let mut app = playing_game();
    const SITES: [&str; 7] = [
        "ridge_gorge_frost_puff_1",
        "ridge_gorge_frost_puff_2",
        "ridge_pocket_frost_puff_1",
        "ridge_pocket_frost_puff_2",
        "ridge_pocket_frost_puff_3",
        "ridge_overlook_frost_puff_1",
        "ridge_overlook_frost_puff_2",
    ];
    app.world_mut()
        .run_system_once_with(check_frost_puff_sites, SITES)
        .expect("shipped Frost Puff sites must be ready to probe");

    // Approach the first lower-gorge Frost Puff from down-trail and verify it
    // startles and bounds away along the walkable ridge slope.
    let (puff_entity, start_pos) = {
        let world = app.world_mut();
        let mut query = world
            .query_filtered::<(Entity, &Transform, &crate::save::EncounterId), With<FrostPuff>>();
        query
            .iter(world)
            .find(|(_, _, id)| id.key().as_str() == "ridge_gorge_frost_puff_1")
            .map(|(entity, pose, _)| (entity, pose.translation))
            .expect("ridge_gorge_frost_puff_1 must spawn")
    };
    place_player(&mut app, Vec3::new(66.5, start_pos.y + 0.5, -75.5));
    for _ in 0..70 {
        app.update();
    }
    let phase = app
        .world()
        .get::<FrostPuffBehavior>(puff_entity)
        .expect("FrostPuffBehavior")
        .phase;
    let end_pos = app
        .world()
        .get::<Transform>(puff_entity)
        .expect("Transform")
        .translation;
    assert!(
        matches!(phase, FrostPuffPhase::Fleeing { .. }),
        "approaching a ridge Frost Puff should send it fleeing, got {phase:?}"
    );
    assert!(
        end_pos.xz().distance(start_pos.xz()) > 2.0,
        "fleeing Frost Puff should bound along the ridge slope (start={start_pos:?}, end={end_pos:?})"
    );
    assert!(
        (end_pos.y - start_pos.y).abs() < 4.0 && end_pos.y > -1.0,
        "fleeing Frost Puff must stay grounded on the ridge slope (start={start_pos:?}, end={end_pos:?})"
    );

    fn check_frost_puff_sites<const N: usize>(
        In(sites): In<[&'static str; N]>,
        puffs: Query<(Entity, &Transform, &Collider, &crate::save::EncounterId), With<FrostPuff>>,
        spatial: SpatialQuery,
    ) {
        for key in sites {
            let (entity, pose, body, _) = puffs
                .iter()
                .find(|(_, _, _, id)| id.key().as_str() == key)
                .unwrap_or_else(|| panic!("missing shipped Frost Puff {key}"));
            let origin = pose.translation + Vec3::Y;
            let support = spatial
                .cast_ray(
                    origin,
                    Dir3::NEG_Y,
                    2.0,
                    true,
                    &SpatialQueryFilter::from_excluded_entities([entity]),
                )
                .unwrap_or_else(|| {
                    panic!("{key} at {:?} must have floor support", pose.translation)
                });
            assert!(
                (support.distance - 1.0 - GROUND_OFFSET).abs() < 0.03,
                "{key} at {:?} is not grounded (support.distance={:.3})",
                pose.translation,
                support.distance
            );
            assert!(
                spatial
                    .shape_intersections(
                        body,
                        pose.translation,
                        pose.rotation,
                        &SpatialQueryFilter::from_excluded_entities([entity, support.entity]),
                    )
                    .is_empty(),
                "{key} at {:?} overlaps an obstacle",
                pose.translation
            );
        }
    }
}

#[test]
fn watch_training_ground_approach_and_bypasses_are_walkable_without_jumping() {
    use bevy::input::ButtonState::{Pressed, Released};

    let mut app = playing_game();
    app.world_mut()
        .run_system_once(check_training_ground_clearance)
        .expect("training ground collision and lights must be ready");

    const MIN_SHELF_Y_M: f32 = -1.2;

    // Walk from the practice dummy past Orren, around the Barracks north flank to the narrow
    // takeoff, around the south bypass to the far bank and wide takeoff, around the north bypass
    // to the east return landing, and back to Orren and the Barracks hatch without jumping.
    place_player(&mut app, Vec3::new(4.2, 0.2, 8.8));
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    walk_grounded_waypoints(
        &mut app,
        &[
            Vec2::new(1.5, -1.0),
            Vec2::new(-2.8, -11.5),
            Vec2::new(-5.5, -16.5),
            Vec2::new(-22.5, -16.5),
            Vec2::new(-15.5, -16.5),
            Vec2::new(-15.5, -9.5),
            Vec2::new(-39.5, -9.5),
            Vec2::new(-39.5, -16.5),
            Vec2::new(-39.5, -26.5),
            Vec2::new(-34.8, -26.5),
            Vec2::new(-39.5, -26.5),
            Vec2::new(-39.5, -33.5),
            Vec2::new(-15.5, -33.5),
            Vec2::new(-15.5, -26.5),
            Vec2::new(-20.8, -26.5),
            Vec2::new(-15.5, -26.5),
            Vec2::new(-11.0, -19.0),
            Vec2::new(-3.2, -10.15),
            Vec2::new(-9.5, -10.15),
        ],
        MIN_SHELF_Y_M,
    );
    queue_key(&mut app, KeyCode::KeyW, "w", Released);
    app.update();

    // Confirm both guards outside the Barracks hatch remain individually reachable for dialogue.
    for post in [GuardPost::West, GuardPost::East] {
        let guard = {
            let world = app.world_mut();
            world
                .query::<(Entity, &GuardPost)>()
                .iter(world)
                .find(|(_, current)| **current == post)
                .map(|(entity, _)| entity)
                .unwrap_or_else(|| panic!("missing {post:?} guard entity"))
        };
        let entry = app.world().resource::<Placements>().guard_post(post);
        let approach = guard_home(
            app.world().resource::<plutonian_game::content::Areas>(),
            entry,
        )
        .translation
            + Vec3::new(1.2, 0.2, 0.0);
        place_player(&mut app, approach);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((guard, InteractionTarget::Talk)),
            "{post:?} guard outside the Barracks must remain directly reachable"
        );
    }
}

#[test]
fn training_fissure_jumps_run_shortfall_and_return_slope_recovery() {
    use crate::combat::Health;

    let mut app = playing_game();
    let starting_health = app.world().actor_data::<Health>().current();

    check_fissure_jump_range(&mut app);
    drive_continuous_training_route(&mut app);

    assert_eq!(
        app.world().actor_data::<Health>().current(),
        starting_health,
        "missing fissure jumps must never deal damage"
    );
}

fn footing_expects(app: &App, action: QuestAction) -> bool {
    app.world().resource::<QuestJournal>().expects(action)
}

/// Stand beside Orren at the Barracks and open his conversation,
/// asserting the highlighted topic is the expected drill topic.
fn footing_open_orren(app: &mut App, expected_topic: &str) {
    use crate::dialogue::Dialogue;

    let entry = app
        .world()
        .resource::<Placements>()
        .guard_post(GuardPost::East);
    place_player(
        app,
        guard_home(
            app.world().resource::<plutonian_game::content::Areas>(),
            entry,
        )
        .translation
            + Vec3::new(1.2, 0.2, 0.0),
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some(expected_topic)
    );
}

fn footing_close_dialogue(app: &mut App) {
    use crate::dialogue::Dialogue;

    tap_key(app, KeyCode::Escape, "");
    step_until(app, 100, |world| !world.resource::<Dialogue>().is_open());
}

/// Lifetime experience across levels, so a level-up mid-award cannot
/// hide part of a quest reward from the assertion.
fn footing_lifetime_xp(app: &App) -> u64 {
    use crate::{
        experience::Experience,
        level::Level,
        player::{CharacterProgress, PlayerWorldExt},
    };

    let progress = app.world().actor_data::<CharacterProgress>();
    let mut total = app.world().actor_data::<Experience>().0;
    for value in 1..progress.level.get() {
        total += Experience::required(Level::new(value).expect("a passed level exists"))
            .expect("a passed level is below the maximum");
    }
    total
}

const FOOTING_ROUTE_MIN_Y_M: f32 = -1.2;

use crate::world::training_ground::BEACON_PRACTICE_ZONE;
fn footing_run_to_beacon(app: &mut App) {
    use crate::{quest::FIND_YOUR_FOOTING, ui::settings::TutorialsEnabled};
    const MIN_SHELF_Y_M: f32 = FOOTING_ROUTE_MIN_Y_M;
    let beacon_west = Vec3::new(
        BEACON_PRACTICE_ZONE.min_x - 2.0,
        1.0,
        BEACON_PRACTICE_ZONE.center().y,
    );
    let beacon_inside = Vec2::new(-2.0, 2.0);
    // Premature movement: running through the beacon zone before Orren's
    // offer is accepted credits nothing and leaves no journal entry.
    place_player(app, beacon_west);
    prepare_jump_gait(app, JumpGait::Run, true);
    walk_grounded_route(app, &[beacon_inside], MIN_SHELF_Y_M);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(FIND_YOUR_FOOTING),
        None,
        "premature running must not start the drill"
    );
    assert!(!footing_expects(app, QuestAction::RanToBeacon));

    // Acceptance goes through Orren's dialogue itself: opening the
    // conversation starts nothing, and only selecting the offer records
    // acceptance. Untracked and with tutorial tips disabled, the drill
    // must still run.
    app.world_mut().resource_mut::<TutorialsEnabled>().0 = false;
    footing_open_orren(app, "accept_footing_drill");
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(FIND_YOUR_FOOTING),
        None,
        "opening Orren's conversation alone must not start the drill"
    );
    tap_key(app, KeyCode::Enter, "");
    assert!(footing_expects(app, QuestAction::RanToBeacon));
    assert_eq!(
        app.world().resource::<crate::dialogue::Dialogue>().text(),
        Some(
            app.world()
                .resource::<crate::dialogue::DialogueCatalog>()
                .profile(crate::content::NpcId::Orren)
                .expect("Orren's profile is loaded")
                .outcome_text("accept_footing_drill", "footing_drill_accepted")
        )
    );
    footing_close_dialogue(app);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        assert!(journal.untrack_quest(FIND_YOUR_FOOTING));
    }
    assert!(footing_expects(app, QuestAction::RanToBeacon));

    // Arriving on foot and toggling the run in place earn nothing; the
    // local retry at a run credits.
    place_player(app, beacon_west);
    prepare_jump_gait(app, JumpGait::Walk, false);
    walk_grounded_route(app, &[beacon_inside], MIN_SHELF_Y_M);
    assert!(
        footing_expects(app, QuestAction::RanToBeacon),
        "walking into the beacon zone must not credit the run"
    );
    tap_key(app, KeyCode::CapsLock, "");
    for _ in 0..8 {
        app.update();
    }
    tap_key(app, KeyCode::CapsLock, "");
    for _ in 0..8 {
        app.update();
    }
    assert!(
        footing_expects(app, QuestAction::RanToBeacon),
        "toggling the run while stationary must not credit the run"
    );
    tap_key(app, KeyCode::CapsLock, "");
    walk_grounded_route(
        app,
        &[Vec2::new(beacon_inside.x + 3.0, beacon_inside.y)],
        MIN_SHELF_Y_M,
    );
    assert!(
        footing_expects(app, QuestAction::SprintedToDummy),
        "running inside the beacon zone after arriving walking must credit the run"
    );
}

fn footing_sprint_to_dummy_and_dodge(app: &mut App) {
    use bevy::input::ButtonState::{Pressed, Released};
    const MIN_SHELF_Y_M: f32 = FOOTING_ROUTE_MIN_Y_M;
    // Running, not sprinting, into the dummy zone earns nothing; holding
    // sprint for the remaining strides inside the zone credits.
    place_player(app, Vec3::new(1.0, 1.0, 11.0));
    prepare_jump_gait(app, JumpGait::Run, false);
    walk_grounded_route(app, &[Vec2::new(4.2, 8.8)], MIN_SHELF_Y_M);
    assert!(
        footing_expects(app, QuestAction::SprintedToDummy),
        "running beside the dummy must not credit the sprint"
    );
    queue_key(app, KeyCode::KeyW, "w", Pressed);
    queue_key(app, KeyCode::ShiftLeft, "", Pressed);
    sprint_to_waypoint(app, Vec2::new(4.2, 11.0), 0.45, MIN_SHELF_Y_M);
    queue_key(app, KeyCode::KeyW, "w", Released);
    queue_key(app, KeyCode::ShiftLeft, "", Released);
    app.update();
    assert!(
        footing_expects(app, QuestAction::DodgedBesideDummy),
        "sprinting inside the dummy zone must credit the sprint"
    );

    // One stationary backward dodge hop beside the dummy credits.
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = -std::f32::consts::FRAC_PI_2;
    queue_key(app, crate::player::DODGE_KEY, "", Pressed);
    app.update();
    queue_key(app, crate::player::DODGE_KEY, "", Released);
    step_until(app, 200, |world| {
        world
            .resource::<QuestJournal>()
            .expects(QuestAction::ReachedTrainingGround)
    });
    assert!(
        footing_expects(app, QuestAction::ReachedTrainingGround),
        "the backward hop beside the dummy must credit the dodge"
    );
}

fn footing_reach_training_ground(app: &mut App) {
    const MIN_SHELF_Y_M: f32 = FOOTING_ROUTE_MIN_Y_M;
    // Walk to the training ground, back out of it, and in again: leaving
    // the site keeps every completed exercise credited.
    prepare_jump_gait(app, JumpGait::Walk, false);
    walk_grounded_route(
        app,
        &[
            Vec2::new(1.5, -1.0),
            Vec2::new(-2.8, -11.5),
            Vec2::new(-5.5, -16.5),
            Vec2::new(-14.0, -16.5),
        ],
        MIN_SHELF_Y_M,
    );
    assert!(
        footing_expects(app, QuestAction::JumpedNarrowFissure),
        "walking into the training yard must credit arrival"
    );
    walk_grounded_route(app, &[Vec2::new(-9.5, -16.5)], MIN_SHELF_Y_M);
    assert!(
        footing_expects(app, QuestAction::JumpedNarrowFissure),
        "leaving the training ground must not lose the arrival credit"
    );
    walk_grounded_route(app, &[Vec2::new(-19.5, -16.5)], MIN_SHELF_Y_M);
}

fn footing_jump_narrow_end(app: &mut App) {
    use crate::world::training_ground::NARROW_CROSSING;
    use FissureJumpExpectation::{FallsToCatchFloor, LandsOnShelf};
    const MIN_SHELF_Y_M: f32 = FOOTING_ROUTE_MIN_Y_M;
    // Miss the narrow jump early into the catch floor, walk out, retry.
    let west = Vec2::new(-1.0, 0.0);
    prepare_jump_gait(app, JumpGait::Walk, true);
    let narrow_miss = jump_from_current_position(app, -21.0, west, JumpGait::Walk);
    assert_fissure_landing(
        "early narrow jump during the drill",
        narrow_miss,
        FallsToCatchFloor(NARROW_CROSSING.gap),
    );
    assert!(
        footing_expects(app, QuestAction::JumpedNarrowFissure),
        "touching down in the fissure must not credit the narrow jump"
    );
    walk_out_return_slope(app);
    walk_grounded_route(
        app,
        &[Vec2::new(-19.5, -9.5), Vec2::new(-19.5, -16.5)],
        MIN_SHELF_Y_M,
    );
    let narrow_land = jump_from_current_position(app, -23.8, west, JumpGait::Walk);
    assert_fissure_landing(
        "retried narrow jump during the drill",
        narrow_land,
        LandsOnShelf(NARROW_CROSSING.landing),
    );
    assert!(footing_expects(app, QuestAction::SprintJumpedWideFissure));
}

fn footing_walk_around_wide_end(app: &mut App) {
    const MIN_SHELF_Y_M: f32 = FOOTING_ROUTE_MIN_Y_M;
    // Follow the far bank to the wide run-up, then walk all the way
    // around the north bypass to the return bank: walking around the
    // exercise credits nothing.
    walk_grounded_route(
        app,
        &[
            Vec2::new(-39.5, -16.5),
            Vec2::new(-39.5, -26.5),
            Vec2::new(-41.0, -26.5),
        ],
        MIN_SHELF_Y_M,
    );
    walk_grounded_route(
        app,
        &[
            Vec2::new(-39.5, -33.5),
            Vec2::new(-15.5, -33.5),
            Vec2::new(-15.5, -26.5),
        ],
        MIN_SHELF_Y_M,
    );
    assert!(
        footing_expects(app, QuestAction::SprintJumpedWideFissure),
        "walking around to the return bank must not credit the wide jump"
    );
    walk_grounded_route(
        app,
        &[
            Vec2::new(-15.5, -33.5),
            Vec2::new(-39.5, -33.5),
            Vec2::new(-41.0, -26.5),
        ],
        MIN_SHELF_Y_M,
    );
}

fn footing_sprint_jump_wide_end(app: &mut App) {
    use crate::world::training_ground::WIDE_CROSSING;
    use FissureJumpExpectation::{FallsToCatchFloor, LandsOnShelf};
    let east = Vec2::new(1.0, 0.0);
    const MIN_SHELF_Y_M: f32 = FOOTING_ROUTE_MIN_Y_M;
    // A wide jump begun at a run, with sprint pressed only in the air,
    // falls short and credits nothing; the grounded sprint retry lands.
    prepare_jump_gait(app, JumpGait::RunSprintInAir, false);
    let wide_miss = jump_from_current_position(app, -33.5, east, JumpGait::RunSprintInAir);
    assert_fissure_landing(
        "run jump with sprint pressed only in the air",
        wide_miss,
        FallsToCatchFloor(WIDE_CROSSING.gap),
    );
    assert!(
        footing_expects(app, QuestAction::SprintJumpedWideFissure),
        "sprint first pressed in the air must not credit the wide jump"
    );
    return_to_wide_runup(app, MIN_SHELF_Y_M);
    // Isolated exhausted takeoff: placed near the lip with the pool
    // emptied, holding sprint cannot fund a sprint gait or the jump
    // itself, so the attempt falls short and credits nothing.
    place_player(
        app,
        Vec3::new(
            -34.5,
            crate::world::training_ground::shelf_height_at_z(WIDE_CROSSING.centerline_z)
                + crate::player::PLAYER_GROUND_OFFSET
                + 0.05,
            WIDE_CROSSING.centerline_z,
        ),
    );
    app.world_mut()
        .actor_data_mut::<crate::player::Stamina>()
        .set_current(0.0);
    prepare_jump_gait(app, JumpGait::Sprint, false);
    let exhausted_miss = jump_from_current_position(app, -33.7, east, JumpGait::Sprint);
    assert_fissure_landing(
        "sprint held at the takeoff with an empty stamina pool",
        exhausted_miss,
        FallsToCatchFloor(WIDE_CROSSING.gap),
    );
    assert!(
        footing_expects(app, QuestAction::SprintJumpedWideFissure),
        "a takeoff the pool cannot fund must not credit the wide jump"
    );
    return_to_wide_runup(app, MIN_SHELF_Y_M);
    prepare_jump_gait(app, JumpGait::Sprint, false);
    let wide_land = jump_from_current_position(app, -33.7, east, JumpGait::Sprint);
    assert_fissure_landing(
        "sprint jump back across the wide end",
        wide_land,
        LandsOnShelf(WIDE_CROSSING.landing),
    );
}

fn footing_assert_ready_to_report(app: &mut App) {
    use crate::{
        quest::{FIND_YOUR_FOOTING, QuestStatus},
        ui::settings::TutorialsEnabled,
    };
    // Ready to report: the drill stands active and unpaid, and repeated
    // ticks change nothing. Untracked with tips disabled the whole way.
    {
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.expects_fact(crate::quest::FactId::new("reported_find_your_footing")));
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(!journal.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(journal.pending_completion_xp(), 0);
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));
    }
    assert!(!app.world().resource::<TutorialsEnabled>().0);
    for _ in 0..30 {
        app.update();
    }
    {
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.expects_fact(crate::quest::FactId::new("reported_find_your_footing")));
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert_eq!(journal.pending_completion_xp(), 0);
    }
}

fn footing_report_to_orren(app: &mut App) {
    use crate::{
        dialogue::{Dialogue, DialogueCatalog},
        quest::FIND_YOUR_FOOTING,
    };

    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(FIND_YOUR_FOOTING)
        .expect("the drill carries a completion reward");
    let before = footing_lifetime_xp(app);
    footing_open_orren(app, "report_footing_drill");
    {
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.expects_fact(crate::quest::FactId::new("reported_find_your_footing")));
        assert!(!journal.is_complete(FIND_YOUR_FOOTING));
    }
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(
            app.world()
                .resource::<DialogueCatalog>()
                .profile(crate::content::NpcId::Orren)
                .expect("Orren's profile is loaded")
                .outcome_text("report_footing_drill", "footing_drill_reported")
        )
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(FIND_YOUR_FOOTING)
    );
    step_until(app, 200, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    assert_eq!(
        footing_lifetime_xp(app),
        before + reward,
        "the report awards the catalog reward once"
    );
    tap_key(app, KeyCode::Enter, "");
    footing_close_dialogue(app);

    // Reopening offers neither topic again, and no second reward follows.
    footing_open_orren(app, "the_trail");
    footing_close_dialogue(app);
    assert_eq!(footing_lifetime_xp(app), before + reward);
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .pending_completion_xp(),
        0
    );
}

#[test]
fn footing_drill_credits_real_movement_from_acceptance_to_report_readiness() {
    let mut app = playing_game();
    footing_run_to_beacon(&mut app);
    footing_sprint_to_dummy_and_dodge(&mut app);
    footing_reach_training_ground(&mut app);
    footing_jump_narrow_end(&mut app);
    footing_walk_around_wide_end(&mut app);
    footing_sprint_jump_wide_end(&mut app);
    footing_assert_ready_to_report(&mut app);
    footing_report_to_orren(&mut app);
}
#[test]
fn footing_drill_drops_a_wide_jump_in_flight_when_the_guards_turn_hostile() {
    use crate::{
        player::PLAYER_GROUND_OFFSET,
        quest::{FIND_YOUR_FOOTING, QuestStatus},
        world::training_ground::{WIDE_CROSSING, shelf_height_at_z},
    };
    use bevy::input::ButtonState::{Pressed, Released};

    let mut app = playing_game();
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal
            .record_declared_fact(
                &crate::quest::test_facts(),
                crate::quest::FactId::new("accepted_find_your_footing"),
            )
            .expect("shipped fact");
        for action in [
            QuestAction::RanToBeacon,
            QuestAction::SprintedToDummy,
            QuestAction::DodgedBesideDummy,
            QuestAction::ReachedTrainingGround,
            QuestAction::JumpedNarrowFissure,
        ] {
            journal.record(action);
        }
        assert!(journal.expects(QuestAction::SprintJumpedWideFissure));
    }

    // Launch a real sprint jump from the wide takeoff, then raise the
    // shared alarm with a hit on Orren while still airborne.
    let start_y = shelf_height_at_z(WIDE_CROSSING.centerline_z) + PLAYER_GROUND_OFFSET + 0.05;
    place_player(
        &mut app,
        Vec3::new(-41.0, start_y, WIDE_CROSSING.centerline_z),
    );
    prepare_jump_gait(&mut app, JumpGait::Sprint, true);
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = -std::f32::consts::FRAC_PI_2;
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    queue_key(&mut app, KeyCode::ShiftLeft, "", Pressed);
    step_until(&mut app, 250, |world| {
        world.actor_data::<Transform>().translation.x >= -33.7
    });
    queue_key(&mut app, KeyCode::Space, " ", Pressed);
    app.update();
    queue_key(&mut app, KeyCode::Space, " ", Released);
    step_until(&mut app, 20, |world| !world.actor_data::<Player>().grounded);

    let (player, orren) = {
        let world = app.world_mut();
        let player = world.player_entity();
        let orren = world
            .query::<(Entity, &GuardPost)>()
            .iter(world)
            .find(|(_, current)| **current == GuardPost::East)
            .map(|(entity, _)| entity)
            .expect("Orren must be at his post");
        (player, orren)
    };
    app.world_mut().write_message(Hit {
        source: player,
        target: orren,
        damage: 10,
        contact: None,
    });
    step_until(&mut app, 200, |world| {
        world.resource::<QuestJournal>().status(FIND_YOUR_FOOTING) == Some(QuestStatus::Failed)
    });
    step_until(&mut app, 220, |world| world.actor_data::<Player>().grounded);
    queue_key(&mut app, KeyCode::KeyW, "w", Released);
    queue_key(&mut app, KeyCode::ShiftLeft, "", Released);
    app.update();

    // The flight lands where a credited jump would, but the attempt was
    // discarded with the drill: nothing recorded, nothing reopened.
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
    assert!(!journal.expects(QuestAction::SprintJumpedWideFissure));
    assert!(
        !journal.has_occurred(QuestAction::SprintJumpedWideFissure),
        "landing after the failure must not credit the crossing"
    );
    assert_eq!(journal.pending_completion_xp(), 0);
    assert!(!journal.is_tracked(FIND_YOUR_FOOTING));

    // No drill tip survives the failure: hostility clears current,
    // waiting, and recovery entries alike.
    let tips = app.world().resource::<crate::ui::tutorial::TutorialTips>();
    for id in [
        crate::ui::footing_tips::RUN_TIP_ID,
        crate::ui::footing_tips::SPRINT_TIP_ID,
        crate::ui::footing_tips::DODGE_TIP_ID,
        crate::ui::footing_tips::JUMP_TIP_ID,
        crate::ui::footing_tips::SPRINT_JUMP_TIP_ID,
        crate::ui::footing_tips::RECOVERY_TIP_ID,
    ] {
        assert!(!tips.has_entry(id), "no lingering tip after hostility");
    }
    assert_eq!(tips.visible_tip().map(|tip| tip.id), None);
}

/// At a shifted Basin origin the drill still credits a real run through
/// the beacon practice zone, a short wide jump still falls into the
/// fissure without crediting, and raising the alarm mid-jump still drops
/// the attempt instead of crediting the landing. Route points derive
/// from the translated beacon fixture and the live Area origin, so the
/// zones staying Basin-local is what aligns them.
#[test]
fn footing_drill_credits_and_drops_attempts_at_a_shifted_basin_origin() {
    use crate::{
        player::{PLAYER_GROUND_OFFSET, PlayerWorldExt},
        quest::{FIND_YOUR_FOOTING, QuestStatus},
        world::training_ground::{WIDE_CROSSING, is_below_shelf_rim, shelf_height_at_z},
    };
    use bevy::input::ButtonState::{Pressed, Released};

    let delta = Vec3::new(25.0, 3.0, -18.0);
    let mut app = shifted_playing_game(delta);
    let origin_y = area_origin(app.world(), AreaId::NivalisBasin).y;
    let beacon = campaign_site(app.world(), WorldSite::Beacon);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal
            .record_declared_fact(
                &crate::quest::test_facts(),
                crate::quest::FactId::new("accepted_find_your_footing"),
            )
            .expect("shipped fact");
    }
    assert!(footing_expects(&app, QuestAction::RanToBeacon));

    // Run from west of the translated beacon fixture into its practice
    // zone: the same grounded travel that credits at the shipped origin.
    place_player(&mut app, beacon + Vec3::new(-7.0, -6.5, -1.0));
    prepare_jump_gait(&mut app, JumpGait::Run, true);
    walk_grounded_route(
        &mut app,
        &[beacon.xz() + Vec2::new(-2.0, -3.0)],
        FOOTING_ROUTE_MIN_Y_M + origin_y,
    );
    assert!(
        footing_expects(&app, QuestAction::SprintedToDummy),
        "running through the beacon zone at translated coordinates must credit the run"
    );

    // Seed the remaining steps and try the wide crossing at a run: the
    // jump falls short into the catch floor and credits nothing.
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        for action in [
            QuestAction::SprintedToDummy,
            QuestAction::DodgedBesideDummy,
            QuestAction::ReachedTrainingGround,
            QuestAction::JumpedNarrowFissure,
        ] {
            journal.record(action);
        }
    }
    assert!(footing_expects(&app, QuestAction::SprintJumpedWideFissure));
    let wide_z = WIDE_CROSSING.centerline_z;
    let runup = area_point(
        app.world(),
        AreaId::NivalisBasin,
        Vec3::new(
            -41.0,
            shelf_height_at_z(wide_z) + PLAYER_GROUND_OFFSET + 0.05,
            wide_z,
        ),
    );
    let east = Vec2::new(1.0, 0.0);
    place_player(&mut app, runup);
    prepare_jump_gait(&mut app, JumpGait::Run, true);
    let wide_run_trigger_x = area_point(
        app.world(),
        AreaId::NivalisBasin,
        Vec3::new(-33.5, 0.0, wide_z),
    )
    .x;
    let landed = jump_from_current_position(&mut app, wide_run_trigger_x, east, JumpGait::Run);
    let landed_local = Vec3::from_array(
        app.world()
            .resource::<crate::content::Areas>()
            .world_to_local(AreaId::NivalisBasin, landed.to_array())
            .expect("the landing resolves in the Basin"),
    );
    assert!(
        WIDE_CROSSING.gap.contains_xz(landed_local.xz())
            && is_below_shelf_rim(landed_local - Vec3::Y * PLAYER_GROUND_OFFSET),
        "the translated run jump must fall short into the wide fissure, landed at {landed}"
    );
    assert!(
        footing_expects(&app, QuestAction::SprintJumpedWideFissure),
        "falling short at translated coordinates must not credit the wide jump"
    );

    // Retry at a sprint, but raise the shared alarm on Orren while still
    // airborne: the landing credits nothing and the drill fails.
    place_player(&mut app, runup);
    prepare_jump_gait(&mut app, JumpGait::Sprint, true);
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = -std::f32::consts::FRAC_PI_2;
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    queue_key(&mut app, KeyCode::ShiftLeft, "", Pressed);
    let trigger_x = area_point(
        app.world(),
        AreaId::NivalisBasin,
        Vec3::new(-33.7, 0.0, wide_z),
    )
    .x;
    step_until(&mut app, 250, |world| {
        world.actor_data::<Transform>().translation.x >= trigger_x
    });
    queue_key(&mut app, KeyCode::Space, " ", Pressed);
    app.update();
    queue_key(&mut app, KeyCode::Space, " ", Released);
    step_until(&mut app, 20, |world| !world.actor_data::<Player>().grounded);
    let (player, orren) = {
        let world = app.world_mut();
        let player = world.player_entity();
        let orren = world
            .query::<(Entity, &GuardPost)>()
            .iter(world)
            .find(|(_, current)| **current == GuardPost::East)
            .map(|(entity, _)| entity)
            .expect("Orren must be at his post");
        (player, orren)
    };
    app.world_mut().write_message(Hit {
        source: player,
        target: orren,
        damage: 10,
        contact: None,
    });
    step_until(&mut app, 200, |world| {
        world.resource::<QuestJournal>().status(FIND_YOUR_FOOTING) == Some(QuestStatus::Failed)
    });
    step_until(&mut app, 220, |world| world.actor_data::<Player>().grounded);
    queue_key(&mut app, KeyCode::KeyW, "w", Released);
    queue_key(&mut app, KeyCode::ShiftLeft, "", Released);
    app.update();
    let journal = app.world().resource::<QuestJournal>();
    assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
    assert!(
        !journal.has_occurred(QuestAction::SprintJumpedWideFissure),
        "landing after the alarm must not credit the crossing"
    );
    assert_eq!(journal.pending_completion_xp(), 0);
}

#[derive(Clone, Copy)]
enum JumpGait {
    Walk,
    Run,
    Sprint,
    /// Run takeoff, with sprint first pressed only once airborne.
    RunSprintInAir,
}

#[derive(Clone, Copy)]
enum FissureJumpExpectation {
    LandsOnShelf(crate::world::training_ground::SurfaceRect),
    FallsToCatchFloor(crate::world::training_ground::SurfaceRect),
    /// Either clears onto the landing bank or drops into the catch floor (never wedges on the lip).
    LandsOnShelfOrCatchFloor {
        landing: crate::world::training_ground::SurfaceRect,
        gap: crate::world::training_ground::SurfaceRect,
    },
}

struct FissureJumpCase {
    label: &'static str,
    start_xz: Vec2,
    jump_trigger_x: f32,
    heading: Vec2,
    gait: JumpGait,
    expectation: FissureJumpExpectation,
}

/// Jump the crossings from a spread of reasonable takeoffs and headings.
///
/// Each row places the player on the approach bank, drives a real jump
/// along its heading, and asserts the grounded landing against the same
/// authored zones gameplay crediting uses. Early wide sprint takeoffs
/// guard against the #840 east-lip wall wedge.
fn check_fissure_jump_range(app: &mut App) {
    use crate::world::training_ground::{NARROW_CROSSING, WIDE_CROSSING};
    use FissureJumpExpectation::{FallsToCatchFloor, LandsOnShelf, LandsOnShelfOrCatchFloor};

    let narrow = NARROW_CROSSING.centerline_z;
    let wide = WIDE_CROSSING.centerline_z;
    let west = Vec2::new(-1.0, 0.0);
    let east = Vec2::new(1.0, 0.0);
    let cases = [
        FissureJumpCase {
            label: "narrow walking jump straight from the lip",
            start_xz: Vec2::new(-19.5, narrow),
            jump_trigger_x: -23.8,
            heading: west,
            gait: JumpGait::Walk,
            expectation: LandsOnShelf(NARROW_CROSSING.landing),
        },
        FissureJumpCase {
            label: "narrow walking jump angled from the north approach",
            start_xz: Vec2::new(-19.5, narrow - 0.9),
            jump_trigger_x: -23.8,
            heading: Vec2::new(-1.0, 0.18).normalize(),
            gait: JumpGait::Walk,
            expectation: LandsOnShelf(NARROW_CROSSING.landing),
        },
        FissureJumpCase {
            label: "narrow running jump angled from earlier in the takeoff zone",
            start_xz: Vec2::new(-19.5, narrow + 0.9),
            jump_trigger_x: -22.0,
            heading: Vec2::new(-1.0, -0.10).normalize(),
            gait: JumpGait::Run,
            expectation: LandsOnShelf(NARROW_CROSSING.landing),
        },
        FissureJumpCase {
            label: "wide sprint jump straight from the lip",
            start_xz: Vec2::new(-41.0, wide),
            jump_trigger_x: -33.7,
            heading: east,
            gait: JumpGait::Sprint,
            expectation: LandsOnShelf(WIDE_CROSSING.landing),
        },
        FissureJumpCase {
            label: "wide sprint jump angled from the north approach",
            start_xz: Vec2::new(-41.0, wide - 1.4),
            jump_trigger_x: -33.7,
            heading: Vec2::new(1.0, 0.12).normalize(),
            gait: JumpGait::Sprint,
            expectation: LandsOnShelf(WIDE_CROSSING.landing),
        },
        FissureJumpCase {
            label: "wide sprint jump angled from the south approach",
            start_xz: Vec2::new(-41.0, wide + 1.4),
            jump_trigger_x: -33.7,
            heading: Vec2::new(1.0, -0.12).normalize(),
            gait: JumpGait::Sprint,
            expectation: LandsOnShelf(WIDE_CROSSING.landing),
        },
        FissureJumpCase {
            label: "wide sprint jump early takeoff near lip does not wedge (#840)",
            start_xz: Vec2::new(-41.0, wide),
            jump_trigger_x: -35.0,
            heading: east,
            gait: JumpGait::Sprint,
            expectation: LandsOnShelfOrCatchFloor {
                landing: WIDE_CROSSING.landing,
                gap: WIDE_CROSSING.gap,
            },
        },
        FissureJumpCase {
            label: "wide sprint jump early takeoff mid-runup falls cleanly to catch floor",
            start_xz: Vec2::new(-41.0, wide),
            jump_trigger_x: -36.5,
            heading: east,
            gait: JumpGait::Sprint,
            expectation: FallsToCatchFloor(WIDE_CROSSING.gap),
        },
        FissureJumpCase {
            label: "wide running jump falls short",
            start_xz: Vec2::new(-41.0, wide),
            jump_trigger_x: -33.5,
            heading: east,
            gait: JumpGait::Run,
            expectation: FallsToCatchFloor(WIDE_CROSSING.gap),
        },
        FissureJumpCase {
            label: "wide running jump with sprint pressed only in the air falls short",
            start_xz: Vec2::new(-41.0, wide),
            jump_trigger_x: -33.5,
            heading: east,
            gait: JumpGait::RunSprintInAir,
            expectation: FallsToCatchFloor(WIDE_CROSSING.gap),
        },
    ];
    for case in cases {
        let landed = attempt_fissure_jump(
            app,
            case.start_xz,
            case.jump_trigger_x,
            case.heading,
            case.gait,
        );
        assert_fissure_landing(case.label, landed, case.expectation);
    }
}

fn assert_fissure_landing(label: &str, landed: Vec3, expectation: FissureJumpExpectation) {
    use crate::{player::PLAYER_GROUND_OFFSET, world::training_ground::is_below_shelf_rim};
    use FissureJumpExpectation::{FallsToCatchFloor, LandsOnShelf, LandsOnShelfOrCatchFloor};

    let feet = landed - Vec3::Y * PLAYER_GROUND_OFFSET;
    match expectation {
        LandsOnShelf(zone) => {
            assert!(
                zone.contains_xz(landed.xz()),
                "{label}: jump must land in its bank zone, landed at {landed}"
            );
            assert!(
                !is_below_shelf_rim(feet),
                "{label}: jump must finish at shelf elevation, landed at {landed}"
            );
        }
        FallsToCatchFloor(gap) => {
            assert!(
                gap.contains_xz(landed.xz()),
                "{label}: missed jump must land in the catch floor, landed at {landed}"
            );
            assert!(
                is_below_shelf_rim(feet),
                "{label}: missed jump must drop below the shelf rim, landed at {landed}"
            );
        }
        LandsOnShelfOrCatchFloor { landing, gap } => {
            if is_below_shelf_rim(feet) {
                assert!(
                    gap.contains_xz(landed.xz()),
                    "{label}: missed jump must land in the catch floor, landed at {landed}"
                );
            } else {
                assert!(
                    landing.contains_xz(landed.xz()),
                    "{label}: cleared jump must land in its bank zone, landed at {landed}"
                );
            }
        }
    }
}

/// Drive the whole drill route in one continuous run.
///
/// The player is placed once at the narrow approach; every later phase
/// is reached by walking or jumping, never by teleporting:
/// miss the narrow jump early, walk out of the fissure and back,
/// clear the narrow end, follow the far bank, miss the wide jump
/// at a run, recover the same way, miss the wide sprint jump early
/// without wedging (#840), recover again, sprint-jump back across,
/// and walk the route toward the Barracks hatch.
fn drive_continuous_training_route(app: &mut App) {
    use crate::{
        player::PLAYER_GROUND_OFFSET,
        world::training_ground::{
            NARROW_CROSSING, WIDE_CROSSING, is_below_shelf_rim, shelf_height_at_z,
        },
    };

    const MIN_SHELF_Y_M: f32 = -1.2;
    const NARROW_EARLY_TRIGGER_X_M: f32 = -21.0;
    const NARROW_LIP_TRIGGER_X_M: f32 = -23.8;
    const WIDE_RUN_TRIGGER_X_M: f32 = -33.5;
    const WIDE_EARLY_SPRINT_TRIGGER_X_M: f32 = -35.0;
    const WIDE_SPRINT_TRIGGER_X_M: f32 = -33.7;
    const APPROACH_X_M: f32 = -19.5;
    const WIDE_RUNUP_X_M: f32 = -41.0;
    const FAR_BANK_X_M: f32 = -39.5;

    let narrow_z = NARROW_CROSSING.centerline_z;
    let wide_z = WIDE_CROSSING.centerline_z;
    let west = Vec2::new(-1.0, 0.0);
    let east = Vec2::new(1.0, 0.0);

    let start_y = shelf_height_at_z(narrow_z) + PLAYER_GROUND_OFFSET + 0.05;
    place_player(app, Vec3::new(APPROACH_X_M, start_y, narrow_z));
    prepare_jump_gait(app, JumpGait::Walk, true);

    let narrow_miss =
        jump_from_current_position(app, NARROW_EARLY_TRIGGER_X_M, west, JumpGait::Walk);
    assert!(
        NARROW_CROSSING.gap.contains_xz(narrow_miss.xz())
            && is_below_shelf_rim(narrow_miss - Vec3::Y * PLAYER_GROUND_OFFSET),
        "early narrow jump must fall short onto the catch floor, landed at {narrow_miss}"
    );
    walk_out_return_slope(app);
    walk_grounded_route(
        app,
        &[
            Vec2::new(APPROACH_X_M, -9.5),
            Vec2::new(APPROACH_X_M, narrow_z),
        ],
        MIN_SHELF_Y_M,
    );
    let narrow_land = jump_from_current_position(app, NARROW_LIP_TRIGGER_X_M, west, JumpGait::Walk);
    assert!(
        NARROW_CROSSING.landing.contains_xz(narrow_land.xz())
            && !is_below_shelf_rim(narrow_land - Vec3::Y * PLAYER_GROUND_OFFSET),
        "retried narrow jump must land on the west bank, landed at {narrow_land}"
    );

    walk_grounded_route(
        app,
        &[
            Vec2::new(FAR_BANK_X_M, narrow_z),
            Vec2::new(FAR_BANK_X_M, wide_z),
            Vec2::new(WIDE_RUNUP_X_M, wide_z),
        ],
        MIN_SHELF_Y_M,
    );
    prepare_jump_gait(app, JumpGait::Run, false);
    let wide_miss = jump_from_current_position(app, WIDE_RUN_TRIGGER_X_M, east, JumpGait::Run);
    assert!(
        WIDE_CROSSING.gap.contains_xz(wide_miss.xz())
            && is_below_shelf_rim(wide_miss - Vec3::Y * PLAYER_GROUND_OFFSET),
        "running jump must fall short into the wide fissure, landed at {wide_miss}"
    );
    return_to_wide_runup(app, MIN_SHELF_Y_M);
    prepare_jump_gait(app, JumpGait::Sprint, false);
    let wide_early_miss =
        jump_from_current_position(app, WIDE_EARLY_SPRINT_TRIGGER_X_M, east, JumpGait::Sprint);
    assert!(
        WIDE_CROSSING.gap.contains_xz(wide_early_miss.xz())
            && is_below_shelf_rim(wide_early_miss - Vec3::Y * PLAYER_GROUND_OFFSET),
        "early sprint jump must fall short into the wide fissure, landed at {wide_early_miss}"
    );
    return_to_wide_runup(app, MIN_SHELF_Y_M);
    prepare_jump_gait(app, JumpGait::Sprint, false);
    let wide_land =
        jump_from_current_position(app, WIDE_SPRINT_TRIGGER_X_M, east, JumpGait::Sprint);
    assert!(
        WIDE_CROSSING.landing.contains_xz(wide_land.xz())
            && !is_below_shelf_rim(wide_land - Vec3::Y * PLAYER_GROUND_OFFSET),
        "retried sprint jump must land on the east bank, landed at {wide_land}"
    );

    prepare_jump_gait(app, JumpGait::Walk, false);
    walk_grounded_route(
        app,
        &[
            Vec2::new(-15.5, wide_z),
            Vec2::new(-11.0, -19.0),
            Vec2::new(-3.2, -10.15),
        ],
        MIN_SHELF_Y_M,
    );
}

fn return_to_wide_runup(app: &mut App, min_shelf_y: f32) {
    use crate::world::training_ground::{NARROW_CROSSING, WIDE_CROSSING};

    const FAR_BANK_X_M: f32 = -39.5;
    const WIDE_RUNUP_X_M: f32 = -41.0;

    prepare_jump_gait(app, JumpGait::Walk, false);
    walk_out_return_slope(app);
    walk_grounded_route(
        app,
        &[
            Vec2::new(FAR_BANK_X_M, -9.5),
            Vec2::new(FAR_BANK_X_M, NARROW_CROSSING.centerline_z),
            Vec2::new(FAR_BANK_X_M, WIDE_CROSSING.centerline_z),
            Vec2::new(WIDE_RUNUP_X_M, WIDE_CROSSING.centerline_z),
        ],
        min_shelf_y,
    );
}

/// Set the run toggle and exhaustion state a gait starts from.
///
/// Isolated range rows also refill stamina, since one app runs many
/// jumps back to back. The continuous route refills only at its start
/// and then lives on natural walking recovery, like a player retrying.
fn prepare_jump_gait(app: &mut App, gait: JumpGait, refill_stamina: bool) {
    use crate::player::Stamina;

    let world = app.world_mut();
    let mut query = world.query::<(&mut Player, &mut Stamina)>();
    let (mut player, mut stamina) = query.single_mut(world).expect("single player");
    player.run_enabled = matches!(gait, JumpGait::Run | JumpGait::RunSprintInAir);
    player.sprint_exhausted = false;
    if refill_stamina {
        let maximum = stamina.maximum();
        stamina.set_current(maximum);
    }
}

fn attempt_fissure_jump(
    app: &mut App,
    start_xz: Vec2,
    jump_trigger_x: f32,
    heading: Vec2,
    gait: JumpGait,
) -> Vec3 {
    use crate::{player::PLAYER_GROUND_OFFSET, world::training_ground::shelf_height_at_z};

    let start_y = shelf_height_at_z(start_xz.y) + PLAYER_GROUND_OFFSET + 0.05;
    place_player(app, Vec3::new(start_xz.x, start_y, start_xz.y));
    prepare_jump_gait(app, gait, true);
    jump_from_current_position(app, jump_trigger_x, heading, gait)
}

/// Run forward along `heading` from the current grounded position and
/// jump when the runway coordinate crosses `jump_trigger_x`.
///
/// Sprint is held from before takeoff only for [`JumpGait::Sprint`];
/// [`JumpGait::RunSprintInAir`] presses it only once airborne,
/// which movement rules say can never rescue the jump.
/// Returns the grounded landing position.
fn jump_from_current_position(
    app: &mut App,
    jump_trigger_x: f32,
    heading: Vec2,
    gait: JumpGait,
) -> Vec3 {
    use bevy::input::ButtonState::{Pressed, Released};

    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = (-heading.x).atan2(-heading.y);
    queue_key(app, KeyCode::KeyW, "w", Pressed);
    if matches!(gait, JumpGait::Sprint) {
        queue_key(app, KeyCode::ShiftLeft, "", Pressed);
    }

    step_until(app, 250, |world| {
        let x = world.actor_data::<Transform>().translation.x;
        if heading.x < 0.0 {
            x <= jump_trigger_x
        } else {
            x >= jump_trigger_x
        }
    });

    queue_key(app, KeyCode::Space, " ", Pressed);
    app.update();
    queue_key(app, KeyCode::Space, " ", Released);

    step_until(app, 20, |world| !world.actor_data::<Player>().grounded);
    if matches!(gait, JumpGait::RunSprintInAir) {
        queue_key(app, KeyCode::ShiftLeft, "", Pressed);
    }

    let mut landed = false;
    for _ in 0..220 {
        app.update();
        if app.world().actor_data::<Player>().grounded {
            landed = true;
            break;
        }
    }
    let final_pos = app.world().actor_data::<Transform>().translation;
    let final_vel = app.world().actor_data::<Player>().velocity;
    queue_key(app, KeyCode::KeyW, "w", Released);
    if matches!(gait, JumpGait::Sprint | JumpGait::RunSprintInAir) {
        queue_key(app, KeyCode::ShiftLeft, "", Released);
    }
    app.update();
    assert!(
        landed,
        "player did not land after jumping at x={jump_trigger_x}: pos={final_pos}, vel={final_vel}"
    );
    final_pos
}

/// Walk a grounded route with forward held, releasing it afterwards.
///
/// The caller must already be walking-gaited; this helper only drives
/// the stick and checks the route through `walk_grounded_waypoints`.
fn walk_grounded_route(app: &mut App, waypoints: &[Vec2], min_y: f32) {
    use bevy::input::ButtonState::{Pressed, Released};

    queue_key(app, KeyCode::KeyW, "w", Pressed);
    walk_grounded_waypoints(app, waypoints, min_y);
    queue_key(app, KeyCode::KeyW, "w", Released);
    app.update();
}

fn walk_out_return_slope(app: &mut App) {
    use crate::{
        player::PLAYER_GROUND_OFFSET,
        world::training_ground::{FISSURE_RETURN_SLOPE, is_below_shelf_rim},
    };
    use bevy::input::ButtonState::{Pressed, Released};

    const MIN_FISSURE_FLOOR_Y_M: f32 = -4.2;

    let ramp_center_x = FISSURE_RETURN_SLOPE.center().x;
    queue_key(app, KeyCode::KeyW, "w", Pressed);
    walk_grounded_waypoints(
        app,
        &[
            Vec2::new(ramp_center_x, FISSURE_RETURN_SLOPE.min_z - 0.5),
            Vec2::new(ramp_center_x, FISSURE_RETURN_SLOPE.max_z + 1.0),
        ],
        MIN_FISSURE_FLOOR_Y_M,
    );
    queue_key(app, KeyCode::KeyW, "w", Released);
    app.update();
    let recovered = app.world().actor_data::<Transform>().translation;
    assert!(
        !is_below_shelf_rim(recovered - Vec3::Y * PLAYER_GROUND_OFFSET),
        "walking up the return slope must return the player to shelf height, ended at {recovered}"
    );
}

fn walk_grounded_waypoints(app: &mut App, waypoints: &[Vec2], min_y: f32) {
    const WAYPOINT_RADIUS_M: f32 = 0.65;
    const STEP_BUDGET: usize = 900;

    for &goal in waypoints {
        let mut reached = false;
        for _ in 0..STEP_BUDGET {
            let position = app.world().actor_data::<Transform>().translation;
            let delta = goal - position.xz();
            if delta.length() < WAYPOINT_RADIUS_M {
                reached = true;
                break;
            }
            app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = (-delta.x).atan2(-delta.y);
            app.update();
            let world = app.world();
            let pose = world.actor_data::<Transform>().translation;
            let player = world.actor_data::<Player>();
            assert!(
                pose.y > min_y,
                "player dropped below minimum elevation {min_y} at {pose} walking to {goal}"
            );
            assert!(
                player.grounded,
                "route to {goal} must stay grounded without jumping at {pose}"
            );
        }
        assert!(
            reached,
            "player stopped at {:?} before reaching {goal}",
            app.world().actor_data::<Transform>().translation
        );
    }
}

fn check_training_ground_clearance(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
    lamps: Query<&Name, With<PointLight>>,
) {
    use crate::{
        player::PLAYER_GROUND_OFFSET,
        route_probe::segment_samples,
        terrain::{MAX_GROUND_STEP, walkable_height},
        world::training_ground::{
            FISSURE_DEPTH_M, FISSURE_RETURN_SLOPE, NARROW_CROSSING, TRAINING_WATCH_LAMP_COUNT,
            WIDE_CROSSING, shelf_height_at_z,
        },
    };

    let watch_lamps = lamps
        .iter()
        .filter(|name| name.as_str().starts_with("Training trim watch lamp"))
        .count();
    assert_eq!(
        watch_lamps, TRAINING_WATCH_LAMP_COUNT,
        "each watch training lamp must receive a bound PointLight"
    );

    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    let lanes: &[&[(f32, f32)]] = &[
        // Straight approach from Barracks NE corner up to the narrow takeoff lip.
        &[(-5.5, -16.5), (-23.2, -16.5)],
        // Broad west landing, far-bank corridor, and eastward sprint run-up to the wide lip.
        &[
            (-27.8, -16.5),
            (-39.5, -16.5),
            (-39.5, -26.5),
            (-34.2, -26.5),
        ],
        // Broad east return landing back toward Orren.
        &[(-21.8, -26.5), (-15.5, -26.5)],
        // Walkable south return slope from catch floor back onto shelf level.
        &[(-25.5, -26.5), (-25.5, -16.5), (-25.5, -9.5)],
        // South and north bypasses around the carved fissure.
        &[(-15.5, -16.5), (-15.5, -9.5), (-39.5, -9.5), (-39.5, -16.5)],
        &[
            (-39.5, -26.5),
            (-39.5, -33.5),
            (-15.5, -33.5),
            (-15.5, -26.5),
        ],
    ];
    for lane in lanes {
        let mut previous = None;
        for &[start, end] in lane.array_windows() {
            for point in segment_samples(Vec2::from(start), Vec2::from(end), 0.50) {
                let probe = Vec3::new(point.x, 1.5, point.y);
                let floor = walkable_height(&spatial, &filter, probe, 6.0, 0.0)
                    .unwrap_or_else(|| panic!("training ground lacks floor at {point}"));
                if let Some(prev) = previous {
                    assert!(
                        f32::abs(floor - prev) < MAX_GROUND_STEP,
                        "unexpected ground step at {point} ({prev:.3} -> {floor:.3})"
                    );
                }
                let center = probe.with_y(floor + PLAYER_GROUND_OFFSET + 0.08);
                assert!(
                    spatial
                        .shape_intersections(capsule, center, Quat::IDENTITY, &filter)
                        .is_empty(),
                    "training ground lane blocked at {center}"
                );
                previous = Some(floor);
            }
        }
    }

    // Confirm no hidden shelf spans either crossing gap: downward rays must drop to the catch floor.
    for (label, crossing) in [("narrow", NARROW_CROSSING), ("wide", WIDE_CROSSING)] {
        let start = Vec2::new(crossing.gap.min_x + 0.45, crossing.centerline_z);
        let end = Vec2::new(crossing.gap.max_x - 0.45, crossing.centerline_z);
        for point in segment_samples(start, end, 0.50) {
            let probe = Vec3::new(point.x, 1.5, point.y);
            let floor = walkable_height(&spatial, &filter, probe, 6.0, 0.0)
                .unwrap_or_else(|| panic!("{label} catch floor missing at {point}"));
            let drop = shelf_height_at_z(point.y) - floor;
            assert!(
                (drop - FISSURE_DEPTH_M).abs() < 0.20,
                "{label} gap at {point} should drop {FISSURE_DEPTH_M} m to catch floor, got {drop:.3} m"
            );
        }
    }

    // Confirm no solid post or fixture intrudes into any declared takeoff, gap, landing,
    // far-bank run-up, or return-slope zone.
    const CLEARANCE_PROBE_CENTER_Y_M: f32 = 1.2;
    const CLEARANCE_PROBE_HEIGHT_M: f32 = 3.0;
    for (label, min_x, max_x, min_z, max_z) in [
        (
            "narrow takeoff zone",
            NARROW_CROSSING.takeoff.min_x,
            NARROW_CROSSING.takeoff.max_x,
            NARROW_CROSSING.takeoff.min_z,
            NARROW_CROSSING.takeoff.max_z,
        ),
        (
            "narrow gap air lane",
            NARROW_CROSSING.gap.min_x,
            NARROW_CROSSING.gap.max_x,
            NARROW_CROSSING.gap.min_z,
            NARROW_CROSSING.gap.max_z,
        ),
        (
            "narrow landing zone",
            NARROW_CROSSING.landing.min_x,
            NARROW_CROSSING.landing.max_x,
            NARROW_CROSSING.landing.min_z,
            NARROW_CROSSING.landing.max_z,
        ),
        (
            "wide takeoff zone",
            WIDE_CROSSING.takeoff.min_x,
            WIDE_CROSSING.takeoff.max_x,
            WIDE_CROSSING.takeoff.min_z,
            WIDE_CROSSING.takeoff.max_z,
        ),
        (
            "wide gap air lane",
            WIDE_CROSSING.gap.min_x,
            WIDE_CROSSING.gap.max_x,
            WIDE_CROSSING.gap.min_z,
            WIDE_CROSSING.gap.max_z,
        ),
        (
            "wide landing zone",
            WIDE_CROSSING.landing.min_x,
            WIDE_CROSSING.landing.max_x,
            WIDE_CROSSING.landing.min_z,
            WIDE_CROSSING.landing.max_z,
        ),
        (
            "far-bank route and sprint run-up",
            -42.0_f32,
            -35.0,
            -28.5,
            -16.5,
        ),
        (
            "south return slope mouth",
            FISSURE_RETURN_SLOPE.min_x,
            FISSURE_RETURN_SLOPE.max_x,
            FISSURE_RETURN_SLOPE.min_z,
            FISSURE_RETURN_SLOPE.max_z,
        ),
    ] {
        let volume = Collider::cuboid(max_x - min_x, CLEARANCE_PROBE_HEIGHT_M, max_z - min_z);
        let center = Vec3::new(
            (min_x + max_x) * 0.5,
            CLEARANCE_PROBE_CENTER_Y_M,
            (min_z + max_z) * 0.5,
        );
        assert!(
            spatial
                .shape_intersections(&volume, center, Quat::IDENTITY, &filter)
                .is_empty(),
            "a solid collider intrudes into the {label}"
        );
    }
}

#[test]
fn nemi_is_visible_from_tent_and_greets_on_exit() {
    use crate::{
        dialogue::{Dialogue, Page, Screen, Speaker},
        interaction::unobstructed,
        nemi::Nemi,
        quest::LAST_LIGHT,
    };

    let mut app = playing_game();
    // Let the starting-tent spawn settle so OpeningGreeting observes the player inside.
    app.update();

    let (player, nemi, unobstructed_view) = app
        .world_mut()
        .run_system_once(
            |spatial: SpatialQuery,
             players: Query<(Entity, &Transform), With<Player>>,
             keepers: Query<(Entity, &Speaker, &Transform), With<Nemi>>| {
                let (player, player_pose) = players.single().expect("player");
                let (nemi, speaker, nemi_pose) = keepers.single().expect("Nemi");
                let eye = player_pose.translation + Vec3::Y * INTERACT_HEIGHT;
                let delta = speaker.point(nemi_pose) - eye;
                (
                    player,
                    nemi,
                    unobstructed(&spatial, eye, delta, delta.length(), player, nemi),
                )
            },
        )
        .expect("line-of-sight check");
    assert!(
        unobstructed_view,
        "Nemi must be visible through the starting tent doorway from initial spawn"
    );
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "Nemi must not start talking while the player is still inside the tent"
    );
    let _ = player;

    // Walk straight west out through the doorway until Nemi initiates conversation.
    queue_key(
        &mut app,
        KeyCode::KeyW,
        "w",
        bevy::input::ButtonState::Pressed,
    );
    step_until(&mut app, 180, |world| {
        world.resource::<Dialogue>().is_open()
    });
    queue_key(
        &mut app,
        KeyCode::KeyW,
        "w",
        bevy::input::ButtonState::Released,
    );

    let dialogue = app.world().resource::<Dialogue>();
    assert!(
        matches!(
            dialogue.screen(),
            Some(Screen::Conversation {
                speaker,
                page: Page::Topics,
                ..
            }) if *speaker == nemi
        ),
        "opening greeting must open Nemi's topic menu"
    );
    assert_eq!(dialogue.selected_topic(), Some(LAST_LIGHT.key()));

    // Dismissing the greeting without picking a topic must not immediately reopen it.
    tap_key(&mut app, KeyCode::Escape, "");
    for _ in 0..10 {
        app.update();
    }
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "dismissing Nemi's opening greeting must not reopen it in a loop"
    );
}

#[test]
fn nemi_greeting_respects_interact_range_and_picks_eligible_topic() {
    use crate::{
        content::Items,
        dialogue::Dialogue,
        inventory::{Inventory, ItemKind},
        nemi::Nemi,
        quest::{QuestAction, QuestJournal},
    };

    let mut app = playing_game();
    // Settle inside the tent so OpeningGreeting arms.
    app.update();

    // Stepping outside between INTERACT_RANGE and the old 4.5 m radius must not
    // flash-open or consume the greeting.
    let far_exit = Vec3::new(5.5, 0.08, -4.2);
    // Nemi's feet origin is the keeper post; the probe sits beyond range.
    let far_distance = far_exit.distance(campaign_site(app.world(), WorldSite::Keeper));
    assert!(
        (INTERACT_RANGE..4.5).contains(&far_distance),
        "probe must sit between INTERACT_RANGE and 4.5 m, got {far_distance}"
    );
    place_player(&mut app, far_exit);
    for _ in 0..5 {
        app.update();
    }
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "opening greeting must not trigger beyond INTERACT_RANGE"
    );

    // Recovering the beacon core before meeting Nemi hides `last_light`;
    // the greeting must select `return_beacon_core` instead.
    let world = app.world_mut();
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
    let items = world.resource::<Items>().clone();
    let player = world.player_entity();
    assert!(
        world
            .get_mut::<Inventory>(player)
            .expect("player inventory")
            .add(ItemKind::BeaconCore, 1, &items)
    );
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(world)
        .expect("Nemi");
    let nemi_pos = world.get::<Transform>(nemi).expect("Nemi pose").translation;
    place_player(
        &mut app,
        nemi_pos + Vec3::new(2.0, crate::player::PLAYER_GROUND_OFFSET, -0.5),
    );
    for _ in 0..5 {
        app.update();
    }
    let dialogue = app.world().resource::<Dialogue>();
    assert!(
        dialogue.is_open(),
        "greeting must remain armed after leaving beyond INTERACT_RANGE"
    );
    assert_eq!(dialogue.selected_topic(), Some("return_beacon_core"));
}

/// With the talked-to-Nemi milestone already recorded — as a
/// checkpoint restored after the first conversation would carry
/// it — Nemi's opening greeting stands down instead of re-arming:
/// stepping out beside Nemi at greeting range opens nothing.
#[test]
fn nemi_greeting_stands_down_once_the_talk_fact_is_recorded() {
    use crate::{dialogue::Dialogue, nemi::Nemi};

    let mut app = playing_game();
    // Settle inside the tent so OpeningGreeting arms.
    app.update();

    app.world_mut()
        .resource_mut::<crate::quest::QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    let nemi = app
        .world_mut()
        .query_filtered::<Entity, With<Nemi>>()
        .single(app.world_mut())
        .expect("Nemi");
    let nemi_pos = app
        .world()
        .get::<Transform>(nemi)
        .expect("Nemi pose")
        .translation;
    place_player(
        &mut app,
        nemi_pos + Vec3::new(2.0, crate::player::PLAYER_GROUND_OFFSET, -0.5),
    );
    for _ in 0..10 {
        app.update();
    }
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "a recorded talked_to_nemi milestone: the greeting stands down"
    );
}

/// At a shifted Basin origin the spawn still arms the greeting from
/// inside the translated tent, a world-space wall on the sightline still
/// prevents it, and clearing the wall lets it open exactly once.
#[test]
fn nemi_greeting_triggers_once_at_a_shifted_basin_origin() {
    use crate::{
        dialogue::{Dialogue, Page, Screen},
        nemi::Nemi,
        quest::LAST_LIGHT,
    };

    let mut app = shifted_playing_game(Vec3::new(25.0, 3.0, -18.0));
    // The spawn settles inside the shifted starting tent.
    app.update();
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "Nemi must not start talking while the player is still inside the tent"
    );

    let nemi = app
        .world_mut()
        .query_filtered::<Entity, With<Nemi>>()
        .single(app.world_mut())
        .expect("Nemi");
    let nemi_pos = app
        .world()
        .get::<Transform>(nemi)
        .expect("Nemi pose")
        .translation;
    let exit_point = nemi_pos + Vec3::new(2.0, crate::player::PLAYER_GROUND_OFFSET, -0.5);
    let wall = app
        .world_mut()
        .spawn((
            Name::new("Greeting obstruction"),
            Transform::from_translation((nemi_pos + exit_point) * 0.5 + Vec3::Y * 1.25),
            Collider::cuboid(0.4, 3.0, 2.0),
            RigidBody::Static,
        ))
        .id();
    for _ in 0..5 {
        app.update();
    }
    place_player(&mut app, exit_point);
    for _ in 0..10 {
        app.update();
    }
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "world obstruction must still prevent the greeting at a shifted origin"
    );

    app.world_mut().despawn(wall);
    step_until(&mut app, 100, |world| {
        world.resource::<Dialogue>().is_open()
    });
    let dialogue = app.world().resource::<Dialogue>();
    assert!(
        matches!(
            dialogue.screen(),
            Some(Screen::Conversation {
                speaker,
                page: Page::Topics,
                ..
            }) if *speaker == nemi
        ),
        "opening greeting must open Nemi's topic menu at a shifted origin"
    );
    assert_eq!(dialogue.selected_topic(), Some(LAST_LIGHT.key()));

    tap_key(&mut app, KeyCode::Escape, "");
    for _ in 0..10 {
        app.update();
    }
    assert!(
        !app.world().resource::<Dialogue>().is_open(),
        "the greeting must trigger only once at a shifted origin"
    );
}
