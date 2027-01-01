use crate::{
    GameState,
    combat::{Dead, Hit},
    content::{ContentId, Locations, NpcId, Recipe, RecipeStation, Recipes},
    crafting::{
        ActiveCraftingStation, BRAISED_WORM_RECIPE, CraftAmount, CraftRequest, Crafted,
        KnownRecipes,
    },
    dialogue::{Dialogue, DialogueCatalog, NoticeId, Speaker},
    experience::Experience,
    food::{EatFood, Meal},
    headless_harness::{
        SleepMenuChoice, journal_with_cavern_gate_open, place_player, queue_key,
        sleep_through_menu, step_until, tap_key, tent_bed,
    },
    interaction::{
        INTERACT_HEIGHT,
        test_support::{choose_topic, leave_modal},
    },
    inventory::{Inventory, ItemKind},
    player::{CharacterProgress, Player, PlayerWorldExt as _},
    player_menu::PlayerMenu,
    quest::{
        AUDITOR_MEETING, FactId, INN_DEBRIEF, LEARN_TO_COOK, QuestAction, QuestJournal,
        QuestStatus, REST_BEFORE_THE_RELAY, SECOND_LIGHT, TOVANS_CRAFTING, test_facts,
        test_relay_journal,
    },
    save::{ActiveBed, RespawnClock},
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::{input::ButtonState, prelude::*};

#[test]
fn orla_teaches_cooking_and_rewards_the_meal_once_after_sleep_and_report() {
    let mut app = crate::headless::playing_game();
    let recipe = app
        .world()
        .resource::<Recipes>()
        .get(BRAISED_WORM_RECIPE)
        .expect("shipped braised worm recipe")
        .clone();
    let item = recipe.output.item;
    let world = app.world_mut();
    let origin = world.actor_data::<Transform>().translation + Vec3::Y * INTERACT_HEIGHT;
    let orla = world
        .spawn((
            NpcId::Orla,
            Speaker::new(NpcId::Orla, AreaId::NivalisBasin, 0.0),
            Transform::from_translation(origin + Vec3::X * 0.3),
        ))
        .id();
    crate::world::own_in_area(&mut world.commands(), orla, AreaId::NivalisBasin);
    world.flush();
    complete_crafting_prerequisite(&mut app);
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert!(app.world().resource::<Dialogue>().is_open());
    choose_topic(&mut app, "learn_cooking");
    assert!(app.world().actor_data::<KnownRecipes>().knows(recipe.id));
    app.world_mut().resource_mut::<Dialogue>().clear();

    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    let before_eating = cook_braised_worm(&mut app, &recipe);

    stock_cooking_inventory(&mut app, ItemKind::Tuber, 1);
    eat_cooking_item(&mut app, ItemKind::Tuber);
    assert!(app.world().actor_data::<Meal>().has_eaten());
    eat_cooking_item(&mut app, item);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(item),
        before_eating
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(crate::quest::LEARN_TO_COOK)
            == Some("eat_braised_worm")
    );
    sleep_during_cooking_lesson(&mut app);
    assert!(!app.world().actor_data::<Meal>().has_eaten());
    // The sleep also completes Rest Before the Relay, whose prerequisite
    // relay journal has a lit beacon; account for its live XP award.
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    let rest_reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest XP reward");
    xp.gain(rest_reward, &mut progress);
    eat_cooking_item(&mut app, item);
    eat_cooking_item(&mut app, item);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(item),
        before_eating - 1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects_fact(FactId::new("reported_orla_cooking"))
    );

    let world = app.world();
    assert_eq!(*world.actor_data::<Experience>(), xp);
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(LEARN_TO_COOK)
        .expect("Orla's catalog XP reward");
    xp.gain(reward, &mut progress);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "report_cooking");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(LEARN_TO_COOK)
    );
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "report_cooking");
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(item),
        before_eating - 1
    );
}

fn catalog_location(app: &App, id: &str) -> (Vec3, u64) {
    let location = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == ContentId::new(id))
        .unwrap_or_else(|| panic!("shipped {id} location"));
    let center = location
        .position_world(app.world().resource::<crate::content::Areas>())
        .expect("location center");
    (Vec3::from_array(center), u64::from(location.xp))
}

