//! The two ways from Clara Abbey into the methane mine, the walk through its
//! workings, and the bunkhouse cot the Clan keeps shut.

use super::{
    clara_abbey::CLARA,
    crossing::assert_bed_refused,
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    camera::Orbit,
    content::{Areas, ContentId, METHANE_MINE_BED, MINE_LIBERATED},
    dialogue::{Dialogue, NoticeId},
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu, walkable_floor_below},
    navigation::AgentSize,
    save::{SaveSlot, checkpoint_origin},
    world::AreaMember,
};
use bevy::ecs::system::RunSystemOnce;

const MINE: ContentId = ContentId::new("methane_mine");

/// One doorway: its mouth out on the shelf and its mouth in the workings.
#[derive(Clone, Copy)]
struct Doorway {
    outside: &'static str,
    inside: &'static str,
}

const ADIT: Doorway = Doorway {
    outside: "methane_mine_adit_entrance",
    inside: "methane_mine_adit_exit",
};
const SHAFT: Doorway = Doorway {
    outside: "methane_mine_shaft_entrance",
    inside: "methane_mine_shaft_exit",
};

/// Interior floor points, one in each room.
const GALLERY: Vec3 = Vec3::new(24.0, -4.0, 51.0);
const PASSAGE: Vec3 = Vec3::new(55.8, -4.0, 40.0);
const EXTRACTION_FLOOR: Vec3 = Vec3::new(52.0, -4.0, 10.0);
const WORK_LEDGE: Vec3 = Vec3::new(72.0, -2.6, 7.0);
const BUNKHOUSE: Vec3 = Vec3::new(54.8, -4.0, -19.5);

/// Stand just inside reach of `portal`, on the side its arrivals come out.
fn stand_at(world: &World, area: AreaId, portal: &str) -> Vec3 {
    let areas = world.resource::<Areas>();
    let (end, anchor) = areas
        .transition_ends_in(area)
        .find(|(end, _)| end.portal.as_str() == portal)
        .expect("the doorway is authored");
    let toward_room = match end.area {
        AreaId::MethaneMine => Vec3::X,
        _ => Vec3::NEG_X,
    };
    Vec3::from_array(anchor) + toward_room * 1.4
}

/// Where taking `portal` out of `area` sets the player down, and facing where.
fn landing(world: &World, area: AreaId, portal: &str) -> (Vec3, f32) {
    let route = world
        .resource::<Areas>()
        .transition_from(area, portal)
        .expect("the doorway is authored");
    (Vec3::from_array(route.landing_world), route.yaw)
}

fn take(app: &mut App, area: AreaId, portal: &'static str) {
    let stand = stand_at(app.world(), area, portal);
    take_pass(app, stand, portal);
}

/// Take `portal` and check the player lands on the floor under its probe.
fn cross(app: &mut App, from: AreaId, portal: &'static str, to: AreaId) {
    let (probe, yaw) = landing(app.world(), from, portal);
    take(app, from, portal);
    wait_for_transfer(app, to);
    let floor = walkable_floor_below(app, probe, portal);
    assert_landed(app, to, floor, yaw);
}

/// Take `portal` with its landing blocked and check the player stays put,
/// is told why, and can still walk away.
fn cross_blocked(app: &mut App, from: AreaId, portal: &'static str, to: AreaId) {
    let (probe, _) = landing(app.world(), from, portal);
    take(app, from, portal);
    let departure = app.world().actor_data::<Transform>().translation;
    block_next_landing(app, to, probe.with_y(probe.y - 2.6));
    wait_for_transfer(app, from);
    let returned = app.world().actor_data::<Transform>().translation;
    assert!(
        returned.distance(departure) < LANDING_TOLERANCE_M,
        "{portal}"
    );
    assert_notice(app, NoticeId::PassageObstructed);
    tap_key(app, KeyCode::KeyE, "e");
    assert!(!app.world().resource::<Dialogue>().is_open());
}

#[test]
fn each_doorway_carries_the_player_both_ways_and_rolls_back_an_obstructed_landing() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    for Doorway { outside, inside } in [ADIT, SHAFT] {
        cross_blocked(&mut app, AreaId::ClaraAbbey, outside, AreaId::MethaneMine);
        cross(&mut app, AreaId::ClaraAbbey, outside, AreaId::MethaneMine);

        // A fall sets the player back down at the doorway they came in by.
        let entered = app.world().actor_data::<Transform>().translation;
        app.world_mut().actor_data_mut::<Transform>().translation.y -= 60.0;
        step_until(&mut app, 200, |world| {
            let position = world.actor_data::<Transform>().translation;
            world.actor_data::<Player>().grounded
                && !world.resource::<crate::world::transfer::Transfer>().busy()
                && position.distance(entered) < LANDING_TOLERANCE_M
        });

        cross_blocked(&mut app, AreaId::MethaneMine, inside, AreaId::ClaraAbbey);
        cross(&mut app, AreaId::MethaneMine, inside, AreaId::ClaraAbbey);
    }
}

fn discovered(app: &App) -> bool {
    app.world()
        .actor_data::<DiscoveredLocations>()
        .0
        .contains(&MINE)
}

/// Sprint to the mouth at `portal` in the resident Area.
fn sprint_to_mouth(app: &mut App, area: AreaId, portal: &str) {
    let stand = stand_at(app.world(), area, portal);
    sprint_route(app, stand + Vec3::Y * 2.0);
}

