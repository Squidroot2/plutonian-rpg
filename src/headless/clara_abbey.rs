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
        CAMP_LOCAL, CAMP_NOTE_LOCAL, HALL_LOCAL, PASS_EXIT_LOCAL, PASS_LANDING_LOCAL, PASS_MOUTH,
        PASS_RETURN,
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
    save::{EncounterId, checkpoint_origin},
    ui::sleep_allocation::{AllocationAction, AllocationControl},
};
use bevy::{ecs::system::RunSystemOnce, gltf::GltfMaterialName};

const CLARA_ABBEY_BED: ContentId = ContentId::new("clara_abbey_bed");

pub(super) const CLARA: Pass = Pass {
    area: AreaId::ClaraAbbey,
    entrance: "clara_pass_entrance",
    entrance_stand: Vec3::new(PASS_MOUTH.x, PASS_MOUTH.y, PASS_MOUTH.z - 1.2),
    arrival_local: PASS_LANDING_LOCAL,
    arrival_yaw: std::f32::consts::PI,
    exit: "clara_pass_exit",
    exit_stand_local: Vec3::new(
        PASS_EXIT_LOCAL.x,
        PASS_EXIT_LOCAL.y,
        PASS_EXIT_LOCAL.z + 1.2,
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
        let probe = area_point(world, AreaId::ClaraAbbey, Vec3::new(x, y + 2.0, z));
        ground(world, instance, probe)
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
        let floor = area_point(world, AreaId::ClaraAbbey, Vec3::new(x, y, z)).y;
        assert!((goal.y - floor).abs() < 1.0, "{name} floor is at {goal}");
        for (from, to) in [(landing, goal), (goal, landing)] {
            route(world, AreaId::ClaraAbbey, AgentSize::Humanoid, from, to);
        }
    }

    let hall_probe = area_point(app.world(), AreaId::ClaraAbbey, HALL_LOCAL + Vec3::Y * 2.0);
    sprint_route(&mut app, hall_probe);
    assert!(discovered(app.world(), abbey.id));
    assert!(!discovered(app.world(), camp.id));
    assert_eq!(
        super::inn_cellar::earned_xp(app.world()),
        start_xp + u64::from(abbey.xp)
    );
    let bed_anchor = app
        .world()
        .resource::<crate::content::Areas>()
        .bed(CLARA_ABBEY_BED)
        .expect("the guest bed is authored")
        .anchor;
    let bed_anchor = Vec3::from_array(bed_anchor);
    sprint_route(&mut app, bed_anchor + Vec3::new(-2.4, 1.4, -4.0));
    let camp_probe = area_point(
        app.world(),
        AreaId::ClaraAbbey,
        CAMP_LOCAL + Vec3::new(0.0, 2.0, -8.0),
    );
    sprint_route(&mut app, camp_probe);
    assert!(discovered(app.world(), camp.id));

    // Walk back into the abbey to check the revisit. The route probes above
    // cover the remaining ridge to the pass, where the transfer test takes over.
    let hall_probe = area_point(app.world(), AreaId::ClaraAbbey, HALL_LOCAL + Vec3::Y * 2.0);
    sprint_route(&mut app, hall_probe);
    assert_eq!(
        super::inn_cellar::earned_xp(app.world()),
        start_xp + u64::from(abbey.xp) + u64::from(camp.xp)
    );
    // The compass is checked from the pass, with both sites ahead of the player.
    let pass_landing = area_point(
        app.world(),
        AreaId::ClaraAbbey,
        PASS_LANDING_LOCAL + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05),
    );
    place_player(&mut app, pass_landing);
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
    let landing_probe = area_point(
        world,
        AreaId::ClaraAbbey,
        PASS_LANDING_LOCAL + Vec3::Y * 2.0,
    );
    let landing = ground(world, instance, landing_probe);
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
    let pass_landing = area_point(
        app.world(),
        AreaId::ClaraAbbey,
        PASS_LANDING_LOCAL + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05),
    );
    place_player(&mut app, pass_landing);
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
        if id == NpcId::Aumer {
            // Killing Master Aumer breaks the main thread and opens the notice modal,
            // which blocks pass interaction until dismissed.
            assert_eq!(
                app.world().resource::<Dialogue>().text(),
                Some(
                    app.world()
                        .resource::<DialogueCatalog>()
                        .notice_text(NoticeId::QuestMainThreadBroken)
                )
            );
            tap_key(&mut app, KeyCode::Escape, "");
            app.update();
        }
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
    let landing_probe = area_point(
        app.world(),
        AreaId::ClaraAbbey,
        PASS_LANDING_LOCAL + Vec3::Y * 2.0,
    );
    let landing = ground(app.world_mut(), instance, landing_probe);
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
    let note_pos = area_point(app.world(), AreaId::ClaraAbbey, CAMP_NOTE_LOCAL);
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

