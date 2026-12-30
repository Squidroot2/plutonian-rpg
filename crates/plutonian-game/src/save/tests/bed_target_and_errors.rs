use super::common::*;

#[test]
fn bed_is_the_only_save_target_and_the_latest_save_restores_world_progress() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, corpse) = bed_world(dir.path());
    interact_with(&mut world, player);
    assert!(!dir.path().exists());
    assert_eq!(
        world
            .get::<Health>(player)
            .expect("player health")
            .current(),
        21.0
    );
    interact_with(&mut world, bed);
    assert_eq!(
        world
            .get::<Health>(player)
            .expect("player health")
            .current(),
        AttributeRanks::default().effects().health
    );

    let journal = &mut *world.resource_mut::<QuestJournal>();
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    let mut inventory = Inventory::default();
    assert!(inventory.add(ItemKind::Scrap, 3, test_items()));
    assert!(inventory.add(ItemKind::FieldArmor, 1, test_items()));
    world
        .actor_data_mut::<Equipment>()
        .equip(&mut inventory, ItemKind::FieldArmor, 10, 5, test_items())
        .expect("equip armor");
    world.set_player_data(inventory);
    let lamp = world
        .resource_mut::<ChestStorage>()
        .into_inner()
        .get_mut(ChestId::Lamp);
    assert!(lamp.remove(ItemKind::Battery, 1));
    let dropped_at = Vec3::new(5.0, -1.25, -8.0);
    world.spawn((
        Pickup {
            item: ItemKind::Battery,
            quantity: 1,
        },
        PickupArea(AreaId::NivalisBasin),
        Transform::from_translation(dropped_at),
    ));
    interact_with(&mut world, bed);

    let slot = SaveSlot::open(Some(dir.0.clone()));
    let mut restarted = RunSave::default();
    let mut slot = slot;
    assert!(slot.load_into(
        0,
        &mut restarted,
        SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    let save = restarted.checkpoint().expect("saved run");
    assert_eq!(save.gear.inventory.count(ItemKind::Scrap), 3);
    assert_eq!(
        save.gear.equipment.get(EquipmentSlot::Body),
        Some(ItemKind::FieldArmor)
    );
    assert_eq!(
        save.gear.chests.get(ChestId::Lamp).count(ItemKind::Battery),
        1
    );
    assert_eq!(save.world.pickups[0].position, dropped_at.to_array());
    assert_eq!(save.world.pickups[0].area, AreaId::NivalisBasin);
    assert_eq!(save.world.pickups[0].stack.quantity, 1);
    assert!(save.actors.encounters.contains_key(&EncounterId::Added(
        crate::content::ContentId::new("relay_roach")
    )));

    let catalog = crate::content::composition::shipped::<crate::quest::QuestCatalog>();
    let journal = crate::quest::restore_test_journal_from(
        catalog,
        WorldLayout::Campaign,
        &save.player.journal,
    )
    .expect("saved quest progress");
    assert!(journal.beacon_powered());
    assert!(journal.has_occurred(QuestAction::RecoveredCore));
    world.insert_resource(journal);
    world.insert_resource(restarted);
    let core = world.spawn(Target::Core).id();
    world
        .get_mut::<Health>(corpse)
        .expect("roach health")
        .restore();
    world
        .get_mut::<CorpseLoot>(corpse)
        .expect("roach loot")
        .stacks = vec![Pickup {
        item: ItemKind::RoachMeat,
        quantity: 1,
    }];
    world
        .run_system_once(restore_actors)
        .expect("restore actors");
    assert!(world.get_entity(core).is_err());
    assert!(world.get::<Dead>(corpse).is_some());
    assert!(world.get::<Collider>(corpse).is_none());
    assert!(
        world
            .get::<CorpseLoot>(corpse)
            .expect("roach loot")
            .is_empty()
    );
}

#[test]
fn failed_bed_save_leaves_state_and_files_unchanged() {
    enum Failure {
        IoError,
        NoSlot,
        MissingNemi,
    }
    for failure in [Failure::IoError, Failure::NoSlot, Failure::MissingNemi] {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let previous_file = fs::read(dir.path()).expect("first save");
        let previous_checkpoint = world.resource::<RunSave>().0.clone().expect("checkpoint");
        let previous_day = world.resource::<RespawnClock>().day;

        world
            .get_mut::<Health>(player)
            .expect("player health")
            .set_current(19.0);
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Scrap, 2, test_items())
        );

        match failure {
            Failure::IoError => {
                let bad_destination = dir.0.join("directory");
                fs::write(&bad_destination, b"block").expect("file blocks directory creation");
                world.resource_mut::<SaveSlot>().directory = Some(bad_destination);
            }
            Failure::NoSlot => {
                world.insert_resource(SaveSlot::open(None));
            }
            Failure::MissingNemi => {
                let nemi = world
                    .query_filtered::<Entity, With<Nemi>>()
                    .single(&world)
                    .expect("fixture Nemi");
                world.despawn(nemi);
            }
        }

        interact_with(&mut world, bed);

        let active = world
            .resource::<RunSave>()
            .0
            .as_ref()
            .expect("retained checkpoint");
        assert!(Arc::ptr_eq(active, &previous_checkpoint));
        assert_eq!(active.player.checkpoint_bed, STARTING_TENT_BED);
        assert_eq!(world.resource::<RespawnClock>().day, previous_day);
        assert_eq!(fs::read(dir.path()).expect("previous save"), previous_file);
        assert_eq!(
            world
                .get::<Health>(player)
                .expect("player health")
                .current(),
            19.0
        );
        assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    }
}

