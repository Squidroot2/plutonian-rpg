//! The Crossing's terrain and fixtures follow the Nivalis Basin origin.

use super::{super::playing_game, super::shifted_playing_game, crossing::reenter_surface};
use crate::{
    GameState,
    content::{Areas, ContentId, Locations, NpcId, Placements, test_areas},
    crossing::{
        Caravan, CrossingGate, InnAuditorStation, gate_center, inn_auditor_post,
        inn_cellar_hatch_anchor, inn_cellar_return_probe, offstage_post,
    },
    dialogue::Speaker,
    dungeon::PortalMouth,
    guard::guard_home,
    headless_harness::{
        campaign_site, inn_cellar_return_floor, journal_with_cavern_gate_open, place_player,
        step_until,
    },
    interaction::ReadableNotice,
    world::{AreaId, WorldSite},
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// The convoy's progress and the positions of its wagons, in spawn order.
fn convoy(world: &mut World) -> (f32, bool, Vec<Vec3>) {
    let (caravan, wagons) = world
        .query::<(&Caravan, &Children)>()
        .single(world)
        .expect("one caravan");
    let positions = wagons
        .iter()
        .map(|wagon| {
            let pose = world.get::<Transform>(wagon).expect("wagon pose");
            pose.translation
        })
        .collect();
    (caravan.snapshot().distance, caravan.is_parked(), positions)
}

/// Wagon positions when staged, after a mid-route rebuild, and parked,
/// relative to the Basin shift.
fn drive_convoy(delta: Vec3) -> [Vec<Vec3>; 3] {
    let mut app = shifted_playing_game(delta);
    app.world_mut()
        .insert_resource(journal_with_cavern_gate_open());
    let mut caravans = app.world_mut().query::<&Caravan>();
    step_until(&mut app, 300, |world| caravans.single(world).is_ok());
    let (distance, _, staged) = convoy(app.world_mut());
    assert_eq!(distance, 0.0, "nobody has approached yet");

    let approach = gate_center(&test_areas()) + delta + Vec3::new(13.0, -2.1, -8.2);
    place_player(&mut app, approach);
    step_until(&mut app, 500, |world| {
        caravans
            .single(world)
            .is_ok_and(|caravan| caravan.snapshot().distance > 4.0)
    });
    let (left_at, _, before) = convoy(app.world_mut());

    reenter_surface(&mut app);
    let (resumed_at, parked, resumed) = convoy(app.world_mut());
    assert!(!parked);
    let travelled = resumed_at - left_at;
    assert!((0.0..0.5).contains(&travelled), "restarted at {resumed_at}");
    // Restoration keeps the staged height until the next probe, so only XZ is comparable.
    for (old, new) in before.iter().zip(&resumed) {
        let moved = old.xz().distance(new.xz());
        assert!(moved <= travelled + 0.05, "{old} became {new}");
    }
    app.update();
    let (_, _, ticked) = convoy(app.world_mut());
    for (old, new) in resumed.iter().zip(&ticked) {
        assert!(
            old.xz().distance(new.xz()) < 0.2,
            "jumped from {old} to {new}"
        );
    }

    place_player(&mut app, approach);
    step_until(&mut app, 2_000, |world| {
        caravans.single(world).is_ok_and(Caravan::is_parked)
    });
    let (_, _, parked) = convoy(app.world_mut());

    reenter_surface(&mut app);
    let (_, still_parked, restaged) = convoy(app.world_mut());
    assert!(still_parked);
    for (old, new) in parked.iter().zip(&restaged) {
        assert!(old.distance(*new) < 0.05, "{old} restaged at {new}");
    }

    [staged, resumed, restaged].map(|stage| stage.into_iter().map(|at| at - delta).collect())
}

#[test]
fn a_shifted_basin_carries_the_convoy_route_through_restoration() {
    let shipped = drive_convoy(Vec3::ZERO);
    let shifted = drive_convoy(Vec3::new(120.0, 35.0, -240.0));

    for (stage, (expected, actual)) in ["staged", "resumed", "parked"]
        .iter()
        .zip(shipped.iter().zip(&shifted))
    {
        assert_eq!(expected.len(), actual.len(), "{stage}");
        for (expected, actual) in expected.iter().zip(actual) {
            assert!(
                expected.distance(*actual) < 0.2,
                "{stage}: {actual} should match {expected}"
            );
        }
    }
}

const ILO_COUNT_BOOK_ID: ContentId = ContentId::new("ilo_count_book");

#[test]
fn a_shifted_basin_holds_the_auditor_offstage_until_the_meeting() {
    let delta = Vec3::new(120.0, 35.0, -240.0);
    let mut app = shifted_playing_game(delta);
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world
                .query::<(&NpcId, &Transform)>()
                .iter(world)
                .any(|(id, _)| *id == NpcId::Auditor)
    });
    let world = app.world_mut();
    let mut auditors = world.query::<(&NpcId, &Transform, &Visibility)>();
    let (_, pose, visibility) = auditors
        .iter(world)
        .find(|(id, ..)| **id == NpcId::Auditor)
        .expect("the auditor is spawned");
    assert_eq!(pose.translation, offstage_post(&test_areas()) + delta);
    assert_eq!(*visibility, Visibility::Hidden);
    assert!(
        world
            .query::<(&NpcId, &Speaker)>()
            .iter(world)
            .all(|(id, _)| *id != NpcId::Auditor),
        "the offstage auditor has no speaker"
    );
}

