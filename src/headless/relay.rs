use super::{encounter, outpost::place_player, playing_game, step_until, tap_key};
use crate::{
    GameState,
    attributes::AttributeRanks,
    camera::Orbit,
    combat::{Dead, Health, Hit},
    content::ContentId,
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    dungeon::{
        ArchiveGate, DungeonProgress, DungeonTarget, GATE_LOCAL, HATCH, RELAY_LANDING_OFFSET,
        SERVICE_GATE_LOCAL, ServiceGate,
    },
    experience::{Experience, ExperienceNotice, ExperienceReward, test_support::earned},
    headless_harness::{
        LevelGains, click_allocation_control, open_allocation_at_bed, record_level_gains,
        take_corpse_item,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby, SkillInspect},
    inventory::{Inventory, ItemKind},
    level::Level,
    player::{CharacterProgress, Player, PlayerName, PlayerWorldExt},
    quest::{
        CONTAIN_THE_HUSHCAPS, OLD_RELAY, QuestAction, QuestJournal, QuestStatus,
        REST_BEFORE_THE_RELAY,
    },
    save::{CheckpointBed, EncounterId, RespawnClock, RunSave, SaveAtBed, SaveNotice},
    skills::SkillRanks,
    ui::sleep_allocation::{AllocationAction, AllocationControl},
    weapon::{GRIP_SIDE, WeaponAttack},
    world::{AreaId, AreaInstance, AreaMember, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};

const ROACH: EncounterId = EncounterId::Added(ContentId::new("relay_roach"));
const HUSHCAP: EncounterId = EncounterId::Added(ContentId::new("relay_archive_hushcap"));

#[test]
pub(super) fn old_relay_hatch_gate_and_log_follow_quest_progression() {
    let mut app = playing_game();
    assert_surface_relay_hatch(&mut app);
    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    super::assert_portal_prompt(&mut app, AreaId::NivalisBasin, "hatch", true);
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
    assert_notice(app.world(), NoticeId::OldRelaySealedHatch);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::InspectedSealedHatch)
    );
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay),
        "a sealed hatch does not apply the entry effect"
    );
    tap_key(&mut app, KeyCode::KeyE, "e");

    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    journal
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    journal.record(QuestAction::RecoveredCore);
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
    // Powering the beacon rewords the prompt without the player moving.
    app.update();
    super::assert_portal_prompt(&mut app, AreaId::NivalisBasin, "hatch", false);
    super::use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, AreaId::OldRelay);
    let relay_landing = app.world().actor_data::<Transform>().translation;
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::OldRelay);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay),
        "the entry effect settles after a successful transfer"
    );
    let relay_origin = super::area_origin(app.world(), AreaId::OldRelay);
    assert!((relay_landing.y - (relay_origin.y + 0.9)).abs() < 0.1);
    assert_interior_relay_hatch(&mut app, relay_origin);
    assert_eq!(
        gate_passage(&mut app),
        Some(
            app.world_mut()
                .query_filtered::<Entity, With<ArchiveGate>>()
                .single(app.world())
                .expect("one archive gate")
        )
    );
    assert_eq!(
        service_gate_passage(&mut app),
        Some(
            app.world_mut()
                .query_filtered::<Entity, With<ServiceGate>>()
                .single(app.world())
                .expect("one service interlock gate")
        )
    );
    assert_observation_window_blocks_player(&mut app);
    assert_relay_notes_and_pickups(&mut app);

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
    assert_eq!(
        service_gate_passage(&mut app),
        None,
        "the lifted service interlock gate must clear the capsule"
    );

    let before = earned_xp(app.world());
    let reward = app
        .world()
        .resource::<QuestJournal>()
        .completion_reward(OLD_RELAY)
        .expect("the relay has a completion reward");
    super::use_dungeon(&mut app, DungeonTarget::SurveyLog);
    app.update();
    assert_notice(app.world(), NoticeId::OldRelaySurveyLog);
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
fn relay_entry_effect_waits_for_a_clear_landing_and_survives_retry() {
    let mut app = playing_game();
    super::power_relay(app.world_mut());
    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay)
    );

    tap_key(&mut app, KeyCode::KeyE, "e");
    assert!(
        app.world()
            .resource::<crate::world::transfer::Transfer>()
            .busy(),
        "the powered hatch requests a real transfer"
    );
    // Requests made while this transfer is busy cannot replace its effect.
    super::use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    let blocked_landing =
        super::area_origin(app.world(), AreaId::OldRelay) + Vec3::new(0.0, 0.9, -2.65);
    let blocker =
        super::outdoor_pass::block_next_landing(&mut app, AreaId::OldRelay, blocked_landing);
    super::wait_for_transfer(&mut app, AreaId::NivalisBasin);
    assert!(app.world().get_entity(blocker).is_err());
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay),
        "an obstructed landing rolls back without applying the entry effect"
    );
    assert_notice(app.world(), NoticeId::OldRelayHatchObstructed);
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        !world.resource::<Dialogue>().is_open()
    });

    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    tap_key(&mut app, KeyCode::KeyE, "e");
    super::wait_for_transfer(&mut app, AreaId::OldRelay);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay),
        "retrying through the clear landing applies the entry effect"
    );
}

