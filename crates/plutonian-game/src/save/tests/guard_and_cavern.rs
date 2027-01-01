use super::common::*;
use crate::guard::guard_home;
use crate::quest::{CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, FactId};

#[test]
fn guard_checkpoint_restores_hostility_full_health_and_the_unlooted_corpse() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let west = guard_entity(&mut world, GuardPost::West);
    let east = guard_entity(&mut world, GuardPost::East);
    world.resource_mut::<Hostility>().raise(OUTPOST_GROUP);
    let fight_site = Vec3::new(3.0, 0.0, 1.0);
    let defeated_pose =
        Transform::from_translation(fight_site).with_rotation(Quat::from_rotation_y(1.0));
    world
        .get_mut::<Transform>(west)
        .expect("west pose")
        .translation = fight_site;
    *world.get_mut::<Transform>(east).expect("east pose") = defeated_pose;
    world
        .get_mut::<Health>(west)
        .expect("west health")
        .set_current(90.0);
    world
        .get_mut::<Health>(east)
        .expect("east health")
        .set_current(0.0);
    let (_, _, equipment) =
        crate::content::npc_loadout(&crate::content::test_npcs(), NpcId::Orren, test_items());
    let weapon = equipment
        .get(EquipmentSlot::MainHand)
        .expect("guard weapon");
    let loot = Pickup {
        item: weapon,
        quantity: 1,
    };
    world
        .entity_mut(east)
        .insert((Dead, CorpseLoot::new(weapon, AreaId::NivalisBasin)));
    world
        .get_mut::<ExperienceReward>(west)
        .expect("west XP")
        .player_contributed = true;
    interact_with(&mut world, bed);
    assert_eq!(
        world.get::<CorpseLoot>(east).expect("east loot").stacks,
        [loot]
    );

    let path = dir.path();
    let saved = read_save(&path).expect("guard checkpoint");
    let placements = crate::content::test_relocated_guard_post();
    let (mut rebuilt, _, _, _) = bed_world_with_placements(path, &placements);
    let west = guard_entity(&mut rebuilt, GuardPost::West);
    let east = guard_entity(&mut rebuilt, GuardPost::East);
    rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore guards");
    assert!(rebuilt.resource::<Hostility>().is_hostile(OUTPOST_GROUP));
    let health = rebuilt.get::<Health>(west).expect("west health");
    assert_eq!(health.current(), health.maximum());
    assert_eq!(
        *rebuilt.get::<Transform>(west).expect("west pose"),
        guard_home(
            &crate::content::test_areas(),
            placements.guard_post(GuardPost::West)
        )
    );
    assert!(
        rebuilt
            .get::<ExperienceReward>(west)
            .expect("west XP")
            .player_contributed
    );
    assert_eq!(
        *rebuilt.get::<Transform>(east).expect("east pose"),
        defeated_pose
    );
    assert!(rebuilt.get::<Dead>(east).is_some());
    assert!(rebuilt.get::<Collider>(east).is_none());
    assert_eq!(
        rebuilt.get::<CorpseLoot>(east).expect("east loot").stacks,
        [loot]
    );
    assert_ne!(rebuilt.get::<Visibility>(east), Some(&Visibility::Hidden));
}