#[test]
fn death_takes_priority_over_a_bed_request() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let previous = fs::read(dir.path()).expect("bed save");
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 2, test_items())
    );
    let prev_day = world.resource::<RespawnClock>().day;
    attach_rest_observers(&mut world);
    // Simultaneous lethal hit and bed request before `request_game_over`
    // transitions state: `Without<Dead>` rejects both plain and save requests.
    world.entity_mut(player).insert(Dead);
    world.write_message(RestRequest::sleep(bed));
    world.write_message(SaveAtBed::new(bed));
    world
        .run_system_once(coordinate_rest)
        .expect("dead bed request");
    assert_eq!(world.resource::<RespawnClock>().day, prev_day);
    assert!(world.resource::<TestRestEvents>().committed.is_empty());
    assert!(world.resource::<TestRestEvents>().leveled.is_empty());

    world
        .run_system_once(request_game_over)
        .expect("death recovery");
    interact_with(&mut world, bed);
    assert!(matches!(
        *world.resource::<NextState<GameState>>(),
        NextState::Pending(GameState::GameOver)
    ));
    assert_eq!(fs::read(dir.path()).expect("retained save"), previous);
    assert_eq!(world.resource::<RespawnClock>().day, prev_day);
    assert!(world.resource::<TestRestEvents>().committed.is_empty());
    assert!(world.resource::<TestRestEvents>().leveled.is_empty());
    let save = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("retained checkpoint");
    assert_eq!(save.gear.inventory.count(ItemKind::Battery), 0);
}

