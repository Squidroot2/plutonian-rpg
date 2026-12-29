use super::common::*;

#[test]
fn authored_ids_round_trip_and_removed_placements_do_not_revive_loot() {
    use crate::content::tests::{variant_enemies, variant_items, variant_placements};

    let items = variant_items();
    let enemies = variant_enemies(&items);
    let placements = variant_placements(&items, &enemies);
    let pickup = placements.pickups().next().expect("authored pickup");
    let (encounter, _) = placements
        .encounter_classes()
        .next()
        .expect("authored encounter");
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut added = read_save(&dir.path()).expect("checkpoint predates the placement");
    added
        .apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: &items,
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: &placements,
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
        .expect("new placements permit old saves");
    assert!(
        !added.encounters.contains_key(&encounter),
        "no saved actor overrides its fresh spawn"
    );

    let mut bag = placements
        .stock(&items)
        .expect("starter stock")
        .get(crate::storage::ChestId::Gear)
        .clone();
    assert_eq!(
        world
            .actor_data_mut::<Equipment>()
            .equip(&mut bag, pickup.stack.item, 10, 5, &items),
        Ok(true)
    );
    world.resource_mut::<CollectedPickups>().0.insert(pickup.id);
    let dropped = world
        .spawn((
            pickup.stack,
            PickupArea(AreaId::NivalisBasin),
            Transform::from_xyz(5.0, 1.0, 4.0),
        ))
        .id();
    world.spawn((
        pickup.stack,
        Transform::default(),
        PlacedPickup {
            id: pickup.id,
            area: pickup.area,
            renews: pickup.renews,
        },
    ));
    world.spawn((
        encounter,
        EncounterClass::Disposable,
        Transform::default(),
        Health::new(0.0),
        Dead,
        CorpseLoot::empty(AreaId::NivalisBasin),
        ExperienceReward::new(82),
    ));
    interact_with(&mut world, bed);

    let mut saved = read_save(&dir.path()).expect("reload authored IDs");
    assert_eq!(saved.collected_pickups, BTreeSet::from([pickup.id]));
    assert_eq!(saved.pickups.len(), 1, "authored pickups are reconstructed");
    assert_eq!(saved.pickups[0].stack, pickup.stack);
    assert_eq!(
        saved.equipment.get(EquipmentSlot::MainHand),
        Some(pickup.stack.item)
    );
    assert!(saved.encounters[&encounter].actor.dead);
    assert!(!saved.corpse_loot.contains_key(&encounter));
    assert!(
        saved
            .apply_catalogs(SaveCatalogs {
                areas: &crate::content::test_areas(),
                items: test_items(),
                shops: crate::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: &placements,
                powers: crate::content::test_powers(),
                recipes: crate::content::test_recipes(),
                skills: crate::content::test_skills(),
            },)
            .expect_err("dropped variants need their item definition")
            .contains("relay_pike")
    );
    assert!(world.despawn(dropped));
    world.actor_data_mut::<Equipment>().slots.clear();
    interact_with(&mut world, bed);

    let mut saved = read_save(&dir.path()).expect("checkpoint after removing the dropped pickup");
    saved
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
        .expect("removed placements do not invalidate the checkpoint");
    assert!(!saved.encounters.contains_key(&encounter));
    assert!(saved.collected_pickups.contains(&pickup.id));
}

