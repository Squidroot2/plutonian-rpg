//! Headless integration checks for Ilo walking his rounds once the road is lit.

use super::{
    super::{playing_game, power_relay, use_dungeon, wait_for_transfer},
    FLATS_FLOOR,
    crossing::defeat,
};
use crate::{
    combat::{Dead, Hit},
    content::NpcId,
    crossing::{
        ILO_NORTH_WAYSTONE_STOP, ILO_POST, ILO_ROUNDS_PAUSE_SECONDS, ILO_SOUTH_WAYSTONE_STOP,
    },
    dialogue::{Dialogue, Screen},
    headless_harness::{
        SleepMenuChoice, load_session, place_player, sleep_through_menu, step_until, tap_key,
    },
    npc_flight::FleeState,
    npc_route::NpcRoute,
    player::{NpcGait, PLAYER_GROUND_OFFSET, Player},
    quest::{QuestAction, QuestJournal, WAYSTONE_REPAIR},
    save::{ILO_CAMP_BED, checkpoint_origin},
    terrain::walkable_height,
    world::Area,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

const WALK_BUDGET: usize = 5_000;
const ARRIVAL_TOLERANCE_M: f32 = 0.25;
const MAX_STRIDE_M: f32 = 0.5;
/// Sawjaw cave mouth begins at `x = -35` (`CAVE_SECTIONS` in `scripts/blender/crossing.py`).
const CAVE_MOUTH_X: f32 = -35.0;

fn find_ilo(world: &mut World) -> Entity {
    world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, &id)| (id == NpcId::Ilo).then_some(entity))
        .expect("Ilo spawns on the Surface")
}

fn ilo_position(world: &World, ilo: Entity) -> Vec3 {
    world
        .get::<Transform>(ilo)
        .expect("Ilo has a transform")
        .translation
}

fn cot_approach() -> Vec3 {
    checkpoint_origin(ILO_CAMP_BED)
        .expect("Ilo's camp cot resolves to a Surface origin")
        .arrival
}

fn complete_waystone_quest(app: &mut App) {
    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    journal.record(QuestAction::AcceptedWaystoneRepair);
    journal.record(QuestAction::LitRoadWaystones);
    journal.record(QuestAction::ReportedWaystoneRepair);
    assert!(journal.is_complete(WAYSTONE_REPAIR));
}

fn hold_seconds(app: &mut App, seconds: f32) {
    let until = app.world().resource::<Time<Fixed>>().elapsed_secs() + seconds;
    step_until(app, WALK_BUDGET, |world| {
        world.resource::<Time<Fixed>>().elapsed_secs() >= until
    });
}

fn wait_for_stop_pause(app: &mut App, ilo: Entity, stop_index: usize, expected: Vec2, label: &str) {
    let mut last = ilo_position(app.world(), ilo);
    let mut saw_walk_gait = false;
    for _ in 0..WALK_BUDGET {
        app.update();
        let world = app.world();
        let at = ilo_position(world, ilo);
        assert!(
            at.distance(last) < MAX_STRIDE_M,
            "{label}: jumped from {last} to {at}"
        );
        assert!(
            at.x < CAVE_MOUTH_X,
            "{label}: Ilo entered or approached the cave at {at}"
        );
        last = at;
        if matches!(world.get::<NpcGait>(ilo), Some(NpcGait::Walk(_))) {
            saw_walk_gait = true;
        }
        let route = world.get::<NpcRoute>(ilo).expect("Ilo has his route");
        if route.current_stop() == stop_index && route.is_paused() {
            assert!(
                at.xz().distance(expected) < ARRIVAL_TOLERANCE_M,
                "{label}: paused at {at}, expected {expected}"
            );
            assert!(saw_walk_gait, "{label}: never showed walking gait");
            return;
        }
    }
    panic!("{label}: Ilo never reached stop {stop_index} ({expected}); last at {last}");
}

fn assert_standing_on_walkable_ground(app: &mut App, ilo: Entity, label: &str) {
    let pos = ilo_position(app.world(), ilo);
    let player = app
        .world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .ok();
    let filter = SpatialQueryFilter::from_excluded_entities(player.into_iter().chain([ilo]));
    let ground_y = {
        let mut system_state: bevy::ecs::system::SystemState<SpatialQuery> =
            bevy::ecs::system::SystemState::new(app.world_mut());
        let spatial = system_state
            .get(app.world())
            .expect("spatial query available");
        walkable_height(&spatial, &filter, pos + Vec3::Y * 1.2, 4.0, 0.0)
    };
    let y = ground_y.unwrap_or_else(|| panic!("{label}: no walkable ground under Ilo at {pos}"));
    assert!(
        (pos.y - y).abs() < 0.25 && (pos.y - FLATS_FLOOR).abs() < 0.5,
        "{label}: Ilo at {pos} is not grounded on floor y={y}"
    );
}

