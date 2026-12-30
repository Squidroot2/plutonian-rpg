use super::common::*;

#[test]
fn sleeping_advances_clock_and_renews_only_due_areas() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, player, _) = bed_world_with_placements(dir.path(), placements);
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let guard = guard_entity(&mut world, GuardPost::West);
    let resident = world.spawn((NpcId::Isera, Health::new(64.0))).id();
    let disposable = encounter_entity(&mut world, ContentId::new("relay_junction_worm"));
    let consequential = encounter_entity(&mut world, ContentId::new("near_trail_worm"));
    let actors = [player, nemi, guard, resident, disposable, consequential];
    world
        .resource_mut::<RespawnClock>()
        .last_kill_days
        .insert(AreaId::NivalisBasin, 0);
    for expected in 1..=5 {
        interact_with(&mut world, bed);
        let clock = world.resource::<RespawnClock>();
        assert_eq!(clock.day, expected);
        assert_eq!(clock.last_kill(AreaId::NivalisBasin), Some(0));
    }
    interact_with(&mut world, bed);
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, 6);
    assert_eq!(clock.last_kill(AreaId::NivalisBasin), None);
    let saved_day = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .world
        .world
        .day;
    assert_eq!(saved_day, 6);
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .world
            .world
            .last_kill_days
            .get(&AreaId::NivalisBasin)
            .copied(),
        None
    );

    // Plain sleep also heals every living actor, clears LastDiscovery,
    // emits RenewArea for due areas, and leaves the checkpoint unchanged.
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.last_kill_days.insert(AreaId::ClaraAbbey, 0);
        clock.last_kill_days.insert(AreaId::NivalisBasin, 4);
    }
    for actor in actors {
        world
            .get_mut::<Health>(actor)
            .expect("living actor health")
            .set_current(1.0);
    }
    let discovered = ContentId::new("hushcap_caverns");
    world
        .actor_data_mut::<DiscoveredLocations>()
        .0
        .insert(discovered);
    world.actor_data_mut::<LastDiscovery>().0 = Some(discovered);
    let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(coordinate_rest)
        .expect("sleep without saving system");

    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, 6);
    assert_eq!(clock.last_kill(AreaId::ClaraAbbey), None);
    assert_eq!(clock.last_kill(AreaId::NivalisBasin), Some(4));
    let emitted: Vec<_> = renewals
        .read(world.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(emitted, [AreaId::ClaraAbbey]);
    for actor in actors {
        let health = world.get::<Health>(actor).expect("restored living actor");
        assert_eq!(health.current(), health.maximum());
    }
    assert_eq!(world.actor_data::<LastDiscovery>().0, None);
    assert!(
        world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&discovered)
    );
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep-only must preserve checkpoint")
            .world
            .world
            .day,
        saved_day
    );
}

#[test]
fn sleep_without_saving_then_saving_keeps_disposable_corpse_dead() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let (guard, worm) = stage_corpses(&mut world);
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(coordinate_rest)
        .expect("sleep without saving system");
    assert!(world.get::<Dead>(worm).is_some());
    assert!(world.get::<Health>(worm).expect("worm health").is_empty());
    assert!(
        world
            .get::<CorpseLoot>(worm)
            .expect("cleared worm corpse")
            .is_empty()
    );
    assert_eq!(world.get::<Visibility>(worm), Some(&Visibility::Hidden));
    assert!(world.get::<Dead>(guard).is_some());
    assert!(world.get::<Health>(guard).expect("guard health").is_empty());
    assert_eq!(
        world
            .get::<CorpseLoot>(guard)
            .expect("guard corpse loot")
            .stacks,
        vec![
            Pickup {
                item: ItemKind::Scrap,
                quantity: 2,
            },
            Pickup {
                item: ItemKind::RoachMeat,
                quantity: 1,
            },
        ]
    );
    // A later bed save must still record the cleared kill, so loading
    // that save does not resurrect the worm before area renewal.
    interact_with(&mut world, bed);
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert!(snapshot.actors.encounters[&worm_id].actor.dead);
    assert!(!snapshot.actors.corpse_loot.contains_key(&worm_id));
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    let fresh_worm = find_encounter(&mut fresh, worm_id);
    assert!(fresh.get::<Dead>(fresh_worm).is_some());
    assert!(
        fresh
            .get::<CorpseLoot>(fresh_worm)
            .expect("worm corpse loot")
            .is_empty()
    );
    assert_eq!(
        fresh.get::<Visibility>(fresh_worm),
        Some(&Visibility::Hidden)
    );
}

