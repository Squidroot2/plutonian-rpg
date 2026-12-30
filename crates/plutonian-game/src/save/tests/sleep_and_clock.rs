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
        .run_system_once(sleep_without_saving)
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
        .run_system_once(sleep_without_saving)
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
        }
    }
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
    world
        .run_system_once(sleep_without_saving)
        .expect("plain sleep");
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
    world
        .run_system_once(sleep_without_saving)
        .expect("plain sleep");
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
    world
        .run_system_once(sleep_without_saving)
        .expect("plain sleep");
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
