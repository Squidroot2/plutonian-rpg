use super::common::*;

#[test]
fn learned_recipes_survive_save_round_trip() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let learned = ContentId::new("healing_potion");
    let unlearned = ContentId::new("other_recipe");
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(learned);
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("reload save with recipes");
    assert!(saved.recipes.knows(learned));
    assert!(!saved.recipes.knows(unlearned));
}

#[test]
fn order_standing_survives_save_round_trip() {
    use crate::order::OrderRank;

    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    *world.actor_data_mut::<OrderRank>() = OrderRank::Novice;
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("reload save with Order standing");
    assert_eq!(saved.order_rank, OrderRank::Novice);
}

#[test]
fn a_meal_benefits_both_pools_survives_loading_and_ends_on_sleep() {
    use crate::{combat::Uumma, food::PoolBonus};

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let soup = ItemKind::parse("worm_shroom_soup").expect("shipped soup item");
    let effects = test_items()[soup]
        .food_effects()
        .expect("soup food effects");
    let ranks = AttributeRanks::default()
        .with_rank(AttributeId::Vitality, 17)
        .with_rank(AttributeId::Focus, 15);
    let base = ranks.effects();
    let meal = Meal::eaten(effects);
    let expected_health = match effects.health {
        Some(PoolBonus::Fortify(points)) => base.health + f64::from(points),
        other => panic!("expected soup to fortify health, got {other:?}"),
    };
    let expected_uumma_rate = match effects.uumma {
        Some(PoolBonus::Quicken(rate)) => base.uumma_per_second + rate,
        other => panic!("expected soup to quicken uumma, got {other:?}"),
    };

    world.entity_mut(player).insert((ranks, meal));
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(soup, 1, test_items())
    );
    interact_with(&mut world, bed);

    // Save at bed clears the active meal both live and in the checkpoint.
    let morning = read_save(&dir.path()).expect("morning checkpoint");
    assert_eq!(morning.meal, Meal::default());
    assert!(!world.actor_data::<Meal>().has_eaten());

    // Round-trip a midday snapshot carrying an active meal and verify
    // derived pools match the catalog bonuses.
    let mut midday = morning;
    midday.meal = meal;
    let midday_path = dir.0.join("midday.save");
    write_save(&midday_path, &midday).expect("write midday save");
    let loaded = read_save(&midday_path).expect("read midday save");
    assert_eq!(loaded.meal, meal);

    let mut check = World::new();
    let restored = check.spawn((
        Player::default(),
        loaded
            .progression
            .player_components(loaded.meal, crate::content::test_skills()),
    ));
    let health = restored.get::<Health>().expect("restored health");
    let uumma = restored.get::<Uumma>().expect("restored uumma");
    assert_eq!(health.maximum(), expected_health);
    assert_eq!(uumma.rate(), expected_uumma_rate);

    // Plain sleep also clears an active meal without saving.
    world.entity_mut(player).insert(meal);
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving clears meal");
    assert_eq!(*world.actor_data::<Meal>(), Meal::default());
}

#[test]
fn loading_rejects_unknown_recipes_without_replacing_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(ContentId::new("methane_pouch"));
    interact_with(&mut world, bed);
    let mut snapshot = read_save(&dir.path()).expect("valid checkpoint");
    snapshot.recipes.learn(ContentId::new("removed_recipe"));
    let invalid_path = dir.0.join("removed-recipe.save");
    write_save(&invalid_path, &snapshot).expect("write structurally valid save");
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == invalid_path)
        .expect("invalid catalog reference appears in picker");
    let mut run = RunSave(world.resource::<RunSave>().0.clone());
    assert!(!slot.load_into(
        index,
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
        },
    ));
    assert!(slot.error().expect("load error").contains("removed_recipe"));
    let known = &run.checkpoint().expect("old checkpoint retained").recipes;
    assert!(known.knows(ContentId::new("methane_pouch")));
    assert!(!known.knows(ContentId::new("removed_recipe")));
}

