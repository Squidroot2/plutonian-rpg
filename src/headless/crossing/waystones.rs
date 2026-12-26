use super::super::{
    playing_game,
    transfer::{power_relay, use_dungeon, wait_for_transfer},
};
use super::FLATS_FLOOR;
use crate::{
    content::ContentId,
    crossing::{REPAIRABLE_WAYSTONES, RepairableWaystone, WaystoneRepairs, WaystoneState},
    dialogue::Dialogue,
    dungeon::DungeonTarget,
    headless_harness::{
        gather_pickup, load_session, place_player, save_at_checkpoint_bed, tap_key,
    },
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind},
    player::{PLAYER_GROUND_OFFSET, PlayerWorldExt},
    quest::{QuestAction, QuestJournal},
    route_probe::check_route,
    world::Area,
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};

const WORKING_GLASS: &str = "Crossing waystone glass";

/// Glass node entity, position, surface material and light range by node name.
type Glass = (Entity, Vec3, Handle<StandardMaterial>, Option<f32>);

fn glass(world: &mut World, wanted: impl Fn(&str) -> bool) -> Vec<Glass> {
    world
        .query::<(&ChildOf, &MeshMaterial3d<StandardMaterial>)>()
        .iter(world)
        .filter_map(|(parent, material)| {
            let node = world.entity(parent.parent());
            wanted(node.get::<Name>()?.as_str()).then(|| {
                (
                    node.id(),
                    node.get::<GlobalTransform>()
                        .expect("spawned glass")
                        .translation(),
                    material.0.clone(),
                    node.get::<PointLight>().map(|light| light.range),
                )
            })
        })
        .collect()
}

fn dead_glass(world: &mut World, id: ContentId) -> Glass {
    let [found] = glass(world, |name| {
        name.ends_with(id.as_str()) && name.contains("glass")
    })
    .try_into()
    .expect("one glass per waystone");
    assert_eq!(
        world.get::<RepairableWaystone>(found.0),
        Some(&RepairableWaystone(id))
    );
    found
}

/// Whether the waystone looks and shines exactly like the working ones.
fn matches_working(world: &mut World, id: ContentId) -> bool {
    let working = glass(world, |name| name.split('.').next() == Some(WORKING_GLASS));
    let (_, _, material, light) = dead_glass(world, id);
    assert!(light.is_some() || material != working[0].2);
    working
        .iter()
        .all(|(_, _, glass, range)| *glass == material && *range == light)
}

fn cell_visible(world: &mut World, id: ContentId) -> bool {
    world
        .query::<(&Name, &Visibility)>()
        .iter(world)
        .find(|(name, _)| name.as_str() == format!("Spent cell {id}"))
        .is_some_and(|(_, visibility)| *visibility != Visibility::Hidden)
}

/// Stand on the road side of a waystone and report the step it offers.
pub(super) fn approach(app: &mut App, id: ContentId) -> Option<WaystoneState> {
    const REACH_M: f32 = 1.4;
    let (entity, at, ..) = dead_glass(app.world_mut(), id);
    let ground = Vec3::new(at.x, FLATS_FLOOR + PLAYER_GROUND_OFFSET, at.z);
    place_player(app, ground + Vec3::Z * REACH_M);
    match app.world().resource::<Nearby>().0 {
        Some((target, InteractionTarget::Waystone(state))) if target == entity => Some(state),
        None => None,
        other => panic!("{id} is shadowed by {other:?}"),
    }
}

pub(super) fn state(app: &App, id: ContentId) -> WaystoneState {
    app.world().resource::<WaystoneRepairs>().state(id)
}

fn carried(app: &App, item: ItemKind) -> u32 {
    app.world().actor_data::<Inventory>().count(item)
}

pub(super) fn interact(app: &mut App) {
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
}

