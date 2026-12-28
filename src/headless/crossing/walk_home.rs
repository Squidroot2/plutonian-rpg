//! The auditor's walk into Nivalis from wherever it has to start.

use super::super::{
    navigation::{ground, instance_of},
    playing_game,
};
use crate::headless_harness::step_until;
use crate::{
    content::NpcId,
    crossing::{
        COURTYARD_AUDITOR_POST, CrossingGate, GATE_CENTER, GATE_SIZE, VILLAGER_BODY_SIZE,
        village::{self, Homebound},
    },
    dialogue::Speaker,
    player::NpcGait,
    quest::QuestJournal,
    world::AreaId,
};
use bevy::prelude::*;

const WALK_BUDGET: usize = 8_000;
const ARRIVAL_TOLERANCE_M: f32 = 0.25;
/// No single update may carry a walker further than this.
const MAX_STRIDE_M: f32 = 0.5;
/// Long enough for a held walker to stall and plan again several times.
const HOLD_SECONDS: f32 = 5.0;
/// A walker this near the gate's centre plane has walked up to the leaf.
const GATE_REACHED_M: f32 = GATE_SIZE.z * 0.5 + VILLAGER_BODY_SIZE.x;

/// Stand the auditor on the ground under `from` and send it to the courtyard.
fn send_auditor_home(app: &mut App, from: Vec3) -> Entity {
    let world = app.world_mut();
    let surface = instance_of(world, AreaId::NivalisBasin);
    let start = ground(world, surface, from);
    let auditor = world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == NpcId::Auditor).then_some(entity))
        .expect("the auditor is spawned");
    let mut actor = world.entity_mut(auditor);
    actor
        .get_mut::<Transform>()
        .expect("the auditor has a pose")
        .translation = start;
    actor.insert((Homebound::new(NpcId::Auditor), village::travel()));
    auditor
}

fn position(world: &World, actor: Entity) -> Vec3 {
    world
        .get::<Transform>(actor)
        .expect("the walker has a pose")
        .translation
}

/// Run the fixed clock forward while a walker is expected to stay put.
fn hold(app: &mut App) {
    let until = app.world().resource::<Time<Fixed>>().elapsed_secs() + HOLD_SECONDS;
    step_until(app, WALK_BUDGET, |world| {
        world.resource::<Time<Fixed>>().elapsed_secs() >= until
    });
}

fn finish_walk(app: &mut App, auditor: Entity, name: &str) {
    let mut last = position(app.world(), auditor);
    for _ in 0..WALK_BUDGET {
        app.update();
        let world = app.world();
        let at = position(world, auditor);
        assert!(
            at.distance(last) < MAX_STRIDE_M,
            "{name}: jumped from {last} to {at}"
        );
        last = at;
        if world.get::<Homebound>(auditor).is_none() {
            assert!(
                at.xz().distance(COURTYARD_AUDITOR_POST.xz()) < ARRIVAL_TOLERANCE_M,
                "{name}: stopped at {at}"
            );
            assert!(world.get::<Speaker>(auditor).is_some());
            assert_eq!(world.get::<NpcGait>(auditor), Some(&NpcGait::Idle));
            super::assert_pieces(world, auditor, NpcId::Auditor);
            return;
        }
    }
    panic!("{name}: still walking at {last} after {WALK_BUDGET} steps");
}

/// A journal driven through the relay story with the cavern defeat
/// requirement satisfied, for tests that seed an open southwest gate.
fn journal_with_cavern_gate_open() -> QuestJournal {
    let mut journal = crate::quest::test_relay_journal();
    journal.offer_cavern_report();
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("reported_archive_hushcap"),
        )
        .expect("shipped fact");
    let placements = journal
        .defeat_requirement(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("cavern defeat requirement")
        .placements;
    for id in placements {
        journal.record_defeat(id);
    }
    journal
}

pub(super) fn open_gate(app: &mut App) {
    app.world_mut()
        .insert_resource(journal_with_cavern_gate_open());
    step_until(app, 300, |world| {
        world
            .query::<&CrossingGate>()
            .single(world)
            .is_ok_and(CrossingGate::open)
    });
}

#[test]
fn the_auditor_walks_from_the_overlook_to_the_courtyard() {
    let mut app = playing_game();
    open_gate(&mut app);
    // The surface route probes cover the valley floor and roadside. Use the
    // elevated overlook to exercise the full walk over terrain into the courtyard.
    let auditor = send_auditor_home(&mut app, Vec3::new(-117.0, 40.0, 76.0));
    finish_walk(&mut app, auditor, "overlook");
}

#[test]
fn a_closed_gate_holds_a_walker_until_it_opens() {
    let mut app = playing_game();
    let auditor = send_auditor_home(&mut app, Vec3::new(GATE_CENTER.x, 1.0, 34.0));
    let reached_z = GATE_CENTER.z + GATE_REACHED_M;
    step_until(&mut app, WALK_BUDGET, |world| {
        position(world, auditor).z < reached_z
    });
    hold(&mut app);
    let held = position(app.world(), auditor);
    assert!(app.world().get::<Homebound>(auditor).is_some());
    assert!(
        held.z > GATE_CENTER.z,
        "walked through the closed gate to {held}"
    );

    open_gate(&mut app);
    finish_walk(&mut app, auditor, "gate");
}

#[test]
fn a_walker_with_no_route_stands_idle_and_sets_off_once_it_has_one() {
    let mut app = playing_game();
    open_gate(&mut app);
    let auditor = send_auditor_home(&mut app, Vec3::new(-70.0, 1.0, 45.0));
    let grounded = position(app.world(), auditor);
    // Far above any floor, so the walk starts off the mesh.
    let stranded = grounded + Vec3::Y * 20.0;
    app.world_mut()
        .get_mut::<Transform>(auditor)
        .expect("the walker has a pose")
        .translation = stranded;

    hold(&mut app);
    assert_eq!(position(app.world(), auditor), stranded);
    assert!(app.world().get::<Homebound>(auditor).is_some());
    assert_eq!(app.world().get::<NpcGait>(auditor), Some(&NpcGait::Idle));

    app.world_mut()
        .get_mut::<Transform>(auditor)
        .expect("the walker has a pose")
        .translation = grounded;
    finish_walk(&mut app, auditor, "stranded");
}
