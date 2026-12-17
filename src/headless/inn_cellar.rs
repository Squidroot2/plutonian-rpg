//! Headless geometry, collision, cover, and walkability checks for `inn_cellar_collision.glb`.

use super::*;
use crate::{
    crossing::{INN_CELLAR_HATCH, INN_CELLAR_HATCH_RETURN},
    dialogue::{Dialogue, DialogueCatalog},
    dungeon::UseDungeonTarget,
    inn_cellar::{
        CHARGER_ANCHOR_LOCAL, HATCH_EXIT_LOCAL, HATCH_LANDING_LOCAL, INN_CELLAR_COLLISION_MODEL,
        LOWER_FLOOR_Y_LOCAL, MIXED_CHARGER_ANCHOR_LOCAL, MIXED_FIGHT_CENTER_LOCAL,
        MIXED_ROACH_ANCHOR_LOCAL, MIXED_SPITTER_ANCHOR_LOCAL, ORIGIN, SPITTER_ANCHOR_LOCAL,
        UPPER_FLOOR_Y_LOCAL,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby},
    inventory::Pickup,
    player::{PLAYER_GROUND_OFFSET, in_recovery_bounds},
    roach,
    route_probe::{check_route, segment_samples},
    save::RespawnClock,
    terrain::{MAX_GROUND_STEP, walkable_height},
};
use avian3d::prelude::{
    ColliderConstructor, ColliderConstructorHierarchy, ColliderConstructorHierarchyReady, RigidBody,
};
use bevy::{ecs::system::RunSystemOnce, gltf::Gltf};

const GROUND_TOLERANCE_M: f32 = 0.06;
const SPIT_RAY_HEIGHTS_M: [f32; 2] = [0.75, 1.35];

#[derive(Component)]
struct PendingCellarCollision;

fn load_cellar_collision_into_world(app: &mut App) {
    let handle: Handle<Gltf> = app
        .world()
        .resource::<AssetServer>()
        .load(INN_CELLAR_COLLISION_MODEL);
    step_until(app, 2_000, |world| {
        world.resource::<Assets<Gltf>>().get(&handle).is_some()
    });
    let scene = app
        .world()
        .resource::<Assets<Gltf>>()
        .get(&handle)
        .expect("inn_cellar_collision.glb must load")
        .scenes
        .first()
        .expect("inn_cellar_collision.glb must contain Scene0")
        .clone();
    let entity = app
        .world_mut()
        .spawn((
            PendingCellarCollision,
            WorldAssetRoot(scene),
            Transform::from_translation(ORIGIN),
            RigidBody::Static,
            ColliderConstructorHierarchy::new(ColliderConstructor::TrimeshFromMesh),
        ))
        .observe(
            |event: On<ColliderConstructorHierarchyReady>, mut commands: Commands| {
                commands
                    .entity(event.entity)
                    .try_remove::<PendingCellarCollision>();
            },
        )
        .id();
    step_until(app, 2_000, |world| {
        world.get::<PendingCellarCollision>(entity).is_none()
    });
}

