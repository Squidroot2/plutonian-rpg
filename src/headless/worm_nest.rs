use super::*;
use crate::headless_harness::{take_corpse_item, take_corpse_stack};
use crate::{
    camera::Orbit,
    content::{ContentId, enemy_body, enemy_melee},
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    enemy::{MeleePhase, MeleePursuit},
    equipment::EquipmentSlot,
    experience::test_support::earned,
    gullet_moth::{BoundedFlight, FlightPhase, GulletMoth},
    interaction::{CorpseLoot, InteractionTarget, Nearby},
    player::{DODGE_KEY, Dodge, PLAYER_GROUND_OFFSET, Pace},
    save::{RenewArea, RespawnClock},
    ui::RegionText,
    weapon::{WeaponAttack, WeaponStance},
    world::AreaInstance,
    worm::{Worm, WormMouth},
    worm_nest::{
        APPROACH_BEND_MID_LOCAL, APPROACH_CORNER_LOCAL, BROODMOTHER_ANCHOR_LOCAL,
        BROODMOTHER_SIGHT_TARGET_LOCAL, DESCENT_BURROW_NAME, EAST_SIDE_POCKET_LOCAL,
        GALLERY_CENTER_LOCAL, INTERIOR_EXIT_LOCAL, INTERIOR_LANDING_LOCAL, PLAYER_EYE_HEIGHT_M,
        REVEAL_POINT_LOCAL, VAULTED_CAVERN_CENTER_LOCAL, VAULTED_CAVERN_CLEAR_MAX_LOCAL,
        VAULTED_CAVERN_CLEAR_MIN_LOCAL, WEST_ALCOVE_LOCAL,
    },
};
use crate::{headless_harness::campaign_site, world::WorldSite};
use bevy::ecs::system::RunSystemOnce;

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
    let world = app.world_mut();
    assert_resident(world, AreaId::NivalisBasin);
    assert!(
        world
            .query::<&PortalMouth>()
            .iter(world)
            .any(|mouth| mouth.key.as_str() == "worm_nest_entrance"),
        "surface Worm Nest entrance must be published in normal Outpost runs"
    );
    app.world_mut()
        .run_system_once(assert_surface_burrow_and_ledge)
        .expect("surface descent burrow check must run");
    descend_into_worm_nest_from_cove(&mut app);
    app.world_mut()
        .run_system_once(assert_interior_route_and_clearances)
        .expect("interior route and clearance check must run");
    app.world_mut()
        .run_system_once(assert_broodmother_sightline_reveal)
        .expect("broodmother sightline reveal check must run");
}

#[test]
fn worm_nest_interior_resolves_through_shifted_origin() {
    let delta = Vec3::new(240.0, 45.0, -210.0);
    let mut app = playing_game();
    crate::content::shift_area_origin(
        &mut app.world_mut().resource_mut::<crate::content::Areas>(),
        AreaId::WormNest,
        delta,
    );
    descend_into_worm_nest_from_cove(&mut app);

    let origin = super::area_origin(app.world(), AreaId::WormNest);
    let landing = app.world().actor_data::<Transform>().translation;
    let expected_landing = origin + INTERIOR_LANDING_LOCAL;
    assert!(
        landing.xz().distance(expected_landing.xz()) < 0.5,
        "player must land at the translated vestibule {expected_landing}, got {landing}"
    );
    assert!(
        (landing.y - (origin.y + PLAYER_GROUND_OFFSET)).abs() < 0.25,
        "player must land on the translated floor, got {landing} against origin {origin}"
    );

    app.world_mut()
        .run_system_once(assert_interior_route_and_clearances)
        .expect("translated interior route and clearance check must run");
    app.world_mut()
        .run_system_once(assert_broodmother_sightline_reveal)
        .expect("translated broodmother sightline reveal check must run");

    // The Broodmother's containment chamber resolves through the shifted
    // catalog: relocated to her translated anchor, she engages a player
    // standing in the translated chamber, which the authored chamber
    // bounds would have rejected.
    let queen = super::encounter(
        app.world_mut(),
        EncounterId::Added(crate::broodmother::ENCOUNTER_ID),
    );
    let queen_anchor = origin + BROODMOTHER_ANCHOR_LOCAL;
    app.world_mut()
        .get_mut::<Transform>(queen)
        .expect("broodmother transform")
        .translation = queen_anchor + Vec3::Y * crate::broodmother::GROUND_OFFSET;
    super::outpost::place_player(
        &mut app,
        queen_anchor + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    step_until(&mut app, 200, |world| {
        matches!(
            world
                .get::<MeleePursuit>(queen)
                .map(|pursuit| pursuit.phase),
            Some(MeleePhase::Pursuing | MeleePhase::Windup(_))
        )
    });

    // Gullet Moth flight bounds resolve through the same shifted catalog.
    let areas = app.world().resource::<crate::content::Areas>().clone();
    let bounds = crate::gullet_moth::flight_bounds(&areas);
    let center = origin + VAULTED_CAVERN_CENTER_LOCAL;
    assert!(
        bounds.contains(center.xz()),
        "shifted flight bounds must contain the translated cavern center {center}"
    );
    assert!(
        !bounds.contains((center - delta).xz()),
        "shifted flight bounds must reject the authored cavern center"
    );
    let moths: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<GulletMoth>>()
        .iter(app.world())
        .collect();
    assert!(!moths.is_empty(), "translated nest must spawn gullet moths");
    {
        let world = app.world_mut();
        let mut transforms = world.query_filtered::<&mut Transform, With<GulletMoth>>();
        for mut transform in transforms.iter_mut(world) {
            if !bounds.contains(transform.translation.xz()) {
                transform.translation = Vec3::new(
                    center.x,
                    origin.y + crate::gullet_moth::HOVER_OFFSET,
                    center.z,
                );
            }
        }
    }
    for _ in 0..30 {
        app.update();
    }
    for moth in moths {
        let position = app
            .world()
            .get::<Transform>(moth)
            .expect("gullet moth transform")
            .translation;
        assert!(
            bounds.contains(position.xz()),
            "moth at {position} escaped the shifted flight bounds"
        );
    }
}

#[test]
fn worm_nest_transfer_cycle_rejections_and_fall_recovery() {
    use crate::world::lighting::LightingProfileId;
    let mut app = playing_game();

    assert_sky_light(app.world_mut(), false, LightingProfileId::NivalisShelter); // Starting tent
    assert_surface_pin_and_rejections(&mut app);
    assert_sky_light(app.world_mut(), true, LightingProfileId::SurfaceTrail);
    assert_descend_cycle_and_reset(&mut app);
    assert_sky_light(app.world_mut(), false, LightingProfileId::WormNest);
    assert_interior_rejections_and_return(&mut app);
    assert_sky_light(app.world_mut(), true, LightingProfileId::SurfaceTrail);
    assert_reentry_failed_probe_and_fall_recovery(&mut app);
    load_session(&mut app);
    assert_sky_light(app.world_mut(), false, LightingProfileId::NivalisShelter);
}

fn assert_sky_light(
    world: &mut World,
    outdoors: bool,
    expected_profile: crate::world::lighting::LightingProfileId,
) {
    use crate::world::lighting::{effective_ambient_brightness, lighting_preset};
    let (sky, fill, fog, grading) = world
        .query_filtered::<(
            Option<&EnvironmentMapLight>,
            Option<&AmbientLight>,
            Option<&DistanceFog>,
            Option<&bevy::render::view::ColorGrading>,
        ), With<crate::camera::FollowCamera>>()
        .single(world)
        .expect("one gameplay camera");
    let preset = lighting_preset(expected_profile);
    assert_eq!(
        sky.is_some(),
        world.actor_data::<Player>().area == AreaId::NivalisBasin
    );
    assert_eq!(sky.is_some_and(|light| light.intensity > 0.0), outdoors);
    if let Some(sky) = sky {
        let images = world.resource::<Assets<Image>>();
        assert!(images.contains(&sky.diffuse_map) && images.contains(&sky.specular_map));
    }
    let fill = fill.expect("camera owns location AmbientLight");
    let expected_brightness =
        effective_ambient_brightness(preset.ambient_brightness, if outdoors { 1.0 } else { 0.0 });
    assert_eq!(fill.color, Color::LinearRgba(preset.ambient_color));
    assert!(
        (fill.brightness - expected_brightness).abs() < 0.05,
        "expected ambient brightness {expected_brightness} for {expected_profile:?}, got {}",
        fill.brightness
    );
    let fog = fog.expect("camera owns location DistanceFog");
    assert_eq!(fog.color, Color::LinearRgba(preset.fog_color));
    assert!(matches!(
        fog.falloff,
        FogFalloff::Linear { start, end }
            if (start - preset.fog_start_m).abs() < 0.05 && (end - preset.fog_end_m).abs() < 0.05
    ));
    assert_eq!(grading, Some(&preset.color_grading.to_bevy()));
}

#[test]
fn location_lighting_blends_across_boundaries_snaps_before_reveal_and_recovers_cleanly() {
    use crate::world::lighting::LightingProfileId;
    let mut app = playing_game();

    // Nivalis shares the open trail's preset, so crossing its unmarked boundaries or roofs
    // must keep lighting constant while `target_profile` changes for wind exposure.
    assert_constant_boundary(
        &mut app,
        Vec3::new(9.7, 0.08, -2.72),
        LightingProfileId::NivalisShelter,
        Vec3::new(4.0, 0.08, -2.72),
        LightingProfileId::NivalisCourtyard,
        "tent <-> courtyard",
    );
    assert_constant_boundary(
        &mut app,
        Vec3::new(0.0, 0.5, -13.2),
        LightingProfileId::NivalisCourtyard,
        Vec3::new(0.0, 0.5, -14.8),
        LightingProfileId::SurfaceTrail,
        "courtyard <-> trail",
    );
    // Inner half of the southwest gate passage stops short of the closed gate leaf.
    let gate_stop_z = super::outpost::GATE_FACE_Z - crate::player::PLUTONIAN_COLLIDER_RADIUS_M;
    assert_constant_boundary(
        &mut app,
        Vec3::new(-30.0, 0.2, 23.0),
        LightingProfileId::NivalisCourtyard,
        Vec3::new(-30.0, 0.2, gate_stop_z - 0.05),
        LightingProfileId::NivalisShelter,
        "courtyard <-> southwest gate passage",
    );
    // South Basin cave mouth <-> Hushcap Caverns (region boundary at z = 84.0).
    assert_boundary_blend(
        &mut app,
        Vec3::new(14.5, -1.5, 83.2),
        LightingProfileId::SurfaceTrail,
        Vec3::new(14.5, -1.5, 85.0),
        LightingProfileId::HushcapCaverns,
        "basin <-> hushcap",
    );
    // Listening Flats <-> Bat Cave threshold (vault starts at x = -35.0).
    assert_boundary_blend(
        &mut app,
        Vec3::new(-37.0, -1.46, 200.0),
        LightingProfileId::SurfaceTrail,
        Vec3::new(-33.0, -1.46, 200.0),
        LightingProfileId::SawjawCave,
        "flats <-> bat cave",
    );
    // Crossing Inn: trail preset until the porch canopy, position-based blend across the doorway.
    assert_inn_doorway_walk(&mut app);

    // Underground round trips: destination lighting must snap while `transfer.revealing()`.
    let surface_counts = count_area_lights(app.world_mut());
    assert!(
        surface_counts.1 > 0,
        "Nivalis Basin Crossing Inn must own RectLight emitters"
    );
    let ledge = crate::headless_harness::worm_nest_return_floor(&mut app);
    super::outpost::place_player(&mut app, ledge + Vec3::Y * PLAYER_GROUND_OFFSET);
    app.update();
    assert_sky_light(app.world_mut(), true, LightingProfileId::SurfaceTrail);
    assert_transfer_snaps_before_reveal(
        &mut app,
        (AreaId::NivalisBasin, "worm_nest_entrance"),
        AreaId::WormNest,
        LightingProfileId::WormNest,
        false,
    );
    assert_transfer_snaps_before_reveal(
        &mut app,
        (AreaId::WormNest, "worm_nest_exit"),
        AreaId::NivalisBasin,
        LightingProfileId::SurfaceTrail,
        true,
    );
    assert_eq!(count_area_lights(app.world_mut()), surface_counts);

    let nest = app
        .world()
        .resource::<crate::loading::GameAssets>()
        .area_scenes(AreaId::WormNest)
        .expect("the last departure stays warm")[0]
        .0
        .id();
    // Power the Old Relay hatch, check Relay round trip and both failed-transfer paths.
    super::transfer::power_relay(app.world_mut());
    assert_failed_transfer_preserves_lighting_and_lights(&mut app, surface_counts);
    assert!(
        !app.world()
            .resource::<Assets<bevy::gltf::Gltf>>()
            .contains(nest),
        "requesting another interior releases the unused nest model"
    );
    assert_transfer_snaps_before_reveal(
        &mut app,
        (AreaId::NivalisBasin, "hatch"),
        AreaId::OldRelay,
        LightingProfileId::OldRelay,
        false,
    );
    assert_transfer_snaps_before_reveal(
        &mut app,
        (AreaId::OldRelay, "exit"),
        AreaId::NivalisBasin,
        LightingProfileId::NivalisCourtyard,
        true,
    );
    assert_eq!(count_area_lights(app.world_mut()), surface_counts);
}

fn assert_constant_boundary(
    app: &mut App,
    a_pos: Vec3,
    a_profile: crate::world::lighting::LightingProfileId,
    b_pos: Vec3,
    b_profile: crate::world::lighting::LightingProfileId,
    label: &str,
) {
    assert_one_way_constant(app, a_pos, a_profile, b_pos, b_profile, label);
    assert_one_way_constant(app, b_pos, b_profile, a_pos, a_profile, label);
}

fn assert_one_way_constant(
    app: &mut App,
    start: Vec3,
    start_profile: crate::world::lighting::LightingProfileId,
    end: Vec3,
    end_profile: crate::world::lighting::LightingProfileId,
    label: &str,
) {
    use crate::world::lighting::{LightingProfileId, LightingState, lighting_preset};
    super::outpost::place_player(app, start + Vec3::Y * PLAYER_GROUND_OFFSET);
    app.update();
    let shared_preset = lighting_preset(LightingProfileId::SurfaceTrail);
    assert_eq!(
        lighting_preset(start_profile),
        shared_preset,
        "{label}: start preset must match shared trail preset"
    );
    assert_eq!(
        lighting_preset(end_profile),
        shared_preset,
        "{label}: end preset must match shared trail preset"
    );
    let initial = app.world().resource::<LightingState>();
    assert_eq!(
        initial.target_profile, start_profile,
        "{label}: start profile"
    );
    assert!(
        initial.current.approx_eq(shared_preset, 1e-4),
        "{label}: start lighting must match shared trail preset"
    );

    let distance = start.distance(end);
    let mut step_count: usize = 1;
    while f32::from(u16::try_from(step_count).expect("small test step")) * 0.4 < distance {
        step_count += 1;
    }
    let mut saw_target_change = false;
    for i in 1..=step_count {
        let t = f32::from(u16::try_from(i).expect("small step"))
            / f32::from(u16::try_from(step_count).expect("small step count"));
        let pos = start.lerp(end, t) + Vec3::Y * PLAYER_GROUND_OFFSET;
        app.world_mut().actor_data_mut::<Transform>().translation = pos;
        app.update();
        let state = app.world().resource::<LightingState>();
        assert!(
            state.current.approx_eq(shared_preset, 1e-4),
            "{label}: lighting shifted on step {i} (target_profile={:?})",
            state.target_profile
        );
        if state.target_profile == end_profile {
            saw_target_change = true;
        }
    }
    assert!(
        saw_target_change,
        "{label}: walk crossed into {end_profile:?}"
    );
}

fn assert_boundary_blend(
    app: &mut App,
    a_pos: Vec3,
    a_profile: crate::world::lighting::LightingProfileId,
    b_pos: Vec3,
    b_profile: crate::world::lighting::LightingProfileId,
    label: &str,
) {
    assert_one_way_blend(app, a_pos, a_profile, b_pos, b_profile, label);
    assert_one_way_blend(app, b_pos, b_profile, a_pos, a_profile, label);
}

fn assert_one_way_blend(
    app: &mut App,
    start: Vec3,
    start_profile: crate::world::lighting::LightingProfileId,
    end: Vec3,
    end_profile: crate::world::lighting::LightingProfileId,
    label: &str,
) {
    use crate::world::lighting::{LightingState, lighting_preset};
    super::outpost::place_player(app, start + Vec3::Y * PLAYER_GROUND_OFFSET);
    app.update();
    let initial = app.world().resource::<LightingState>().target_profile;
    assert_eq!(initial, start_profile, "{label}: start profile");

    let start_preset = lighting_preset(start_profile);
    let end_preset = lighting_preset(end_profile);
    let distance = start.distance(end);
    let mut step_count: usize = 1;
    while f32::from(u16::try_from(step_count).expect("small test step")) * 0.4 < distance {
        step_count += 1;
    }
    let mut saw_mid_blend = false;
    for i in 1..=step_count {
        let t = f32::from(u16::try_from(i).expect("small step"))
            / f32::from(u16::try_from(step_count).expect("small step count"));
        let pos = start.lerp(end, t) + Vec3::Y * PLAYER_GROUND_OFFSET;
        app.world_mut().actor_data_mut::<Transform>().translation = pos;
        app.update();
        let state = app.world().resource::<LightingState>();
        if state.target_profile == end_profile && !saw_mid_blend {
            assert!(
                !state.current.approx_eq(start_preset, 1e-4)
                    && !state.current.approx_eq(end_preset, 1e-4),
                "{label}: crossing into {end_profile:?} must blend smoothly instead of popping"
            );
            saw_mid_blend = true;
            break;
        }
    }
    assert!(saw_mid_blend, "{label}: walk crossed into {end_profile:?}");
    step_until(app, 250, |world| {
        world
            .resource::<LightingState>()
            .current
            .approx_eq(end_preset, 1e-3)
    });
}

fn assert_inn_doorway_walk(app: &mut App) {
    use crate::world::lighting::{
        INN_DOORWAY_INSIDE_M, INN_DOORWAY_OUTSIDE_M, InnDoorway, LightingProfileId,
        inn_doorway_mix, lighting_preset,
    };

    let (doorway, inward, floor_y, inn_radius) = {
        let world = app.world_mut();
        let transform = world
            .query_filtered::<&GlobalTransform, With<InnDoorway>>()
            .single(world)
            .expect("Nivalis Basin Crossing Inn must place the InnDoorway anchor");
        let inn = world
            .resource::<Locations>()
            .locations
            .iter()
            .find(|location| location.id == ContentId::new("inn"))
            .expect("shipped inn location");
        (
            transform.translation(),
            transform.back().xz().normalize_or(Vec2::Y),
            inn.position_world(world.resource::<crate::content::Areas>())
                .expect("inn center")[1],
            inn.radius_m,
        )
    };

    let trail_preset = lighting_preset(LightingProfileId::SurfaceTrail);
    let interior_preset = lighting_preset(LightingProfileId::InnInterior);
    let offset_along = |along: f32| {
        let xz = doorway.xz() + inward * along;
        Vec3::new(xz.x, floor_y, xz.y)
    };

    let road_start = offset_along(-(inn_radius + 2.0));
    let inside_end = offset_along(INN_DOORWAY_INSIDE_M + 3.0);
    let doorway_spot = offset_along(0.0);

    assert_inn_walk_in(app, road_start, inside_end, trail_preset, interior_preset);
    assert_inn_walk_out(app, inside_end, road_start, trail_preset);

    let expected_mix = inn_doorway_mix(doorway_spot, doorway, inward);
    let expected_doorway = trail_preset.lerp(interior_preset, expected_mix);
    let expected_sky = 1.0 - expected_mix;
    let (in_lighting, in_sky) = settle_inn_doorway_from(
        app,
        offset_along(-(INN_DOORWAY_OUTSIDE_M + 2.0)),
        doorway_spot,
        expected_doorway,
        expected_sky,
    );
    let (out_lighting, out_sky) = settle_inn_doorway_from(
        app,
        offset_along(INN_DOORWAY_INSIDE_M + 2.0),
        doorway_spot,
        expected_doorway,
        expected_sky,
    );
    assert!(
        !in_lighting.approx_eq(trail_preset, 0.5) && !in_lighting.approx_eq(interior_preset, 0.5),
        "stopping in the doorway must hold partway lighting"
    );
    assert!(in_sky > 0.05 && in_sky < 0.95);
    assert!(
        in_lighting.approx_eq(out_lighting, 1e-3),
        "doorway lighting must match from both directions"
    );
    assert!(
        (in_sky - out_sky).abs() <= 1e-3,
        "doorway sky fraction must match from both directions ({in_sky} vs {out_sky})"
    );
}

fn assert_inn_walk_in(
    app: &mut App,
    road_start: Vec3,
    inside_end: Vec3,
    trail_preset: crate::world::lighting::LocationLighting,
    interior_preset: crate::world::lighting::LocationLighting,
) {
    use crate::world::lighting::{LightingProfileId, LightingState};

    super::outpost::place_player(app, road_start + Vec3::Y * PLAYER_GROUND_OFFSET);
    app.update();
    {
        let state = app.world().resource::<LightingState>();
        assert_eq!(state.target_profile, LightingProfileId::SurfaceTrail);
        assert!(state.current.approx_eq(trail_preset, 1e-4));
        assert!((state.current_sky_fraction - 1.0).abs() <= 1e-4);
    }

    let steps = walk_steps(road_start, inside_end);
    let mut prev_brightness = trail_preset.ambient_brightness;
    let mut prev_sky = 1.0_f32;
    let mut saw_threshold = false;
    let mut saw_partway = false;
    for i in 1..=steps {
        let t = f32::from(u16::try_from(i).expect("small step"))
            / f32::from(u16::try_from(steps).expect("small step count"));
        app.world_mut().actor_data_mut::<Transform>().translation =
            road_start.lerp(inside_end, t) + Vec3::Y * PLAYER_GROUND_OFFSET;
        app.update();
        let state = app.world().resource::<LightingState>();
        if state.target_profile != LightingProfileId::InnInterior {
            saw_threshold |= state.target_profile == LightingProfileId::InnThreshold;
            assert!(
                state.current.approx_eq(trail_preset, 1e-4),
                "inn approach must stay on trail preset before the canopy (step {i}, profile={:?})",
                state.target_profile
            );
            assert!(
                (state.current_sky_fraction - 1.0).abs() <= 1e-4,
                "sky light must stay full before the canopy (step {i})"
            );
        }
        assert!(
            state.current.ambient_brightness >= prev_brightness - 1e-4,
            "entering the inn must not decrease lighting mix (step {i}: {} < {prev_brightness})",
            state.current.ambient_brightness
        );
        assert!(
            state.current_sky_fraction <= prev_sky + 1e-4,
            "entering the inn must not increase sky fraction (step {i}: {} > {prev_sky})",
            state.current_sky_fraction
        );
        if state.current.ambient_brightness > trail_preset.ambient_brightness + 0.5
            && state.current.ambient_brightness < interior_preset.ambient_brightness - 0.5
        {
            saw_partway = true;
        }
        prev_brightness = state.current.ambient_brightness;
        prev_sky = state.current_sky_fraction;
    }
    assert!(
        saw_threshold,
        "inn approach must still select InnThreshold for wind exposure"
    );
    assert!(
        saw_partway,
        "walking through the inn doorway must pass through partial lighting"
    );
    step_until(app, 250, |world| {
        let state = world.resource::<LightingState>();
        state.current.approx_eq(interior_preset, 1e-3) && state.current_sky_fraction <= 1e-3
    });
}

fn assert_inn_walk_out(
    app: &mut App,
    inside_end: Vec3,
    road_start: Vec3,
    trail_preset: crate::world::lighting::LocationLighting,
) {
    use crate::world::lighting::LightingState;

    let steps = walk_steps(inside_end, road_start);
    let mut prev_brightness = app
        .world()
        .resource::<LightingState>()
        .current
        .ambient_brightness;
    let mut prev_sky = app.world().resource::<LightingState>().current_sky_fraction;
    for i in 1..=steps {
        let t = f32::from(u16::try_from(i).expect("small step"))
            / f32::from(u16::try_from(steps).expect("small step count"));
        app.world_mut().actor_data_mut::<Transform>().translation =
            inside_end.lerp(road_start, t) + Vec3::Y * PLAYER_GROUND_OFFSET;
        app.update();
        let state = app.world().resource::<LightingState>();
        assert!(
            state.current.ambient_brightness <= prev_brightness + 1e-4,
            "leaving the inn must not increase lighting mix (step {i}: {} > {prev_brightness})",
            state.current.ambient_brightness
        );
        assert!(
            state.current_sky_fraction >= prev_sky - 1e-4,
            "leaving the inn must not decrease sky fraction (step {i}: {} < {prev_sky})",
            state.current_sky_fraction
        );
        prev_brightness = state.current.ambient_brightness;
        prev_sky = state.current_sky_fraction;
    }
    step_until(app, 250, |world| {
        let state = world.resource::<LightingState>();
        state.current.approx_eq(trail_preset, 1e-3)
            && (state.current_sky_fraction - 1.0).abs() <= 1e-3
    });
}

fn settle_inn_doorway_from(
    app: &mut App,
    start: Vec3,
    doorway_spot: Vec3,
    expected_lighting: crate::world::lighting::LocationLighting,
    expected_sky: f32,
) -> (crate::world::lighting::LocationLighting, f32) {
    use crate::world::lighting::LightingState;

    super::outpost::place_player(app, start + Vec3::Y * PLAYER_GROUND_OFFSET);
    app.update();
    let approach_steps = walk_steps(start, doorway_spot);
    for i in 1..=approach_steps {
        let t = f32::from(u16::try_from(i).expect("small step"))
            / f32::from(u16::try_from(approach_steps).expect("small step count"));
        app.world_mut().actor_data_mut::<Transform>().translation =
            start.lerp(doorway_spot, t) + Vec3::Y * PLAYER_GROUND_OFFSET;
        app.update();
    }
    step_until(app, 250, |world| {
        let state = world.resource::<LightingState>();
        state.current.approx_eq(expected_lighting, 1e-4)
            && (state.current_sky_fraction - expected_sky).abs() <= 1e-4
    });
    let state = app.world().resource::<LightingState>();
    (state.current, state.current_sky_fraction)
}

fn walk_steps(start: Vec3, end: Vec3) -> usize {
    let distance = start.distance(end);
    let mut steps: usize = 1;
    while f32::from(u16::try_from(steps).expect("small test step")) * 0.4 < distance {
        steps += 1;
    }
    steps
}

fn assert_transfer_snaps_before_reveal(
    app: &mut App,
    (source, portal): (AreaId, &str),
    destination: AreaId,
    profile: crate::world::lighting::LightingProfileId,
    outdoors: bool,
) {
    let entity = portal_entity(app.world_mut(), source, portal);
    app.world_mut().trigger(UseDungeonTarget(entity));
    let mut saw_reveal = false;
    step_until(app, 5_000, |world| {
        let revealing = world
            .resource::<crate::world::transfer::Transfer>()
            .revealing();
        if revealing && *world.resource::<State<GameState>>().get() == GameState::Transferring {
            saw_reveal = true;
            true
        } else {
            false
        }
    });
    assert!(saw_reveal, "transfer must expose revealing() phase");
    // `transfer::drive` flips `Phase::FadeIn(0.0)` in `Last` while leaving the black
    // curtain opaque (alpha 1.0); step one frame so `PostUpdate::sync_lighting` snaps
    // the camera on the first reveal frame before the fade returns to Playing.
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Transferring,
        "destination lighting must snap before leaving Transferring"
    );
    assert_sky_light(app.world_mut(), outdoors, profile);
    wait_for_transfer(app, destination);
    assert_sky_light(app.world_mut(), outdoors, profile);
}

