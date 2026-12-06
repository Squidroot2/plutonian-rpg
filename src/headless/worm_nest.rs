use super::*;
use crate::{
    loading::LoadStatus,
    player::{PLAYER_GROUND_OFFSET, in_recovery_bounds},
    worm_nest::{
        APPROACH_BEND_MID_LOCAL, APPROACH_CORNER_LOCAL, BROODMOTHER_ANCHOR_LOCAL,
        BROODMOTHER_SIGHT_TARGET_LOCAL, DESCENT_BURROW_NAME, EAST_SIDE_POCKET_LOCAL,
        GALLERY_CENTER_LOCAL, INTERIOR_EXIT_LOCAL, INTERIOR_LANDING_LOCAL, ORIGIN,
        REVEAL_POINT_LOCAL, SURFACE_ENTRANCE, SURFACE_RETURN_LEDGE, VAULTED_CAVERN_CENTER_LOCAL,
        VAULTED_CAVERN_CLEAR_MAX_LOCAL, VAULTED_CAVERN_CLEAR_MIN_LOCAL, WEST_ALCOVE_LOCAL,
    },
};
use bevy::ecs::system::RunSystemOnce;

const PLAYER_EYE_HEIGHT_M: f32 = 1.55;
const GROUND_TOLERANCE_M: f32 = 0.05;
const VAULTED_MIN_CEILING_M: f32 = 7.2;

#[test]
fn worm_nest_interior_collision_route_and_sightline_reveal() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert!(
        app.world()
            .resource::<LoadStatus>()
            .worm_nest_interior_collision_ready,
        "worm nest interior collision must be ready before Playing"
    );

    app.world_mut()
        .run_system_once(assert_surface_burrow_and_ledge)
        .expect("surface descent burrow check must run");
    app.world_mut()
        .run_system_once(assert_interior_route_and_clearances)
        .expect("interior route and clearance check must run");
    app.world_mut()
        .run_system_once(assert_broodmother_sightline_reveal)
        .expect("broodmother sightline reveal check must run");
}

fn static_filter_query(
    actors: &Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
) -> SpatialQueryFilter {
    SpatialQueryFilter::from_excluded_entities(actors.iter())
}

fn assert_surface_burrow_and_ledge(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    player_capsule: Single<&Collider, With<Player>>,
    locations: Res<Locations>,
) {
    let filter = static_filter_query(&actors);
    let ledge = Vec3::new(SURFACE_RETURN_LEDGE.x, 4.0, SURFACE_RETURN_LEDGE.z);
    let ledge_ground = spatial
        .cast_ray(ledge, Dir3::NEG_Y, 8.0, true, &filter)
        .expect("surface return ledge must sit on solid walkable ground");
    let ledge_feet_y = ledge.y - ledge_ground.distance;
    assert_eq!(
        locations.hud_label(Area::Surface, SURFACE_RETURN_LEDGE),
        "WORM NEST",
        "surface return ledge must belong to the WORM NEST region"
    );

    // Approach from the cove center to the return ledge must be unobstructed.
    let approach_start = Vec3::new(-52.0, ledge_feet_y + PLAYER_GROUND_OFFSET, -65.5);
    let approach_end = Vec3::new(
        SURFACE_RETURN_LEDGE.x,
        ledge_feet_y + PLAYER_GROUND_OFFSET,
        SURFACE_RETURN_LEDGE.z,
    );
    assert_capsule_segment(
        &spatial,
        &filter,
        *player_capsule,
        approach_start,
        approach_end,
        "cove -> return ledge",
    );

    // The descent burrow must have its own solid capped floor sitting slightly above
    // shelf level so it is not an accidental fall trap, and must stay screened from Nivalis.
    let burrow_top = Vec3::new(SURFACE_ENTRANCE.x, 6.0, SURFACE_ENTRANCE.z);
    let burrow_hit = spatial
        .cast_ray(burrow_top, Dir3::NEG_Y, 10.0, true, &filter)
        .expect("descent burrow interior must have solid support floor");
    assert!(
        super::cave::has_named_ancestor(burrow_hit.entity, &names, &parents, DESCENT_BURROW_NAME),
        "descent burrow center must hit {DESCENT_BURROW_NAME} rather than falling through to the shelf"
    );
    let burrow_cap_y = burrow_top.y - burrow_hit.distance;
    assert!(
        burrow_cap_y >= ledge_feet_y - 0.05 && burrow_cap_y <= ledge_feet_y + 0.35,
        "descent burrow cap y={burrow_cap_y} must sit cleanly near shelf height y={ledge_feet_y}"
    );
    assert_nest_hidden_from_nivalis(
        &spatial,
        &filter,
        Vec3::new(SURFACE_ENTRANCE.x, ledge_feet_y + 1.8, SURFACE_ENTRANCE.z),
        crate::content::ContentId::new("worm_nest_descent_burrow"),
    );
}

