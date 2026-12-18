use super::{playing_game, queue_key, sprint_to_waypoint, step_until, tap_key};
use crate::{
    GameState,
    combat::Hit,
    content::Placements,
    guard::{GuardPost, OutpostSecurity},
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, InteractionTarget, Nearby, pointer_click},
    inventory::{Inventory, ItemKind},
    loading::PendingScene,
    player::{Player, PlayerWorldExt},
    quest::{QuestAction, QuestJournal},
    storage::{ChestId, ChestStorage, RACK_POSITION, RackDisplay, WeaponRack, WeaponRackStorage},
    ui::storage_ui::{StorageAction, StorageSide, TransferAmount},
    world::WorldLayout,
    worm::{GROUND_OFFSET, Worm},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use std::{collections::BTreeMap, time::Duration};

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
        transfer(&mut app, StorageSide::Chest, item);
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
        transfer(&mut app, StorageSide::Backpack, item);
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
    place_player(&mut app, RACK_POSITION + Vec3::new(0.0, 0.15, -0.8));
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
        transfer(&mut app, StorageSide::Backpack, item);
    }
    step_until(&mut app, 100, |world| {
        rack_displays(world, rack) == [(0, ItemKind::FieldSpear), (1, ItemKind::Trident)]
    });
    transfer(&mut app, StorageSide::Chest, ItemKind::FieldSpear);
    app.update();
    assert_eq!(
        rack_displays(app.world_mut(), rack),
        [(1, ItemKind::Trident)]
    );
    assert_eq!(
        app.world().resource::<WeaponRackStorage>().slots,
        [None, Some(ItemKind::Trident)]
    );
}

