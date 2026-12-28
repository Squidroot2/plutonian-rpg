//! The pass beyond the Crossing Inn, the walk to Clara Abbey and the Clan
//! camp, and the travelers' guest bed.

use super::{
    crossing::{capsule_radius_m, descendants},
    navigation::{ground, instance_of, route},
    *,
};
use crate::{
    camera::Orbit,
    clara_abbey::{
        CAMP_LOCAL, GUEST_BED_LOCAL, HALL_LOCAL, ORIGIN, PASS_EXIT_LOCAL, PASS_LANDING_LOCAL,
        PASS_MOUTH, PASS_RETURN,
    },
    content::{ContentId, NpcId, ROBE_WEAVE_MATERIAL},
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    experience::DiscoveredLocations,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu},
    interaction::{InteractionTarget, Nearby},
    navigation::AgentSize,
    npc_flight::FleeState,
    player::{PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M},
    player_menu::{MenuTab, PlayerMenu},
    save::{CLARA_ABBEY_BED, RespawnClock, STARTING_TENT_BED, SaveSlot, checkpoint_origin},
    ui::{
        compass::CompassPin,
        map_ui::{MapSheet, SheetLink, SheetList},
    },
    world::{AreaInstance, AreaMember},
};
use bevy::{ecs::system::RunSystemOnce, gltf::GltfMaterialName, input::ButtonState};

const LANDING_TOLERANCE_M: f32 = 0.15;

fn assert_landed(app: &App, area: AreaId, expected: Vec3, yaw: f32) {
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, area);
    assert_eq!(world.resource::<Orbit>().yaw, yaw);
    let landing = world.actor_data::<Transform>().translation;
    assert!(
        landing.distance(expected + Vec3::Y * PLAYER_GROUND_OFFSET) < LANDING_TOLERANCE_M,
        "{area:?} landing {landing} must match {expected}"
    );
}

/// Stand at a pass mouth and take it with the interact key.
fn take_pass(app: &mut App, stand: Vec3, expected: ShippedMouth) {
    place_player(app, stand + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05));
    let world = app.world_mut();
    let entity = portal_entity(world, expected);
    assert!(
        world.get::<PortalMouth>(entity).is_some(),
        "the pass mouth is a generic PortalMouth fixture"
    );
    assert_eq!(
        world.resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            expected.key
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
}

fn enter_high_ice(app: &mut App) {
    let doorstep = PASS_MOUTH + Vec3::NEG_Z * 1.2;
    take_pass(app, doorstep, ShippedMouth::CLARA_PASS_ENTRANCE);
    wait_for_transfer(app, AreaId::ClaraAbbey);
}

fn leave_high_ice(app: &mut App) {
    let doorstep = ORIGIN + PASS_EXIT_LOCAL + Vec3::Z * 1.2;
    take_pass(app, doorstep, ShippedMouth::CLARA_PASS_EXIT);
}

fn assert_notice(app: &App, notice: NoticeId) {
    let world = app.world();
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(world.resource::<DialogueCatalog>().notice_text(notice))
    );
}

/// Block `landing` in `area` as soon as its next build starts.
fn block_next_landing(app: &mut App, area: AreaId, landing: Vec3) -> Entity {
    let mut building = None;
    step_until(app, 200, |world| {
        building = world
            .query::<(Entity, &AreaInstance)>()
            .iter(world)
            .find_map(|(entity, instance)| (instance.area == area).then_some(entity));
        building.is_some()
    });
    app.world_mut()
        .spawn((
            AreaMember(building.expect("the destination build started")),
            RigidBody::Static,
            Collider::cuboid(1.0, 3.0, 1.0),
            Transform::from_translation(landing + Vec3::Y * 1.5),
        ))
        .id()
}

