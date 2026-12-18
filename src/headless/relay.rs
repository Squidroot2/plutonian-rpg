use super::{encounter, outpost::place_player, playing_game, step_until, tap_key};
use crate::{
    attributes::AttributeRanks,
    camera::Orbit,
    combat::{Dead, Health, Hit},
    content::{ContentId, Enemies, EnemyArchetype},
    dialogue::{Dialogue, DialogueCatalog},
    dungeon::{
        ARCHIVE_LOG, ArchiveGate, DungeonProgress, DungeonTarget, HATCH, ORIGIN, SEALED_HATCH,
    },
    experience::{Experience, ExperienceNotice, ExperienceReward, test_support::earned},
    interaction::{CorpseLoot, InteractionTarget, Nearby, pointer_click},
    inventory::{Inventory, ItemKind},
    nemi::dialogue::REPORT_ARCHIVE_HUSHCAP,
    player::{CharacterProgress, Player, PlayerWorldExt},
    quest::{
        CONTAIN_THE_HUSHCAPS, OLD_RELAY, QuestAction, QuestJournal, QuestStatus,
        REST_BEFORE_THE_RELAY,
    },
    save::{EncounterId, RespawnClock, RunSave},
    ui::loot_ui::LootAction,
    weapon::{GRIP_SIDE, WeaponAttack},
    world::{Area, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};

const ROACH: EncounterId = EncounterId::Added(ContentId::new("relay_roach"));
const HUSHCAP: EncounterId = EncounterId::Added(ContentId::new("relay_archive_hushcap"));

#[test]
fn old_relay_hatch_gate_and_log_follow_quest_progression() {
    let mut app = playing_game();
    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    assert!(matches!(
        app.world().resource::<Nearby>().0,
        Some((_, InteractionTarget::Dungeon(DungeonTarget::Hatch)))
    ));
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    assert_notice(app.world(), SEALED_HATCH);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::InspectedSealedHatch)
    );
    tap_key(&mut app, KeyCode::KeyE, "e");

    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
    super::use_dungeon(&mut app, DungeonTarget::Hatch);
    super::wait_for_transfer(&mut app, Area::OldRelay);
    let relay_landing = app.world().actor_data::<Transform>().translation;
    assert_eq!(app.world().actor_data::<Player>().area, Area::OldRelay);
    assert!((relay_landing.y - (ORIGIN.y + 0.9)).abs() < 0.1);
    assert_eq!(
        gate_passage(&mut app),
        Some(
            app.world_mut()
                .query_filtered::<Entity, With<ArchiveGate>>()
                .single(app.world())
                .expect("one archive gate")
        )
    );

    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    assert!(!app.world().resource::<Dialogue>().is_open());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
    super::use_dungeon(&mut app, DungeonTarget::Switch);
    assert!(!app.world().resource::<DungeonProgress>().gate_open());
    step_until(&mut app, 100, |world| {
        world.resource::<DungeonProgress>().gate_open()
    });
    app.update();
    assert_eq!(
        gate_passage(&mut app),
        None,
        "the lifted gate must clear the capsule"
    );
    app.world_mut()
        .run_system_once(check_archive_cover)
        .expect("archive collision must be loaded");

    let before = earned_xp(app.world());
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(OLD_RELAY)
        .expect("the relay has a completion reward");
    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    app.update();
    assert_notice(app.world(), ARCHIVE_LOG);
    assert_eq!(earned_xp(app.world()), before + reward);
    assert!(
        app.world()
            .resource::<ExperienceNotice>()
            .text
            .as_deref()
            .is_some_and(|text| text.contains(&format!("+{reward} XP")))
    );
    let hushcap = encounter(app.world_mut(), HUSHCAP);
    assert!(
        app.world().get::<Dead>(hushcap).is_none(),
        "reading the log must not require killing the Hushcap"
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(CONTAIN_THE_HUSHCAPS),
        None
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    app.update();
    assert_eq!(
        earned_xp(app.world()),
        before + reward,
        "rereading does not pay XP twice"
    );
    tap_key(&mut app, KeyCode::KeyE, "e");

    defeat_and_loot_relay_encounters(&mut app, hushcap);
    leave_and_revisit_relay(&mut app);
}