#[test]
fn rest_before_the_relay_follows_bed_sleep_and_failure_paths() {
    enum Mode {
        SaveAtBed,
        PlainSleep,
        SaveWithAllocation,
        PlainWithAllocation,
        FailedAllocationThenRetry,
        PlainSkillOnly,
        InvalidatedJoint,
        RefusedInnBed,
        MaxLevel,
    }
    for mode in [
        Mode::SaveAtBed,
        Mode::PlainSleep,
        Mode::SaveWithAllocation,
        Mode::PlainWithAllocation,
        Mode::FailedAllocationThenRetry,
        Mode::PlainSkillOnly,
        Mode::InvalidatedJoint,
        Mode::RefusedInnBed,
        Mode::MaxLevel,
    ] {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        let nemi = world
            .query_filtered::<Entity, With<Nemi>>()
            .single(&world)
            .expect("Nemi");
        let expected_xp = world
            .resource::<QuestJournal>()
            .completion_reward(REST_BEFORE_THE_RELAY)
            .expect("rest quest reward");
        complete_last_light(&mut world);

        match mode {
            Mode::SaveAtBed => rest_save_at_bed_mode(&mut world, bed, player, expected_xp),
            Mode::PlainSleep => rest_plain_sleep_mode(&mut world, bed, player, expected_xp),
            Mode::SaveWithAllocation => rest_save_with_allocation_mode(&mut world, bed, player),
            Mode::PlainWithAllocation => rest_plain_with_allocation_mode(&mut world, bed, player),
            Mode::FailedAllocationThenRetry => {
                rest_failed_allocation_mode(&mut world, bed, player, nemi, &dir)
            }
            Mode::PlainSkillOnly => rest_plain_skill_only_mode(&mut world, bed, player),
            Mode::InvalidatedJoint => rest_invalidated_joint_mode(&mut world, bed, player),
            Mode::RefusedInnBed => rest_refused_inn_bed_mode(&mut world, player),
            Mode::MaxLevel => assert_max_level_rest(),
        }
    }
}

fn assert_max_level_rest() {
    for save in [true, false] {
        let dir = TestDirectory::new();
        let (mut w, target_bed, target_player, _) = bed_world(dir.path());
        complete_last_light(&mut w);
        attach_rest_observers(&mut w);
        let staged_xp = Experience(0);
        let staged_progress = CharacterProgress {
            level: crate::level::Level::MAX,
            unspent: 4,
            skill_unspent: crate::skills::earned_skill_points(crate::level::Level::MAX),
            granted_skill_points: 0,
        };
        *w.get_mut::<Experience>(target_player)
            .expect("player experience") = staged_xp;
        *w.get_mut::<CharacterProgress>(target_player)
            .expect("player progress") = staged_progress;
        joint_night(&mut w, target_bed, save, None);
        assert_eq!(w.resource::<RespawnClock>().day, 1);
        assert!(
            w.resource::<QuestJournal>()
                .is_complete(REST_BEFORE_THE_RELAY)
        );
        assert_eq!(
            w.resource_mut::<QuestJournal>().take_completion_xp(),
            0,
            "max-level rest must still drain completion XP once"
        );
        assert_eq!(w.get::<Experience>(target_player), Some(&staged_xp));
        assert_eq!(
            w.get::<CharacterProgress>(target_player),
            Some(&staged_progress)
        );
        assert_eq!(w.resource::<ExperienceNotice>().text, None);
        let events = w.resource::<TestRestEvents>();
        assert_eq!(events.committed, [PlutonianDate::from_day(1)]);
        assert!(events.leveled.is_empty());
        if save {
            let checkpoint = w
                .resource::<RunSave>()
                .checkpoint()
                .expect("max-level save checkpoint");
            assert_eq!(checkpoint.player_experience(), staged_xp);
            assert_eq!(checkpoint.player.progression.level(), staged_progress.level);
            assert_eq!(
                checkpoint.player.progression.skill_balance(),
                staged_progress.skill_unspent
            );
            let mut restored = restore_test_journal(&checkpoint.player.journal);
            assert!(restored.is_complete(REST_BEFORE_THE_RELAY));
            assert_eq!(restored.take_completion_xp(), 0);
        } else {
            assert!(w.resource::<RunSave>().checkpoint().is_none());
        }
    }
}