#[test]
fn qualified_player_can_inspect_the_shipped_hatch_markings_before_the_sealed_route() {
    let mut app = playing_game();
    place_player(&mut app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    let hatch = super::portal_entity(app.world_mut(), AreaId::NivalisBasin, "hatch");
    let site = *app
        .world()
        .get::<SkillInspect>(hatch)
        .expect("the shipped hatch carries its skill inspection");
    let entrance = InteractionTarget::Portal(crate::content::ContentId::new("hatch"));
    assert_eq!(app.world().resource::<Nearby>().0, Some((hatch, entrance)));
    app.world_mut()
        .actor_data_mut::<SkillRanks>()
        .set_rank(site.requires.id, site.requires.minimum_rank);
    step_until(&mut app, 60, |world| {
        world.resource::<Nearby>().0 == Some((hatch, InteractionTarget::Inspect))
    });
    tap_key(&mut app, KeyCode::KeyE, "e");
    assert_notice(app.world(), NoticeId::OldRelayHatchMarkings);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::InspectedSealedHatch),
        "the markings clue must not consume the sealed-hatch route"
    );
    tap_key(&mut app, KeyCode::KeyE, "e");
    step_until(&mut app, 60, |world| {
        world.resource::<Nearby>().0 == Some((hatch, entrance))
            && world.get::<SkillInspect>(hatch).is_none()
    });
}

#[test]
fn plain_sleep_through_the_tent_menu_completes_rest_before_the_relay_without_spending_points() {
    let mut app = playing_game();
    let approach = Vec3::new(9.45, 0.08, -3.55);
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal
            .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
            .expect("shipped fact");
        journal.record(QuestAction::RecoveredCore);
        journal
            .record_declared_fact(
                &crate::quest::test_facts(),
                crate::quest::FactId::new("returned_beacon_core"),
            )
            .expect("shipped fact");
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

const TENT_BED_APPROACH: Vec3 = Vec3::new(9.45, 0.08, -3.55);

fn assert_surface_relay_hatch(app: &mut App) {
    let world = app.world_mut();
    let surface_hatch = super::portal_entity(world, AreaId::NivalisBasin, "hatch");
    assert_eq!(
        world.get::<Children>(surface_hatch).map(|c| c.len()),
        Some(3),
        "surface Relay hatch spawns with lid, ring, and handle children"
    );
}

fn assert_interior_relay_hatch(app: &mut App, relay_origin: Vec3) {
    let world = app.world_mut();
    let expected_label = world
        .resource::<crate::content::Areas>()
        .transition_ends_in(AreaId::OldRelay)
        .find_map(|(end, _)| {
            if end.portal.as_str() != "exit" {
                return None;
            }
            Some(end.mouth.label.clone())
        })
        .expect("Old Relay exit mouth has an authored label");
    let (return_hatch, children, label, transform) = world
        .query::<(Entity, &crate::dungeon::PortalMouth, &Children, &Transform)>()
        .iter(world)
        .find_map(|(entity, mouth, children, transform)| {
            (mouth.key.as_str() == "exit").then_some((
                entity,
                children.len(),
                mouth.label.clone(),
                *transform,
            ))
        })
        .expect("interior Relay return hatch spawns with lid, ring, and handle children");
    assert_eq!(children, 3);
    assert_eq!(label, expected_label);
    assert!(
        world
            .get::<crate::world::AreaMember>(return_hatch)
            .is_some()
    );
    assert!((transform.translation.y - relay_origin.y).abs() < 0.25);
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
    let probe = super::area_point(
        app.world(),
        AreaId::OldRelay,
        GATE_LOCAL + Vec3::new(0.0, -0.94, 1.3),
    );
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (entity, capsule) = *player;
                spatial
                    .cast_shape(
                        capsule,
                        probe,
                        Quat::IDENTITY,
                        Dir3::NEG_Z,
                        &ShapeCastConfig::from_max_distance(2.6),
                        &SpatialQueryFilter::from_excluded_entities([entity]),
                    )
                    .map(|hit| hit.entity)
            },
        )
        .expect("archive gate probe must run")
}

fn service_gate_passage(app: &mut App) -> Option<Entity> {
    let probe = super::area_point(
        app.world(),
        AreaId::OldRelay,
        SERVICE_GATE_LOCAL + Vec3::new(1.3, -0.94, 0.0),
    );
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (entity, capsule) = *player;
                spatial
                    .cast_shape(
                        capsule,
                        probe,
                        Quat::IDENTITY,
                        Dir3::NEG_X,
                        &ShapeCastConfig::from_max_distance(2.6),
                        &SpatialQueryFilter::from_excluded_entities([entity]),
                    )
                    .map(|hit| hit.entity)
            },
        )
        .expect("service interlock gate probe must run")
}

