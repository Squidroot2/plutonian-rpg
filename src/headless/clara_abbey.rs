//! The pass beyond the Crossing Inn, the walk to Clara Abbey and the Clan
//! camp, and the travelers' guest bed.

use super::{
    crossing::{capsule_radius_m, descendants},
    navigation::{ground, instance_of, route},
    outdoor_pass::*,
    *,
};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    clan::HUNTING_CAMP_GROUP,
    clara_abbey::{
        CAMP_LOCAL, CAMP_NOTE_LOCAL, GUEST_BED_LOCAL, HALL_LOCAL, ORIGIN, PASS_EXIT_LOCAL,
        PASS_LANDING_LOCAL, PASS_MOUTH, PASS_RETURN,
    },
    combat::Uumma,
    content::{BackgroundId, ContentId, ItemKind, NpcId, Powers, ROBE_WEAVE_MATERIAL},
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    experience::DiscoveredLocations,
    headless_harness::{
        SleepMenuChoice, click_allocation_control, open_allocation_at_bed, place_player,
        sleep_through_menu,
    },
    hostility::Hostility,
    interaction::{InteractionTarget, Nearby, ReadableNotice},
    inventory::{Inventory, InventoryNotice, ReadManual},
    navigation::AgentSize,
    npc_flight::FleeState,
    order::OrderRank,
    player::{CharacterProgress, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M},
    powers::{CastCycle, KnownPowers},
    quest::{QuestId, QuestJournal, QuestStatus},
    save::{CLARA_ABBEY_BED, EncounterId, checkpoint_origin},
    ui::sleep_allocation::{AllocationAction, AllocationControl},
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
    step_until(&mut app, 60, |world| {
        world.resource::<Nearby>().0 == Some((leader, InteractionTarget::Talk))
    });
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP),
        "approaching the camp must not trigger attack-on-sight"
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
    app.update();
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
/// Stand in front of an abbey member and open dialogue with `E`.
fn open_dialogue_with(app: &mut App, id: NpcId) {
    let world = app.world_mut();
    let person = member(world, id);
    let pose = *world.get::<Transform>(person).expect("posed");
    let front = pose.translation + pose.rotation * Vec3::Z * 1.3;
    place_player(app, front + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05));
    app.world_mut().resource_mut::<Orbit>().yaw =
        (front.x - pose.translation.x).atan2(front.z - pose.translation.z);
    app.update();
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((person, InteractionTarget::Talk)),
        "expected {id:?} to be talkable"
    );
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
}

/// Choose `topic` from an open dialogue and return the reply text shown.
fn choose_open_topic(app: &mut App, topic: &str) -> String {
    let mut found = false;
    for _ in 0..24 {
        if app.world().resource::<Dialogue>().selected_topic() == Some(topic) {
            tap_key(app, KeyCode::Enter, "");
            app.update();
            found = true;
            break;
        }
        tap_key(app, KeyCode::ArrowDown, "");
        app.update();
    }
    assert!(found, "expected topic {topic:?} to be offered");
    let reply = app
        .world()
        .resource::<Dialogue>()
        .text()
        .expect("topic reply")
        .to_owned();
    tap_key(app, KeyCode::Escape, "");
    app.update();
    reply
}

fn talk_and_choose(app: &mut App, id: NpcId, topic: &str) -> String {
    open_dialogue_with(app, id);
    choose_open_topic(app, topic)
}

