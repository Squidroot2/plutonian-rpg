//! The two ways from Clara Abbey into the methane mine, the walk through its
//! workings, and the bunkhouse cot the Clan keeps shut.

use super::{
    clara_abbey::{CLARA, camp_member, obstructions},
    crossing::assert_bed_refused,
    doorway::{Doorway, cross, landing, sprint_to_mouth},
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    camera::Orbit,
    clan::METHANE_MINE_GROUP,
    combat::{Dead, Health},
    content::{Areas, ContentId, METHANE_MINE_BED, MINE_LIBERATED, NpcId},
    dialogue::NoticeId,
    enemy::{EncounterClass, Enemy},
    equipment::{Equipment, EquipmentSlot},
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu},
    hostility::{DefenseGroup, Hostility},
    interaction::CorpseLoot,
    inventory::{ItemKind, Pickup},
    navigation::AgentSize,
    player::PLAYER_GROUND_OFFSET,
    save::{RESPAWN_DAYS, RespawnClock, SaveSlot, checkpoint_origin},
    world::AreaMember,
};
use bevy::ecs::system::RunSystemOnce;

const MINE: ContentId = ContentId::new("methane_mine");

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

#[test]
fn each_doorway_carries_the_player_both_ways_and_rolls_back_an_obstructed_landing() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    for doorway in [ADIT, SHAFT] {
        doorway.assert_crossings_and_rollback(&mut app, AreaId::ClaraAbbey, AreaId::MethaneMine);
    }
}