struct ParityFixture {
    world: World,
    bed: Entity,
    player: Entity,
    nemi: Entity,
    guard: Entity,
    reward: u64,
    staged: (Experience, CharacterProgress),
    expected_xp: Experience,
    projected: CharacterProgress,
    allocation: crate::attributes::ValidatedAllocation,
    seeded: SeededSleepStatuses,
    resident_pickup: ContentId,
    absent_pickup: ContentId,
    kept_pickup: ContentId,
    absent_area: AreaId,
    resident_shop: ShopId,
    r_entity: Entity,
}

fn stage_morning_parity_world(dir: &TestDirectory) -> ParityFixture {
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.init_resource::<crate::statuses::StatusEventLog>();
    attach_rest_observers(&mut world);
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let guard = find_encounter(&mut world, EncounterId::Guard(GuardPost::West));
    let _ = complete_last_light(&mut world);
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let staged = stage_banked_rest(&mut world, player);
    let (expected_xp, projected) = projected_after_rest(&world, player);
    let allocation =
        joint_allocation_for(&world, player, [1, 0, 0, 0, 0, 1, 0], &[("footwork", 1)]);
    let seeded = seed_sleep_statuses(&mut world, player, nemi, guard);
    assert!(
        world
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(99)))
    );
    let placements = world.resource::<Placements>().clone();
    let resident_pickup = placements
        .renewing_pickups(AreaId::NivalisBasin)
        .next()
        .expect("renewing Nivalis Basin pickup")
        .id;
    let absent_entry = placements
        .pickups()
        .find(|entry| entry.renews && entry.area != AreaId::NivalisBasin)
        .expect("renewing pickup outside Nivalis Basin");
    let absent_area = absent_entry.area;
    let absent_pickup = absent_entry.id;
    let kept_pickup = placements
        .pickups()
        .find(|entry| !entry.renews)
        .expect("one-time pickup")
        .id;
    for id in [resident_pickup, absent_pickup, kept_pickup] {
        world.resource_mut::<CollectedPickups>().0.insert(id);
    }
    let resident_shop = ShopId::new("tovan");
    let mut r_merch = Merchant::new(resident_shop, BTreeMap::from([(ItemKind::Scrap, 6)]), 200);
    r_merch.apply_saved(&SavedMerchant {
        stock: BTreeMap::from([(ItemKind::Scrap, 2)]),
        purse: 240,
        restock_started_day: Some(0),
    });
    let r_entity = world.spawn(r_merch).id();
    capture_area_records(&mut world, absent_area);
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = RESPAWN_DAYS - 1;
        clock.last_kill_days.insert(AreaId::NivalisBasin, 0);
        clock.last_kill_days.insert(absent_area, 0);
        clock.gathered_pickup_days.insert(resident_pickup, 0);
        clock.gathered_pickup_days.insert(absent_pickup, 0);
    }
    ParityFixture {
        world,
        bed,
        player,
        nemi,
        guard,
        reward,
        staged,
        expected_xp,
        projected,
        allocation,
        seeded,
        resident_pickup,
        absent_pickup,
        kept_pickup,
        absent_area,
        resident_shop,
        r_entity,
    }
}

