//! The way from the Trapper's camp into the Tholin Burrow, the walk through its
//! passages, and the Centiworms and outcrops that return to it together.

use super::{
    doorway::{Doorway, cross, sprint_to_mouth, stand_at},
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    trapper_ridge::RIDGE,
    *,
};
use crate::{
    camera::Orbit,
    content::{Areas, ContentId, EnemyArchetype, test_placements},
    enemy::{Enemy, MeleePhase, MeleePursuit},
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, gather_pickup, place_player, take_corpse_item},
    navigation::AgentSize,
    player::PLAYER_GROUND_OFFSET,
    save::{RESPAWN_DAYS, RespawnClock},
    trapper_ridge::CAMP_LOCAL,
    world::AreaMember,
};
use bevy::ecs::system::RunSystemOnce;
use strum::VariantArray;

const BURROW: AreaId = AreaId::new("tholin_burrow");
const BURROW_PLACE: ContentId = ContentId::new("tholin_burrow");
const MOUTH: Doorway = Doorway {
    outside: "tholin_burrow_entrance",
    inside: "tholin_burrow_exit",
};
/// How far in front of a Centiworm a player stands to rouse it.
const AHEAD_M: f32 = 2.4;
const OUTCROP_ITEMS: [ItemKind; 2] = [ItemKind::TholinResin, ItemKind::FrostCrystal];

/// Shipped encounters in the burrow, with their world homes.
fn colony(world: &World) -> Vec<(ContentId, Vec3)> {
    let areas = world.resource::<Areas>();
    test_placements()
        .encounters()
        .filter(|placed| placed.area == BURROW)
        .map(|placed| {
            assert_eq!(placed.enemy, EnemyArchetype::Centiworm.id());
            let home = placed.position_world(areas).expect("shipped encounter");
            (placed.id, Vec3::from_array(home))
        })
        .collect()
}

/// Shipped pickups in the burrow, with their world probes.
fn outcrops(world: &World) -> Vec<(ContentId, ItemKind, Vec3)> {
    test_placements()
        .pickups()
        .filter(|placed| placed.area == BURROW)
        .map(|placed| {
            let probe = area_point(world, BURROW, Vec3::from_array(placed.position_local));
            (placed.id, placed.stack.item, probe)
        })
        .collect()
}

fn worm(app: &mut App, id: ContentId) -> Entity {
    encounter(app.world_mut(), EncounterId::Added(id))
}

fn phase(app: &App, worm: Entity) -> MeleePhase {
    app.world()
        .get::<MeleePursuit>(worm)
        .expect("a live Centiworm pursues")
        .phase
}

/// Whether no rock stands between `eye` and the body of `target`. Enemies are
/// Area members too, so they are left out or each would hide itself.
fn in_view(world: &mut World, eye: Vec3, target: Entity) -> bool {
    let sight = world.get::<Transform>(target).expect("pose").translation - eye;
    world
        .run_system_once(
            move |spatial: SpatialQuery, rock: Query<(), (With<AreaMember>, Without<Enemy>)>| {
                spatial
                    .cast_ray_predicate(
                        eye,
                        Dir3::new(sight).expect("apart"),
                        sight.length(),
                        true,
                        &SpatialQueryFilter::default(),
                        &|entity| rock.contains(entity),
                    )
                    .is_none()
            },
        )
        .expect("the probe runs")
}

fn found(app: &App) -> bool {
    let known = &app.world().actor_data::<DiscoveredLocations>().0;
    known.contains(&BURROW_PLACE)
}

fn enter(app: &mut App) {
    cross(app, AreaId::TrapperRidge, MOUTH.outside, BURROW);
}

fn leave(app: &mut App) {
    cross(app, BURROW, MOUTH.inside, AreaId::TrapperRidge);
}

#[test]
fn the_burrow_mouth_carries_the_player_both_ways_and_rolls_back_an_obstructed_landing() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    MOUTH.assert_crossings_and_rollback(&mut app, AreaId::TrapperRidge, BURROW);
}

#[test]
fn the_camp_spur_finds_the_burrow_once_and_charts_its_sheet_on_entry() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    let place = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|place| place.id == BURROW_PLACE)
        .expect("shipped location")
        .clone();
    assert!(place.xp > 0);
    let camp = area_point(
        app.world(),
        AreaId::TrapperRidge,
        CAMP_LOCAL + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05),
    );
    place_player(&mut app, camp);
    let start_xp = super::inn_cellar::earned_xp(app.world());
    assert!(!found(&app));
    sprint_to_mouth(&mut app, AreaId::TrapperRidge, MOUTH.outside);
    assert!(found(&app));
    let once = start_xp + u64::from(place.xp);
    assert_eq!(super::inn_cellar::earned_xp(app.world()), once);
    assert!(sheet_names(&mut app).contains(&place.name));
    assert!(!read_map(&mut app).1.contains(&BURROW));

    enter(&mut app);
    let (shown, listed, marked) = read_map(&mut app);
    assert_eq!(shown, BURROW);
    assert!(listed.contains(&BURROW));
    assert_eq!(marked, [AreaId::TrapperRidge]);

    leave(&mut app);
    assert!(read_map(&mut app).2.contains(&BURROW));
    assert_eq!(super::inn_cellar::earned_xp(app.world()), once);

    // Back at the camp the compass points up the spur.
    place_player(&mut app, camp);
    let toward = stand_at(app.world(), AreaId::TrapperRidge, MOUTH.outside) - camp;
    app.world_mut().resource_mut::<Orbit>().yaw = (-toward.x).atan2(-toward.z);
    app.update();
    assert!(pins(app.world_mut()).contains(&BURROW_PLACE));
}