#[test]
fn the_side_shaft_finds_the_mine_once_and_walks_through_to_the_adit() {
    assert_walk_through(SHAFT, ADIT);
}

#[test]
fn the_adit_finds_the_mine_once_and_walks_through_to_the_side_shaft() {
    assert_walk_through(ADIT, SHAFT);
}

/// Cross the shelf to `way_in`, visit every room, and come out by `way_out`.
fn assert_walk_through(way_in: Doorway, way_out: Doorway) {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    let place = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|place| place.id == MINE)
        .expect("shipped location")
        .clone();
    assert!(place.xp > 0);
    let start_xp = super::inn_cellar::earned_xp(app.world());

    // From the hunting camp's end of the shelf, out across the ice.
    let trailhead = area_point(
        app.world(),
        AreaId::ClaraAbbey,
        Vec3::new(64.0, 10.0, 205.0),
    );
    place_player(&mut app, trailhead);
    assert!(!discovered(&app));
    sprint_to_mouth(&mut app, AreaId::ClaraAbbey, way_in.outside);
    assert!(discovered(&app), "{} finds the mine", way_in.outside);
    let once = start_xp + u64::from(place.xp);
    assert_eq!(super::inn_cellar::earned_xp(app.world()), once);
    assert!(sheet_names(&mut app).contains(&place.name));

    cross(
        &mut app,
        AreaId::ClaraAbbey,
        way_in.outside,
        AreaId::MethaneMine,
    );
    for room in [
        GALLERY,
        PASSAGE,
        EXTRACTION_FLOOR,
        WORK_LEDGE,
        BUNKHOUSE,
        EXTRACTION_FLOOR,
    ] {
        let goal = area_point(app.world(), AreaId::MethaneMine, room + Vec3::Y * 2.0);
        sprint_route(&mut app, goal);
    }
    sprint_to_mouth(&mut app, AreaId::MethaneMine, way_out.inside);
    cross(
        &mut app,
        AreaId::MethaneMine,
        way_out.inside,
        AreaId::ClaraAbbey,
    );
    app.update();
    assert_eq!(super::inn_cellar::earned_xp(app.world()), once);

    // Back at the trailhead the compass points east to the mine.
    place_player(&mut app, trailhead);
    app.world_mut().resource_mut::<Orbit>().yaw = -std::f32::consts::FRAC_PI_2;
    app.update();
    assert!(pins(app.world_mut()).contains(&MINE));
}

#[test]
fn the_side_shaft_opens_out_of_sight_of_the_extraction_floor() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        SHAFT.outside,
        AreaId::MethaneMine,
    );
    let arrival = app.world().actor_data::<Transform>().translation;
    let world = app.world_mut();
    let instance = instance_of(world, AreaId::MethaneMine);
    let spot = |world: &mut World, local: Vec3| {
        let probe = area_point(world, AreaId::MethaneMine, local + Vec3::Y * 2.0);
        ground(world, instance, probe)
    };
    let eye = Vec3::Y * 1.5;
    let gallery = spot(world, GALLERY);
    for target in [EXTRACTION_FLOOR, WORK_LEDGE] {
        let target = spot(world, target);
        for from in [arrival, gallery + eye] {
            let sight = target + eye - from;
            let seen = world
                .run_system_once(move |spatial: SpatialQuery, rock: Query<&AreaMember>| {
                    spatial
                        .cast_ray_predicate(
                            from,
                            Dir3::new(sight).expect("apart"),
                            sight.length(),
                            true,
                            &SpatialQueryFilter::default(),
                            &|entity| rock.contains(entity),
                        )
                        .is_none()
                })
                .expect("the probe runs");
            assert!(!seen, "{from} sees {target}");
        }
        // Hidden, yet one flanking walk away.
        for (from, to) in [(gallery, target), (target, gallery)] {
            route(world, AreaId::MethaneMine, AgentSize::Humanoid, from, to);
        }
    }
}

#[test]
fn the_mine_charts_its_own_sheet_beside_the_abbey() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        ADIT.outside,
        AreaId::MethaneMine,
    );
    let (shown, listed, marked) = read_map(&mut app);
    assert_eq!(shown, AreaId::MethaneMine);
    assert!(listed.contains(&AreaId::MethaneMine));
    // One link for each way out.
    assert_eq!(marked, [AreaId::ClaraAbbey, AreaId::ClaraAbbey]);
}

#[test]
fn the_bunkhouse_cot_opens_once_the_mine_is_liberated_and_keeps_a_checkpoint() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        ADIT.outside,
        AreaId::MethaneMine,
    );
    assert_bed_refused(&mut app, METHANE_MINE_BED, NoticeId::MethaneMineBedOccupied);

    // TODO(#1114): defeat the garrison here once it stands in the mine.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), MINE_LIBERATED)
        .expect("shipped fact");
    let arrival = checkpoint_origin(app.world().resource::<Areas>(), METHANE_MINE_BED)
        .expect("the cot is a checkpoint")
        .arrival;
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::Sleep,
    );
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::SleepAndSave,
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("the cot saves")
            .checkpoint_bed(),
        METHANE_MINE_BED
    );

    reload(&mut app);
    assert_resident(app.world_mut(), AreaId::MethaneMine);
    let position = app.world().actor_data::<Transform>().translation;
    assert!(position.xz().distance(arrival.xz()) < 0.1);
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::Sleep,
    );
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    std::fs::remove_dir_all(directory).expect("remove test saves");
}