fn walk_entry_completed(app: &App) -> Vec<usize> {
    app.world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == SECOND_LIGHT)
        .expect("accepted walk")
        .1
        .completed
        .clone()
}

#[test]
fn isera_sends_the_player_west_to_the_overlook_and_rewards_the_report_once() {
    let mut app = crate::headless::playing_game();
    let home = app.world().actor_data::<Transform>().translation;
    let world = app.world_mut();
    let isera = world
        .spawn((
            NpcId::Isera,
            Speaker::new(NpcId::Isera, AreaId::NivalisBasin, 0.0),
            Transform::from_translation(home + Vec3::Y * INTERACT_HEIGHT + Vec3::X * 0.3),
        ))
        .id();
    crate::world::own_in_area(&mut world.commands(), isera, AreaId::NivalisBasin);
    world.flush();

    // Before the caravan parks the walk is not offered.
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "second_light");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(SECOND_LIGHT),
        None
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::CaravanArrived);
    place_player(&mut app, home);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "second_light");
    assert_eq!(
        app.world().resource::<QuestJournal>().status(SECOND_LIGHT),
        Some(QuestStatus::Active)
    );
    assert!(walk_entry_completed(&app).is_empty());
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "report_second_light");
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_fact(crate::quest::FactId::new("reported_isera_walk"))
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(SECOND_LIGHT)
    );
    app.world_mut().resource_mut::<Dialogue>().clear();

    // Standing the overlook pays its discovery XP and fires the notice once.
    let (overlook, overlook_xp) = catalog_location(&app, "overlook");
    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    xp.gain(overlook_xp, &mut progress);
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert!(journal.is_location_discovered(crate::content::ContentId::new("overlook")));
        assert!(journal.expects_fact(crate::quest::FactId::new("reported_isera_walk")));
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
        assert!(!world.resource::<Dialogue>().is_open());
    }
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);

    // Reporting completes the walk and pays the catalog reward once.
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(SECOND_LIGHT)
        .expect("walk catalog reward");
    xp.gain(reward, &mut progress);
    place_player(&mut app, home);
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "report_second_light");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(SECOND_LIGHT)
    );
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "report_second_light");
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
}

fn auditor_in(app: &mut App) -> (Entity, Vec3) {
    let mut query = app.world_mut().query::<(Entity, &NpcId, &Transform)>();
    query
        .iter(app.world())
        .find_map(|(entity, id, transform)| {
            (*id == NpcId::Auditor).then_some((entity, transform.translation))
        })
        .expect("the surface owns the auditor")
}

fn second_light(world: &mut World) -> (Vec3, Visibility) {
    world
        .query::<(&Name, &Transform, &Visibility, &PointLight)>()
        .iter(world)
        .find_map(|(name, pose, visibility, _)| {
            (name.as_str() == "Second light").then_some((pose.translation, *visibility))
        })
        .expect("Nivalis Basin owns a single second light")
}