fn guest_bed_arrival(app: &App) -> Vec3 {
    checkpoint_origin(
        app.world().resource::<crate::content::Areas>(),
        CLARA_ABBEY_BED,
    )
    .expect("the guest bed is a checkpoint")
    .arrival
}

fn save_at_guest_bed(app: &mut App) {
    let arrival = guest_bed_arrival(app);
    sleep_through_menu(
        app,
        arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
}

fn confirm_focus_at_guest_bed(app: &mut App, points: u32) {
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    progress.unspent = progress.unspent.saturating_add(points);
    *app.world_mut().actor_data_mut::<CharacterProgress>() = progress;
    let arrival = guest_bed_arrival(app);
    open_allocation_at_bed(
        app,
        arrival,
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
    let arrival = guest_bed_arrival(app);
    sleep_through_menu(
        app,
        arrival,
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

    let arrival = guest_bed_arrival(app);
    open_allocation_at_bed(
        app,
        arrival,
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

    // Join The Order as a Mystic through Elder Brannoc: the Mystic branch of
    // the join reply is chosen, and the Novice lessons are still offered.
    let player = app.world().player_entity();
    app.world_mut()
        .entity_mut(player)
        .insert(BackgroundId::Mystic);
    assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::None);
    assert!(
        offered_topics(&mut app, NpcId::Brannoc).contains(&"join_order".to_owned()),
        "join_order should be offered before joining"
    );
    let reply = talk_and_choose(&mut app, NpcId::Brannoc, "join_order");
    let expected = app
        .world()
        .resource::<DialogueCatalog>()
        .profile(NpcId::Brannoc)
        .expect("Brannoc dialogue profile")
        .outcome_text("join_order", "join_mystic");
    assert_eq!(reply, expected, "expected Mystic flavor acknowledgment");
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

fn open_camp_leader_dialogue(app: &mut App) -> Entity {
    let leader = camp_member(app.world_mut(), "clara_camp_leader");
    let pose = *app.world().get::<Transform>(leader).expect("posed");
    let front =
        pose.translation - Vec3::Y * PLAYER_GROUND_OFFSET + pose.rotation * Vec3::NEG_Z * 1.3;
    place_player(app, front + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05));
    app.world_mut().resource_mut::<Orbit>().yaw =
        (front.x - pose.translation.x).atan2(front.z - pose.translation.z);
    step_until(app, 60, |world| {
        world.resource::<Nearby>().0 == Some((leader, InteractionTarget::Talk))
    });
    tap_key(app, KeyCode::KeyE, "e");
    app.update();
    assert!(app.world().resource::<Dialogue>().is_open());
    leader
}

fn click_open_topic(app: &mut App, topic: &str) {
    app.world_mut()
        .resource_mut::<Dialogue>()
        .select_topic(Some(topic.to_owned()));
    app.world_mut()
        .resource_mut::<crate::dialogue::DialogueClick>()
        .0 = Some((
        app.world().resource::<Dialogue>().revision(),
        crate::dialogue::Choice::Topic(topic.to_owned()),
    ));
    app.update();
}

fn has_fact(app: &App, fact: crate::quest::FactId) -> bool {
    app.world().resource::<QuestJournal>().has_fact(fact)
}

fn hollis_pos(app: &mut App) -> Vec3 {
    let hollis = member(app.world_mut(), NpcId::Hollis);
    app.world()
        .get::<Transform>(hollis)
        .expect("Hollis pose")
        .translation
}

fn hollis_abbey_world(app: &App) -> Vec3 {
    area_point(
        app.world(),
        AreaId::ClaraAbbey,
        crate::clara_abbey::HOLLIS_ABBEY_LOCAL,
    )
}

#[test]
fn combat_rescue_frees_hollis_who_walks_home_and_settles_across_transfer_and_reload() {
    use crate::clara_abbey::{CLARA_CAMP_DEFEATED, HOLLIS_FREED};
    use crate::crossing::village::Homebound;

    let mut app = playing_game();
    CLARA.enter(&mut app);
    let camp_pos = hollis_pos(&mut app);
    let abbey_post = hollis_abbey_world(&app);

    // Captive initially: release topic is hidden and Hollis stays put.
    assert!(!has_fact(&app, CLARA_CAMP_DEFEATED));
    assert!(!has_fact(&app, HOLLIS_FREED));
    assert!(!offered_topics(&mut app, NpcId::Hollis).contains(&"free_hollis".to_owned()));

    // Defeating only part of the squad must not unlock release.
    for id in ["clara_camp_hunter_west", "clara_camp_hunter_east"] {
        let entity = camp_member(app.world_mut(), id);
        strike_down(&mut app, entity);
    }
    app.update();
    assert!(!has_fact(&app, CLARA_CAMP_DEFEATED));
    assert!(!offered_topics(&mut app, NpcId::Hollis).contains(&"free_hollis".to_owned()));

    // Defeating the last camp member marks the camp defeated, while Hollis
    // waits at his camp anchor until spoken to and released.
    let leader = camp_member(app.world_mut(), "clara_camp_leader");
    strike_down(&mut app, leader);
    app.update();
    assert!(has_fact(&app, CLARA_CAMP_DEFEATED));
    assert!(!has_fact(&app, HOLLIS_FREED));
    assert!(hollis_pos(&mut app).xz().distance(camp_pos.xz()) < 0.5);

    // Speaking to Hollis frees him and starts his navmesh walk home.
    talk_and_choose(&mut app, NpcId::Hollis, "free_hollis");
    assert!(has_fact(&app, HOLLIS_FREED));
    let hollis = member(app.world_mut(), NpcId::Hollis);
    assert!(app.world().get::<Homebound>(hollis).is_some());

    // Keep the player out of the way so Hollis walks all the way to Clara Abbey.
    let pass_landing = area_point(
        app.world(),
        AreaId::ClaraAbbey,
        PASS_LANDING_LOCAL + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05),
    );
    place_player(&mut app, pass_landing);
    step_until(&mut app, 2_000, |world| {
        let entity = world
            .query::<(Entity, &NpcId)>()
            .iter(world)
            .find_map(|(e, &id)| (id == NpcId::Hollis).then_some(e))
            .expect("Hollis present");
        let pos = world.get::<Transform>(entity).expect("pose").translation;
        pos.xz().distance(camp_pos.xz()) > 5.0
    });
    step_until(&mut app, 20_000, |world| {
        let entity = world
            .query::<(Entity, &NpcId)>()
            .iter(world)
            .find_map(|(e, &id)| (id == NpcId::Hollis).then_some(e))
            .expect("Hollis present");
        world.get::<Homebound>(entity).is_none()
            && world
                .get::<Transform>(entity)
                .expect("pose")
                .translation
                .xz()
                .distance(abbey_post.xz())
                < 0.5
    });

    let hollis = member(app.world_mut(), NpcId::Hollis);
    let settled = app
        .world()
        .get::<Transform>(hollis)
        .expect("settled pose")
        .translation;
    let instance = instance_of(app.world_mut(), AreaId::ClaraAbbey);
    let floor = ground(app.world_mut(), instance, settled + Vec3::Y);
    assert!(floor.distance(settled) < LANDING_TOLERANCE_M);
    assert!(obstructions(app.world_mut(), hollis, settled).is_empty());

    // Transfer out and back, then save and reload: Hollis stays settled and camp stays defeated.
    CLARA.leave(&mut app);
    CLARA.enter(&mut app);
    let hollis = member(app.world_mut(), NpcId::Hollis);
    assert!(app.world().get::<Homebound>(hollis).is_none());
    assert!(hollis_pos(&mut app).xz().distance(abbey_post.xz()) < 0.5);
    assert!(has_fact(&app, CLARA_CAMP_DEFEATED));
    assert!(has_fact(&app, HOLLIS_FREED));
    for id in [
        "clara_camp_leader",
        "clara_camp_hunter_west",
        "clara_camp_hunter_east",
    ] {
        let entity = camp_member(app.world_mut(), id);
        assert!(app.world().get::<Dead>(entity).is_some(), "{id} stays dead");
    }

    CLARA.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    reload(&mut app);
    let hollis = member(app.world_mut(), NpcId::Hollis);
    assert!(app.world().get::<Homebound>(hollis).is_none());
    assert!(hollis_pos(&mut app).xz().distance(abbey_post.xz()) < 0.5);
    assert!(has_fact(&app, CLARA_CAMP_DEFEATED));
    assert!(has_fact(&app, HOLLIS_FREED));
    for id in [
        "clara_camp_leader",
        "clara_camp_hunter_west",
        "clara_camp_hunter_east",
    ] {
        let entity = camp_member(app.world_mut(), id);
        assert!(app.world().get::<Dead>(entity).is_some(), "{id} stays dead");
    }
}

#[test]
fn high_charm_persuasion_frees_hollis_peacefully_and_settles_across_transfer_and_reload() {
    use crate::clara_abbey::{CLARA_CAMP_PERSUADED, HOLLIS_FREED};
    use crate::crossing::village::Homebound;

    let mut app = playing_game();
    CLARA.enter(&mut app);
    let camp_pos = hollis_pos(&mut app);
    let abbey_post = hollis_abbey_world(&app);
    let min_charm = app
        .world()
        .resource::<DialogueCatalog>()
        .profile(NpcId::new("clara_camp_leader"))
        .expect("camp leader dialogue profile")
        .topic("persuade_release")
        .expect("persuasion topic")
        .min_charm
        .expect("persuasion topic requires Charm");
    let starting_charm = app
        .world()
        .actor_data::<AttributeRanks>()
        .rank(AttributeId::Charm);
    assert!(
        starting_charm < min_charm,
        "starting Charm {starting_charm} must be below persuasion threshold {min_charm}"
    );

    // Low Charm cannot select the persuasion option.
    open_camp_leader_dialogue(&mut app);
    click_open_topic(&mut app, "persuade_release");
    assert!(!has_fact(&app, CLARA_CAMP_PERSUADED));
    assert!(!has_fact(&app, HOLLIS_FREED));
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP)
    );
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();

    // High Charm frees Hollis peacefully without raising camp hostility.
    let updated = app
        .world()
        .actor_data::<AttributeRanks>()
        .clone()
        .with_rank(AttributeId::Charm, min_charm);
    *app.world_mut().actor_data_mut::<AttributeRanks>() = updated;
    open_camp_leader_dialogue(&mut app);
    click_open_topic(&mut app, "persuade_release");
    assert!(has_fact(&app, CLARA_CAMP_PERSUADED));
    assert!(has_fact(&app, HOLLIS_FREED));
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP),
        "persuasion must keep the camp non-hostile"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();

    // Post-persuasion leader dialogue replaces the confrontation options.
    open_camp_leader_dialogue(&mut app);
    let mut leader_topics = Vec::new();
    for _ in 0..16 {
        let Some(current) = app
            .world()
            .resource::<Dialogue>()
            .selected_topic()
            .map(str::to_owned)
        else {
            break;
        };
        if leader_topics.contains(&current) {
            break;
        }
        leader_topics.push(current);
        tap_key(&mut app, KeyCode::ArrowDown, "");
        app.update();
    }
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();
    assert!(leader_topics.contains(&"after_persuasion".to_owned()));
    assert!(!leader_topics.contains(&"persuade_release".to_owned()));
    assert!(!leader_topics.contains(&"refuse_to_leave".to_owned()));

    // Wait until Hollis is mid-route (well away from both camp and abbey).
    step_until(&mut app, 2_000, |world| {
        let entity = world
            .query::<(Entity, &NpcId)>()
            .iter(world)
            .find_map(|(e, &id)| (id == NpcId::Hollis).then_some(e))
            .expect("Hollis present");
        let pos = world.get::<Transform>(entity).expect("pose").translation;
        world.get::<Homebound>(entity).is_some()
            && pos.xz().distance(camp_pos.xz()) > 3.0
            && pos.xz().distance(abbey_post.xz()) > 10.0
    });

    // Leaving Clara Abbey while Hollis is alive and returning settles him at his abbey post.
    CLARA.leave(&mut app);
    CLARA.enter(&mut app);
    let hollis = member(app.world_mut(), NpcId::Hollis);
    assert!(app.world().get::<Homebound>(hollis).is_none());
    assert!(hollis_pos(&mut app).xz().distance(abbey_post.xz()) < 0.5);
    assert!(has_fact(&app, CLARA_CAMP_PERSUADED));
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP)
    );
    for id in [
        "clara_camp_leader",
        "clara_camp_hunter_west",
        "clara_camp_hunter_east",
    ] {
        let entity = camp_member(app.world_mut(), id);
        assert!(
            app.world().get::<Dead>(entity).is_none(),
            "{id} stays alive"
        );
    }

    // Camp remains peacefully resolved after checkpoint save and reload.
    CLARA.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    reload(&mut app);
    let hollis = member(app.world_mut(), NpcId::Hollis);
    assert!(app.world().get::<Homebound>(hollis).is_none());
    assert!(hollis_pos(&mut app).xz().distance(abbey_post.xz()) < 0.5);
    assert!(has_fact(&app, CLARA_CAMP_PERSUADED));
    assert!(has_fact(&app, HOLLIS_FREED));
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(HUNTING_CAMP_GROUP)
    );
    for id in [
        "clara_camp_leader",
        "clara_camp_hunter_west",
        "clara_camp_hunter_east",
    ] {
        let entity = camp_member(app.world_mut(), id);
        assert!(
            app.world().get::<Dead>(entity).is_none(),
            "{id} stays alive"
        );
    }
}

