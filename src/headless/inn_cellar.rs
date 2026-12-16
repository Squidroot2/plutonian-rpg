//! Headless geometry, collision, cover, and walkability checks for `inn_cellar_collision.glb`.

use super::*;
use crate::{
    crossing::INN_CELLAR_HATCH,
    inn_cellar::{
        CHARGER_ANCHOR_LOCAL, HATCH_EXIT_LOCAL, HATCH_LANDING_LOCAL, INN_CELLAR_COLLISION_MODEL,
        LOWER_FLOOR_Y_LOCAL, MIXED_CHARGER_ANCHOR_LOCAL, MIXED_FIGHT_CENTER_LOCAL,
        MIXED_ROACH_ANCHOR_LOCAL, MIXED_SPITTER_ANCHOR_LOCAL, ORIGIN, SPITTER_ANCHOR_LOCAL,
        UPPER_FLOOR_Y_LOCAL,
    },
    player::{PLAYER_GROUND_OFFSET, in_recovery_bounds},
    roach,
    route_probe::{check_route, segment_samples},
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