fn count_area_lights(world: &mut World) -> (usize, usize) {
    let instance = world
        .query_filtered::<Entity, With<AreaInstance>>()
        .single(world)
        .expect("one resident AreaInstance");
    let points = world
        .query_filtered::<&crate::world::AreaMember, With<PointLight>>()
        .iter(world)
        .inspect(|owner| assert_eq!(owner.0, instance))
        .count();
    let rects = world
        .query_filtered::<&crate::world::AreaMember, With<bevy::light::RectLight>>()
        .iter(world)
        .inspect(|owner| assert_eq!(owner.0, instance))
        .count();
    let total_rects = world
        .query_filtered::<(), With<bevy::light::RectLight>>()
        .iter(world)
        .count();
    assert_eq!(
        total_rects, rects,
        "no unowned RectLights may leak across transfers"
    );
    (points, rects)
}

fn wait_for_area_build_started(app: &mut App, area: AreaId) -> Entity {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let mut destination = None;
    step_until(app, 100_000, |world| {
        assert!(
            std::time::Instant::now() < deadline,
            "build start for {area:?} timed out"
        );
        destination = world
            .query::<(Entity, &AreaInstance)>()
            .iter(world)
            .find_map(|(entity, instance)| (instance.area == area).then_some(entity));
        destination.is_some()
    });
    destination.expect("destination build started")
}

fn assert_failed_transfer_preserves_lighting_and_lights(
    app: &mut App,
    surface_counts: (usize, usize),
) {
    use crate::world::lighting::LightingProfileId;
    let relay_origin = super::area_origin(app.world(), AreaId::OldRelay);
    let hatch = crate::campaign_sites::relay_hatch_mouth(app.world().resource());
    super::outpost::place_player(app, hatch + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 2.0));
    app.update();
    assert_sky_light(app.world_mut(), true, LightingProfileId::NivalisCourtyard);
    let hatch = portal_entity(app.world_mut(), AreaId::NivalisBasin, "hatch");

    // Failed preparation before teardown.
    super::area_instances::break_destination(app.world_mut(), AreaId::OldRelay);
    app.world_mut().trigger(UseDungeonTarget(hatch));
    wait_for_transfer(app, AreaId::NivalisBasin);
    assert_sky_light(app.world_mut(), true, LightingProfileId::NivalisCourtyard);
    assert_eq!(count_area_lights(app.world_mut()), surface_counts);
    tap_key(app, KeyCode::KeyE, "e");

    // Failed landing after teardown + Nivalis Basin rebuild.
    app.world_mut().trigger(UseDungeonTarget(hatch));
    let destination = wait_for_area_build_started(app, AreaId::OldRelay);
    let blocker = app
        .world_mut()
        .spawn((
            crate::world::AreaMember(destination),
            RigidBody::Static,
            Collider::cuboid(1.0, 3.0, 1.0),
            Transform::from_translation(relay_origin + Vec3::new(0.0, 1.5, -2.65)),
        ))
        .id();
    wait_for_transfer(app, AreaId::NivalisBasin);
    assert!(app.world().get_entity(blocker).is_err());
    assert_sky_light(app.world_mut(), true, LightingProfileId::NivalisCourtyard);
    assert_eq!(count_area_lights(app.world_mut()), surface_counts);
    tap_key(app, KeyCode::KeyE, "e");
}

