//! The Crossing's terrain and fixtures follow the Nivalis Basin origin.

use super::{super::shifted_playing_game, crossing::reenter_surface};
use crate::{
    GameState,
    content::{Areas, ContentId, Locations, NpcId, test_areas},
    crossing::{
        Caravan, CrossingGate, InnAuditorStation, gate_center, inn_auditor_post, offstage_post,
    },
    dialogue::Speaker,
    headless_harness::{journal_with_cavern_gate_open, place_player, step_until},
    interaction::ReadableNotice,
    world::AreaId,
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
