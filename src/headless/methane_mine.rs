//! The two ways from Clara Abbey into the methane mine, the walk through its
//! workings, and the bunkhouse cot the Clan keeps shut.

use super::{
    clara_abbey::{CLARA, camp_member, obstructions},
    crossing::assert_bed_refused,
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    allied::{AlliedAction, AlliedFighter},
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    clan::METHANE_MINE_GROUP,
    combat::{Dead, Health, Hit},
    content::{
        Areas, BackgroundId, ContentId, METHANE_MINE_BED, MINE_LIBERATED, MINE_REVOLT_STARTED,
        NpcId,
    },
    dialogue::{Choice, Dialogue, DialogueCatalog, DialogueClick, NoticeId, Page, Screen},
    enemy::{EncounterClass, Enemy},
    equipment::{Equipment, EquipmentSlot},
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu, walkable_floor_below},
    hostility::{DefenseGroup, Hostility},
    interaction::CorpseLoot,
    inventory::{ItemKind, Pickup},
    methane_mine::{DOREN, KERR, MINERS, SENNA, TESSA},
    navigation::AgentSize,
    player::PLAYER_GROUND_OFFSET,
    save::{RESPAWN_DAYS, RespawnClock, SaveSlot, checkpoint_origin},
    weapon::WeaponStance,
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

    defeat_garrison(&mut app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_LIBERATED)
    );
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

const GARRISON_IDS: [&str; 6] = [
    "mine_watch_hunter_north",
    "mine_watch_hunter_south",
    "mine_overseer",
    "mine_cavern_caster",
    "mine_cavern_hunter_north",
    "mine_cavern_hunter_south",
];

fn kill_actor(app: &mut App, target: Entity) {
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target,
        damage: 10_000,
        contact: None,
    });
    step_until(app, 20, |world| world.get::<Dead>(target).is_some());
}

fn defeat_garrison(app: &mut App) {
    for id in GARRISON_IDS {
        let entity = camp_member(app.world_mut(), id);
        if app.world().get::<Dead>(entity).is_none() {
            kill_actor(app, entity);
        }
    }
    step_until(app, 20, |world| {
        world.resource::<QuestJournal>().has_fact(MINE_LIBERATED)
    });
}

fn open_miner_dialogue(app: &mut App, id: NpcId) {
    let entity = find_npc(app.world_mut(), id);
    let pose = *app.world().get::<Transform>(entity).expect("miner pose");
    let approach = pose.translation + Vec3::new(-1.0, PLAYER_GROUND_OFFSET, 0.0);
    place_player(app, approach);
    let toward = pose.translation - approach;
    let mut orbit = app.world_mut().resource_mut::<Orbit>();
    orbit.yaw = (-toward.x).atan2(-toward.z);
    orbit.pitch = 0.0;
    app.update();
    tap_key(app, KeyCode::KeyE, "e");
    step_until(app, 10, |world| world.resource::<Dialogue>().is_open());
}

fn click_topic(app: &mut App, topic_id: &str) {
    let revision = app.world().resource::<Dialogue>().revision();
    app.world_mut().resource_mut::<DialogueClick>().0 =
        Some((revision, Choice::Topic(topic_id.to_owned())));
    app.update();
}

fn collect_open_topics(app: &mut App) -> Vec<String> {
    let mut topics = Vec::new();
    for _ in 0..16 {
        let Some(current) = app
            .world()
            .resource::<Dialogue>()
            .selected_topic()
            .map(str::to_owned)
        else {
            break;
        };
        if topics.contains(&current) {
            break;
        }
        topics.push(current);
        tap_key(app, KeyCode::ArrowDown, "");
        app.update();
    }
    topics
}

fn close_dialogue(app: &mut App) {
    tap_key(app, KeyCode::Escape, "");
    step_until(app, 10, |world| !world.resource::<Dialogue>().is_open());
}

fn reply_text(app: &App) -> Option<String> {
    match app.world().resource::<Dialogue>().screen() {
        Some(Screen::Conversation {
            page: Page::Reply(text),
            ..
        }) => Some(text.clone()),
        _ => None,
    }
}

fn revolt_min_charm(app: &App) -> u8 {
    app.world()
        .resource::<DialogueCatalog>()
        .profile(DOREN)
        .expect("foreman dialogue profile")
        .topic("spark_revolt")
        .expect("revolt topic")
        .min_charm
        .expect("revolt topic requires Charm")
}