#[test]
fn fall_outside_map_resumes_on_ground_at_the_area_entry_without_a_transfer() {
    let mut app = playing_game();
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    descend_into_worm_nest_from_cove(&mut app);
    let world = app.world_mut();
    let source = world
        .query_filtered::<Entity, With<AreaInstance>>()
        .single(world)
        .expect("the interior is resident");
    let player = world.player_entity();
    let health = world.actor_data::<Health>().current();
    let day = world.resource::<RespawnClock>().day();

    // Falling far below the interior terrain returns the player to where
    // they entered the Worm Nest: same instance, no transfer, live
    // progress (health, day) kept.
    world.actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(&mut app, 200, |world| {
        world.actor_data::<Player>().area == AreaId::WormNest
            && !world.resource::<crate::world::transfer::Transfer>().busy()
            && world.actor_data::<Player>().grounded
            && world
                .actor_data::<Transform>()
                .translation
                .xz()
                .distance((area_origin + INTERIOR_LANDING_LOCAL).xz())
                < 0.15
    });
    let world = app.world();
    assert!(world.get::<AreaInstance>(source).is_some());
    assert_eq!(world.player_entity(), player);
    assert_eq!(world.actor_data::<Health>().current(), health);
    assert_eq!(world.resource::<RespawnClock>().day(), day);
    assert_eq!(world.actor_data::<Player>().area, AreaId::WormNest);
}

#[test]
fn nest_round_trip_restores_wounds_at_posts_and_keeps_remaining_loot() {
    let mut app = playing_game();
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // A checkpoint for the round trip to leave alone.
    crate::headless_harness::sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    let checkpoint = active_checkpoint(app.world());
    let save_directory = app
        .world()
        .resource::<crate::save::SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let saved_files = save_files(&save_directory);
    assert_eq!(saved_files.len(), 1);
    descend_into_worm_nest_from_cove(&mut app);
    let worm_id = EncounterId::Added(ContentId::new("worm_nest_west_alcove_centiworm"));
    let queen_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    let worm = super::encounter(app.world_mut(), worm_id);
    let queen = super::encounter(app.world_mut(), queen_id);
    let home = app
        .world()
        .get::<Transform>(worm)
        .expect("centiworm post")
        .translation;
    app.world_mut()
        .get_mut::<Transform>(worm)
        .expect("centiworm pose")
        .translation += Vec3::X;
    let mut health = app
        .world_mut()
        .get_mut::<Health>(worm)
        .expect("centiworm health");
    let wounded = health.maximum() / 2.0;
    health.set_current(wounded);
    defeat_encounter_with_hit(&mut app, queen);
    let loot = {
        let mut loot = app
            .world_mut()
            .get_mut::<CorpseLoot>(queen)
            .expect("queen loot");
        loot.stacks.remove(0);
        assert!(!loot.stacks.is_empty());
        loot.stacks.clone()
    };
    let loose_position = area_origin + INTERIOR_LANDING_LOCAL + Vec3::X;
    let loose_stack = crate::inventory::Pickup {
        item: ItemKind::Battery,
        quantity: 3,
    };
    let world = app.world_mut();
    let scene = crate::inventory::pickup_scene(
        world.resource::<crate::loading::GameAssets>(),
        world.resource::<Assets<bevy::gltf::Gltf>>(),
        loose_stack.item,
    );
    let loose = crate::inventory::spawn_pickup_with_scene(
        &mut world.commands(),
        scene,
        "Interior test drop".into(),
        loose_stack,
        AreaId::WormNest,
        loose_position,
    );
    world.flush();
    let xp = earned_xp(app.world());
    climb_out_of_worm_nest(&mut app);
    assert!(app.world().get_entity(loose).is_err());
    descend_into_worm_nest_from_cove(&mut app);
    let rebuilt_worm = super::encounter(app.world_mut(), worm_id);
    let rebuilt_queen = super::encounter(app.world_mut(), queen_id);
    let world = app.world_mut();
    assert_eq!(
        world
            .get::<Health>(rebuilt_worm)
            .expect("rebuilt health")
            .current(),
        wounded
    );
    assert!(
        world
            .get::<Transform>(rebuilt_worm)
            .expect("rebuilt post")
            .translation
            .distance(home)
            < 0.05
    );
    assert!(world.get::<Dead>(rebuilt_queen).is_some());
    assert_eq!(
        world
            .get::<CorpseLoot>(rebuilt_queen)
            .expect("rebuilt corpse loot")
            .stacks,
        loot
    );
    assert_eq!(earned_xp(world), xp);
    assert_eq!(
        world
            .query::<(&crate::inventory::Pickup, &Transform)>()
            .iter(world)
            .filter(|(stack, pose)| **stack == loose_stack && pose.translation == loose_position)
            .count(),
        1
    );
    assert_eq!(
        active_checkpoint(app.world()),
        checkpoint,
        "Area transfers must keep the rollback checkpoint"
    );
    assert_eq!(save_files(&save_directory), saved_files);
}

/// Identity of the rollback checkpoint.
fn active_checkpoint(world: &World) -> usize {
    let run = world.resource::<RunSave>();
    std::ptr::from_ref(run.checkpoint().expect("active checkpoint")).addr()
}

/// Every save on disk with its bytes.
fn save_files(directory: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    std::fs::read_dir(directory)
        .expect("save directory")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "save"))
        .map(|path| {
            let bytes = std::fs::read(&path).expect("save file");
            (path, bytes)
        })
        .collect()
}

fn hud_region_label(app: &mut App) -> String {
    let world = app.world_mut();
    world
        .query_filtered::<&Text, With<RegionText>>()
        .single(world)
        .expect("HUD region label")
        .0
        .clone()
}

fn assert_surface_pin_and_rejections(app: &mut App) {
    let worm_nest_id = ContentId::new("worm_nest");
    let before_xp = earned(
        app.world().actor_data::<Experience>(),
        app.world().actor_data::<CharacterProgress>(),
    );
    let pin_xp = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == worm_nest_id)
        .map(|location| {
            assert_eq!(location.area, AreaId::NivalisBasin);
            location.xp
        })
        .expect("shipped worm_nest location");

    let ledge_floor = crate::headless_harness::worm_nest_return_floor(app);
    let ledge = ledge_floor + Vec3::Y * PLAYER_GROUND_OFFSET;
    let entrance = crate::campaign_sites::worm_nest_entrance(app.world().resource());
    super::outpost::place_player(app, ledge);
    assert!(
        app.world()
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&worm_nest_id),
        "surface cove ledge must still discover the surface worm_nest pin"
    );
    assert!(
        earned(
            app.world().actor_data::<Experience>(),
            app.world().actor_data::<CharacterProgress>(),
        ) >= before_xp + u64::from(pin_xp)
    );
    assert_eq!(hud_region_label(app), "WORM NEST");
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_entrance"
        )))
    );

    // Out of range must not expose the entrance or transfer on Interact.
    super::outpost::place_player(app, ledge + Vec3::new(4.5, 0.0, 0.0));
    assert_ne!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_entrance"
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );

    // LOS obstruction between return ledge and entrance must block interaction.
    super::outpost::place_player(app, ledge);
    let wall_pos = ledge_floor.midpoint(entrance).with_y(entrance.y + 1.04);
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(0.3, 3.0, 4.0),
            Transform::from_translation(wall_pos),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    assert_ne!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_entrance"
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
    app.world_mut().despawn(wall);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_entrance"
        )))
    );

    // Wrong-area return trigger must fail while in Nivalis Basin, and no rejection advances entry.
    app.world_mut()
        .trigger(UseDungeonTarget(Entity::PLACEHOLDER));
    app.update();
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredWormNest)
    );
}

fn assert_descend_cycle_and_reset(app: &mut App) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    use bevy::input::ButtonState;

    let mut renewals = app
        .world()
        .resource::<Messages<RenewArea>>()
        .get_cursor_current();
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    assert!(app.world().actor_data::<Dodge>().active());

    tap_key(app, KeyCode::KeyE, "e");
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();
    wait_for_transfer(app, AreaId::WormNest);

    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::WormNest);
    assert!(!world.actor_data::<Dodge>().active());
    assert!(world.actor_data::<Player>().velocity.xz().length() < 0.01);
    assert_eq!(world.actor_data::<Player>().pace, Pace::Walk);
    assert_eq!(world.resource::<Orbit>().yaw, 0.0);
    assert_eq!(
        world.resource::<Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    assert_eq!(world.resource::<RespawnClock>().day(), 0);
    assert_eq!(
        renewals
            .read(world.resource::<Messages<RenewArea>>())
            .count(),
        0
    );
    let journal = world.resource::<QuestJournal>();
    assert!(journal.is_location_discovered(crate::worm_nest::LOCATION_ID));
    assert!(journal.has_occurred(QuestAction::EnteredWormNest));
    assert!(!journal.has_occurred(QuestAction::EnteredRelay));
    assert!(!journal.has_fact(crate::quest::FactId::new("reported_archive_hushcap")));
    assert!(!journal.has_occurred(QuestAction::InspectedSealedHatch));

    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    app.update();
    let landing = app.world().actor_data::<Transform>().translation;
    let expected = area_origin + INTERIOR_LANDING_LOCAL;
    assert!(
        landing.xz().distance(expected.xz()) < 0.15,
        "descend landing {landing} must match interior landing {expected}"
    );
    assert!((landing.y - (expected.y + PLAYER_GROUND_OFFSET)).abs() < 0.15);
    assert_eq!(hud_region_label(app), "THE WORM NEST");
}

fn assert_interior_rejections_and_return(app: &mut App) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // Out of range at interior landing (distance 4.5 m from return shaft).
    assert_eq!(app.world().resource::<Nearby>().0, None);
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::WormNest);

    // Wrong-area entrance trigger must fail while inside Area::WormNest.
    app.world_mut()
        .trigger(UseDungeonTarget(Entity::PLACEHOLDER));
    app.update();
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::WormNest);

    let approach = area_origin + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8);
    super::outpost::place_player(app, approach);
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_exit"
        )))
    );

    // Obstructed return target blocks interaction without changing area.
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 3.0, 0.3),
            Transform::from_translation(
                area_origin + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, 0.8, -0.9),
            ),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.world().resource::<Nearby>().0, None);
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::WormNest);
    app.world_mut().despawn(wall);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_exit"
        )))
    );

    // Start a weapon attack and cancel it cleanly during return transfer.
    let mut equipment = Equipment::default();
    equipment.slots.insert(
        EquipmentSlot::MainHand,
        ItemKind::parse("survey_pike").expect("survey pike item"),
    );
    app.world_mut()
        .set_player_data((equipment, WeaponStance::Drawn));
    app.update();
    super::trigger_mouse_click(app, MouseButton::Left);
    assert!(app.world().actor_data::<WeaponAttack>().active());

    let mut renewals = app
        .world()
        .resource::<Messages<RenewArea>>()
        .get_cursor_current();
    tap_key(app, KeyCode::KeyE, "e");

    wait_for_transfer(app, AreaId::NivalisBasin);
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::NivalisBasin);
    assert!(!world.actor_data::<WeaponAttack>().active());
    assert!(
        (world.resource::<Orbit>().yaw - (-std::f32::consts::FRAC_PI_2)).abs() < 0.001,
        "return must turn the camera east across the shelf"
    );
    assert_eq!(
        world.resource::<Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    assert_eq!(world.resource::<RespawnClock>().day(), 0);
    assert_eq!(
        renewals
            .read(world.resource::<Messages<RenewArea>>())
            .count(),
        0
    );
    assert!(
        !world
            .resource::<QuestJournal>()
            .has_fact(crate::quest::FactId::new("reported_archive_hushcap"))
    );

    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    app.update();
    let landing = app.world().actor_data::<Transform>().translation;
    let return_probe = crate::campaign_sites::worm_nest_return_probe(app.world().resource());
    assert!(
        landing.xz().distance(return_probe.xz()) < 0.15,
        "return landing {landing} must sit on surface return ledge under {return_probe}"
    );
    assert_eq!(hud_region_label(app), "WORM NEST");
}

fn player_at_interior_landing(world: &World, area_origin: Vec3) -> bool {
    world
        .actor_data::<Transform>()
        .translation
        .xz()
        .distance((area_origin + INTERIOR_LANDING_LOCAL).xz())
        < 0.15
}

fn assert_reentry_failed_probe_and_fall_recovery(app: &mut App) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // Reenter via KeyE and verify second interior landing is also stable.
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_entrance"
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::WormNest);
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::WormNest);
    assert!(player_at_interior_landing(app.world(), area_origin));

    // Return to surface before removing interior floor collision.
    super::outpost::place_player(
        app,
        area_origin + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8),
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::NivalisBasin);
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );

    // Block the destination capsule after the source is gone, forcing a rebuild of the source.
    let before = app.world().actor_data::<Transform>().translation;
    let stale = portal_entity(app.world_mut(), AreaId::NivalisBasin, "worm_nest_entrance");
    tap_key(app, KeyCode::KeyE, "e");
    let mut destination = None;
    step_until(app, 100, |world| {
        destination = world
            .query::<(Entity, &AreaInstance)>()
            .iter(world)
            .find_map(|(entity, instance)| (instance.area == AreaId::WormNest).then_some(entity));
        destination.is_some()
    });
    let blocker = app
        .world_mut()
        .spawn((
            crate::world::AreaMember(destination.expect("destination build started")),
            RigidBody::Static,
            Collider::cuboid(1.0, 2.0, 1.0),
            Transform::from_translation(area_origin + INTERIOR_LANDING_LOCAL + Vec3::Y),
        ))
        .id();
    wait_for_transfer(app, AreaId::NivalisBasin);
    assert_sky_light(
        app.world_mut(),
        true,
        crate::world::lighting::LightingProfileId::SurfaceTrail,
    );
    assert!(app.world().get_entity(blocker).is_err());
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::NivalisBasin);
    let after = world.actor_data::<Transform>().translation;
    assert!(
        after.distance(before) < 0.02,
        "failed ground probe must leave player near source {before}, got {after}"
    );
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(
            world
                .resource::<DialogueCatalog>()
                .notice_text(NoticeId::WormNestBurrowObstructed)
        )
    );
    tap_key(app, KeyCode::KeyE, "e");
    app.world_mut().trigger(UseDungeonTarget(stale));
    app.update();
    assert!(
        !app.world()
            .resource::<crate::world::transfer::Transfer>()
            .busy()
    );

    // Falling outside the map returns the player to where they entered
    // the Worm Nest, without a transfer and without rolling back progress.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    let worm = super::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    app.world_mut().entity_mut(worm).insert(Dead);
    descend_into_worm_nest_from_cove(app);
    // Ordinary interior route coordinates sit inside the resident
    // terrain bounds, so fall recovery never triggers on solid ground.
    let bounds = {
        let world = app.world_mut();
        world
            .query::<&AreaInstance>()
            .iter(world)
            .find(|instance| instance.area == AreaId::WormNest)
            .and_then(|instance| instance.terrain_bounds())
            .expect("resident Worm Nest registers terrain bounds")
    };
    for local in [
        INTERIOR_LANDING_LOCAL,
        GALLERY_CENTER_LOCAL,
        VAULTED_CAVERN_CENTER_LOCAL,
        APPROACH_CORNER_LOCAL,
        REVEAL_POINT_LOCAL,
        BROODMOTHER_ANCHOR_LOCAL,
    ] {
        assert!(
            !crate::world::fallen_outside(bounds, area_origin + local + Vec3::Y),
            "interior point {local} must sit inside the Worm Nest terrain bounds"
        );
    }
    app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(app, 200, |world| {
        let player = world.actor_data::<Player>();
        player.area == AreaId::WormNest && player_at_interior_landing(world, area_origin)
    });
    let world = app.world_mut();
    assert_eq!(world.actor_data::<Player>().area, AreaId::WormNest);
    assert!(player_at_interior_landing(world, area_origin));
    assert!(
        world
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&ContentId::new("worm_nest"))
    );
    assert!(
        world
            .resource::<QuestJournal>()
            .has_fact(crate::quest::TALKED_TO_NEMI)
    );
    // Live progress kept: the surface worm killed before descending is
    // still dead when the player returns without a reload.
    super::outpost::place_player(
        app,
        area_origin + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8),
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::NivalisBasin);
    let world = app.world_mut();
    let rebuilt = super::encounter(world, EncounterId::Added(ContentId::new("near_trail_worm")));
    assert!(world.get::<Dead>(rebuilt).is_some());
}