#[test]
fn plain_sleep_through_the_tent_menu_completes_rest_before_the_relay_without_spending_points() {
    let mut app = playing_game();
    let approach = Vec3::new(9.45, 0.08, -3.55);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
    }
    step_until(&mut app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let baseline_xp = earned_xp(app.world());
    let baseline_unspent = app.world().actor_data::<CharacterProgress>().unspent;
    let baseline_ranks = app.world().actor_data::<AttributeRanks>().clone();
    {
        let world = app.world();
        let journal = world.resource::<QuestJournal>();
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
        assert!(
            journal.expects(QuestAction::EnteredRelay),
            "the powered hatch stays usable at once, before any rest"
        );
    }
    // Complete the quest untracked and with every earned point banked:
    // tracking and spending are preferences, never gates on resting.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .untrack_quest(REST_BEFORE_THE_RELAY);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_tracked(REST_BEFORE_THE_RELAY)
    );

    // Cancelling the sleep menu changes nothing at all.
    let day_before = crate::headless_harness::open_sleep_menu(&mut app, approach, "tent cot");
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Playing
    });
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active),
        "cancelling the sleep menu must not complete the rest quest"
    );
    assert_eq!(earned_xp(app.world()), baseline_xp);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day_before);
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());

    // Plain Sleep through the real menu completes the quest live,
    // awards its XP once, and writes no checkpoint.
    crate::headless_harness::sleep_through_menu(
        &mut app,
        approach,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::Sleep,
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(earned_xp(app.world()), baseline_xp + reward);
    assert!(
        app.world().actor_data::<CharacterProgress>().unspent >= baseline_unspent,
        "resting must not spend banked points; a level earned by resting may add more"
    );
    assert_eq!(
        app.world().actor_data::<AttributeRanks>(),
        &baseline_ranks,
        "resting must not change attribute ranks"
    );
    assert!(
        app.world().resource::<RunSave>().checkpoint().is_none(),
        "plain Sleep writes no checkpoint"
    );

    // A repeated sleep grants no additional reward.
    crate::headless_harness::sleep_through_menu(
        &mut app,
        approach,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::Sleep,
    );
    assert_eq!(earned_xp(app.world()), baseline_xp + reward);
}

fn assert_notice(world: &World, id: crate::dialogue::NoticeId) {
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(world.resource::<DialogueCatalog>().notice_text(id))
    );
}

fn earned_xp(world: &World) -> u64 {
    earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    )
}

pub(super) fn gate_passage(app: &mut App) -> Option<Entity> {
    app.world_mut()
        .run_system_once(
            |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (entity, capsule) = *player;
                spatial
                    .cast_shape(
                        capsule,
                        ORIGIN + Vec3::new(0.0, 0.91, -16.1),
                        Quat::IDENTITY,
                        Dir3::NEG_Z,
                        &ShapeCastConfig::from_max_distance(3.4),
                        &SpatialQueryFilter::from_excluded_entities([entity]),
                    )
                    .map(|hit| hit.entity)
            },
        )
        .expect("archive gate probe must run")
}

fn check_archive_cover(
    spatial: SpatialQuery,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    encounters: Query<(Entity, &EncounterId, &Transform)>,
    player: Single<(Entity, &Collider), With<Player>>,
    enemies: Res<Enemies>,
) {
    let (player, capsule) = *player;
    let (hushcap, _, pose) = encounters
        .iter()
        .find(|(_, id, _)| **id == HUSHCAP)
        .expect("the archive has a Hushcap");
    let spit = enemies
        .get(EnemyArchetype::Hushcap.id())
        .expect("shipped Hushcap")
        .spit();
    let entrance = ORIGIN + Vec3::new(0.0, 0.91, -21.0);
    let muzzle = pose.translation + Vec3::Y * spit.muzzle.y;
    let delta = entrance - muzzle;
    let filter = SpatialQueryFilter::from_excluded_entities([player, hushcap]);
    let cover = spatial
        .cast_shape(
            &Collider::sphere(spit.radius_m),
            muzzle,
            Quat::IDENTITY,
            Dir3::new(delta).expect("the entrance must be away from the Hushcap"),
            &ShapeCastConfig::from_max_distance(delta.length()),
            &filter,
        )
        .expect("the archive console must intercept spit aimed at the entrance");
    assert!(
        std::iter::once(cover.entity)
            .chain(parents.iter_ancestors(cover.entity))
            .any(|node| names
                .get(node)
                .is_ok_and(|name| name.as_str() == "Archive service console")),
        "the archive service console must be the first obstruction"
    );
    assert!(
        spatial
            .cast_shape(
                capsule,
                entrance,
                Quat::IDENTITY,
                Dir3::NEG_Z,
                &ShapeCastConfig::from_max_distance(4.0),
                &filter,
            )
            .is_none(),
        "the console must leave the central approach walkable"
    );
}

