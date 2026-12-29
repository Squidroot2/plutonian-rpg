use super::common::*;

#[test]
fn corpse_loot_validation_distinguishes_structural_errors_from_pruned_records() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    stage_corpses(&mut world);
    interact_with(&mut world, bed);
    let base = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert!(base.is_valid());
    let guard = EncounterId::Guard(GuardPost::West);
    let unknown = EncounterId::Added(ContentId::new("no_such_fight"));
    let live_disposable = EncounterId::Added(ContentId::new("far_trail_worm"));
    let dead_disposable = EncounterId::Added(ContentId::new("near_trail_worm"));
    let scrap = SavedCorpseLoot {
        stacks: vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        }],
        scrip: 0,
    };
    let worm_meat = SavedCorpseLoot {
        stacks: vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 1,
        }],
        scrip: 0,
    };

    for (key, stacks) in [
        (unknown, scrap.clone()),
        (live_disposable, scrap.clone()),
        (
            guard,
            SavedCorpseLoot {
                stacks: vec![Pickup {
                    item: ItemKind::Scrap,
                    quantity: 0,
                }],
                scrip: 0,
            },
        ),
        (
            guard,
            SavedCorpseLoot {
                stacks: vec![Pickup {
                    item: ItemKind::BeaconCore,
                    quantity: 1,
                }],
                scrip: 0,
            },
        ),
        (guard, SavedCorpseLoot::default()),
    ] {
        let mut invalid = base.clone();
        invalid.corpse_loot.insert(key, stacks);
        assert!(
            !invalid.is_valid(),
            "expected structural failure for {key:?}"
        );
    }
    // Scrip alone (no stacks) is remaining loot, not an empty corpse.
    let mut scrip_only = base.clone();
    scrip_only.corpse_loot.insert(
        guard,
        SavedCorpseLoot {
            stacks: Vec::new(),
            scrip: 5,
        },
    );
    assert!(
        scrip_only.is_valid(),
        "scrip-only corpse loot is well-formed"
    );

    // Structural decoding cannot see the placement catalog, so an authored
    // dead encounter's loot is well-formed until catalog-aware loading prunes it.
    let mut snapshot = base;
    snapshot.corpse_loot.insert(dead_disposable, worm_meat);
    snapshot
        .experience
        .encounter_contributions
        .insert(live_disposable);
    assert!(
        snapshot.is_valid(),
        "structural decoding accepts catalog-disposable records"
    );
    let error = validate_fixture_placements(&snapshot, crate::content::test_placements())
        .expect_err("the authoring tool rejects disposable persistence");
    assert!(error.to_string().contains("non-consequential"));

    // Catalog-aware loading prunes disposable, unknown, and live corpse loot
    // while keeping consequential corpses intact.
    snapshot.corpse_loot.insert(unknown, scrap.clone());
    snapshot.corpse_loot.insert(live_disposable, scrap);
    snapshot
        .apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
        .expect("loading prunes invalid corpse records");

    // A civilian record the catalog no longer defines rejects the checkpoint.
    let mut stranger = snapshot.clone();
    let record = stranger
        .caravan_speaker(crate::content::NpcId::Nemi)
        .expect("the checkpoint records Nemi")
        .clone();
    stranger
        .npcs
        .insert(crate::content::NpcId::new("retired_person"), record);
    let error = stranger
        .apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
        .expect_err("an unknown NPC cannot be restored");
    assert!(error.contains("retired_person"), "{error}");
    for pruned in [unknown, live_disposable, dead_disposable] {
        assert!(!snapshot.corpse_loot.contains_key(&pruned));
    }
    assert!(
        !snapshot
            .experience
            .encounter_contributions
            .contains(&live_disposable)
    );
    assert!(snapshot.corpse_loot.contains_key(&guard));
    assert_eq!(snapshot.corpse_loot[&guard].scrip, 30);
}

