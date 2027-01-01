//! Fled NPCs finding their way back over the navigation mesh.

use super::{
    super::{
        navigation::{ground, instance_of},
        playing_game,
    },
    walk_home::open_gate,
};
use crate::{
    combat::Hit,
    content::{NpcId, test_npcs},
    crossing::{gate_center, village::Homebound},
    dialogue::{Dialogue, DialogueCatalog},
    headless_harness::{place_player, save_at_checkpoint_bed, step_until, tap_key},
    hostility::Hostility,
    interaction::{InteractionTarget, Nearby},
    navigation::AgentSize,
    npc_flight::FleeState,
    player::Player,
    save::{LiveRestoreMode, RunSave, capture_area_records},
    world::{AreaId, AreaInstance, WorldLayout, build_area, remove_area},
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::BTreeSet;

const SETTLE_BUDGET: usize = 10_000;
const RETURN_BUDGET: usize = 4_000;
const ARRIVAL_TOLERANCE_M: f32 = 0.25;
/// No single update may carry a walker further than this.
const MAX_STRIDE_M: f32 = 0.5;
/// How near the middle of a doorway a walker passes when it uses it.
const DOORWAY_REACH_M: f32 = 1.0;
/// Near enough to set a returning NPC running again.
const INTERRUPT_DISTANCE_M: f32 = 2.0;

/// A resident's doorway and the ground beyond their walls.
struct House {
    id: NpcId,
    doorway: Vec2,
    left: Vec2,
    right: Vec2,
    rear: Vec2,
}

const FAMILY_HOUSE: House = House {
    id: NpcId::Isera,
    doorway: Vec2::new(-6.4, -1.0),
    left: Vec2::new(-10.0, -6.2),
    right: Vec2::new(-10.0, 4.2),
    rear: Vec2::new(-15.2, -1.0),
};

const WORKSHOP: House = House {
    id: NpcId::Tovan,
    doorway: Vec2::new(-9.4, 8.0),
    left: Vec2::new(-13.0, 3.6),
    right: Vec2::new(-13.0, 12.8),
    rear: Vec2::new(-18.2, 8.0),
};

fn npc(world: &mut World, wanted: NpcId) -> Entity {
    world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == wanted).then_some(entity))
        .expect("the NPC is spawned")
}

fn position(world: &World, actor: Entity) -> Vec3 {
    world
        .get::<Transform>(actor)
        .expect("the NPC has a pose")
        .translation
}

fn flee_state(world: &World, actor: Entity) -> &FleeState {
    world.get::<FleeState>(actor).expect("the NPC can flee")
}

/// Open the gate and wait for the caravan's residents to reach their homes.
fn settled_village() -> App {
    let mut app = playing_game();
    open_gate(&mut app);
    // The convoy sets off once the player is near the open gate.
    place_player(
        &mut app,
        gate_center(&crate::content::test_areas()).with_y(1.0) - Vec3::Z * 3.0,
    );
    let residents = [FAMILY_HOUSE.id, WORKSHOP.id].map(|id| npc(app.world_mut(), id));
    step_until(&mut app, SETTLE_BUDGET, |world| {
        residents.iter().all(|&resident| {
            world.get::<FleeState>(resident).is_some() && world.get::<Homebound>(resident).is_none()
        })
    });
    app
}

fn stand_player_clear(app: &mut App) {
    place_player(
        app,
        WorldLayout::Campaign.initial_spawn(&crate::content::test_areas()),
    );
}

/// Strike `actor` into flight and set it down where its flight ended.
fn chase_to(app: &mut App, actor: Entity, spot: Vec2) {
    stand_player_clear(app);
    let source = app
        .world_mut()
        .query_filtered::<Entity, With<crate::player::Player>>()
        .single(app.world())
        .expect("one player");
    app.world_mut().write_message(Hit {
        source,
        target: actor,
        damage: 1,
        contact: None,
    });
    step_until(app, 10, |world| !flee_state(world, actor).can_talk());
    // Attacking a villager turns the guards on the player, which is not under test here.
    *app.world_mut().resource_mut::<Hostility>() = Hostility::default();
    let world = app.world_mut();
    let surface = instance_of(world, AreaId::NivalisBasin);
    let floor = ground(world, surface, Vec3::new(spot.x, 1.0, spot.y));
    world
        .get_mut::<Transform>(actor)
        .expect("the NPC has a pose")
        .translation = floor;
}