fn offered_topics(app: &mut App, id: NpcId) -> Vec<String> {
    open_dialogue_with(app, id);
    let mut topics = Vec::new();
    for _ in 0..24 {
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
    tap_key(app, KeyCode::Escape, "");
    app.update();
    topics
}

fn wait_for_playing(app: &mut App) {
    step_until(app, 250, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn read_item_manual(app: &mut App, manual: ItemKind) {
    let key = app
        .world()
        .actor_data::<Inventory>()
        .entries()
        .find(|entry| entry.item == manual)
        .expect("manual in backpack")
        .key;
    app.world_mut().resource_mut::<InventoryNotice>().0.clear();
    app.world_mut().trigger(ReadManual(key));
    app.world_mut().flush();
}

fn save_at_guest_bed(app: &mut App) {
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    sleep_through_menu(
        app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
}

fn confirm_focus_at_guest_bed(app: &mut App, points: u32) {
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    progress.unspent = progress.unspent.saturating_add(points);
    *app.world_mut().actor_data_mut::<CharacterProgress>() = progress;
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    open_allocation_at_bed(
        app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
    for _ in 0..points {
        click_allocation_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Focus),
        );
    }
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    wait_for_playing(app);
}

fn cast_active_power(app: &mut App, power: ContentId) {
    app.world_mut()
        .actor_data_mut::<KnownPowers>()
        .set_active(Some(power))
        .expect("power is known");
    let mut uumma = app.world_mut().actor_data_mut::<Uumma>();
    let max = uumma.maximum();
    uumma.recover(max);
    tap_key(app, KeyCode::KeyQ, "q");
    assert!(
        app.world().actor_data::<CastCycle>().is_casting(),
        "expected {power} cast to begin"
    );
    step_until(app, 200, |world| {
        !world.actor_data::<CastCycle>().is_casting()
    });
}

fn active_objective_id(app: &App, quest: QuestId) -> Option<&str> {
    app.world()
        .resource::<QuestJournal>()
        .current_objective(quest)
}

#[test]
fn inward_novice_ladder_plays_from_joining_through_mending_with_bed_focus_and_reloads() {
    let mut app = playing_game();
    CLARA.enter(&mut app);

    // Join as Novice via Elder Ysolde.
    assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::None);
    talk_and_choose(&mut app, NpcId::Ysolde, "join_order");
    assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::Novice);

    let lessons = [
        (
            QuestId::new("inward_crystalline_ward"),
            "accept_crystalline_ward",
            "report_crystalline_ward",
            "study_crystalline_ward",
            "practice_crystalline_ward",
            "report_crystalline_ward",
            ItemKind::parse("crystalline_ward_manual").expect("manual item"),
            ContentId::new("crystalline_ward"),
            Some(QuestId::new("inward_second_wind")),
            Some("accept_second_wind"),
        ),
        (
            QuestId::new("inward_second_wind"),
            "accept_second_wind",
            "report_second_wind",
            "study_second_wind",
            "practice_second_wind",
            "report_second_wind",
            ItemKind::parse("second_wind_manual").expect("manual item"),
            ContentId::new("second_wind"),
            Some(QuestId::new("inward_mending")),
            Some("accept_mending"),
        ),
        (
            QuestId::new("inward_mending"),
            "accept_mending",
            "report_mending",
            "study_mending",
            "practice_mending",
            "report_mending",
            ItemKind::parse("mending_manual").expect("manual item"),
            ContentId::new("mending"),
            None,
            None,
        ),
    ];

    for (
        quest,
        accept_topic,
        report_topic,
        study_obj,
        practice_obj,
        report_obj,
        manual,
        power,
        _next_quest,
        next_accept,
    ) in lessons
    {
        let min_focus = app
            .world()
            .resource::<Powers>()
            .get(power)
            .expect("authored power")
            .min_focus;
        let current_focus = app
            .world()
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Focus);
        assert!(
            current_focus < min_focus,
            "test expects current Focus {current_focus} below {power} requirement {min_focus}"
        );

        talk_and_choose(&mut app, NpcId::Ysolde, accept_topic);
        assert_eq!(active_objective_id(&app, quest), Some(study_obj));
        assert_eq!(app.world().actor_data::<Inventory>().count(manual), 1);

        // Next lesson stays locked until this one is reported.
        if let Some(next_topic) = next_accept {
            assert!(!offered_topics(&mut app, NpcId::Ysolde).contains(&next_topic.to_owned()));
        }

        // Reading below permanent Focus refuses without consuming the manual.
        read_item_manual(&mut app, manual);
        assert_eq!(app.world().actor_data::<Inventory>().count(manual), 1);
        assert!(!app.world().actor_data::<KnownPowers>().knows(power));
        assert_eq!(active_objective_id(&app, quest), Some(study_obj));
        assert!(
            app.world()
                .resource::<InventoryNotice>()
                .0
                .contains(&min_focus.to_string())
        );

        // Checkpoint reload preserves the study objective and manual.
        save_at_guest_bed(&mut app);
        reload(&mut app);
        assert_eq!(active_objective_id(&app, quest), Some(study_obj));
        assert_eq!(app.world().actor_data::<Inventory>().count(manual), 1);

        // Allocate Focus at the guest bed, read manual, and reload.
        let needed = u32::from(min_focus - current_focus);
        confirm_focus_at_guest_bed(&mut app, needed);
        read_item_manual(&mut app, manual);
        assert!(app.world().actor_data::<KnownPowers>().knows(power));
        assert_eq!(app.world().actor_data::<Inventory>().count(manual), 0);
        assert_eq!(active_objective_id(&app, quest), Some(practice_obj));

        save_at_guest_bed(&mut app);
        reload(&mut app);
        assert_eq!(active_objective_id(&app, quest), Some(practice_obj));

        // Practice the Power and reload.
        cast_active_power(&mut app, power);
        assert_eq!(active_objective_id(&app, quest), Some(report_obj));

        save_at_guest_bed(&mut app);
        reload(&mut app);
        assert_eq!(active_objective_id(&app, quest), Some(report_obj));

        // Report back to Elder Ysolde to complete the lesson.
        talk_and_choose(&mut app, NpcId::Ysolde, report_topic);
        assert!(app.world().resource::<QuestJournal>().is_complete(quest));
    }
}