#[test]
fn centiworm_ambush_combat_death_fade_loot_and_renewal() {
    let mut app = playing_game();
    descend_into_worm_nest_from_cove(&mut app);
    assert_centiworms_spawn_grounded_and_route_clear(&mut app);

    let centiworm = enemy_melee(
        app.world()
            .resource::<crate::content::Enemies>()
            .get(crate::content::EnemyArchetype::Centiworm.id())
            .expect("shipped centiworm catalog definition"),
        crate::centiworm::GROUND_OFFSET,
    );
    let west_id = EncounterId::Added(ContentId::new("worm_nest_west_alcove_centiworm"));
    let west = super::encounter(app.world_mut(), west_id);
    let home = app
        .world()
        .get::<Transform>(west)
        .expect("west centiworm home")
        .translation;
    assert_centiworm_pursuit_hit_miss_and_return(&mut app, west, &centiworm);
    assert_centiworm_death_fade_loot_and_renewal(&mut app, west_id, west, home, &centiworm);
}

fn assert_centiworms_spawn_grounded_and_route_clear(app: &mut App) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let placements = [
        "worm_nest_west_alcove_centiworm",
        "worm_nest_east_pocket_centiworm",
        "worm_nest_bend_centiworm",
    ];
    for id in placements {
        let entity = super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id)));
        let world = app.world();
        assert!(world.get::<crate::centiworm::Centiworm>(entity).is_some());
        assert!(world.get::<Worm>(entity).is_none());
        assert!(world.get::<Collider>(entity).is_some());
        assert!(world.get::<WormMouth>(entity).is_some());
        let y = world
            .get::<Transform>(entity)
            .expect("centiworm transform")
            .translation
            .y;
        assert!(
            (y - (area_origin.y + crate::centiworm::GROUND_OFFSET)).abs() < 0.1,
            "centiworm {id} at y={y} must rest cleanly on the Worm Nest floor"
        );
    }

    let centiworm_body = crate::centiworm::collider();
    let step_y = Vec3::Y * crate::centiworm::GROUND_OFFSET;
    let route = [
        (
            "west alcove -> gallery",
            WEST_ALCOVE_LOCAL,
            Vec3::new(0.0, 0.0, -16.0),
        ),
        (
            "gallery -> east side pocket",
            Vec3::new(0.0, 0.0, -20.0),
            EAST_SIDE_POCKET_LOCAL,
        ),
        (
            "gallery -> vaulted cavern",
            Vec3::new(0.0, 0.0, -16.0),
            VAULTED_CAVERN_CENTER_LOCAL,
        ),
        (
            "vaulted cavern -> approach bend",
            VAULTED_CAVERN_CENTER_LOCAL,
            APPROACH_BEND_MID_LOCAL,
        ),
        (
            "approach bend -> corner",
            APPROACH_BEND_MID_LOCAL,
            APPROACH_CORNER_LOCAL,
        ),
    ];
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >| {
                let filter = static_filter_query(&actors);
                assert!(
                    spatial
                        .cast_shape(
                            &centiworm_body,
                            area_origin + WEST_ALCOVE_LOCAL + step_y,
                            Quat::IDENTITY,
                            Dir3::NEG_X,
                            &ShapeCastConfig::from_max_distance(4.0),
                            &filter,
                        )
                        .is_some(),
                    "compound centiworm collider positive control must hit the west alcove wall"
                );
                for (name, from, to) in route {
                    assert_capsule_segment(
                        &spatial,
                        &filter,
                        &centiworm_body,
                        area_origin + from + step_y,
                        area_origin + to + step_y,
                        name,
                    );
                }
            },
        )
        .expect("centiworm route clearance probe must run");
}

fn assert_centiworm_pursuit_hit_miss_and_return(
    app: &mut App,
    west: Entity,
    centiworm: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    use bevy::input::ButtonState;

    // Isolate the Centiworm fight from the vestibule worms, whose longer sight and leash reach the gallery.
    for vestibule_id in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_vestibule_east_worm",
    ] {
        let worm = super::encounter(
            app.world_mut(),
            EncounterId::Added(ContentId::new(vestibule_id)),
        );
        app.world_mut().despawn(worm);
    }
    let throat_material = app
        .world()
        .get::<WormMouth>(west)
        .expect("west centiworm mouth material")
        .material
        .clone();
    let baseline_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("baseline throat material")
        .emissive;
    let home = app
        .world()
        .get::<Transform>(west)
        .expect("west centiworm home")
        .translation;
    app.world_mut().actor_data_mut::<Player>().area = AreaId::WormNest;
    let gallery = area_origin + Vec3::new(-0.5, PLAYER_GROUND_OFFSET, -16.0);
    super::outpost::place_player(app, gallery);
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;

    step_until(app, 200, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Pursuing | MeleePhase::Windup(_))
        )
    });
    step_until(app, 200, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });

    // Windup brightens the Centiworm's throat glow before strike contact.
    let before_hit = app.world().actor_data::<Health>().current();
    for _ in 0..2 {
        app.update();
    }
    let windup_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("windup throat material")
        .emissive;
    assert!(
        windup_emissive.red > baseline_emissive.red,
        "windup must brighten the Centiworm throat glow: baseline={baseline_emissive:?}, windup={windup_emissive:?}"
    );

    // Standing inside bite range lands the cataloged bite damage and resets throat brightness.
    step_until(app, 60, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    let recovery_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("recovery throat material")
        .emissive;
    assert_eq!(recovery_emissive, baseline_emissive);
    assert!(
        (before_hit
            - app.world().actor_data::<Health>().current()
            - f64::from(centiworm.bite.damage))
        .abs()
            < 0.001
    );

    // Dodging out of range during windup misses cleanly.
    step_until(app, 120, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let after_first = app.world().actor_data::<Health>().current();
    // Retreat north along the gallery (+Z) so east-pocket flankers stay out of sight.
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    step_until(app, 60, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();
    assert_eq!(app.world().actor_data::<Health>().current(), after_first);

    // A blocking collider interposed during windup also prevents contact.
    step_until(app, 150, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let player_pos = app.world().actor_data::<Transform>().translation;
    let worm_pos = app
        .world()
        .get::<Transform>(west)
        .expect("worm pose")
        .translation;
    let delta_xz = (player_pos - worm_pos).with_y(0.0);
    let wall_rotation =
        Dir3::new(delta_xz).map_or(Quat::IDENTITY, |dir| Quat::from_rotation_arc(Vec3::Z, *dir));
    let midpoint = (player_pos + worm_pos) * 0.5;
    let barrier = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 2.5, 0.2),
            Transform::from_translation(midpoint.with_y(area_origin.y + 1.0))
                .with_rotation(wall_rotation),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    step_until(app, 60, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    assert_eq!(app.world().actor_data::<Health>().current(), after_first);
    app.world_mut().despawn(barrier);
    app.update();

    // Disengaging beyond leash returns the Centiworm home to Waiting.
    super::outpost::place_player(
        app,
        area_origin + INTERIOR_LANDING_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    step_until(app, 300, |world| {
        world.get::<MeleePursuit>(west).map(|p| p.phase) == Some(MeleePhase::Waiting)
    });
    let settled = app
        .world()
        .get::<Transform>(west)
        .expect("returned centiworm pose")
        .translation;
    assert!(settled.xz().distance(home.xz()) < 0.35);
}

fn assert_centiworm_death_fade_loot_and_renewal(
    app: &mut App,
    west_id: EncounterId,
    west: Entity,
    home: Vec3,
    centiworm: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let throat_material = app
        .world()
        .get::<WormMouth>(west)
        .expect("centiworm warm throat bound")
        .material
        .clone();
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target: west,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(west).is_some());

    let world = app.world();
    assert!(world.get::<Collider>(west).is_none());
    let stacks = &world
        .get::<CorpseLoot>(west)
        .expect("centiworm corpse loot")
        .stacks;
    assert!(
        !centiworm.body.loot.is_empty()
            && stacks
                .iter()
                .any(|stack| stack.item == ItemKind::CentiwormChitin),
        "centiworm must drop cataloged centiworm_chitin loot"
    );
    assert_eq!(stacks.len(), centiworm.body.loot.len());
    for (stack, expected) in stacks.iter().zip(&centiworm.body.loot) {
        assert_eq!(crate::enemy::LootReward::Item(stack.item), expected.reward);
        assert!((expected.min..=expected.max).contains(&stack.quantity));
    }
    assert_eq!(
        world.resource::<RespawnClock>().last_kill(AreaId::WormNest),
        Some(0)
    );

    step_until(app, 120, |world| world.get::<WormMouth>(west).is_none());
    let faded = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("faded throat material");
    assert_eq!(faded.emissive, LinearRgba::BLACK);

    // Move back to the surface bed to trigger due sleep renewal for Area::WormNest.
    climb_out_of_worm_nest(app);
    sleep_days_at_outpost_bed(app, crate::save::RESPAWN_DAYS);
    descend_into_worm_nest_from_cove(app);
    step_until(app, 60, |world| {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .any(|(entity, id)| {
                *id == west_id
                    && entity != west
                    && world.get::<WormMouth>(entity).is_some()
                    && world
                        .get::<crate::enemy::RenewedEncounter>(entity)
                        .is_none()
            })
    });
    let renewed = super::encounter(app.world_mut(), west_id);
    assert_ne!(renewed, west);
    let world = app.world();
    assert!(world.get::<Dead>(renewed).is_none());
    assert!(world.get::<Collider>(renewed).is_some());
    assert!(world.get::<WormMouth>(renewed).is_some());
    let renewed_pos = world
        .get::<Transform>(renewed)
        .expect("renewed centiworm transform")
        .translation;
    assert!(renewed_pos.xz().distance(home.xz()) < 0.35);
    assert!((renewed_pos.y - (area_origin.y + crate::centiworm::GROUND_OFFSET)).abs() < 0.1);
    assert_eq!(
        world
            .get::<Health>(renewed)
            .expect("renewed centiworm health")
            .current(),
        f64::from(centiworm.body.health)
    );
}

#[test]
fn broodmother_single_chamber_combat_drones_consequential_save_and_renewal() {
    let mut app = playing_game();
    descend_into_worm_nest_from_cove(&mut app);
    let broodmother_def = enemy_melee(
        app.world()
            .resource::<crate::content::Enemies>()
            .get(crate::content::EnemyArchetype::Broodmother.id())
            .expect("shipped broodmother catalog definition"),
        crate::broodmother::GROUND_OFFSET,
    );
    let broodmother_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    let broodmother = super::encounter(app.world_mut(), broodmother_id);
    let drones = [
        "worm_nest_brood_west_drone",
        "worm_nest_brood_east_drone",
        "worm_nest_brood_south_drone",
    ]
    .map(|id| super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))));

    assert_broodmother_and_drones_spawn_grounded(&mut app, broodmother, &drones);
    assert_broodmother_chamber_combat(&mut app, broodmother, &broodmother_def);
    assert_broodmother_disengage_and_surface_reset(&mut app, broodmother);
    let broodmother = super::encounter(app.world_mut(), broodmother_id);
    let drones = [
        "worm_nest_brood_west_drone",
        "worm_nest_brood_east_drone",
        "worm_nest_brood_south_drone",
    ]
    .map(|id| super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))));
    assert_broodmother_defeat_loot_drones_renewal_and_checkpoint_reload(
        &mut app,
        broodmother_id,
        broodmother,
        &drones,
        &broodmother_def,
    );
}

fn assert_broodmother_and_drones_spawn_grounded(
    app: &mut App,
    broodmother: Entity,
    drones: &[Entity; 3],
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let world = app.world();
    assert!(
        world
            .get::<crate::broodmother::Broodmother>(broodmother)
            .is_some()
    );
    assert_eq!(
        world.get::<crate::enemy::EncounterClass>(broodmother),
        Some(&crate::enemy::EncounterClass::Consequential)
    );
    assert!(world.get::<Collider>(broodmother).is_some());
    assert!(world.get::<WormMouth>(broodmother).is_some());
    let queen_pose = *world
        .get::<Transform>(broodmother)
        .expect("broodmother transform");
    assert!(
        (queen_pose.translation.y - (area_origin.y + crate::broodmother::GROUND_OFFSET)).abs()
            < 0.1
    );
    assert!(
        crate::broodmother::sight_target(&queen_pose)
            .distance(area_origin + BROODMOTHER_SIGHT_TARGET_LOCAL)
            < 0.1
    );

    let vestibule = [
        "worm_nest_vestibule_west_worm",
        "worm_nest_vestibule_east_worm",
    ]
    .map(|id| super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))));
    for &entity in drones.iter().chain(vestibule.iter()) {
        let world = app.world();
        assert!(world.get::<Worm>(entity).is_some());
        assert_eq!(
            world.get::<crate::enemy::EncounterClass>(entity),
            Some(&crate::enemy::EncounterClass::Disposable)
        );
        let y = world
            .get::<Transform>(entity)
            .expect("drone worm transform")
            .translation
            .y;
        assert!((y - (area_origin.y + crate::worm::GROUND_OFFSET)).abs() < 0.1);
    }

    let spawned = [
        (broodmother, crate::broodmother::GROUND_OFFSET),
        (drones[0], crate::worm::GROUND_OFFSET),
        (drones[1], crate::worm::GROUND_OFFSET),
        (drones[2], crate::worm::GROUND_OFFSET),
        (vestibule[0], crate::worm::GROUND_OFFSET),
        (vestibule[1], crate::worm::GROUND_OFFSET),
    ];
    let sight_point = crate::broodmother::sight_target(&queen_pose);
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  bodies: Query<(&Transform, &Collider)>,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >| {
                let filter = static_filter_query(&actors);
                for (entity, expected_offset) in spawned {
                    let (pose, body) = bodies.get(entity).expect("spawned encounter body");
                    let origin = pose.translation + Vec3::Y;
                    let support = spatial
                        .cast_ray(origin, Dir3::NEG_Y, 3.0, true, &filter)
                        .expect("encounter must rest on walkable floor");
                    let offset = support.distance - 1.0;
                    assert!(
                        (offset - expected_offset).abs() < GROUND_TOLERANCE_M,
                        "encounter at {:?} ground offset {offset} must match {expected_offset}",
                        pose.translation
                    );
                    let obstacles = spatial.shape_intersections(
                        body,
                        pose.translation,
                        pose.rotation,
                        &SpatialQueryFilter::from_excluded_entities([entity, support.entity]),
                    );
                    assert!(
                        obstacles.is_empty(),
                        "encounter overlaps collider at {:?}: {obstacles:?}",
                        pose.translation
                    );
                }
                let occluded =
                    area_origin + APPROACH_BEND_MID_LOCAL + Vec3::Y * PLAYER_EYE_HEIGHT_M;
                let occluded_dir = Dir3::new(sight_point - occluded).expect("nonzero occluded ray");
                assert!(
                    spatial
                        .cast_ray(
                            occluded,
                            occluded_dir,
                            (sight_point - occluded).length(),
                            true,
                            &filter,
                        )
                        .is_some(),
                    "broodmother sight_target must remain occluded from the bend"
                );
                let visible = area_origin + REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_EYE_HEIGHT_M;
                let visible_dir = Dir3::new(sight_point - visible).expect("nonzero reveal ray");
                assert!(
                    spatial
                        .cast_ray(
                            visible,
                            visible_dir,
                            (sight_point - visible).length(),
                            true,
                            &filter,
                        )
                        .is_none(),
                    "broodmother sight_target must be visible from the reveal throat"
                );
            },
        )
        .expect("broodmother sight target ray probe must run");
}