#[test]
fn the_auditor_walks_up_only_after_the_player_looks_and_the_light_moves_first() {
    let mut app = crate::headless::playing_game();
    let (auditor, _) = auditor_in(&mut app);
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Hidden)
    );
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = std::f32::consts::PI;
    let (overlook, overlook_xp) = catalog_location(&app, "overlook");
    place_player(
        &mut app,
        overlook + Vec3::Z * 6.0 + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    assert_ne!(second_light(app.world_mut()).1, Visibility::Hidden);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_location_discovered(crate::content::ContentId::new("overlook"))
    );
    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    xp.gain(overlook_xp, &mut progress);
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert!(journal.is_location_discovered(crate::content::ContentId::new("overlook")));
        assert_eq!(journal.status(AUDITOR_MEETING), Some(QuestStatus::Active));
        assert!(journal.expects_fact(crate::quest::SPOKE_TO_AUDITOR));
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
    }
    for _ in 0..250 {
        app.update();
    }
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Hidden)
    );
    let (source, visibility) = second_light(app.world_mut());
    assert_ne!(visibility, Visibility::Hidden);
    let obstruction = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(12.0, 12.0, 1.0),
            Transform::from_translation(overlook.lerp(source, 0.5)),
        ))
        .id();
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    for _ in 0..150 {
        app.update();
    }
    assert_eq!(second_light(app.world_mut()).0.x, source.x);
    app.world_mut().despawn(obstruction);
    step_until(&mut app, 350, |world| {
        (second_light(world).0.x - source.x).abs() > 0.1
    });
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Hidden)
    );
    // Leaving the overlook mid-lesson cancels it rather than summoning
    // the auditor wherever the player went.
    let (inn, _) = catalog_location(&app, "inn");
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    assert_eq!(second_light(app.world_mut()).1, Visibility::Hidden);
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    xp = *app.world().actor_data::<Experience>();
    progress = *app.world().actor_data::<CharacterProgress>();
    step_until(&mut app, 350, |world| {
        (second_light(world).0.x - source.x).abs() > 0.1
    });
    step_until(&mut app, 150, |world| {
        world.get::<Visibility>(auditor) != Some(&Visibility::Hidden)
    });
    let (_, start) = auditor_in(&mut app);
    assert!(start.z > overlook.z);
    wait_for_auditor(&mut app);
    let (_, end) = auditor_in(&mut app);
    assert!(end.distance(overlook) < start.distance(overlook));
    assert!(
        crate::camera::orbit_forward(app.world().resource::<crate::camera::Orbit>().yaw)
            .dot((end - overlook).normalize())
            > 0.8
    );

    // Speaking with the auditor completes the meeting for the catalog XP, once.
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(AUDITOR_MEETING)
        .expect("auditor meeting catalog reward");
    xp.gain(reward, &mut progress);
    choose_topic(&mut app, "auditor_meeting");
    {
        let world = app.world();
        assert!(
            world.resource::<Dialogue>().text().is_some(),
            "auditor reply must be shown"
        );
        assert!(
            world
                .resource::<QuestJournal>()
                .is_complete(AUDITOR_MEETING)
        );
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
    }
    tap_key(&mut app, KeyCode::Enter, "");
    choose_topic(&mut app, "auditor_meeting");
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
    assert_ne!(second_light(app.world_mut()).1, Visibility::Hidden);
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 10, |world| {
        second_light(world).1 == Visibility::Hidden
    });
    assert!(!app.world().resource::<Dialogue>().is_open());
    for _ in 0..10 {
        app.update();
    }
    let (auditor, walking_pos) = auditor_in(&mut app);
    assert_eq!(
        app.world().get::<Visibility>(auditor),
        Some(&Visibility::Inherited),
        "the auditor stays visible after closing the meeting dialogue"
    );
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some(),
        "the auditor starts walking to Nivalis instead of disappearing"
    );
    assert!(
        walking_pos
            .xz()
            .distance(crate::crossing::courtyard_auditor_post(&crate::content::test_areas()).xz())
            > 20.0
    );
}

#[test]
fn a_dead_auditor_does_not_force_dialogue() {
    let mut app = crate::headless::playing_game();
    let (auditor, _) = auditor_in(&mut app);
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: auditor,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    step_until(&mut app, 50, |world| world.get::<Dead>(auditor).is_some());
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(
            app.world()
                .resource::<DialogueCatalog>()
                .notice_text(NoticeId::QuestMainThreadBroken)
        ),
        "killing the critical auditor raises the broken-thread notice"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(AUDITOR_MEETING),
        None
    );

    let (overlook, _) = catalog_location(&app, "overlook");
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    for _ in 0..250 {
        app.update();
    }
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(AUDITOR_MEETING),
        None,
        "no figure waits behind the player, and the quest never starts"
    );
}

fn wait_for_auditor(app: &mut App) {
    step_until(app, 600, |world| {
        world.resource::<Dialogue>().selected_topic() == Some(AUDITOR_MEETING.key())
    });
}