fn assert_saved_and_reloaded_morning(
    world: &mut World,
    dir: &TestDirectory,
    bed: Entity,
    expected_xp: Experience,
    expected_progress: CharacterProgress,
    allocation: &crate::attributes::ValidatedAllocation,
    (resident_pickup, absent_pickup, kept_pickup): (ContentId, ContentId, ContentId),
    (resident_shop, absent_area): (ShopId, AreaId),
) {
    let saved = read_save(&dir.path()).expect("disk checkpoint");
    assert_eq!(saved.world.world.day, RESPAWN_DAYS);
    assert!(saved.world.world.last_kill_days.is_empty());
    assert!(saved.world.world.gathered_pickup_days.is_empty());
    assert!(!saved.world.collected_pickups.contains(&resident_pickup));
    assert!(!saved.world.collected_pickups.contains(&absent_pickup));
    assert!(saved.world.collected_pickups.contains(&kept_pickup));
    assert_eq!(saved.player_experience(), expected_xp);
    assert_eq!(saved.player.progression.level(), expected_progress.level);
    assert_eq!(saved.player.progression.ranks(), *allocation.ranks());
    assert_eq!(saved.player.progression.skill_ranks(), *allocation.skills());
    assert_eq!(
        saved.player.progression.skill_balance(),
        expected_progress.skill_unspent
    );
    assert_eq!(saved.player.meal, Meal::default());
    assert_eq!(
        saved
            .merchant(resident_shop)
            .expect("saved resident shop")
            .stock
            .get(&ItemKind::Scrap),
        Some(&6)
    );
    let mut restored_journal = restore_test_journal(&saved.player.journal);
    assert!(restored_journal.has_occurred(QuestAction::RestedAtBed));
    assert_eq!(restored_journal.take_completion_xp(), 0);

    // Death reload matches live and saved morning across both Area lifetimes.
    let saved_collected = saved.world.collected_pickups.clone();
    let saved_arc = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("checkpoint arc");
    let saved_bytes = fs::read(dir.path()).expect("saved file bytes");
    let (mut fresh, _, _, _) = bed_world(dir.path());
    init_session_reset_resources(&mut fresh);
    fresh.insert_resource(RunSave(Some(Arc::new(saved))));
    reset_session(&mut fresh);
    assert_eq!(fresh.resource::<RespawnClock>().day, RESPAWN_DAYS);
    assert_eq!(fresh.resource::<CollectedPickups>().0, saved_collected);
    assert!(fresh.resource::<RespawnClock>().last_kill_days.is_empty());
    assert!(
        fresh
            .resource::<RespawnClock>()
            .gathered_pickup_days
            .is_empty()
    );
    assert!(fresh.resource::<LiveAreaRecords>().is_absent(absent_area));

    // Plain sleep afterwards preserves the rollback checkpoint Arc and bytes.
    world.resource_mut::<TestRestEvents>().committed.clear();
    world.resource_mut::<TestRestEvents>().leveled.clear();
    joint_night(world, bed, false, None);
    assert_eq!(world.resource::<RespawnClock>().day, RESPAWN_DAYS + 1);
    assert_eq!(
        world.resource::<TestRestEvents>().committed,
        [PlutonianDate::from_day(RESPAWN_DAYS + 1)]
    );
    assert!(world.resource::<TestRestEvents>().leveled.is_empty());
    let preserved = world.resource::<RunSave>().0.clone().expect("retained arc");
    assert!(Arc::ptr_eq(&preserved, &saved_arc));
    assert_eq!(fs::read(dir.path()).expect("unchanged bytes"), saved_bytes);
}