fn assert_interior_route_and_clearances(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
    player_capsule: Single<&Collider, With<Player>>,
) {
    let filter = static_filter_query(&actors);
    let layout = WorldLayout::Outpost;
    let anchors = [
        ("exit", INTERIOR_EXIT_LOCAL),
        ("landing", INTERIOR_LANDING_LOCAL),
        ("gallery", GALLERY_CENTER_LOCAL),
        ("west alcove", WEST_ALCOVE_LOCAL),
        ("east side pocket", EAST_SIDE_POCKET_LOCAL),
        ("vaulted cavern", VAULTED_CAVERN_CENTER_LOCAL),
        ("approach bend mid", APPROACH_BEND_MID_LOCAL),
        ("approach corner", APPROACH_CORNER_LOCAL),
        ("reveal point", REVEAL_POINT_LOCAL),
        ("broodmother chamber", BROODMOTHER_ANCHOR_LOCAL),
        ("brood perimeter west", Vec3::new(-22.5, 0.0, -54.0)),
        ("brood perimeter east", Vec3::new(-9.5, 0.0, -54.0)),
    ];
    for (label, local) in anchors {
        let world_pos = ORIGIN + local;
        assert!(
            in_recovery_bounds(layout, world_pos),
            "{label} at {world_pos} must remain within Outpost fall recovery bounds"
        );
        let probe = world_pos + Vec3::Y * 2.0;
        let hit = spatial
            .cast_ray(probe, Dir3::NEG_Y, 4.0, true, &filter)
            .unwrap_or_else(|| panic!("{label} must have a solid floor"));
        let floor_y = probe.y - hit.distance;
        assert!(
            (floor_y - ORIGIN.y).abs() < GROUND_TOLERANCE_M,
            "{label} floor y={floor_y} deviated from ORIGIN.y={}",
            ORIGIN.y
        );
        let capsule_center = Vec3::new(world_pos.x, floor_y + PLAYER_GROUND_OFFSET, world_pos.z);
        assert!(
            spatial
                .shape_intersections(*player_capsule, capsule_center, Quat::IDENTITY, &filter)
                .is_empty(),
            "{label} at {capsule_center} overlaps interior geometry"
        );
    }

    let step_y = Vec3::Y * PLAYER_GROUND_OFFSET;
    let route = [
        (
            "exit -> landing",
            INTERIOR_EXIT_LOCAL,
            INTERIOR_LANDING_LOCAL,
        ),
        (
            "landing -> gallery south",
            INTERIOR_LANDING_LOCAL,
            Vec3::new(0.0, 0.0, -10.0),
        ),
        (
            "gallery south -> mid",
            Vec3::new(0.0, 0.0, -10.0),
            Vec3::new(0.0, 0.0, -16.0),
        ),
        (
            "gallery -> west alcove",
            Vec3::new(0.0, 0.0, -16.0),
            WEST_ALCOVE_LOCAL,
        ),
        (
            "gallery -> east side pocket",
            Vec3::new(0.0, 0.0, -20.0),
            EAST_SIDE_POCKET_LOCAL,
        ),
        (
            "gallery mid -> vaulted cavern",
            Vec3::new(0.0, 0.0, -16.0),
            VAULTED_CAVERN_CENTER_LOCAL,
        ),
        (
            "vaulted cavern -> approach mid",
            VAULTED_CAVERN_CENTER_LOCAL,
            APPROACH_BEND_MID_LOCAL,
        ),
        (
            "approach mid -> corner",
            APPROACH_BEND_MID_LOCAL,
            APPROACH_CORNER_LOCAL,
        ),
        (
            "corner -> reveal",
            APPROACH_CORNER_LOCAL,
            REVEAL_POINT_LOCAL,
        ),
        (
            "reveal -> chamber entry",
            REVEAL_POINT_LOCAL,
            Vec3::new(-16.0, 0.0, -49.0),
        ),
        (
            "chamber entry -> west flank",
            Vec3::new(-16.0, 0.0, -49.0),
            Vec3::new(-22.5, 0.0, -54.0),
        ),
        (
            "chamber entry -> east flank",
            Vec3::new(-16.0, 0.0, -49.0),
            Vec3::new(-9.5, 0.0, -54.0),
        ),
        (
            "chamber entry -> brood anchor",
            Vec3::new(-16.0, 0.0, -49.0),
            BROODMOTHER_ANCHOR_LOCAL,
        ),
    ];
    for (name, from, to) in route {
        assert_capsule_segment(
            &spatial,
            &filter,
            *player_capsule,
            ORIGIN + from + step_y,
            ORIGIN + to + step_y,
            name,
        );
    }

    // Verify vaulted cavern vertical ceiling clearance and obstacle-free Gullet Moth flight box.
    let vault_floor = ORIGIN + VAULTED_CAVERN_CENTER_LOCAL + Vec3::Y * 0.5;
    let ceiling_hit = spatial
        .cast_ray(vault_floor, Dir3::Y, 10.0, true, &filter)
        .expect("vaulted cavern must have a ceiling");
    assert!(
        0.5 + ceiling_hit.distance >= VAULTED_MIN_CEILING_M,
        "vaulted cavern ceiling clearance {} is too low for Gullet Moths",
        0.5 + ceiling_hit.distance
    );
    let flight_size = VAULTED_CAVERN_CLEAR_MAX_LOCAL - VAULTED_CAVERN_CLEAR_MIN_LOCAL;
    let flight_center = ORIGIN
        + (VAULTED_CAVERN_CLEAR_MIN_LOCAL + VAULTED_CAVERN_CLEAR_MAX_LOCAL) * 0.5
        + Vec3::Y * 0.1;
    let flight_box = Collider::cuboid(flight_size.x, flight_size.y - 0.2, flight_size.z);
    assert!(
        spatial
            .shape_intersections(&flight_box, flight_center, Quat::IDENTITY, &filter)
            .is_empty(),
        "vaulted cavern flight envelope must be free of interior obstacles"
    );
}