#[test]
fn inward_lesson_refuses_full_backpack_and_early_credits_known_power() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    talk_and_choose(&mut app, NpcId::Ysolde, "join_order");

    let ward = QuestId::new("inward_crystalline_ward");
    let manual = ItemKind::parse("crystalline_ward_manual").expect("manual item");
    let power = ContentId::new("crystalline_ward");

    // Fill the backpack so a manual cannot fit.
    let saved_next_key = {
        let mut inv = app.world_mut().actor_data_mut::<Inventory>();
        let saved = inv.next_key;
        inv.next_key = u32::MAX;
        saved
    };

    talk_and_choose(&mut app, NpcId::Ysolde, "accept_crystalline_ward");
    assert_eq!(app.world().resource::<QuestJournal>().status(ward), None);
    assert_eq!(app.world().actor_data::<Inventory>().count(manual), 0);

    // Restore space, teach the Power beforehand, then accept for early credit.
    app.world_mut().actor_data_mut::<Inventory>().next_key = saved_next_key;
    app.world_mut().actor_data_mut::<KnownPowers>().learn(power);
    talk_and_choose(&mut app, NpcId::Ysolde, "accept_crystalline_ward");
    assert_eq!(app.world().actor_data::<Inventory>().count(manual), 0);
    assert_eq!(
        active_objective_id(&app, ward),
        Some("practice_crystalline_ward")
    );
}