fn discovered(app: &App) -> bool {
    app.world()
        .actor_data::<DiscoveredLocations>()
        .0
        .contains(&MINE)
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
    // Clear the garrison so this geometry walk-through is not blocked or killed in transit.
    let garrison: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<Enemy>>()
        .iter(app.world())
        .collect();
    for entity in garrison {
        app.world_mut().despawn(entity);
    }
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

fn find_npc(world: &mut World, id: NpcId) -> Entity {
    let found: Vec<Entity> = world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .filter_map(|(entity, other)| (*other == id).then_some(entity))
        .collect();
    assert_eq!(found.len(), 1, "exactly one {id}");
    found[0]
}

fn assert_mine_placements_clear(app: &mut App, garrison: &[&str], miners: &[NpcId]) {
    let mining_gear = ItemKind::parse("mining_gear").expect("mining_gear");
    let pickaxe = ItemKind::parse("pickaxe").expect("pickaxe");

    // Zero wildlife: every Enemy in the mine belongs to the Clan garrison.
    let enemy_groups: Vec<Option<DefenseGroup>> = app
        .world_mut()
        .query_filtered::<Option<&DefenseGroup>, With<Enemy>>()
        .iter(app.world())
        .map(|group| group.copied())
        .collect();
    assert_eq!(enemy_groups.len(), garrison.len());
    assert!(
        enemy_groups
            .iter()
            .all(|group| *group == Some(METHANE_MINE_GROUP))
    );

    let world = app.world_mut();
    let instance = instance_of(world, AreaId::MethaneMine);
    let (shaft_probe, _) = landing(world, AreaId::ClaraAbbey, SHAFT.outside);
    let shaft_arrival = ground(world, instance, shaft_probe);
    let (adit_probe, _) = landing(world, AreaId::ClaraAbbey, ADIT.outside);
    let adit_arrival = ground(world, instance, adit_probe);
    for &id in miners {
        let entity = find_npc(app.world_mut(), id);
        let collider = app.world().get::<Collider>(entity).expect("miner collider");
        let radius = super::crossing::capsule_radius_m(collider);
        assert!(
            (radius - AgentSize::Humanoid.radius_m()).abs() < f32::EPSILON,
            "{id}: {radius} m"
        );
        let equipment = app.world().get::<Equipment>(entity).expect("miner gear");
        assert_eq!(equipment.get(EquipmentSlot::Body), Some(mining_gear));
        assert_eq!(equipment.get(EquipmentSlot::MainHand), Some(pickaxe));
        let pose = *app.world().get::<Transform>(entity).expect("miner pose");
        let feet = ground(app.world_mut(), instance, pose.translation + Vec3::Y);
        assert!(
            feet.distance(pose.translation) < LANDING_TOLERANCE_M,
            "{id} stands at {} over floor {feet}",
            pose.translation
        );
        route(
            app.world_mut(),
            AreaId::MethaneMine,
            AgentSize::Humanoid,
            shaft_arrival,
            feet,
        );
        let blocked = obstructions(app.world_mut(), entity, feet);
        assert!(blocked.is_empty(), "{id} is inside {blocked:?}");
    }

    for &id in garrison {
        let entity = camp_member(app.world_mut(), id);
        assert_eq!(
            app.world().get::<DefenseGroup>(entity),
            Some(&METHANE_MINE_GROUP),
            "{id}"
        );
        assert_eq!(
            app.world().get::<EncounterClass>(entity),
            Some(&EncounterClass::Consequential),
            "{id}"
        );
        let pose = *app.world().get::<Transform>(entity).expect("fighter pose");
        let feet_pose = pose.translation - Vec3::Y * PLAYER_GROUND_OFFSET;
        let feet = ground(app.world_mut(), instance, feet_pose + Vec3::Y);
        assert!(
            feet.distance(feet_pose) < LANDING_TOLERANCE_M,
            "{id} stands at {feet_pose} over floor {feet}"
        );
        route(
            app.world_mut(),
            AreaId::MethaneMine,
            AgentSize::Humanoid,
            adit_arrival,
            feet,
        );
        let blocked = obstructions(app.world_mut(), entity, feet_pose);
        assert!(blocked.is_empty(), "{id} is inside {blocked:?}");
    }
}

fn assert_overseer_corpse(app: &mut App, expected_loot: &[Pickup], expected_scrip: u64) {
    let overseer = camp_member(app.world_mut(), "mine_overseer");
    assert!(app.world().get::<Dead>(overseer).is_some());
    let loot = app
        .world()
        .get::<CorpseLoot>(overseer)
        .expect("overseer corpse loot");
    assert_eq!(loot.stacks, expected_loot);
    assert_eq!(loot.scrip, expected_scrip);
}

#[test]
fn garrison_and_miners_spawn_quietly_and_persist_through_transfer_sleep_and_reload() {
    let garrison = [
        "mine_watch_hunter_north",
        "mine_watch_hunter_south",
        "mine_overseer",
        "mine_cavern_caster",
        "mine_cavern_hunter_north",
        "mine_cavern_hunter_south",
    ];
    let miners = [
        NpcId::new("doren"),
        NpcId::new("tessa"),
        NpcId::new("kerr"),
        NpcId::new("senna"),
    ];

    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        SHAFT.outside,
        AreaId::MethaneMine,
    );
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(METHANE_MINE_GROUP),
        "entering through the side shaft must not alert the garrison"
    );
    assert_mine_placements_clear(&mut app, &garrison, &miners);

    // Stage a defeated Overseer with partial remaining corpse loot, a raised
    // alarm, and one dead miner.
    let remaining_loot = vec![Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    }];
    let remaining_scrip = 12;
    let overseer = camp_member(app.world_mut(), "mine_overseer");
    app.world_mut()
        .get_mut::<Health>(overseer)
        .expect("overseer health")
        .set_current(0.0);
    app.world_mut().entity_mut(overseer).insert((
        Dead,
        CorpseLoot {
            stacks: remaining_loot.clone(),
            scrip: remaining_scrip,
            area: AreaId::MethaneMine,
        },
    ));
    let fallen_miner = find_npc(app.world_mut(), miners[1]);
    app.world_mut()
        .get_mut::<Health>(fallen_miner)
        .expect("miner health")
        .set_current(0.0);
    app.world_mut().entity_mut(fallen_miner).insert(Dead);
    app.world_mut()
        .resource_mut::<Hostility>()
        .raise(METHANE_MINE_GROUP);

    // Leave through the side shaft and return: LiveAreaRecords preserves all of it.
    cross(
        &mut app,
        AreaId::MethaneMine,
        SHAFT.inside,
        AreaId::ClaraAbbey,
    );
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        SHAFT.outside,
        AreaId::MethaneMine,
    );
    assert_overseer_corpse(&mut app, &remaining_loot, remaining_scrip);
    let miner = find_npc(app.world_mut(), miners[1]);
    assert!(app.world().get::<Dead>(miner).is_some());
    assert!(
        app.world()
            .resource::<Hostility>()
            .is_hostile(METHANE_MINE_GROUP)
    );

    // Sleep past renewal and save at the bunkhouse cot.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), MINE_LIBERATED)
        .expect("shipped fact");
    let arrival = checkpoint_origin(app.world().resource::<Areas>(), METHANE_MINE_BED)
        .expect("the cot is a checkpoint")
        .arrival;
    let start_day = app.world().resource::<RespawnClock>().day();
    while app.world().resource::<RespawnClock>().day() < start_day + RESPAWN_DAYS {
        sleep_through_menu(
            &mut app,
            arrival,
            METHANE_MINE_BED.as_str(),
            SleepMenuChoice::Sleep,
        );
    }
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::SleepAndSave,
    );
    assert_overseer_corpse(&mut app, &remaining_loot, remaining_scrip);

    // Reload from the checkpoint: deaths, partial loot, dead miner, and hostility persist.
    reload(&mut app);
    assert_resident(app.world_mut(), AreaId::MethaneMine);
    assert_overseer_corpse(&mut app, &remaining_loot, remaining_scrip);
    let miner = find_npc(app.world_mut(), miners[1]);
    assert!(app.world().get::<Dead>(miner).is_some());
    assert!(
        app.world()
            .resource::<Hostility>()
            .is_hostile(METHANE_MINE_GROUP)
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("saved checkpoint")
            .checkpoint_bed(),
        METHANE_MINE_BED
    );

    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    std::fs::remove_dir_all(directory).expect("remove test saves");
}