fn transfer(app: &mut App, side: StorageSide, item: ItemKind) {
    let world = app.world_mut();
    let button = world
        .query::<(Entity, &StorageAction)>()
        .iter(world)
        .find(|(_, action)| {
            matches!(action, StorageAction::Transfer(row, TransferAmount::One) if row.side() == side && row.item() == item)
        })
        .expect("storage transfer button")
        .0;
    world.trigger(pointer_click(
        button,
        Entity::PLACEHOLDER,
        Entity::PLACEHOLDER,
    ));
    world.flush();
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

#[test]
fn sprinting_and_jumping_into_the_sealed_gate_stays_on_the_shelf() {
    use bevy::input::ButtonState::{Pressed, Released};

    const GATE_FACE_Z: f32 = 26.65;
    const GATE_STOP_Z: f32 = GATE_FACE_Z - crate::player::PLAYER_COLLIDER_RADIUS;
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

    // The central route from the south trail reaches the plinth front, west
    // of the cavern worm's perch, and the core can be taken there.
    place_player(&mut app, Vec3::new(0.0, 1.6, -96.0));
    queue_key(&mut app, KeyCode::ShiftLeft, "", Pressed);
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    for waypoint in [
        Vec2::new(-1.5, -104.0),
        Vec2::new(-1.5, -112.0),
        Vec2::new(-0.5, -118.0),
        Vec2::new(0.0, -120.2),
    ] {
        sprint_to_waypoint(&mut app, waypoint, 0.45, 0.0);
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
/// the probe lines (apron face near x=5.0 at its centre z=-116.2, east wall
/// inner face near x=6.7 at z=-115, capsule radius off each), wide enough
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
    const APRON_STOP_MIN_X_M: f32 = 4.3;
    const APRON_STOP_MAX_X_M: f32 = 5.3;
    const WALL_STOP_MIN_X_M: f32 = 6.0;
    const WALL_STOP_MAX_X_M: f32 = 6.7;
    for (prefix, start_z, min_x, max_x) in [
        (
            "Cavern apron",
            -116.2,
            APRON_STOP_MIN_X_M,
            APRON_STOP_MAX_X_M,
        ),
        (
            "Cavern wall east",
            -115.0,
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
            Vec3::new(3.4, 1.7, start_z),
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
    let keeper = WorldLayout::Campaign.keeper();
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
    assert!(app.world().resource::<OutpostSecurity>().hostile);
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
    assert_eq!(guards.len(), 2);
    let placements = world.resource::<Placements>();
    assert!(
        guards.iter().all(|&(post, position)| {
            let home = placements.guard_post(post).home();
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
            let home = entry.home();
            assert!(pose.translation.xz().distance(home.translation.xz()) < 0.05);
            assert!(pose.rotation.angle_between(home.rotation).abs() < 0.01);
            assert_eq!(speaker.profile, entry.npc().key());
            assert_eq!(
                speaker.point(pose),
                pose.translation + Vec3::Y * entry.interaction_height_m
            );
            let (_, _, authored_gear) = world
                .resource::<Npcs>()
                .loadout(entry.npc(), world.resource::<Items>());
            assert_eq!(
                equipment.get(EquipmentSlot::MainHand),
                authored_gear.get(EquipmentSlot::MainHand)
            );
            (entity, home)
        })
        .collect();
    assert_eq!(guards.len(), 2);

    let keeper = WorldLayout::Campaign.keeper();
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
        world.resource::<OutpostSecurity>().hostile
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

#[test]
fn waystones_block_the_player_capsule_from_four_sides() {
    playing_game()
        .world_mut()
        .run_system_once(check_pillars)
        .expect("shipped Waystones must be ready to probe");
}

fn check_pillars(
    nodes: Query<(&Name, &GlobalTransform)>,
    parents: Query<&ChildOf>,
    colliders: Query<Entity, With<Collider>>,
    capsule: Single<&Collider, With<Player>>,
    mover: MoveAndSlide,
) {
    let pillars: BTreeMap<_, _> = nodes
        .iter()
        .filter(|(name, _)| {
            name.as_str().starts_with("Waystone") && !name.as_str().starts_with("Waystone lamp")
        })
        .map(|(name, transform)| (name.as_str(), transform.translation()))
        .collect();
    assert!(!pillars.is_empty(), "the trail must have Waystones");
    for (name, center) in pillars {
        // Isolate each pillar so a nearby wall cannot mask missing collision.
        let filter =
            SpatialQueryFilter::from_excluded_entities(colliders.iter().filter(|entity| {
                !std::iter::once(*entity)
                    .chain(parents.iter_ancestors(*entity))
                    .any(|ancestor| {
                        nodes
                            .get(ancestor)
                            .is_ok_and(|(node, _)| node.as_str() == name)
                    })
            }));
        for side in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let start = center + side * 2.0 - Vec3::Y * 0.455;
            let output = mover.move_and_slide(
                *capsule,
                start,
                Quat::IDENTITY,
                -side * 5.0,
                Duration::from_secs(1),
                &MoveAndSlideConfig::default(),
                &filter,
                |_| MoveAndSlideHitResponse::Accept,
            );
            let gap = (output.position - center).dot(side);
            assert!(
                (0.5..1.0).contains(&gap),
                "{name}: capsule must stop at the pillar from {side:?}; final gap {gap}"
            );
        }
    }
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
    super::use_dungeon(&mut app, crate::dungeon::DungeonTarget::Hatch);
    super::wait_for_transfer(&mut app, crate::world::Area::OldRelay);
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
        let lane = Vec3::new(0.0, origin.y, pose.translation.z + 2.0);
        assert!(
            spatial
                .cast_ray(lane, Dir3::NEG_Z, 4.0, true, &SpatialQueryFilter::default())
                .is_none(),
            "{key} must leave the central route clear"
        );
    }
}

#[test]
fn watch_training_ground_approach_and_bypasses_are_walkable_without_jumping() {
    use bevy::input::ButtonState::{Pressed, Released};

    let mut app = playing_game();
    app.world_mut()
        .run_system_once(check_training_ground_clearance)
        .expect("training ground collision and lights must be ready");

    // Walk from the practice dummy past Orren, around the Barracks north flank,
    // straight across the reserved training site, along the far bank, and back to Orren.
    place_player(&mut app, Vec3::new(4.2, 0.2, 8.8));
    queue_key(&mut app, KeyCode::KeyW, "w", Pressed);
    walk_grounded_waypoints(
        &mut app,
        &[
            Vec2::new(1.5, -1.0),
            Vec2::new(-2.8, -11.5),
            Vec2::new(-5.5, -16.5),
            Vec2::new(-22.5, -16.5),
            Vec2::new(-39.5, -16.5),
            Vec2::new(-39.5, -26.5),
            Vec2::new(-18.0, -26.5),
            Vec2::new(-11.0, -19.0),
            Vec2::new(-3.2, -12.0),
        ],
    );

    // Walk both the south bypass (behind the Barracks) and north bypass without jumping.
    walk_grounded_waypoints(
        &mut app,
        &[
            Vec2::new(-15.5, -16.5),
            Vec2::new(-15.5, -9.5),
            Vec2::new(-39.5, -9.5),
            Vec2::new(-39.5, -33.5),
            Vec2::new(-15.5, -33.5),
            Vec2::new(-15.5, -16.5),
            Vec2::new(-3.2, -10.15),
            Vec2::new(-9.5, -10.15),
        ],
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
        let approach = entry.home().translation + Vec3::new(1.2, 0.2, 0.0);
        place_player(&mut app, approach);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((guard, InteractionTarget::Talk)),
            "{post:?} guard outside the Barracks must remain directly reachable"
        );
    }
}

fn walk_grounded_waypoints(app: &mut App, waypoints: &[Vec2]) {
    const WAYPOINT_RADIUS_M: f32 = 0.65;
    const STEP_BUDGET: usize = 900;
    const MIN_SHELF_Y_M: f32 = -1.2;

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
                pose.y > MIN_SHELF_Y_M,
                "player dropped below shelf at {pose} walking to {goal}"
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
    };

    const EXPECTED_WATCH_LAMPS: usize = 5;
    let watch_lamps = lamps
        .iter()
        .filter(|name| name.as_str().starts_with("Training trim watch lamp"))
        .count();
    assert_eq!(
        watch_lamps, EXPECTED_WATCH_LAMPS,
        "each watch training lamp must receive a bound PointLight"
    );

    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    let lanes: &[&[(f32, f32)]] = &[
        // Straight approach from Barracks NE corner through narrow crossing to far bank.
        &[(-5.5, -16.5), (-22.5, -16.5), (-39.5, -16.5)],
        // Far bank corridor and eastward sprint run-up through wide crossing to return landing.
        &[(-39.5, -15.5), (-39.5, -26.5), (-16.0, -26.5)],
        // South and north bypasses around the reserved fissure envelope.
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
                let floor = walkable_height(&spatial, &filter, probe, 4.0, 0.0)
                    .unwrap_or_else(|| panic!("training ground lacks floor at {point}"));
                if let Some(prev) = previous {
                    assert!(
                        f32::abs(floor - prev) < MAX_GROUND_STEP,
                        "unexpected ground step at {point}"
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

    // Confirm no solid collider intrudes into the documented crossing reserve,
    // broad landings, or far-bank sprint run-up envelopes.
    const RESERVE_PROBE_CENTER_Y_M: f32 = 1.2;
    const RESERVE_PROBE_HEIGHT_M: f32 = 3.0;
    for (label, min_x, max_x, min_z, max_z) in [
        ("reserved fissure corridor", -34.5_f32, -21.5, -30.5, -12.5),
        ("broad west landing", -43.5, -28.0, -19.5, -13.5),
        (
            "far-bank route and sprint run-up",
            -43.5,
            -34.0,
            -29.5,
            -16.5,
        ),
        ("broad east return landing", -21.5, -12.5, -30.5, -22.5),
    ] {
        let volume = Collider::cuboid(max_x - min_x, RESERVE_PROBE_HEIGHT_M, max_z - min_z);
        let center = Vec3::new(
            (min_x + max_x) * 0.5,
            RESERVE_PROBE_CENTER_Y_M,
            (min_z + max_z) * 0.5,
        );
        assert!(
            spatial
                .shape_intersections(&volume, center, Quat::IDENTITY, &filter)
                .is_empty(),
            "a solid collider intrudes into the documented {label}"
        );
    }
}
