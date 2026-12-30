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
        invalid.actors.corpse_loot.insert(key, stacks);
        assert!(
            !invalid.is_valid(),
            "expected structural failure for {key:?}"
        );
    }
    // Scrip alone (no stacks) is remaining loot, not an empty corpse.
    let mut scrip_only = base.clone();
    scrip_only.actors.corpse_loot.insert(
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
    snapshot
        .actors
        .corpse_loot
        .insert(dead_disposable, worm_meat);
    snapshot
        .actors
        .experience
        .encounter_contributions
        .insert(live_disposable);
    assert!(
        snapshot.is_valid(),
        "structural decoding accepts catalog-disposable records"
    );
    let error = snapshot
        .check_fixture(test_save_catalogs(
            &crate::content::test_areas(),
            &crate::content::test_npcs(),
            crate::content::test_skills(),
        ))
        .expect_err("the authoring tool rejects disposable persistence");
    assert!(error.contains("non-consequential"));

    // Catalog-aware loading prunes disposable, unknown, and live corpse loot
    // while keeping consequential corpses intact.
    snapshot.actors.corpse_loot.insert(unknown, scrap.clone());
    snapshot.actors.corpse_loot.insert(live_disposable, scrap);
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
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        })
        .expect("loading prunes invalid corpse records");

    // A civilian record the catalog no longer defines rejects the checkpoint.
    let mut stranger = snapshot.clone();
    let record = stranger
        .caravan_speaker(crate::content::NpcId::Nemi)
        .expect("the checkpoint records Nemi")
        .clone();
    stranger
        .actors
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
            quests: crate::content::test_quests(),
            facts: crate::content::test_facts(),
        })
        .expect_err("an unknown NPC cannot be restored");
    assert!(error.contains("retired_person"), "{error}");
    for pruned in [unknown, live_disposable, dead_disposable] {
        assert!(!snapshot.actors.corpse_loot.contains_key(&pruned));
    }
    assert!(
        !snapshot
            .actors
            .experience
            .encounter_contributions
            .contains(&live_disposable)
    );
    assert!(snapshot.actors.corpse_loot.contains_key(&guard));
    assert_eq!(snapshot.actors.corpse_loot[&guard].scrip, 30);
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
            .actors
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
    let areas = crate::content::test_areas();
    let npcs = crate::content::test_npcs();
    let apply_catalogs = |snapshot: &mut Snapshot| {
        let skills = crate::content::test_skills();
        snapshot.apply_catalogs(test_save_catalogs(&areas, &npcs, skills))
    };

    let with_npc = |id, npc| {
        let mut s = base.clone();
        s.actors.npcs.insert(id, npc);
        s
    };

    // A dead keeper holding the unlooted key is the one valid carrier,
    // with scrip alongside it surviving loading.
    let mut keeper = dead_keeper(vec![key]);
    keeper.corpse_loot.scrip = 7;
    let mut unlooted = with_npc(NpcId::Innkeeper, keeper);
    assert!(unlooted.is_valid());
    apply_catalogs(&mut unlooted).expect("the unlooted holder corpse keeps custody");
    let saved = unlooted.actors.npcs.get(&NpcId::Innkeeper).expect("keeper");
    assert_eq!(saved.corpse_loot.scrip, 7);

    // A dead holder whose corpse does not carry the unissued copy
    // strands the only key in a rebuilt catalog bag: reject it.
    let mut stranded = with_npc(NpcId::Innkeeper, dead_keeper(Vec::new()));
    let error = apply_catalogs(&mut stranded)
        .expect_err("a dead holder must carry the unissued copy on the corpse");
    assert!(error.contains("cellar_key"), "{error}");

    // A living keeper carrying corpse loot (key or scrip alone) is not a
    // state the game writes.
    let mut keeper = dead_keeper(Vec::new());
    keeper.actor.dead = false;
    keeper.corpse_loot.scrip = 7;
    assert!(!with_npc(NpcId::Innkeeper, keeper).is_valid());

    // No other NPC's corpse may hold the key.
    let mut nemi_loot = with_npc(NpcId::Nemi, dead_keeper(vec![key]));
    let error =
        apply_catalogs(&mut nemi_loot).expect_err("only the holder's corpse may carry the key");
    assert!(error.contains("cellar_key"), "{error}");

    // Two copies anywhere in the snapshot cannot both be real.
    let mut duplicated = with_npc(NpcId::Innkeeper, dead_keeper(vec![key]));
    assert!(
        duplicated
            .gear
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
            .gear
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    handed_over.actors.npcs.insert(
        NpcId::Innkeeper,
        dead_keeper(vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        }]),
    );
    let mut journal = crate::quest::restore_test_journal(&handed_over.player.journal);
    journal.record_unique_item_issued(ItemKind::CellarKey);
    handed_over.player.journal = journal.snapshot();
    assert!(handed_over.is_valid(), "handover state must save");
    apply_catalogs(&mut handed_over).expect("handover custody must load");

    // Storing the issued key in a chest is still carrying it:
    // custody counts the backpack and every chest together (the
    // hatch, reading the backpack alone, stays shut until the key
    // is retrieved), and a second copy in either place is a
    // duplicate.
    let mut stored = handed_over.clone();
    assert!(stored.gear.inventory.remove(ItemKind::CellarKey, 1));
    assert!(
        stored
            .gear
            .chests
            .get_mut(ChestId::Lamp)
            .add(ItemKind::CellarKey, 1, test_items())
    );
    apply_catalogs(&mut stored).expect("a stored issued key keeps custody");
    let mut duplicated_chest = stored.clone();
    assert!(
        duplicated_chest
            .gear
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    let error = apply_catalogs(&mut duplicated_chest)
        .expect_err("one copy across backpack and chests, never two");
    assert!(error.contains("cellar_key"), "{error}");

    // The lantern's owned flag likewise counts chest storage as
    // carrying: owned with the copy only in a chest still saves.
    let mut stored_lantern = handed_over.clone();
    stored_lantern.gear.lantern.owned = true;
    assert!(stored_lantern.gear.chests.get_mut(ChestId::Lamp).add(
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
            .gear
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    let error = apply_catalogs(&mut carried_unissued).expect_err("a carried key implies issuance");
    assert!(error.contains("cellar_key"), "{error}");

    // An issued key left on the corpse would duplicate on looting.
    let mut issued_on_corpse = base.clone();
    issued_on_corpse
        .actors
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(vec![key]));
    let mut journal = crate::quest::restore_test_journal(&issued_on_corpse.player.journal);
    journal.record_unique_item_issued(ItemKind::CellarKey);
    issued_on_corpse.player.journal = journal.snapshot();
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
        .actors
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
        snapshot.actors.corpse_loot[&EncounterId::Guard(GuardPost::West)],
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
            .actors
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
            .actors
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

fn spawn_holder_innkeeper(world: &mut World) -> Entity {
    let mut bag = Inventory::default();
    assert!(bag.add(ItemKind::CellarKey, 1, test_items()));
    world
        .spawn((
            NpcId::Innkeeper,
            Transform::default(),
            Health::new(60.0),
            FleeState::civilian(),
            CorpseLoot::empty(AreaId::NivalisBasin),
            bag,
        ))
        .id()
}

fn restore_without_defeats(world: &mut World, label: &str, restore: impl FnOnce(&mut World)) {
    world.init_resource::<Messages<ActorDefeated>>();
    let mut defeats = world
        .resource::<Messages<ActorDefeated>>()
        .get_cursor_current();
    restore(world);
    assert_eq!(
        defeats
            .read(world.resource::<Messages<ActorDefeated>>())
            .count(),
        0,
        "{label} must emit no defeat signal"
    );
}

#[test]
fn transfer_sleep_save_load_loot_and_death_reload_keep_exact_remainder() {
    let dir = TestDirectory::new();
    let (mut world, _bed, player, _) = bed_world(dir.path());
    world.init_resource::<LiveAreaRecords>();
    let (guard, _) = stage_corpses(&mut world);
    let east_guard_id = EncounterId::Guard(GuardPost::East);
    let east_guard = find_encounter(&mut world, east_guard_id);
    world
        .get_mut::<ExperienceReward>(east_guard)
        .expect("east guard reward")
        .player_contributed = true;
    let keeper = spawn_holder_innkeeper(&mut world);
    world
        .get_mut::<Health>(keeper)
        .expect("keeper health")
        .set_current(0.0);
    world.entity_mut(keeper).insert((
        Dead,
        CorpseLoot {
            stacks: vec![
                Pickup {
                    item: ItemKind::CellarKey,
                    quantity: 1,
                },
                Pickup {
                    item: ItemKind::Scrap,
                    quantity: 1,
                },
            ],
            scrip: 18,
            area: AreaId::NivalisBasin,
        },
    ));
    // Partial loot before transfer: take 1 Scrap and 10 scrip from the guard.
    {
        let mut loot = world.get_mut::<CorpseLoot>(guard).expect("guard loot");
        loot.stacks[0].quantity = 1;
        loot.scrip = 20;
    }
    let expected_guard_loot = SavedCorpseLoot {
        stacks: vec![
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            Pickup {
                item: ItemKind::RoachMeat,
                quantity: 1,
            },
        ],
        scrip: 20,
    };
    let initial_xp = *world.get::<Experience>(player).expect("player xp");

    // Transfer out and back into freshly spawned actors (including a fresh
    // catalog CellarKey in the innkeeper's bag).
    capture_area_records(&mut world, AreaId::NivalisBasin);
    let fresh_dir = TestDirectory::new();
    let (mut rebuilt, rebuilt_bed, rebuilt_player, _) = bed_world(fresh_dir.path());
    rebuilt.insert_resource(world.resource::<LiveAreaRecords>().clone());
    let rebuilt_keeper = spawn_holder_innkeeper(&mut rebuilt);
    restore_without_defeats(&mut rebuilt, "area transfer", |world| {
        restore_area_records(world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);
    });
    assert_eq!(
        rebuilt
            .get::<Inventory>(rebuilt_keeper)
            .expect("keeper bag")
            .count(ItemKind::CellarKey),
        0,
        "area transfer must clear the duplicate catalog key from the dead holder's bag"
    );

    // Sleep and save, then load into a fresh world.
    interact_with(&mut rebuilt, rebuilt_bed);
    let first_save = rebuilt
        .resource::<RunSave>()
        .checkpoint()
        .expect("checkpoint after transfer and sleep")
        .clone();
    assert_eq!(
        first_save.actors.corpse_loot[&EncounterId::Guard(GuardPost::West)],
        expected_guard_loot
    );
    assert_eq!(
        first_save.actors.npcs[&NpcId::Innkeeper].corpse_loot.scrip,
        18
    );
    assert!(
        first_save
            .actors
            .experience
            .encounter_contributions
            .contains(&east_guard_id)
    );
    assert_eq!(first_save.player_experience(), initial_xp);
    assert_eq!(rebuilt.get::<Experience>(rebuilt_player), Some(&initial_xp));

    verify_load_loot_again_and_death_reload(
        first_save,
        expected_guard_loot,
        east_guard_id,
        initial_xp,
    );
}

fn verify_load_loot_again_and_death_reload(
    first_save: Snapshot,
    expected_guard_loot: SavedCorpseLoot,
    east_guard_id: EncounterId,
    initial_xp: Experience,
) {
    let load_dir = TestDirectory::new();
    let (mut loaded, loaded_bed, loaded_player, _) = bed_world(load_dir.path());
    let loaded_keeper = spawn_holder_innkeeper(&mut loaded);
    let journal = crate::quest::restore_test_journal(&first_save.player.journal);
    loaded.insert_resource(journal);
    loaded.insert_resource(RunSave(Some(Arc::new(first_save))));
    restore_without_defeats(&mut loaded, "checkpoint load", |world| {
        world
            .run_system_once(restore_actors)
            .expect("restore actors after load");
    });
    assert_eq!(
        loaded
            .get::<Inventory>(loaded_keeper)
            .expect("loaded keeper bag")
            .count(ItemKind::CellarKey),
        0
    );
    let loaded_guard = find_encounter(&mut loaded, EncounterId::Guard(GuardPost::West));
    assert_eq!(
        SavedCorpseLoot::from_live(
            loaded
                .get::<CorpseLoot>(loaded_guard)
                .expect("loaded guard loot")
        ),
        expected_guard_loot
    );
    let loaded_east_guard = find_encounter(&mut loaded, east_guard_id);
    assert!(
        loaded
            .get::<ExperienceReward>(loaded_east_guard)
            .expect("loaded east guard reward")
            .player_contributed
    );

    // Loot again: take the CellarKey + 18 scrip from the innkeeper and the
    // Scrap + 20 scrip from the guard, leaving RoachMeat x1 on the guard.
    loaded
        .resource_mut::<QuestJournal>()
        .record_unique_item_issued(ItemKind::CellarKey);
    assert!(
        loaded
            .get_mut::<Inventory>(loaded_player)
            .expect("player bag")
            .add(ItemKind::CellarKey, 1, test_items())
    );
    loaded
        .get_mut::<Scrip>(loaded_player)
        .expect("player scrip")
        .0 += 18 + 20;
    {
        let mut keeper_loot = loaded
            .get_mut::<CorpseLoot>(loaded_keeper)
            .expect("keeper loot");
        keeper_loot.stacks.retain(|s| s.item != ItemKind::CellarKey);
        keeper_loot.scrip = 0;
    }
    {
        let mut guard_loot = loaded
            .get_mut::<CorpseLoot>(loaded_guard)
            .expect("guard loot");
        guard_loot.stacks.retain(|s| s.item != ItemKind::Scrap);
        guard_loot.scrip = 0;
    }
    interact_with(&mut loaded, loaded_bed);
    let second_save = loaded
        .resource::<RunSave>()
        .checkpoint()
        .expect("checkpoint after looting again")
        .clone();
    assert_eq!(second_save.player_scrip().0, 38);
    assert_eq!(second_save.player_experience(), initial_xp);
    assert_eq!(loaded.get::<Experience>(loaded_player), Some(&initial_xp));
    assert_eq!(
        second_save.actors.npcs[&NpcId::Innkeeper].corpse_loot,
        SavedCorpseLoot {
            stacks: vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            }],
            scrip: 0,
        }
    );

    // Death-reload into another fresh world: verify exact remainder and zero
    // duplicated keys, scrip, XP, or death signals.
    let death_dir = TestDirectory::new();
    let (mut death_world, _, _, _) = bed_world(death_dir.path());
    let death_keeper = spawn_holder_innkeeper(&mut death_world);
    let journal = crate::quest::restore_test_journal(&second_save.player.journal);
    death_world.insert_resource(journal);
    death_world.insert_resource(RunSave(Some(Arc::new(second_save.clone()))));
    restore_without_defeats(&mut death_world, "death reload", |world| {
        world
            .run_system_once(restore_actors)
            .expect("death reload restore");
    });
    assert_eq!(
        death_world
            .get::<Inventory>(death_keeper)
            .expect("death keeper bag")
            .count(ItemKind::CellarKey),
        0
    );
    let keeper_corpse_keys: u32 = death_world
        .get::<CorpseLoot>(death_keeper)
        .expect("death keeper loot")
        .stacks
        .iter()
        .filter(|s| s.item == ItemKind::CellarKey)
        .map(|s| s.quantity)
        .sum();
    assert_eq!(
        second_save.gear.inventory.count(ItemKind::CellarKey) + keeper_corpse_keys,
        1
    );
    let death_guard = find_encounter(&mut death_world, EncounterId::Guard(GuardPost::West));
    assert_eq!(
        SavedCorpseLoot::from_live(
            death_world
                .get::<CorpseLoot>(death_guard)
                .expect("death guard loot")
        ),
        SavedCorpseLoot {
            stacks: vec![Pickup {
                item: ItemKind::RoachMeat,
                quantity: 1,
            }],
            scrip: 0,
        }
    );
}