#[test]
fn saved_morning_live_morning_and_death_reload_match_across_domains() {
    let dir = TestDirectory::new();
    let ParityFixture {
        mut world,
        bed,
        player,
        nemi,
        guard,
        reward,
        staged,
        expected_xp,
        projected,
        allocation,
        seeded,
        resident_pickup,
        absent_pickup,
        kept_pickup,
        absent_area,
        resident_shop,
        r_entity,
    } = stage_morning_parity_world(&dir);

    // Failed write leaves live state untouched and emits no success events.
    world.insert_resource(SaveSlot::open(None));
    joint_night(&mut world, bed, true, Some(allocation.clone()));
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, RESPAWN_DAYS - 1);
    assert_eq!(world.get::<Experience>(player), Some(&staged.0));
    assert_eq!(world.get::<CharacterProgress>(player), Some(&staged.1));
    assert_sleep_statuses_preserved(
        &mut world,
        &seeded,
        (player, nemi, guard),
        99,
        "failed write",
    );
    assert!(world.resource::<TestRestEvents>().committed.is_empty());
    assert!(world.resource::<TestRestEvents>().leveled.is_empty());

    // Retry succeeds and emits each event and renewal message once.
    let mut area_cursor = world.resource::<Messages<RenewArea>>().get_cursor_current();
    let mut pickup_cursor = world
        .resource::<Messages<RenewPickup>>()
        .get_cursor_current();
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));
    joint_night(&mut world, bed, true, Some(allocation.clone()));
    assert_eq!(world.resource::<SaveNotice>().text, Some("Game saved."));
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!("+{reward} XP"))
    );
    assert_eq!(
        world.resource::<TestRestEvents>().committed,
        [PlutonianDate::from_day(RESPAWN_DAYS)]
    );
    assert_eq!(world.resource::<TestRestEvents>().leveled.len(), 1);
    assert!(world.resource::<TestRestEvents>().leveled[0].from_rest);
    assert_eq!(world.resource::<RespawnClock>().day, RESPAWN_DAYS);
    assert!(
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::RestedAtBed)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_sleep_statuses_cleared(&mut world, 99, "saved morning");
    let expected_progress = CharacterProgress {
        level: projected.level,
        unspent: allocation.remaining_points(),
        skill_unspent: allocation.remaining_skill_points(),
        granted_skill_points: projected.granted_skill_points,
    };
    assert_joint_morning(
        &world,
        player,
        allocation.ranks(),
        allocation.skills(),
        expected_progress,
        expected_xp,
    );
    let renewed_areas: Vec<_> = area_cursor
        .read(world.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(renewed_areas, [AreaId::NivalisBasin]);
    let renewed_pickups: Vec<_> = pickup_cursor
        .read(world.resource::<Messages<RenewPickup>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(renewed_pickups, [resident_pickup]);
    let live_collected = world.resource::<CollectedPickups>().0.clone();
    assert!(!live_collected.contains(&absent_pickup));
    assert!(live_collected.contains(&kept_pickup));
    assert_eq!(
        world
            .get::<Merchant>(r_entity)
            .expect("resident merchant")
            .stock_of(ItemKind::Scrap),
        6
    );

    assert_saved_and_reloaded_morning(
        &mut world,
        &dir,
        bed,
        expected_xp,
        expected_progress,
        &allocation,
        (resident_pickup, absent_pickup, kept_pickup),
        (resident_shop, absent_area),
    );
}

#[test]
fn committed_nights_clear_statuses_failed_nights_and_loads_start_clean() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.init_resource::<crate::statuses::StatusEventLog>();
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("fixture Nemi");
    let guard = find_encounter(&mut world, EncounterId::Guard(GuardPost::West));

    // An earlier checkpoint exists before anything goes wrong.
    interact_with(&mut world, bed);
    let earlier = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("earlier checkpoint")
        .clone();
    assert_eq!(earlier.player.meal, Meal::default());
    let earlier_day = world.resource::<RespawnClock>().day;

    let seeded = seed_sleep_statuses(&mut world, player, nemi, guard);
    assert!(
        world
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(42)))
    );
    let actors = (player, nemi, guard);

    // Projection is read-only: previewing a night mutates nothing live.
    let projected = project_rest(
        world.resource::<QuestJournal>(),
        world.get::<Experience>(player).expect("player experience"),
        world
            .get::<CharacterProgress>(player)
            .expect("player progress"),
    );
    drop(projected);
    assert_sleep_statuses_preserved(&mut world, &seeded, actors, 42, "projection");

    // Failed validation: an unlearnable build never commits the night.
    let valid_skills = world
        .get::<SkillRanks>(player)
        .expect("player skills")
        .clone();
    world
        .entity_mut(player)
        .insert(SkillRanks::default().with_rank(ContentId::new("removed_perk"), 1));
    interact_with(&mut world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, earlier_day);
    assert_sleep_statuses_preserved(&mut world, &seeded, actors, 42, "failed validation");
    world.entity_mut(player).insert(valid_skills);

    // Failed write: no slot, no commit; retrying below must still work.
    world.insert_resource(SaveSlot::open(None));
    interact_with(&mut world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, earlier_day);
    assert_sleep_statuses_preserved(&mut world, &seeded, actors, 42, "failed write");
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));

    // Loading the earlier checkpoint after those failures starts clean.
    assert_checkpoint_restoration_starts_clean(&dir, earlier);

    // Successful Sleep and Save commits the same morning live and on disk.
    interact_with(&mut world, bed);
    assert_sleep_statuses_cleared(&mut world, 42, "sleep and save");
    let morning = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("morning checkpoint")
        .clone();
    assert_eq!(morning.player.meal, Meal::default());
    assert_eq!(
        read_save(&dir.path())
            .expect("disk morning checkpoint")
            .player
            .meal,
        Meal::default()
    );
    let retained_arc = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("morning checkpoint arc");

    // Plain Sleep clears live effects and the meal, retaining the checkpoint.
    seed_sleep_statuses(&mut world, player, nemi, guard);
    world.write_message(SleepWithoutSaving::new(bed));
    world.run_system_once(coordinate_rest).expect("plain sleep");
    assert_sleep_statuses_cleared(&mut world, 42, "plain sleep");
    let active = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("retained checkpoint");
    assert!(
        Arc::ptr_eq(&active, &retained_arc),
        "plain sleep replaced the checkpoint"
    );
    assert_eq!(active.world.world.day, morning.world.world.day);
    assert!(world.resource::<RespawnClock>().day > morning.world.world.day);

    // The morning checkpoint likewise restores no temporary effects.
    assert_checkpoint_restoration_starts_clean(&dir, morning);
}