#[test]
fn mystic_background_is_acknowledged_when_joining_without_skipping_lessons() {
    // Compare plain vs Mystic join replies from each NPC so the assertion
    // genuinely fails if any `when: [Background(mystic)]` branch is dropped.
    for npc in [NpcId::Aumer, NpcId::Ysolde, NpcId::Brannoc] {
        let mut plain = playing_game();
        CLARA.enter(&mut plain);
        let plain_reply = talk_and_choose(&mut plain, npc, "join_order");
        assert_eq!(plain.world().actor_data::<OrderRank>(), &OrderRank::Novice);
        assert!(!offered_topics(&mut plain, npc).contains(&"join_order".to_owned()));

        let mut mystic = playing_game();
        CLARA.enter(&mut mystic);
        let player = mystic.world().player_entity();
        mystic
            .world_mut()
            .entity_mut(player)
            .insert(BackgroundId::Mystic);
        let mystic_reply = talk_and_choose(&mut mystic, npc, "join_order");
        assert_eq!(mystic.world().actor_data::<OrderRank>(), &OrderRank::Novice);
        assert_ne!(
            mystic_reply, plain_reply,
            "expected {npc:?} to acknowledge the Mystic background"
        );
        assert!(
            offered_topics(&mut mystic, NpcId::Ysolde)
                .contains(&"accept_crystalline_ward".to_owned())
        );
    }
}

#[test]
fn killing_inward_elder_fails_active_lessons_without_breaking_the_thread_and_leaves_manual_readable()
 {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    talk_and_choose(&mut app, NpcId::Ysolde, "join_order");

    let ward = QuestId::new("inward_crystalline_ward");
    let second = QuestId::new("inward_second_wind");
    let manual = ItemKind::parse("crystalline_ward_manual").expect("manual item");
    let power = ContentId::new("crystalline_ward");
    talk_and_choose(&mut app, NpcId::Ysolde, "accept_crystalline_ward");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(ward),
        Some(QuestStatus::Active)
    );
    assert_eq!(app.world().actor_data::<Inventory>().count(manual), 1);

    let ysolde = member(app.world_mut(), NpcId::Ysolde);
    strike_down(&mut app, ysolde);

    assert_eq!(
        app.world().resource::<QuestJournal>().status(ward),
        Some(QuestStatus::Failed)
    );
    let broken_text = app
        .world()
        .resource::<DialogueCatalog>()
        .notice_text(NoticeId::QuestMainThreadBroken);
    assert_ne!(app.world().resource::<Dialogue>().text(), Some(broken_text));
    assert_eq!(app.world().resource::<QuestJournal>().status(second), None);

    // Carried manual stays readable once permanent Focus qualifies.
    let min_focus = app
        .world()
        .resource::<Powers>()
        .get(power)
        .expect("authored power")
        .min_focus;
    let ranks = app
        .world()
        .actor_data::<AttributeRanks>()
        .clone()
        .with_rank(AttributeId::Focus, min_focus);
    *app.world_mut().actor_data_mut::<AttributeRanks>() = ranks;
    read_item_manual(&mut app, manual);
    assert!(app.world().actor_data::<KnownPowers>().knows(power));
    assert_eq!(app.world().actor_data::<Inventory>().count(manual), 0);
}
fn save_and_reload_at_abbey(app: &mut App) {
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    sleep_through_menu(
        app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
    reload(app);
    wait_for_playing(app);
}

fn raise_focus_at_abbey_bed(app: &mut App, target_focus: u8) {
    let current = app
        .world()
        .actor_data::<AttributeRanks>()
        .rank(AttributeId::Focus);
    if current >= target_focus {
        return;
    }
    let delta = u32::from(target_focus - current);
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    progress.unspent = progress.unspent.saturating_add(delta);
    *app.world_mut().actor_data_mut::<CharacterProgress>() = progress;

    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    open_allocation_at_bed(
        app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
    for _ in 0..delta {
        click_allocation_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Focus),
        );
    }
    click_allocation_control(app, AllocationControl::Action(AllocationAction::Confirm));
    wait_for_playing(app);
    assert_eq!(
        app.world()
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Focus),
        target_focus
    );
}

fn read_manual_by_id(app: &mut App, item_id: &str) {
    let item = ItemKind::parse(item_id).expect("valid manual item id");
    let key = app
        .world()
        .actor_data::<Inventory>()
        .entries()
        .find(|entry| entry.item == item)
        .map(|entry| entry.key)
        .unwrap_or_else(|| panic!("expected {item_id} in inventory"));
    // Trigger and flush directly so `dismiss_prompt` does not clear
    // `InventoryNotice` before the caller inspects a refusal message.
    app.world_mut().resource_mut::<InventoryNotice>().0.clear();
    app.world_mut().trigger(ReadManual(key));
    app.world_mut().flush();
}