#[test]
fn a_shifted_basin_moves_the_crossing_and_restores_its_gate_without_accumulating_lift() {
    let delta = Vec3::new(120.0, 35.0, -240.0);
    let mut app = shifted_playing_game(delta);
    let world = app.world_mut();

    let mut roots = world.query::<(&Name, &Transform)>();
    for name in ["Listening Flats", "Listening Flats collision"] {
        let (_, root) = roots
            .iter(world)
            .find(|(candidate, _)| candidate.as_str() == name)
            .expect("Flats terrain root");
        assert_eq!(root.translation, delta, "{name}");
    }

    let mut notices = world.query::<(&ReadableNotice, &Transform, &Name)>();
    let book = notices
        .iter(world)
        .find(|(.., name)| name.as_str() == "Ilo's count book")
        .expect("the count book")
        .1
        .translation;
    let anchor = test_areas()
        .get(AreaId::NivalisBasin)
        .expect("Nivalis Basin is catalogued")
        .readable_notices
        .iter()
        .find(|site| site.id == ILO_COUNT_BOOK_ID)
        .expect("the count book is a Basin readable site")
        .anchor_local;
    assert_eq!(
        book,
        crate::content::world_point(
            &test_areas(),
            AreaId::NivalisBasin,
            Vec3::from_array(anchor)
        ) + delta
    );
    let station = world
        .query_filtered::<&Transform, With<InnAuditorStation>>()
        .single(world)
        .expect("one inn station")
        .translation;
    assert_eq!(station, inn_auditor_post(&test_areas()) + delta);

    let closed = gate_center(&test_areas()) + delta;
    let mut gates = world.query::<(&mut CrossingGate, &mut Transform)>();
    let (_, pose) = gates.single(world).expect("one gate");
    assert_eq!(pose.translation, closed);

    world.insert_resource(journal_with_cavern_gate_open());
    step_until(&mut app, 100, |world| {
        world
            .query_filtered::<&Transform, With<CrossingGate>>()
            .single(world)
            .is_ok_and(|pose| pose.translation.y > closed.y + 0.5)
    });
    let world = app.world_mut();
    let (gate, mut pose) = gates.single_mut(world).expect("one gate");
    assert!(!gate.open(), "the lift is still partial");
    let (elapsed, partial) = (gate.elapsed(), pose.translation);
    let mut gate = gate;
    for _ in 0..2 {
        gate.restore(elapsed, &mut pose);
        assert_eq!(pose.translation, partial);
    }
    gate.restore(0.0, &mut pose);
    assert_eq!(pose.translation, closed);
    gate.restore(elapsed, &mut pose);
    assert_eq!(pose.translation, partial);

    step_until(&mut app, 300, |world| {
        world
            .query::<&CrossingGate>()
            .single(world)
            .is_ok_and(CrossingGate::open)
    });
    let world = app.world_mut();
    let (mut gate, mut pose) = gates.single_mut(world).expect("one gate");
    let lifted = pose.translation;
    assert!(lifted.y > partial.y);
    let elapsed = gate.elapsed();
    gate.restore(elapsed, &mut pose);
    assert_eq!(pose.translation, lifted);
}

/// Positions that must follow a Basin origin shift, read from one fresh
/// campaign in the shipped and shifted layouts.
struct BasinSnapshot {
    hatch_anchor: Vec3,
    hatch_mouth: Vec3,
    return_probe: Vec3,
    return_floor: Vec3,
    cellar_mouth: Vec3,
    cellar_landing: Vec3,
    gate: Vec3,
    guard_home: Vec3,
    beacon: Vec3,
}

