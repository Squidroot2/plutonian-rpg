use super::common::*;

#[test]
fn tracked_quests_survive_the_save_codec() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut checkpoint = read_save(&file).expect("bed checkpoint");
    assert_eq!(
        checkpoint.player.journal.tracked,
        [LAST_LIGHT.key().to_owned()]
    );

    checkpoint.player.journal.tracked.clear();
    write_unchecked_save(&file, &checkpoint);
    let loaded = read_save(&file).expect("empty tracked list checkpoint");
    assert!(
        loaded.player.journal.tracked.is_empty(),
        "an empty tracked list round-trips through the codec"
    );
    assert!(
        restore_test_journal(&loaded.player.journal)
            .tracked_quests()
            .is_empty(),
        "restoring an empty tracked list tracks nothing"
    );

    let mut journal = test_journal();
    journal.sync_discovered_locations([crate::content::ContentId::new("worm_nest")]);
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    let full = [
        "worm_nest",
        crate::quest::OLD_RELAY.key(),
        REST_BEFORE_THE_RELAY.key(),
    ];
    assert_eq!(
        journal
            .tracked_quests()
            .iter()
            .map(|id| id.key())
            .collect::<Vec<_>>(),
        full,
        "the fixture journal tracks a full list of active quests"
    );
    checkpoint.player.journal = journal.snapshot();
    write_unchecked_save(&file, &checkpoint);
    let loaded = read_save(&file).expect("full tracked list checkpoint");
    assert_eq!(
        loaded.player.journal.tracked,
        full.map(|id| id.to_owned()),
        "a full tracked list round-trips through the codec in order"
    );
    assert_eq!(
        restore_test_journal(&loaded.player.journal)
            .tracked_quests()
            .iter()
            .map(|id| id.key())
            .collect::<Vec<_>>(),
        full,
        "restoring the decoded checkpoint brings back the full tracked list"
    );
}

#[test]
fn new_session_records_seed_the_absent_surface_from_the_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut snapshot = read_save(&dir.path()).expect("tent checkpoint");
    snapshot.world.world.hostile_groups.raise(OUTPOST_GROUP);
    snapshot
        .actors
        .npcs
        .get_mut(&NpcId::Nemi)
        .expect("checkpointed Nemi")
        .actor
        .dead = true;
    let merchant_id = ShopId::new("tovan");
    snapshot.world.merchants.insert(
        merchant_id,
        crate::trading::SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 3)]),
            purse: 77,
            restock_started_day: Some(1),
        },
    );

    let records = LiveAreaRecords::for_new_session(
        Some(&snapshot),
        &crate::content::test_npcs(),
        crate::content::test_placements(),
        &crate::content::test_areas().ids().collect::<Vec<_>>(),
        &[],
        AreaId::WormNest,
    );
    assert!(records.is_absent(AreaId::NivalisBasin));
    assert!(!records.is_absent(AreaId::WormNest));
    let surface = records.state(AreaId::NivalisBasin);
    assert!(surface.npcs[&NpcId::Nemi].actor.dead());
    let merchant = surface.merchants[&merchant_id].clone();
    assert_eq!(merchant.purse(), 77);
    assert_eq!(merchant.stock_of(ItemKind::Scrap), 3);
}