#[test]
fn ilo_walks_a_full_loop_between_camp_and_nearby_waystones_out_of_the_cave() {
    let mut app = playing_game();
    let ilo = find_ilo(app.world_mut());

    // Before the repair quest completes, Ilo stands still at camp with no route.
    assert!(app.world().get::<NpcRoute>(ilo).is_none());
    let start = ilo_position(app.world(), ilo);
    hold_seconds(&mut app, 3.0);
    assert!(
        ilo_position(app.world(), ilo).distance(start) < 0.05,
        "Ilo must not walk before the repair quest completes"
    );
    assert_eq!(app.world().get::<NpcGait>(ilo), Some(&NpcGait::Idle));

    complete_waystone_quest(&mut app);

    // Stop 1: north waystone.
    wait_for_stop_pause(
        &mut app,
        ilo,
        1,
        ILO_NORTH_WAYSTONE_STOP,
        "camp -> north waystone",
    );
    let pause_start = app.world().resource::<Time<Fixed>>().elapsed_secs();
    step_until(&mut app, WALK_BUDGET, |world| {
        let route = world.get::<NpcRoute>(ilo).expect("route");
        route.current_stop() == 2 && !route.is_paused()
    });
    let paused_secs = app.world().resource::<Time<Fixed>>().elapsed_secs() - pause_start;
    assert!(
        (paused_secs - ILO_ROUNDS_PAUSE_SECONDS).abs() < 0.5,
        "expected ~{ILO_ROUNDS_PAUSE_SECONDS}s pause at north waystone, got {paused_secs:.2}s"
    );

    // Stop 2: first-basin waystone south of camp.
    wait_for_stop_pause(
        &mut app,
        ilo,
        2,
        ILO_SOUTH_WAYSTONE_STOP,
        "north waystone -> south waystone",
    );

    // Stop 0: back to camp, pausing there before starting the next loop.
    wait_for_stop_pause(&mut app, ilo, 0, ILO_POST.xz(), "south waystone -> camp");
    let camp_pause_start = app.world().resource::<Time<Fixed>>().elapsed_secs();
    step_until(&mut app, WALK_BUDGET, |world| {
        let route = world.get::<NpcRoute>(ilo).expect("route");
        route.current_stop() == 1 && !route.is_paused()
    });
    let camp_paused = app.world().resource::<Time<Fixed>>().elapsed_secs() - camp_pause_start;
    assert!(
        (camp_paused - ILO_ROUNDS_PAUSE_SECONDS).abs() < 0.5,
        "expected ~{ILO_ROUNDS_PAUSE_SECONDS}s pause at camp, got {camp_paused:.2}s"
    );
}

