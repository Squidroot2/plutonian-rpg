use super::common::*;

#[test]
fn player_progress_survives_the_bed_checkpoint() {
    use crate::{
        combat::Uumma,
        content::{AppearanceChoices, BodyBuild, MarkingStyle, SurfaceRole},
        order::OrderRank,
        player::{PlayerAppearance, Stamina},
    };

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let ranks = AttributeRanks::default()
        .with_rank(AttributeId::Vitality, 12)
        .with_rank(AttributeId::Endurance, 10)
        .with_rank(AttributeId::Focus, 8);
    let progress = CharacterProgress {
        level: crate::level::Level::new(8).expect("valid test level"),
        unspent: 9,
        skill_unspent: 4,
        granted_skill_points: 0,
    };
    let xp = Experience(41);
    world.entity_mut(player).insert((
        ranks.clone(),
        progress,
        xp,
        BackgroundId::Guard,
        OrderRank::Novice,
    ));
    let look = PlayerAppearance::new(AppearanceChoices {
        build: BodyBuild::Broad,
        marking: Some(MarkingStyle::ShoulderBand),
        tints: BTreeMap::from([(SurfaceRole::Skin, [0.375, 0.25, 0.5])]),
        ..default()
    })
    .expect("a valid player look");
    world.entity_mut(player).insert(look.clone());

    let learned = ContentId::new("healing_potion");
    let unlearned = ContentId::new("methane_pouch");
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(learned);
    let heal = ContentId::new("heal");
    let bolt = ContentId::new("crystal_bolt");
    {
        let mut powers = world.actor_data_mut::<KnownPowers>();
        powers.learn(heal);
        powers.learn(bolt);
        powers.set_active(Some(bolt)).expect("learned power");
    }

    let nest = ContentId::new("worm_nest");
    world.actor_data_mut::<DiscoveredLocations>().0.insert(nest);
    world.actor_data_mut::<LastDiscovery>().0 = Some(nest);
    let mut visited = world.actor_data::<VisitedAreas>().clone();
    visited.enter(AreaId::ClaraAbbey);
    *world.actor_data_mut::<VisitedAreas>() = visited.clone();

    interact_with(&mut world, bed);
    assert_eq!(world.actor_data::<LastDiscovery>().0, None);

    let data = crate::save::read_document(&dir.path()).expect("inspect bed save");
    assert_eq!(data["background"], "guard");
    assert_eq!(data["appearance"]["build"], BodyBuild::Broad.key());
    assert_eq!(
        data["appearance"]["marking"],
        MarkingStyle::ShoulderBand.key()
    );
    assert!(data["appearance"]["tints"][SurfaceRole::Skin.key()].is_array());
    let mut saved = read_save(&dir.path()).expect("read bed checkpoint");
    let areas = crate::content::test_areas();
    let npcs = crate::content::test_npcs();
    saved
        .apply_catalogs(test_save_catalogs(
            &areas,
            &npcs,
            crate::content::test_skills(),
        ))
        .expect("resolve bed checkpoint");

    assert_eq!(saved.player.background, Some(BackgroundId::Guard));
    assert_eq!(saved.player.order_rank, OrderRank::Novice);
    assert_eq!(saved.player.appearance, look);
    assert!(saved.player.recipes.knows(learned));
    assert!(!saved.player.recipes.knows(unlearned));
    let powers = saved.player_powers();
    assert!(powers.knows(heal));
    assert!(powers.knows(bolt));
    assert_eq!(powers.active(), Some(bolt));
    assert_eq!(
        saved.player.discovered_locations.0,
        BTreeSet::from([ContentId::new("nivalis"), nest])
    );
    assert_eq!(saved.player.visited_areas, visited);

    let restored = world.spawn((
        Player::default(),
        saved
            .player
            .progression
            .player_components(saved.player.meal, crate::content::test_skills()),
        saved.player_experience(),
    ));
    assert_eq!(restored.get::<AttributeRanks>(), Some(&ranks));
    assert_eq!(restored.get::<CharacterProgress>(), Some(&progress));
    assert_eq!(restored.get::<Experience>(), Some(&xp));
    let effects = ranks.effects();
    assert_eq!(
        restored.get::<Health>().expect("derived health").current(),
        effects.health
    );
    let stamina = restored.get::<Stamina>().expect("derived stamina");
    assert_eq!(
        stamina.tuning(),
        (effects.stamina, effects.stamina_per_second)
    );
    assert_eq!(stamina.fraction(), 1.0);
    let pool = restored.get::<Uumma>().expect("derived uumma");
    assert_eq!(
        (pool.current(), pool.maximum()),
        (effects.uumma, effects.uumma)
    );
    assert!(
        (pool.rate() - effects.uumma_per_second).abs() < 1e-9,
        "uumma rate must match Focus effects, got {}",
        pool.rate()
    );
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
    assert_eq!(morning.player.meal, Meal::default());
    assert!(!world.actor_data::<Meal>().has_eaten());

    // Round-trip a midday snapshot carrying an active meal and verify
    // derived pools match the catalog bonuses.
    let mut midday = morning;
    midday.player.meal = meal;
    let midday_path = dir.0.join("midday.save");
    write_save(&midday_path, &midday).expect("write midday save");
    let loaded = read_save(&midday_path).expect("read midday save");
    assert_eq!(loaded.player.meal, meal);

    let mut check = World::new();
    let restored = check.spawn((
        Player::default(),
        loaded
            .player
            .progression
            .player_components(loaded.player.meal, crate::content::test_skills()),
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
    snapshot
        .player
        .recipes
        .learn(ContentId::new("removed_recipe"));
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
    let known = &run
        .checkpoint()
        .expect("old checkpoint retained")
        .player
        .recipes;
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
    assert_eq!(saved.gear.equipped_consumable, Some(potion));
    assert_eq!(saved.gear.inventory.count(potion), 0);

    let removed = ItemKind::parse("removed_consumable").expect("valid item ID");
    for invalid in [removed, ItemKind::Scrap] {
        snapshot.gear.equipped_consumable = Some(invalid);
        let path = dir.0.join(format!("{invalid}.save"));
        write_save(&path, &snapshot).expect("write structurally valid checkpoint");
        let (loaded, slot) = load(&path, &mut run);
        assert!(!loaded);
        assert!(slot.error().expect("load error").contains(invalid.as_str()));
        assert_eq!(
            run.checkpoint()
                .expect("previous checkpoint")
                .gear
                .equipped_consumable,
            Some(potion)
        );
    }
}