#[test]
fn unknown_checkpoint_bed_stays_inspectable_but_cannot_load_or_be_written() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut snapshot = read_save(&file).expect("valid checkpoint");
    snapshot.player.checkpoint_bed = ContentId::new("no_such_bed");
    write_unchecked_save(&file, &snapshot);
    let bytes = fs::read(&file).expect("retired-bed save");

    // Raw inspection and listing are structural.
    let document = crate::save::read_document(&file).expect("a well-formed key decodes");
    assert_eq!(document["checkpoint_bed"], "no_such_bed");
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert!(slot.entries[0].name.is_some());

    // Loading resolves the key and leaves the active run alone.
    let mut run = RunSave::default();
    let areas = crate::content::test_areas();
    let npcs = crate::content::test_npcs();
    assert!(!slot.load_into(
        0,
        &mut run,
        test_save_catalogs(&areas, &npcs, crate::content::test_skills()),
    ));
    let error = slot.error().expect("the refusal is explained");
    assert!(error.contains("no_such_bed"), "{error}");
    assert!(run.checkpoint().is_none());

    let input = dir.0.join("fixture.json");
    fs::write(&input, document.to_string()).expect("write fixture");
    let output = dir.0.join("refused.save");
    let error = crate::save::create_from_json(&input, &output)
        .expect_err("an unknown bed cannot become a fixture save");
    assert!(error.to_string().contains("no_such_bed"), "{error}");
    assert!(!output.exists());

    // A live bed with that identity writes nothing.
    let stray = crate::save::test_support::spawn_owned_checkpoint_bed(
        &mut world,
        AreaId::NivalisBasin,
        ContentId::new("no_such_bed"),
    );
    let saves = SaveSlot::open(Some(dir.0.clone())).entries.len();
    interact_with(&mut world, stray);
    assert_eq!(SaveSlot::open(Some(dir.0.clone())).entries.len(), saves);
    assert_eq!(fs::read(&file).expect("save is kept"), bytes);

    // A malformed key is a decoding failure.
    let mut stored = snapshot.to_stored();
    stored.player.checkpoint_bed = "No Such Bed".into();
    save_io::write_checkpoint(&file, &stored).expect("write malformed key");
    let error = crate::save::read_document(&file).expect_err("malformed key");
    assert!(error.to_string().contains("No Such Bed"), "{error}");
}

#[test]
fn inspector_rejects_decodable_but_invalid_saved_contents() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut snapshot = read_save(&file).expect("valid checkpoint");
    snapshot.actors.npcs.remove(&NpcId::Nemi);
    write_unchecked_save(&file, &snapshot);
    let error = crate::save::read_document(&file).expect_err("invalid snapshot rejected");
    assert!(error.to_string().contains("Invalid save contents"));
}

#[test]
fn bed_saves_coexist_and_loading_an_older_save_preserves_its_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let first = dir.path();
    let first_bytes = fs::read(&first).expect("first save");
    File::options()
        .write(true)
        .open(&first)
        .expect("open first save")
        .set_times(
            fs::FileTimes::new().set_modified(UNIX_EPOCH + std::time::Duration::from_secs(100)),
        )
        .expect("set first save time");
    world
        .entity_mut(player)
        .insert(crate::player::PlayerName("Other Player".into()));
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 2, test_items())
    );
    interact_with(&mut world, bed);
    let second = dir.path();
    assert_ne!(first, second);
    assert_eq!(fs::read(&first).expect("first save remains"), first_bytes);
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 2);
    assert_eq!(slot.entries[0].path, second);
    assert_eq!(slot.entries[0].name.as_deref(), Some("Other Player"));
    assert_eq!(slot.entries[1].name.as_deref(), Some("Test Player"));
    // Each entry retains its own file's saved morning: the first bed save
    // woke on the next day, and the second save woke the day after that.
    assert_eq!(slot.entries[0].day, Some(2));
    assert_eq!(slot.entries[1].day, Some(1));
    let mut run = RunSave::default();
    assert!(slot.load_into(
        1,
        &mut run,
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
    assert_eq!(slot.active.as_ref(), Some(&first));
    assert_eq!(
        run.checkpoint().expect("loaded save").player.checkpoint_bed,
        STARTING_TENT_BED
    );
    assert_eq!(run.checkpoint().expect("loaded save").world.world.day, 1);
    assert_eq!(
        run.checkpoint()
            .expect("loaded save")
            .gear
            .inventory
            .count(ItemKind::Battery),
        0
    );
    world.insert_resource(run);
    world.entity_mut(player).insert(Dead);
    world
        .run_system_once(request_game_over)
        .expect("recovery system");
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("recovery checkpoint")
            .gear
            .inventory
            .count(ItemKind::Battery),
        0
    );
}

