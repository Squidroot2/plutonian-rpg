//! The Crossing's terrain and fixtures follow the Nivalis Basin origin.

use super::super::game;
use crate::{
    GameState,
    content::{ContentId, NpcId, shift_area_origin, test_areas},
    crossing::{CrossingGate, InnAuditorStation, gate_center, inn_auditor_post, offstage_post},
    dialogue::Speaker,
    headless_harness::{journal_with_cavern_gate_open, load_session, step_until},
    interaction::ReadableNotice,
    world::AreaId,
};
use bevy::prelude::*;

const ILO_COUNT_BOOK_ID: ContentId = ContentId::new("ilo_count_book");

#[test]
fn a_shifted_basin_holds_the_auditor_offstage_until_the_meeting() {
    let delta = Vec3::new(120.0, 35.0, -240.0);
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    shift_area_origin(
        &mut app.world_mut().resource_mut::<crate::content::Areas>(),
        AreaId::NivalisBasin,
        delta,
    );
    load_session(&mut app);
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
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    shift_area_origin(
        &mut app.world_mut().resource_mut::<crate::content::Areas>(),
        AreaId::NivalisBasin,
        delta,
    );
    load_session(&mut app);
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
