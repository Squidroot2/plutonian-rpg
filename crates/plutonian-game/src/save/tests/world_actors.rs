use super::common::*;

#[test]
fn current_save_fully_heals_nemi_or_keeps_her_defeated() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    interact_with(&mut world, bed);
    let path = dir.path();
    let mut checkpoint = read_save(&path).expect("fixture checkpoint");
    for dead in [false, true] {
        checkpoint
            .actors
            .npcs
            .get_mut(&NpcId::Nemi)
            .expect("Nemi")
            .actor
            .dead = dead;
        write_save(&path, &checkpoint).expect("write the current format");
        let loaded = read_save(&path).expect("current save still loads");
        let (mut rebuilt, _, _, _) = bed_world(path.clone());
        let keeper = rebuilt
            .query_filtered::<Entity, With<Nemi>>()
            .single(&rebuilt)
            .expect("keeper");
        rebuilt
            .get_mut::<Health>(keeper)
            .expect("Nemi health")
            .set_current(1.0);
        rebuilt.insert_resource(RunSave(Some(Arc::new(loaded))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("restore Nemi");
        let health = rebuilt.get::<Health>(keeper).expect("Nemi health");
        assert_eq!(health.current(), if dead { 0.0 } else { health.maximum() });
        assert_eq!(rebuilt.get::<Dead>(keeper).is_some(), dead);
    }
}

#[test]
fn nemi_pose_and_flee_state_survive_save_and_restore() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let position = Vec3::new(4.0, 1.0, 9.0);
    world
        .get_mut::<Transform>(nemi)
        .expect("Nemi pose")
        .translation = position;
    world
        .get_mut::<Health>(nemi)
        .expect("Nemi health")
        .set_current(1.0);
    world
        .get_mut::<FleeState>(nemi)
        .expect("Nemi flee state")
        .set_residence(Vec3::new(8.0, 0.0, 3.0));
    let expected = serde_json::to_value(
        world
            .get::<FleeState>(nemi)
            .expect("Nemi flee state")
            .snapshot(),
    )
    .expect("serialize flee state");
    interact_with(&mut world, bed);
    let checkpoint = read_save(&dir.path()).expect("read checkpoint");
    let (mut rebuilt, _, _, _) = bed_world(dir.path());
    let restored = rebuilt
        .query_filtered::<Entity, With<Nemi>>()
        .single(&rebuilt)
        .expect("Nemi");
    rebuilt.insert_resource(RunSave(Some(Arc::new(checkpoint))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore Nemi");
    assert_eq!(
        rebuilt
            .get::<Transform>(restored)
            .expect("Nemi pose")
            .translation,
        position
    );
    let actual = serde_json::to_value(
        rebuilt
            .get::<FleeState>(restored)
            .expect("Nemi flee state")
            .snapshot(),
    )
    .expect("serialize flee state");
    assert_eq!(actual, expected);
    let health = rebuilt.get::<Health>(restored).expect("Nemi health");
    assert_eq!(health.current(), health.maximum());
}

#[test]
fn checkpoint_preserves_the_keys_and_chambers_of_identical_muskets() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let mut bag = Inventory::default();
    assert!(bag.add(ItemKind::MethanePouch, 3, test_items()));
    let item = ItemKind::MethaneMusket;
    assert!(bag.deposit(item, 2, 1, test_items()));
    let mut equipment = Equipment::default();
    equipment
        .equip(&mut bag, ItemKind::MethaneMusket, 5, 5, test_items())
        .expect("equip a loaded musket");
    assert!(equipment.is_loaded(EquipmentSlot::MainHand));
    // The menu loads one remaining bag copy without changing its quantity.
    assert!(bag.remove(ItemKind::MethanePouch, 1));
    let key = bag.entries_of(item).next().expect("remaining musket").key;
    bag.set_loaded(key, true, test_items());
    assert!(bag.add(item, 1, test_items()));
    let loaded_key = bag
        .entries()
        .find(|entry| entry.item == item && entry.loaded())
        .expect("loaded bag copy")
        .key;
    let empty_key = bag
        .entries()
        .find(|entry| entry.item == item && !entry.loaded())
        .expect("empty bag copy")
        .key;
    let mut chests = world.resource_mut::<ChestStorage>();
    let lamp = chests.get_mut(ChestId::Lamp);
    assert!(bag.transfer_entry(lamp, loaded_key, 1));
    assert!(bag.transfer_entry(lamp, empty_key, 1));
    assert!(bag.deposit(item, 2, 1, test_items()));
    let expected_bag = bag.clone();
    let expected_lamp = lamp.clone();
    world.set_player_data((bag, equipment));
    for _ in 0..2 {
        assert!(
            world
                .resource_mut::<WeaponRackStorage>()
                .deposit(ItemKind::MethaneMusket, true)
        );
    }
    interact_with(&mut world, bed);
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let mut run = RunSave::default();
    assert!(slot.load_into(
        0,
        &mut run,
        SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: test_placements(),
            powers: test_powers(),
            recipes: test_recipes(),
            skills: crate::content::test_skills(),
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        },
    ));
    let saved = run.checkpoint().expect("loaded checkpoint");
    assert_eq!(saved.gear.inventory, expected_bag);
    assert!(saved.gear.inventory.entry(loaded_key).is_none());
    assert!(saved.gear.inventory.entry(empty_key).is_none());
    assert_eq!(saved.gear.inventory.count(ItemKind::MethanePouch), 2);
    assert_eq!(
        saved.gear.equipment.get(EquipmentSlot::MainHand),
        Some(ItemKind::MethaneMusket)
    );
    assert!(saved.gear.equipment.is_loaded(EquipmentSlot::MainHand));
    let lamp = saved.gear.chests.get(ChestId::Lamp);
    assert_eq!(lamp, &expected_lamp);
    assert_eq!(lamp.count(item), 2);
    assert_eq!(lamp.loaded_count(ItemKind::MethaneMusket), 1);
    assert_eq!(
        saved.gear.weapon_rack.slots,
        [Some(ItemKind::MethaneMusket); 2]
    );
    assert_eq!(saved.gear.weapon_rack.loaded, [true, true]);
}

