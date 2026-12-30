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
    world.entity_mut(player).insert(Dead);
    world
        .run_system_once(request_game_over)
        .expect("death recovery");
    interact_with(&mut world, bed);
    assert!(matches!(
        *world.resource::<NextState<GameState>>(),
        NextState::Pending(GameState::GameOver)
    ));
    assert_eq!(fs::read(dir.path()).expect("retained save"), previous);
    let save = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("retained checkpoint");
    assert_eq!(save.gear.inventory.count(ItemKind::Battery), 0);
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
