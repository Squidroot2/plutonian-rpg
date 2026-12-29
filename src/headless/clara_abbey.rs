//! The pass beyond the Crossing Inn, the walk to Clara Abbey and the Clan
//! camp, and the travelers' guest bed.

use super::{
    crossing::{capsule_radius_m, descendants},
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    camera::Orbit,
    clan::HUNTING_CAMP_GROUP,
    clara_abbey::{
        CAMP_LOCAL, CAMP_NOTE_LOCAL, GUEST_BED_LOCAL, HALL_LOCAL, ORIGIN, PASS_EXIT_LOCAL,
        PASS_LANDING_LOCAL, PASS_MOUTH, PASS_RETURN,
    },
    content::{ContentId, NpcId, ROBE_WEAVE_MATERIAL},
    dialogue::{Dialogue, NoticeId},
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu},
    hostility::Hostility,
    interaction::{InteractionTarget, Nearby, ReadableNotice},
    navigation::AgentSize,
    npc_flight::FleeState,
    player::{PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M},
    save::{CLARA_ABBEY_BED, EncounterId},
};
use bevy::{ecs::system::RunSystemOnce, gltf::GltfMaterialName};

const CLARA: Pass = Pass {
    area: AreaId::ClaraAbbey,
    entrance: ShippedMouth::CLARA_PASS_ENTRANCE,
    entrance_stand: Vec3::new(PASS_MOUTH.x, PASS_MOUTH.y, PASS_MOUTH.z - 1.2),
    arrival: Vec3::new(
        ORIGIN.x + PASS_LANDING_LOCAL.x,
        ORIGIN.y + PASS_LANDING_LOCAL.y,
        ORIGIN.z + PASS_LANDING_LOCAL.z,
    ),
    arrival_yaw: std::f32::consts::PI,
    exit: ShippedMouth::CLARA_PASS_EXIT,
    exit_stand: Vec3::new(
        ORIGIN.x + PASS_EXIT_LOCAL.x,
        ORIGIN.y + PASS_EXIT_LOCAL.y,
        ORIGIN.z + PASS_EXIT_LOCAL.z + 1.2,
    ),
    home: PASS_RETURN,
    home_yaw: 0.0,
    obstructed: NoticeId::ClaraPassObstructed,
    bed: CLARA_ABBEY_BED,
};

#[test]
fn the_pass_carries_the_player_both_ways_and_rolls_back_an_obstructed_landing() {
    CLARA.assert_crossings_and_rollback();
}

#[test]
fn entering_the_high_ice_charts_it_until_an_earlier_checkpoint_loads() {
    CLARA.assert_charted_by_visiting();
}

#[test]
fn the_guest_bed_saves_on_arrival_and_recovers_the_player_in_the_abbey() {
    CLARA.assert_bed_saves_and_recovers();
}