#[test]
fn loading_after_balance_changes_returns_gear_and_uses_the_new_actor_maximum() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world
        .actor_data_mut::<Equipment>()
        .slots
        .insert(EquipmentSlot::Body, ItemKind::FieldArmor);
    interact_with(&mut world, bed);
    let mut saved = read_save(&dir.path()).expect("read pre-edit checkpoint");
    let mut entries: Vec<Box<ron::value::RawValue>> =
        ron::from_str(include_str!("../../../../../data/items/catalog.item.ron"))
            .expect("items RON parses");
    let field_armor = entries
        .iter_mut()
        .find(|entry| entry.get_ron().contains("id: \"field_armor\""))
        .expect("field_armor exists in shipped catalog");
    let old_requirement = crate::content::test_items()[ItemKind::FieldArmor]
        .gear()
        .expect("field_armor is gear")
        .minimum_strength;
    let needle = format!("minimum_strength: {old_requirement}");
    let updated = field_armor
        .get_ron()
        .replacen(&needle, "minimum_strength: 50", 1);
    assert_ne!(updated, field_armor.get_ron(), "updated minimum_strength");
    *field_armor = ron::value::RawValue::from_ron(&updated)
        .expect("updated entry parses")
        .to_owned();
    let text = ron::ser::to_string(&entries).expect("serialize updated item catalog");
    let items: Items = ron::from_str(&text).expect("updated RON parses");
    assert_eq!(
        items[ItemKind::FieldArmor]
            .gear()
            .expect("field_armor is gear")
            .minimum_strength,
        50
    );
    saved
        .apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: &items,
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
        .expect("gear can go into the bag");
    assert!(saved.equipment.get(EquipmentSlot::Body).is_none());
    assert_eq!(saved.inventory.count(ItemKind::FieldArmor), 1);

    let (mut rebuilt, _, _, dead_roach) = bed_world(dir.path());
    let worm = encounter_entity(
        &mut rebuilt,
        crate::content::ContentId::new("cave_first_worm"),
    );
    let mut health = rebuilt.get_mut::<Health>(worm).expect("worm health");
    let new_maximum = health.maximum() + 10.0;
    health.set_maximum(new_maximum);
    health.set_current(1.0);
    rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("apply saved health");
    let health = rebuilt.get::<Health>(worm).expect("worm health");
    assert_eq!(health.current(), health.maximum());
    assert!(rebuilt.get::<Dead>(dead_roach).is_some());
    assert!(
        rebuilt
            .get::<CorpseLoot>(dead_roach)
            .expect("saved corpse")
            .is_empty()
    );
}

#[test]
fn frontier_materials_stack_weigh_trade_and_persist_across_checkpoints() {
    use crate::{attributes::PriceMultiplier, trading::item_prices};

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let items = test_items();
    let materials = [
        ItemKind::TholinResin,
        ItemKind::FrostCrystal,
        ItemKind::BasaltCord,
    ];
    let charm = *world
        .get::<PriceMultiplier>(player)
        .expect("player charm multiplier");
    let stock: BTreeMap<_, _> = materials.into_iter().map(|kind| (kind, 4)).collect();
    let merchant_id = ShopId::new("tovan");
    let mut merchant = Merchant::new(merchant_id, stock, 500);
    let mut bag = Inventory::default();
    let mut scrip = Scrip(500);
    let mut expected_weight = 0_u64;

    for kind in materials {
        let prices = item_prices(items, kind, charm).expect("material must be tradable");
        assert!(prices.sell >= 1 && prices.buy > prices.sell);
        let start_scrip = scrip.get();
        let start_purse = merchant.purse();
        merchant
            .buy(kind, 2, items, charm, 0, &mut bag, &mut scrip)
            .expect("buying frontier material succeeds");
        assert_eq!(scrip.get(), start_scrip - prices.buy * 2);
        assert_eq!(merchant.purse(), start_purse + prices.buy * 2);
        assert_eq!(merchant.stock_of(kind), 2);
        merchant
            .sell(kind, 1, items, charm, 0, &mut bag, &mut scrip)
            .expect("selling frontier material succeeds");
        assert_eq!(scrip.get(), start_scrip - prices.buy * 2 + prices.sell);
        assert_eq!(merchant.purse(), start_purse + prices.buy * 2 - prices.sell);
        assert_eq!(merchant.stock_of(kind), 3);
        assert!(bag.add(kind, 2, items));
        assert_eq!(bag.count(kind), 3);
        expected_weight += items[kind].stack_weight_hg(3);
    }

    assert_eq!(
        bag.entries().count(),
        materials.len(),
        "each material must stack into one inventory entry"
    );
    let equipment = Equipment::default();
    assert_eq!(bag.carried_weight_hg(&equipment, items), expected_weight);

    world.entity_mut(player).insert((bag, scrip));
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read frontier material checkpoint");
    for kind in materials {
        assert_eq!(
            saved.inventory.count(kind),
            3,
            "{kind} stack must persist across checkpoint"
        );
    }
}