#[test]
fn the_pass_carries_the_player_both_ways_and_rolls_back_an_obstructed_landing() {
    use std::f32::consts::PI;
    let mut app = playing_game();
    let arrival = ORIGIN + PASS_LANDING_LOCAL;
    for _ in 0..2 {
        enter_high_ice(&mut app);
        assert_landed(&app, AreaId::ClaraAbbey, arrival, PI);
        leave_high_ice(&mut app);
        wait_for_transfer(&mut app, AreaId::NivalisBasin);
        assert_landed(&app, AreaId::NivalisBasin, PASS_RETURN, 0.0);
    }

    // Outward: the destination is torn down and Nivalis Basin comes back.
    let doorstep = PASS_MOUTH + Vec3::NEG_Z * 1.2;
    take_pass(&mut app, doorstep, ShippedMouth::CLARA_PASS_ENTRANCE);
    let departure = app.world().actor_data::<Transform>().translation;
    let blocker = block_next_landing(&mut app, AreaId::ClaraAbbey, arrival);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert!(app.world().get_entity(blocker).is_err());
    let returned = app.world().actor_data::<Transform>().translation;
    assert!(returned.distance(departure) < LANDING_TOLERANCE_M);
    assert_notice(&app, NoticeId::ClaraPassObstructed);
    tap_key(&mut app, KeyCode::KeyE, "e");

    // Homeward: the same, from the far side.
    enter_high_ice(&mut app);
    leave_high_ice(&mut app);
    let departure = app.world().actor_data::<Transform>().translation;
    block_next_landing(&mut app, AreaId::NivalisBasin, PASS_RETURN);
    wait_for_transfer(&mut app, AreaId::ClaraAbbey);
    let returned = app.world().actor_data::<Transform>().translation;
    assert!(returned.distance(departure) < LANDING_TOLERANCE_M);
    assert_notice(&app, NoticeId::ClaraPassObstructed);
    tap_key(&mut app, KeyCode::KeyE, "e");

    // A fall outside the map returns to where the player entered Clara
    // Abbey, not across the map at Nivalis.
    app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(&mut app, 200, |world| {
        world.actor_data::<Player>().area == AreaId::ClaraAbbey
            && world.actor_data::<Player>().grounded
            && !world.resource::<crate::world::transfer::Transfer>().busy()
            && world
                .actor_data::<Transform>()
                .translation
                .xz()
                .distance((ORIGIN + PASS_LANDING_LOCAL).xz())
                < LANDING_TOLERANCE_M
    });
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::ClaraAbbey);
    let landing = world.actor_data::<Transform>().translation;
    assert!(landing.xz().distance((ORIGIN + PASS_LANDING_LOCAL).xz()) < LANDING_TOLERANCE_M);
}

/// Sprint a navigation route the way a player would, so a snag on any
/// threshold, slope, or prop along it fails the walk.
fn sprint_route(app: &mut App, goal: Vec3) {
    let world = app.world_mut();
    let instance = instance_of(world, AreaId::ClaraAbbey);
    let from = world.actor_data::<Transform>().translation;
    let start = ground(world, instance, from);
    let goal = ground(world, instance, goal);
    let walk = route(world, AreaId::ClaraAbbey, AgentSize::Humanoid, start, goal);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        queue_key(app, KeyCode::KeyW, "w", state);
        queue_key(app, KeyCode::ShiftLeft, "", state);
        if state == ButtonState::Pressed {
            for leg in walk.windows(2) {
                // Long legs are split so each stays inside the waypoint budget.
                let steps = (leg[0].distance(leg[1]) / 20.0).ceil().max(1.0);
                let mut step = 1.0;
                while step <= steps {
                    let waypoint = leg[0].lerp(leg[1], step / steps);
                    sprint_to_waypoint(app, waypoint.xz(), 0.5, ORIGIN.y);
                    step += 1.0;
                }
            }
        }
    }
    step_until(app, 100, |world| world.actor_data::<Player>().grounded);
}

fn pins(world: &mut World) -> Vec<ContentId> {
    world
        .query::<&CompassPin>()
        .iter(world)
        .map(|pin| pin.0)
        .collect()
}

#[test]
fn the_ridge_abbey_and_camp_are_one_walk_that_discovers_each_place_once() {
    let mut app = playing_game();
    enter_high_ice(&mut app);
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
    leave_high_ice(&mut app);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    let pinned = pins(app.world_mut());
    assert!(!pinned.contains(&abbey.id) && !pinned.contains(&camp.id));
}

fn reload(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world.actor_data::<Player>().grounded
    });
}

/// Open the map and read the sheet on show, the sheets listed,
/// and the neighbors marked on the sheet.
fn read_map(app: &mut App) -> (AreaId, Vec<AreaId>, Vec<AreaId>) {
    let world = app.world_mut();
    // Headless apps run no UI layout, so give the sheet room to draw.
    world
        .query_filtered::<&mut ComputedNode, With<MapSheet>>()
        .single_mut(world)
        .expect("one map sheet")
        .set_if_neq(ComputedNode {
            size: Vec2::new(640.0, 400.0),
            inverse_scale_factor: 1.0,
            ..default()
        });
    world.resource_mut::<PlayerMenu>().show(MenuTab::Map);
    app.update();
    let world = app.world_mut();
    let (sheet, shown) = world
        .query::<(Entity, &MapSheet)>()
        .single(world)
        .map(|(entity, sheet)| (entity, sheet.0))
        .expect("one map sheet");
    let list = world
        .query_filtered::<Entity, With<SheetList>>()
        .single(world)
        .expect("one sheet list");
    let [listed, marked] = [list, sheet].map(|root| {
        descendants(world, root)
            .into_iter()
            .filter_map(|entity| world.get::<SheetLink>(entity).map(|link| link.0))
            .collect()
    });
    world.resource_mut::<PlayerMenu>().hide();
    app.update();
    (shown, listed, marked)
}

