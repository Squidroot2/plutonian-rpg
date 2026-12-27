use super::common::*;

#[test]
fn bed_save_preserves_scrip_and_merchant_state_and_restocks_after_six_sleeps() {
    use crate::{attributes::PriceMultiplier, trading::buy_price};

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let items = test_items();
    let merchant_id = ContentId::new("tovan");
    let initial_stock = BTreeMap::from([
        (ItemKind::MethanePouch, 4),
        (ItemKind::Scrap, 6),
        (ItemKind::MethaneIce, 5),
    ]);
    let initial_purse = 250;
    let merchant_entity = world
        .spawn(Merchant::new(merchant_id, initial_stock, initial_purse))
        .id();
    world.entity_mut(player).insert(Scrip(500));

    let charm = *world
        .get::<PriceMultiplier>(player)
        .expect("player charm multiplier");
    let pouch_cost = buy_price(
        items[ItemKind::MethanePouch]
            .base_value()
            .expect("methane pouch is tradable"),
        charm,
    );
    {
        let mut bag = Inventory::default();
        let mut scrip = *world.get::<Scrip>(player).expect("player scrip");
        let mut merchant = world
            .get_mut::<Merchant>(merchant_entity)
            .expect("spawned merchant");
        merchant
            .buy(
                ItemKind::MethanePouch,
                2,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip,
            )
            .expect("valid buy depletes merchant stock");
        world.entity_mut(player).insert((bag, scrip));
    }

    // Days 1..=5 preserve the modified merchant state and player scrip without restocking.
    for day in 1..=5 {
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("read save");
        assert_eq!(saved.player_scrip(), Scrip(500 - pouch_cost * 2));
        let saved_merchant = saved
            .merchant(merchant_id)
            .expect("merchant saved in snapshot");
        assert_eq!(saved_merchant.stock.get(&ItemKind::MethanePouch), Some(&2));
        assert_eq!(saved_merchant.purse, initial_purse + pouch_cost * 2);
        assert_eq!(saved_merchant.restock_started_day, Some(0));
        assert_eq!(saved.world.day, day);

        let live_merchant = world
            .get::<Merchant>(merchant_entity)
            .expect("live merchant");
        assert_eq!(live_merchant.stock_of(ItemKind::MethanePouch), 2);
        assert_eq!(live_merchant.purse(), initial_purse + pouch_cost * 2);
        assert_eq!(live_merchant.restock_started_day(), Some(0));
    }

    // Restore into a fresh merchant with baseline values to verify restore_actors reloads saved state.
    let mut reloaded = read_save(&dir.path()).expect("reload day-5 save");
    reloaded
        .apply_catalogs(
            items,
            &crate::content::test_npcs(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
            crate::content::test_skills(),
        )
        .expect("validate merchant save");
    world.insert_resource(RunSave(Some(Arc::new(reloaded))));
    {
        let mut merchant = world
            .get_mut::<Merchant>(merchant_entity)
            .expect("live merchant");
        *merchant = Merchant::new(
            merchant_id,
            BTreeMap::from([
                (ItemKind::MethanePouch, 4),
                (ItemKind::Scrap, 6),
                (ItemKind::MethaneIce, 5),
            ]),
            initial_purse,
        );
    }
    world
        .run_system_once(restore_actors)
        .expect("restore actors");
    let restored_merchant = world
        .get::<Merchant>(merchant_entity)
        .expect("restored merchant");
    assert_eq!(restored_merchant.stock_of(ItemKind::MethanePouch), 2);
    assert_eq!(restored_merchant.purse(), initial_purse + pouch_cost * 2);
    assert_eq!(restored_merchant.restock_started_day(), Some(0));

    // Sleep 6th day without saving first to verify sleep_without_saving also restocks.
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving");
    let live_merchant = world
        .get::<Merchant>(merchant_entity)
        .expect("restocked merchant");
    assert_eq!(live_merchant.stock_of(ItemKind::MethanePouch), 4);
    assert_eq!(live_merchant.purse(), initial_purse);
    assert_eq!(live_merchant.restock_started_day(), None);
    // Checkpoint remains on day 5 with the pre-restock state.
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("checkpoint preserved")
        .clone();
    assert_eq!(checkpoint.world.day, 5);
    assert_eq!(
        checkpoint
            .merchant(merchant_id)
            .expect("checkpoint merchant")
            .stock
            .get(&ItemKind::MethanePouch),
        Some(&2)
    );

    // Save at bed on day 6 from the day-5 checkpoint to verify saved restock persistence.
    world.resource_mut::<RespawnClock>().day = 5;
    world
        .run_system_once(restore_actors)
        .expect("restore day-5 merchant");
    interact_with(&mut world, bed);
    let day_6 = read_save(&dir.path()).expect("read day-6 save");
    let restocked = day_6.merchant(merchant_id).expect("day-6 merchant");
    assert_eq!(restocked.stock.get(&ItemKind::MethanePouch), Some(&4));
    assert_eq!(restocked.purse, initial_purse);
    assert_eq!(restocked.restock_started_day, None);
}

#[test]
fn merchant_save_rejects_future_restock_day_and_non_tradable_stock() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let merchant_id = ContentId::new("tovan");
    world.spawn(Merchant::new(
        merchant_id,
        BTreeMap::from([(ItemKind::Scrap, 3)]),
        100,
    ));
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut snapshot = read_save(&file).expect("valid checkpoint");

    let mut future_restock = snapshot.clone();
    future_restock
        .merchants
        .get_mut(&merchant_id)
        .expect("saved merchant")
        .restock_started_day = Some(snapshot.world.day + 1);
    assert!(!future_restock.is_valid());

    snapshot
        .merchants
        .get_mut(&merchant_id)
        .expect("saved merchant")
        .stock
        .insert(ItemKind::Battery, 1);
    let error = snapshot
        .apply_catalogs(
            test_items(),
            &crate::content::test_npcs(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
            crate::content::test_skills(),
        )
        .expect_err("non-tradable stock must be rejected");
    assert!(error.contains("non-tradable"), "{error}");
}

#[test]
fn tovan_shop_unlock_survives_bed_save_and_restore() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    assert!(!world.resource::<ShopUnlocks>().tovan);

    world.resource_mut::<ShopUnlocks>().tovan = true;
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("read shop unlock checkpoint");
    assert!(saved.world.tovan_shop_unlocked);

    world.resource_mut::<ShopUnlocks>().tovan = false;
    world.insert_resource(RunSave(Some(Arc::new(saved))));
    world
        .run_system_once(restore_actors)
        .expect("restore shop unlock flag");
    assert!(world.resource::<ShopUnlocks>().tovan);
}

#[test]
fn merchant_stock_follows_its_npc_home_across_departure_and_checkpoint_load() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save")
        .clone();
    let npcs = crate::content::test_npcs();
    let npc = NpcId::Aumer;
    let area = npcs.area(npc);
    assert_eq!(area, Area::ClaraAbbey);
    let id = ContentId::new(npc.key());
    let merchant = Merchant::new(id, BTreeMap::from([(ItemKind::Scrap, 3)]), 77);
    let saved = merchant.saved_after_sleep(0);
    checkpoint.merchants.insert(id, saved.clone());
    world.spawn(merchant);

    capture_area_records(&mut world, Area::default());
    capture_area_records(&mut world, area);
    let captured = world.resource::<LiveAreaRecords>();
    let loaded = LiveAreaRecords::for_new_session(
        Some(&checkpoint),
        &npcs,
        test_placements(),
        &[],
        Area::default(),
    );
    for records in [captured, &loaded] {
        assert!(!records.state(Area::default()).merchants.contains_key(&id));
        assert_eq!(
            records
                .state(area)
                .merchants
                .get(&id)
                .expect("merchant at NPC home")
                .saved_after_sleep(0),
            saved,
        );
    }
}