fn assert_observation_window_blocks_player(app: &mut App) {
    let probe = super::area_point(
        app.world(),
        AreaId::OldRelay,
        Vec3::new(-13.2, -1.8 + 0.91, -44.0),
    );
    let hit = app
        .world_mut()
        .run_system_once(
            move |spatial: SpatialQuery, player: Single<(Entity, &Collider), With<Player>>| {
                let (entity, capsule) = *player;
                spatial
                    .cast_shape(
                        capsule,
                        probe,
                        Quat::IDENTITY,
                        Dir3::X,
                        &ShapeCastConfig::from_max_distance(2.5),
                        &SpatialQueryFilter::from_excluded_entities([entity]),
                    )
                    .map(|hit| hit.entity)
            },
        )
        .expect("observation window probe must run");
    assert!(
        hit.is_some(),
        "the observation window mullions must block walking into the archive"
    );
}

fn assert_relay_notes_and_pickups(app: &mut App) {
    let expected_notes = [
        (NoticeId::OldRelayAirlockSlate, Vec3::new(-2.1, 0.905, -6.4)),
        (
            NoticeId::OldRelayWatchLedger,
            Vec3::new(-15.0, -1.8 + 0.905, -23.3),
        ),
        (
            NoticeId::OldRelayMaintenanceLog,
            Vec3::new(21.3, -1.8 + 0.905, -33.8),
        ),
        (
            NoticeId::OldRelayCalibrationNote,
            Vec3::new(-10.4, -1.8 + 0.905, -57.8),
        ),
    ];
    for (notice, local_approach) in expected_notes {
        let approach = super::area_point(app.world(), AreaId::OldRelay, local_approach);
        let note_entity = {
            let world = app.world_mut();
            world
                .query::<(Entity, &crate::interaction::ReadableNotice)>()
                .iter(world)
                .find_map(|(entity, item)| {
                    (item.area == AreaId::OldRelay && item.notice == notice).then_some(entity)
                })
                .unwrap_or_else(|| panic!("Old Relay note {notice:?} must spawn"))
        };
        place_player(app, approach);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((note_entity, InteractionTarget::Read)),
            "expected readable note {notice:?} to be selectable from {approach}"
        );
        tap_key(app, KeyCode::KeyE, "e");
        assert_notice(app.world(), notice);
        tap_key(app, KeyCode::Escape, "");
        step_until(app, 60, |world| !world.resource::<Dialogue>().is_open());
    }

    let relay_pickups: Vec<_> = app
        .world_mut()
        .query::<(&crate::content::PlacedPickup, &Transform)>()
        .iter(app.world())
        .filter(|(placement, _)| placement.area == AreaId::OldRelay)
        .map(|(&placement, pose)| (placement, pose.translation))
        .collect();
    let expected_count = app
        .world()
        .resource::<crate::content::Placements>()
        .pickups()
        .filter(|entry| entry.area == AreaId::OldRelay)
        .count();
    assert_eq!(relay_pickups.len(), expected_count);
    for (placement, position) in relay_pickups {
        app.world_mut()
            .run_system_once(
                move |spatial: SpatialQuery,
                      locations: Res<crate::content::Locations>,
                      areas: Res<crate::content::Areas>| {
                    super::assert_pickup_grounded(
                        &spatial, &locations, &areas, placement, position,
                    );
                },
            )
            .expect("Old Relay pickup grounding probe must run");
    }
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
    take_corpse_item(app, entity, item);
    let world = app.world_mut();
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
    super::use_portal(app, AreaId::OldRelay, "exit");
    super::wait_for_transfer(app, AreaId::NivalisBasin);
    assert_eq!(
        app.world().actor_data::<Player>().area,
        AreaId::NivalisBasin
    );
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
    assert_surface_relay_hatch(app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReturnedThroughRelayHatch),
        "the Old Relay exit applies its reverse route effect after arrival"
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .expects_fact(crate::quest::FactId::new("reported_archive_hushcap"))
    );
    place_player(
        app,
        WorldLayout::Campaign.keeper() + Vec3::new(0.0, 0.905, 1.65),
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(
        app.world().resource::<Dialogue>().selected_topic(),
        Some("report_archive_hushcap")
    );
    tap_key(app, KeyCode::Enter, "");
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    tap_key(app, KeyCode::Escape, "");

    super::use_portal(app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(app, AreaId::OldRelay);
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::OldRelay);
    let relay_origin = super::area_origin(app.world(), AreaId::OldRelay);
    assert_interior_relay_hatch(app, relay_origin);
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
    // A fall outside the map returns to where the player entered the
    // Old Relay, without a transfer.
    app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
    step_until(app, 200, |world| {
        world.actor_data::<Player>().area == AreaId::OldRelay
            && world.actor_data::<Player>().grounded
            && !world.resource::<crate::world::transfer::Transfer>().busy()
            && world
                .actor_data::<Transform>()
                .translation
                .xz()
                .distance(super::area_point(world, AreaId::OldRelay, RELAY_LANDING_OFFSET).xz())
                < 0.15
    });
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::OldRelay);
    let landing = super::area_point(app.world(), AreaId::OldRelay, RELAY_LANDING_OFFSET);
    assert!(
        app.world()
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance(landing.xz())
            < 0.15
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(OLD_RELAY)
    );
}

