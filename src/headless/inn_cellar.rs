//! Headless geometry, collision, cover, and walkability checks for `inn_cellar_collision.glb`.

use super::*;
use crate::{
    charger_roach::{self, ChargerPhase, ChargerPursuit, ChargerRoach},
    content::{ContentId, EnemyArchetype, Placements, enemy_body},
    dialogue::{Dialogue, DialogueCatalog},
    dungeon::UseDungeonTarget,
    enemy::{EncounterClass, Enemy, EnemyPose, MeleePhase, MeleePursuit},
    inn_cellar::{
        CHARGER_ANCHOR_LOCAL, HATCH_EXIT_LOCAL, HATCH_LANDING_LOCAL, INN_CELLAR_COLLISION_MODEL,
        LOWER_FLOOR_Y_LOCAL, MIXED_CHARGER_ANCHOR_LOCAL, MIXED_FIGHT_CENTER_LOCAL,
        MIXED_ROACH_ANCHOR_LOCAL, MIXED_SPITTER_ANCHOR_LOCAL, SPITTER_ANCHOR_LOCAL,
        UPPER_FLOOR_Y_LOCAL,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby},
    inventory::Pickup,
    player::PLAYER_GROUND_OFFSET,
    roach::{self, Roach},
    route_probe::{check_route, segment_samples},
    save::{RESPAWN_DAYS, RenewArea, RespawnClock, SaveSlot},
    spitter_roach::{self, SpitterPhase, SpitterPursuit, SpitterRoach},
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
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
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
            Transform::from_translation(origin),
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
    areas: Res<crate::content::Areas>,
) {
    let origin = crate::content::world_point(&areas, AreaId::InnCellar, Vec3::ZERO);
    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    let exit_world = origin + HATCH_EXIT_LOCAL;
    let hatch = areas
        .transition_ends_in(AreaId::NivalisBasin)
        .find(|(end, _)| end.portal.as_str() == "inn_cellar_entrance")
        .map(|(_, anchor)| Vec3::from_array(anchor))
        .expect("the Basin must have an inn_cellar_entrance mouth");
    assert!(
        (exit_world.xz() - hatch.xz()).length() < GROUND_TOLERANCE_M,
        "cellar hatch exit {exit_world} must align horizontally beneath the Basin hatch {hatch}"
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
        let world_pos = origin + local;
        let probe = world_pos + Vec3::Y * 2.4;
        let feet = walkable_height(&spatial, &filter, probe, 4.0, 0.0)
            .unwrap_or_else(|| panic!("{label} anchor has no walkable ground below {probe}"));
        assert!(
            (feet - (origin.y + expected_y)).abs() < GROUND_TOLERANCE_M,
            "{label} floor height {feet} must match {}",
            origin.y + expected_y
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
    areas: Res<crate::content::Areas>,
) {
    let origin = crate::content::world_point(&areas, AreaId::InnCellar, Vec3::ZERO);
    let (player, capsule) = *player;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);

    // Upper vestibule route around hatch landing and exit.
    let upper_y = origin.y + UPPER_FLOOR_Y_LOCAL;
    let upper_route = [
        (origin.x, origin.z + 2.2),
        (origin.x, origin.z),
        (origin.x, origin.z - 2.0),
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
    let lower_y = origin.y + LOWER_FLOOR_Y_LOCAL;
    let ramp_top = Vec2::new(origin.x, origin.z - 2.0);
    let ramp_bottom = Vec2::new(origin.x, origin.z - 6.5);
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
        (origin.x, origin.z - 6.5),
        (origin.x, origin.z - 15.0),
        (origin.x, origin.z - 17.5),
        (origin.x + 1.8, origin.z - 19.8),
        (origin.x - 1.8, origin.z - 22.2),
        (origin.x + 1.8, origin.z - 24.6),
        (origin.x, origin.z - 26.5),
        (origin.x, origin.z - 31.5),
        (origin.x, origin.z - 33.5),
        (origin.x - 5.2, origin.z - 33.5),
        (origin.x - 5.2, origin.z - 28.0),
        (origin.x, origin.z - 28.0),
        (origin.x + 5.2, origin.z - 28.0),
        (origin.x + 5.2, origin.z - 33.5),
        (origin.x, origin.z - 33.5),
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
    areas: Res<crate::content::Areas>,
) {
    let origin = crate::content::world_point(&areas, AreaId::InnCellar, Vec3::ZERO);
    let filter = SpatialQueryFilter::from_excluded_entities([*player]);
    let lower_y = origin.y + LOWER_FLOOR_Y_LOCAL;

    // Straight charge lane must be unobstructed from ramp foot to Charger anchor.
    let lane_start = origin + Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL + 0.9, -6.8);
    let lane_end = origin + CHARGER_ANCHOR_LOCAL + Vec3::Y * 0.9;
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
            let from = Vec3::new(origin.x + local_x, lower_y + height, origin.z + z_from);
            let to = Vec3::new(origin.x + local_x, lower_y + height, origin.z + z_to);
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

pub(super) fn earned_xp(world: &World) -> u64 {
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
        .stage_unique_item_issued(ItemKind::CellarKey);
}

fn descend_into_inn_cellar(app: &mut App) {
    // Stand on the walkable floor below the resolved return probe, then
    // apply the player ground offset.
    let floor = crate::headless_harness::inn_cellar_return_floor(app);
    super::outpost::place_player(app, floor + Vec3::Y * PLAYER_GROUND_OFFSET);
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "inn_cellar_entrance"
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::InnCellar);
}

fn climb_out_of_inn_cellar(app: &mut App) {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    // Stand on the exit anchor itself so no nearby loose pickup can win
    // the interaction scan over the return hatch.
    super::outpost::place_player(
        app,
        origin + HATCH_EXIT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "inn_cellar_exit"
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::NivalisBasin);
}

fn assert_cellar_landing(app: &App) {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::InnCellar);
    assert_eq!(world.resource::<crate::camera::Orbit>().yaw, 0.0);
    assert_eq!(
        world.resource::<crate::camera::Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    let landing = world.actor_data::<Transform>().translation;
    let expected = origin + HATCH_LANDING_LOCAL;
    assert!(
        landing.xz().distance(expected.xz()) < GROUND_TOLERANCE_M_TRANSFER,
        "cellar landing {landing} must match hatch landing {expected}"
    );
    assert!((landing.y - (expected.y + PLAYER_GROUND_OFFSET)).abs() < GROUND_TOLERANCE_M_TRANSFER);
}

fn assert_surface_return_landing(app: &App) {
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::NivalisBasin);
    assert_eq!(world.resource::<crate::camera::Orbit>().yaw, 0.0);
    assert_eq!(
        world.resource::<crate::camera::Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    let landing = world.actor_data::<Transform>().translation;
    let probe =
        crate::headless_harness::inn_cellar_return_probe(world.resource::<crate::content::Areas>());
    assert!(
        landing.xz().distance(probe.xz()) < GROUND_TOLERANCE_M_TRANSFER,
        "return landing {landing} must sit under the resolved return probe {probe}"
    );
}

fn assert_locked_hatch_notice(app: &App) {
    let world = app.world();
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(
            world
                .resource::<DialogueCatalog>()
                .notice_text(crate::dialogue::NoticeId::InnCellarLockedHatch)
        ),
    );
    assert_eq!(
        world.actor_data::<Player>().area,
        AreaId::NivalisBasin,
        "a locked attempt must stay in Nivalis Basin"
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
    // Without the key the hatch is locked, before any cellar job acceptance:
    // nothing has been issued and no quest progress exists to consult.
    let floor = crate::headless_harness::inn_cellar_return_floor(&mut app);
    super::outpost::place_player(&mut app, floor + Vec3::Y * PLAYER_GROUND_OFFSET);
    assert_portal_prompt(&mut app, AreaId::NivalisBasin, "inn_cellar_entrance", true);
    let discoveries_before_cellar_entry = app
        .world()
        .actor_data::<crate::experience::DiscoveredLocations>()
        .0
        .clone();
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_unique_item_issued(ItemKind::CellarKey)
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
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
    assert!(
        !app.world()
            .resource::<crate::world::transfer::Transfer>()
            .busy()
    );

    // The handover-issued key opens the hatch, and the prompt says so
    // without the player moving.
    assert_portal_prompt(&mut app, AreaId::NivalisBasin, "inn_cellar_entrance", true);
    issue_key_by_handover(&mut app);
    app.update();
    assert_portal_prompt(&mut app, AreaId::NivalisBasin, "inn_cellar_entrance", false);
    descend_into_inn_cellar(&mut app);
    assert_cellar_landing(&app);
    assert_eq!(hud_region_label(&mut app), "THE INN CELLAR");
    assert_eq!(earned_xp(app.world()), xp_before);
    assert_eq!(
        app.world()
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0,
        discoveries_before_cellar_entry,
        "entering the cellar adds no location discovery"
    );
    assert!(
        !app.world()
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&crate::content::ContentId::new("inn")),
        "entering the cellar must not discover the Nivalis Basin inn location"
    );
    {
        let world = app.world_mut();
        assert!(
            world
                .query::<&PortalMouth>()
                .iter(world)
                .any(|mouth| mouth.key.as_str() == "inn_cellar_exit"),
            "cellar return hatch must exist inside the cellar"
        );
    }

    // The way back always works and lands by the storeroom hatch.
    // Capture the exit entity first: leaving despawns it, so the trigger
    // below exercises a genuinely stale target from the previous visit.
    let stale_exit = portal_entity(app.world_mut(), AreaId::InnCellar, "inn_cellar_exit");
    climb_out_of_inn_cellar(&mut app);
    assert_surface_return_landing(&app);
    assert_eq!(earned_xp(app.world()), xp_before);

    app.world_mut().trigger(UseDungeonTarget(stale_exit));
    app.update();
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
    assert!(
        !app.world()
            .resource::<crate::world::transfer::Transfer>()
            .busy(),
        "a stale exit trigger must not start a transfer"
    );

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
    crate::headless_harness::take_corpse_item(app, keeper, ItemKind::CellarKey);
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
            .is_unique_item_issued(ItemKind::CellarKey),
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
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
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
        AreaId::InnCellar,
        origin + local,
    );
    world.flush();
    entity
}