fn spark_revolt_with_charm(app: &mut App, charm: u8) {
    let updated = app
        .world()
        .actor_data::<AttributeRanks>()
        .clone()
        .with_rank(AttributeId::Charm, charm);
    *app.world_mut().actor_data_mut::<AttributeRanks>() = updated;

    open_miner_dialogue(app, DOREN);
    click_topic(app, "spark_revolt");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_REVOLT_STARTED)
    );
    close_dialogue(app);

    step_until(app, 10, |world| {
        MINERS.iter().all(|&id| {
            let entity = world
                .query::<(Entity, &NpcId)>()
                .iter(world)
                .find_map(|(e, &other)| (other == id).then_some(e))
                .expect("miner present");
            world.get::<AlliedFighter>(entity).is_some()
                && world.get::<WeaponStance>(entity) == Some(&WeaponStance::Drawn)
        })
    });
}

#[test]
fn high_charm_slave_revolt_advances_miners_fights_clan_and_liberates_mine() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        SHAFT.outside,
        AreaId::MethaneMine,
    );

    let min_charm = revolt_min_charm(&app);
    let starting_charm = app
        .world()
        .actor_data::<AttributeRanks>()
        .rank(AttributeId::Charm);
    assert!(
        starting_charm < min_charm,
        "starting Charm {starting_charm} must be below revolt threshold {min_charm}"
    );

    // Low Charm cannot trigger the revolt, still gets scouting intel, and
    // sees distinct Miner-background flavor without mechanical shortcuts.
    open_miner_dialogue(&mut app, DOREN);
    click_topic(&mut app, "spark_revolt");
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_REVOLT_STARTED),
        "low Charm must not spark the revolt"
    );
    for id in MINERS {
        let entity = find_npc(app.world_mut(), id);
        assert!(app.world().get::<AlliedFighter>(entity).is_none());
    }

    click_topic(&mut app, "scout_garrison");
    assert!(
        reply_text(&app).is_some(),
        "non-Charm builds receive scouting intel from Foreman Doren"
    );
    close_dialogue(&mut app);

    open_miner_dialogue(&mut app, DOREN);
    click_topic(&mut app, "hold_quiet");
    let plain_reply = reply_text(&app).expect("plain reply");
    close_dialogue(&mut app);

    let player = app.world().player_entity();
    app.world_mut()
        .entity_mut(player)
        .insert(BackgroundId::Miner);
    open_miner_dialogue(&mut app, DOREN);
    click_topic(&mut app, "hold_quiet");
    let miner_reply = reply_text(&app).expect("miner background reply");
    assert_ne!(
        plain_reply, miner_reply,
        "Miner background gets distinct flavor acknowledgment"
    );
    close_dialogue(&mut app);

    // Raise Charm to threshold, spark the revolt, and verify miners raise picks.
    spark_revolt_with_charm(&mut app, min_charm);

    let gallery_world = area_point(app.world(), AreaId::MethaneMine, GALLERY);
    let extraction_world = area_point(app.world(), AreaId::MethaneMine, EXTRACTION_FLOOR);
    let cavern_clan_initial: Vec<(Entity, f64)> = [
        "mine_cavern_hunter_south",
        "mine_cavern_hunter_north",
        "mine_cavern_caster",
        "mine_overseer",
    ]
    .into_iter()
    .map(|id| {
        let entity = camp_member(app.world_mut(), id);
        let hp = app.world().get::<Health>(entity).expect("hp").current();
        (entity, hp)
    })
    .collect();

    // Miners advance from the holding gallery onto the extraction floor and
    // engage Clan enemies in combat.
    let mut advanced = false;
    let mut engaged_clan = false;
    let mut clan_damaged = false;
    step_until(&mut app, 2_000, |world| {
        for &id in &MINERS {
            let entity = world
                .query::<(Entity, &NpcId)>()
                .iter(world)
                .find_map(|(e, &other)| (other == id).then_some(e))
                .expect("miner present");
            let pos = world.get::<Transform>(entity).expect("pose").translation;
            if pos.xz().distance(extraction_world.xz()) < pos.xz().distance(gallery_world.xz()) {
                advanced = true;
            }
            if world
                .get::<AlliedAction>(entity)
                .is_some_and(AlliedAction::engaged)
            {
                engaged_clan = true;
            }
        }
        for &(entity, initial) in &cavern_clan_initial {
            if world.get::<Health>(entity).expect("hp").current() < initial {
                clan_damaged = true;
            }
        }
        advanced && engaged_clan && clan_damaged
    });

    // Defeat the remaining Clan garrison and Overseer: liberation records,
    // surviving miners stand down, dialogue reflects revolt, and the cot opens.
    defeat_garrison(&mut app);
    step_until(&mut app, 20, |world| {
        MINERS.iter().all(|&id| {
            let entity = world
                .query::<(Entity, &NpcId)>()
                .iter(world)
                .find_map(|(e, &other)| (other == id).then_some(e))
                .expect("miner present");
            world.get::<AlliedFighter>(entity).is_none()
                && (world.get::<Dead>(entity).is_some()
                    || world.get::<WeaponStance>(entity) == Some(&WeaponStance::Holstered))
        })
    });

    let arrival = checkpoint_origin(app.world().resource::<Areas>(), METHANE_MINE_BED)
        .expect("bunkhouse checkpoint")
        .arrival;
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::Sleep,
    );

    // Pick any surviving miner (preferring Doren) and confirm revolt dialogue.
    let survivor = MINERS
        .into_iter()
        .find(|&id| {
            let entity = find_npc(app.world_mut(), id);
            app.world().get::<Dead>(entity).is_none()
        })
        .expect("at least one miner survives the opening exchange");
    open_miner_dialogue(&mut app, survivor);
    let topics = collect_open_topics(&mut app);
    assert!(
        topics.contains(&"after_revolt".to_owned()),
        "{survivor} topics: {topics:?}"
    );
    assert!(!topics.contains(&"after_solo_rescue".to_owned()));
    assert!(!topics.contains(&"spark_revolt".to_owned()));
    close_dialogue(&mut app);
}

