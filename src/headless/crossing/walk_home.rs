//! The auditor's walk into Nivalis from wherever it has to start.

use super::super::{
    navigation::{ground, instance_of},
    playing_game,
};
use crate::headless_harness::step_until;
use crate::{
    content::NpcId,
    crossing::{
        COURTYARD_AUDITOR_POST, CrossingGate, GATE_CENTER,
        village::{self, Homebound},
    },
    dialogue::Speaker,
    player::NpcGait,
    quest::{QuestAction, QuestJournal},
    world::Area,
};
use bevy::prelude::*;

const WALK_BUDGET: usize = 8_000;
const ARRIVAL_TOLERANCE_M: f32 = 0.25;
/// No single update may carry a walker further than this.
const MAX_STRIDE_M: f32 = 0.5;

/// Stand the auditor on the ground under `from` and send it to the courtyard.
fn send_auditor_home(app: &mut App, from: Vec3) -> Entity {
    let world = app.world_mut();
    let surface = instance_of(world, Area::Surface);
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
            return;
        }
    }
    panic!("{name}: still walking at {last} after {WALK_BUDGET} steps");
}

fn open_gate(app: &mut App) {
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::DefeatedFiveCavernHushcaps);
    step_until(app, 300, |world| {
        world
            .query::<&CrossingGate>()
            .single(world)
            .is_ok_and(CrossingGate::open)
    });
}

#[test]
fn the_auditor_walks_to_the_courtyard_from_anywhere_it_is_left() {
    let mut app = playing_game();
    open_gate(&mut app);
    for (name, from) in [
        ("overlook", Vec3::new(-117.0, 40.0, 76.0)),
        ("valley floor", Vec3::new(-103.0, 1.0, 58.0)),
        ("roadside", Vec3::new(-107.5, 40.0, 89.0)),
        // Out on the open flats, far from where the meeting leaves the auditor.
        ("displaced", Vec3::new(-70.0, 1.0, 45.0)),
    ] {
        let auditor = send_auditor_home(&mut app, from);
        finish_walk(&mut app, auditor, name);
    }
}

#[test]
fn a_closed_gate_holds_a_walker_until_it_opens() {
    let mut app = playing_game();
    let auditor = send_auditor_home(&mut app, Vec3::new(GATE_CENTER.x, 1.0, 34.0));
    for _ in 0..600 {
        app.update();
    }
    let held = position(app.world(), auditor);
    assert!(app.world().get::<Homebound>(auditor).is_some());
    assert!(
        held.z > GATE_CENTER.z,
        "walked through the closed gate to {held}"
    );
    assert!(held.z < 30.0, "never reached the gate: {held}");

    open_gate(&mut app);
    finish_walk(&mut app, auditor, "gate");
}