#[test]
fn hollis_death_at_camp_or_en_route_persists_without_corrupting_camp_or_abbey() {
    use crate::clara_abbey::{CLARA_CAMP_PERSUADED, HOLLIS_FREED};
    use crate::crossing::village::Homebound;

    for case in ["at_camp", "en_route"] {
        let mut app = playing_game();
        CLARA.enter(&mut app);
        let camp_pos = hollis_pos(&mut app);
        let abbey_post = hollis_abbey_world(&app);

        if case == "en_route" {
            let min_charm = app
                .world()
                .resource::<DialogueCatalog>()
                .profile(NpcId::new("clara_camp_leader"))
                .expect("camp leader dialogue profile")
                .topic("persuade_release")
                .expect("persuasion topic")
                .min_charm
                .expect("persuasion topic requires Charm");
            let updated = app
                .world()
                .actor_data::<AttributeRanks>()
                .clone()
                .with_rank(AttributeId::Charm, min_charm);
            *app.world_mut().actor_data_mut::<AttributeRanks>() = updated;
            open_camp_leader_dialogue(&mut app);
            click_open_topic(&mut app, "persuade_release");
            tap_key(&mut app, KeyCode::Escape, "");
            app.update();
            step_until(&mut app, 2_000, |world| {
                let entity = world
                    .query::<(Entity, &NpcId)>()
                    .iter(world)
                    .find_map(|(e, &id)| (id == NpcId::Hollis).then_some(e))
                    .expect("Hollis present");
                let pos = world.get::<Transform>(entity).expect("pose").translation;
                world.get::<Homebound>(entity).is_some()
                    && pos.xz().distance(camp_pos.xz()) > 3.0
                    && pos.xz().distance(abbey_post.xz()) > 10.0
            });
        }

        let hollis = member(app.world_mut(), NpcId::Hollis);
        strike_down(&mut app, hollis);
        app.update();
        let corpse_pos = hollis_pos(&mut app);
        assert!(is_dead(&mut app, NpcId::Hollis), "{case}: dead now");
        assert!(
            corpse_pos.xz().distance(abbey_post.xz()) > 10.0,
            "{case}: corpse is not at abbey"
        );

        // Camp death hides captive/release options on the leader.
        if case == "at_camp" {
            open_camp_leader_dialogue(&mut app);
            click_open_topic(&mut app, "persuade_release");
            assert!(!has_fact(&app, CLARA_CAMP_PERSUADED));
            assert!(!has_fact(&app, HOLLIS_FREED));
            tap_key(&mut app, KeyCode::Escape, "");
            app.update();
        }

        // Death persists at the corpse location across Area transfer and reload.
        CLARA.leave(&mut app);
        CLARA.enter(&mut app);
        let hollis = member(app.world_mut(), NpcId::Hollis);
        assert!(
            is_dead(&mut app, NpcId::Hollis),
            "{case}: dead after transfer"
        );
        assert!(app.world().get::<Homebound>(hollis).is_none());
        assert!(
            hollis_pos(&mut app).xz().distance(corpse_pos.xz()) < 0.5,
            "{case}: corpse stays put after transfer"
        );

        CLARA.sleep(&mut app, SleepMenuChoice::SleepAndSave);
        reload(&mut app);
        let hollis = member(app.world_mut(), NpcId::Hollis);
        assert!(
            is_dead(&mut app, NpcId::Hollis),
            "{case}: dead after reload"
        );
        assert!(app.world().get::<Homebound>(hollis).is_none());
        assert!(
            hollis_pos(&mut app).xz().distance(corpse_pos.xz()) < 0.5,
            "{case}: corpse stays put after reload"
        );
        assert_eq!(
            has_fact(&app, CLARA_CAMP_PERSUADED),
            case == "en_route",
            "{case}: camp resolution preserved"
        );
        assert!(
            !app.world()
                .resource::<Hostility>()
                .is_hostile(HUNTING_CAMP_GROUP),
            "{case}: camp hostility uncorrupted"
        );
    }
}