#[derive(Clone, Copy, Debug)]
enum BeaconRoute {
    NemiAfterMeeting,
    NemiEarlyHandIn,
    SoloSocket,
}

fn give_beacon_core(app: &mut App) {
    let items = app.world().resource::<crate::content::Items>().clone();
    let mut bag = app.world_mut().actor_data_mut::<Inventory>();
    assert!(bag.add(ItemKind::BeaconCore, 1, &items));
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::RecoveredCore);
}

fn stage_level_up_on_beacon_restore(app: &mut App) {
    let level = Level::new(1).expect("valid starting level");
    let required = Experience::required(level).expect("level 1 has a threshold");
    app.world_mut().set_player_data((
        PlayerName("Test Player".into()),
        CharacterProgress {
            level,
            unspent: 0,
            skill_unspent: 0,
            granted_skill_points: 0,
        },
        Experience(required - 1),
    ));
}

fn restore_beacon_via(app: &mut App, route: BeaconRoute) {
    let nemi_spot = WorldLayout::Campaign.keeper() + Vec3::new(0.0, 0.905, 1.65);
    match route {
        BeaconRoute::NemiAfterMeeting => {
            place_player(app, nemi_spot);
            tap_key(app, KeyCode::KeyE, "e");
            tap_key(app, KeyCode::Enter, "");
            tap_key(app, KeyCode::Escape, "");
            give_beacon_core(app);
            tap_key(app, KeyCode::KeyE, "e");
            assert_eq!(
                app.world().resource::<Dialogue>().selected_topic(),
                Some("return_beacon_core")
            );
            tap_key(app, KeyCode::Enter, "");
        }
        BeaconRoute::NemiEarlyHandIn => {
            give_beacon_core(app);
            place_player(app, nemi_spot);
            tap_key(app, KeyCode::KeyE, "e");
            assert_eq!(
                app.world().resource::<Dialogue>().selected_topic(),
                Some("return_beacon_core")
            );
            tap_key(app, KeyCode::Enter, "");
        }
        BeaconRoute::SoloSocket => {
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .record(QuestAction::AttackedNemi);
            give_beacon_core(app);
            let socket = {
                let world = app.world_mut();
                let mut query = world.query::<(&crate::interaction::Target, &Transform)>();
                query
                    .iter(world)
                    .find_map(|(target, transform)| {
                        (*target == crate::interaction::Target::BeaconSocket)
                            .then_some(transform.translation)
                    })
                    .expect("beacon socket target")
            };
            place_player(app, socket + Vec3::new(0.0, 0.905, 1.35));
            assert!(matches!(
                app.world().resource::<Nearby>().0,
                Some((
                    _,
                    InteractionTarget::Quest(crate::interaction::Target::BeaconSocket)
                ))
            ));
            tap_key(app, KeyCode::KeyE, "e");
        }
    }
    app.update();
    assert!(app.world().resource::<Dialogue>().is_open());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .current_objective(REST_BEFORE_THE_RELAY),
        Some(crate::quest::REST_BEFORE_THE_RELAY_OBJECTIVE)
    );
}

fn rest_tip_visible(app: &App) -> bool {
    app.world()
        .resource::<crate::ui::tutorial::TutorialTips>()
        .visible_tip()
        .is_some_and(|tip| tip.id == crate::ui::sleep::REST_TIP_ID)
}

fn has_level_banner(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<crate::ui::level_up::LevelBanner>>()
        .iter(world)
        .next()
        .is_some()
}

fn wait_for_level_banner_to_finish(app: &mut App) {
    step_until(app, 400, |world| {
        world
            .query_filtered::<Entity, With<crate::ui::level_up::LevelBanner>>()
            .iter(world)
            .next()
            .is_none()
    });
    app.update();
}

fn advance_seconds(app: &mut App, seconds: f32) {
    use az::CheckedAs;
    let step_ms =
        u64::try_from(crate::test_app::STEP.as_millis()).expect("headless step fits in u64");
    let ms = (f64::from(seconds) * 1000.0)
        .ceil()
        .checked_as::<u64>()
        .expect("duration fits in u64 ms");
    for _ in 0..ms.div_ceil(step_ms) {
        app.update();
    }
}

fn reload_current_checkpoint(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(app, 1_000, |world| world.actor_data::<Player>().grounded);
    app.update();
}