#[test]
fn entering_the_high_ice_charts_it_until_an_earlier_checkpoint_loads() {
    let mut app = playing_game();
    let nivalis_only = (AreaId::NivalisBasin, vec![AreaId::NivalisBasin], vec![]);
    assert_eq!(read_map(&mut app), nivalis_only);
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        STARTING_TENT_BED.as_str(),
        SleepMenuChoice::SleepAndSave,
    );
    enter_high_ice(&mut app);
    let both = vec![AreaId::NivalisBasin, AreaId::ClaraAbbey];
    assert_eq!(
        read_map(&mut app),
        (AreaId::ClaraAbbey, both.clone(), vec![AreaId::NivalisBasin])
    );
    leave_high_ice(&mut app);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert_eq!(
        read_map(&mut app),
        (AreaId::NivalisBasin, both, vec![AreaId::ClaraAbbey])
    );
    reload(&mut app);
    assert_eq!(read_map(&mut app), nivalis_only);
}

fn assert_beside_guest_bed(app: &App) {
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, AreaId::ClaraAbbey);
    let position = world.actor_data::<Transform>().translation;
    assert!(position.xz().distance(origin.arrival.xz()) < 0.1);
}

#[test]
fn the_guest_bed_saves_on_arrival_and_recovers_the_player_in_the_abbey() {
    let mut app = playing_game();
    // Hospitality asks for no favor, and survives the inn keeper's death.
    let world = app.world_mut();
    let keeper = world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == NpcId::Innkeeper).then_some(entity))
        .expect("shipped innkeeper");
    strike_down(&mut app, keeper);
    enter_high_ice(&mut app);
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    sleep_through_menu(
        &mut app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
    let day = app.world().resource::<RespawnClock>().day();
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let mut slot = SaveSlot::open(Some(directory.clone()));
    assert!(slot.load_into(
        0,
        &mut app.world_mut().resource_mut::<RunSave>(),
        crate::content::SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: crate::content::test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        },
    ));

    reload(&mut app);
    assert_resident(app.world_mut(), AreaId::ClaraAbbey);
    let assets = app.world().resource::<crate::loading::GameAssets>();
    assert!(assets.area_scenes(AreaId::ClaraAbbey).is_some());
    assert_eq!(
        assets.surface_terrain().count(),
        0,
        "reload releases the previous Nivalis Basin"
    );
    assert_beside_guest_bed(&app);

    let player = app.world().player_entity();
    strike_down(&mut app, player);
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    reload(&mut app);
    assert_beside_guest_bed(&app);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);

    // The way out still works from a run that never built the Nivalis Basin.
    leave_high_ice(&mut app);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    std::fs::remove_dir_all(directory).expect("remove test saves");
}

#[test]
fn fall_after_loading_at_the_guest_bed_returns_to_the_bed() {
    let mut app = playing_game();
    enter_high_ice(&mut app);
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    sleep_through_menu(
        &mut app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
    reload(&mut app);
    assert_beside_guest_bed(&app);

    // The bed is this Area's entry point for a loaded run, so a fall
    // outside the map returns there without a transfer.
    app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(&mut app, 200, |world| {
        world.actor_data::<Player>().area == AreaId::ClaraAbbey
            && world.actor_data::<Player>().grounded
            && !world.resource::<crate::world::transfer::Transfer>().busy()
            && world
                .actor_data::<Transform>()
                .translation
                .xz()
                .distance(origin.arrival.xz())
                < 0.15
    });
    assert_beside_guest_bed(&app);
}

fn strike_down(app: &mut App, target: Entity) {
    let world = app.world_mut();
    let source = world.player_entity();
    world.write_message(Hit {
        source,
        target,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(target).is_some());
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
    enter_high_ice(&mut app);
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
    enter_high_ice(&mut app);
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
    enter_high_ice(&mut app);
    assert_dead_members(&mut app, &[]);
    for id in [NpcId::Aumer, NpcId::Hollis] {
        let person = member(app.world_mut(), id);
        strike_down(&mut app, person);
    }
    leave_high_ice(&mut app);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);
    enter_high_ice(&mut app);
    assert_dead_members(&mut app, &[NpcId::Aumer, NpcId::Hollis]);
    leave_high_ice(&mut app);
    wait_for_transfer(&mut app, AreaId::NivalisBasin);

    // A checkpoint outside the abbey carries the absent household.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    reload(&mut app);
    enter_high_ice(&mut app);
    assert_dead_members(&mut app, &[NpcId::Aumer, NpcId::Hollis]);

    // So does one made beside them, and a death after it rolls back.
    let person = member(app.world_mut(), NpcId::Pim);
    strike_down(&mut app, person);
    let origin = checkpoint_origin(CLARA_ABBEY_BED).expect("the guest bed is a checkpoint");
    sleep_through_menu(
        &mut app,
        origin.arrival,
        "Clara Abbey guest bed",
        SleepMenuChoice::SleepAndSave,
    );
    let person = member(app.world_mut(), NpcId::Maren);
    strike_down(&mut app, person);
    reload(&mut app);
    assert_dead_members(&mut app, &[NpcId::Aumer, NpcId::Hollis, NpcId::Pim]);
}