#[test]
fn dropping_into_the_valley_before_looking_still_brings_the_auditor() {
    let mut app = crate::headless::playing_game();
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = std::f32::consts::PI;
    let (overlook, _) = catalog_location(&app, "overlook");
    place_player(
        &mut app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    app.world_mut().actor_data_mut::<Player>().grounded = false;
    app.world_mut().actor_data_mut::<Transform>().translation = Vec3::new(-117.0, 15.0, 51.0);
    step_until(&mut app, 250, |world| world.actor_data::<Player>().grounded);
    let floor = app.world().actor_data::<Transform>().translation;
    assert!(floor.y < 0.0);
    assert!(!app.world().resource::<Dialogue>().is_open());
    {
        let mut orbit = app.world_mut().resource_mut::<crate::camera::Orbit>();
        orbit.yaw = -0.15;
        orbit.pitch = -0.1;
    }
    wait_for_auditor(&mut app);
    let (_, post) = auditor_in(&mut app);
    assert!(post.z > floor.z && post.y < floor.y);
}

fn meet_the_auditor(app: &mut App) -> (Entity, u32) {
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    let (overlook, _) = catalog_location(app, "overlook");
    place_player(
        app,
        overlook + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(AUDITOR_MEETING),
        Some(QuestStatus::Active)
    );
    wait_for_auditor(app);
    let (auditor, _) = auditor_in(app);
    choose_topic(app, "auditor_meeting");
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(AUDITOR_MEETING)
    );
    tap_key(app, KeyCode::Escape, "");
    (auditor, app.world().resource::<RespawnClock>().day())
}

fn open_crossing_gate(app: &mut App) {
    app.world_mut()
        .insert_resource(journal_with_cavern_gate_open());
    step_until(app, 200, |world| {
        world
            .query::<&crate::crossing::CrossingGate>()
            .single(world)
            .is_ok_and(crate::crossing::CrossingGate::open)
    });
}

fn auditor_within(app: &App, auditor: Entity, post: Vec3, radius_m: f32) -> bool {
    app.world()
        .get::<Transform>(auditor)
        .is_some_and(|transform| transform.translation.xz().distance(post.xz()) < radius_m)
}

fn auditor_at(app: &App, auditor: Entity, post: Vec3) -> bool {
    auditor_within(app, auditor, post, 0.01)
}

fn reload_checkpoint(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world.actor_data::<Player>().grounded
    });
}

fn assert_auditor_access(app: &mut App, open: bool) {
    use bevy::ecs::system::RunSystemOnce;
    let (entry, _) = catalog_location(app, "inn");
    let post = crate::crossing::inn_auditor_post(&crate::content::test_areas());
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (player, capsule) = *player;
                let filter = SpatialQueryFilter::from_excluded_entities([player]);
                // Stop within talking distance without hitting the auditor's capsule.
                let end = post - Vec3::Z * 1.3;
                let delta = end - entry;
                let obstruction = spatial.cast_shape(
                    capsule,
                    entry + Vec3::Y * (crate::player::PLAYER_GROUND_OFFSET + 0.1),
                    Quat::IDENTITY,
                    Dir3::new(delta).expect("room beyond the entrance"),
                    &ShapeCastConfig::from_max_distance(delta.length()),
                    &filter,
                );
                assert_eq!(
                    obstruction.is_none(),
                    open,
                    "auditor room approach: {obstruction:?}"
                );
            },
        )
        .expect("campaign physics ready");
}