#[test]
fn rest_tip_waits_for_dialogue_and_level_up_across_every_beacon_route() {
    use crate::ui::tutorial::{TIP_VISIBLE_SECONDS, TutorialTips};
    let interact_key = crate::ui::menu_ui::binding_label(
        &crate::controls::Keybinds::default(),
        crate::controls::Control::Interact,
    );

    for route in [
        BeaconRoute::NemiAfterMeeting,
        BeaconRoute::NemiEarlyHandIn,
        BeaconRoute::SoloSocket,
    ] {
        let mut app = playing_game();
        stage_level_up_on_beacon_restore(&mut app);
        restore_beacon_via(&mut app, route);

        assert!(
            has_level_banner(&mut app),
            "route {route:?}: beacon restoration must trigger a concurrent level-up"
        );
        assert!(
            !rest_tip_visible(&app),
            "route {route:?}: rest tip must wait while dialogue/notice is open"
        );

        // Close dialogue immediately while the level-up banner is still playing.
        tap_key(&mut app, KeyCode::Escape, "");
        app.update();
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert!(
            has_level_banner(&mut app),
            "route {route:?}: level-up banner should still be playing right after closing dialogue"
        );
        assert!(
            !rest_tip_visible(&app),
            "route {route:?}: rest tip must wait until the level-up celebration finishes"
        );

        // Wait for the banner to finish; the tip now gets its full reading window.
        wait_for_level_banner_to_finish(&mut app);
        let (_, opacity) = app
            .world()
            .resource::<TutorialTips>()
            .visible_tip_view()
            .expect("rest tip must show after dialogue and level-up banner finish");
        assert!(
            (opacity - 1.0).abs() < f32::EPSILON,
            "route {route:?}: rest tip must start with full opacity, got {opacity}"
        );
        let displayed = crate::ui::tutorial_popup::format_tip_text(
            &app.world()
                .resource::<TutorialTips>()
                .visible_tip()
                .expect("rest tip visible"),
            app.world().resource::<crate::controls::Keybinds>(),
        );
        assert!(
            displayed.contains(&interact_key),
            "route {route:?}: tip must name current Interact binding: {displayed}"
        );

        // Almost the whole reading window keeps it visible, then it times out cleanly.
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 0.5);
        assert!(
            rest_tip_visible(&app),
            "route {route:?}: reading time must not have burned during dialogue or level-up"
        );
        advance_seconds(&mut app, 1.0);
        assert!(
            !rest_tip_visible(&app),
            "route {route:?}: rest tip must time out without input"
        );
    }
}