fn assert_anchors_and_recovery_bounds(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
) {
    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    let exit_world = ORIGIN + HATCH_EXIT_LOCAL;
    assert!(
        (exit_world.xz() - INN_CELLAR_HATCH.xz()).length() < GROUND_TOLERANCE_M,
        "cellar hatch exit {exit_world} must align horizontally beneath INN_CELLAR_HATCH {INN_CELLAR_HATCH}"
    );
    let anchors = [
        (
            "hatch landing",
            HATCH_LANDING_LOCAL,
            UPPER_FLOOR_Y_LOCAL,
            false,
        ),
        ("hatch exit", HATCH_EXIT_LOCAL, UPPER_FLOOR_Y_LOCAL, false),
        ("charger", CHARGER_ANCHOR_LOCAL, LOWER_FLOOR_Y_LOCAL, true),
        ("spitter", SPITTER_ANCHOR_LOCAL, LOWER_FLOOR_Y_LOCAL, true),
        (
            "mixed fight center",
            MIXED_FIGHT_CENTER_LOCAL,
            LOWER_FLOOR_Y_LOCAL,
            false,
        ),
        (
            "mixed charger",
            MIXED_CHARGER_ANCHOR_LOCAL,
            LOWER_FLOOR_Y_LOCAL,
            true,
        ),
        (
            "mixed spitter",
            MIXED_SPITTER_ANCHOR_LOCAL,
            LOWER_FLOOR_Y_LOCAL,
            true,
        ),
        (
            "mixed roach",
            MIXED_ROACH_ANCHOR_LOCAL,
            LOWER_FLOOR_Y_LOCAL,
            true,
        ),
    ];
    let roach_collider = roach::collider();
    let roach_orientations = [
        Quat::IDENTITY,
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    ];
    for (label, local, expected_y, is_enemy) in anchors {
        let world_pos = ORIGIN + local;
        assert!(
            in_recovery_bounds(WorldLayout::Campaign, world_pos + Vec3::Y),
            "{label} anchor {world_pos} must stay inside Campaign recovery bounds"
        );
        let probe = world_pos + Vec3::Y * 2.4;
        let feet = walkable_height(&spatial, &filter, probe, 4.0, 0.0)
            .unwrap_or_else(|| panic!("{label} anchor has no walkable ground below {probe}"));
        assert!(
            (feet - (ORIGIN.y + expected_y)).abs() < GROUND_TOLERANCE_M,
            "{label} floor height {feet} must match {}",
            ORIGIN.y + expected_y
        );
        let center = world_pos.with_y(feet + PLAYER_GROUND_OFFSET + 0.10);
        assert!(
            spatial
                .shape_intersections(capsule, center, Quat::IDENTITY, &filter)
                .is_empty(),
            "{label} anchor must have unobstructed player capsule clearance at {center}"
        );
        if is_enemy {
            let roach_origin = world_pos.with_y(feet + roach::GROUND_OFFSET + 0.05);
            for orientation in roach_orientations {
                assert!(
                    spatial
                        .shape_intersections(&roach_collider, roach_origin, orientation, &filter)
                        .is_empty(),
                    "{label} anchor must clear the roach collider footprint at {roach_origin}"
                );
            }
        }
    }
}

fn assert_ramp_and_walkable_routes(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<Player>>,
) {
    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);

    // Upper vestibule route around hatch landing and exit.
    let upper_y = ORIGIN.y + UPPER_FLOOR_Y_LOCAL;
    let upper_route = [
        (ORIGIN.x, ORIGIN.z + 2.2),
        (ORIGIN.x, ORIGIN.z),
        (ORIGIN.x, ORIGIN.z - 2.0),
    ];
    check_route(
        &spatial,
        &filter,
        capsule,
        &upper_route,
        upper_y,
        GROUND_TOLERANCE_M,
    );

    // Smooth descent ramp from z = -2.0 (y = 0.0) down to z = -6.5 (y = -1.2), checked in both directions.
    let lower_y = ORIGIN.y + LOWER_FLOOR_Y_LOCAL;
    let ramp_top = Vec2::new(ORIGIN.x, ORIGIN.z - 2.0);
    let ramp_bottom = Vec2::new(ORIGIN.x, ORIGIN.z - 6.5);
    for (label, start, end, start_y, end_y) in [
        ("descending", ramp_top, ramp_bottom, upper_y, lower_y),
        ("ascending", ramp_bottom, ramp_top, lower_y, upper_y),
    ] {
        let mut prev_y = start_y;
        for sample in segment_samples(start, end, 0.35) {
            let probe = Vec3::new(sample.x, prev_y + 2.2, sample.y);
            let feet = walkable_height(&spatial, &filter, probe, 4.5, 0.0)
                .unwrap_or_else(|| panic!("descent ramp missing ground ({label}) at {sample}"));
            assert!(
                (feet - prev_y).abs() <= MAX_GROUND_STEP,
                "ramp step {} exceeds MAX_GROUND_STEP ({label}) at {sample}",
                (feet - prev_y).abs()
            );
            let center = Vec3::new(sample.x, feet + PLAYER_GROUND_OFFSET + 0.10, sample.y);
            assert!(
                spatial
                    .shape_intersections(capsule, center, Quat::IDENTITY, &filter)
                    .is_empty(),
                "descent ramp blocked ({label}) at {center}"
            );
            prev_y = feet;
        }
        assert!(
            (prev_y - end_y).abs() < GROUND_TOLERANCE_M,
            "descent ramp ({label}) must reach target height {end_y}, got {prev_y}"
        );
    }

    // Lower route: straight charge lane -> S-weave through cold storage fins -> mixed-fight vault & flanks.
    let lower_route = [
        (ORIGIN.x, ORIGIN.z - 6.5),
        (ORIGIN.x, ORIGIN.z - 15.0),
        (ORIGIN.x, ORIGIN.z - 17.5),
        (ORIGIN.x + 1.8, ORIGIN.z - 19.8),
        (ORIGIN.x - 1.8, ORIGIN.z - 22.2),
        (ORIGIN.x + 1.8, ORIGIN.z - 24.6),
        (ORIGIN.x, ORIGIN.z - 26.5),
        (ORIGIN.x, ORIGIN.z - 31.5),
        (ORIGIN.x, ORIGIN.z - 33.5),
        (ORIGIN.x - 5.2, ORIGIN.z - 33.5),
        (ORIGIN.x - 5.2, ORIGIN.z - 28.0),
        (ORIGIN.x, ORIGIN.z - 28.0),
        (ORIGIN.x + 5.2, ORIGIN.z - 28.0),
        (ORIGIN.x + 5.2, ORIGIN.z - 33.5),
        (ORIGIN.x, ORIGIN.z - 33.5),
    ];
    check_route(
        &spatial,
        &filter,
        capsule,
        &lower_route,
        lower_y,
        GROUND_TOLERANCE_M,
    );
}