#[test]
fn ilo_rounds_resume_after_dialogue_hit_and_blocking_player() {
    let mut app = playing_game();
    let ilo = find_ilo(app.world_mut());
    complete_waystone_quest(&mut app);

    // Wait until Ilo has stepped away from camp toward the north waystone.
    step_until(&mut app, WALK_BUDGET, |world| {
        ilo_position(world, ilo).xz().distance(ILO_POST.xz()) > 8.0
    });

    // 1. Interrupt with dialogue: Ilo stops walking, faces the player, and resumes afterward.
    let mid_walk = ilo_position(app.world(), ilo);
    let side_spot = Vec3::new(
        mid_walk.x + 1.5,
        FLATS_FLOOR + PLAYER_GROUND_OFFSET,
        mid_walk.z,
    );
    place_player(&mut app, side_spot);
    tap_key(&mut app, KeyCode::KeyE, "e");
    app.update();
    assert!(
        matches!(
            app.world().resource::<Dialogue>().screen(),
            Some(Screen::Conversation { speaker, .. }) if *speaker == ilo
        ),
        "interacting with walking Ilo must open conversation"
    );
    let paused_at = ilo_position(app.world(), ilo);
    for _ in 0..40 {
        app.update();
    }
    let during = *app.world().get::<Transform>(ilo).expect("Ilo transform");
    assert!(
        during.translation.distance(paused_at) < 0.05,
        "Ilo must pause during dialogue: {paused_at} -> {}",
        during.translation
    );
    assert_eq!(app.world().get::<NpcGait>(ilo), Some(&NpcGait::Idle));
    let facing = (during.rotation * Vec3::Z).xz().normalize_or_zero();
    let to_player = (side_spot.xz() - during.translation.xz()).normalize_or_zero();
    assert!(
        facing.dot(to_player) > 0.9,
        "Ilo must face the player during dialogue: facing={facing}, to_player={to_player}"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();
    assert!(!app.world().resource::<Dialogue>().is_open());

    // 2. Stand directly in Ilo's path toward the north waystone and confirm he passes around.
    let after_talk = ilo_position(app.world(), ilo);
    let to_north = (ILO_NORTH_WAYSTONE_STOP - after_talk.xz()).normalize_or_zero();
    let blocker_xz = after_talk.xz() + to_north * 2.0;
    place_player(
        &mut app,
        Vec3::new(
            blocker_xz.x,
            FLATS_FLOOR + PLAYER_GROUND_OFFSET,
            blocker_xz.y,
        ),
    );
    wait_for_stop_pause(
        &mut app,
        ilo,
        1,
        ILO_NORTH_WAYSTONE_STOP,
        "pass blocking player to north waystone",
    );

    // Wait for Ilo to leave the north waystone toward the south waystone.
    step_until(&mut app, WALK_BUDGET, |world| {
        let route = world.get::<NpcRoute>(ilo).expect("route");
        route.current_stop() == 2
            && !route.is_paused()
            && ilo_position(world, ilo)
                .xz()
                .distance(ILO_NORTH_WAYSTONE_STOP)
                > 6.0
    });

    // 3. Hit Ilo mid-route: he flees, calms down once safe, and resumes walking to the south stop.
    let hit_spot = ilo_position(app.world(), ilo);
    let player = app
        .world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .expect("player");
    place_player(
        &mut app,
        Vec3::new(
            hit_spot.x - 1.2,
            FLATS_FLOOR + PLAYER_GROUND_OFFSET,
            hit_spot.z,
        ),
    );
    app.world_mut().write_message(Hit {
        source: player,
        target: ilo,
        damage: 5,
        contact: None,
    });
    step_until(&mut app, 60, |world| {
        !world.get::<FleeState>(ilo).expect("flee").can_talk()
    });
    // Step the player well back to camp so Ilo reaches safe distance and calms down.
    place_player(&mut app, cot_approach());
    step_until(&mut app, WALK_BUDGET, |world| {
        world.get::<FleeState>(ilo).expect("flee").can_talk()
    });
    wait_for_stop_pause(
        &mut app,
        ilo,
        2,
        ILO_SOUTH_WAYSTONE_STOP,
        "resume rounds after fleeing",
    );
}

#[test]
fn ilo_does_not_walk_after_death_and_mid_route_save_or_reentry_resumes_on_walkable_ground() {
    let mut app = playing_game();
    let ilo = find_ilo(app.world_mut());
    complete_waystone_quest(&mut app);

    // Let Ilo walk well away from camp before saving.
    step_until(&mut app, WALK_BUDGET, |world| {
        ilo_position(world, ilo).xz().distance(ILO_POST.xz()) > 12.0
    });

    // Save mid-route at the travelers' cot and reload.
    sleep_through_menu(
        &mut app,
        cot_approach(),
        "mid-route cot save",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    let ilo = find_ilo(app.world_mut());
    assert_standing_on_walkable_ground(&mut app, ilo, "after mid-route reload");
    wait_for_stop_pause(
        &mut app,
        ilo,
        1,
        ILO_NORTH_WAYSTONE_STOP,
        "continue rounds after mid-route reload",
    );

    // Leave the Surface while Ilo is away from camp and return.
    power_relay(app.world_mut());
    use_dungeon(&mut app, crate::dungeon::DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    use_dungeon(&mut app, crate::dungeon::DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    let ilo = find_ilo(app.world_mut());
    assert_standing_on_walkable_ground(&mut app, ilo, "after Surface re-entry");
    step_until(&mut app, WALK_BUDGET, |world| {
        ilo_position(world, ilo).xz().distance(ILO_POST.xz()) > 8.0
    });

    // Killing Ilo stops his rounds immediately and permanently.
    defeat(&mut app, ilo);
    app.update();
    assert!(app.world().get::<Dead>(ilo).is_some());
    assert!(app.world().get::<NpcRoute>(ilo).is_none());
    let corpse_pos = ilo_position(app.world(), ilo);
    hold_seconds(&mut app, 3.0);
    assert_eq!(
        ilo_position(app.world(), ilo),
        corpse_pos,
        "dead Ilo must not walk"
    );

    sleep_through_menu(
        &mut app,
        cot_approach(),
        "cot save after killing Ilo",
        SleepMenuChoice::SleepAndSave,
    );
    load_session(&mut app);
    let ilo = find_ilo(app.world_mut());
    assert!(app.world().get::<Dead>(ilo).is_some());
    assert!(app.world().get::<NpcRoute>(ilo).is_none());
    hold_seconds(&mut app, 2.0);
    assert_eq!(
        ilo_position(app.world(), ilo),
        corpse_pos,
        "dead Ilo must stay motionless after reload"
    );
}