#[test]
fn dead_waystones_are_repaired_in_two_steps_and_stay_lit() {
    let mut app = playing_game();
    let [first, rest @ ..] = REPAIRABLE_WAYSTONES;
    app.world_mut()
        .run_system_once(check_inn_track)
        .expect("the Surface collision is ready for road probes");
    for id in REPAIRABLE_WAYSTONES {
        assert!(!matches_working(app.world_mut(), id), "{id} starts dead");
        assert!(cell_visible(app.world_mut(), id));
    }

    // Pull the cell, then find out what the empty housing needs.
    let scrap = carried(&app, ItemKind::Scrap);
    assert_eq!(carried(&app, ItemKind::Battery), 0);
    assert_eq!(approach(&mut app, first), Some(WaystoneState::Spent));
    interact(&mut app);
    assert_eq!(state(&app, first), WaystoneState::Empty);
    assert_eq!(carried(&app, ItemKind::Scrap), scrap + 1);
    assert!(!app.world().resource::<Dialogue>().is_open());
    interact(&mut app);
    assert_eq!(state(&app, first), WaystoneState::Empty);
    assert!(app.world().resource::<Dialogue>().is_open());
    app.world_mut().resource_mut::<Dialogue>().clear();

    save_at_checkpoint_bed(&mut app);
    load_session(&mut app);
    assert!(!cell_visible(app.world_mut(), first));
    assert!(!matches_working(app.world_mut(), first));
    assert_eq!(approach(&mut app, first), Some(WaystoneState::Empty));
    assert_eq!(carried(&app, ItemKind::Scrap), scrap + 1);

    // Batteries already in the world light it for good.
    // The rim pickups sit about a metre apart, so stand close to this one.
    gather_pickup(&mut app, ContentId::new("worm_nest_batteries"), 0.2);
    let batteries = carried(&app, ItemKind::Battery);
    assert_eq!(approach(&mut app, first), Some(WaystoneState::Empty));
    interact(&mut app);
    assert_eq!(carried(&app, ItemKind::Battery), batteries - 1);
    assert_lit(&mut app, first);

    // Leaving the Surface rebuilds the road from the same progress.
    power_relay(app.world_mut());
    use_dungeon(&mut app, DungeonTarget::Hatch);
    wait_for_transfer(&mut app, Area::OldRelay);
    use_dungeon(&mut app, DungeonTarget::Exit);
    wait_for_transfer(&mut app, Area::Surface);
    assert_lit(&mut app, first);

    let missing = u32::try_from(rest.len()).expect("a short road") - (batteries - 1);
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::Battery,
        missing,
        crate::content::test_items()
    ));
    for id in rest {
        assert!(!road_recorded(&app));
        assert_eq!(approach(&mut app, id), Some(WaystoneState::Spent));
        interact(&mut app);
        interact(&mut app);
        assert_lit(&mut app, id);
    }
    assert!(road_recorded(&app));

    save_at_checkpoint_bed(&mut app);
    load_session(&mut app);
    assert!(road_recorded(&app));
    for id in REPAIRABLE_WAYSTONES {
        assert_lit(&mut app, id);
    }
}

fn road_recorded(app: &App) -> bool {
    app.world()
        .resource::<QuestJournal>()
        .has_occurred(QuestAction::LitRoadWaystones)
}

fn assert_lit(app: &mut App, id: ContentId) {
    assert_eq!(state(app, id), WaystoneState::Lit);
    assert!(matches_working(app.world_mut(), id), "{id} matches");
    assert!(!cell_visible(app.world_mut(), id));
    assert_eq!(approach(app, id), None, "{id} offers nothing once lit");
}

/// The new pillars stand beside the wagon track, never on it.
fn check_inn_track(
    spatial: SpatialQuery,
    player: Single<(Entity, &Collider), With<crate::player::Player>>,
) {
    const TRACK: [(f32, f32); 21] = [
        (-104.0, 103.0),
        (-103.0, 114.0),
        (-104.0, 126.0),
        (-104.0, 150.0),
        (-94.0, 171.0),
        (-70.0, 189.0),
        (-48.0, 210.0),
        (-39.0, 233.0),
        (-50.0, 253.0),
        (-74.0, 271.0),
        (-95.0, 291.0),
        (-104.0, 315.0),
        (-102.0, 339.0),
        (-87.0, 359.0),
        (-63.0, 375.0),
        (-51.0, 395.0),
        (-57.0, 415.0),
        (-77.0, 433.0),
        (-98.0, 453.0),
        (-109.0, 474.0),
        (-109.0, 495.0),
    ];
    let (player, capsule) = *player;
    check_route(
        &spatial,
        &SpatialQueryFilter::from_excluded_entities([player]),
        capsule,
        &TRACK,
        FLATS_FLOOR,
        crate::terrain::MAX_GROUND_STEP,
    );
}