fn assert_broodmother_sightline_reveal(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
) {
    let filter = static_filter_query(&actors);
    let target = ORIGIN + BROODMOTHER_SIGHT_TARGET_LOCAL;

    for occluded in [
        VAULTED_CAVERN_CENTER_LOCAL,
        Vec3::new(-6.0, 0.0, -34.0),
        Vec3::new(-7.5, 0.0, -34.0),
        APPROACH_BEND_MID_LOCAL,
    ] {
        let eye = ORIGIN + occluded + Vec3::Y * PLAYER_EYE_HEIGHT_M;
        let delta = target - eye;
        let dir = Dir3::new(delta).expect("nonzero occluded sight ray");
        assert!(
            spatial
                .cast_ray(eye, dir, delta.length(), true, &filter)
                .is_some(),
            "Broodmother must be occluded before rounding the bend at local {occluded}"
        );
    }

    for visible in [REVEAL_POINT_LOCAL, Vec3::new(-16.0, 0.0, -48.0)] {
        let eye = ORIGIN + visible + Vec3::Y * PLAYER_EYE_HEIGHT_M;
        let delta = target - eye;
        let dir = Dir3::new(delta).expect("nonzero reveal sight ray");
        assert!(
            spatial
                .cast_ray(eye, dir, delta.length(), true, &filter)
                .is_none(),
            "Broodmother must be clearly visible from reveal position {visible}"
        );
    }
}

fn assert_capsule_segment(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    from: Vec3,
    to: Vec3,
    label: &str,
) {
    let delta = to - from;
    let direction = Dir3::new(delta).expect("nonzero route segment");
    assert!(
        spatial
            .cast_shape(
                capsule,
                from,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(delta.length()),
                filter,
            )
            .is_none(),
        "segment {label} ({from:?} -> {to:?}) must be passable"
    );
}