fn assert_no_mine_spoiler(text: &str, context: &str) {
    let lower = text.to_ascii_lowercase();
    assert!(
        !lower.contains("methane") && !lower.contains("mine"),
        "{context} must not name the methane mine: {text:?}"
    );
}

fn stage_auditor_at_inn_after_debrief(app: &mut App) {
    let overlook = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|place| place.id.as_str() == "overlook")
        .expect("overlook location");
    let overlook = Vec3::from_array(
        overlook
            .position_world(app.world().resource::<crate::content::Areas>())
            .expect("overlook center"),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
    place_player(app, overlook + Vec3::Y * PLAYER_GROUND_OFFSET);
    step_until(app, 600, |world| {
        world.resource::<Dialogue>().selected_topic() == Some(crate::quest::AUDITOR_MEETING.key())
    });
    choose_open_topic(app, "auditor_meeting");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(crate::quest::AUDITOR_MEETING)
    );
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .sync_discovered_locations([ContentId::new("inn")]);
    sleep_through_menu(
        app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    step_until(app, 120, |world| {
        world
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("debriefed_auditor"))
    });
    talk_and_choose(app, NpcId::Auditor, "inn_debrief");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(crate::quest::INN_DEBRIEF)
    );
}

fn save_at_inn_or_tent_and_reload(app: &mut App) {
    sleep_through_menu(
        app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    reload(app);
    wait_for_playing(app);
}

fn rescue_hollis_at_camp(app: &mut App, mode: &str) {
    match mode {
        "combat" => {
            for id in [
                "clara_camp_leader",
                "clara_camp_hunter_west",
                "clara_camp_hunter_east",
            ] {
                let entity = camp_member(app.world_mut(), id);
                strike_down(app, entity);
            }
            app.update();
            assert!(has_fact(app, crate::clara_abbey::CLARA_CAMP_DEFEATED));
            talk_and_choose(app, NpcId::Hollis, "free_hollis");
        }
        "charm" => {
            let min_charm = app
                .world()
                .resource::<DialogueCatalog>()
                .profile(NpcId::new("clara_camp_leader"))
                .expect("camp leader dialogue profile")
                .topic("persuade_release")
                .expect("persuasion topic")
                .min_charm
                .expect("persuasion topic requires Charm");
            let updated = app
                .world()
                .actor_data::<AttributeRanks>()
                .clone()
                .with_rank(AttributeId::Charm, min_charm);
            *app.world_mut().actor_data_mut::<AttributeRanks>() = updated;
            open_camp_leader_dialogue(app);
            click_open_topic(app, "persuade_release");
            tap_key(app, KeyCode::Escape, "");
            app.update();
            assert!(has_fact(app, crate::clara_abbey::CLARA_CAMP_PERSUADED));
        }
        other => panic!("unexpected rescue mode {other}"),
    }
    assert!(has_fact(app, crate::clara_abbey::HOLLIS_FREED));
}

fn quest_directions(app: &App, quest_id: &str) -> String {
    let journal = app.world().resource::<QuestJournal>();
    let id = QuestId::new(quest_id);
    let current = journal.current_objective(id).expect("active objective");
    let (quest, _) = journal
        .entries()
        .find(|(quest, _)| quest.id == id)
        .expect("quest in journal");
    quest
        .objectives
        .iter()
        .find(|objective| objective.id == current)
        .expect("current objective definition")
        .directions
        .clone()
}

fn read_all_fellow_field_notes(app: &mut App) {
    let catalog = crate::dialogue::test_catalog();
    for &(local, _label, notice) in crate::clara_abbey::FELLOW_FIELD_NOTES {
        let entity = app
            .world_mut()
            .query::<(Entity, &ReadableNotice)>()
            .iter(app.world())
            .find_map(|(entity, item)| (item.notice == notice).then_some(entity))
            .unwrap_or_else(|| panic!("field note {notice:?} spawned"));
        let pos = area_point(app.world(), AreaId::ClaraAbbey, local);
        place_player(app, pos + Vec3::new(0.0, PLAYER_GROUND_OFFSET + 0.05, -0.9));
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        app.update();
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((entity, InteractionTarget::Read)),
            "{notice:?} must be readable on its trail stand"
        );
        tap_key(app, KeyCode::KeyE, "e");
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some(catalog.notice_text(notice)),
            "{notice:?} opens its authored text"
        );
        tap_key(app, KeyCode::Escape, "");
        app.update();
    }
}