fn assert_charge_lane_and_cover_blocking(
    spatial: SpatialQuery,
    player: Single<Entity, With<Player>>,
) {
    let filter = SpatialQueryFilter::from_excluded_entities([*player]);
    let lower_y = ORIGIN.y + LOWER_FLOOR_Y_LOCAL;

    // Straight charge lane must be unobstructed from ramp foot to Charger anchor.
    let lane_start = ORIGIN + Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL + 0.9, -6.8);
    let lane_end = ORIGIN + CHARGER_ANCHOR_LOCAL + Vec3::Y * 0.9;
    let lane_delta = lane_end - lane_start;
    let lane_dir = Dir3::new(lane_delta).expect("charge lane has nonzero length");
    assert!(
        spatial
            .cast_ray(lane_start, lane_dir, lane_delta.length(), true, &filter)
            .is_none(),
        "straight charge lane must have an unobstructed rush line"
    );

    // Every substantial cover fin and vault bulkhead must block horizontal spit rays.
    let cover_rays = [
        ("Cold fin west-south", -2.2, -18.2, -21.2),
        ("Cold fin east-mid", 2.3, -20.8, -23.8),
        ("Cold fin west-north", -2.5, -23.2, -26.0),
        ("Vault cover west", -3.0, -29.2, -32.8),
        ("Vault cover east", 3.2, -27.8, -31.2),
    ];
    for (label, local_x, z_from, z_to) in cover_rays {
        for height in SPIT_RAY_HEIGHTS_M {
            let from = Vec3::new(ORIGIN.x + local_x, lower_y + height, ORIGIN.z + z_from);
            let to = Vec3::new(ORIGIN.x + local_x, lower_y + height, ORIGIN.z + z_to);
            let delta = to - from;
            let dir = Dir3::new(delta).expect("cover ray has nonzero length");
            assert!(
                spatial
                    .cast_ray(from, dir, delta.length(), true, &filter)
                    .is_some(),
                "{label} must block spit ray at height +{height} m"
            );
        }
    }
}

const GROUND_TOLERANCE_M_TRANSFER: f32 = 0.15;

