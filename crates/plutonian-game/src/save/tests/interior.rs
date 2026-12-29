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
    assert_eq!(checkpoint.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(checkpoint.world.day, RESTOCK_DAYS);
    assert!(
        checkpoint.world.hostile_groups.is_hostile(OUTPOST_GROUP),
        "hostility while Nivalis Basin is absent"
    );
    assert!(
        checkpoint
            .world
            .unlocked_shops
            .contains(&ShopId::new("tovan"))
    );
    assert_eq!(checkpoint.scrip.0, 42);
    assert!(checkpoint.inventory.count(ItemKind::Scrap) >= 2);
    assert_eq!(checkpoint.player_experience(), fixture.staging.experience);
    assert_eq!(checkpoint.progression.level(), fixture.staging.level);
    assert_eq!(checkpoint.meal, Meal::default());
    assert!(
        !checkpoint
            .collected_pickups
            .contains(&fixture.staging.renewing_pickup)
    );
    let nemi = checkpoint.npcs.get(&NpcId::Nemi).expect("absent Nemi");
    assert!(!nemi.actor.dead);
    assert_eq!(nemi.actor.position, [1.0, 2.0, 3.0]);
    let innkeeper = checkpoint
        .npcs
        .get(&NpcId::Innkeeper)
        .expect("absent innkeeper");
    assert!(innkeeper.actor.dead);
    assert_eq!(innkeeper.corpse_loot.scrip, 18);
    assert!(
        checkpoint
            .experience
            .npc_contributions
            .contains(&NpcId::Nemi)
    );
    let guard_id = EncounterId::Guard(GuardPost::West);
    assert!(
        checkpoint
            .experience
            .encounter_contributions
            .contains(&guard_id),
        "absent guard contribution survives"
    );
    assert!(
        !checkpoint
            .encounters
            .get(&guard_id)
            .expect("absent guard")
            .actor
            .dead
    );
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    assert!(checkpoint.encounters[&worm_id].actor.dead);
    assert_eq!(
        checkpoint.corpse_loot[&worm_id].stacks,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 3,
        }]
    );
    assert_eq!(checkpoint.corpse_loot[&worm_id].scrip, 14);
    assert!(
        !checkpoint
            .encounters
            .contains_key(&fixture.staging.surface_disposable),
        "due disposable Nivalis Basin records are omitted"
    );
    assert!(
        checkpoint.encounters[&fixture.staging.relay_victim]
            .actor
            .dead
    );
    assert!(
        !checkpoint
            .corpse_loot
            .contains_key(&fixture.staging.relay_victim)
    );
    let broodmother_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    assert!(checkpoint.encounters[&broodmother_id].actor.dead);
    assert_eq!(
        checkpoint.corpse_loot[&broodmother_id].stacks,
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
    assert_eq!(checkpoint.pickups.len(), 2, "no duplicated loose stacks");
    assert!(checkpoint.pickups.contains(&surface_drop));
    assert!(checkpoint.pickups.contains(&nest_drop));
    let merchant = checkpoint
        .merchant(fixture.staging.merchant_id)
        .expect("absent merchant");
    assert_eq!(merchant.stock.get(&ItemKind::Scrap), Some(&3));
    assert_eq!(merchant.purse, 77);
    assert_eq!(merchant.restock_started_day, None);
    let loaded = read_save(&dir.path()).expect("disk checkpoint reloads");
    assert_eq!(loaded.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(loaded.world.day, RESTOCK_DAYS);
    assert_eq!(loaded.corpse_loot[&worm_id].scrip, 14);
    let keeper = loaded
        .npcs
        .get(&NpcId::Innkeeper)
        .expect("loaded innkeeper");
    assert_eq!(keeper.corpse_loot.scrip, 18);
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
    let unknown_bed = world
        .spawn(CheckpointBed(ContentId::new("no_such_bed")))
        .id();
    let sleep_attempt = |world: &mut World, entity: Entity| {
        // Each run_system_once builds a fresh reader, so clear messages
        // from earlier attempts out of the buffer first.
        world.resource_mut::<Messages<SleepWithoutSaving>>().clear();
        world.write_message(SleepWithoutSaving::new(entity));
        world
            .run_system_once(sleep_without_saving)
            .expect("plain sleep attempt");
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