#[test]
fn rest_tip_rearms_after_leaving_nivalis_and_survives_cancel_and_failed_save() {
    use crate::save::{SaveNotice, SaveSlot};
    use crate::ui::tutorial::TIP_VISIBLE_SECONDS;

    let mut app = playing_game();
    // Save an earlier active checkpoint before restoring the beacon so we can verify
    // checkpoint replacement behavior on both active and completed saves.
    restore_beacon_via(&mut app, BeaconRoute::NemiAfterMeeting);
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    wait_for_level_banner_to_finish(&mut app);
    assert!(rest_tip_visible(&app));

    // Timeout, then leave Nivalis and return after the re-arm cooldown.
    advance_seconds(&mut app, TIP_VISIBLE_SECONDS + 0.5);
    assert!(!rest_tip_visible(&app));
    place_player(&mut app, Vec3::new(0.0, 0.5, 32.0));
    advance_seconds(&mut app, 2.5);
    assert!(
        !rest_tip_visible(&app),
        "outside Nivalis the tip stays withdrawn"
    );
    place_player(&mut app, TENT_BED_APPROACH);
    app.update();
    assert!(
        rest_tip_visible(&app),
        "returning to Nivalis after cooldown must re-arm the rest tip"
    );

    // Opening the tent bed menu hides the tip; cancelling returns cleanly.
    crate::headless_harness::open_sleep_menu(&mut app, TENT_BED_APPROACH, "tent cot");
    assert!(!rest_tip_visible(&app));
    tap_key(&mut app, KeyCode::Escape, "");
    step_until(&mut app, 100, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert!(
        rest_tip_visible(&app),
        "cancelling the bed menu must resume the rest tip"
    );

    // A failed Sleep and Save write shows an error, leaves the quest active, and writes no save.
    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save dir")
        .to_path_buf();
    app.world_mut().insert_resource(SaveSlot::open(None));
    let staged_progress = {
        let mut progress = *app.world().actor_data::<CharacterProgress>();
        progress.unspent = progress.unspent.max(3);
        app.world_mut().set_player_data(progress);
        progress
    };
    let unspent_before = staged_progress.unspent;
    open_allocation_at_bed(
        &mut app,
        TENT_BED_APPROACH,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    click_allocation_control(
        &mut app,
        AllocationControl::Action(AllocationAction::SpendLater),
    );
    step_until(&mut app, 250, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Could not save.")
    );
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert!(
        rest_tip_visible(&app),
        "a failed save must not retire the rest tip"
    );

    // Restore a writable slot, bank every point via Spend Later, and save cleanly.
    app.world_mut()
        .insert_resource(SaveSlot::open(Some(save_dir)));
    let ranks_before = app.world().actor_data::<AttributeRanks>().clone();
    open_allocation_at_bed(
        &mut app,
        TENT_BED_APPROACH,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    click_allocation_control(
        &mut app,
        AllocationControl::Action(AllocationAction::SpendLater),
    );
    step_until(&mut app, 250, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Game saved.")
    );
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(app.world().actor_data::<AttributeRanks>(), &ranks_before);
    assert!(
        app.world().actor_data::<CharacterProgress>().unspent >= unspent_before,
        "Spend Later must bank every earned point"
    );
    assert!(
        !rest_tip_visible(&app),
        "successful Sleep and Save must retire the rest tip"
    );

    // Reloading the completed checkpoint must never replay the lesson.
    reload_current_checkpoint(&mut app);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert!(
        !rest_tip_visible(&app),
        "completed quest loaded from checkpoint must not replay the rest tip"
    );
}

#[test]
fn rest_tip_and_tracking_are_independent_across_all_combinations() {
    use crate::save::SaveNotice;
    use crate::ui::tutorial::TutorialTips;

    for (tutorials_enabled, tracking_enabled) in
        [(true, true), (true, false), (false, true), (false, false)]
    {
        let mut app = playing_game();
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(tutorials_enabled);
        restore_beacon_via(&mut app, BeaconRoute::NemiAfterMeeting);
        if !tracking_enabled {
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .untrack_quest(REST_BEFORE_THE_RELAY);
        }
        tap_key(&mut app, KeyCode::Escape, "");
        app.update();
        if tutorials_enabled {
            wait_for_level_banner_to_finish(&mut app);
        }
        assert_eq!(
            rest_tip_visible(&app),
            tutorials_enabled,
            "tutorials={tutorials_enabled}, tracking={tracking_enabled}"
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .is_tracked(REST_BEFORE_THE_RELAY),
            tracking_enabled,
            "tutorials={tutorials_enabled}, tracking={tracking_enabled}"
        );

        match (tutorials_enabled, tracking_enabled) {
            (false, false) => {
                // Both disabled: banking all points and Sleep and Save still work.
                let unspent_before = app.world().actor_data::<CharacterProgress>().unspent;
                let ranks_before = app.world().actor_data::<AttributeRanks>().clone();
                if unspent_before > 0 {
                    open_allocation_at_bed(
                        &mut app,
                        TENT_BED_APPROACH,
                        "tent cot",
                        crate::headless_harness::SleepMenuChoice::SleepAndSave,
                    );
                    click_allocation_control(
                        &mut app,
                        AllocationControl::Action(AllocationAction::SpendLater),
                    );
                    step_until(&mut app, 250, |world| {
                        *world.resource::<State<GameState>>().get() == GameState::Playing
                    });
                } else {
                    crate::headless_harness::sleep_through_menu(
                        &mut app,
                        TENT_BED_APPROACH,
                        "tent cot",
                        crate::headless_harness::SleepMenuChoice::SleepAndSave,
                    );
                }
                assert_eq!(
                    app.world().resource::<SaveNotice>().text,
                    Some("Game saved.")
                );
                assert!(app.world().resource::<RunSave>().checkpoint().is_some());
                assert_eq!(app.world().actor_data::<AttributeRanks>(), &ranks_before);
                assert!(
                    app.world()
                        .resource::<QuestJournal>()
                        .is_complete(REST_BEFORE_THE_RELAY)
                );
            }
            (true, false) => {
                // Plain Sleep must not report a saved checkpoint and must retire the tip.
                crate::headless_harness::sleep_through_menu(
                    &mut app,
                    TENT_BED_APPROACH,
                    "tent cot",
                    crate::headless_harness::SleepMenuChoice::Sleep,
                );
                assert_eq!(
                    app.world().resource::<SaveNotice>().text,
                    Some("A new day dawns.")
                );
                assert!(app.world().resource::<RunSave>().checkpoint().is_none());
                assert!(!rest_tip_visible(&app));
                assert!(
                    app.world()
                        .resource::<QuestJournal>()
                        .is_complete(REST_BEFORE_THE_RELAY)
                );
            }
            _ => {}
        }
    }

    // Replacing an active session with an earlier pre-rest checkpoint clears
    // the tip and leaves the quest unstarted until the beacon is restored again.
    let mut rollback_app = playing_game();
    crate::headless_harness::sleep_through_menu(
        &mut rollback_app,
        TENT_BED_APPROACH,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    restore_beacon_via(&mut rollback_app, BeaconRoute::NemiAfterMeeting);
    tap_key(&mut rollback_app, KeyCode::Escape, "");
    rollback_app.update();
    wait_for_level_banner_to_finish(&mut rollback_app);
    assert!(rest_tip_visible(&rollback_app));
    reload_current_checkpoint(&mut rollback_app);
    assert_eq!(
        rollback_app
            .world()
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        None
    );
    assert!(
        !rest_tip_visible(&rollback_app),
        "loading an earlier pre-rest checkpoint must clear the tip"
    );
}

fn assert_restored_skills(
    app: &App,
    expected_skills: &crate::skills::SkillRanks,
    expected_modifiers: &crate::skills::SkillModifiers,
    expected_progress: &CharacterProgress,
    expected_balance: u32,
) {
    use crate::{
        food::Meal,
        skills::{SkillModifiers, SkillRanks},
    };
    assert_eq!(app.world().actor_data::<SkillRanks>(), expected_skills);
    assert_eq!(
        app.world().actor_data::<SkillModifiers>(),
        expected_modifiers
    );
    assert_eq!(
        app.world().actor_data::<CharacterProgress>(),
        expected_progress
    );
    assert_eq!(
        app.world().actor_data::<CharacterProgress>().skill_unspent,
        expected_balance
    );
    assert_eq!(app.world().actor_data::<Meal>(), &Meal::default());
    assert!(app.world().resource::<LevelGains>().0.is_empty());
}

#[test]
fn confirmed_perk_ranks_survive_checkpoint_load_and_combat_death_without_duplicate_points() {
    use crate::{
        content::Skills,
        food::{Meal, MealEffects, PoolBonus},
        save::SaveSlot,
        skills::{SkillModifiers, SkillRanks},
    };

    let mut app = playing_game();
    let skills = app.world().resource::<Skills>().clone();
    let footwork = ContentId::new("footwork");
    let wide_sweep = ContentId::new("wide_sweep");
    assert_eq!(
        app.world().actor_data::<SkillRanks>(),
        &SkillRanks::default()
    );
    assert_eq!(
        app.world().actor_data::<CharacterProgress>().skill_unspent,
        0
    );
    assert_eq!(
        app.world().actor_data::<SkillModifiers>(),
        &SkillModifiers::default()
    );

    let mut ranks = app.world().actor_data::<AttributeRanks>().clone();
    for id in [footwork, wide_sweep] {
        for req in &skills.get(id).expect("catalog skill").ranks[0].requirements {
            let needed = ranks.rank(req.attribute).max(req.minimum);
            ranks = ranks.with_rank(req.attribute, needed);
        }
    }
    let staged_progress = CharacterProgress {
        level: Level::new(6).expect("valid test level"),
        unspent: 4,
        // Level 6 earned three points; the two staged ranks spend two.
        skill_unspent: 1,
        granted_skill_points: 0,
    };
    let staged_skills = SkillRanks::default()
        .with_rank(footwork, 1)
        .with_rank(wide_sweep, 1);
    let expected_modifiers =
        SkillModifiers::derive(&skills, &staged_skills).expect("staged build derives modifiers");
    let expected_balance = staged_progress.skill_unspent;
    let active_meal = Meal::eaten(MealEffects {
        health: Some(PoolBonus::Fortify(5)),
        stamina: None,
        uumma: None,
    });
    app.world_mut().set_player_data((
        ranks,
        staged_progress,
        Experience(0),
        staged_skills.clone(),
        active_meal,
    ));
    app.update();

    record_level_gains(&mut app);
    crate::headless_harness::sleep_through_menu(
        &mut app,
        TENT_BED_APPROACH,
        "tent cot",
        crate::headless_harness::SleepMenuChoice::SleepAndSave,
    );
    assert_restored_skills(
        &app,
        &staged_skills,
        &expected_modifiers,
        &staged_progress,
        expected_balance,
    );

    // Diverge live skills and reapply a temporary meal, then die in combat.
    let diverged = staged_skills.clone().with_rank(footwork, 2);
    app.world_mut().set_player_data((diverged, active_meal));
    let player = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    crate::headless_harness::load_session(&mut app);
    assert_restored_skills(
        &app,
        &staged_skills,
        &expected_modifiers,
        &staged_progress,
        expected_balance,
    );

    // Confirm reloading the saved file from disk restores the same build and
    // balances with no duplicate points or celebration.
    let save_dir = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("smoke save dir")
        .to_path_buf();
    let mut slot = SaveSlot::open(Some(save_dir));
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(slot.load_into(
        0,
        &mut run,
        crate::content::SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: crate::content::test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: &skills,
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    *app.world_mut().resource_mut::<RunSave>() = run;
    crate::headless_harness::load_session(&mut app);
    assert_restored_skills(
        &app,
        &staged_skills,
        &expected_modifiers,
        &staged_progress,
        expected_balance,
    );
}

fn archive_gate_pose(app: &mut App) -> (Entity, Vec3) {
    let entity = app
        .world_mut()
        .query_filtered::<Entity, With<ArchiveGate>>()
        .single(app.world())
        .expect("one archive gate");
    let translation = app
        .world()
        .get::<Transform>(entity)
        .expect("archive gate transform")
        .translation;
    (entity, translation)
}

#[test]
fn shifted_relay_gate_restores_mid_animation_without_accumulating_lift() {
    let mut app = playing_game();
    crate::content::shift_area_origin(
        &mut app.world_mut().resource_mut::<crate::content::Areas>(),
        AreaId::OldRelay,
        Vec3::new(120.0, 35.0, -240.0),
    );
    let bed_id = ContentId::new("test_shifted_relay_bed");
    {
        let mut areas = app.world_mut().resource_mut::<crate::content::Areas>();
        let relay = areas
            .areas
            .iter_mut()
            .find(|definition| definition.id == AreaId::OldRelay)
            .expect("the Old Relay is a required Area");
        relay.beds.push(crate::content::BedDefinition {
            id: bed_id,
            name: "Shifted Relay test bed".into(),
            anchor_local: [0.0, 0.45, -2.65],
            arrival_offset: [0.0, 2.15, 0.0],
        });
    }
    super::power_relay(app.world_mut());
    super::use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, AreaId::OldRelay);
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::OldRelay);

    let bed = {
        let world = app.world_mut();
        let mut beds = world.query::<(Entity, &CheckpointBed, &AreaMember)>();
        let (bed, owner) = beds
            .iter(world)
            .find_map(|(entity, checkpoint, owner)| {
                (checkpoint.0 == bed_id).then_some((entity, *owner))
            })
            .expect("catalog-driven test bed spawns in the Relay");
        assert_eq!(
            world
                .get::<AreaInstance>(owner.0)
                .map(|instance| instance.area),
            Some(AreaId::OldRelay),
            "catalog-driven test bed belongs to the Relay instance"
        );
        bed
    };

    let closed = super::area_point(app.world(), AreaId::OldRelay, GATE_LOCAL);
    let (gate, initial) = archive_gate_pose(&mut app);
    assert!(
        (initial - closed).length() < 0.001,
        "closed gate must anchor at the shifted catalog position {closed}, got {initial}"
    );
    assert_eq!(gate_passage(&mut app), Some(gate));

    super::use_dungeon(&mut app, DungeonTarget::Switch);
    for _ in 0..3 {
        app.update();
    }
    for _ in 0..10 {
        if *app.world().resource::<crate::combat::CombatState>()
            == crate::combat::CombatState::Clear
        {
            break;
        }
        app.update();
    }
    let (_, saved) = archive_gate_pose(&mut app);
    assert_eq!(
        *app.world().resource::<crate::combat::CombatState>(),
        crate::combat::CombatState::Clear,
        "relay combat must be clear before the mid-animation bed save"
    );
    assert!(
        saved.y > closed.y
            && saved.y < closed.y + 3.9
            && !app.world().resource::<DungeonProgress>().gate_open(),
        "gate must be mid-animation before saving, got {saved:?} against closed {closed:?}"
    );

    app.world_mut().write_message(SaveAtBed::new(bed));
    app.update();
    let checkpoint_bed = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .map(|checkpoint| checkpoint.checkpoint_bed());
    assert_eq!(
        checkpoint_bed,
        Some(bed_id),
        "bed save failed: {:?}",
        app.world().resource::<SaveNotice>().text
    );
    let (_, saved) = archive_gate_pose(&mut app);

    // Reload without waiting for grounding so the gate is sampled at the
    // restored height, before another tick of FixedUpdate can lift it far.
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert_eq!(app.world().actor_data::<Player>().area, AreaId::OldRelay);
    let (restored_gate, restored) = archive_gate_pose(&mut app);
    assert!(
        (restored.x - closed.x).abs() < 0.001 && (restored.z - closed.z).abs() < 0.001,
        "restored gate must keep the shifted closed x/z {closed:?}, got {restored:?}"
    );
    assert!(
        restored.y > closed.y && restored.y < closed.y + 3.9,
        "restored gate must resume mid-animation, got {restored:?} against closed {closed:?}"
    );
    assert!(
        restored.y >= saved.y - 0.001 && restored.y <= saved.y + 0.25,
        "restored gate {restored:?} drifted from the saved height {saved:?}"
    );
    assert!(
        !app.world().resource::<DungeonProgress>().gate_open(),
        "restored mid-animation gate must not already be open"
    );
    assert_eq!(gate_passage(&mut app), Some(restored_gate));

    step_until(&mut app, 200, |world| {
        world.resource::<DungeonProgress>().gate_open()
    });
    app.update();
    let (_, opened) = archive_gate_pose(&mut app);
    assert!(
        (opened.x - closed.x).abs() < 0.001 && (opened.z - closed.z).abs() < 0.001,
        "opened gate must keep the shifted closed x/z {closed:?}, got {opened:?}"
    );
    assert!(
        (opened.y - (closed.y + 3.9)).abs() < 0.001,
        "opened gate must sit exactly one lift above closed, got {opened:?} against {closed:?}"
    );
    assert_eq!(gate_passage(&mut app), None);
    assert!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::OpenedArchiveGate),
        "completing the restored lift must record the gate-opening quest event"
    );

    super::use_dungeon(&mut app, DungeonTarget::Switch);
    for _ in 0..10 {
        app.update();
    }
    let (_, settled) = archive_gate_pose(&mut app);
    assert_eq!(
        settled, opened,
        "retriggering the switch after opening must not accumulate lift drift"
    );
}