/// Nivalis Basin renews on the night the clock reaches `RESPAWN_DAYS`; only then
/// does a disposable group there forget the player.
#[test]
fn group_alarms_follow_renewal_through_sleep_reload_and_a_new_game() {
    use crate::hostility::tests::{PATROL_CAMP, STORY_CAMP};

    let alarms = |world: &World| {
        let hostility = world.resource::<Hostility>();
        [STORY_CAMP, PATROL_CAMP, OUTPOST_GROUP].map(|group| hostility.is_hostile(group))
    };

    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world.resource_mut::<Hostility>().raise(STORY_CAMP);
    world.resource_mut::<Hostility>().raise(PATROL_CAMP);
    world
        .resource_mut::<RespawnClock>()
        .last_kill_days
        .insert(AreaId::NivalisBasin, 0);
    let reload = |world: &World| {
        let checkpoint = world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved");
        let saved = read_save(&dir.path()).expect("written checkpoint");
        assert_eq!(
            checkpoint.world.world.hostile_groups,
            saved.world.world.hostile_groups
        );
        let (mut rebuilt, ..) = bed_world(dir.path());
        rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("restore alarms");
        rebuilt
    };

    interact_with(&mut world, bed);
    assert_eq!(alarms(&world), [true, true, false]);
    assert_eq!(alarms(&reload(&world)), [true, true, false]);

    world.resource_mut::<RespawnClock>().day = RESPAWN_DAYS - 1;
    interact_with(&mut world, bed);
    assert_eq!(alarms(&world), [true, false, false]);
    let mut reloaded = reload(&world);
    assert_eq!(alarms(&reloaded), [true, false, false]);

    // Plain sleep renews through its own path: the next bed save, on a night
    // with nothing due, must not bring the forgotten alarm back.
    world.resource_mut::<Hostility>().raise(PATROL_CAMP);
    let mut clock = world.resource_mut::<RespawnClock>();
    let due_from = clock.day + 1 - RESPAWN_DAYS;
    clock.last_kill_days.insert(AreaId::NivalisBasin, due_from);
    world.write_message(SleepWithoutSaving::new(bed));
    world.run_system_once(coordinate_rest).expect("plain sleep");
    assert_eq!(alarms(&world), [true, false, false]);
    interact_with(&mut world, bed);
    assert_eq!(alarms(&reload(&world)), [true, false, false]);

    init_session_reset_resources(&mut reloaded);
    reloaded.insert_resource(test_items().clone());
    reloaded.insert_resource(RunSave::default());
    reset_session(&mut reloaded);
    assert_eq!(alarms(&reloaded), [false; 3]);
}