fn assert_broodmother_chamber_combat(
    app: &mut App,
    broodmother: Entity,
    broodmother_def: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    use bevy::input::ButtonState;

    // Equip field spear to verify real shared melee retaliation during recovery.
    let items = app.world().resource::<crate::content::Items>().clone();
    {
        let world = app.world_mut();
        let (mut bag, mut equipment) = world
            .query_filtered::<(&mut Inventory, &mut Equipment), With<Player>>()
            .single_mut(world)
            .expect("one player with equipment");
        let spear = ItemKind::FieldSpear;
        assert!(bag.add(spear, 1, crate::content::test_items()));
        assert_eq!(equipment.equip(&mut bag, spear, 5, 5, &items), Ok(true));
    }
    app.world_mut().set_player_data(WeaponStance::Drawn);

    let throat_material = app
        .world()
        .get::<WormMouth>(broodmother)
        .expect("broodmother mouth material")
        .material
        .clone();
    let baseline_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("baseline throat")
        .emissive;

    app.world_mut().actor_data_mut::<Player>().area = AreaId::WormNest;
    super::outpost::place_player(
        app,
        area_origin + BROODMOTHER_ANCHOR_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;

    step_until(app, 200, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    for _ in 0..3 {
        app.update();
    }
    let windup_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("windup throat")
        .emissive;
    assert!(windup_emissive.red > baseline_emissive.red);

    // Standing in front inside slam range takes cataloged slam damage and resets glow on Recovery.
    let before_hit = app.world().actor_data::<Health>().current();
    let defense = app.world().actor_data::<crate::combat::Defense>().0;
    let expected_slam = f64::from(crate::combat::mitigated_damage(
        broodmother_def.bite.damage,
        defense,
    ));
    step_until(app, 100, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    assert!(
        (before_hit - app.world().actor_data::<Health>().current() - expected_slam).abs() < 0.001
    );
    assert_eq!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&throat_material)
            .expect("recovery throat")
            .emissive,
        baseline_emissive
    );

    // Strike the Broodmother with the drawn Survey Pike during her grounded recovery window.
    let queen_hp_before = app
        .world()
        .get::<Health>(broodmother)
        .expect("broodmother health")
        .current();
    super::trigger_mouse_click(app, MouseButton::Left);
    step_until(app, 80, |world| {
        !world.actor_data::<WeaponAttack>().active()
    });
    assert!(
        app.world()
            .get::<Health>(broodmother)
            .expect("broodmother health after strike")
            .current()
            < queen_hp_before
    );

    // Stepping backward with a dodge during windup avoids slam contact cleanly.
    step_until(app, 180, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let after_slam = app.world().actor_data::<Health>().current();
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    step_until(app, 100, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();
    assert!(app.world().actor_data::<Health>().current() >= after_slam);
}

fn assert_broodmother_disengage_and_surface_reset(app: &mut App, broodmother: Entity) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // Retreating into the reveal throat cancels an active windup and resets to her chamber post.
    super::outpost::place_player(
        app,
        area_origin + BROODMOTHER_ANCHOR_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
    step_until(app, 180, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    // Hugging the chamber's south-west shoulder wall during windup must not count as leaving.
    super::outpost::place_player(
        app,
        area_origin + Vec3::new(-20.0, PLAYER_GROUND_OFFSET, -45.35),
    );
    for _ in 0..2 {
        app.update();
    }
    assert!(matches!(
        app.world()
            .get::<MeleePursuit>(broodmother)
            .map(|p| p.phase),
        Some(MeleePhase::Windup(_))
    ));
    let health_before_reveal_retreat = app.world().actor_data::<Health>().current();
    super::outpost::place_player(
        app,
        area_origin + REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert!(!matches!(
        app.world()
            .get::<MeleePursuit>(broodmother)
            .map(|p| p.phase),
        Some(MeleePhase::Windup(_))
    ));
    assert!(app.world().actor_data::<Health>().current() >= health_before_reveal_retreat);
    step_until(app, 300, |world| {
        world.get::<MeleePursuit>(broodmother).map(|p| p.phase) == Some(MeleePhase::Waiting)
    });
    let queen_pos = app
        .world()
        .get::<Transform>(broodmother)
        .expect("returned broodmother")
        .translation;
    assert!(
        queen_pos
            .xz()
            .distance((area_origin + BROODMOTHER_ANCHOR_LOCAL).xz())
            < 0.35
    );

    // Retreating to Area::NivalisBasin mid-windup also cancels and resets cleanly.
    super::outpost::place_player(
        app,
        area_origin + BROODMOTHER_ANCHOR_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    step_until(app, 180, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let health_before_surface_retreat = app.world().actor_data::<Health>().current();
    app.world_mut()
        .get_mut::<Health>(broodmother)
        .expect("queen health")
        .set_current(1.0);
    climb_out_of_worm_nest(app);
    assert!(app.world().get_entity(broodmother).is_err());
    assert!(app.world().actor_data::<Health>().current() >= health_before_surface_retreat);
    descend_into_worm_nest_from_cove(app);
    let queen = super::encounter(
        app.world_mut(),
        EncounterId::Added(crate::broodmother::ENCOUNTER_ID),
    );
    let health = app
        .world()
        .get::<Health>(queen)
        .expect("returned queen health");
    assert_eq!(health.current(), health.maximum());
    assert_eq!(
        app.world()
            .get::<MeleePursuit>(queen)
            .expect("returned queen pursuit")
            .phase,
        MeleePhase::Waiting
    );
}

fn earned_xp(world: &World) -> u64 {
    earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    )
}

fn assert_broodmother_defeat_loot_drones_renewal_and_checkpoint_reload(
    app: &mut App,
    broodmother_id: EncounterId,
    broodmother: Entity,
    drones: &[Entity; 3],
    broodmother_def: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let throat_material = app
        .world()
        .get::<WormMouth>(broodmother)
        .expect("broodmother warm throat")
        .material
        .clone();
    let xp_before = earned_xp(app.world());
    let quest_xp = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(crate::quest::WORM_NEST)
        .expect("the nest quest rewards discovering and defeating the queen");
    let expected_xp = u64::from(broodmother_def.body.experience) + quest_xp;
    let attacker = app.world().player_entity();

    // Stand clear of vestibule worms and refill health so the defeat fade stays in Playing
    // while all three perimeter drones remain alive in the brood chamber.
    let mut health = app.world_mut().actor_data_mut::<Health>();
    let maximum = health.maximum();
    health.set_current(maximum);
    super::outpost::place_player(
        app,
        area_origin + REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );

    // Defeat the Broodmother while all 3 perimeter drones remain alive.
    app.world_mut().write_message(Hit {
        source: attacker,
        target: broodmother,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(broodmother).is_some());
    for &drone in drones {
        assert!(app.world().get::<Dead>(drone).is_none());
    }
    let world = app.world();
    assert!(world.get::<Collider>(broodmother).is_none());
    assert_eq!(earned_xp(world), xp_before + expected_xp);
    assert_eq!(
        world.resource::<RespawnClock>().last_kill(AreaId::WormNest),
        None
    );

    step_until(app, 120, |world| {
        world.get::<WormMouth>(broodmother).is_none()
    });
    assert_eq!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&throat_material)
            .expect("faded broodmother throat")
            .emissive,
        LinearRgba::BLACK
    );

    // Loot the Broodmother's cataloged stacks via the shared corpse interaction flow.
    let corpse_pos = app
        .world()
        .get::<Transform>(broodmother)
        .expect("broodmother corpse pose")
        .translation;
    super::outpost::place_player(
        app,
        corpse_pos.with_y(area_origin.y + PLAYER_GROUND_OFFSET) + Vec3::Z * 1.5,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((broodmother, InteractionTarget::Corpse))
    );
    let expected_counts: Vec<_> = broodmother_def
        .body
        .loot
        .iter()
        .filter_map(|entry| match entry.reward {
            crate::enemy::LootReward::Item(item) => {
                let before = app.world().actor_data::<Inventory>().count(item);
                Some((item, before, entry.min..=entry.max))
            }
            crate::enemy::LootReward::Scrip => None,
        })
        .collect();
    tap_key(app, KeyCode::KeyE, "e");
    for _ in 0..expected_counts.len() {
        take_corpse_stack(app, broodmother, 0);
    }
    tap_key(app, KeyCode::Escape, "");
    assert!(
        app.world()
            .get::<CorpseLoot>(broodmother)
            .expect("looted broodmother corpse")
            .is_empty()
    );
    let saved_counts: Vec<_> = expected_counts
        .iter()
        .map(|(item, before, range)| {
            let after = app.world().actor_data::<Inventory>().count(*item);
            assert!(range.contains(&(after - before)));
            (*item, after)
        })
        .collect();

    // Kill one perimeter drone, sleep through renewal on a named save, and reload checkpoint.
    app.world_mut().write_message(Hit {
        source: attacker,
        target: drones[2],
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(drones[2]).is_some());
    assert_eq!(
        app.world()
            .resource::<RespawnClock>()
            .last_kill(AreaId::WormNest),
        Some(0)
    );
    assert!(earned_xp(app.world()) > xp_before + expected_xp);

    climb_out_of_worm_nest(app);
    sleep_days_at_outpost_bed(app, crate::save::RESPAWN_DAYS);
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    let xp_at_checkpoint = earned_xp(app.world());
    load_session(app);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    descend_into_worm_nest_from_cove(app);

    let reloaded_queen = super::encounter(app.world_mut(), broodmother_id);
    let world = app.world();
    assert!(world.get::<Dead>(reloaded_queen).is_some());
    assert!(world.get::<Collider>(reloaded_queen).is_none());
    assert!(
        world
            .get::<CorpseLoot>(reloaded_queen)
            .expect("reloaded broodmother corpse")
            .is_empty()
    );
    assert_eq!(earned_xp(world), xp_at_checkpoint);
    for (item, expected) in saved_counts {
        assert_eq!(world.actor_data::<Inventory>().count(item), expected);
    }

    for id in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_vestibule_east_worm",
        "worm_nest_brood_west_drone",
        "worm_nest_brood_east_drone",
        "worm_nest_brood_south_drone",
    ] {
        let drone = super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id)));
        let world = app.world();
        assert!(world.get::<Dead>(drone).is_none());
        assert!(world.get::<Collider>(drone).is_some());
    }
}

#[test]
fn gullet_moth_bounded_flight_combat_melee_reach_drop_loot_and_renewal() {
    let mut app = playing_game();
    descend_into_worm_nest_from_cove(&mut app);
    let moth_def = enemy_melee(
        app.world()
            .resource::<crate::content::Enemies>()
            .get(crate::content::EnemyArchetype::GulletMoth.id())
            .expect("shipped gullet_moth catalog definition"),
        crate::gullet_moth::HOVER_OFFSET,
    );
    let west_id = EncounterId::Added(ContentId::new("worm_nest_vaulted_west_moth"));
    let west = super::encounter(app.world_mut(), west_id);
    let east = super::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("worm_nest_vaulted_east_moth")),
    );
    let west_home = app
        .world()
        .get::<Transform>(west)
        .expect("west moth home")
        .translation;

    assert_moths_hover_weave_in_bounds_and_stay_clear(&mut app, [west, east]);
    // Remove the second cavern moth so single-moth combat, block, and barrier checks isolate west.
    app.world_mut().despawn(east);
    app.update();
    assert_moth_swoop_combat_and_dodge(&mut app, west, &moth_def);
    assert_moth_shield_block_and_barrier(&mut app, west, &moth_def);
    assert_moth_disengage_and_surface_reset(&mut app, west, west_home);
    let west = super::encounter(app.world_mut(), west_id);
    assert_moth_death_drop_fade_loot(&mut app, west, &moth_def);
    assert_moth_renewal_and_checkpoint_reload(&mut app, west_id, west, west_home, &moth_def);
    assert_moth_cancels_windup_on_player_death(&mut app, west_id);
}

fn assert_moths_hover_weave_in_bounds_and_stay_clear(app: &mut App, moths: [Entity; 2]) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let areas = app.world().resource::<crate::content::Areas>().clone();
    let bounds = crate::gullet_moth::flight_bounds(&areas);
    for entity in moths {
        let world = app.world();
        assert!(world.get::<GulletMoth>(entity).is_some());
        assert_eq!(
            world.get::<crate::enemy::EncounterClass>(entity),
            Some(&crate::enemy::EncounterClass::Disposable)
        );
        assert!(world.get::<Collider>(entity).is_some());
        assert!(world.get::<WormMouth>(entity).is_some());
        let pos = world
            .get::<Transform>(entity)
            .expect("moth transform")
            .translation;
        assert!(bounds.contains(pos.xz()));
        assert!(
            (pos.y - (area_origin.y + crate::gullet_moth::HOVER_OFFSET)).abs() < GROUND_TOLERANCE_M,
            "moth hover height y={}",
            pos.y
        );
    }

    let initial_west = app
        .world()
        .get::<Transform>(moths[0])
        .expect("west moth start")
        .translation;
    let mut max_delta_xz = 0.0_f32;
    for _ in 0..45 {
        app.update();
        for entity in moths {
            let pos = app
                .world()
                .get::<Transform>(entity)
                .expect("moth patrol pose")
                .translation;
            assert!(bounds.contains(pos.xz()), "moth patrol {pos} left bounds");
            assert!(
                (area_origin.y + 0.90..=area_origin.y + 1.45).contains(&pos.y),
                "moth hover altitude {pos} stayed outside low melee range"
            );
            assert!(pos.y + 0.5 < area_origin.y + VAULTED_MIN_CEILING_M);
        }
        let pos = app
            .world()
            .get::<Transform>(moths[0])
            .expect("west moth patrol pose")
            .translation;
        max_delta_xz = max_delta_xz.max(pos.xz().distance(initial_west.xz()));
    }
    assert!(
        max_delta_xz > 0.15,
        "patrolling Gullet Moth must weave horizontally, moved {max_delta_xz}"
    );

    let list = moths.to_vec();
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  bodies: Query<(&Transform, &Collider)>,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >| {
                let filter = static_filter_query(&actors);
                for entity in &list {
                    let (pose, body) = bodies.get(*entity).expect("moth body");
                    assert!(
                        spatial
                            .cast_ray(pose.translation + Vec3::Y, Dir3::NEG_Y, 3.0, true, &filter)
                            .is_some(),
                        "moth at {:?} must hover over walkable floor",
                        pose.translation
                    );
                    let obstacles = spatial.shape_intersections(
                        body,
                        pose.translation,
                        pose.rotation,
                        &SpatialQueryFilter::from_excluded_entities([*entity]),
                    );
                    assert!(
                        obstacles.is_empty(),
                        "hovering moth at {:?} overlaps static geometry: {obstacles:?}",
                        pose.translation
                    );
                }
            },
        )
        .expect("moth static clearance check must run");
}