#[test]
fn duplicate_mixed_and_state_gated_requests_commit_at_most_one_night() {
    enum Case {
        DuplicateSaves,
        DuplicatePlains,
        SaveThenPlain,
        PlainThenSave,
        FailedSaveNoSlotDoesNotFallThrough,
        FailedSaveStaleAllocationDoesNotFallThrough,
        IneligibleOrdinarySaveFallsToPlain,
        IneligibleWrongAreaSaveFallsToPlain,
        PlayingIgnoresPlainSleep,
        PlayingAllowsDirectSave,
        PlainWorksWithoutSaveAssets,
    }
    let cases = [
        Case::DuplicateSaves,
        Case::DuplicatePlains,
        Case::SaveThenPlain,
        Case::PlainThenSave,
        Case::FailedSaveNoSlotDoesNotFallThrough,
        Case::FailedSaveStaleAllocationDoesNotFallThrough,
        Case::IneligibleOrdinarySaveFallsToPlain,
        Case::IneligibleWrongAreaSaveFallsToPlain,
        Case::PlayingIgnoresPlainSleep,
        Case::PlayingAllowsDirectSave,
        Case::PlainWorksWithoutSaveAssets,
    ];
    for case in cases {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        let area_instance = world
            .spawn(AreaInstance::for_test(AreaId::NivalisBasin))
            .id();
        let ordinary_bed = world.spawn((Bed, AreaMember(area_instance))).id();
        let wrong_area_bed = crate::save::test_support::spawn_owned_checkpoint_bed(
            &mut world,
            AreaId::WormNest,
            TEST_WORM_NEST_BED,
        );
        attach_rest_observers(&mut world);
        let stale_alloc = if matches!(case, Case::FailedSaveStaleAllocationDoesNotFallThrough) {
            let _ = stage_banked_rest(&mut world, player);
            complete_last_light(&mut world);
            let alloc = joint_allocation_for(&world, player, [1, 0, 0, 0, 0, 0, 0], &[]);
            let ranks = world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .clone();
            let next_vitality = ranks.rank(AttributeId::Vitality) + 1;
            *world
                .get_mut::<AttributeRanks>(player)
                .expect("player ranks") = ranks.with_rank(AttributeId::Vitality, next_vitality);
            Some(alloc)
        } else {
            None
        };
        let (expect_day, expect_saved, expect_notice, expect_events) = match case {
            Case::DuplicateSaves => {
                world.write_message(SaveAtBed::new(bed));
                world.write_message(RestRequest::sleep_and_save(bed));
                (1, true, Some("Game saved."), 1)
            }
            Case::DuplicatePlains => {
                world.write_message(SleepWithoutSaving::new(bed));
                world.write_message(RestRequest::sleep(ordinary_bed));
                (1, false, Some("A new day dawns."), 1)
            }
            Case::SaveThenPlain => {
                world.write_message(SaveAtBed::new(bed));
                world.write_message(SleepWithoutSaving::new(bed));
                (1, true, Some("Game saved."), 1)
            }
            Case::PlainThenSave => {
                world.write_message(SleepWithoutSaving::new(bed));
                world.write_message(SaveAtBed::new(bed));
                (1, true, Some("Game saved."), 1)
            }
            Case::FailedSaveNoSlotDoesNotFallThrough => {
                world.insert_resource(SaveSlot::open(None));
                world.write_message(SaveAtBed::new(bed));
                world.write_message(SleepWithoutSaving::new(bed));
                (0, false, Some("Could not save."), 0)
            }
            Case::FailedSaveStaleAllocationDoesNotFallThrough => {
                world.write_message(SaveAtBed {
                    bed,
                    allocation: stale_alloc,
                });
                world.write_message(SleepWithoutSaving::new(bed));
                (0, false, Some("Could not save."), 0)
            }
            Case::IneligibleOrdinarySaveFallsToPlain => {
                world.write_message(RestRequest::sleep_and_save(ordinary_bed));
                world.write_message(RestRequest::sleep(ordinary_bed));
                (1, false, Some("A new day dawns."), 1)
            }
            Case::IneligibleWrongAreaSaveFallsToPlain => {
                world.write_message(SaveAtBed::new(wrong_area_bed));
                world.write_message(SleepWithoutSaving::new(ordinary_bed));
                (1, false, Some("A new day dawns."), 1)
            }
            Case::PlayingIgnoresPlainSleep => {
                world.insert_resource(State::new(GameState::Playing));
                world.write_message(SleepWithoutSaving::new(bed));
                (0, false, None, 0)
            }
            Case::PlayingAllowsDirectSave => {
                world.insert_resource(State::new(GameState::Playing));
                world.write_message(SaveAtBed::new(bed));
                (1, true, Some("Game saved."), 1)
            }
            Case::PlainWorksWithoutSaveAssets => {
                strip_save_only_resources(&mut world);
                world.insert_resource(State::new(GameState::Sleeping));
                world.write_message(SleepWithoutSaving::new(ordinary_bed));
                (1, false, Some("A new day dawns."), 1)
            }
        };
        let mut schedule = Schedule::default();
        schedule.add_systems(coordinate_rest);
        schedule.run(&mut world);
        assert_eq!(world.resource::<RespawnClock>().day, expect_day);
        assert_eq!(world.resource::<SaveNotice>().text, expect_notice);
        assert_eq!(
            world.resource::<TestRestEvents>().committed.len(),
            expect_events
        );
        assert!(world.resource::<TestRestEvents>().leveled.is_empty());
        if let Some(run) = world.get_resource::<RunSave>() {
            assert_eq!(run.checkpoint().is_some(), expect_saved);
        }
        // Drained duplicates must not fire on the next update.
        schedule.run(&mut world);
        assert_eq!(world.resource::<RespawnClock>().day, expect_day);
        assert_eq!(
            world.resource::<TestRestEvents>().committed.len(),
            expect_events
        );
    }
}