/// Walk until `actor` is at peace again, and report how near it passed `via`.
fn finish_return(app: &mut App, actor: Entity, home: Vec2, via: Vec2, name: &str) -> f32 {
    let mut last = position(app.world(), actor);
    let mut nearest = f32::INFINITY;
    for _ in 0..RETURN_BUDGET {
        app.update();
        let world = app.world();
        let at = position(world, actor);
        assert!(
            at.distance(last) < MAX_STRIDE_M,
            "{name}: jumped from {last} to {at}"
        );
        last = at;
        nearest = nearest.min(at.xz().distance(via));
        if flee_state(world, actor).can_talk() {
            assert!(
                at.xz().distance(home) < ARRIVAL_TOLERANCE_M,
                "{name}: stopped at {at}"
            );
            return nearest;
        }
    }
    panic!("{name}: still returning at {last} after {RETURN_BUDGET} steps");
}

fn walk_until_away_from(app: &mut App, actor: Entity, start: Vec3, distance: f32) {
    step_until(app, RETURN_BUDGET, |world| {
        position(world, actor).distance(start) > distance
    });
}

/// Radius of an upright actor capsule in world units,
/// so a scaled actor transform would show up.
pub(in crate::headless) fn capsule_radius_m(collider: &Collider) -> f32 {
    let shape = collider.shape_scaled();
    // Villagers raise their capsule inside a compound.
    let shape = shape
        .as_compound()
        .map_or(&**shape, |compound| &*compound.shapes()[0].1.0);
    shape.as_capsule().expect("a Plutonian is a capsule").radius
}

#[test]
fn every_spawned_plutonian_shares_the_humanoid_mesh_radius() {
    let mut app = settled_village();
    let world = app.world_mut();
    let mut actors =
        world.query_filtered::<(&Collider, Option<&NpcId>), Or<(With<Player>, With<NpcId>)>>();
    let mut seen = BTreeSet::new();
    for (collider, id) in actors.iter(world) {
        let radius = capsule_radius_m(collider);
        assert!(
            (radius - AgentSize::Humanoid.radius_m()).abs() < f32::EPSILON,
            "{id:?}: {radius} m"
        );
        seen.insert(id.copied());
    }
    // The Order lives in its own Area, where its roster test checks the same.
    let npcs = test_npcs();
    let everyone = npcs
        .ids()
        .filter(|&id| npcs.area(id) != AreaId::ClaraAbbey)
        .map(Some)
        .chain([None])
        .collect();
    assert_eq!(seen, everyone, "the player and every NPC has a collider");
}

#[test]
fn residents_chased_round_their_houses_return_through_the_doorway() {
    let mut app = settled_village();
    for house in [FAMILY_HOUSE, WORKSHOP] {
        let actor = npc(app.world_mut(), house.id);
        let home = position(app.world(), actor).xz();
        for (side, spot) in [
            ("left", house.left),
            ("right", house.right),
            ("rear", house.rear),
        ] {
            let name = format!("{:?} from the {side}", house.id);
            chase_to(&mut app, actor, spot);
            let nearest = finish_return(&mut app, actor, home, house.doorway, &name);
            assert!(
                nearest < DOORWAY_REACH_M,
                "{name}: passed {nearest} m from the doorway"
            );
        }
    }
}