fn report_and_assert_reward(app: &mut App, speaker: NpcId, topic: &str, quest_id: &str) {
    let xp_before = super::inn_cellar::earned_xp(app.world());
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(QuestId::new(quest_id))
        .unwrap_or_else(|| panic!("{quest_id} reward"));
    talk_and_choose(app, speaker, topic);
    app.update();
    assert_eq!(quest_status(app, quest_id), Some(QuestStatus::Completed));
    assert_eq!(
        super::inn_cellar::earned_xp(app.world()),
        xp_before + reward,
        "{quest_id} completion XP"
    );
}

#[test]
fn living_fellow_main_quest_plays_from_inn_debrief_through_auditor_debrief() {
    for mode in ["combat", "charm"] {
        let mut app = playing_game();
        stage_auditor_at_inn_after_debrief(&mut app);

        assert_eq!(
            quest_status(&app, "to_clara_abbey"),
            Some(QuestStatus::Active),
            "{mode}"
        );
        assert_eq!(
            quest_objective(&app, "to_clara_abbey"),
            Some("ask_auditor_next"),
            "{mode}"
        );
        talk_and_choose(&mut app, NpcId::Auditor, "clara_abbey_lead");
        assert_eq!(
            quest_objective(&app, "to_clara_abbey"),
            Some("meet_aumer"),
            "{mode}"
        );
        save_at_inn_or_tent_and_reload(&mut app);
        assert_eq!(
            quest_objective(&app, "to_clara_abbey"),
            Some("meet_aumer"),
            "{mode}"
        );

        CLARA.enter(&mut app);
        if mode == "combat" {
            read_all_fellow_field_notes(&mut app);
        }

        // Open to every build without raising Focus or joining The Order.
        assert_eq!(app.world().actor_data::<OrderRank>(), &OrderRank::None);
        talk_and_choose(&mut app, NpcId::Aumer, "missing_fellow");
        assert_eq!(
            quest_status(&app, "to_clara_abbey"),
            Some(QuestStatus::Completed),
            "{mode}"
        );
        assert_eq!(
            quest_objective(&app, "missing_fellow"),
            Some("follow_trail"),
            "{mode}"
        );
        save_and_reload_at_abbey(&mut app);
        assert_eq!(
            quest_objective(&app, "missing_fellow"),
            Some("follow_trail"),
            "{mode}"
        );

        rescue_hollis_at_camp(&mut app, mode);
        app.update();
        assert_eq!(
            quest_objective(&app, "missing_fellow"),
            Some("hear_hollis"),
            "{mode}"
        );
        assert_eq!(quest_status(&app, "track_the_clan"), None, "{mode}");
        save_and_reload_at_abbey(&mut app);
        assert_eq!(
            quest_objective(&app, "missing_fellow"),
            Some("hear_hollis"),
            "{mode}"
        );

        let hollis_reply = talk_and_choose(&mut app, NpcId::Hollis, "clan_overheard");
        assert!(
            hollis_reply.to_ascii_lowercase().contains("methane mine"),
            "{mode}: Hollis names the methane mine: {hollis_reply:?}"
        );
        assert_eq!(
            quest_objective(&app, "missing_fellow"),
            Some("report_master"),
            "{mode}"
        );
        assert_eq!(quest_status(&app, "track_the_clan"), None, "{mode}");
        save_and_reload_at_abbey(&mut app);
        assert_eq!(
            quest_objective(&app, "missing_fellow"),
            Some("report_master"),
            "{mode}"
        );

        report_and_assert_reward(
            &mut app,
            NpcId::Aumer,
            "report_missing_fellow",
            "missing_fellow",
        );
        assert_eq!(
            quest_objective(&app, "track_the_clan"),
            Some("find_methane_mine"),
            "{mode}"
        );
        assert!(
            quest_directions(&app, "track_the_clan")
                .to_ascii_lowercase()
                .contains("methane mine"),
            "{mode}: living branch names the methane mine in journal directions"
        );
        assert_eq!(
            quest_objective(&app, "clara_abbey_debrief"),
            Some("report_to_auditor"),
            "{mode}"
        );
        save_and_reload_at_abbey(&mut app);
        assert_eq!(
            quest_objective(&app, "track_the_clan"),
            Some("find_methane_mine"),
            "{mode}"
        );
        assert_eq!(
            quest_objective(&app, "clara_abbey_debrief"),
            Some("report_to_auditor"),
            "{mode}"
        );

        CLARA.leave(&mut app);
        assert!(
            offered_topics(&mut app, NpcId::Auditor).contains(&"clara_abbey_debrief".to_owned()),
            "{mode}"
        );
        report_and_assert_reward(
            &mut app,
            NpcId::Auditor,
            "clara_abbey_debrief",
            "clara_abbey_debrief",
        );
        save_at_inn_or_tent_and_reload(&mut app);
        assert_eq!(
            quest_status(&app, "clara_abbey_debrief"),
            Some(QuestStatus::Completed),
            "{mode}"
        );
        assert_eq!(
            quest_objective(&app, "track_the_clan"),
            Some("find_methane_mine"),
            "{mode}"
        );
    }
}