/// A gathered renewing pickup regrows on its own gathered-day cooldown:
/// encounter renewal before it is due leaves it gathered, its regrowth
/// does not renew encounters, plain sleep leaves the checkpoint alone,
/// and reloading that checkpoint restores the original cooldown.
#[test]
fn pickup_regrowth_and_encounter_renewal_never_reset_each_other() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let placements = world.resource::<Placements>().clone();
    let renewing = placements
        .renewing_pickups(AreaId::NivalisBasin)
        .next()
        .expect("a renewing Nivalis Basin pickup")
        .id;
    let kept = placements
        .pickups()
        .find(|entry| !entry.renews)
        .expect("a one-time pickup")
        .id;
    world.resource_mut::<CollectedPickups>().0.insert(renewing);
    world.resource_mut::<CollectedPickups>().0.insert(kept);

    // Encounter renewal comes first: killed on day 0 and gathered on
    // day 2, sleeping into RESPAWN_DAYS renews only the encounters.
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = RESPAWN_DAYS - 1;
        clock.last_kill_days.insert(AreaId::NivalisBasin, 0);
        clock.gathered_pickup_days.insert(renewing, 2);
    }
    let mut area_renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
    let mut pickup_renewals = world
        .resource::<Messages<RenewPickup>>()
        .get_cursor_current();
    interact_with(&mut world, bed);
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, RESPAWN_DAYS);
    assert_eq!(clock.last_kill(AreaId::NivalisBasin), None);
    assert_eq!(
        clock.gathered_pickup_day(renewing),
        Some(2),
        "encounter renewal must not touch the pickup cooldown"
    );
    let area_emitted: Vec<_> = area_renewals
        .read(world.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(area_emitted, [AreaId::NivalisBasin]);
    assert!(
        pickup_renewals
            .read(world.resource::<Messages<RenewPickup>>())
            .next()
            .is_none()
    );
    let saved_arc = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("bed checkpoint");
    assert!(saved_arc.world.collected_pickups.contains(&renewing));
    assert!(saved_arc.world.collected_pickups.contains(&kept));
    assert_eq!(
        saved_arc.world.world.gathered_pickup_days.get(&renewing),
        Some(&2)
    );

    // Pickup regrowth comes next, while a fresh kill keeps the area
    // unrenewed: plain sleep regrows only the pickup and preserves the
    // checkpoint taken above.
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.gathered_pickup_days.insert(renewing, 0);
        clock
            .last_kill_days
            .insert(AreaId::NivalisBasin, RESPAWN_DAYS);
    }
    let mut area_cursor = world.resource::<Messages<RenewArea>>().get_cursor_current();
    let mut pickup_cursor = world
        .resource::<Messages<RenewPickup>>()
        .get_cursor_current();
    world.write_message(SleepWithoutSaving::new(bed));
    world.run_system_once(coordinate_rest).expect("plain sleep");
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.gathered_pickup_day(renewing), None);
    assert_eq!(
        clock.last_kill(AreaId::NivalisBasin),
        Some(RESPAWN_DAYS),
        "pickup regrowth must not touch the kill clock"
    );
    let pickup_emitted: Vec<_> = pickup_cursor
        .read(world.resource::<Messages<RenewPickup>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(pickup_emitted, [renewing]);
    assert!(
        area_cursor
            .read(world.resource::<Messages<RenewArea>>())
            .next()
            .is_none(),
        "pickup regrowth alone must never emit RenewArea"
    );
    let preserved = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("checkpoint preserved by plain sleep");
    assert!(Arc::ptr_eq(&preserved, &saved_arc));
    assert_eq!(preserved.world.world.day, RESPAWN_DAYS);

    // Reloading the earlier checkpoint restores its original progress:
    // the pickup is gathered again on its day-2 cooldown.
    let (mut fresh, _, _, _) = bed_world(dir.path());
    init_session_reset_resources(&mut fresh);
    fresh.insert_resource(RunSave(Some(saved_arc.clone())));
    reset_session(&mut fresh);
    let clock = fresh.resource::<RespawnClock>();
    assert_eq!(clock.day, RESPAWN_DAYS);
    assert_eq!(clock.gathered_pickup_day(renewing), Some(2));
    assert!(fresh.resource::<CollectedPickups>().0.contains(&renewing));
    assert!(fresh.resource::<CollectedPickups>().0.contains(&kept));

    // A checkpoint that is already due on load (its gathered day is a
    // full period behind its world day) restores the source exactly
    // once: the session reset spends the cooldown before any Area
    // spawns, while one-time pickups stay collected.
    let mut due_save = (*saved_arc).clone();
    due_save
        .world
        .world
        .gathered_pickup_days
        .insert(renewing, 0);
    let (mut fresh, _, _, _) = bed_world(dir.path());
    init_session_reset_resources(&mut fresh);
    fresh.insert_resource(RunSave(Some(Arc::new(due_save))));
    reset_session(&mut fresh);
    let clock = fresh.resource::<RespawnClock>();
    assert_eq!(clock.gathered_pickup_day(renewing), None);
    assert!(
        !fresh.resource::<CollectedPickups>().0.contains(&renewing),
        "a due source is restored, not gathered"
    );
    assert!(fresh.resource::<CollectedPickups>().0.contains(&kept));
}