fn hud_region_label(app: &mut App) -> String {
    let world = app.world_mut();
    world
        .query_filtered::<&Text, With<crate::ui::RegionText>>()
        .single(world)
        .expect("HUD region label")
        .0
        .clone()
}

fn earned_xp(world: &World) -> u64 {
    crate::experience::test_support::earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    )
}

/// The end state of the living keeper's handover: the single key in the
/// player's bag and the shared issuance fact recorded, with no other
/// quest progress. The handover operation itself is pinned in
/// `crossing::caravan` tests; the hatch gate below reads only the bag.
fn issue_key_by_handover(app: &mut App) {
    let world = app.world_mut();
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::CellarKey,
        1,
        crate::content::test_items()
    ));
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::ReceivedCellarKey);
}

fn assert_hatch_prompt(app: &mut App) {
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::InnCellarEntrance))
    );
}

fn descend_into_inn_cellar(app: &mut App) {
    super::outpost::place_player(
        app,
        INN_CELLAR_HATCH_RETURN + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert_hatch_prompt(app);
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, Area::InnCellar);
}

fn climb_out_of_inn_cellar(app: &mut App) {
    // Stand on the exit anchor itself so no nearby loose pickup can win
    // the interaction scan over the return hatch.
    super::outpost::place_player(
        app,
        ORIGIN + HATCH_EXIT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::InnCellarExit))
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, Area::Surface);
}

fn assert_cellar_landing(app: &App) {
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, Area::InnCellar);
    assert_eq!(world.resource::<crate::camera::Orbit>().yaw, 0.0);
    assert_eq!(
        world.resource::<crate::camera::Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    let landing = world.actor_data::<Transform>().translation;
    let expected = ORIGIN + HATCH_LANDING_LOCAL;
    assert!(
        landing.xz().distance(expected.xz()) < GROUND_TOLERANCE_M_TRANSFER,
        "cellar landing {landing} must match hatch landing {expected}"
    );
    assert!((landing.y - (expected.y + PLAYER_GROUND_OFFSET)).abs() < GROUND_TOLERANCE_M_TRANSFER);
}

fn assert_surface_return_landing(app: &App) {
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, Area::Surface);
    assert_eq!(world.resource::<crate::camera::Orbit>().yaw, 0.0);
    assert_eq!(
        world.resource::<crate::camera::Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    let landing = world.actor_data::<Transform>().translation;
    assert!(
        landing.xz().distance(INN_CELLAR_HATCH_RETURN.xz()) < GROUND_TOLERANCE_M_TRANSFER,
        "return landing {landing} must sit by the storeroom hatch {INN_CELLAR_HATCH_RETURN}"
    );
}

fn assert_locked_hatch_notice(app: &App) {
    let world = app.world();
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(
            world
                .resource::<DialogueCatalog>()
                .notice_text(crate::inn_cellar::LOCKED_HATCH)
        ),
    );
    assert_eq!(
        world.actor_data::<Player>().area,
        Area::Surface,
        "a locked attempt must stay on the Surface"
    );
    assert!(
        !world.resource::<crate::world::transfer::Transfer>().busy(),
        "a locked attempt must not start a transfer"
    );
}