#[test]
fn loading_a_checkpoint_rejects_counted_weapons_and_loaded_armor() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let path = dir.path();
    let saved = read_save(&path).expect("baseline checkpoint");
    let items = test_items();
    for (original_kind, invalid_kind, loaded, error) in [
        (ItemKind::Battery, ItemKind::MethaneMusket, 0, "entry shape"),
        (
            ItemKind::MethaneMusket,
            ItemKind::FieldArmor,
            1,
            "chamber state",
        ),
    ] {
        let mut invalid = saved.clone();
        assert!(
            invalid
                .gear
                .inventory
                .deposit(original_kind, 1, loaded, items)
        );
        invalid
            .gear
            .inventory
            .entries
            .last_mut()
            .expect("saved entry")
            .item = invalid_kind;
        write_save(&path, &invalid).expect("catalog-independent serialization");
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let mut run = RunSave::default();
        assert!(!slot.load_into(
            0,
            &mut run,
            SaveCatalogs {
                areas: &crate::content::test_areas(),
                items,
                shops: crate::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: test_placements(),
                powers: test_powers(),
                recipes: test_recipes(),
                skills: crate::content::test_skills(),
                quests: crate::content::test_quests(),
                facts: crate::content::test_facts(),
            },
        ));
        assert!(slot.error().is_some_and(|message| message.contains(error)));
        assert!(run.checkpoint().is_none());
    }
}

#[test]
fn checkpoint_round_trips_caravan_and_auditor_casualties_and_poses() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::CaravanArrived);
    let position = Vec3::new(-25.0, 0.0, 18.0);
    world.spawn((
        NpcId::Tovan,
        Transform::from_translation(position),
        Health::new(0.0),
        Dead,
        FleeState::civilian(),
    ));
    let isera = world
        .spawn((
            NpcId::Isera,
            Transform::default(),
            Health::new(64.0),
            FleeState::civilian(),
        ))
        .id();
    world
        .get_mut::<Health>(isera)
        .expect("Isera health")
        .set_current(1.0);
    let overlook = Vec3::new(-115.0, 9.5, 70.0);
    world.spawn((
        NpcId::Auditor,
        Transform::from_translation(overlook),
        Health::new(0.0),
        Dead,
        FleeState::civilian(),
    ));
    interact_with(&mut world, bed);
    let checkpoint = read_save(&dir.path()).expect("read checkpoint");
    let inspection = crate::save::read_document(&dir.path()).expect("inspect caravan");
    assert_eq!(
        inspection["npcs"][NpcId::Tovan.key()]["actor"]["dead"],
        true
    );
    assert_eq!(
        inspection["npcs"][NpcId::Isera.key()]["actor"]["dead"],
        false
    );
    assert_eq!(checkpoint.player.player_name, "Test Player");
    let tovan = checkpoint
        .caravan_speaker(NpcId::Tovan)
        .expect("Tovan checkpoint");
    assert_eq!(tovan.actor.position, position.to_array());
    assert!(tovan.actor.dead);
    assert!(
        !checkpoint
            .caravan_speaker(NpcId::Isera)
            .expect("Isera checkpoint")
            .actor
            .dead
    );
    assert_eq!(
        inspection["npcs"][NpcId::Auditor.key()]["actor"]["dead"],
        true
    );
    let auditor = checkpoint
        .caravan_speaker(NpcId::Auditor)
        .expect("auditor checkpoint");
    assert_eq!(auditor.actor.position, overlook.to_array());
    assert!(auditor.actor.dead);

    // Loading that checkpoint restores the dead auditor instead of
    // leaving the freshly spawned living one standing at the overlook.
    let (mut rebuilt, _, _, _) = bed_world(dir.path());
    let restored = rebuilt
        .spawn((
            NpcId::Auditor,
            Transform::from_translation(Vec3::ZERO),
            Health::new(64.0),
            FleeState::civilian(),
        ))
        .id();
    rebuilt.insert_resource(RunSave(Some(Arc::new(checkpoint))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore auditor");
    assert_eq!(
        rebuilt
            .get::<Transform>(restored)
            .expect("auditor pose")
            .translation,
        overlook
    );
    assert_eq!(
        rebuilt
            .get::<Health>(restored)
            .expect("auditor health")
            .current(),
        0.0
    );
    assert!(rebuilt.get::<Dead>(restored).is_some());
}