#[test]
fn the_ridge_abbey_and_camp_are_one_walk_that_discovers_each_place_once() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    let place = |world: &World, id: &str| {
        let locations = &world.resource::<Locations>().locations;
        let place = locations.iter().find(|place| place.id.as_str() == id);
        let place = place.expect("shipped location").clone();
        assert!(place.xp > 0, "{id} rewards discovery");
        place
    };
    let abbey = place(app.world(), "clara_abbey");
    let camp = place(app.world(), "clan_hunting_camp");
    let discovered =
        |world: &World, id: ContentId| world.actor_data::<DiscoveredLocations>().0.contains(&id);
    let start_xp = super::inn_cellar::earned_xp(app.world());
    assert!(!discovered(app.world(), abbey.id) && !discovered(app.world(), camp.id));

    // Every room lies on one mesh with the pass and the camp, there and back.
    let world = app.world_mut();
    let instance = instance_of(world, AreaId::ClaraAbbey);
    let spot = |world: &mut World, x: f32, y: f32, z: f32| {
        ground(world, instance, ORIGIN + Vec3::new(x, y + 2.0, z))
    };
    let landing = spot(world, 0.0, 0.0, 0.0);
    for (name, x, y, z) in [
        ("courtyard", 4.0, 15.0, 156.0),
        ("hall", HALL_LOCAL.x, HALL_LOCAL.y, HALL_LOCAL.z),
        ("scriptorium", -14.0, 15.0, 162.0),
        ("study", -14.0, 15.0, 180.5),
        ("quarters", 14.0, 15.0, 162.0),
        ("guest room", 18.0, 15.0, 180.0),
        ("outer shelf", 64.0, 9.0, 192.0),
        ("camp", CAMP_LOCAL.x, CAMP_LOCAL.y, CAMP_LOCAL.z - 8.0),
    ] {
        let goal = spot(world, x, y, z);
        let floor = ORIGIN.y + y;
        assert!((goal.y - floor).abs() < 1.0, "{name} floor is at {goal}");
        for (from, to) in [(landing, goal), (goal, landing)] {
            route(world, AreaId::ClaraAbbey, AgentSize::Humanoid, from, to);
        }
    }

    sprint_route(&mut app, ORIGIN + HALL_LOCAL + Vec3::Y * 2.0);
    assert!(discovered(app.world(), abbey.id));
    assert!(!discovered(app.world(), camp.id));
    assert_eq!(
        super::inn_cellar::earned_xp(app.world()),
        start_xp + u64::from(abbey.xp)
    );
    sprint_route(
        &mut app,
        ORIGIN + GUEST_BED_LOCAL + Vec3::new(-2.4, 1.4, -4.0),
    );
    sprint_route(&mut app, ORIGIN + CAMP_LOCAL + Vec3::new(0.0, 2.0, -8.0));
    assert!(discovered(app.world(), camp.id));

    // Walk back into the abbey to check the revisit. The route probes above
    // cover the remaining ridge to the pass, where the transfer test takes over.
    sprint_route(&mut app, ORIGIN + HALL_LOCAL + Vec3::Y * 2.0);
    assert_eq!(
        super::inn_cellar::earned_xp(app.world()),
        start_xp + u64::from(abbey.xp) + u64::from(camp.xp)
    );
    // The compass is checked from the pass, with both sites ahead of the player.
    place_player(
        &mut app,
        ORIGIN + PASS_LANDING_LOCAL + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    app.update();
    let pinned = pins(app.world_mut());
    assert!(pinned.contains(&abbey.id) && pinned.contains(&camp.id));
    let locations = &app.world().resource::<Locations>().locations;
    assert!(
        locations
            .iter()
            .filter(|place| place.area == AreaId::NivalisBasin)
            .all(|place| !pinned.contains(&place.id)),
        "Nivalis Basin places stay off this compass"
    );
    CLARA.leave(&mut app);
    let pinned = pins(app.world_mut());
    assert!(!pinned.contains(&abbey.id) && !pinned.contains(&camp.id));
}

fn member(world: &mut World, id: NpcId) -> Entity {
    let found: Vec<Entity> = world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .filter_map(|(entity, other)| (*other == id).then_some(entity))
        .collect();
    assert_eq!(found.len(), 1, "exactly one {id:?}");
    found[0]
}

fn is_dead(app: &mut App, id: NpcId) -> bool {
    let world = app.world_mut();
    let entity = member(world, id);
    world.get::<Dead>(entity).is_some()
}

/// Everyone the catalog houses in Clara Abbey.
fn order_members() -> Vec<NpcId> {
    let npcs = crate::content::test_npcs();
    npcs.ids()
        .filter(|&id| npcs.area(id) == crate::world::AreaId::ClaraAbbey)
        .collect()
}

fn assert_dead_members(app: &mut App, dead: &[NpcId]) {
    for id in order_members() {
        assert_eq!(is_dead(app, id), dead.contains(&id), "{id:?}");
    }
}

/// The colour of the main weave on the robes `person` wears.
fn robe_color(world: &World, person: Entity) -> Color {
    let material = descendants(world, person)
        .into_iter()
        .find(|&part| {
            world
                .get::<GltfMaterialName>(part)
                .is_some_and(|name| name.0 == ROBE_WEAVE_MATERIAL)
        })
        .and_then(|part| world.get::<MeshMaterial3d<StandardMaterial>>(part))
        .expect("every member wears robes");
    world
        .resource::<Assets<StandardMaterial>>()
        .get(&material.0)
        .expect("a bound material")
        .base_color
}

/// The colliders a standing person at `feet` would be inside of, other than
/// their own and the floor under them.
fn obstructions(world: &mut World, own: Entity, feet: Vec3) -> Vec<Entity> {
    let radius = PLUTONIAN_COLLIDER_RADIUS_M;
    world
        .run_system_once(move |spatial: SpatialQuery| {
            spatial.shape_intersections(
                &Collider::capsule(radius, 0.8),
                feet + Vec3::Y * (radius + 0.6),
                Quat::IDENTITY,
                &SpatialQueryFilter::from_excluded_entities([own]),
            )
        })
        .expect("the probe runs")
}