#[test]
fn dead_fellow_main_quest_completes_somberly_with_reduced_direction_and_auditor_debrief() {
    let mut app = playing_game();
    stage_auditor_at_inn_after_debrief(&mut app);
    talk_and_choose(&mut app, NpcId::Auditor, "clara_abbey_lead");
    CLARA.enter(&mut app);
    talk_and_choose(&mut app, NpcId::Aumer, "missing_fellow");

    let broken_text = app
        .world()
        .resource::<DialogueCatalog>()
        .notice_text(NoticeId::QuestMainThreadBroken)
        .to_owned();
    let hollis = member(app.world_mut(), NpcId::Hollis);
    strike_down(&mut app, hollis);
    app.update();

    assert_ne!(
        app.world().resource::<Dialogue>().text(),
        Some(broken_text.as_str()),
        "Hollis's death must not break the main thread"
    );
    assert_eq!(
        quest_status(&app, "missing_fellow"),
        Some(QuestStatus::Active)
    );
    assert_eq!(
        quest_objective(&app, "missing_fellow"),
        Some("report_master")
    );
    assert_eq!(
        quest_status(&app, "track_the_clan"),
        None,
        "follow-on quest must wait until returning to Master Aumer"
    );
    save_and_reload_at_abbey(&mut app);
    assert_eq!(
        quest_objective(&app, "missing_fellow"),
        Some("report_master")
    );
    assert_eq!(quest_status(&app, "track_the_clan"), None);

    let master_reply = talk_and_choose(&mut app, NpcId::Aumer, "report_missing_fellow");
    app.update();
    assert_no_mine_spoiler(&master_reply, "dead-Fellow Master reply");
    assert_eq!(
        quest_status(&app, "missing_fellow"),
        Some(QuestStatus::Completed)
    );
    assert_eq!(
        quest_status(&app, "track_the_clan"),
        Some(QuestStatus::Active)
    );
    assert_eq!(
        quest_objective(&app, "track_the_clan"),
        Some("search_for_clan")
    );
    let (track_def, _) = app
        .world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == QuestId::new("track_the_clan"))
        .expect("track_the_clan active");
    assert_no_mine_spoiler(&track_def.title, "track_the_clan title");
    assert_no_mine_spoiler(&track_def.summary, "track_the_clan summary");
    assert_no_mine_spoiler(
        &quest_directions(&app, "track_the_clan"),
        "dead-branch directions",
    );

    save_and_reload_at_abbey(&mut app);
    assert_eq!(
        quest_objective(&app, "track_the_clan"),
        Some("search_for_clan")
    );
    assert_eq!(
        quest_objective(&app, "clara_abbey_debrief"),
        Some("report_to_auditor")
    );

    CLARA.leave(&mut app);
    let debrief_reply = talk_and_choose(&mut app, NpcId::Auditor, "clara_abbey_debrief");
    assert_no_mine_spoiler(&debrief_reply, "dead-Fellow auditor debrief");
    assert_eq!(
        quest_status(&app, "clara_abbey_debrief"),
        Some(QuestStatus::Completed)
    );
}