#[test]
fn npc_corpse_loot_validation_keeps_the_cellar_key_single() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let base = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert!(base.is_valid());
    let key = Pickup {
        item: ItemKind::CellarKey,
        quantity: 1,
    };
    let dead_keeper = |loot: Vec<Pickup>| {
        let mut keeper = base
            .npcs
            .get(&NpcId::Nemi)
            .expect("checkpoint carries Nemi")
            .clone();
        keeper.actor.dead = true;
        keeper.corpse_loot.stacks = loot;
        keeper
    };
    // Custody of the single copy is catalog-aware: structural
    // decoding accepts the shape, `apply_catalogs` rejects the
    // inconsistent checkpoints before live state is replaced.
    let apply_catalogs = |snapshot: &mut Snapshot| {
        snapshot.apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
    };

    // A dead keeper holding the unlooted key is the one valid carrier,
    // with scrip alongside it surviving loading.
    let mut unlooted = base.clone();
    let mut keeper = dead_keeper(vec![key]);
    keeper.corpse_loot.scrip = 7;
    unlooted.npcs.insert(NpcId::Innkeeper, keeper);
    assert!(unlooted.is_valid());
    apply_catalogs(&mut unlooted).expect("the unlooted holder corpse keeps custody");
    let saved = unlooted.npcs.get(&NpcId::Innkeeper).expect("keeper");
    assert_eq!(saved.corpse_loot.scrip, 7);

    // A dead holder whose corpse does not carry the unissued copy
    // strands the only key in a rebuilt catalog bag: reject it.
    let mut stranded = base.clone();
    stranded
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(Vec::new()));
    let error = apply_catalogs(&mut stranded)
        .expect_err("a dead holder must carry the unissued copy on the corpse");
    assert!(error.contains("cellar_key"), "{error}");

    // A living keeper carrying corpse loot (key or scrip alone) is not a
    // state the game writes.
    let mut living = base.clone();
    let mut keeper = dead_keeper(Vec::new());
    keeper.actor.dead = false;
    keeper.corpse_loot.scrip = 7;
    living.npcs.insert(NpcId::Innkeeper, keeper);
    assert!(!living.is_valid());

    // No other NPC's corpse may hold the key.
    let mut nemi_loot = base.clone();
    nemi_loot.npcs.insert(NpcId::Nemi, dead_keeper(vec![key]));
    let error =
        apply_catalogs(&mut nemi_loot).expect_err("only the holder's corpse may carry the key");
    assert!(error.contains("cellar_key"), "{error}");

    // Two copies anywhere in the snapshot cannot both be real.
    let mut duplicated = base.clone();
    duplicated
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(vec![key]));
    assert!(
        duplicated
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    let error = apply_catalogs(&mut duplicated).expect_err("two copies cannot both be real");
    assert!(error.contains("cellar_key"), "{error}");

    // The handed-over state: the player carries the key, the journal
    // records issuance, and the dead keeper's remaining corpse holds
    // only other contents.
    let mut handed_over = base.clone();
    assert!(
        handed_over
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    handed_over.npcs.insert(
        NpcId::Innkeeper,
        dead_keeper(vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        }]),
    );
    let mut journal = crate::quest::restore_test_journal(&handed_over.journal);
    journal.record_unique_item_issued(ItemKind::CellarKey);
    handed_over.journal = journal.snapshot();
    assert!(handed_over.is_valid(), "handover state must save");
    apply_catalogs(&mut handed_over).expect("handover custody must load");

    // Storing the issued key in a chest is still carrying it:
    // custody counts the backpack and every chest together (the
    // hatch, reading the backpack alone, stays shut until the key
    // is retrieved), and a second copy in either place is a
    // duplicate.
    let mut stored = handed_over.clone();
    assert!(stored.inventory.remove(ItemKind::CellarKey, 1));
    assert!(
        stored
            .chests
            .get_mut(ChestId::Lamp)
            .add(ItemKind::CellarKey, 1, test_items())
    );
    apply_catalogs(&mut stored).expect("a stored issued key keeps custody");
    let mut duplicated_chest = stored.clone();
    assert!(
        duplicated_chest
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    let error = apply_catalogs(&mut duplicated_chest)
        .expect_err("one copy across backpack and chests, never two");
    assert!(error.contains("cellar_key"), "{error}");

    // The lantern's owned flag likewise counts chest storage as
    // carrying: owned with the copy only in a chest still saves.
    let mut stored_lantern = handed_over.clone();
    stored_lantern.lantern.owned = true;
    assert!(stored_lantern.chests.get_mut(ChestId::Lamp).add(
        ItemKind::IlosLantern,
        1,
        test_items()
    ));
    assert!(
        stored_lantern.is_valid(),
        "stored lantern keeps owned consistent"
    );
    apply_catalogs(&mut stored_lantern).expect("stored lantern loads");

    // A carried key without the issuance record would rebuild a
    // second copy beside the living keeper's catalog key.
    let mut carried_unissued = base.clone();
    assert!(
        carried_unissued
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    let error = apply_catalogs(&mut carried_unissued).expect_err("a carried key implies issuance");
    assert!(error.contains("cellar_key"), "{error}");

    // An issued key left on the corpse would duplicate on looting.
    let mut issued_on_corpse = base.clone();
    issued_on_corpse
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(vec![key]));
    let mut journal = crate::quest::restore_test_journal(&issued_on_corpse.journal);
    journal.record_unique_item_issued(ItemKind::CellarKey);
    issued_on_corpse.journal = journal.snapshot();
    let error =
        apply_catalogs(&mut issued_on_corpse).expect_err("an issued key must sit with the player");
    assert!(error.contains("cellar_key"), "{error}");

    // Encounter corpses never carry the key either.
    let mut encounter_loot = base.clone();
    let loot = SavedCorpseLoot {
        stacks: vec![key],
        ..Default::default()
    };
    encounter_loot
        .corpse_loot
        .insert(EncounterId::Guard(GuardPost::West), loot);
    assert!(!encounter_loot.is_valid());
}