#[test]
fn auditor_moves_to_the_inn_after_sleep_and_the_debrief_pays_once() {
    let mut app = crate::headless::playing_game();
    open_crossing_gate(&mut app);
    let (auditor, meeting_day) = meet_the_auditor(&mut app);
    for _ in 0..100 {
        app.update();
    }
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some()
    );
    assert!(!auditor_within(
        &app,
        auditor,
        crate::crossing::courtyard_auditor_post(&crate::content::test_areas()),
        20.0
    ));
    assert_eq!(
        app.world().resource::<RespawnClock>().auditor_meeting_day(),
        Some(meeting_day)
    );
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Active)
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("debriefed_auditor")),
        "the inn has not been found yet"
    );

    // Finding the inn on the meeting day does not open the debrief
    // while the auditor is still standing in the courtyard.
    let (inn, _) = catalog_location(&app, "inn");
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    step_until(&mut app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .is_location_discovered(crate::content::ContentId::new("inn"))
    });
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("debriefed_auditor")),
        "the debrief waits for the day boundary"
    );

    assert_auditor_access(&mut app, false);
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
    assert_eq!(
        app.world().resource::<RespawnClock>().day(),
        meeting_day + 1
    );
    step_until(&mut app, 100, |world| {
        world.get::<Transform>(auditor).is_some_and(|transform| {
            transform
                .translation
                .xz()
                .distance(crate::crossing::inn_auditor_post(&crate::content::test_areas()).xz())
                < 0.01
        })
    });
    assert!(
        auditor_at(
            &app,
            auditor,
            crate::crossing::inn_auditor_post(&crate::content::test_areas())
        ),
        "sleeping mid-walk moves the auditor to the inn station"
    );
    // The door reconciler runs after the placement that recorded
    // AuditorAtInn in the same arrival chain, so the doorway is already
    // open on the tick the auditor arrives, not one fixed tick later.
    assert_auditor_access(&mut app, true);
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_none()
    );
    assert_eq!(
        app.world().get::<crate::player::NpcGait>(auditor),
        Some(&crate::player::NpcGait::Idle)
    );

    let (inn, _) = catalog_location(&app, "inn");
    place_player(
        &mut app,
        inn + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET,
    );
    step_until(&mut app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("debriefed_auditor"))
    });

    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(INN_DEBRIEF)
        .expect("inn debrief catalog reward");
    let mut xp = *app.world().actor_data::<Experience>();
    let mut progress = *app.world().actor_data::<CharacterProgress>();
    xp.gain(reward, &mut progress);
    assert_auditor_access(&mut app, true);
    let (_, post) = auditor_in(&mut app);
    place_player(
        &mut app,
        post + Vec3::new(0.0, crate::player::PLAYER_GROUND_OFFSET, -1.3),
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "inn_debrief");
    {
        let world = app.world();
        assert!(
            world.resource::<Dialogue>().text().is_some(),
            "debrief reply must be shown"
        );
        assert!(world.resource::<QuestJournal>().is_complete(INN_DEBRIEF));
        assert_eq!(*world.actor_data::<Experience>(), xp);
        assert_eq!(*world.actor_data::<CharacterProgress>(), progress);
    }
    tap_key(&mut app, KeyCode::Escape, "");
    let (_, post) = auditor_in(&mut app);
    place_player(
        &mut app,
        post + Vec3::new(0.5, crate::player::PLAYER_GROUND_OFFSET, 0.0),
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    choose_topic(&mut app, "inn_debrief");
    app.update();
    assert_eq!(*app.world().actor_data::<Experience>(), xp);
    assert_eq!(*app.world().actor_data::<CharacterProgress>(), progress);
}

#[test]
fn a_bed_save_reload_keeps_the_auditor_at_the_inn() {
    let mut app = crate::headless::playing_game();
    open_crossing_gate(&mut app);
    let (auditor, meeting_day) = meet_the_auditor(&mut app);
    for _ in 0..100 {
        app.update();
    }
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some()
    );
    assert!(!auditor_within(
        &app,
        auditor,
        crate::crossing::courtyard_auditor_post(&crate::content::test_areas()),
        20.0
    ));
    // Sleep and Save captures the courtyard pose with the next day;
    // the persisted meeting day must still place the auditor at the inn.
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::SleepAndSave,
    );
    reload_checkpoint(&mut app);
    let (auditor, _) = auditor_in(&mut app);
    step_until(&mut app, 200, |world| {
        world.get::<Transform>(auditor).is_some_and(|transform| {
            transform
                .translation
                .xz()
                .distance(crate::crossing::inn_auditor_post(&crate::content::test_areas()).xz())
                < 0.01
        })
    });
    assert!(
        auditor_at(
            &app,
            auditor,
            crate::crossing::inn_auditor_post(&crate::content::test_areas())
        ),
        "across reloads the auditor stands at the inn once the meeting day has passed"
    );
    assert_auditor_access(&mut app, true);
    let grounded = app
        .world()
        .get::<Transform>(auditor)
        .expect("restored auditor")
        .translation;
    assert!(
        (grounded.y - crate::crossing::inn_auditor_post(&crate::content::test_areas()).y).abs()
            < 0.25,
        "auditor grounded at the inn station height, not lifted: {grounded}"
    );
    assert_eq!(
        app.world().resource::<RespawnClock>().auditor_meeting_day(),
        Some(meeting_day)
    );
    assert!(app.world().resource::<RespawnClock>().day() > meeting_day);
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Active)
    );
}