fn strip_save_only_resources(world: &mut World) {
    world.remove_resource::<SaveSlot>();
    world.remove_resource::<RunSave>();
    world.remove_resource::<Items>();
    world.remove_resource::<crate::content::Shops>();
    world.remove_resource::<Npcs>();
    world.remove_resource::<crate::content::Powers>();
    world.remove_resource::<crate::content::Recipes>();
    world.remove_resource::<crate::quest::QuestCatalog>();
    world.remove_resource::<crate::quest::FactCatalog>();
    world.remove_resource::<ChestStorage>();
    world.remove_resource::<WeaponRackStorage>();
    world.remove_resource::<DungeonProgress>();
    world.remove_resource::<WaystoneRepairs>();
    world.remove_resource::<ShopUnlocks>();
}

#[test]
fn save_with_unsupported_version_or_truncated_payload_is_unavailable() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut bytes = fs::read(&file).expect("read bed save");
    bytes[4..8].copy_from_slice(&(SAVE_FORMAT_VERSION - 1).to_le_bytes());
    fs::write(&file, bytes).expect("write previous-version bed save header");
    let error = read_save(&file).err().expect("previous version rejected");
    assert_eq!(error.to_string(), "Invalid or unsupported save header");
    let slot = SaveSlot::open(Some(dir.0.clone()));
    assert!(slot.available());
    assert!(slot.entries[0].name.is_none());

    for truncated in [&HEADER[..HEADER.len() - 1], HEADER] {
        fs::write(&file, truncated).expect("write truncated save");
        let slot = SaveSlot::open(Some(dir.0.clone()));
        assert!(slot.entries[0].name.is_none());
    }
}

#[test]
fn unknown_area_references_reject_checkpoint_resolution() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let snapshot = read_save(&dir.path()).expect("read valid bed save");
    let areas = crate::content::test_areas();
    let npcs = crate::content::test_npcs();
    let catalogs = || SaveCatalogs {
        areas: &areas,
        items: test_items(),
        shops: crate::content::test_shops(),
        npcs: &npcs,
        placements: crate::content::test_placements(),
        powers: crate::content::test_powers(),
        recipes: crate::content::test_recipes(),
        skills: crate::content::test_skills(),
        quests: crate::content::test_quests(),
        facts: crate::content::test_facts(),
    };

    // A loose pickup in a retired Area rejects instead of being seeded
    // and silently dropped by the next bed save.
    let mut retired_pickup = snapshot.clone();
    retired_pickup.world.pickups.push(SavedPickup {
        stack: Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        },
        area: AreaId::new("retired_area"),
        position: [0.0, 0.0, 0.0],
    });
    let error = retired_pickup
        .apply_catalogs(catalogs())
        .expect_err("pickup in an unknown Area rejects the checkpoint");
    assert!(
        error.contains("Saved pickup field area") && error.contains("retired_area"),
        "{error}"
    );

    // An unknown renewal key rejects the same way.
    let mut retired_renewal = snapshot.clone();
    retired_renewal
        .world
        .world
        .last_kill_days
        .insert(AreaId::new("retired_area"), 0);
    let error = retired_renewal
        .apply_catalogs(catalogs())
        .expect_err("renewal key for an unknown Area rejects the checkpoint");
    assert!(
        error.contains("Saved world field last_kill_days") && error.contains("retired_area"),
        "{error}"
    );

    // So does a visited Area, which would otherwise chart a missing sheet.
    let mut retired_visit = snapshot;
    retired_visit
        .player
        .visited_areas
        .enter(AreaId::new("retired_area"));
    let error = retired_visit
        .apply_catalogs(catalogs())
        .expect_err("a visited unknown Area rejects the checkpoint");
    assert!(
        error.contains("Saved field visited_areas") && error.contains("retired_area"),
        "{error}"
    );
}