fn manual_count(app: &App, item_id: &str) -> u32 {
    let item = ItemKind::parse(item_id).expect("valid manual item id");
    app.world().actor_data::<Inventory>().count(item)
}

fn cast_power_once(app: &mut App, power_id: &str) {
    let power = ContentId::new(power_id);
    app.world_mut()
        .actor_data_mut::<KnownPowers>()
        .set_active(Some(power))
        .expect("power is known");
    let mut uumma = app.world_mut().actor_data_mut::<Uumma>();
    let max = uumma.maximum();
    uumma.recover(max);
    tap_key(app, KeyCode::KeyQ, "q");
    assert!(
        app.world().actor_data::<CastCycle>().is_casting(),
        "expected {power} cast to begin"
    );
    step_until(app, 200, |world| {
        !world.actor_data::<CastCycle>().is_casting()
    });
}

fn quest_status(app: &App, quest_id: &str) -> Option<QuestStatus> {
    app.world()
        .resource::<QuestJournal>()
        .status(QuestId::new(quest_id))
}

fn quest_objective<'a>(app: &'a App, quest_id: &str) -> Option<&'a str> {
    app.world()
        .resource::<QuestJournal>()
        .current_objective(QuestId::new(quest_id))
}

#[derive(Resource, Default)]
struct RecordedTransitions(Vec<crate::quest::QuestTransition>);

fn record_transitions(
    mut reader: MessageReader<crate::quest::QuestTransition>,
    mut recorded: ResMut<RecordedTransitions>,
) {
    recorded.0.extend(reader.read().cloned());
}

fn save_reload_quietly(app: &mut App, label: &str) {
    app.world_mut()
        .resource_mut::<RecordedTransitions>()
        .0
        .clear();
    save_and_reload_at_abbey(app);
    assert!(
        app.world().resource::<RecordedTransitions>().0.is_empty(),
        "save/reload on {label} must not re-fire quest transitions"
    );
}

fn assert_single_transition(
    app: &App,
    quest_id: &str,
    title: &str,
    kind: crate::quest::QuestTransitionKind,
) {
    assert_eq!(
        app.world().resource::<RecordedTransitions>().0,
        [crate::quest::QuestTransition {
            quest_id: QuestId::new(quest_id),
            title: title.to_owned(),
            kind,
        }]
    );
}