#[test]
fn hostile_checkpoint_saves_the_failed_footing_drill_beside_living_orren() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let mut journal = test_journal();
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    journal.record(QuestAction::RanToBeacon);
    let _ = journal.take_completion_xp();
    // The alarm reaction has already failed the drill in the live
    // journal, as its ordering before bed capture guarantees.
    journal.sync_guard_hostility(true);
    let failed_reason = match &journal
        .entries()
        .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
        .expect("failed drill")
        .1
        .outcome
    {
        QuestOutcome::Failed(reason) => reason.clone(),
        outcome => panic!("expected the failed drill, got {outcome:?}"),
    };
    world.insert_resource(journal);
    world.resource_mut::<Hostility>().raise(OUTPOST_GROUP);
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("hostile footing checkpoint");
    assert!(saved.guards_hostile());
    assert_eq!(
        saved.dead_guard_npcs(test_placements()),
        Vec::<NpcId>::new(),
        "Orren stands alive in the hostile checkpoint"
    );

    let mut restored = restore_test_journal(&saved.player.journal);
    restored.sync_dead_npcs(saved.dead_guard_npcs(test_placements()));
    restored.sync_guard_hostility(saved.guards_hostile());
    assert_eq!(
        restored.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Failed)
    );
    assert!(
        matches!(
            &restored
                .entries()
                .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
                .expect("failed drill")
                .1
                .outcome,
            QuestOutcome::Failed(reason) if reason == &failed_reason
        ),
        "the saved failure stays failed on every later load, reason intact"
    );
    assert!(!restored.is_tracked(FIND_YOUR_FOOTING));
    assert!(
        !restored.can_start_on_fact(FIND_YOUR_FOOTING, FactId::new("accepted_find_your_footing"))
    );
    restored.record_fact(FactId::new("reported_find_your_footing"));
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn friendly_checkpoint_restores_the_active_footing_drill_and_its_tracked_steps() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let mut journal = test_journal();
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    journal.record(QuestAction::RanToBeacon);
    journal.record(QuestAction::SprintedToDummy);
    let _ = journal.take_completion_xp();
    world.insert_resource(journal);
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("friendly footing checkpoint");
    assert!(!saved.guards_hostile());
    assert_eq!(
        saved.dead_guard_npcs(test_placements()),
        Vec::<NpcId>::new()
    );
    assert!(
        saved
            .player
            .journal
            .tracked
            .iter()
            .any(|id| id == FIND_YOUR_FOOTING.key()),
        "tracking is captured beside the credited steps"
    );

    let mut restored = restore_test_journal(&saved.player.journal);
    restored.sync_dead_npcs(saved.dead_guard_npcs(test_placements()));
    restored.sync_guard_hostility(saved.guards_hostile());
    assert_eq!(
        restored.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Active)
    );
    assert!(restored.expects(QuestAction::DodgedBesideDummy));
    assert!(restored.is_tracked(FIND_YOUR_FOOTING));
    assert_eq!(restored.take_completion_xp(), 0);
    for action in [
        QuestAction::DodgedBesideDummy,
        QuestAction::ReachedTrainingGround,
        QuestAction::JumpedNarrowFissure,
        QuestAction::SprintJumpedWideFissure,
    ] {
        restored.record(action);
        assert_eq!(restored.take_completion_xp(), 0);
    }
    restored.record_fact(FactId::new("reported_find_your_footing"));
    assert!(restored.is_complete(FIND_YOUR_FOOTING));
    let reward = restored
        .completion_reward(FIND_YOUR_FOOTING)
        .expect("footing reward");
    assert_eq!(restored.take_completion_xp(), reward);
    restored.record_fact(FactId::new("reported_find_your_footing"));
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn dead_orren_guard_checkpoint_hides_the_footing_drill_on_restore() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let east = guard_entity(&mut world, GuardPost::East);
    world
        .get_mut::<Health>(east)
        .expect("east health")
        .set_current(0.0);
    world.entity_mut(east).insert(Dead);
    let mut journal = test_journal();
    assert!(!journal.record_npc_death(NpcId::Orren, "Orren"));
    world.insert_resource(journal);
    interact_with(&mut world, bed);

    let saved_path = dir.path();
    let saved = read_save(&saved_path).expect("dead Orren checkpoint");
    assert!(
        !saved.guards_hostile(),
        "Orren's death is not the hostility alarm"
    );
    assert_eq!(
        saved.dead_guard_npcs(test_placements()),
        [NpcId::Orren],
        "the defeated guard encounter maps back to Orren"
    );

    let (mut rebuilt, _, _, _) = bed_world(path.clone());
    let east = guard_entity(&mut rebuilt, GuardPost::East);
    rebuilt.insert_resource(RunSave(Some(Arc::new(
        read_save(&saved_path).expect("reload"),
    ))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore guards");
    assert!(rebuilt.get::<Dead>(east).is_some());
    assert!(rebuilt.get::<Collider>(east).is_none());

    let mut restored = restore_test_journal(&saved.player.journal);
    restored.sync_dead_npcs(saved.dead_guard_npcs(test_placements()));
    restored.sync_guard_hostility(saved.guards_hostile());
    assert_eq!(restored.status(FIND_YOUR_FOOTING), None);
    assert!(
        !restored.can_start_on_fact(FIND_YOUR_FOOTING, FactId::new("accepted_find_your_footing"))
    );
    restored.record_fact(FactId::new("accepted_find_your_footing"));
    assert_eq!(restored.status(FIND_YOUR_FOOTING), None);
    assert_eq!(
        restored.status(LAST_LIGHT),
        Some(QuestStatus::Active),
        "the main quest is not gated by Orren's death"
    );
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn the_cavern_quest_restores_its_current_step_and_completion_without_repeating_xp() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    let cavern_placements = journal
        .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .expect("cavern defeat requirement")
        .placements;
    for id in cavern_placements.iter().take(4) {
        journal.record_defeat(*id);
    }
    world.insert_resource(journal);
    interact_with(&mut world, bed);

    let checkpoint = read_save(&dir.path()).expect("read the cave quest checkpoint");
    let inspection = crate::save::read_document(&dir.path()).expect("inspect cavern credits");
    let first_id = cavern_placements[0].as_str();
    assert!(
        inspection["journal"]["defeat_credit"]["contain_the_hushcaps"]["defeat_hushcaps"]
            .as_array()
            .expect("credited IDs")
            .iter()
            .any(|id| id == first_id)
    );
    let mut restored = restore_test_journal(&checkpoint.player.journal);
    assert_eq!(
        restored.defeat_count(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
        4
    );
    restored.record_defeat(cavern_placements[0]);
    assert!(
        !restored.defeat_satisfied(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
        "a renewed placement defeated again still counts once"
    );
    restored.record_defeat(cavern_placements[4]);
    assert_eq!(
        restored.defeat_count(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
        5
    );
    // The fifth defeat restores onto the return objective with XP unpaid.
    assert!(!restored.is_complete(CONTAIN_THE_HUSHCAPS));
    assert!(restored.expects_fact(FactId::new("reported_cavern_hushcaps")));
    assert_eq!(restored.take_completion_xp(), 0);
    restored.record_fact(FactId::new("reported_cavern_hushcaps"));
    restored.record_fact(FactId::new("accepted_greet_caravan"));
    assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
    let contain_reward = restored
        .completion_reward(CONTAIN_THE_HUSHCAPS)
        .expect("contain reward");
    assert_eq!(restored.take_completion_xp(), contain_reward);
    assert_eq!(
        restored.status(crate::quest::GREET_THE_CARAVAN),
        Some(QuestStatus::Active)
    );
    restored.record(QuestAction::CaravanArrived);
    assert!(!restored.expects_fact(FactId::new("showed_tovan_mycelium")));
    restored.record_fact(FactId::new("accepted_tovan_mycelium"));
    assert!(restored.expects_fact(FactId::new("showed_tovan_mycelium")));
    restored.record_fact(FactId::new("showed_tovan_mycelium"));
    assert!(restored.is_complete(crate::quest::TOVANS_MYCELIUM));
    assert_eq!(restored.take_completion_xp(), 60);
    world.insert_resource(restored);
    interact_with(&mut world, bed);

    let checkpoint = read_save(&dir.path()).expect("read the completed cave quest checkpoint");
    let mut restored = restore_test_journal(&checkpoint.player.journal);
    assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
    assert!(restored.is_complete(crate::quest::TOVANS_MYCELIUM));
    assert_eq!(
        restored.status(crate::quest::GREET_THE_CARAVAN),
        Some(QuestStatus::Active)
    );
    assert!(restored.has_occurred(QuestAction::CaravanArrived));
    assert_eq!(
        restored.defeat_count(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
        5
    );
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn bed_checkpoint_restores_healed_defeated_and_looted_cave_encounters() {
    let path = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(path.path());
    let damaged = encountered_cave_actors(&mut world);
    let [hushcap, worm, roach] = damaged;
    let moved = world
        .get::<Transform>(hushcap)
        .expect("Hushcap pose")
        .translation
        + Vec3::X;
    world
        .get_mut::<Transform>(hushcap)
        .expect("Hushcap pose")
        .translation = moved;
    world
        .get_mut::<Health>(hushcap)
        .expect("Hushcap health")
        .set_current(23.0);
    world
        .get_mut::<ExperienceReward>(hushcap)
        .expect("Hushcap award")
        .player_contributed = true;
    for defeated in [worm, roach] {
        world
            .get_mut::<Health>(defeated)
            .expect("encounter health")
            .set_current(0.0);
        world.entity_mut(defeated).insert(Dead);
    }
    world
        .get_mut::<CorpseLoot>(roach)
        .expect("roach corpse loot")
        .stacks
        .clear();
    interact_with(&mut world, bed);

    let (mut rebuilt, _, _, _) = bed_world(path.path());
    let [hushcap, worm, roach] = encountered_cave_actors(&mut rebuilt);
    rebuilt.insert_resource(RunSave(Some(Arc::new(
        read_save(&path.path()).expect("load the v6 cave checkpoint"),
    ))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore cave encounters");
    assert_eq!(
        rebuilt
            .get::<Transform>(hushcap)
            .expect("restored Hushcap")
            .translation,
        moved
    );
    let health = rebuilt.get::<Health>(hushcap).expect("restored health");
    assert_eq!(health.current(), health.maximum());
    assert!(
        !rebuilt
            .get::<ExperienceReward>(hushcap)
            .expect("restored reward")
            .player_contributed
    );
    for defeated in [worm, roach] {
        assert!(rebuilt.get::<Dead>(defeated).is_some());
        assert!(rebuilt.get::<Collider>(defeated).is_none());
    }
    // The worm's unlooted stacks are lost at sleep: disposable
    // corpse loot never enters the save format.
    assert!(
        rebuilt
            .get::<CorpseLoot>(worm)
            .expect("worm corpse")
            .is_empty()
    );
    assert!(
        rebuilt
            .get::<CorpseLoot>(roach)
            .expect("roach corpse")
            .is_empty()
    );
    assert_eq!(rebuilt.get::<Visibility>(worm), Some(&Visibility::Hidden));
    assert_eq!(rebuilt.get::<Visibility>(roach), Some(&Visibility::Hidden));
}