#[test]
fn nemi_returns_to_his_post_from_behind_a_building_and_still_refuses() {
    let mut app = playing_game();
    let keeper = npc(app.world_mut(), NpcId::Nemi);
    let post = position(app.world(), keeper);
    chase_to(&mut app, keeper, FAMILY_HOUSE.rear);
    let fled_to = position(app.world(), keeper);
    let saved_flight = flee_state(app.world(), keeper).snapshot();

    // Area exit and re-entry during flight restores the feet pose and
    // the captured home exactly, with no vertical drift.
    let world = app.world_mut();
    let basin = instance_of(world, AreaId::NivalisBasin);
    capture_area_records(world, AreaId::NivalisBasin);
    remove_area(world, basin);
    let rebuilt = build_area(world, AreaId::NivalisBasin, LiveRestoreMode::Reentry)
        .expect("Nivalis Basin can rebuild");
    step_until(&mut app, SETTLE_BUDGET, |world| {
        world
            .get::<AreaInstance>(rebuilt)
            .is_some_and(AreaInstance::ready)
    });
    let keeper = npc(app.world_mut(), NpcId::Nemi);
    assert!(
        !flee_state(app.world(), keeper).can_talk(),
        "Area re-entry must preserve flight in progress"
    );
    let restored = position(app.world(), keeper);
    assert!(
        restored.distance(fled_to) < MAX_STRIDE_M,
        "Area re-entry restored at {restored}, fled to {fled_to}"
    );
    assert_eq!(
        flee_state(app.world(), keeper).snapshot().home(),
        saved_flight.home(),
        "Area re-entry must not displace the captured home"
    );

    // Checkpoint restore under its existing rules preserves the same
    // pose and home.
    save_at_checkpoint_bed(&mut app);
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    let saved = position(app.world(), keeper);
    app.world_mut()
        .resource_mut::<NextState<crate::GameState>>()
        .set(crate::GameState::Loading);
    app.update();
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
            && world
                .query::<(&NpcId, &FleeState)>()
                .iter(world)
                .any(|(id, _)| *id == NpcId::Nemi)
    });
    let keeper = npc(app.world_mut(), NpcId::Nemi);
    assert!(
        !flee_state(app.world(), keeper).can_talk(),
        "checkpoint restore must preserve flight in progress"
    );
    let restored = position(app.world(), keeper);
    assert!(
        restored.distance(saved) < MAX_STRIDE_M,
        "checkpoint restored at {restored}, saved at {saved}"
    );
    assert_eq!(
        flee_state(app.world(), keeper).snapshot().home(),
        saved_flight.home(),
        "checkpoint restore must not displace the captured home"
    );

    finish_return(&mut app, keeper, post.xz(), post.xz(), "Nemi");
    assert!(flee_state(app.world(), keeper).refuses());
    assert!(
        (position(app.world(), keeper).y - post.y).abs() < MAX_STRIDE_M,
        "the return must not drift vertically from the post {post}"
    );
    let nemi_pos = position(app.world(), keeper);
    place_player(
        &mut app,
        nemi_pos + Vec3::new(0.0, crate::player::PLAYER_GROUND_OFFSET + 0.2, 1.5),
    );
    step_until(&mut app, 60, |world| {
        world.resource::<Nearby>().0 == Some((keeper, InteractionTarget::Talk))
    });
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        app.world()
            .resource::<DialogueCatalog>()
            .profile(NpcId::Nemi)
            .and_then(|profile| profile.refusal())
    );
    tap_key(&mut app, KeyCode::Escape, "");
    assert!(!app.world().resource::<Dialogue>().is_open());
}

#[test]
fn an_interrupted_return_and_a_restored_one_both_finish() {
    let mut app = settled_village();
    let house = FAMILY_HOUSE;
    let actor = npc(app.world_mut(), house.id);
    let home = position(app.world(), actor).xz();

    chase_to(&mut app, actor, house.rear);
    let start = position(app.world(), actor);
    walk_until_away_from(&mut app, actor, start, 1.0);
    let caught = position(app.world(), actor);
    // Toward the house, so the NPC is driven back out into the open.
    place_player(&mut app, caught + Vec3::new(INTERRUPT_DISTANCE_M, 0.9, 0.0));
    let player = app
        .world()
        .resource::<WorldLayout>()
        .initial_spawn(&crate::content::test_areas());
    walk_until_away_from(&mut app, actor, caught, 0.5);
    assert!(!flee_state(app.world(), actor).can_talk());
    place_player(&mut app, player);
    finish_return(&mut app, actor, home, house.doorway, "interrupted");

    chase_to(&mut app, actor, house.rear);
    let start = position(app.world(), actor);
    walk_until_away_from(&mut app, actor, start, 1.0);
    save_at_checkpoint_bed(&mut app);
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    let saved = position(app.world(), actor);
    app.world_mut()
        .resource_mut::<NextState<crate::GameState>>()
        .set(crate::GameState::Loading);
    // The world is rebuilt over the following frames.
    app.update();
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
            && world
                .query::<(&NpcId, &FleeState)>()
                .iter(world)
                .any(|(id, _)| *id == house.id)
    });
    let actor = npc(app.world_mut(), house.id);
    assert!(!flee_state(app.world(), actor).can_talk());
    let restored = position(app.world(), actor);
    assert!(
        restored.distance(saved) < MAX_STRIDE_M,
        "restored at {restored}, saved at {saved}"
    );
    finish_return(&mut app, actor, home, house.doorway, "restored");
}