#[test]
fn every_member_of_the_order_keeps_a_clear_walkable_post_and_speaks() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    let world = app.world_mut();
    let instance = instance_of(world, AreaId::ClaraAbbey);
    let landing = ground(world, instance, ORIGIN + PASS_LANDING_LOCAL + Vec3::Y * 2.0);
    let mut robe_colors = Vec::new();
    for id in order_members() {
        let world = app.world_mut();
        let person = member(world, id);
        let robe = robe_color(world, person);
        assert!(
            !robe_colors.contains(&robe),
            "{id:?} wears a cloak tint of their own over the robes"
        );
        robe_colors.push(robe);
        let pose = *world.get::<Transform>(person).expect("posed");
        let radius = capsule_radius_m(world.get::<Collider>(person).expect("a body"));
        assert!(
            (radius - AgentSize::Humanoid.radius_m()).abs() < f32::EPSILON,
            "{id:?} shares the humanoid mesh radius, not {radius} m"
        );
        let feet = ground(world, instance, pose.translation + Vec3::Y);
        assert!(
            feet.distance(pose.translation) < LANDING_TOLERANCE_M,
            "{id:?} stands at {} over floor {feet}",
            pose.translation
        );
        route(
            world,
            AreaId::ClaraAbbey,
            AgentSize::Humanoid,
            landing,
            feet,
        );
        let blocked = obstructions(world, person, pose.translation);
        assert!(blocked.is_empty(), "{id:?} is inside {blocked:?}");

        let front = pose.translation + pose.rotation * Vec3::Z * 1.3;
        place_player(&mut app, front + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05));
        app.world_mut().resource_mut::<Orbit>().yaw =
            (front.x - pose.translation.x).atan2(front.z - pose.translation.z);
        app.update();
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((person, InteractionTarget::Talk)),
            "{id:?}"
        );
        tap_key(&mut app, KeyCode::KeyE, "e");
        assert!(
            app.world()
                .resource::<Dialogue>()
                .selected_topic()
                .is_some()
        );
        tap_key(&mut app, KeyCode::Escape, "");
        assert!(!app.world().resource::<Dialogue>().is_open(), "{id:?}");
    }
}

#[test]
fn a_struck_mystic_flees_over_the_abbey_mesh_and_returns_to_their_post() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    let person = member(app.world_mut(), NpcId::Cael);
    let post = app
        .world()
        .get::<Transform>(person)
        .expect("posed")
        .translation;
    place_player(
        &mut app,
        post + Vec3::new(1.5, PLAYER_GROUND_OFFSET + 0.05, 0.0),
    );
    let source = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source,
        target: person,
        damage: 1,
        contact: None,
    });
    let at_post = move |world: &World| {
        let pose = world.get::<Transform>(person).expect("posed").translation;
        pose.xz().distance(post.xz())
    };
    step_until(&mut app, 500, |world| at_post(world) > 2.0);
    place_player(
        &mut app,
        ORIGIN + PASS_LANDING_LOCAL + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05),
    );
    step_until(&mut app, 3_000, |world| {
        at_post(world) < 0.5
            && world
                .get::<FleeState>(person)
                .expect("a civilian")
                .can_talk()
    });
}

#[test]
fn a_death_in_the_house_persists_across_areas_and_either_checkpoint() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    assert_dead_members(&mut app, &[]);
    for id in [NpcId::Aumer, NpcId::Hollis] {
        let person = member(app.world_mut(), id);
        strike_down(&mut app, person);
    }
    CLARA.leave(&mut app);
    CLARA.enter(&mut app);
    assert_dead_members(&mut app, &[NpcId::Aumer, NpcId::Hollis]);
    CLARA.leave(&mut app);

    // A checkpoint outside the abbey carries the absent household.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    reload(&mut app);
    CLARA.enter(&mut app);
    assert_dead_members(&mut app, &[NpcId::Aumer, NpcId::Hollis]);

    // So does one made beside them, and a death after it rolls back.
    let person = member(app.world_mut(), NpcId::Pim);
    strike_down(&mut app, person);
    CLARA.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    let person = member(app.world_mut(), NpcId::Maren);
    strike_down(&mut app, person);
    reload(&mut app);
    assert_dead_members(&mut app, &[NpcId::Aumer, NpcId::Hollis, NpcId::Pim]);
}

fn camp_member(world: &mut World, id: &str) -> Entity {
    let target = EncounterId::Added(ContentId::new(id));
    let found: Vec<Entity> = world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .filter_map(|(entity, other)| (*other == target).then_some(entity))
        .collect();
    assert_eq!(found.len(), 1, "exactly one {id}");
    found[0]
}

