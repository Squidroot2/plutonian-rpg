use super::common::*;

#[test]
fn interior_bed_save_captures_resident_and_absent_world_state() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let world = &mut fixture.world;

    interact_with(world, fixture.interior_bed);

    assert_eq!(world.resource::<SaveNotice>().text, Some("Game saved."));
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, RESTOCK_DAYS);
    assert_eq!(clock.last_kill(AreaId::NivalisBasin), None);
    assert_eq!(clock.last_kill(AreaId::OldRelay), Some(RESTOCK_DAYS - 2));
    assert!(
        world
            .get::<Health>(fixture.resident_worm)
            .expect("resident worm health")
            .is_full(),
        "sleep healed the resident interior actor"
    );
    assert!(
        world
            .get::<Health>(fixture.player)
            .expect("player health")
            .is_full()
    );
    assert!(!world.actor_data::<Meal>().has_eaten());
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("interior checkpoint")
        .clone();
    assert_eq!(checkpoint.player.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(checkpoint.world.world.day, RESTOCK_DAYS);
    assert!(
        checkpoint
            .world
            .world
            .hostile_groups
            .is_hostile(OUTPOST_GROUP),
        "hostility while Nivalis Basin is absent"
    );
    assert!(
        checkpoint
            .world
            .world
            .unlocked_shops
            .contains(&ShopId::new("tovan"))
    );
    assert_eq!(checkpoint.gear.scrip.0, 42);
    assert!(checkpoint.gear.inventory.count(ItemKind::Scrap) >= 2);
    assert_eq!(checkpoint.player_experience(), fixture.staging.experience);
    assert_eq!(checkpoint.player.progression.level(), fixture.staging.level);
    assert_eq!(checkpoint.player.meal, Meal::default());
    assert!(
        !checkpoint
            .world
            .collected_pickups
            .contains(&fixture.staging.renewing_pickup)
    );
    let actors = &checkpoint.actors;
    let nemi = actors.npcs.get(&NpcId::Nemi).expect("absent Nemi");
    assert!(!nemi.actor.dead);
    assert_eq!(nemi.actor.position, [1.0, 2.0, 3.0]);
    let innkeeper = actors
        .npcs
        .get(&NpcId::Innkeeper)
        .expect("absent innkeeper");
    assert!(innkeeper.actor.dead);
    assert_eq!(innkeeper.corpse_loot.scrip, 18);
    assert!(actors.experience.npc_contributions.contains(&NpcId::Nemi));
    let guard_id = EncounterId::Guard(GuardPost::West);
    assert!(
        actors
            .experience
            .encounter_contributions
            .contains(&guard_id),
        "absent guard contribution survives"
    );
    assert!(
        !actors
            .encounters
            .get(&guard_id)
            .expect("absent guard")
            .actor
            .dead
    );
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    assert!(actors.encounters[&worm_id].actor.dead);
    assert_eq!(
        actors.corpse_loot[&worm_id].stacks,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 3,
        }]
    );
    assert_eq!(actors.corpse_loot[&worm_id].scrip, 14);
    assert!(
        !actors
            .encounters
            .contains_key(&fixture.staging.surface_disposable),
        "due disposable Nivalis Basin records are omitted"
    );
    assert!(actors.encounters[&fixture.staging.relay_victim].actor.dead);
    assert!(
        !actors
            .corpse_loot
            .contains_key(&fixture.staging.relay_victim)
    );
    let broodmother_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    assert!(actors.encounters[&broodmother_id].actor.dead);
    assert_eq!(
        actors.corpse_loot[&broodmother_id].stacks,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 2,
        }]
    );
    let surface_drop = SavedPickup {
        stack: Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        },
        area: AreaId::NivalisBasin,
        position: [7.0, 8.0, 9.0],
    };
    let nest_drop = SavedPickup {
        stack: Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        },
        area: AreaId::WormNest,
        position: [-101.0, -11.0, -75.0],
    };
    assert_eq!(
        checkpoint.world.pickups.len(),
        2,
        "no duplicated loose stacks"
    );
    assert!(checkpoint.world.pickups.contains(&surface_drop));
    assert!(checkpoint.world.pickups.contains(&nest_drop));
    let merchant = checkpoint
        .merchant(fixture.staging.merchant_id)
        .expect("absent merchant");
    assert_eq!(merchant.stock.get(&ItemKind::Scrap), Some(&3));
    assert_eq!(merchant.purse, 77);
    assert_eq!(merchant.restock_started_day, None);
    let loaded = read_save(&dir.path()).expect("disk checkpoint reloads");
    assert_eq!(loaded.player.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(loaded.world.world.day, RESTOCK_DAYS);
    assert_eq!(loaded.actors.corpse_loot[&worm_id].scrip, 14);
    assert_eq!(loaded.actors.npcs[&NpcId::Innkeeper].corpse_loot.scrip, 18);
    assert_unloaded_disposable_renews_apart_from_pickup(&mut fixture, &dir);
}