#[test]
fn early_clara_abbey_discovery_and_rescue_or_death_credit_cleanly() {
    for case in ["early_rescue", "early_death"] {
        let mut app = playing_game();
        assert_eq!(quest_status(&app, "to_clara_abbey"), None);
        assert_eq!(quest_status(&app, "missing_fellow"), None);
        CLARA.enter(&mut app);

        let broken_text = app
            .world()
            .resource::<DialogueCatalog>()
            .notice_text(NoticeId::QuestMainThreadBroken)
            .to_owned();
        if case == "early_rescue" {
            rescue_hollis_at_camp(&mut app, "combat");
            talk_and_choose(&mut app, NpcId::Hollis, "clan_overheard");
        } else {
            let hollis = member(app.world_mut(), NpcId::Hollis);
            strike_down(&mut app, hollis);
            app.update();
            assert_ne!(
                app.world().resource::<Dialogue>().text(),
                Some(broken_text.as_str()),
                "{case}: Hollis is non-critical"
            );
        }

        // Neither outcome launches quests before speaking to Master Aumer.
        assert_eq!(quest_status(&app, "missing_fellow"), None, "{case}");
        assert_eq!(quest_status(&app, "track_the_clan"), None, "{case}");

        // Reporting directly to Aumer grants early credit and completes cleanly.
        assert!(
            offered_topics(&mut app, NpcId::Aumer).contains(&"report_missing_fellow".to_owned()),
            "{case}"
        );
        let reply = talk_and_choose(&mut app, NpcId::Aumer, "report_missing_fellow");
        app.update();
        assert_eq!(
            quest_status(&app, "missing_fellow"),
            Some(QuestStatus::Completed),
            "{case}"
        );
        let expected_branch = if case == "early_rescue" {
            "find_methane_mine"
        } else {
            assert_no_mine_spoiler(&reply, "early-death Master reply");
            "search_for_clan"
        };
        assert_eq!(
            quest_objective(&app, "track_the_clan"),
            Some(expected_branch),
            "{case}"
        );
        assert_eq!(
            quest_status(&app, "clara_abbey_debrief"),
            Some(QuestStatus::Active),
            "{case}"
        );
    }
}