#[test]
fn the_colony_waits_out_of_sight_and_both_body_sizes_reach_every_outcrop() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    enter(&mut app);
    let arrival = app.world().actor_data::<Transform>().translation;
    let colony = colony(app.world());
    let outcrops = outcrops(app.world());
    for item in OUTCROP_ITEMS {
        assert!(
            outcrops.iter().any(|(_, kind, _)| *kind == item),
            "{item:?}"
        );
    }

    let worms: Vec<_> = colony
        .iter()
        .map(|(id, _)| (*id, worm(&mut app, *id)))
        .collect();
    let world = app.world_mut();
    for (id, entity) in &worms {
        let pose = *world.get::<Transform>(*entity).expect("pose");
        let ahead = pose.translation + pose.rotation * Vec3::Z * AHEAD_M;
        assert!(in_view(world, ahead, *entity), "{id} faces rock");
        assert!(
            !in_view(world, arrival, *entity),
            "{id} is in view of the landing"
        );
    }

    let instance = instance_of(world, BURROW);
    let landing = ground(world, instance, arrival);
    // The outcrops are solid, and `route` allows for stopping an arm's length short.
    let goals: Vec<_> = colony
        .iter()
        .map(|(id, home)| (*id, *home + Vec3::Y))
        .chain(outcrops.iter().map(|(id, _, probe)| (*id, *probe)))
        .map(|(id, probe)| (id, ground(world, instance, probe)))
        .collect();
    for size in AgentSize::VARIANTS {
        for (_, goal) in &goals {
            for (from, to) in [(landing, *goal), (*goal, landing)] {
                route(world, BURROW, *size, from, to);
            }
        }
    }
}

#[test]
fn centiworms_ambush_drop_chitin_and_return_with_the_outcrops_after_quiet_days() {
    let mut app = playing_game();
    RIDGE.enter(&mut app);
    enter(&mut app);
    let colony = colony(app.world());
    let outcrops = outcrops(app.world());
    let standing = |app: &mut App| {
        outcrops
            .iter()
            .filter(|(id, ..)| placed_count(app, *id) == 1)
            .count()
    };
    assert_eq!(standing(&mut app), outcrops.len());

    // Each one stirs for a player who comes within its reach, and not before.
    let chitin = |app: &App| {
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CentiwormChitin)
    };
    for (id, home) in &colony {
        let target = worm(&mut app, *id);
        assert_eq!(phase(&app, target), MeleePhase::Waiting, "{id}");
        let facing = *app.world().get::<Transform>(target).expect("pose");
        let ahead = facing.rotation * Vec3::Z * AHEAD_M;
        place_player(
            &mut app,
            *home + ahead + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.2),
        );
        step_until(&mut app, 200, |world| {
            let pursuit = world.get::<MeleePursuit>(target).expect("alive");
            matches!(pursuit.phase, MeleePhase::Windup(_))
        });
        let before = chitin(&app);
        strike_down(&mut app, target);
        tap_key(&mut app, KeyCode::KeyE, "e");
        take_corpse_item(&mut app, target, ItemKind::CentiwormChitin);
        assert!(chitin(&app) > before, "{id}");
        tap_key(&mut app, KeyCode::Escape, "");
    }
    for (id, item, _) in &outcrops {
        let before = app.world().actor_data::<Inventory>().count(*item);
        gather_pickup(&mut app, *id, 1.2);
        assert!(app.world().actor_data::<Inventory>().count(*item) > before);
    }
    let clock = app.world().resource::<RespawnClock>();
    let cleared_day = clock.day();
    assert_eq!(clock.last_kill(BURROW), Some(cleared_day));
    assert_eq!(clock.last_kill(AreaId::TrapperRidge), None);

    leave(&mut app);
    let living = |app: &mut App| {
        colony
            .iter()
            .filter(|(id, _)| {
                let world = app.world_mut();
                world
                    .query_filtered::<&EncounterId, Without<Dead>>()
                    .iter(world)
                    .any(|encounter| *encounter == EncounterId::Added(*id))
            })
            .count()
    };
    // The first night is loaded back from its checkpoint, and the rest are lived through.
    RIDGE.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    reload(&mut app);
    let clock = app.world().resource::<RespawnClock>();
    assert!(clock.day() < cleared_day + RESPAWN_DAYS);
    assert_eq!(clock.last_kill(BURROW), Some(cleared_day));
    assert!(found(&app));
    assert!(read_map(&mut app).1.contains(&BURROW));
    while app.world().resource::<RespawnClock>().day() < cleared_day + RESPAWN_DAYS {
        enter(&mut app);
        assert_eq!((living(&mut app), standing(&mut app)), (0, 0));
        leave(&mut app);
        RIDGE.sleep(&mut app, SleepMenuChoice::Sleep);
    }
    enter(&mut app);
    assert_eq!(
        (living(&mut app), standing(&mut app)),
        (colony.len(), outcrops.len())
    );
}