#[test]
fn solo_assault_keeps_miners_clear_emerges_liberated_and_unlocks_bunkhouse() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        ADIT.outside,
        AreaId::MethaneMine,
    );
    assert_bed_refused(&mut app, METHANE_MINE_BED, NoticeId::MethaneMineBedOccupied);

    let initial_posts: Vec<(NpcId, Vec3)> = MINERS
        .into_iter()
        .map(|id| {
            let entity = find_npc(app.world_mut(), id);
            let pos = app
                .world()
                .get::<Transform>(entity)
                .expect("pose")
                .translation;
            (id, pos)
        })
        .collect();

    // Defeat all but one Clan member and verify miners stay clear of combat
    // and the mine is not prematurely liberated.
    for id in &GARRISON_IDS[..GARRISON_IDS.len() - 1] {
        let entity = camp_member(app.world_mut(), id);
        kill_actor(&mut app, entity);
    }
    for _ in 0..30 {
        app.update();
    }
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_LIBERATED),
        "mine must stay occupied while any garrison member lives"
    );
    for &(id, start) in &initial_posts {
        let entity = find_npc(app.world_mut(), id);
        assert!(app.world().get::<AlliedFighter>(entity).is_none());
        assert!(app.world().get::<Dead>(entity).is_none());
        let pos = app
            .world()
            .get::<Transform>(entity)
            .expect("pose")
            .translation;
        assert!(
            pos.xz().distance(start.xz()) < 1.0,
            "{id} stayed clear in holding gallery during solo assault"
        );
    }

    // Defeat the final Clan member -> mine liberates without revolt.
    let last = camp_member(app.world_mut(), GARRISON_IDS[GARRISON_IDS.len() - 1]);
    kill_actor(&mut app, last);
    step_until(&mut app, 20, |world| {
        world.resource::<QuestJournal>().has_fact(MINE_LIBERATED)
    });
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_REVOLT_STARTED)
    );

    // Bunkhouse cot unlocks; sleeping settles the liberated crew onto the floor.
    let arrival = checkpoint_origin(app.world().resource::<Areas>(), METHANE_MINE_BED)
        .expect("bunkhouse checkpoint")
        .arrival;
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::Sleep,
    );

    let instance = instance_of(app.world_mut(), AreaId::MethaneMine);
    for &(id, start) in &initial_posts {
        let entity = find_npc(app.world_mut(), id);
        let pos = app
            .world()
            .get::<Transform>(entity)
            .expect("pose")
            .translation;
        assert!(
            pos.xz().distance(start.xz()) > 10.0,
            "{id} emerged from the holding gallery to reclaim the mine"
        );
        let feet = ground(app.world_mut(), instance, pos + Vec3::Y);
        assert!(
            feet.distance(pos) < LANDING_TOLERANCE_M,
            "{id} liberated post stands on floor"
        );
        let blocked = obstructions(app.world_mut(), entity, feet);
        assert!(blocked.is_empty(), "{id} liberated post inside {blocked:?}");
    }

    // Dialogue reflects solo rescue rather than revolt.
    open_miner_dialogue(&mut app, DOREN);
    let topics = collect_open_topics(&mut app);
    assert!(topics.contains(&"after_solo_rescue".to_owned()));
    assert!(!topics.contains(&"after_revolt".to_owned()));
    close_dialogue(&mut app);

    open_miner_dialogue(&mut app, TESSA);
    let tessa_topics = collect_open_topics(&mut app);
    assert!(tessa_topics.contains(&"after_solo_rescue".to_owned()));
    assert!(!tessa_topics.contains(&"after_revolt".to_owned()));
    close_dialogue(&mut app);
}