#[test]
fn auditor_resumes_walking_to_nivalis_after_an_area_round_trip() {
    let mut app = crate::headless::playing_game();
    open_crossing_gate(&mut app);
    let (auditor, _) = meet_the_auditor(&mut app);
    for _ in 0..250 {
        app.update();
    }
    let (_, mid_walk) = auditor_in(&mut app);
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(auditor)
            .is_some()
    );
    assert!(
        mid_walk
            .xz()
            .distance(crate::crossing::courtyard_auditor_post(&crate::content::test_areas()).xz())
            > 20.0
    );

    let worm_nest_probe =
        crate::worm_nest::interior_landing_probe(app.world().resource::<crate::content::Areas>());
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: AreaId::WormNest,
            probe: worm_nest_probe,
            yaw: None,
            notice: crate::dialogue::NoticeId::WormNestBurrowObstructed,
            effect: None,
        });
    crate::headless_harness::wait_for_playable_area(&mut app, AreaId::WormNest);
    app.world_mut()
        .resource_mut::<crate::world::transfer::Transfer>()
        .request(crate::world::transfer::Arrival {
            area: AreaId::NivalisBasin,
            probe: crate::world::WorldLayout::Campaign.initial_spawn(&crate::content::test_areas()),
            yaw: None,
            notice: crate::dialogue::NoticeId::WormNestBurrowObstructed,
            effect: None,
        });
    crate::headless_harness::wait_for_playable_area(&mut app, AreaId::NivalisBasin);

    let (restored, resumed) = auditor_in(&mut app);
    assert_ne!(restored, auditor);
    assert!(
        app.world()
            .get::<crate::crossing::village::Homebound>(restored)
            .is_some()
    );
    assert!(
        resumed.xz().distance(mid_walk.xz()) < 2.0,
        "resumed at {resumed} near captured {mid_walk}, without teleporting"
    );
    step_until(&mut app, 8_000, |world| {
        world
            .get::<crate::crossing::village::Homebound>(restored)
            .is_none()
            && world.get::<Transform>(restored).is_some_and(|transform| {
                transform.translation.xz().distance(
                    crate::crossing::courtyard_auditor_post(&crate::content::test_areas()).xz(),
                ) < 0.25
            })
    });
    assert!(auditor_within(
        &app,
        restored,
        crate::crossing::courtyard_auditor_post(&crate::content::test_areas()),
        0.25
    ));
}

#[test]
fn auditor_death_after_the_meeting_fails_the_debrief_and_breaks_the_thread() {
    let mut app = crate::headless::playing_game();
    let (auditor, _) = meet_the_auditor(&mut app);
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Active)
    );
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: auditor,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    step_until(&mut app, 50, |world| world.get::<Dead>(auditor).is_some());
    assert_eq!(
        app.world().resource::<QuestJournal>().status(INN_DEBRIEF),
        Some(QuestStatus::Failed)
    );
    assert_eq!(
        app.world().resource::<Dialogue>().text(),
        Some(
            app.world()
                .resource::<DialogueCatalog>()
                .notice_text(NoticeId::QuestMainThreadBroken)
        ),
        "killing the critical auditor fires the broken-thread notice"
    );
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();
    let corpse = app
        .world()
        .get::<Transform>(auditor)
        .expect("auditor corpse")
        .translation;
    sleep_through_menu(
        &mut app,
        Vec3::new(9.45, 0.08, -3.55),
        "tent cot",
        SleepMenuChoice::Sleep,
    );
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(
        app.world()
            .get::<Transform>(auditor)
            .expect("auditor corpse")
            .translation,
        corpse,
        "sleep does not move a dead auditor"
    );
}

#[test]
fn a_key_that_closes_the_player_menu_does_not_also_jump() {
    let mut app = crate::headless::playing_game();
    step_until(&mut app, 1_000, |world| {
        world.actor_data::<Player>().grounded
    });
    tap_key(&mut app, KeyCode::KeyI, "i");
    assert!(app.world().resource::<PlayerMenu>().is_open());

    queue_key(&mut app, KeyCode::Tab, "\t", ButtonState::Pressed);
    queue_key(&mut app, KeyCode::Space, " ", ButtonState::Pressed);
    for _ in 0..5 {
        app.update();
        assert!(app.world().actor_data::<Player>().grounded);
    }
    assert!(!app.world().resource::<PlayerMenu>().is_open());

    queue_key(&mut app, KeyCode::Space, " ", ButtonState::Released);
    app.update();
    tap_key(&mut app, KeyCode::Space, " ");
    step_until(&mut app, 10, |world| !world.actor_data::<Player>().grounded);
}