fn step_until_counting_hits(
    app: &mut App,
    budget: usize,
    source: Entity,
    target: Entity,
    mut condition: impl FnMut(&mut World) -> bool,
) -> usize {
    let mut cursor = app
        .world()
        .resource::<Messages<crate::combat::ConfirmedHit>>()
        .get_cursor_current();
    let mut count = 0;
    for _ in 0..budget {
        app.update();
        count += cursor
            .read(
                app.world()
                    .resource::<Messages<crate::combat::ConfirmedHit>>(),
            )
            .filter(|hit| hit.source == source && hit.target == target)
            .count();
        if condition(app.world_mut()) {
            return count;
        }
        std::thread::yield_now();
    }
    panic!("condition did not hold within {budget} steps");
}

fn aim_toward_entity(app: &mut App, entity: Entity) {
    let player_pos = app.world().actor_data::<Transform>().translation;
    let target_pos = app
        .world()
        .get::<Transform>(entity)
        .expect("target transform")
        .translation;
    let delta_xz = (target_pos - player_pos).xz();
    app.world_mut().resource_mut::<Orbit>().yaw = (-delta_xz.x).atan2(-delta_xz.y);
}

fn place_player_in_cavern_facing(app: &mut App, target: Entity, distance: f32) -> Vec3 {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let moth_pos = app
        .world()
        .get::<Transform>(target)
        .expect("moth transform")
        .translation;
    let clamped_xz = (moth_pos.xz() - area_origin.xz() + Vec2::new(0.0, distance))
        .clamp(Vec2::new(-6.0, -40.0), Vec2::new(6.0, -28.0));
    let spawn = area_origin + Vec3::new(clamped_xz.x, PLAYER_GROUND_OFFSET, clamped_xz.y);
    app.world_mut().actor_data_mut::<Player>().area = AreaId::WormNest;
    super::outpost::place_player(app, spawn);
    aim_toward_entity(app, target);
    app.update();
    spawn
}

fn assert_moth_swoop_combat_and_dodge(
    app: &mut App,
    west: Entity,
    moth_def: &crate::enemy::GroundMelee,
) {
    use bevy::input::ButtonState;

    let throat_material = app
        .world()
        .get::<WormMouth>(west)
        .expect("west moth mouth material")
        .material
        .clone();
    let baseline_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("baseline throat")
        .emissive;

    place_player_in_cavern_facing(app, west, 4.5);
    step_until(app, 200, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Pursuing | FlightPhase::Windup { .. })
        )
    });
    step_until(app, 250, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    for _ in 0..3 {
        app.update();
    }
    let windup_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("windup throat")
        .emissive;
    assert!(windup_emissive.red > baseline_emissive.red);

    // Unblocked hit deals cataloged swoop damage and resets throat brightness on Recovery.
    let before_hit = app.world().actor_data::<Health>().current();
    let defense = app.world().actor_data::<crate::combat::Defense>().0;
    let expected_hit = f64::from(crate::combat::mitigated_damage(
        moth_def.bite.damage,
        defense,
    ));
    step_until(app, 100, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Recovery(_))
        )
    });
    assert!(
        (before_hit - app.world().actor_data::<Health>().current() - expected_hit).abs() < 0.001
    );
    assert_eq!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&throat_material)
            .expect("recovery throat")
            .emissive,
        baseline_emissive
    );

    // Retaliate with a drawn melee spear during the steady recovery hover window.
    let items = app.world().resource::<crate::content::Items>().clone();
    {
        let world = app.world_mut();
        let (mut bag, mut equipment) = world
            .query_filtered::<(&mut Inventory, &mut Equipment), With<Player>>()
            .single_mut(world)
            .expect("one player");
        assert!(bag.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::FieldSpear, 5, 5, &items),
            Ok(true)
        );
    }
    app.world_mut().set_player_data(WeaponStance::Drawn);
    aim_toward_entity(app, west);
    let moth_hp_before = app
        .world()
        .get::<Health>(west)
        .expect("moth recovery health")
        .current();
    super::trigger_mouse_click(app, MouseButton::Left);
    step_until(app, 80, |world| {
        !world.actor_data::<WeaponAttack>().active()
    });
    assert!(
        app.world()
            .get::<Health>(west)
            .expect("moth health after recovery strike")
            .current()
            < moth_hp_before
    );
    app.world_mut()
        .get_mut::<Health>(west)
        .expect("restore moth after recovery strike")
        .restore();

    // Dodging out of range during windup misses cleanly.
    step_until(app, 120, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    app.world_mut().actor_data_mut::<Health>().restore();
    let after_first = app.world().actor_data::<Health>().current();
    let player_entity = app.world().player_entity();
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    let confirmed_dodge_hits = step_until_counting_hits(app, 90, west, player_entity, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Recovery(_))
        )
    });
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();
    assert_eq!(confirmed_dodge_hits, 0);
    assert_eq!(app.world().actor_data::<Health>().current(), after_first);
}

fn assert_moth_shield_block_and_barrier(
    app: &mut App,
    west: Entity,
    moth_def: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let items = app.world().resource::<crate::content::Items>().clone();
    let base_defense = app.world().actor_data::<crate::combat::Defense>().0;
    let unblocked_hit = f64::from(crate::combat::mitigated_damage(
        moth_def.bite.damage,
        base_defense,
    ));
    {
        let world = app.world_mut();
        let (mut bag, mut equipment) = world
            .query_filtered::<(&mut Inventory, &mut Equipment), With<Player>>()
            .single_mut(world)
            .expect("one player");
        let _ = equipment.unequip(
            &mut bag,
            EquipmentSlot::MainHand,
            crate::content::test_items(),
        );
        assert!(bag.add(ItemKind::CarapaceShield, 1, crate::content::test_items()));
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::CarapaceShield, 5, 5, &items),
            Ok(true)
        );
    }

    // Raising CarapaceShield while facing the attacking moth blocks/mitigates the swoop hit.
    place_player_in_cavern_facing(app, west, 1.5);
    step_until(app, 120, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    aim_toward_entity(app, west);
    app.world_mut().actor_data_mut::<Health>().restore();
    let stam_before_block = app.world().actor_data::<crate::player::Stamina>().current();
    super::hold_aim(app, true);
    step_until(app, 30, |world| {
        *world.actor_data::<crate::blocking::BlockStance>()
            == crate::blocking::BlockStance::Blocking
    });
    let hp_before_block = app.world().actor_data::<Health>().current();
    let blocked_defense = app.world().actor_data::<crate::combat::Defense>().0;
    assert!(blocked_defense > base_defense);
    let player_entity = app.world().player_entity();
    let confirmed_block_hits = step_until_counting_hits(app, 90, west, player_entity, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Recovery(_))
        )
    });
    super::hold_aim(app, false);
    app.update();
    let stam_after_block = app.world().actor_data::<crate::player::Stamina>().current();
    let hp_after_block = app.world().actor_data::<Health>().current();
    assert_eq!(confirmed_block_hits, 1);
    assert!(stam_after_block < stam_before_block);
    let expected_blocked = f64::from(crate::combat::mitigated_damage(
        moth_def.bite.damage,
        blocked_defense,
    ));
    assert!(expected_blocked < unblocked_hit);
    assert!((hp_before_block - hp_after_block - expected_blocked).abs() < 0.001);

    // Interposing a static collider during windup blocks swoop contact cleanly.
    step_until(app, 120, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    app.world_mut().actor_data_mut::<Health>().restore();
    let hp_before_wall = app.world().actor_data::<Health>().current();
    let player_pos = app.world().actor_data::<Transform>().translation;
    let moth_pos = app
        .world()
        .get::<Transform>(west)
        .expect("moth pose")
        .translation;
    let delta_xz = (player_pos - moth_pos).with_y(0.0);
    let wall_rot =
        Dir3::new(delta_xz).map_or(Quat::IDENTITY, |dir| Quat::from_rotation_arc(Vec3::Z, *dir));
    let midpoint = (player_pos + moth_pos) * 0.5;
    let barrier = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 2.5, 0.2),
            Transform::from_translation(midpoint.with_y(area_origin.y + 1.0))
                .with_rotation(wall_rot),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let confirmed_wall_hits = step_until_counting_hits(app, 90, west, player_entity, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Recovery(_))
        )
    });
    assert_eq!(confirmed_wall_hits, 0);
    assert_eq!(app.world().actor_data::<Health>().current(), hp_before_wall);
    app.world_mut().despawn(barrier);
    app.update();
}

fn assert_moth_disengage_and_surface_reset(app: &mut App, west: Entity, west_home: Vec3) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // Retreating outside vaulted cavern into narrow gallery cancels windup and returns home.
    place_player_in_cavern_facing(app, west, 1.5);
    step_until(app, 180, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    super::outpost::place_player(
        app,
        area_origin + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -24.5),
    );
    assert!(!matches!(
        app.world().get::<BoundedFlight>(west).map(|f| f.phase),
        Some(FlightPhase::Windup { .. })
    ));
    step_until(app, 320, |world| {
        world.get::<BoundedFlight>(west).map(|f| f.phase) == Some(FlightPhase::Patrol)
    });
    let returned = app
        .world()
        .get::<Transform>(west)
        .expect("returned moth pose")
        .translation;
    assert!(returned.xz().distance(west_home.xz()) <= 2.1);

    // Retreating to Area::NivalisBasin mid-windup also cancels and resets to Patrol at home.
    place_player_in_cavern_facing(app, west, 1.5);
    step_until(app, 180, |world| {
        matches!(
            world.get::<BoundedFlight>(west).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    climb_out_of_worm_nest(app);
    assert!(app.world().get_entity(west).is_err());
    descend_into_worm_nest_from_cove(app);
    let rebuilt = super::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("worm_nest_vaulted_west_moth")),
    );
    assert_eq!(
        app.world()
            .get::<BoundedFlight>(rebuilt)
            .expect("returned moth flight")
            .phase,
        FlightPhase::Patrol
    );
}

fn assert_moth_death_drop_fade_loot(
    app: &mut App,
    west: Entity,
    moth_def: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let throat_material = app
        .world()
        .get::<WormMouth>(west)
        .expect("moth warm throat")
        .material
        .clone();
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target: west,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(west).is_some());

    let world = app.world();
    assert!(world.get::<Collider>(west).is_none());
    let stacks = &world
        .get::<CorpseLoot>(west)
        .expect("moth corpse loot")
        .stacks;
    assert!(
        stacks
            .iter()
            .any(|stack| stack.item == ItemKind::GulletMembrane),
        "gullet moth must drop gullet_membrane"
    );
    assert_eq!(stacks.len(), moth_def.body.loot.len());
    for (stack, expected) in stacks.iter().zip(&moth_def.body.loot) {
        assert_eq!(crate::enemy::LootReward::Item(stack.item), expected.reward);
        assert!((expected.min..=expected.max).contains(&stack.quantity));
    }

    // Let throat fade and ground-probed corpse drop settle onto walkable cavern floor.
    step_until(app, 120, |world| {
        world.get::<WormMouth>(west).is_none()
            && (world
                .get::<Transform>(west)
                .expect("corpse transform")
                .translation
                .y
                - (area_origin.y + crate::gullet_moth::CORPSE_GROUND_OFFSET))
                .abs()
                < GROUND_TOLERANCE_M
    });
    let faded = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("faded moth throat");
    assert_eq!(faded.emissive, LinearRgba::BLACK);

    // Loot GulletMembrane through the shared corpse UI.
    let corpse_pos = app
        .world()
        .get::<Transform>(west)
        .expect("settled moth corpse pose")
        .translation;
    app.world_mut().actor_data_mut::<Player>().area = AreaId::WormNest;
    super::outpost::place_player(
        app,
        corpse_pos.with_y(area_origin.y + PLAYER_GROUND_OFFSET) + Vec3::Z * 1.4,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((west, InteractionTarget::Corpse))
    );
    let membrane_before = app
        .world()
        .actor_data::<Inventory>()
        .count(ItemKind::GulletMembrane);
    tap_key(app, KeyCode::KeyE, "e");
    take_corpse_item(app, west, ItemKind::GulletMembrane);
    tap_key(app, KeyCode::Escape, "");
    assert!(
        app.world()
            .get::<CorpseLoot>(west)
            .expect("looted moth corpse")
            .is_empty()
    );
    assert!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::GulletMembrane)
            > membrane_before
    );
}

fn assert_moth_renewal_and_checkpoint_reload(
    app: &mut App,
    west_id: EncounterId,
    west: Entity,
    west_home: Vec3,
    moth_def: &crate::enemy::GroundMelee,
) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // Sleep through due renewal and verify renewed Gullet Moth resets to its home hover point.
    climb_out_of_worm_nest(app);
    sleep_days_at_outpost_bed(app, crate::save::RESPAWN_DAYS);
    descend_into_worm_nest_from_cove(app);
    step_until(app, 60, |world| {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .any(|(entity, id)| {
                *id == west_id
                    && entity != west
                    && world.get::<WormMouth>(entity).is_some()
                    && world
                        .get::<crate::enemy::RenewedEncounter>(entity)
                        .is_none()
            })
    });
    let renewed = super::encounter(app.world_mut(), west_id);
    assert_ne!(renewed, west);
    let world = app.world();
    assert!(world.get::<Dead>(renewed).is_none());
    assert!(world.get::<Collider>(renewed).is_some());
    assert!(world.get::<WormMouth>(renewed).is_some());
    let renewed_pos = world
        .get::<Transform>(renewed)
        .expect("renewed moth transform")
        .translation;
    assert!(renewed_pos.xz().distance(west_home.xz()) < 0.35);
    assert!((renewed_pos.y - (area_origin.y + crate::gullet_moth::HOVER_OFFSET)).abs() < 0.1);
    assert_eq!(
        world
            .get::<Health>(renewed)
            .expect("renewed moth health")
            .current(),
        f64::from(moth_def.body.health)
    );

    // Loading the bed checkpoint restores the Gullet Moth at its authored hover height and home.
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    load_session(app);
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    descend_into_worm_nest_from_cove(app);
    let reloaded = super::encounter(app.world_mut(), west_id);
    let world = app.world();
    assert!(world.get::<Dead>(reloaded).is_none());
    assert!(world.get::<Collider>(reloaded).is_some());
    assert!(world.get::<WormMouth>(reloaded).is_some());
    let reloaded_pos = world
        .get::<Transform>(reloaded)
        .expect("reloaded moth transform")
        .translation;
    assert!(reloaded_pos.xz().distance(west_home.xz()) < 0.35);
    assert!((reloaded_pos.y - (area_origin.y + crate::gullet_moth::HOVER_OFFSET)).abs() < 0.1);
    assert_eq!(
        world
            .get::<Health>(reloaded)
            .expect("reloaded moth health")
            .current(),
        f64::from(moth_def.body.health)
    );
}