#[test]
fn revolt_miner_deaths_persist_across_transfer_sleep_and_reload_while_bed_unlocks() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    cross(
        &mut app,
        AreaId::ClaraAbbey,
        SHAFT.outside,
        AreaId::MethaneMine,
    );

    let min_charm = revolt_min_charm(&app);
    spark_revolt_with_charm(&mut app, min_charm);

    // Kill two miners mid-revolt, leave the mine, and re-enter: dead miners
    // stay dead and living miners resume their allied revolt role without
    // duplicating actors.
    for fallen in [TESSA, KERR] {
        let entity = find_npc(app.world_mut(), fallen);
        kill_actor(&mut app, entity);
    }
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
    for fallen in [TESSA, KERR] {
        let entity = find_npc(app.world_mut(), fallen);
        assert!(app.world().get::<Dead>(entity).is_some());
        assert!(app.world().get::<AlliedFighter>(entity).is_none());
    }
    step_until(&mut app, 10, |world| {
        [DOREN, SENNA].iter().all(|&id| {
            let entity = world
                .query::<(Entity, &NpcId)>()
                .iter(world)
                .find_map(|(e, &other)| (other == id).then_some(e))
                .expect("living miner present");
            world.get::<Dead>(entity).is_none() && world.get::<AlliedFighter>(entity).is_some()
        })
    });

    // Kill the remaining two miners, then defeat the Clan garrison: the mine
    // still liberates and unlocks the bunkhouse cot with all miners dead.
    for fallen in [DOREN, SENNA] {
        let entity = find_npc(app.world_mut(), fallen);
        if app.world().get::<Dead>(entity).is_none() {
            kill_actor(&mut app, entity);
        }
    }
    defeat_garrison(&mut app);

    let arrival = checkpoint_origin(app.world().resource::<Areas>(), METHANE_MINE_BED)
        .expect("bunkhouse checkpoint")
        .arrival;

    // Sleep without saving: all miner deaths persist.
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::Sleep,
    );
    for id in MINERS {
        let entity = find_npc(app.world_mut(), id);
        assert!(
            app.world().get::<Dead>(entity).is_some(),
            "{id} stays dead after sleep"
        );
    }

    // Transfer out and back: all miner deaths still persist.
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
    for id in MINERS {
        let entity = find_npc(app.world_mut(), id);
        assert!(
            app.world().get::<Dead>(entity).is_some(),
            "{id} stays dead after transfer"
        );
    }

    // Save at the bunkhouse cot and reload: deaths, liberation, and bed unlock persist.
    sleep_through_menu(
        &mut app,
        arrival,
        METHANE_MINE_BED.as_str(),
        SleepMenuChoice::SleepAndSave,
    );
    reload(&mut app);
    assert_resident(app.world_mut(), AreaId::MethaneMine);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_LIBERATED)
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_fact(MINE_REVOLT_STARTED)
    );
    for id in MINERS {
        let entity = find_npc(app.world_mut(), id);
        assert!(
            app.world().get::<Dead>(entity).is_some(),
            "{id} stays dead after reload"
        );
    }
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