fn basin_snapshot(app: &mut App) -> BasinSnapshot {
    let world = app.world_mut();
    let areas = world.resource::<Areas>().clone();
    let guard_post = world
        .resource::<Placements>()
        .guard_posts()
        .next()
        .expect("a shipped guard post")
        .clone();
    let hatch_mouth = {
        let mut mouths = world.query::<(&PortalMouth, &Transform)>();
        mouths
            .iter(world)
            .find_map(|(mouth, pose)| {
                (mouth.key.as_str() == "inn_cellar_entrance").then_some(pose.translation)
            })
            .expect("the Basin hatch mouth")
    };
    let gate = {
        let mut gates = world.query_filtered::<&Transform, With<CrossingGate>>();
        gates.single(world).expect("one Crossing gate").translation
    };
    let beacon = campaign_site(world, WorldSite::Beacon);
    let cellar_mouth = areas
        .transition_ends_in(AreaId::InnCellar)
        .find(|(end, _)| end.portal.as_str() == "inn_cellar_exit")
        .map(|(_, anchor)| Vec3::from_array(anchor))
        .expect("the cellar return mouth");
    let cellar_landing = areas
        .transition_from(AreaId::NivalisBasin, "inn_cellar_entrance")
        .map(|route| Vec3::from_array(route.landing_world))
        .expect("the descent into the cellar");
    BasinSnapshot {
        hatch_anchor: inn_cellar_hatch_anchor(&areas),
        hatch_mouth,
        return_probe: inn_cellar_return_probe(&areas),
        return_floor: inn_cellar_return_floor(app),
        cellar_mouth,
        cellar_landing,
        gate,
        guard_home: guard_home(&areas, &guard_post).translation,
        beacon,
    }
}

/// In one fresh campaign each, the shifted Basin carries the hatch mouth,
/// the return probe and the walkable floor under it, the Crossing gate, a
/// guard post and the beacon by the same delta, while the cellar-side
/// mouth and landing stay fixed. Guard, outpost-fixture and gate
/// resolution at a shifted origin are pinned separately in
/// `guard::tests`, the outpost rebuild test and
/// `a_shifted_basin_moves_the_crossing_and_restores_its_gate_without_accumulating_lift`;
/// this test adds the hatch and return floor to that same delta.
#[test]
fn a_shifted_basin_moves_the_inn_hatch_and_return_floor_with_the_gate() {
    let delta = Vec3::new(120.0, 35.0, -240.0);
    let shipped = basin_snapshot(&mut playing_game());
    let shifted = basin_snapshot(&mut shifted_playing_game(delta));

    for (label, before, after) in [
        ("hatch anchor", shipped.hatch_anchor, shifted.hatch_anchor),
        ("hatch mouth", shipped.hatch_mouth, shifted.hatch_mouth),
        ("return probe", shipped.return_probe, shifted.return_probe),
        ("return floor", shipped.return_floor, shifted.return_floor),
        ("Crossing gate", shipped.gate, shifted.gate),
        ("guard home", shipped.guard_home, shifted.guard_home),
        ("beacon", shipped.beacon, shifted.beacon),
    ] {
        let moved = after - before;
        assert!(
            (moved - delta).length() < 0.06,
            "{label} moved by {moved:?}, expected the Basin delta {delta:?} exactly once"
        );
    }
    for (label, before, after) in [
        ("cellar mouth", shipped.cellar_mouth, shifted.cellar_mouth),
        (
            "cellar landing",
            shipped.cellar_landing,
            shifted.cellar_landing,
        ),
    ] {
        assert!(
            before.abs_diff_eq(after, 0.001),
            "{label} moved from {before} to {after} when only the Basin shifted"
        );
    }
    // The floor is the ground under the probe in both layouts: same XZ,
    // and the probe-to-floor drop is unchanged rather than re-derived.
    for snapshot in [&shipped, &shifted] {
        assert!(
            snapshot
                .return_floor
                .xz()
                .abs_diff_eq(snapshot.return_probe.xz(), 0.001),
            "return floor {} must sit under return probe {}",
            snapshot.return_floor,
            snapshot.return_probe
        );
    }
    let shipped_drop = shipped.return_probe.y - shipped.return_floor.y;
    let shifted_drop = shifted.return_probe.y - shifted.return_floor.y;
    assert!(
        (shifted_drop - shipped_drop).abs() < 0.06,
        "probe-to-floor drop changed from {shipped_drop} to {shifted_drop}"
    );
}