fn cellar_pickups(app: &mut App, stack: Pickup) -> usize {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    let world = app.world_mut();
    world
        .query::<(&Pickup, &Transform)>()
        .iter(world)
        .filter(|(held, pose)| {
            **held == stack
                && pose.translation.xz() == (origin + HATCH_LANDING_LOCAL + Vec3::X).xz()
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
            .pickups()
            .iter()
            .filter(|pickup| pickup.stack == stack && pickup.area == AreaId::InnCellar)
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
    assert_resident(app.world_mut(), AreaId::NivalisBasin);

    // A bed save while the cellar is absent records its loose pickup and clock.
    super::outpost::place_player(&mut app, Vec3::new(9.45, 0.08, -3.55));
    // Stepping out of the cellar alerts the storeroom roach; wait for its
    // brief corner search to time out and clear combat before sleeping.
    step_until(&mut app, 300, |world| {
        *world.resource::<crate::combat::CombatState>() == crate::combat::CombatState::Clear
    });
    let tent = tent_bed(app.world_mut());
    app.world_mut().write_message(SaveAtBed::new(tent));
    app.update();
    assert_checkpoint_keeps_cellar_pickup(&app, kept);
    assert_eq!(
        app.world()
            .resource::<RespawnClock>()
            .last_kill(AreaId::InnCellar),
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
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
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

struct InfestationRoster {
    storeroom: ContentId,
    cellar: Vec<ContentId>,
}

impl InfestationRoster {
    fn storeroom(&self) -> ContentId {
        self.storeroom
    }

    fn cellar(&self) -> &[ContentId] {
        &self.cellar
    }

    fn contains(&self, id: ContentId) -> bool {
        self.storeroom == id || self.cellar.contains(&id)
    }
}

fn infestation_roster(world: &World) -> InfestationRoster {
    let journal = world.resource::<QuestJournal>();
    let storeroom = journal
        .defeat_requirement(
            crate::quest::INN_INFESTATION,
            crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE,
        )
        .expect("inn storeroom defeat requirement")
        .placements[0];
    let cellar = journal
        .defeat_requirement(
            crate::quest::INN_INFESTATION,
            crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE,
        )
        .expect("inn cellar defeat requirement")
        .placements;
    InfestationRoster { storeroom, cellar }
}

fn catalog_enemy_xp(world: &World, id: ContentId) -> u64 {
    let placements = world.resource::<Placements>();
    let entry = placements
        .encounters()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("missing placement {id}"));
    let definition = world
        .resource::<crate::content::Enemies>()
        .get(entry.enemy)
        .expect("validated enemy definition");
    u64::from(enemy_body(definition).experience)
}

fn defeat_with_player_hit(app: &mut App, id: ContentId) -> Entity {
    let target = encounter(app.world_mut(), EncounterId::Added(id));
    let attacker = app.world().player_entity();
    assert!(
        app.world().get::<Dead>(target).is_none(),
        "{id} must be alive before defeat"
    );
    app.world_mut().write_message(Hit {
        source: attacker,
        target,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 60, |world| world.get::<Dead>(target).is_some());
    app.update();
    target
}

fn assert_cellar_infestation_spawns_grounded_and_clear(app: &mut App, roster: &InfestationRoster) {
    let placements = app.world().resource::<Placements>().clone();
    let enemies = app.world().resource::<crate::content::Enemies>().clone();
    let cellar_ids: Vec<ContentId> = roster.cellar().to_vec();
    for id in &cellar_ids {
        let entity = encounter(app.world_mut(), EncounterId::Added(*id));
        let entry = placements
            .encounters()
            .find(|entry| entry.id == *id)
            .expect("cellar placement");
        let archetype = enemies.get(entry.enemy).expect("cellar enemy").archetype();
        let world = app.world();
        assert_eq!(
            world.get::<EncounterClass>(entity),
            Some(&EncounterClass::Consequential),
            "{id} must be consequential"
        );
        match archetype {
            EnemyArchetype::Roach => assert!(world.get::<Roach>(entity).is_some()),
            EnemyArchetype::ChargerRoach => assert!(world.get::<ChargerRoach>(entity).is_some()),
            EnemyArchetype::SpitterRoach => assert!(world.get::<SpitterRoach>(entity).is_some()),
            other => panic!("unexpected cellar archetype {other:?} on {id}"),
        }
    }

    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  actors: Query<Entity, Or<(With<Player>, With<Enemy>)>>,
                  bodies: Query<(&EncounterId, &Transform, &Collider)>| {
                let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
                for &id in &cellar_ids {
                    let wanted = EncounterId::Added(id);
                    let (_, pose, collider) = bodies
                        .iter()
                        .find(|(found, ..)| **found == wanted)
                        .unwrap_or_else(|| panic!("missing cellar collider for {id}"));
                    let entry = placements
                        .encounters()
                        .find(|entry| entry.id == id)
                        .expect("cellar placement");
                    let expected_offset =
                        match enemies.get(entry.enemy).expect("cellar enemy").archetype() {
                            EnemyArchetype::Roach => roach::GROUND_OFFSET,
                            EnemyArchetype::ChargerRoach => charger_roach::GROUND_OFFSET,
                            EnemyArchetype::SpitterRoach => spitter_roach::GROUND_OFFSET,
                            other => panic!("unexpected cellar archetype {other:?}"),
                        };
                    let feet = walkable_height(
                        &spatial,
                        &filter,
                        pose.translation + Vec3::Y * 2.0,
                        4.0,
                        0.0,
                    )
                    .unwrap_or_else(|| panic!("{id} lacks walkable cellar floor"));
                    assert!(
                        (pose.translation.y - (feet + expected_offset)).abs() < GROUND_TOLERANCE_M,
                        "{id} ground height {} must match {}",
                        pose.translation.y,
                        feet + expected_offset
                    );
                    for orientation in [
                        pose.rotation,
                        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                    ] {
                        assert!(
                            spatial
                                .shape_intersections(
                                    collider,
                                    pose.translation + Vec3::Y * 0.05,
                                    orientation,
                                    &filter
                                )
                                .is_empty(),
                            "{id} collider overlaps static cellar geometry at {}",
                            pose.translation
                        );
                    }
                }
            },
        )
        .expect("cellar spawn grounding probe");
}

fn defeat_surface_substitute_and_storeroom(app: &mut App, roster: &InfestationRoster) -> ContentId {
    let substitute_id = ContentId::new("cave_split_roach");
    assert!(!roster.contains(substitute_id));
    let substitute = encounter(app.world_mut(), EncounterId::Added(substitute_id));
    assert_eq!(
        app.world().get::<EncounterClass>(substitute),
        Some(&EncounterClass::Disposable)
    );
    defeat_with_player_hit(app, substitute_id);
    assert!(
        app.world()
            .resource::<RespawnClock>()
            .last_kill(AreaId::NivalisBasin)
            .is_some(),
        "killing a disposable Nivalis Basin roach must stamp Nivalis Basin renewal"
    );

    let storeroom = encounter(app.world_mut(), EncounterId::Added(roster.storeroom()));
    assert!(app.world().get::<Dead>(storeroom).is_none());
    assert_eq!(
        app.world().get::<EncounterClass>(storeroom),
        Some(&EncounterClass::Consequential)
    );
    let xp_before = earned_xp(app.world());
    let expected_xp = catalog_enemy_xp(app.world(), roster.storeroom());
    defeat_with_player_hit(app, roster.storeroom());
    assert_eq!(earned_xp(app.world()), xp_before + expected_xp);
    substitute_id
}

fn partial_cellar_clear_and_round_trip(
    app: &mut App,
    roster: &InfestationRoster,
    partial: &[ContentId],
    remaining: &[ContentId],
) -> Vec<(ContentId, Vec<Pickup>)> {
    issue_key_by_handover(app);
    descend_into_inn_cellar(app);
    assert_cellar_infestation_spawns_grounded_and_clear(app, roster);

    let mut partial_loot = Vec::new();
    for &id in partial {
        let xp_before = earned_xp(app.world());
        let expected_xp = catalog_enemy_xp(app.world(), id);
        let entity = defeat_with_player_hit(app, id);
        assert_eq!(earned_xp(app.world()), xp_before + expected_xp);
        assert_eq!(
            app.world()
                .resource::<RespawnClock>()
                .last_kill(AreaId::InnCellar),
            None,
            "consequential cellar kills must not start area renewal"
        );
        let stacks = app
            .world()
            .get::<CorpseLoot>(entity)
            .expect("defeated cellar roach corpse loot")
            .stacks
            .clone();
        partial_loot.push((id, stacks));
    }

    let xp_before_trip = earned_xp(app.world());
    climb_out_of_inn_cellar(app);
    descend_into_inn_cellar(app);
    assert_eq!(earned_xp(app.world()), xp_before_trip);
    for (id, expected_loot) in &partial_loot {
        let entity = encounter(app.world_mut(), EncounterId::Added(*id));
        let world = app.world();
        assert!(world.get::<Dead>(entity).is_some());
        assert_eq!(
            &world.get::<CorpseLoot>(entity).expect("loot").stacks,
            expected_loot
        );
    }
    for &id in remaining {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        let world = app.world();
        assert!(world.get::<Dead>(entity).is_none());
        assert!(world.get::<Health>(entity).expect("health").is_full());
    }
    partial_loot
}

fn sleep_at_tent(app: &mut App, choice: crate::headless_harness::SleepMenuChoice) {
    crate::headless_harness::sleep_through_menu(
        app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        choice,
    );
}

fn verify_surface_renewal_and_post_checkpoint_rollback(
    app: &mut App,
    roster: &InfestationRoster,
    substitute_id: ContentId,
    partial: &[ContentId],
    remaining: &[ContentId],
) {
    climb_out_of_inn_cellar(app);
    sleep_at_tent(app, crate::headless_harness::SleepMenuChoice::SleepAndSave);
    let checkpoint_xp = earned_xp(app.world());

    let sleeps = usize::try_from(RESPAWN_DAYS).expect("RESPAWN_DAYS fits in usize");
    for _ in 0..sleeps {
        sleep_at_tent(app, crate::headless_harness::SleepMenuChoice::Sleep);
    }
    let renewed_sub = encounter(app.world_mut(), EncounterId::Added(substitute_id));
    assert!(
        app.world().get::<Dead>(renewed_sub).is_none(),
        "disposable Nivalis Basin roach must renew after RESPAWN_DAYS"
    );
    let storeroom = encounter(app.world_mut(), EncounterId::Added(roster.storeroom()));
    assert!(
        app.world().get::<Dead>(storeroom).is_some(),
        "storeroom roach must stay dead after Nivalis Basin renewal"
    );
    assert_eq!(earned_xp(app.world()), checkpoint_xp);

    descend_into_inn_cellar(app);
    assert_eq!(earned_xp(app.world()), checkpoint_xp);
    for &id in partial {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        assert!(app.world().get::<Dead>(entity).is_some());
    }
    for &id in remaining {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        assert!(app.world().get::<Dead>(entity).is_none());
    }

    let post_save_victim = remaining[0];
    let victim_xp = catalog_enemy_xp(app.world(), post_save_victim);
    defeat_with_player_hit(app, post_save_victim);
    assert_eq!(earned_xp(app.world()), checkpoint_xp + victim_xp);

    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    load_session(app);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    assert_eq!(earned_xp(app.world()), checkpoint_xp);
    let storeroom_after = encounter(app.world_mut(), EncounterId::Added(roster.storeroom()));
    assert!(app.world().get::<Dead>(storeroom_after).is_some());

    descend_into_inn_cellar(app);
    assert_eq!(earned_xp(app.world()), checkpoint_xp);
    for &id in partial {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        assert!(app.world().get::<Dead>(entity).is_some());
    }
    for &id in remaining {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        assert!(
            app.world().get::<Dead>(entity).is_none(),
            "post-checkpoint kill {id} must roll back"
        );
        assert!(app.world().get::<Health>(entity).expect("health").is_full());
    }
}

fn verify_full_clear_renewal_and_disk_reload(
    app: &mut App,
    roster: &InfestationRoster,
    substitute_id: ContentId,
    remaining: &[ContentId],
) {
    for &id in remaining {
        let xp_before = earned_xp(app.world());
        let expected_xp = catalog_enemy_xp(app.world(), id);
        defeat_with_player_hit(app, id);
        assert_eq!(earned_xp(app.world()), xp_before + expected_xp);
    }
    let cleared_xp = earned_xp(app.world());

    climb_out_of_inn_cellar(app);
    // Checkpoint 1 recorded `substitute_id` dead; renew Nivalis Basin first so it can
    // be defeated again to arm a fresh renewal cycle after the full clear.
    let sleeps = usize::try_from(RESPAWN_DAYS).expect("RESPAWN_DAYS fits in usize");
    for _ in 0..sleeps {
        sleep_at_tent(app, crate::headless_harness::SleepMenuChoice::Sleep);
    }
    defeat_with_player_hit(app, substitute_id);
    let xp_after_substitute = earned_xp(app.world());
    assert!(
        xp_after_substitute >= cleared_xp,
        "defeating a renewed disposable roach cannot reduce XP"
    );
    sleep_at_tent(app, crate::headless_harness::SleepMenuChoice::SleepAndSave);
    for _ in 0..sleeps {
        sleep_at_tent(app, crate::headless_harness::SleepMenuChoice::Sleep);
    }
    let renewed_sub = encounter(app.world_mut(), EncounterId::Added(substitute_id));
    assert!(app.world().get::<Dead>(renewed_sub).is_none());
    let storeroom = encounter(app.world_mut(), EncounterId::Added(roster.storeroom()));
    assert!(app.world().get::<Dead>(storeroom).is_some());
    assert_eq!(earned_xp(app.world()), xp_after_substitute);

    descend_into_inn_cellar(app);
    app.world_mut().write_message(RenewArea(AreaId::InnCellar));
    app.update();
    app.update();
    for &id in roster.cellar() {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        assert!(
            app.world().get::<Dead>(entity).is_some(),
            "{id} must not revive on inn-cellar renewal"
        );
    }
    assert_eq!(earned_xp(app.world()), xp_after_substitute);

    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let mut slot = SaveSlot::open(Some(directory.clone()));
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(slot.load_into(
        0,
        &mut run,
        crate::content::SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: crate::content::test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    *app.world_mut().resource_mut::<RunSave>() = run;
    load_session(app);

    assert_eq!(earned_xp(app.world()), xp_after_substitute);
    let storeroom_reloaded = encounter(app.world_mut(), EncounterId::Added(roster.storeroom()));
    assert!(app.world().get::<Dead>(storeroom_reloaded).is_some());
    descend_into_inn_cellar(app);
    for &id in roster.cellar() {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        assert!(
            app.world().get::<Dead>(entity).is_some(),
            "{id} must remain dead after disk checkpoint reload"
        );
    }
    assert_eq!(earned_xp(app.world()), xp_after_substitute);
    std::fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn inn_infestation_partial_and_full_clears_persist_across_transfer_sleep_renewal_reload_and_rollback()
 {
    let mut app = playing_game();
    let roster = infestation_roster(app.world());
    let cellar_ids: Vec<ContentId> = roster.cellar().to_vec();
    let split = (cellar_ids.len() / 2).max(1);
    let (partial, remaining) = cellar_ids.split_at(split);
    assert!(!remaining.is_empty());

    let substitute_id = defeat_surface_substitute_and_storeroom(&mut app, &roster);
    let _ = partial_cellar_clear_and_round_trip(&mut app, &roster, partial, remaining);
    verify_surface_renewal_and_post_checkpoint_rollback(
        &mut app,
        &roster,
        substitute_id,
        partial,
        remaining,
    );
    verify_full_clear_renewal_and_disk_reload(&mut app, &roster, substitute_id, remaining);
}

fn assert_stage1_entry_pair(
    app: &mut App,
    entry_west: ContentId,
    entry_east: ContentId,
    lane_charger: ContentId,
) {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    super::outpost::place_player(
        app,
        origin + Vec3::new(0.0, -0.93 + PLAYER_GROUND_OFFSET, -5.5),
    );
    step_until(app, 60, |world| {
        [entry_west, entry_east].iter().all(|&id| {
            let entity = encounter(world, EncounterId::Added(id));
            world
                .get::<MeleePursuit>(entity)
                .is_some_and(|pursuit| pursuit.phase == MeleePhase::Pursuing)
        })
    });
    let charger = encounter(app.world_mut(), EncounterId::Added(lane_charger));
    assert_eq!(
        app.world()
            .get::<ChargerPursuit>(charger)
            .expect("lane charger pursuit")
            .phase,
        ChargerPhase::Waiting,
        "lane Charger must stay out of aggro while engaging the entry pair"
    );

    super::outpost::place_player(
        app,
        origin + HATCH_EXIT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    step_until(app, 300, |world| {
        [entry_west, entry_east].iter().all(|&id| {
            let entity = encounter(world, EncounterId::Added(id));
            world
                .get::<MeleePursuit>(entity)
                .is_some_and(|pursuit| pursuit.phase == MeleePhase::Waiting)
        })
    });
    defeat_with_player_hit(app, entry_west);
    defeat_with_player_hit(app, entry_east);
}

fn assert_stage2_lane_charger(
    app: &mut App,
    lane_charger: ContentId,
    fin_east: ContentId,
    fin_west: ContentId,
) {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    super::outpost::place_player(
        app,
        origin + Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -9.5),
    );
    let charger = encounter(app.world_mut(), EncounterId::Added(lane_charger));
    step_until(app, 250, |world| {
        matches!(
            world.get::<ChargerPursuit>(charger).map(|p| p.phase),
            Some(ChargerPhase::Brace(_))
        )
    });
    assert_eq!(
        app.world().get::<EnemyPose>(charger),
        Some(&EnemyPose::Attacking),
        "bracing Charger must show its attack telegraph"
    );
    for spitter_id in [fin_east, fin_west] {
        let spitter = encounter(app.world_mut(), EncounterId::Added(spitter_id));
        assert_eq!(
            app.world()
                .get::<SpitterPursuit>(spitter)
                .expect("fin spitter pursuit")
                .phase,
            SpitterPhase::Waiting,
            "fin Spitters must stay waiting during the lane Charger fight"
        );
    }

    let health_before = app.world().actor_data::<Health>().current();
    super::outpost::place_player(
        app,
        origin + Vec3::new(2.2, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -9.5),
    );
    step_until(app, 180, |world| {
        matches!(
            world.get::<ChargerPursuit>(charger).map(|p| p.phase),
            Some(ChargerPhase::Recovery(_))
        )
    });
    assert_eq!(
        app.world().get::<EnemyPose>(charger),
        Some(&EnemyPose::Extra(charger_roach::RECOVERY_CLIP))
    );
    assert_eq!(
        app.world().actor_data::<Health>().current(),
        health_before,
        "sidestepping the braced rush must deal no damage"
    );

    super::outpost::place_player(
        app,
        origin + HATCH_LANDING_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    step_until(app, 400, |world| {
        world
            .get::<ChargerPursuit>(charger)
            .is_some_and(|pursuit| pursuit.phase == ChargerPhase::Waiting)
    });
    defeat_with_player_hit(app, lane_charger);
}

fn assert_stage3_fin_spitters(
    app: &mut App,
    fin_east: ContentId,
    fin_west: ContentId,
    vault: &[ContentId; 3],
) {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    super::outpost::place_player(
        app,
        origin + Vec3::new(-0.8, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -21.5),
    );
    let east = encounter(app.world_mut(), EncounterId::Added(fin_east));
    let west = encounter(app.world_mut(), EncounterId::Added(fin_west));
    step_until(app, 120, |world| {
        matches!(
            world.get::<SpitterPursuit>(east).map(|p| p.phase),
            Some(SpitterPhase::Windup { .. })
        )
    });
    assert_eq!(
        app.world().get::<EnemyPose>(east),
        Some(&EnemyPose::Attacking),
        "winding-up Spitter must display its glowing frill telegraph"
    );
    for &id in vault {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        let world = app.world();
        let waiting = world
            .get::<MeleePursuit>(entity)
            .is_some_and(|p| p.phase == MeleePhase::Waiting)
            || world
                .get::<ChargerPursuit>(entity)
                .is_some_and(|p| p.phase == ChargerPhase::Waiting)
            || world
                .get::<SpitterPursuit>(entity)
                .is_some_and(|p| p.phase == SpitterPhase::Waiting);
        assert!(
            waiting,
            "vault encounter {id} must stay waiting during fin gallery fight"
        );
    }

    let health_before = app.world().actor_data::<Health>().current();
    super::outpost::place_player(
        app,
        origin + Vec3::new(2.3, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -20.5),
    );
    step_until(app, 180, |world| {
        matches!(
            world.get::<SpitterPursuit>(east).map(|p| p.phase),
            Some(SpitterPhase::Recovery(_))
        )
    });
    step_until(app, 20, |world| {
        world.get::<EnemyPose>(east) == Some(&EnemyPose::Extra(spitter_roach::RECOVERY_CLIP))
    });
    for _ in 0..40 {
        app.update();
    }
    assert_eq!(
        app.world().actor_data::<Health>().current(),
        health_before,
        "stepping behind the cold storage fin must avoid spit damage"
    );

    super::outpost::place_player(
        app,
        origin + Vec3::new(1.8, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -24.6),
    );
    step_until(app, 120, |world| {
        world
            .get::<SpitterPursuit>(west)
            .is_some_and(|p| p.phase != SpitterPhase::Waiting)
    });

    super::outpost::place_player(
        app,
        origin + Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -11.0),
    );
    step_until(app, 400, |world| {
        [east, west].iter().all(|&entity| {
            world
                .get::<SpitterPursuit>(entity)
                .is_some_and(|p| p.phase == SpitterPhase::Waiting)
        })
    });
    defeat_with_player_hit(app, fin_east);
    defeat_with_player_hit(app, fin_west);
}

fn assert_stage4_vault_mixed(
    app: &mut App,
    vault_roach_id: ContentId,
    vault_charger_id: ContentId,
    vault_spitter_id: ContentId,
) {
    let origin = super::area_origin(app.world(), AreaId::InnCellar);
    let vault_roach = encounter(app.world_mut(), EncounterId::Added(vault_roach_id));
    let vault_charger = encounter(app.world_mut(), EncounterId::Added(vault_charger_id));
    let vault_spitter = encounter(app.world_mut(), EncounterId::Added(vault_spitter_id));

    super::outpost::place_player(
        app,
        origin + MIXED_FIGHT_CENTER_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    step_until(app, 120, |world| {
        world
            .get::<MeleePursuit>(vault_roach)
            .is_some_and(|p| p.phase != MeleePhase::Waiting)
            && world
                .get::<ChargerPursuit>(vault_charger)
                .is_some_and(|p| p.phase != ChargerPhase::Waiting)
            && world
                .get::<SpitterPursuit>(vault_spitter)
                .is_some_and(|p| p.phase != SpitterPhase::Waiting)
    });

    super::outpost::place_player(
        app,
        origin + Vec3::new(0.0, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -16.0),
    );
    step_until(app, 500, |world| {
        world
            .get::<MeleePursuit>(vault_roach)
            .is_some_and(|p| p.phase == MeleePhase::Waiting)
            && world
                .get::<ChargerPursuit>(vault_charger)
                .is_some_and(|p| p.phase == ChargerPhase::Waiting)
            && world
                .get::<SpitterPursuit>(vault_spitter)
                .is_some_and(|p| p.phase == SpitterPhase::Waiting)
    });

    // Bait the vault Charger into Vault cover west to verify wall recovery.
    // Defeat the vault roach first: left alive it pursues the bait player
    // and can cross the charger's rush lane, ending the rush in ordinary
    // recovery instead of the wall hit under test.
    defeat_with_player_hit(app, vault_roach_id);
    let charge = app
        .world()
        .resource::<crate::content::Enemies>()
        .get(EnemyArchetype::ChargerRoach.id())
        .expect("charger definition")
        .charge();
    let health_before = app.world().actor_data::<Health>().current();
    super::outpost::place_player(
        app,
        origin + Vec3::new(-3.0, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -32.1),
    );
    step_until(app, 120, |world| {
        matches!(
            world.get::<ChargerPursuit>(vault_charger).map(|p| p.phase),
            Some(ChargerPhase::Brace(_))
        )
    });
    super::outpost::place_player(
        app,
        origin + Vec3::new(-3.0, LOWER_FLOOR_Y_LOCAL + PLAYER_GROUND_OFFSET, -29.2),
    );
    step_until(app, 180, |world| {
        matches!(
            world.get::<ChargerPursuit>(vault_charger).map(|p| p.phase),
            Some(ChargerPhase::Recovery(_))
        )
    });
    let ChargerPhase::Recovery(remaining) = app
        .world()
        .get::<ChargerPursuit>(vault_charger)
        .expect("charger pursuit")
        .phase
    else {
        panic!("expected charger recovery after cover impact");
    };
    assert!(
        remaining > charge.recovery,
        "hitting vault cover must leave longer wall recovery ({remaining} vs {})",
        charge.recovery
    );
    assert_eq!(app.world().actor_data::<Health>().current(), health_before);

    defeat_with_player_hit(app, vault_charger_id);
    defeat_with_player_hit(app, vault_spitter_id);
}

#[test]
fn inn_cellar_encounter_sequence_warnings_cover_and_retreat() {
    let mut app = playing_game();
    let roster = infestation_roster(app.world());
    issue_key_by_handover(&mut app);
    descend_into_inn_cellar(&mut app);

    // Safe hatch landing: every cellar enemy stays waiting.
    for _ in 0..60 {
        app.update();
    }
    for &id in roster.cellar() {
        let entity = encounter(app.world_mut(), EncounterId::Added(id));
        let world = app.world();
        let waiting = world
            .get::<MeleePursuit>(entity)
            .is_some_and(|p| p.phase == MeleePhase::Waiting)
            || world
                .get::<ChargerPursuit>(entity)
                .is_some_and(|p| p.phase == ChargerPhase::Waiting)
            || world
                .get::<SpitterPursuit>(entity)
                .is_some_and(|p| p.phase == SpitterPhase::Waiting);
        assert!(
            waiting,
            "{id} must stay waiting while player stands at hatch landing"
        );
    }

    let entry_west = ContentId::new("inn_cellar_entry_west_roach");
    let entry_east = ContentId::new("inn_cellar_entry_east_roach");
    let lane_charger = ContentId::new("inn_cellar_lane_charger");
    let fin_east = ContentId::new("inn_cellar_fin_east_spitter");
    let fin_west = ContentId::new("inn_cellar_fin_west_spitter");
    let vault_roach = ContentId::new("inn_cellar_vault_roach");
    let vault_charger = ContentId::new("inn_cellar_vault_charger");
    let vault_spitter = ContentId::new("inn_cellar_vault_spitter");

    assert_stage1_entry_pair(&mut app, entry_west, entry_east, lane_charger);
    assert_stage2_lane_charger(&mut app, lane_charger, fin_east, fin_west);
    assert_stage3_fin_spitters(
        &mut app,
        fin_east,
        fin_west,
        &[vault_roach, vault_charger, vault_spitter],
    );
    assert_stage4_vault_mixed(&mut app, vault_roach, vault_charger, vault_spitter);
}