fn cook_braised_worm(app: &mut App, recipe: &Recipe) -> u32 {
    let item = recipe.output.item;
    let goal = app
        .world()
        .resource::<QuestJournal>()
        .entries()
        .find(|(quest, _)| quest.id == LEARN_TO_COOK)
        .and_then(|(quest, _)| quest.objectives[0].craft_goal())
        .expect("Orla's craft objective")
        .1;
    stock_cooking_inventory(app, item, 2);
    eat_cooking_item(app, item);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(crate::quest::LEARN_TO_COOK)
            != Some("eat_braised_worm")
    );
    sleep_during_cooking_lesson(app);
    assert!(!app.world().actor_data::<Meal>().has_eaten());

    let runs = goal.div_ceil(recipe.output.quantity);
    for ingredient in &recipe.ingredients {
        stock_cooking_inventory(app, ingredient.item, ingredient.quantity * runs);
    }
    let world = app.world_mut();
    let position = world.actor_data::<Transform>().translation;
    let area = world.actor_data::<Player>().area;
    let station = crate::test_app::spawn_crafting_station(
        world,
        RecipeStation::CraftingStation,
        area,
        position + Vec3::Y * INTERACT_HEIGHT - Vec3::X,
    );
    world.resource_mut::<ActiveCraftingStation>().0 = Some(station);
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Crafting);
    app.update();
    request_braised_worm(app);
    assert_eq!(app.world().actor_data::<Inventory>().count(item), 1);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(crate::quest::LEARN_TO_COOK)
            != Some("eat_braised_worm")
    );
    app.world_mut().entity_mut(station).insert(recipe.station);
    request_braised_worm(app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(crate::quest::LEARN_TO_COOK)
            == Some("eat_braised_worm")
    );
    leave_modal(app);
    1 + recipe.output.quantity * runs
}

fn complete_crafting_prerequisite(app: &mut App) {
    let facts = test_facts();
    let mut journal = test_relay_journal();
    journal.record(QuestAction::CaravanArrived);
    for fact in [
        "accepted_tovan_mycelium",
        "showed_tovan_mycelium",
        "accepted_tovan_crafting",
    ] {
        journal
            .record_declared_fact(&facts, FactId::new(fact))
            .expect("shipped fact");
    }
    let (item, quantity) = journal
        .entries()
        .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
        .and_then(|(quest, _)| quest.objectives[0].craft_goal())
        .expect("Tovan's craft objective");
    app.insert_resource(journal);
    let world = app.world_mut();
    world.trigger(Crafted { item, quantity });
    let mut journal = world.resource_mut::<QuestJournal>();
    journal
        .record_declared_fact(&facts, FactId::new("reported_tovan_crafting"))
        .expect("shipped fact");
    assert!(journal.is_complete(TOVANS_CRAFTING));
    journal.take_completion_xp();
}

fn stock_cooking_inventory(app: &mut App, item: ItemKind, quantity: u32) {
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        item,
        quantity,
        crate::content::test_items()
    ));
}

fn request_braised_worm(app: &mut App) {
    app.world_mut().trigger(CraftRequest {
        recipe: BRAISED_WORM_RECIPE,
        amount: CraftAmount::All,
    });
    app.world_mut().flush();
}

fn sleep_during_cooking_lesson(app: &mut App) {
    let world = app.world_mut();
    world.resource_mut::<ActiveBed>().0 = Some(tent_bed(world));
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::SleepMenu);
    app.update();
    tap_key(app, KeyCode::ArrowUp, "");
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Sleeping
    );
    step_until(app, 300, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn eat_cooking_item(app: &mut App, item: ItemKind) {
    let world = app.world_mut();
    let key = world
        .actor_data::<Inventory>()
        .entries_of(item)
        .next()
        .expect("food in backpack")
        .key;
    world.trigger(EatFood(key));
    app.update();
}