#[test]
fn inn_cellar_locked_hatch_handover_key_and_repeated_round_trips() {
    let mut app = playing_game();
    let xp_before = earned_xp(app.world());
    {
        let world = app.world_mut();
        assert!(
            world
                .query::<&DungeonTarget>()
                .iter(world)
                .any(|target| *target == DungeonTarget::InnCellarEntrance),
            "surface cellar hatch must be published in normal Outpost runs"
        );
    }

    // Without the key the hatch is locked, before any cellar job acceptance:
    // nothing has been issued and no quest progress exists to consult.
    super::outpost::place_player(
        &mut app,
        INN_CELLAR_HATCH_RETURN + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert_hatch_prompt(&mut app);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReceivedCellarKey)
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_locked_hatch_notice(&app);
    assert_eq!(earned_xp(app.world()), xp_before);
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        !world.resource::<Dialogue>().is_open()
    });

    // A wrong-area trigger must not transfer or record anything.
    app.world_mut()
        .trigger(UseDungeonTarget(Entity::PLACEHOLDER));
    app.update();
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    assert!(
        !app.world()
            .resource::<crate::world::transfer::Transfer>()
            .busy()
    );

    // The handover-issued key opens the hatch.
    issue_key_by_handover(&mut app);
    descend_into_inn_cellar(&mut app);
    assert_cellar_landing(&app);
    assert_eq!(hud_region_label(&mut app), "THE INN CELLAR");
    assert_eq!(earned_xp(app.world()), xp_before);
    assert!(
        !app.world()
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&crate::content::ContentId::new("inn")),
        "entering the cellar must not discover the Surface inn location"
    );
    {
        let world = app.world_mut();
        assert!(
            world
                .query::<&DungeonTarget>()
                .iter(world)
                .any(|target| *target == DungeonTarget::InnCellarExit),
            "cellar return hatch must exist inside the cellar"
        );
    }

    // The way back always works and lands by the storeroom hatch.
    climb_out_of_inn_cellar(&mut app);
    assert_surface_return_landing(&app);
    assert_eq!(earned_xp(app.world()), xp_before);

    // A stale exit trigger from the previous visit must not act on the Surface.
    let stale_exit = {
        let world = app.world_mut();
        world
            .query::<(Entity, &DungeonTarget)>()
            .iter(world)
            .find_map(|(entity, target)| {
                (*target == DungeonTarget::InnCellarExit).then_some(entity)
            })
    };
    if let Some(stale_exit) = stale_exit {
        app.world_mut().trigger(UseDungeonTarget(stale_exit));
        app.update();
        assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    }

    // Repeated round trips land at the same safe spots.
    descend_into_inn_cellar(&mut app);
    assert_cellar_landing(&app);
    climb_out_of_inn_cellar(&mut app);
    assert_surface_return_landing(&app);
    assert_eq!(earned_xp(app.world()), xp_before);
}

fn find_innkeeper(world: &mut World) -> Entity {
    world
        .query::<(Entity, &crate::content::NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == crate::content::NpcId::Innkeeper).then_some(entity))
        .expect("shipped innkeeper")
}

fn loot_cellar_key_from_keeper_corpse(app: &mut App) {
    let keeper = find_innkeeper(app.world_mut());
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target: keeper,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 60, |world| {
        world.get::<CorpseLoot>(keeper).is_some_and(|loot| {
            loot.stacks
                .iter()
                .any(|stack| stack.item == ItemKind::CellarKey)
        })
    });
    let corpse_pos = app
        .world()
        .get::<Transform>(keeper)
        .expect("keeper corpse pose")
        .translation;
    super::outpost::place_player(app, corpse_pos + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 1.4));
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Corpse)
    );
    tap_key(app, KeyCode::KeyE, "e");
    use crate::ui::loot_ui::LootAction;
    let button = app
        .world_mut()
        .query::<(Entity, &LootAction)>()
        .iter(app.world())
        .find(|(_, action)| **action == LootAction::Take(0))
        .expect("corpse loot take button")
        .0;
    app.world_mut().trigger(crate::interaction::pointer_click(
        button,
        Entity::PLACEHOLDER,
        Entity::PLACEHOLDER,
    ));
    tap_key(app, KeyCode::Escape, "");
}

#[test]
fn inn_cellar_key_from_keeper_corpse_opens_hatch_without_handover() {
    let mut app = playing_game();
    loot_cellar_key_from_keeper_corpse(&mut app);
    let world = app.world();
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::CellarKey),
        1
    );
    assert!(
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReceivedCellarKey),
        "corpse loot records the shared issuance fact"
    );

    // No cellar job has been accepted; possession alone opens the hatch.
    let xp_before = earned_xp(world);
    descend_into_inn_cellar(&mut app);
    assert_cellar_landing(&app);
    climb_out_of_inn_cellar(&mut app);
    assert_surface_return_landing(&app);
    assert_eq!(earned_xp(app.world()), xp_before);
}