#[test]
fn killing_aumer_or_auditor_fails_active_main_quest_and_breaks_the_thread() {
    for target in [NpcId::Aumer, NpcId::Auditor] {
        let mut app = playing_game();
        stage_auditor_at_inn_after_debrief(&mut app);
        talk_and_choose(&mut app, NpcId::Auditor, "clara_abbey_lead");
        let broken_text = app
            .world()
            .resource::<DialogueCatalog>()
            .notice_text(NoticeId::QuestMainThreadBroken)
            .to_owned();

        let watched_quest = if target == NpcId::Aumer {
            CLARA.enter(&mut app);
            talk_and_choose(&mut app, NpcId::Aumer, "missing_fellow");
            let entity = member(app.world_mut(), NpcId::Aumer);
            strike_down(&mut app, entity);
            "missing_fellow"
        } else {
            let entity = member(app.world_mut(), NpcId::Auditor);
            strike_down(&mut app, entity);
            "to_clara_abbey"
        };
        app.update();
        assert_eq!(
            quest_status(&app, watched_quest),
            Some(QuestStatus::Failed),
            "{target:?}"
        );
        assert_eq!(
            app.world().resource::<Dialogue>().text(),
            Some(broken_text.as_str()),
            "{target:?} death must trigger THE THREAD IS BROKEN"
        );
    }
}