#[test]
fn the_clan_camp_opens_with_confrontation_and_persists_alarm_and_deaths() {
    let squad = [
        "clara_camp_leader",
        "clara_camp_hunter_west",
        "clara_camp_hunter_east",
    ];
    let mut app = playing_game();
    CLARA.enter(&mut app);
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP),
        "camp must not be hostile on arrival"
    );

    // Every member of the camp squad stands on clear, reachable ground.
    let instance = instance_of(app.world_mut(), AreaId::ClaraAbbey);
    let landing = ground(
        app.world_mut(),
        instance,
        ORIGIN + PASS_LANDING_LOCAL + Vec3::Y * 2.0,
    );
    for id in squad {
        let entity = camp_member(app.world_mut(), id);
        let pose = *app.world().get::<Transform>(entity).expect("posed");
        let group = *app
            .world()
            .get::<crate::hostility::DefenseGroup>(entity)
            .expect("camp group");
        assert_eq!(group, HUNTING_CAMP_GROUP, "{id}");
        let feet_pose = pose.translation - Vec3::Y * PLAYER_GROUND_OFFSET;
        let feet = ground(app.world_mut(), instance, feet_pose + Vec3::Y);
        assert!(
            feet.distance(feet_pose) < LANDING_TOLERANCE_M,
            "{id} stands at {feet_pose} over floor {feet}"
        );
        route(
            app.world_mut(),
            AreaId::ClaraAbbey,
            AgentSize::Humanoid,
            landing,
            feet,
        );
        let blocked = obstructions(app.world_mut(), entity, feet_pose);
        assert!(blocked.is_empty(), "{id} is inside {blocked:?}");
    }

    // The readable hunting note is present and opens its catalog text.
    let note_pos = ORIGIN + CAMP_NOTE_LOCAL;
    let note = app
        .world_mut()
        .query::<(Entity, &ReadableNotice)>()
        .iter(app.world())
        .find_map(|(entity, notice)| (notice.notice == NoticeId::ClanHuntingNote).then_some(entity))
        .expect("Clan hunting note spawned");
    place_player(
        &mut app,
        note_pos + Vec3::new(0.0, PLAYER_GROUND_OFFSET + 0.05, -1.2),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    app.update();
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((note, InteractionTarget::Read))
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(crate::dialogue::test_catalog().notice_text(NoticeId::ClanHuntingNote))
    );
    tap_key(&mut app, KeyCode::Escape, "");

    // Approaching the leader allows dialogue without attack-on-sight.
    let leader = camp_member(app.world_mut(), "clara_camp_leader");
    let pose = *app.world().get::<Transform>(leader).expect("posed");
    let front =
        pose.translation - Vec3::Y * PLAYER_GROUND_OFFSET + pose.rotation * Vec3::NEG_Z * 1.3;
    place_player(&mut app, front + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05));
    app.world_mut().resource_mut::<Orbit>().yaw =
        (front.x - pose.translation.x).atan2(front.z - pose.translation.z);
    for _ in 0..30 {
        app.update();
    }
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP),
        "approaching the camp must not trigger attack-on-sight"
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((leader, InteractionTarget::Talk))
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert!(app.world().resource::<Dialogue>().is_open());

    // Picking the provoking topic raises the permanent alarm while keeping
    // the leader's defiant reply readable until dismissed.
    app.world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some("refuse_to_leave".to_owned()));
    app.world_mut()
        .resource_mut::<crate::dialogue::DialogueClick>()
        .0 = Some((
        app.world().resource::<Dialogue>().revision(),
        crate::dialogue::Choice::Topic("refuse_to_leave".to_owned()),
    ));
    app.update();
    assert!(
        app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP),
        "refusing to leave must provoke the whole camp"
    );
    assert!(
        app.world().resource::<Dialogue>().is_open(),
        "leader reply stays visible until dismissed"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    for _ in 0..5 {
        app.update();
    }
    assert!(
        !matches!(
            app.world().resource::<Nearby>().0,
            Some((entity, InteractionTarget::Talk)) if entity == leader
        ),
        "hostile leader must not remain talkable"
    );

    // Defeating the camp leaves consequential deaths that survive sleep and reload.
    for id in squad {
        let entity = camp_member(app.world_mut(), id);
        strike_down(&mut app, entity);
    }
    CLARA.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    reload(&mut app);
    assert!(
        app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP),
        "camp hostility must persist across sleep and reload"
    );
    for id in squad {
        let entity = camp_member(app.world_mut(), id);
        assert!(
            app.world().get::<Dead>(entity).is_some(),
            "{id} must remain dead after checkpoint reload"
        );
    }
}