fn drop_loose_pickup(app: &mut App, stack: Pickup, local: Vec3) -> Entity {
    let world = app.world_mut();
    let scene = crate::inventory::pickup_scene(
        world.resource::<crate::loading::GameAssets>(),
        world.resource::<Assets<Gltf>>(),
        stack.item,
    );
    let entity = crate::inventory::spawn_pickup_with_scene(
        &mut world.commands(),
        scene,
        "Cellar test drop".into(),
        stack,
        Area::InnCellar,
        ORIGIN + local,
    );
    world.flush();
    entity
}

fn cellar_pickups(app: &mut App, stack: Pickup) -> usize {
    let world = app.world_mut();
    world
        .query::<(&Pickup, &Transform)>()
        .iter(world)
        .filter(|(held, pose)| {
            **held == stack
                && pose.translation.xz() == (ORIGIN + HATCH_LANDING_LOCAL + Vec3::X).xz()
        })
        .count()
}

fn assert_checkpoint_keeps_cellar_pickup(app: &App, stack: Pickup) {
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed checkpoint");
    assert_eq!(
        checkpoint
            .pickups
            .iter()
            .filter(|pickup| pickup.stack == stack && pickup.area == Area::InnCellar)
            .count(),
        1,
        "the absent cellar pickup merges into the bed checkpoint"
    );
}

#[test]
fn inn_cellar_absent_pickup_survives_bed_checkpoint_and_death_rollback() {
    let mut app = playing_game();
    issue_key_by_handover(&mut app);
    descend_into_inn_cellar(&mut app);

    let kept = Pickup {
        item: ItemKind::Battery,
        quantity: 3,
    };
    let kept_entity = drop_loose_pickup(&mut app, kept, HATCH_LANDING_LOCAL + Vec3::X);
    climb_out_of_inn_cellar(&mut app);
    assert!(
        app.world().get_entity(kept_entity).is_err(),
        "the cellar pickup must leave with its Area"
    );
    assert_resident(app.world_mut(), Area::Surface);

    // A bed save while the cellar is absent records its loose pickup and clock.
    app.world_mut()
        .actor_data_mut::<crate::player::PlayerName>()
        .0 = "Cellar Checkpoint".into();
    let tent = tent_bed(app.world_mut());
    app.world_mut().write_message(SaveAtBed(tent));
    app.update();
    assert_checkpoint_keeps_cellar_pickup(&app, kept);
    assert_eq!(
        app.world()
            .resource::<RespawnClock>()
            .last_kill(Area::InnCellar),
        None
    );

    // Re-entry restores the recorded stack exactly once.
    descend_into_inn_cellar(&mut app);
    assert_eq!(cellar_pickups(&mut app, kept), 1);

    // A second drop after the checkpoint is live-only: death rolls it back,
    // while the checkpointed stack survives the reload.
    let dropped = Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    };
    drop_loose_pickup(&mut app, dropped, HATCH_LANDING_LOCAL + Vec3::X);
    climb_out_of_inn_cellar(&mut app);
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    load_session(&mut app);
    assert_resident(app.world_mut(), Area::Surface);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey),
        1,
        "the checkpointed key survives death rollback"
    );

    descend_into_inn_cellar(&mut app);
    assert_eq!(
        cellar_pickups(&mut app, kept),
        1,
        "checkpointed stack restores once"
    );
    {
        let world = app.world_mut();
        assert_eq!(
            world
                .query::<&Pickup>()
                .iter(world)
                .filter(|stack| **stack == dropped)
                .count(),
            0,
            "the post-checkpoint drop rolls back with the checkpoint"
        );
    }
}

#[test]
fn inn_cellar_collision_routes_and_cover() {
    let mut app = playing_game();
    load_cellar_collision_into_world(&mut app);
    app.world_mut()
        .run_system_once(assert_anchors_and_recovery_bounds)
        .expect("inn cellar anchor checks must run");
    app.world_mut()
        .run_system_once(assert_ramp_and_walkable_routes)
        .expect("inn cellar route checks must run");
    app.world_mut()
        .run_system_once(assert_charge_lane_and_cover_blocking)
        .expect("inn cellar cover checks must run");
}