fn assert_moth_cancels_windup_on_player_death(app: &mut App, west_id: EncounterId) {
    let moth = super::encounter(app.world_mut(), west_id);
    place_player_in_cavern_facing(app, moth, 1.5);
    step_until(app, 180, |world| {
        matches!(
            world.get::<BoundedFlight>(moth).map(|f| f.phase),
            Some(FlightPhase::Windup { .. })
        )
    });
    let player_entity = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: moth,
        target: player_entity,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 20, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    assert!(matches!(
        app.world().get::<BoundedFlight>(moth).map(|f| f.phase),
        Some(FlightPhase::Patrol | FlightPhase::Returning)
    ));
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
    areas: Res<crate::content::Areas>,
) {
    let filter = static_filter_query(&actors);
    let ledge_probe = crate::campaign_sites::worm_nest_return_probe(&areas);
    let ledge_ground = spatial
        .cast_ray(ledge_probe, Dir3::NEG_Y, 8.0, true, &filter)
        .expect("surface return ledge must sit on solid walkable ground");
    let ledge_feet_y = ledge_probe.y - ledge_ground.distance;
    let ledge_feet = ledge_probe.with_y(ledge_feet_y);
    assert_eq!(
        locations.hud_label(&areas, AreaId::NivalisBasin, ledge_feet.to_array()),
        "WORM NEST",
        "surface return ledge must belong to the WORM NEST region"
    );

    // Approach from the cove center to the return ledge must be unobstructed.
    let approach_start =
        crate::content::world_point(&areas, AreaId::NivalisBasin, Vec3::new(-118.0, 0.0, -81.5))
            .with_y(ledge_feet_y + PLAYER_GROUND_OFFSET);
    let approach_end = ledge_feet.with_y(ledge_feet_y + PLAYER_GROUND_OFFSET);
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
    let entrance = crate::campaign_sites::worm_nest_entrance(&areas);
    let burrow_top = entrance.with_y(entrance.y + 6.0);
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
        entrance.with_y(ledge_feet_y + 1.8),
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

    areas: Res<crate::content::Areas>,
) {
    let area_origin = crate::content::world_point(&areas, AreaId::WormNest, Vec3::ZERO);
    let filter = static_filter_query(&actors);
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
        let world_pos = area_origin + local;
        let probe = world_pos + Vec3::Y * 2.0;
        let hit = spatial
            .cast_ray(probe, Dir3::NEG_Y, 4.0, true, &filter)
            .unwrap_or_else(|| panic!("{label} must have a solid floor"));
        let floor_y = probe.y - hit.distance;
        assert!(
            (floor_y - area_origin.y).abs() < GROUND_TOLERANCE_M,
            "{label} floor y={floor_y} deviated from area_origin.y={}",
            area_origin.y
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
            area_origin + from + step_y,
            area_origin + to + step_y,
            name,
        );
    }

    // Verify vaulted cavern vertical ceiling clearance and obstacle-free Gullet Moth flight box.
    let vault_floor = area_origin + VAULTED_CAVERN_CENTER_LOCAL + Vec3::Y * 0.5;
    let ceiling_hit = spatial
        .cast_ray(vault_floor, Dir3::Y, 10.0, true, &filter)
        .expect("vaulted cavern must have a ceiling");
    assert!(
        0.5 + ceiling_hit.distance >= VAULTED_MIN_CEILING_M,
        "vaulted cavern ceiling clearance {} is too low for Gullet Moths",
        0.5 + ceiling_hit.distance
    );
    let flight_size = VAULTED_CAVERN_CLEAR_MAX_LOCAL - VAULTED_CAVERN_CLEAR_MIN_LOCAL;
    let flight_center = area_origin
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

    areas: Res<crate::content::Areas>,
) {
    let area_origin = crate::content::world_point(&areas, AreaId::WormNest, Vec3::ZERO);
    let filter = static_filter_query(&actors);
    let target = area_origin + BROODMOTHER_SIGHT_TARGET_LOCAL;

    for occluded in [
        VAULTED_CAVERN_CENTER_LOCAL,
        Vec3::new(-6.0, 0.0, -34.0),
        Vec3::new(-7.5, 0.0, -34.0),
        APPROACH_BEND_MID_LOCAL,
    ] {
        let eye = area_origin + occluded + Vec3::Y * PLAYER_EYE_HEIGHT_M;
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
        let eye = area_origin + visible + Vec3::Y * PLAYER_EYE_HEIGHT_M;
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

fn worm_nest_entry(world: &World) -> Option<(usize, &[usize])> {
    world
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == crate::quest::WORM_NEST)
        .map(|(_, progress)| {
            let active = match progress.outcome {
                crate::quest::QuestOutcome::Active(index) => index,
                crate::quest::QuestOutcome::Completed => usize::MAX,
                crate::quest::QuestOutcome::Failed(_) => usize::MAX - 1,
            };
            (active, progress.completed.as_slice())
        })
}

fn assert_worm_nest_stage(world: &World, expected_objective: usize, expected_completed: &[usize]) {
    let journal = world.resource::<QuestJournal>();
    assert_eq!(
        journal.status(crate::quest::WORM_NEST),
        Some(QuestStatus::Active)
    );
    let (active, completed) = worm_nest_entry(world).expect("worm_nest quest entry");
    assert_eq!(active, expected_objective);
    assert_eq!(completed, expected_completed);
}

fn assert_worm_nest_complete(world: &World) {
    let journal = world.resource::<QuestJournal>();
    assert_eq!(
        journal.status(crate::quest::WORM_NEST),
        Some(QuestStatus::Completed)
    );
    let (_, completed) = worm_nest_entry(world).expect("worm_nest quest entry");
    assert_eq!(completed, &[0, 1, 2]);
}

fn broodmother_xp_and_quest_xp(world: &World) -> (u64, u64) {
    let brood_xp = u64::from(
        enemy_body(
            world
                .resource::<crate::content::Enemies>()
                .get(crate::content::EnemyArchetype::Broodmother.id())
                .expect("broodmother catalog entry"),
        )
        .experience,
    );
    let quest_xp = world
        .resource::<QuestJournal>()
        .completion_reward(crate::quest::WORM_NEST)
        .expect("worm_nest completion reward");
    (brood_xp, quest_xp)
}

/// Put the player on the cove's return ledge once no creature stands there.
///
/// Nivalis Basin worms walking home cross it, and a player put down deep inside one
/// stays pinned: Avian leaves such overlaps in place. Area transfers likewise
/// refuse an occupied landing.
fn place_player_on_return_ledge(app: &mut App) {
    let ledge =
        crate::headless_harness::worm_nest_return_floor(app) + Vec3::Y * PLAYER_GROUND_OFFSET;
    if creature_stands_at(app.world_mut(), ledge) {
        step_until(app, 300, |world| !creature_stands_at(world, ledge));
    }
    super::outpost::place_player(app, ledge);
}

/// Whether a creature's body overlaps the player's capsule put down at `point`.
fn creature_stands_at(world: &mut World, point: Vec3) -> bool {
    world
        .run_system_once(
            move |player: Single<(Entity, &Collider), With<Player>>,
                  spatial: SpatialQuery,
                  colliders: Query<&ColliderOf>,
                  living: Query<(), With<Health>>| {
                let (entity, capsule) = *player;
                let filter = SpatialQueryFilter::from_excluded_entities([entity]);
                spatial
                    .shape_intersections(capsule, point, Quat::IDENTITY, &filter)
                    .into_iter()
                    .any(|hit| {
                        colliders
                            .get(hit)
                            .is_ok_and(|collider| living.contains(collider.body))
                    })
            },
        )
        .expect("a placement probe needs the resident player and physics")
}

fn descend_into_worm_nest_from_cove(app: &mut App) {
    place_player_on_return_ledge(app);
    let expected = Some(InteractionTarget::Portal(crate::content::ContentId::new(
        "worm_nest_entrance",
    )));
    if app.world().resource::<Nearby>().0.map(|(_, target)| target) != expected {
        // A returning surface worm can stand off-mesh between the return
        // ledge and the burrow center, occluding the prompt ray and with
        // its homeward path through the ledge (#1231, #1276); step aside
        // as a player would.
        let ledge =
            crate::headless_harness::worm_nest_return_floor(app) + Vec3::Y * PLAYER_GROUND_OFFSET;
        let entrance = crate::campaign_sites::worm_nest_entrance(app.world().resource());
        let prompt_gap = ledge.lerp(entrance.with_y(ledge.y), 0.5);
        if creature_stands_at(app.world_mut(), prompt_gap) {
            super::outpost::place_player(app, ledge + Vec3::Z * 1.2);
        }
    }
    // The prompt registers on the next ticks and a worm crossing the ray
    // clears it as it walks home; wait for the prompt instead of sampling
    // the frame the player was placed on (#1276).
    step_until(app, 300, |world| {
        world.resource::<Nearby>().0.map(|(_, target)| target) == expected
    });
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        expected
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::WormNest);
}

fn climb_out_of_worm_nest(app: &mut App) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    super::outpost::place_player(
        app,
        area_origin + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8),
    );
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_exit"
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_transfer(app, AreaId::NivalisBasin);
}

fn defeat_encounter_with_hit(app: &mut App, target: Entity) {
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(target).is_some());
}

fn sleep_days_at_outpost_bed(app: &mut App, days: u32) {
    assert_resident(app.world_mut(), AreaId::NivalisBasin);
    let start = campaign_site(app.world(), WorldSite::Start);
    super::outpost::place_player(app, start);
    // Teleporting away from the worm nest burrow leaves alerted surface worms
    // searching for up to SEARCH_SECONDS; wait for combat to clear before sleeping.
    step_until(app, 300, |world| {
        *world.resource::<crate::combat::CombatState>() == crate::combat::CombatState::Clear
    });
    for _ in 0..days {
        let bed = tent_bed(app.world_mut());
        app.world_mut().write_message(SaveAtBed::new(bed));
        app.update();
    }
}

/// The way in is a search: worms stay hidden from the hollow and the canyon's first legs,
/// come into view on its last leg, and the whole route is walkable.
#[test]
fn surface_nest_worms_stay_hidden_until_the_last_leg_of_the_canyon() {
    const TRAIL: Vec3 = Vec3::new(0.0, 0.0, -60.0);
    // Across the hollow, past the spur and down the canyon to its second bend.
    const SEARCHING: [Vec3; 9] = [
        Vec3::new(-20.0, 0.0, -55.0),
        Vec3::new(-37.0, 0.0, -67.0),
        Vec3::new(-47.0, 0.0, -62.0),
        Vec3::new(-49.0, 0.0, -72.0),
        Vec3::new(-59.0, 0.0, -63.0),
        Vec3::new(-60.0, 0.0, -72.0),
        Vec3::new(-65.0, 0.0, -75.5),
        Vec3::new(-71.0, 0.0, -79.0),
        Vec3::new(-73.0, 0.0, -86.0),
    ];
    const LAST_LEG: Vec3 = Vec3::new(-84.0, 0.0, -93.0);

    let mut app = playing_game();
    step_until(&mut app, 100_000, |world| {
        world
            .query::<&AreaInstance>()
            .iter(world)
            .any(|inst| inst.area == AreaId::NivalisBasin && AreaInstance::ready(inst))
    });
    let worms: Vec<_> = (1..=10)
        .map(|index| {
            let id = ContentId::new(&format!("worm_nest_{index}"));
            let worm = super::encounter(app.world_mut(), EncounterId::Added(id));
            let pose = app.world().get::<Transform>(worm).expect("nest worm pose");
            (id, pose.translation)
        })
        .collect();

    let (trail, searching, last_leg, return_ledge) = {
        let areas = app.world().resource::<crate::content::Areas>();
        let resolve = |local| crate::content::world_point(areas, AreaId::NivalisBasin, local);
        (
            resolve(TRAIL),
            SEARCHING.map(resolve),
            resolve(LAST_LEG),
            crate::campaign_sites::worm_nest_return_probe(areas),
        )
    };

    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >,
                  navigation: crate::navigation::Navigation| {
                let filter = static_filter_query(&actors);
                let ground = |spot: Vec3| {
                    let probe = spot.with_y(spot.y + 3.0);
                    let hit = spatial
                        .cast_ray(probe, Dir3::NEG_Y, 8.0, true, &filter)
                        .expect("the route has solid ground");
                    spot.with_y(probe.y - hit.distance)
                };
                let views = searching.map(ground);
                for &(id, worm) in &worms {
                    assert_hidden_from(&spatial, &filter, &views, worm, id);
                }
                let eye = ground(last_leg) + Vec3::Y * PLAYER_EYE_HEIGHT_M;
                assert!(
                    worms
                        .iter()
                        .any(|&(_, worm)| crate::enemy::clear_path(&spatial, &filter, eye, worm)),
                    "the last leg must reveal the nest"
                );

                let stops: Vec<_> = [trail]
                    .into_iter()
                    .chain(searching)
                    .chain([last_leg, return_ledge])
                    .map(ground)
                    .collect();
                for leg in stops.windows(2) {
                    navigation
                        .find_path(
                            AreaId::NivalisBasin,
                            crate::navigation::AgentSize::Humanoid,
                            leg[0],
                            leg[1],
                        )
                        .unwrap_or_else(|error| {
                            panic!("no route from {} to {}: {error:?}", leg[0], leg[1])
                        });
                }
            },
        )
        .expect("the concealment probe must run");
}

#[test]
fn surface_worm_nest_entrance_draws_multiple_worms_and_holds_pursuit_past_default_leash() {
    let mut app = playing_game();
    let worm_speed = enemy_melee(
        app.world()
            .resource::<crate::content::Enemies>()
            .get(crate::content::EnemyArchetype::Worm.id())
            .expect("shipped ice worm definition"),
        crate::worm::GROUND_OFFSET,
    )
    .movement
    .speed;
    assert!(
        worm_speed > crate::player::WALK_SPEED,
        "ice worms ({worm_speed} m/s) must outpace walking ({} m/s)",
        crate::player::WALK_SPEED
    );

    let nest_worms: Vec<_> = [
        "worm_nest_1",
        "worm_nest_2",
        "worm_nest_3",
        "worm_nest_4",
        "worm_nest_5",
        "worm_nest_6",
        "worm_nest_7",
        "worm_nest_8",
        "worm_nest_9",
        "worm_nest_10",
    ]
    .into_iter()
    .map(|id| super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))))
    .collect();
    let entrance_worm = nest_worms[1];
    let entrance_home = app
        .world()
        .get::<Transform>(entrance_worm)
        .expect("worm_nest_2 transform")
        .translation;

    // Stand in the open mouth of the surface worm nest cove, where the canyon opens out,
    // where the default sight range reaches fewer worms than the extended pack profile.
    let mouth_spot = Vec3::new(-99.0, PLAYER_GROUND_OFFSET, -83.5);
    super::outpost::place_player(&mut app, mouth_spot);
    let pursuing_count = |world: &World| {
        nest_worms
            .iter()
            .filter(|&&entity| {
                matches!(
                    world.get::<MeleePursuit>(entity).map(|p| p.phase),
                    Some(MeleePhase::Pursuing | MeleePhase::Windup(_))
                )
            })
            .count()
    };
    step_until(&mut app, 15, |world| pursuing_count(world) >= 4);

    // Retreat past the shared default leash along an unobstructed line of sight while remaining
    // inside both the worm sight and leash ranges.
    let retreat_distance = crate::enemy::LEASH + 2.0;
    assert!(retreat_distance < crate::worm::SIGHT_RANGE_M);
    assert!(retreat_distance < crate::worm::LEASH_M);
    let retreat_spot = app
        .world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, crowd: Res<crate::enemy::PursuitCrowd>| {
                let from = entrance_home + Vec3::Y * crate::enemy::SIGHT_ORIGIN_HEIGHT;
                (0_u16..32).find_map(|step| {
                    let angle = std::f32::consts::TAU * (f32::from(step) / 32.0);
                    let candidate = (entrance_home
                        + Vec3::new(angle.cos(), 0.0, angle.sin()) * retreat_distance)
                        .with_y(PLAYER_GROUND_OFFSET);
                    crate::terrain::walkable_height(
                        &spatial,
                        &crowd.sight,
                        candidate + Vec3::Y * 3.0,
                        6.0,
                        PLAYER_GROUND_OFFSET,
                    )
                    .map(|y| candidate.with_y(y))
                    .filter(|&spot| crate::enemy::clear_path(&spatial, &crowd.sight, from, spot))
                })
            },
        )
        .expect("retreat probe must run")
        .expect("worm_nest_2 must have an unobstructed retreat spot past the default leash");
    super::outpost::place_player(&mut app, retreat_spot);
    let fixed = app.world().resource::<Time<Fixed>>();
    let fixed_target = fixed.elapsed() + fixed.timestep() * 2;
    step_until(&mut app, 30, |world| {
        world.resource::<Time<Fixed>>().elapsed() >= fixed_target
    });
    let phase = app
        .world()
        .get::<MeleePursuit>(entrance_worm)
        .map(|p| p.phase);
    assert!(
        matches!(phase, Some(MeleePhase::Pursuing | MeleePhase::Windup(_))),
        "worm_nest_2 must keep pursuing past the shared default leash ({} m), got {phase:?} from {retreat_spot:?}",
        crate::enemy::LEASH
    );
}