/// Carry the save above on through the absent Relay corpse's own renewal
/// deadline and a gathered source's later one.
fn assert_unloaded_disposable_renews_apart_from_pickup(
    fixture: &mut InteriorBedFixture,
    dir: &TestDirectory,
) {
    let world = &mut fixture.world;
    let victim = fixture.staging.relay_victim;
    let pickup = fixture.staging.renewing_pickup;
    let sleep = |world: &mut World| {
        let mut areas = world.resource::<Messages<RenewArea>>().get_cursor_current();
        let mut pickups = world
            .resource::<Messages<RenewPickup>>()
            .get_cursor_current();
        world.resource_mut::<Messages<SleepWithoutSaving>>().clear();
        world.write_message(SleepWithoutSaving::new(fixture.interior_bed));
        world.run_system_once(coordinate_rest).expect("plain sleep");
        let areas: Vec<_> = areas
            .read(world.resource::<Messages<RenewArea>>())
            .map(|renewal| renewal.0)
            .collect();
        let pickups: Vec<_> = pickups
            .read(world.resource::<Messages<RenewPickup>>())
            .map(|renewal| renewal.0)
            .collect();
        (areas, pickups)
    };
    let record = |world: &World| {
        world
            .resource::<LiveAreaRecords>()
            .state(AreaId::OldRelay)
            .encounters
            .get(&victim)
            .map(|record| (record.actor.dead(), record.corpse_loot.is_empty()))
    };

    let relay_due = world
        .resource::<RespawnClock>()
        .last_kill(AreaId::OldRelay)
        .expect("the Relay kill is still counting")
        + RESPAWN_DAYS;
    world.resource_mut::<CollectedPickups>().0.insert(pickup);
    world
        .resource_mut::<RespawnClock>()
        .record_gathered_pickup(pickup);
    let pickup_due = world.resource::<RespawnClock>().day + RESPAWN_DAYS;
    assert!(relay_due < pickup_due, "the two deadlines must differ");

    while world.resource::<RespawnClock>().day + 2 < relay_due {
        let (areas, pickups) = sleep(world);
        assert!(!areas.contains(&AreaId::OldRelay));
        assert!(pickups.is_empty());
        assert_eq!(record(world), Some((true, true)));
    }

    // A save on the last night before renewal reloads the defeat without loot.
    interact_with(world, fixture.interior_bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Game saved."));
    assert_eq!(world.resource::<RespawnClock>().day + 1, relay_due);
    let saved = read_save(&dir.path()).expect("eve checkpoint");
    assert!(saved.actors.encounters[&victim].actor.dead);
    assert!(!saved.actors.corpse_loot.contains_key(&victim));
    let fresh_dir = TestDirectory::new();
    let (mut reloaded, ..) = bed_world_with_placements(
        fresh_dir.path(),
        crate::content::test_consequential_placements(),
    );
    reloaded.insert_resource(RunSave(Some(Arc::new(saved))));
    reloaded
        .run_system_once(restore_actors)
        .expect("restore actors");
    let corpse = find_encounter(&mut reloaded, victim);
    assert!(reloaded.get::<Dead>(corpse).is_some());
    assert!(
        reloaded
            .get::<CorpseLoot>(corpse)
            .expect("Relay corpse")
            .is_empty()
    );

    // Absent Areas renew by forgetting records and IDs, with no messages.
    let mut renewed = Vec::new();
    let mut regrown = Vec::new();
    while world.resource::<RespawnClock>().day <= pickup_due {
        let counting = world
            .resource::<RespawnClock>()
            .last_kill(AreaId::OldRelay)
            .is_some();
        let gathered = world.resource::<CollectedPickups>().0.contains(&pickup);
        let (areas, pickups) = sleep(world);
        let clock = world.resource::<RespawnClock>();
        if counting && clock.last_kill(AreaId::OldRelay).is_none() {
            renewed.push(clock.day);
        }
        if gathered && !world.resource::<CollectedPickups>().0.contains(&pickup) {
            regrown.push(clock.day);
        }
        assert!(!areas.contains(&AreaId::OldRelay));
        assert!(pickups.is_empty());
        assert_eq!(record(world), None);
    }
    assert_eq!(renewed, [relay_due], "renewal happens once, on time");
    assert_eq!(regrown, [pickup_due], "regrowth keeps its own deadline");
}

#[test]
fn mismatched_or_invalid_bed_requests_never_sleep_or_save() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let (tent_bed, interior_bed, player, resident_worm) = (
        fixture.tent_bed,
        fixture.interior_bed,
        fixture.player,
        fixture.resident_worm,
    );
    let world = &mut fixture.world;
    let unknown_bed = crate::save::test_support::spawn_owned_checkpoint_bed(
        world,
        AreaId::WormNest,
        ContentId::new("no_such_bed"),
    );
    let sleep_attempt = |world: &mut World, entity: Entity| {
        // Each run_system_once builds a fresh reader, so clear messages
        // from earlier attempts out of the buffer first.
        world.resource_mut::<Messages<SleepWithoutSaving>>().clear();
        world.write_message(SleepWithoutSaving::new(entity));
        world
            .run_system_once(coordinate_rest)
            .expect("plain sleep attempt");
        clear_rest_messages(world);
    };
    let assert_untouched = |world: &World, dir: &TestDirectory, phase: &str| {
        assert_eq!(
            world.resource::<RespawnClock>().day,
            RESTOCK_DAYS - 1,
            "day advanced during {phase}"
        );
        assert_eq!(
            world
                .get::<Health>(resident_worm)
                .expect("resident worm health")
                .current(),
            1.0
        );
        assert!(
            !world
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::RestedAtBed)
        );
        assert!(world.resource::<RunSave>().checkpoint().is_none());
        assert_eq!(world.resource::<SaveNotice>().text, None);
        assert_eq!(fs::read_dir(&dir.0).expect("save directory").count(), 0);
    };

    world.insert_resource(crate::combat::CombatState::Engaged);
    interact_with(world, interior_bed);
    sleep_attempt(world, interior_bed);
    assert_untouched(world, &dir, "combat");
    world.insert_resource(crate::combat::CombatState::Clear);

    // A Nivalis Basin checkpoint bed while the player is in the Worm Nest.
    interact_with(world, tent_bed);
    assert_untouched(world, &dir, "tent save");
    sleep_attempt(world, tent_bed);
    assert_untouched(world, &dir, "tent sleep");
    // Unknown bed identities and missing entities.
    interact_with(world, unknown_bed);
    sleep_attempt(world, unknown_bed);
    interact_with(world, Entity::PLACEHOLDER);
    sleep_attempt(world, Entity::PLACEHOLDER);
    assert_untouched(world, &dir, "unknown and placeholder");
    // The interior bed while the player is back in Nivalis Basin.
    world
        .get_mut::<Player>(player)
        .expect("fixture player")
        .area = AreaId::NivalisBasin;
    interact_with(world, interior_bed);
    sleep_attempt(world, interior_bed);
    assert_untouched(world, &dir, "interior bed from surface");
}