fn second_light(world: &mut World) -> (Vec3, Visibility) {
    world
        .query::<(&Name, &Transform, &Visibility, &PointLight)>()
        .iter(world)
        .find_map(|(name, pose, visibility, _)| {
            (name.as_str() == "Second light").then_some((pose.translation, *visibility))
        })
        .expect("Nivalis Basin owns a single second light")
}

fn auditor(world: &mut World) -> (Entity, Vec3) {
    let mut query = world.query::<(Entity, &NpcId, &Transform)>();
    query
        .iter(world)
        .find_map(|(entity, id, transform)| {
            (*id == NpcId::Auditor).then_some((entity, transform.translation))
        })
        .expect("the surface owns the auditor")
}

#[test]
fn a_shifted_basin_runs_the_overlook_light_lesson() {
    let delta = Vec3::new(120.0, 35.0, -240.0);
    let mut app = shifted_playing_game(delta);
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world
                .query::<(&NpcId, &Transform)>()
                .iter(world)
                .any(|(id, _)| *id == NpcId::Auditor)
    });
    let (overlook, inn) = {
        let world = app.world();
        let areas = world.resource::<Areas>();
        let locations = world.resource::<Locations>();
        let center = |id: &str| {
            let location = locations
                .locations
                .iter()
                .find(|location| location.id == ContentId::new(id))
                .expect("shipped location");
            Vec3::from_array(location.position_world(areas).expect("location center"))
        };
        (center("overlook"), center("inn"))
    };
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = std::f32::consts::PI;
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    for _ in 0..250 {
        app.update();
    }
    let (waiting, visibility) = second_light(app.world_mut());
    assert_ne!(
        visibility,
        Visibility::Hidden,
        "the approach window is live at the shifted overlook"
    );
    let waiting_local = waiting - delta;
    assert!(
        (waiting_local - Vec3::new(-109.0, 6.5, 17.5)).length() < 1.0,
        "waiting light at Basin-local {waiting_local}"
    );
    let (auditor_entity, _) = auditor(app.world_mut());
    assert_eq!(
        app.world().get::<Visibility>(auditor_entity),
        Some(&Visibility::Hidden),
        "the auditor stays offstage until the lesson is learned"
    );
    // Hold the lesson in Waiting behind an obstruction, as at zero origin.
    let obstruction = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(12.0, 12.0, 1.0),
            Transform::from_translation(overlook.lerp(waiting, 0.5)),
        ))
        .id();
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    for _ in 0..150 {
        app.update();
    }
    assert!(
        (second_light(app.world_mut()).0.x - waiting.x).abs() < 0.01,
        "the blocked light stays at its waiting X"
    );
    app.world_mut().despawn(obstruction);
    step_until(&mut app, 600, |world| {
        (second_light(world).0.x - waiting.x).abs() > 0.1
    });
    let learning_local_x = second_light(app.world_mut()).0.x - delta.x;
    assert!(
        learning_local_x > waiting_local.x && learning_local_x < waiting_local.x + 3.01,
        "the learning replay moved the Basin-local X to {learning_local_x}"
    );
    assert_eq!(
        app.world().get::<Visibility>(auditor_entity),
        Some(&Visibility::Hidden),
        "the auditor is still offstage mid-lesson"
    );
    step_until(&mut app, 600, |world| {
        let mut query = world.query::<(Entity, &NpcId, &Visibility)>();
        query.iter(world).any(|(entity, id, visibility)| {
            *id == NpcId::Auditor && *visibility != Visibility::Hidden && entity == auditor_entity
        })
    });
    let (_, start) = auditor(app.world_mut());
    let start_local = start - delta;
    let overlook_local = overlook - delta;
    assert!(
        start_local.z > overlook_local.z,
        "the auditor approaches from behind the player at {start_local}"
    );
    assert!(
        start_local.xz().distance(overlook_local.xz()) < 8.0,
        "the auditor starts beside the shifted player at {start_local}"
    );
    // Retreating from the overlook cancels the encounter and hides the light.
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    step_until(&mut app, 200, |world| {
        second_light(world).1 == Visibility::Hidden
    });
    // Re-entering below the lip, in the valley, makes the light live again
    // on the same Basin-local path.
    place_player(&mut app, Vec3::new(-100.0, 5.0, 0.0) + delta);
    step_until(&mut app, 200, |world| {
        second_light(world).1 != Visibility::Hidden
    });
    let (valley_light, _) = second_light(app.world_mut());
    let valley_local = valley_light - delta;
    assert!(
        (valley_local - Vec3::new(-109.0, 24.7, -24.0)).length() < 3.0,
        "valley light at Basin-local {valley_local}"
    );
}