#[test]
fn returning_surface_worm_leaves_the_burrow_rim_and_goes_home() {
    use az::CheckedAs as _;

    let mut app = playing_game();
    step_until(&mut app, 100_000, |world| {
        world
            .query::<&AreaInstance>()
            .iter(world)
            .any(|inst| inst.area == AreaId::NivalisBasin && AreaInstance::ready(inst))
    });
    let worm_speed = enemy_melee(
        app.world()
            .resource::<crate::content::Enemies>()
            .get(crate::content::EnemyArchetype::Worm.id())
            .expect("shipped ice worm definition"),
        crate::worm::GROUND_OFFSET,
    )
    .movement
    .speed;
    let worm = super::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("worm_nest_10")),
    );
    let home = app
        .world()
        .get::<Transform>(worm)
        .expect("worm_nest_10 transform")
        .translation;
    // The rim spot where a returning Large worm settled off-mesh between the
    // return ledge and the burrow center, occluding the prompt ray (#1231).
    let rim = Vec3::new(-124.25, 1.18, -81.75);
    app.world_mut()
        .get_mut::<Transform>(worm)
        .expect("worm pose")
        .translation = rim;
    if let Some(mut pursuit) = app.world_mut().get_mut::<MeleePursuit>(worm) {
        pursuit.phase = MeleePhase::Returning;
    }

    let step_s = app
        .world()
        .resource::<Time<Fixed>>()
        .timestep()
        .as_secs_f32();
    let budget = (rim.xz().distance(home.xz()) / worm_speed / step_s * 4.0)
        .ceil()
        .checked_as::<usize>()
        .expect("return budget fits in usize");

    // Pin the preconditions this regression exercises: if the lip is ever
    // re-authored so the rim snaps to the Large mesh and the first micro-step
    // toward home is supported, fail here instead of passing without ever
    // entering the recovery branches in `move_ground_enemies` (#1231).
    let rim_ground = rim.with_y(rim.y - crate::worm::GROUND_OFFSET);
    let home_ground = home.with_y(home.y - crate::worm::GROUND_OFFSET);
    let route = app
        .world_mut()
        .run_system_once(move |navigation: crate::navigation::Navigation| {
            navigation.find_path(
                AreaId::NivalisBasin,
                crate::navigation::AgentSize::Large,
                rim_ground,
                home_ground,
            )
        })
        .expect("rim route probe must run");
    assert_eq!(
        route,
        Err(crate::navigation::PathError::OffMesh),
        "rim must start off-mesh for Large"
    );
    let toward_home = (home - rim).with_y(0.0).normalize_or_zero();
    let proposed = rim + toward_home * (worm_speed * step_s);
    let micro_step_rejected = app
        .world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >| {
                let filter = static_filter_query(&actors);
                let y = crate::terrain::walkable_height(
                    &spatial,
                    &filter,
                    proposed + Vec3::Y * crate::terrain::MAX_GROUND_STEP,
                    3.0,
                    crate::worm::GROUND_OFFSET,
                );
                y.is_none_or(|y| (y - proposed.y).abs() > crate::terrain::MAX_GROUND_STEP)
            },
        )
        .expect("micro-step probe must run");
    assert!(
        micro_step_rejected,
        "first micro-step toward home must be unsupported at the rim"
    );

    step_until(&mut app, budget, |world| {
        world
            .get::<MeleePursuit>(worm)
            .is_some_and(|pursuit| pursuit.phase == MeleePhase::Waiting)
    });
    let settled = app
        .world()
        .get::<Transform>(worm)
        .expect("worm pose after returning")
        .translation;
    assert!(
        settled.xz().distance(home.xz()) < 1.0,
        "returning worm must reach home {home}, stopped at {settled}"
    );

    // With the rim clear, the entrance prompt is exposed from the ledge again.
    let ledge = crate::headless_harness::worm_nest_return_floor(&mut app);
    super::outpost::place_player(&mut app, ledge + Vec3::Y * PLAYER_GROUND_OFFSET);
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            "worm_nest_entrance"
        )))
    );
}

#[test]
fn worm_nest_quest_discovery_sightline_defeat_persistence_and_rollback() {
    let mut app = playing_game();
    assert_discovery_and_entry_progression(&mut app);
    assert_sightline_occlusion_non_facing_and_decoys(&mut app);
    assert_defeat_rollback_repeat_visit_and_renewal(&mut app);
}

fn assert_discovery_and_entry_progression(app: &mut App) {
    let worm_nest_id = crate::worm_nest::LOCATION_ID;
    let world = app.world();
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .status(crate::quest::WORM_NEST),
        None
    );
    assert!(!world.resource::<QuestJournal>().beacon_powered());
    assert!(
        !world
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&worm_nest_id)
    );

    // Reaching the surface cove discovers worm_nest once and activates Enter without Relay/beacon.
    let xp_before = earned_xp(world);
    let pin_xp = u64::from(
        world
            .resource::<Locations>()
            .locations
            .iter()
            .find(|location| location.id == worm_nest_id)
            .expect("shipped worm_nest location")
            .xp,
    );
    place_player_on_return_ledge(app);
    assert_eq!(earned_xp(app.world()), xp_before + pin_xp);
    assert_worm_nest_stage(app.world(), 0, &[]);

    // Rejected wrong-area or blocked interaction must never settle Enter the worm nest.
    app.world_mut()
        .trigger(UseDungeonTarget(Entity::PLACEHOLDER));
    app.update();
    assert_worm_nest_stage(app.world(), 0, &[]);

    // Successful descent settles Enter the worm nest and advances to Explore the worm nest.
    descend_into_worm_nest_from_cove(app);
    assert_worm_nest_stage(app.world(), 1, &[0]);
    assert_eq!(earned_xp(app.world()), xp_before + pin_xp);
}

fn assert_sightline_occlusion_non_facing_and_decoys(app: &mut App) {
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    // Behind the authored bend, passive sight stays blocked even while killing other burrowers.
    super::outpost::place_player(
        app,
        area_origin + APPROACH_BEND_MID_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    for _ in 0..4 {
        app.update();
    }
    assert_worm_nest_stage(app.world(), 1, &[0]);

    for decoy_id in [
        "worm_nest_bend_centiworm",
        "worm_nest_vaulted_west_moth",
        "worm_nest_brood_south_drone",
    ] {
        let decoy = super::encounter(
            app.world_mut(),
            EncounterId::Added(ContentId::new(decoy_id)),
        );
        defeat_encounter_with_hit(app, decoy);
    }
    assert_worm_nest_stage(app.world(), 1, &[0]);

    // Wrong area (Nivalis Basin) must never trigger Broodmother sight credit.
    climb_out_of_worm_nest(app);
    for _ in 0..4 {
        app.update();
    }
    assert_worm_nest_stage(app.world(), 1, &[0]);

    // Entering Area::WormNest at the reveal throat settles Explore regardless of camera/player facing.
    descend_into_worm_nest_from_cove(app);
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    super::outpost::place_player(
        app,
        area_origin + REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    app.world_mut().actor_data_mut::<Transform>().rotation =
        Quat::from_rotation_y(std::f32::consts::PI);
    for _ in 0..3 {
        app.update();
    }
    assert_worm_nest_stage(app.world(), 2, &[0, 1]);
}

fn assert_defeat_rollback_repeat_visit_and_renewal(app: &mut App) {
    let broodmother_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    let (brood_xp, quest_xp) = broodmother_xp_and_quest_xp(app.world());

    // Save a pre-fight bed checkpoint with Defeat the worm queen active.
    climb_out_of_worm_nest(app);
    sleep_days_at_outpost_bed(app, 1);
    let pre_fight_xp = earned_xp(app.world());

    // Defeat the Broodmother inside the nest and verify completion + single XP award.
    descend_into_worm_nest_from_cove(app);
    let broodmother = super::encounter(app.world_mut(), broodmother_id);
    defeat_encounter_with_hit(app, broodmother);
    assert_worm_nest_complete(app.world());
    assert_eq!(earned_xp(app.world()), pre_fight_xp + brood_xp + quest_xp);

    // Death rollback restores pre-fight journal objective, living Broodmother, and pre-fight XP.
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
    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    assert_worm_nest_stage(app.world(), 2, &[0, 1]);
    assert_eq!(earned_xp(app.world()), pre_fight_xp);
    // Complete again, clear one of every disposable family, repeat-visit, renew, and reload.
    descend_into_worm_nest_from_cove(app);
    let broodmother = super::encounter(app.world_mut(), broodmother_id);
    assert!(app.world().get::<Dead>(broodmother).is_none());
    defeat_encounter_with_hit(app, broodmother);
    assert_worm_nest_complete(app.world());
    for disposable in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_west_alcove_centiworm",
        "worm_nest_vaulted_west_moth",
        "worm_nest_brood_west_drone",
    ] {
        let entity = super::encounter(
            app.world_mut(),
            EncounterId::Added(ContentId::new(disposable)),
        );
        defeat_encounter_with_hit(app, entity);
    }
    let xp_after_clear = earned_xp(app.world());

    // Leaving and reentering preserves completion without extra XP.
    climb_out_of_worm_nest(app);
    descend_into_worm_nest_from_cove(app);
    assert_worm_nest_complete(app.world());
    assert_eq!(earned_xp(app.world()), xp_after_clear);

    // Sleeping through Area::WormNest renewal and reloading keeps the queen dead while disposables return.
    climb_out_of_worm_nest(app);
    sleep_days_at_outpost_bed(app, crate::save::RESPAWN_DAYS);
    load_session(app);
    assert_worm_nest_complete(app.world());
    assert_eq!(earned_xp(app.world()), xp_after_clear);
    descend_into_worm_nest_from_cove(app);
    let reloaded_queen = super::encounter(app.world_mut(), broodmother_id);
    assert!(app.world().get::<Dead>(reloaded_queen).is_some());
    for returning in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_west_alcove_centiworm",
        "worm_nest_vaulted_west_moth",
        "worm_nest_brood_west_drone",
    ] {
        let entity = super::encounter(
            app.world_mut(),
            EncounterId::Added(ContentId::new(returning)),
        );
        assert!(app.world().get::<Dead>(entity).is_none());
    }
}

#[test]
fn worm_nest_early_damage_single_hit_kill_and_loaded_discovery_checkpoint() {
    assert_undesignated_broodmother_hit_grants_no_credit();
    assert_early_non_lethal_hit_advances_exploration_before_passive_sight();
    assert_single_lethal_hit_completes_explore_and_defeat_together();
    assert_loaded_discovered_checkpoint_activates_without_repaying_xp();
}

fn assert_undesignated_broodmother_hit_grants_no_credit() {
    let (mut app, _) = prepare_occluded_nest_explore();
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    let areas = app.world().resource::<crate::content::Areas>().clone();
    let definition = app
        .world()
        .resource::<crate::content::Enemies>()
        .get(crate::content::EnemyArchetype::Broodmother.id())
        .expect("shipped broodmother catalog definition")
        .clone();
    let other_id = EncounterId::Added(ContentId::new("test_other_broodmother"));
    let other_broodmother = {
        let mut system_state: bevy::ecs::system::SystemState<(
            Commands,
            Res<crate::loading::EnemyVisuals>,
        )> = bevy::ecs::system::SystemState::new(app.world_mut());
        let (mut commands, visuals) = system_state
            .get_mut(app.world_mut())
            .expect("enemy visuals resource");
        let entity = crate::enemy::spawn_test_variant(
            &mut commands,
            &visuals,
            &definition,
            Transform::from_translation(area_origin + Vec3::new(-40.0, 0.0, -58.5)),
            AreaId::WormNest,
            other_id,
            crate::enemy::EncounterClass::Disposable,
            &areas,
        );
        system_state.apply(app.world_mut());
        entity
    };
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target: other_broodmother,
        damage: 5,
        contact: None,
    });
    app.update();
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::SightedBroodmother),
        "non-designated broodmother hit must not record SightedBroodmother"
    );
    defeat_encounter_with_hit(&mut app, other_broodmother);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::SightedBroodmother),
        "lethal hit on non-designated broodmother must not record SightedBroodmother"
    );
    assert_worm_nest_stage(app.world(), 1, &[0]);
}

fn prepare_occluded_nest_explore() -> (App, Entity) {
    let mut app = playing_game();
    let area_origin = super::area_origin(app.world(), AreaId::WormNest);
    descend_into_worm_nest_from_cove(&mut app);
    assert_worm_nest_stage(app.world(), 1, &[0]);

    super::outpost::place_player(
        &mut app,
        area_origin + APPROACH_BEND_MID_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    for _ in 0..4 {
        app.update();
    }
    assert_worm_nest_stage(app.world(), 1, &[0]);
    let broodmother = super::encounter(
        app.world_mut(),
        EncounterId::Added(crate::broodmother::ENCOUNTER_ID),
    );
    (app, broodmother)
}

fn assert_early_non_lethal_hit_advances_exploration_before_passive_sight() {
    let (mut app, broodmother) = prepare_occluded_nest_explore();
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target: broodmother,
        damage: 5,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(broodmother).is_none());
    assert_worm_nest_stage(app.world(), 2, &[0, 1]);
}

fn assert_single_lethal_hit_completes_explore_and_defeat_together() {
    let (mut app, broodmother) = prepare_occluded_nest_explore();
    let (brood_xp, quest_xp) = broodmother_xp_and_quest_xp(app.world());
    let xp_before = earned_xp(app.world());
    defeat_encounter_with_hit(&mut app, broodmother);
    assert_worm_nest_complete(app.world());
    assert_eq!(earned_xp(app.world()), xp_before + brood_xp + quest_xp);
    app.update();
    assert_eq!(earned_xp(app.world()), xp_before + brood_xp + quest_xp);
}

fn assert_loaded_discovered_checkpoint_activates_without_repaying_xp() {
    let mut app = playing_game();
    sleep_days_at_outpost_bed(&mut app, 1);
    let mut snapshot = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .cloned()
        .expect("saved bed checkpoint");
    assert!(
        !snapshot
            .discovered_locations()
            .0
            .contains(&crate::worm_nest::LOCATION_ID),
        "baseline checkpoint must not already list the worm nest as discovered"
    );
    plutonian_game::save::test_support::discover_location(
        &mut snapshot,
        crate::worm_nest::LOCATION_ID,
    );
    let saved_xp = snapshot.player_experience().0;
    app.world_mut()
        .resource_mut::<RunSave>()
        .set_checkpoint(snapshot);

    load_session(&mut app);
    assert_worm_nest_stage(app.world(), 0, &[]);
    assert_eq!(earned_xp(app.world()), saved_xp);

    // Stepping into the worm_nest cove after load must not repay discovery XP.
    let ledge = crate::headless_harness::worm_nest_return_floor(&mut app);
    super::outpost::place_player(&mut app, ledge + Vec3::Y * PLAYER_GROUND_OFFSET);
    assert_eq!(earned_xp(app.world()), saved_xp);
    assert_worm_nest_stage(app.world(), 0, &[]);
}