#[test]
fn outward_novice_ladder_plays_from_joining_through_crystal_lance_with_bed_focus_and_reloads() {
    use crate::quest::{QuestTransitionKind, QuestTransitionSystems};

    let mut app = playing_game();
    app.init_resource::<RecordedTransitions>().add_systems(
        Update,
        record_transitions
            .after(QuestTransitionSystems)
            .run_if(in_state(GameState::Playing)),
    );
    CLARA.enter(&mut app);

    // Join The Order as a Novice through Elder Brannoc.
    assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::None);
    assert!(
        offered_topics(&mut app, NpcId::Brannoc).contains(&"join_order".to_owned()),
        "join_order should be offered before joining"
    );
    talk_and_choose(&mut app, NpcId::Brannoc, "join_order");
    assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::Novice);

    let lessons = [
        (
            "outward_frost_pulse",
            "accept_frost_pulse",
            "report_frost_pulse",
            "frost_pulse_manual",
            "frost_pulse",
            "study_frost_pulse",
            "practice_frost_pulse",
            "report_frost_pulse",
        ),
        (
            "outward_rime_bolt",
            "accept_rime_bolt",
            "report_rime_bolt",
            "rime_bolt_manual",
            "rime_bolt",
            "study_rime_bolt",
            "practice_rime_bolt",
            "report_rime_bolt",
        ),
        (
            "outward_crystal_lance",
            "accept_crystal_lance",
            "report_crystal_lance",
            "crystal_lance_manual",
            "crystal_lance",
            "study_crystal_lance",
            "practice_crystal_lance",
            "report_crystal_lance",
        ),
    ];

    for (
        quest_id,
        accept_topic,
        report_topic,
        manual_id,
        power_id,
        study_obj,
        practice_obj,
        report_obj,
    ) in lessons
    {
        let min_focus = app
            .world()
            .resource::<Powers>()
            .get(ContentId::new(power_id))
            .expect("authored power")
            .min_focus;
        assert!(
            offered_topics(&mut app, NpcId::Brannoc).contains(&accept_topic.to_owned()),
            "expected topic {accept_topic:?} to be offered"
        );
        app.world_mut()
            .resource_mut::<RecordedTransitions>()
            .0
            .clear();
        talk_and_choose(&mut app, NpcId::Brannoc, accept_topic);
        assert_eq!(quest_status(&app, quest_id), Some(QuestStatus::Active));
        assert_eq!(quest_objective(&app, quest_id), Some(study_obj));
        assert_eq!(manual_count(&app, manual_id), 1);
        let title = app
            .world()
            .resource::<QuestJournal>()
            .entries()
            .find(|(quest, _)| quest.id == QuestId::new(quest_id))
            .map(|(quest, _)| quest.title.clone())
            .expect("started lesson exists in journal");
        assert_single_transition(&app, quest_id, &title, QuestTransitionKind::Started);

        save_reload_quietly(&mut app, study_obj);
        assert_eq!(quest_objective(&app, quest_id), Some(study_obj));

        // Reading with insufficient permanent Focus refuses without consuming the manual.
        let current_focus = app
            .world()
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Focus);
        assert!(
            current_focus < min_focus,
            "expected starting Focus {current_focus} < {min_focus} for {power_id}"
        );
        read_manual_by_id(&mut app, manual_id);
        let notice = app.world().resource::<InventoryNotice>().0.as_str();
        assert!(
            notice.contains(&min_focus.to_string()),
            "expected Focus refusal mentioning {min_focus}, got {notice:?}"
        );
        assert_eq!(manual_count(&app, manual_id), 1);
        assert_eq!(quest_objective(&app, quest_id), Some(study_obj));

        // Train and confirm Focus at the abbey guest bed, then study the manual.
        raise_focus_at_abbey_bed(&mut app, min_focus);
        read_manual_by_id(&mut app, manual_id);
        app.update();
        assert_eq!(manual_count(&app, manual_id), 0);
        assert!(
            app.world()
                .actor_data::<KnownPowers>()
                .knows(ContentId::new(power_id))
        );
        assert_eq!(quest_objective(&app, quest_id), Some(practice_obj));

        save_reload_quietly(&mut app, practice_obj);
        assert_eq!(quest_objective(&app, quest_id), Some(practice_obj));

        // Cast the learned outward Power once.
        cast_power_once(&mut app, power_id);
        assert_eq!(quest_objective(&app, quest_id), Some(report_obj));

        save_reload_quietly(&mut app, report_obj);
        assert_eq!(quest_objective(&app, quest_id), Some(report_obj));

        app.world_mut()
            .resource_mut::<RecordedTransitions>()
            .0
            .clear();
        talk_and_choose(&mut app, NpcId::Brannoc, report_topic);
        assert_eq!(quest_status(&app, quest_id), Some(QuestStatus::Completed));
        assert_single_transition(&app, quest_id, &title, QuestTransitionKind::Completed);
    }
}