#[test]
fn inspector_create_rejects_unknown_recipe_ids() {
    let dir = TestDirectory::new();
    let input = dir.0.join("unknown-recipe.json");
    let output = dir.0.join("unknown-recipe.save");
    let mut fixture: serde_json::Value =
        serde_json::from_str(INSPECTOR_JSON).expect("inspector fixture JSON parses");
    fixture["recipes"] = serde_json::json!(["removed_recipe"]);
    fs::write(&input, fixture.to_string()).expect("write modified fixture");
    let error = crate::save::create_from_json(&input, &output)
        .expect_err("unknown recipe must not be written");
    assert!(error.to_string().contains("removed_recipe"), "{error}");
    assert!(!output.exists());
}

#[test]
fn known_and_active_powers_survive_save_round_trip() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let heal = ContentId::new("heal");
    let bolt = ContentId::new("crystal_bolt");
    world.insert_resource(test_items().clone());
    world.insert_resource(crate::content::test_powers().clone());
    world.init_resource::<crate::inventory::InventoryNotice>();
    world.add_observer(crate::inventory::read_manual);
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::HealManual, 1, test_items())
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::CrystalBoltManual, 1, test_items())
    );
    for item in [ItemKind::HealManual, ItemKind::CrystalBoltManual] {
        let key = world
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("manual")
            .key;
        world.trigger(crate::inventory::ReadManual(key));
    }
    {
        let mut powers = world.actor_data_mut::<KnownPowers>();
        powers.set_active(Some(bolt)).expect("learned power");
    }
    interact_with(&mut world, bed);
    let mut saved = read_save(&dir.path()).expect("reload save with powers");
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
        .expect("validate saved powers");
    let restored = saved.player_powers();
    assert!(restored.knows(heal));
    assert!(restored.knows(bolt));
    assert_eq!(restored.active(), Some(bolt));
}

#[test]
fn checkpoint_keeps_an_empty_consumable_selection_and_rejects_invalid_kinds() {
    use crate::inventory::{EquippedConsumable, SelectConsumable, select_consumable};

    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let potion = ItemKind::HealingPotion;
    world.insert_resource(test_items().clone());
    world.add_observer(select_consumable);
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(potion, 1, test_items())
    );
    world.trigger(SelectConsumable(Some(potion)));
    assert_eq!(
        world.actor_data::<EquippedConsumable>().kind(),
        Some(potion)
    );
    assert!(world.actor_data_mut::<Inventory>().remove(potion, 1));
    interact_with(&mut world, bed);

    let mut snapshot = read_save(&dir.path()).expect("read bed checkpoint");
    let mut run = RunSave::default();
    let load = |path: &Path, run: &mut RunSave| {
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let index = slot
            .entries
            .iter()
            .position(|entry| entry.path == path)
            .expect("checkpoint entry");
        let loaded = slot.load_into(
            index,
            run,
            SaveCatalogs {
                areas: &crate::content::test_areas(),
                items: test_items(),
                shops: crate::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: crate::content::test_placements(),
                powers: crate::content::test_powers(),
                recipes: crate::content::test_recipes(),
                skills: crate::content::test_skills(),
            },
        );
        (loaded, slot)
    };
    let path = world
        .resource::<SaveSlot>()
        .active
        .as_ref()
        .expect("bed checkpoint path");
    assert!(load(path, &mut run).0);
    let saved = run.checkpoint().expect("loaded checkpoint");
    assert_eq!(saved.equipped_consumable, Some(potion));
    assert_eq!(saved.inventory.count(potion), 0);

    let removed = ItemKind::parse("removed_consumable").expect("valid item ID");
    for invalid in [removed, ItemKind::Scrap] {
        snapshot.equipped_consumable = Some(invalid);
        let path = dir.0.join(format!("{invalid}.save"));
        write_save(&path, &snapshot).expect("write structurally valid checkpoint");
        let (loaded, slot) = load(&path, &mut run);
        assert!(!loaded);
        assert!(slot.error().expect("load error").contains(invalid.as_str()));
        assert_eq!(
            run.checkpoint()
                .expect("previous checkpoint")
                .equipped_consumable,
            Some(potion)
        );
    }
}
