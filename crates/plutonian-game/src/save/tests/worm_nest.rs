use super::common::*;

#[test]
fn worm_nest_kill_tracking_ignores_consequential_and_stays_isolated() {
    let dir = TestDirectory::new();
    let placements = worm_nest_renewal_placements();
    let (mut world, _, _, _) = bed_world_with_placements(dir.path(), &placements);
    init_session_reset_resources(&mut world);
    world.resource_mut::<RespawnClock>().day = 3;

    kill_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("nest_consequential")),
        AreaId::WormNest,
        vec![],
    );
    assert_eq!(
        world.resource::<RespawnClock>().last_kill(AreaId::WormNest),
        None
    );

    kill_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("nest_disposable")),
        AreaId::WormNest,
        vec![],
    );
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.last_kill(AreaId::WormNest), Some(3));
    assert_eq!(clock.last_kill(AreaId::NivalisBasin), None);
    assert_eq!(clock.last_kill(AreaId::OldRelay), None);
}

#[test]
fn worm_nest_renewal_threshold_for_sleep_save_title_load_and_death_rollback() {
    let dir = TestDirectory::new();
    let placements = worm_nest_renewal_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), &placements);
    init_session_reset_resources(&mut world);

    let nest_disposable = EncounterId::Added(ContentId::new("nest_disposable"));
    let nest_consequential = EncounterId::Added(ContentId::new("nest_consequential"));
    let surface_worm = EncounterId::Added(ContentId::new("near_trail_worm"));
    let relay_roach = EncounterId::Added(ContentId::new("relay_roach"));

    kill_encounter(&mut world, nest_disposable, AreaId::WormNest, vec![]);
    kill_encounter(
        &mut world,
        nest_consequential,
        AreaId::WormNest,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 1,
        }],
    );
    world.resource_mut::<RespawnClock>().day = 3;
    kill_encounter(&mut world, surface_worm, AreaId::NivalisBasin, vec![]);
    world.resource_mut::<RespawnClock>().day = 4;
    kill_encounter(&mut world, relay_roach, AreaId::OldRelay, vec![]);

    interact_with(&mut world, bed);
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("pre-threshold checkpoint")
        .clone();
    assert_eq!(checkpoint.world.world.day, 5);
    assert_eq!(
        checkpoint
            .world
            .world
            .last_kill_days
            .get(&AreaId::WormNest)
            .copied(),
        Some(0)
    );
    assert_eq!(
        checkpoint
            .world
            .world
            .last_kill_days
            .get(&AreaId::NivalisBasin)
            .copied(),
        Some(3)
    );
    assert_eq!(
        checkpoint
            .world
            .world
            .last_kill_days
            .get(&AreaId::OldRelay)
            .copied(),
        Some(4)
    );

    let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving reaches threshold");
    let emitted: Vec<_> = renewals
        .read(world.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(emitted, [AreaId::WormNest]);
    world
        .run_system_once(crate::content::renew_encounters)
        .expect("renew Worm Nest disposables on sleep");

    let live_clock = world.resource::<RespawnClock>();
    assert_eq!(live_clock.day(), RESPAWN_DAYS);
    assert_eq!(live_clock.last_kill(AreaId::WormNest), None);
    assert_eq!(live_clock.last_kill(AreaId::NivalisBasin), Some(3));
    assert_eq!(live_clock.last_kill(AreaId::OldRelay), Some(4));
    let renewed_nest = find_encounter(&mut world, nest_disposable);
    let consequential_entity = find_encounter(&mut world, nest_consequential);
    let surface_entity = find_encounter(&mut world, surface_worm);
    let relay_entity = find_encounter(&mut world, relay_roach);
    assert!(world.get::<Dead>(renewed_nest).is_none());
    assert!(world.get::<Dead>(consequential_entity).is_some());
    assert!(world.get::<Dead>(surface_entity).is_some());
    assert!(world.get::<Dead>(relay_entity).is_some());

    // Death rollback restores the pre-sleep checkpoint clock and defeated nest disposable.
    let morning_dir = TestDirectory::new();
    let mut rolled_back = reload_with_placements(&morning_dir, &placements, checkpoint.clone());
    assert_eq!(rolled_back.resource::<RespawnClock>().day(), 5);
    assert_eq!(
        rolled_back
            .resource::<RespawnClock>()
            .last_kill(AreaId::WormNest),
        Some(0)
    );
    let rolled_nest = find_encounter(&mut rolled_back, nest_disposable);
    assert!(rolled_back.get::<Dead>(rolled_nest).is_some());

    assert_threshold_bed_save_survives_title_load(
        &mut rolled_back,
        &placements,
        &morning_dir,
        nest_disposable,
        nest_consequential,
        surface_worm,
        relay_roach,
    );
}