#[test]
fn bed_save_round_trips_consequential_corpse_loot_but_not_disposable_loot() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let (guard, worm) = stage_corpses(&mut world);
    interact_with(&mut world, bed);
    // Sleep-and-save commits the shared sleep effects, so the disposable
    // corpse is cleared and hidden while the guard corpse persists.
    assert!(world.get::<Dead>(worm).is_some());
    assert!(
        world
            .get::<CorpseLoot>(worm)
            .expect("cleared worm corpse")
            .is_empty()
    );
    assert_eq!(world.get::<Visibility>(worm), Some(&Visibility::Hidden));
    assert!(world.get::<Dead>(guard).is_some());
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert_eq!(
        snapshot.corpse_loot[&EncounterId::Guard(GuardPost::West)],
        SavedCorpseLoot {
            stacks: vec![
                Pickup {
                    item: ItemKind::Scrap,
                    quantity: 2,
                },
                Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 1,
                },
            ],
            scrip: 30,
        }
    );
    assert!(
        !snapshot
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );
    // Restore into a fresh world: the guard keeps its stacks and stays
    // lootable, while the worm stays a hidden, empty husk.
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    let fresh_guard = find_encounter(&mut fresh, EncounterId::Guard(GuardPost::West));
    assert!(fresh.get::<Dead>(fresh_guard).is_some());
    assert!(fresh.get::<Collider>(fresh_guard).is_none());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(fresh_guard)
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
    assert_eq!(
        fresh
            .get::<CorpseLoot>(fresh_guard)
            .expect("guard corpse loot")
            .scrip,
        30,
        "consequential corpse retains exactly its remaining scrip"
    );
    assert!(fresh.get::<Visibility>(fresh_guard).is_none());
    let fresh_worm = find_encounter(
        &mut fresh,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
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
    // Once the guard is fully looted, the next save records no loot and
    // the corpse does not return on load.
    {
        let mut looted = world
            .get_mut::<CorpseLoot>(guard)
            .expect("looted guard corpse");
        looted.stacks.clear();
        looted.scrip = 0;
    }
    let day = world.resource::<RespawnClock>().day;
    *world.resource_mut::<RespawnClock>() = RespawnClock {
        day: day + RESPAWN_DAYS - 1,
        last_kill_days: BTreeMap::from([(AreaId::NivalisBasin, day)]),
        ..default()
    };
    interact_with(&mut world, bed);
    assert!(
        world
            .resource::<Messages<RenewArea>>()
            .get_cursor()
            .read(world.resource::<Messages<RenewArea>>())
            .any(|renewal| renewal.0 == AreaId::NivalisBasin)
    );
    let resave = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("resave after looting")
        .clone();
    assert!(
        !resave
            .corpse_loot
            .contains_key(&EncounterId::Guard(GuardPost::West))
    );
    let reloaded_dir = TestDirectory::new();
    let (mut reloaded, _, _, _) = bed_world(reloaded_dir.path());
    reloaded.insert_resource(RunSave(Some(Arc::new(resave))));
    reloaded
        .run_system_once(restore_actors)
        .expect("restore resave");
    let reloaded_guard = find_encounter(&mut reloaded, EncounterId::Guard(GuardPost::West));
    assert!(reloaded.get::<Dead>(reloaded_guard).is_some());
    assert!(
        reloaded
            .get::<CorpseLoot>(reloaded_guard)
            .expect("guard corpse loot")
            .is_empty()
    );
    assert_eq!(
        reloaded.get::<Visibility>(reloaded_guard),
        Some(&Visibility::Hidden)
    );
}

/// The bed-save write path validates unique-item custody with the
/// catalog before writing: a carried-but-unissued key would make
/// an unloadable checkpoint, so the save fails instead of
/// replacing the rollback checkpoint with it.
#[test]
fn bed_save_rejects_inconsistent_unique_custody() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    assert!(world.get_mut::<Inventory>(player).expect("player bag").add(
        ItemKind::CellarKey,
        1,
        test_items()
    ));
    interact_with(&mut world, bed);
    assert!(
        world.resource::<RunSave>().checkpoint().is_none(),
        "inconsistent custody must fail the save, not replace the checkpoint"
    );
    assert_eq!(
        world.resource::<SaveNotice>().text,
        Some("Could not save."),
        "the failed save surfaces instead of reporting success"
    );
}