fn defeat_and_loot_relay_encounters(app: &mut App, hushcap: Entity) {
    let roach = encounter(app.world_mut(), ROACH);
    let source = app.world().player_entity();
    let before = earned_xp(app.world());
    let reward = kill_reward(app.world(), roach);
    app.world_mut().write_message(Hit {
        source,
        target: roach,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(roach).is_some());
    assert_eq!(earned_xp(app.world()), before + reward);
    loot(app, roach, Vec3::Z * 1.35, ItemKind::RoachMeat);

    let before = earned_xp(app.world());
    let reward = kill_reward(app.world(), hushcap);
    spear_archive_hushcap(app, hushcap);
    assert_eq!(earned_xp(app.world()), before + reward);
    assert!(app.world().get::<Collider>(hushcap).is_none());
    loot(app, hushcap, Vec3::NEG_X * 1.4, ItemKind::Mycelium);
}

fn kill_reward(world: &World, entity: Entity) -> u64 {
    world
        .get::<ExperienceReward>(entity)
        .expect("encounter has an XP reward")
        .amount_at(world.actor_data::<CharacterProgress>().level)
}

fn spear_archive_hushcap(app: &mut App, hushcap: Entity) {
    use crate::{content::Items, equipment::Equipment};

    let world = app.world_mut();
    let home = world
        .get::<Transform>(hushcap)
        .expect("Hushcap pose")
        .translation;
    let items = world.resource::<Items>().clone();
    let (mut bag, mut equipment) = world
        .query_filtered::<(&mut Inventory, &mut Equipment), With<Player>>()
        .single_mut(world)
        .expect("one player with equipment");
    assert!(bag.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
    assert_eq!(
        equipment.equip(&mut bag, ItemKind::FieldSpear, 5, 5, &items),
        Ok(true)
    );
    // An empty-handed spawn starts holstered, so drawing the spear is
    // the player's next action before it can thrust.
    app.world_mut()
        .set_player_data(crate::weapon::WeaponStance::Drawn);
    place_player(app, home + Vec3::new(-1.8, 0.905, 0.0));
    let delta = home - app.world().actor_data::<Transform>().translation;
    app.world_mut().resource_mut::<Orbit>().yaw =
        delta.x.atan2(delta.z) + (-GRIP_SIDE / delta.xz().length()).asin() - std::f32::consts::PI;
    app.update();
    for _ in 0..10 {
        assert_eq!(
            app.world()
                .get::<Transform>(hushcap)
                .expect("Hushcap pose")
                .translation,
            home
        );
        if app.world().get::<Dead>(hushcap).is_some() {
            return;
        }
        super::trigger_mouse_click(app, MouseButton::Left);
        step_until(app, 150, |world| {
            !world.actor_data::<WeaponAttack>().active()
        });
    }
    panic!(
        "the spear did not defeat the archive Hushcap: {:?}",
        app.world().get::<Health>(hushcap).map(Health::current)
    );
}

fn loot(app: &mut App, entity: Entity, offset: Vec3, item: ItemKind) {
    let pose = app
        .world()
        .get::<Transform>(entity)
        .expect("corpse pose")
        .translation;
    let height = if item == ItemKind::Mycelium {
        0.905
    } else {
        0.0
    };
    place_player(app, pose + offset + Vec3::Y * height);
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((entity, InteractionTarget::Corpse))
    );
    let before = app.world().actor_data::<Inventory>().count(item);
    tap_key(app, KeyCode::KeyE, "e");
    let world = app.world_mut();
    let button = world
        .query::<(Entity, &LootAction)>()
        .iter(world)
        .find(|(_, action)| **action == LootAction::Take(0))
        .expect("corpse loot button")
        .0;
    world.trigger(pointer_click(
        button,
        Entity::PLACEHOLDER,
        Entity::PLACEHOLDER,
    ));
    assert!(world.actor_data::<Inventory>().count(item) > before);
    assert!(
        world
            .get::<CorpseLoot>(entity)
            .expect("corpse loot")
            .is_empty()
    );
    tap_key(app, KeyCode::Escape, "");
}

fn leave_and_revisit_relay(app: &mut App) {
    super::use_dungeon(app, DungeonTarget::Exit);
    super::wait_for_transfer(app, Area::Surface);
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    assert!(
        (app.world()
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance(HATCH.xz())
            - 2.1)
            .abs()
            < 0.1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects(QuestAction::ReportedArchiveHushcap)
    );
    place_player(
        app,
        WorldLayout::Campaign.keeper() + Vec3::new(0.0, 0.905, 1.65),
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some(REPORT_ARCHIVE_HUSHCAP)
    );
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    tap_key(app, KeyCode::Escape, "");

    super::use_dungeon(app, DungeonTarget::Hatch);
    super::wait_for_transfer(app, Area::OldRelay);
    assert_eq!(app.world().actor_data::<Player>().area, Area::OldRelay);
    assert_eq!(gate_passage(app), None);
    for (id, item) in [(ROACH, ItemKind::RoachMeat), (HUSHCAP, ItemKind::Mycelium)] {
        let entity = encounter(app.world_mut(), id);
        assert!(app.world().get::<Dead>(entity).is_some());
        assert!(
            app.world()
                .get::<CorpseLoot>(entity)
                .expect("corpse loot")
                .is_empty()
        );
        assert!(app.world().actor_data::<Inventory>().count(item) > 0);
    }
    app.world_mut().actor_data_mut::<Transform>().translation.y = -20.0;
    super::wait_for_transfer(app, Area::Surface);
    assert!(
        app.world()
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance(WorldLayout::Campaign.start().xz())
            < 0.1
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
}