fn assert_threshold_bed_save_survives_title_load(
    rolled_back: &mut World,
    placements: &Placements,
    morning_dir: &TestDirectory,
    nest_disposable: EncounterId,
    nest_consequential: EncounterId,
    surface_worm: EncounterId,
    relay_roach: EncounterId,
) {
    // Bed save at the threshold commits the renewed Worm Nest to the checkpoint and survives title load.
    *rolled_back.resource_mut::<RespawnClock>() = RespawnClock {
        day: RESPAWN_DAYS - 1,
        last_kill_days: BTreeMap::from([
            (AreaId::NivalisBasin, 3),
            (AreaId::OldRelay, 4),
            (AreaId::WormNest, 0),
        ]),
        gathered_pickup_days: BTreeMap::new(),
        auditor_meeting_day: None,
    };
    let mut bed_renewals = rolled_back
        .resource::<Messages<RenewArea>>()
        .get_cursor_current();
    let rolled_bed = rolled_back
        .query_filtered::<Entity, With<CheckpointBed>>()
        .single(rolled_back)
        .expect("rolled-back bed");
    interact_with(rolled_back, rolled_bed);
    let bed_emitted: Vec<_> = bed_renewals
        .read(rolled_back.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(bed_emitted, [AreaId::WormNest]);

    let mut slot = SaveSlot::open(Some(morning_dir.0.clone()));
    let mut loaded_run = RunSave::default();
    assert!(slot.load_into(
        0,
        &mut loaded_run,
        SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements,
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    let loaded_snapshot = loaded_run
        .checkpoint()
        .expect("saved morning checkpoint")
        .clone();
    assert_eq!(loaded_snapshot.world.world.day, RESPAWN_DAYS);
    assert_eq!(
        loaded_snapshot
            .world
            .world
            .last_kill_days
            .get(&AreaId::WormNest)
            .copied(),
        None
    );
    assert_eq!(
        loaded_snapshot
            .world
            .world
            .last_kill_days
            .get(&AreaId::NivalisBasin)
            .copied(),
        Some(3)
    );
    assert_eq!(
        loaded_snapshot
            .world
            .world
            .last_kill_days
            .get(&AreaId::OldRelay)
            .copied(),
        Some(4)
    );
    assert!(
        !loaded_snapshot
            .actors
            .encounters
            .contains_key(&nest_disposable)
    );
    assert!(
        loaded_snapshot.actors.encounters[&nest_consequential]
            .actor
            .dead
    );

    let mut title_loaded =
        reload_with_placements(&TestDirectory::new(), placements, loaded_snapshot);
    assert_eq!(
        title_loaded
            .resource::<RespawnClock>()
            .last_kill(AreaId::WormNest),
        None
    );
    let title_nest = find_encounter(&mut title_loaded, nest_disposable);
    let title_consequential = find_encounter(&mut title_loaded, nest_consequential);
    let title_surface = find_encounter(&mut title_loaded, surface_worm);
    let title_relay = find_encounter(&mut title_loaded, relay_roach);
    assert!(title_loaded.get::<Dead>(title_nest).is_none());
    assert!(title_loaded.get::<Dead>(title_consequential).is_some());
    assert!(title_loaded.get::<Dead>(title_surface).is_some());
    assert!(title_loaded.get::<Dead>(title_relay).is_some());
}

#[test]
fn validation_rejects_future_kill_day_in_any_area() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut snapshot = read_save(&dir.path()).expect("read valid snapshot");
    snapshot
        .world
        .world
        .last_kill_days
        .insert(AreaId::WormNest, snapshot.world.world.day + 1);
    assert!(!snapshot.is_valid());
    snapshot
        .world
        .world
        .last_kill_days
        .remove(&AreaId::WormNest);
    snapshot
        .world
        .world
        .last_kill_days
        .insert(AreaId::InnCellar, snapshot.world.world.day + 1);
    assert!(!snapshot.is_valid());
    snapshot
        .world
        .world
        .last_kill_days
        .remove(&AreaId::InnCellar);
    snapshot
        .world
        .world
        .last_kill_days
        .insert(AreaId::ClaraAbbey, snapshot.world.world.day + 1);
    assert!(!snapshot.is_valid());
}