#[test]
fn settings_and_saves_can_share_a_directory_without_overwriting_each_other() {
    use crate::config::{CONFIG_FILE_NAME, ConfigFile};

    let dir = TestDirectory::new();
    let path = dir.0.join(CONFIG_FILE_NAME);
    let config = ConfigFile(Some(path.clone()));
    config.save_vsync(true);
    let original = fs::read(&path).expect("initial settings");

    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    assert_eq!(fs::read(&path).expect("settings after bed save"), original);
    let save = dir.path();
    let snapshot = fs::read(&save).expect("bed save");

    config.save_vsync(false);
    let updated = fs::read(&path).expect("updated settings");
    assert_ne!(original, updated);
    assert_eq!(
        fs::read(&save).expect("save after settings change"),
        snapshot
    );
    crate::save::read_document(&save).expect("inspect save beside settings");

    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 1);
    assert!(slot.load_into(
        0,
        &mut RunSave::default(),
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
    slot.delete(0).expect("delete the only save");
    slot.refresh();
    assert!(!slot.available());
    assert!(!save.exists());
    assert_eq!(fs::read(&path).expect("settings after deletion"), updated);
    assert!(!ConfigFile(Some(path.clone())).load().vsync);
}

#[test]
fn unreadable_saves_can_be_deleted_without_touching_other_files() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let valid = dir.path();
    let original = fs::read(&valid).expect("valid save");
    let garbage = dir.0.join("garbage-1.save");
    fs::write(&garbage, b"garbage").expect("garbage file");
    fs::write(dir.0.join("save.bin"), b"old layout").expect("legacy file");
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 2);
    let bad = slot
        .entries
        .iter()
        .position(|entry| entry.path == garbage)
        .expect("unreadable entry");
    assert!(slot.entries[bad].name.is_none());
    assert_eq!(
        slot.entries[bad].day, None,
        "unreadable saves retain no day"
    );
    let good = slot
        .entries
        .iter()
        .position(|entry| entry.path == valid)
        .expect("readable entry");
    assert_eq!(slot.entries[good].day, Some(1));
    let mut run = RunSave::default();
    assert!(!slot.load_into(
        bad,
        &mut run,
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
    slot.delete(bad).expect("delete unreadable save");
    assert!(!garbage.exists());
    assert_eq!(fs::read(valid).expect("valid save remains"), original);
    assert!(dir.0.join("save.bin").exists());
    assert!(slot.load_into(
        0,
        &mut run,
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
}

#[test]
fn save_filename_collision_uses_increasing_suffixes() {
    let dir = TestDirectory::new();
    let first = next_save_path(&dir.0, "Test Player", 42);
    assert!(first.ends_with("Test Player-42.save"));
    fs::write(&first, b"first").expect("reserve first name");
    let second = next_save_path(&dir.0, "Test Player", 42);
    assert!(second.ends_with("Test Player-42-2.save"));
    fs::write(&second, b"second").expect("reserve second name");
    assert!(next_save_path(&dir.0, "Test Player", 42).ends_with("Test Player-42-3.save"));
}

#[test]
fn a_bed_checkpoint_restores_partial_progress_and_tracking_order_unchanged() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let mut journal = test_journal();
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    journal.record(QuestAction::RanToBeacon);
    journal.record_fact(FactId::new("accepted_inn_infestation"));
    let placement = test_quests()
        .defeat_requirement(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
        .expect("inn defeat requirement")
        .placements[0];
    journal.record_defeat(placement);
    assert!(journal.untrack_quest(LAST_LIGHT));
    journal.track_quest(LAST_LIGHT);
    journal.take_completion_xp();
    world.insert_resource(journal);
    interact_with(&mut world, bed);
    let live = world.resource::<QuestJournal>();
    let expected = bitcode::encode(&live.snapshot());
    let tracked = live.tracked_quests().to_vec();

    let saved = read_save(&dir.path()).expect("bed checkpoint");
    let restored = restore_test_journal(&saved.player.journal);
    assert_eq!(restored.tracked_quests(), tracked);
    assert_eq!(restored.pending_completion_xp(), 0);
    assert_eq!(bitcode::encode(&restored.snapshot()), expected);
}