#[test]
fn outward_lesson_refuses_full_backpack_and_early_credits_known_power() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    talk_and_choose(&mut app, NpcId::Brannoc, "join_order");

    // Exhaust inventory entry keys so CanCarry fails cleanly.
    let saved_next_key = app.world().actor_data::<Inventory>().next_key;
    app.world_mut().actor_data_mut::<Inventory>().next_key = u32::MAX;
    let reply = talk_and_choose(&mut app, NpcId::Brannoc, "accept_frost_pulse");
    let expected = app
        .world()
        .resource::<DialogueCatalog>()
        .profile(NpcId::Brannoc)
        .expect("Brannoc dialogue profile")
        .outcome_text("accept_frost_pulse", "bag_full");
    assert_eq!(reply, expected, "expected full-pack refusal");
    assert_eq!(quest_status(&app, "outward_frost_pulse"), None);
    assert_eq!(manual_count(&app, "frost_pulse_manual"), 0);

    // Restore space and pre-teach Frost Pulse for early credit without a duplicate manual.
    app.world_mut().actor_data_mut::<Inventory>().next_key = saved_next_key;
    app.world_mut()
        .actor_data_mut::<KnownPowers>()
        .learn(ContentId::new("frost_pulse"));
    talk_and_choose(&mut app, NpcId::Brannoc, "accept_frost_pulse");
    assert_eq!(
        quest_status(&app, "outward_frost_pulse"),
        Some(QuestStatus::Active)
    );
    assert_eq!(manual_count(&app, "frost_pulse_manual"), 0);
    assert_eq!(
        quest_objective(&app, "outward_frost_pulse"),
        Some("practice_frost_pulse")
    );
}

#[test]
fn mystic_background_is_acknowledged_when_joining_via_outward_elder_without_skipping_lessons() {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    let player = app.world().player_entity();
    app.world_mut()
        .entity_mut(player)
        .insert(BackgroundId::Mystic);
    let reply = talk_and_choose(&mut app, NpcId::Brannoc, "join_order");
    let expected = app
        .world()
        .resource::<DialogueCatalog>()
        .profile(NpcId::Brannoc)
        .expect("Brannoc dialogue profile")
        .outcome_text("join_order", "join_mystic");
    assert_eq!(reply, expected, "expected Mystic flavor acknowledgment");
    assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::Novice);
    assert!(
        offered_topics(&mut app, NpcId::Brannoc).contains(&"accept_frost_pulse".to_owned()),
        "Mystic background must not skip the Novice lessons"
    );
}

#[test]
fn killing_outward_elder_fails_active_lessons_without_breaking_the_thread_and_leaves_manual_readable()
 {
    let mut app = playing_game();
    CLARA.enter(&mut app);
    talk_and_choose(&mut app, NpcId::Brannoc, "join_order");
    talk_and_choose(&mut app, NpcId::Brannoc, "accept_frost_pulse");
    assert_eq!(
        quest_status(&app, "outward_frost_pulse"),
        Some(QuestStatus::Active)
    );

    let brannoc = member(app.world_mut(), NpcId::Brannoc);
    strike_down(&mut app, brannoc);
    app.update();
    assert_eq!(
        quest_status(&app, "outward_frost_pulse"),
        Some(QuestStatus::Failed)
    );
    assert_ne!(
        app.world().resource::<Dialogue>().text(),
        Some(
            app.world()
                .resource::<DialogueCatalog>()
                .notice_text(NoticeId::QuestMainThreadBroken)
        ),
        "killing the Outward Elder must not fire THE THREAD IS BROKEN"
    );

    // The carried manual remains readable once permanent Focus qualifies.
    let min_focus = app
        .world()
        .resource::<Powers>()
        .get(ContentId::new("frost_pulse"))
        .expect("authored power")
        .min_focus;
    raise_focus_at_abbey_bed(&mut app, min_focus);
    read_manual_by_id(&mut app, "frost_pulse_manual");
    app.update();
    assert_eq!(manual_count(&app, "frost_pulse_manual"), 0);
    assert!(
        app.world()
            .actor_data::<KnownPowers>()
            .knows(ContentId::new("frost_pulse"))
    );
}
