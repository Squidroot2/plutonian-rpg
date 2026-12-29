use super::composition::ModularCatalog;
use super::items::ConsumableEffect;
pub(crate) use super::test_support::variant_items;
use super::test_support::{RELAY_PIKE, TempDataRoot, append_entry, validate_data_root};
use super::*;
use crate::dialogue::DialogueCatalog;
use strum::VariantArray;

/// Every `NoticeId` variant as a RON notice entry, so a minimal dialogue
/// fixture passes notice validation and reaches the check under test.
fn all_notice_entries() -> String {
    crate::dialogue::NoticeId::VARIANTS
        .iter()
        .map(|id| format!(r#"(id: {}, text: "Notice.")"#, id.key()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A minimal valid inn bed refusal list, so a minimal dialogue fixture
/// passes bed validation and reaches the check under test.
const MINIMAL_BED_REFUSALS: &str = r#"bed_refusals: [(id: "available", outcome: Available)]"#;

const BASIN_ROACH: &str = r#"
    (
        id: "basin_roach",
        level: 1,
        name: "Basin roach",
        health: 51,
        xp: 82,
        loot: [(reward: Item("relay_pike"), min: 2, max: 2, chance: 1.0)],
        behavior: Roach(
            speed_mps: 3.0,
            bite: (range_m: 1.7, windup_seconds: 0.5, recovery_seconds: 0.9, damage: 18),
        ),
    ),
"#;

const PLACED_CONTENT: &str = r#"
(
    starter_stock: [
        (chest: Lamp, stacks: []),
        (chest: Supply, stacks: []),
        (chest: Gear, stacks: [(item: "relay_pike", quantity: 1)]),
    ],
    pickups: [(id: "relay_pike_cache", area: "nivalis_basin", position: (5.5, 2.0, 3.0),
        stack: (item: "relay_pike", quantity: 1))],
    encounters: [
        (id: "basin_roach_site", enemy: "basin_roach", area: "nivalis_basin",
            position: (7.0, 2.0, 110.0)),
        (id: "basin_roach_queen", enemy: "basin_roach", area: "nivalis_basin",
            position: (9.0, 2.0, 110.0), consequential: true),
    ],
    guard_posts: [
        (id: "guard_west", npc: "sella", position: (-4.0, 0.0, -8.0),
            facing_xz: (1.0, 0.0), interaction_height_m: 0.4, consequential: true),
        (id: "guard_east", npc: "orren", position: (-4.0, 0.0, -11.0),
            facing_xz: (1.0, 0.0), interaction_height_m: 0.4, consequential: true),
    ],
    npc_placements: [
        (id: "inn_counter", npc: "innkeeper", area: "nivalis_basin", position: (0.0, 0.0, 0.0), facing_xz: (0.0, 1.0)),
        (id: "road_camp", npc: "ilo", area: "nivalis_basin", position: (2.0, 0.0, 0.0), facing_xz: (0.0, 1.0)),
    ],
)
"#;

pub(crate) fn variant_enemies(items: &Items) -> Enemies {
    let file = append_entry(
        include_str!("../../../../data/enemies/catalog.enemy.ron"),
        BASIN_ROACH,
    );
    let enemies: Enemies = ron::from_str(&file).expect("variant enemies parse");
    enemies.validate(items).expect("variant enemies validate");
    enemies
}

pub(crate) fn variant_placements(items: &Items, enemies: &Enemies) -> Placements {
    let placements: Placements = ron::from_str(PLACED_CONTENT).expect("variant placements parse");
    placements
        .validate(items, enemies, &test_npcs())
        .expect("variant placements validate");
    placements
}

#[test]
fn placements_without_a_person_a_mechanic_needs_are_rejected() {
    let items = variant_items();
    let enemies = variant_enemies(&items);
    for npc in [NpcId::Innkeeper, NpcId::Ilo] {
        let mut placements: Placements =
            ron::from_str(PLACED_CONTENT).expect("fixture placements parse");
        let placed = placements.npc_placements_mut();
        let before = placed.len();
        placed.retain(|entry| entry.npc != npc);
        assert_eq!(placed.len(), before - 1, "fixture places {npc}");
        let error = placements
            .validate(&items, &enemies, &test_npcs())
            .expect_err("a needed placement is missing");
        assert!(error.contains(&npc.to_string()), "{error}");
    }
}

#[test]
fn malformed_catalogs_identify_the_invalid_entry_or_reference() {
    let items = variant_items();
    let enemies = variant_enemies(&items);

    let file = append_entry(
        include_str!("../../../../data/items/catalog.item.ron"),
        &RELAY_PIKE.replace("\"relay_pike\"", "\"trident\""),
    );
    let Err(error) = ron::from_str::<Items>(&file) else {
        panic!("duplicate item IDs must be rejected");
    };
    assert!(error.to_string().contains("Duplicate item ID trident"));

    let file = append_entry(
        include_str!("../../../../data/items/catalog.item.ron"),
        &RELAY_PIKE.replace("reach_m: 3.5", "reach_m: -3.5"),
    );
    let invalid: Items = ron::from_str(&file).expect("negative reach still parses");
    let error = invalid
        .validate()
        .expect_err("negative reach must be rejected");
    assert!(error.contains(Items::PATH) && error.contains("relay_pike"));

    let file = append_entry(
        include_str!("../../../../data/enemies/catalog.enemy.ron"),
        &BASIN_ROACH.replace("xp: 82", "xp: 0"),
    );
    let invalid: Enemies = ron::from_str(&file).expect("zero XP still parses");
    let error = invalid
        .validate(&items)
        .expect_err("enemies must award positive XP");
    assert!(error.contains(Enemies::PATH) && error.contains("basin_roach"));

    let file = PLACED_CONTENT.replace("item: \"relay_pike\"", "item: \"missing_pike\"");
    let invalid: Placements = ron::from_str(&file).expect("unknown references still parse");
    let error = invalid
        .validate(&items, &enemies, &test_npcs())
        .expect_err("missing items are invalid");
    assert!(error.contains(Placements::PATH) && error.contains("missing_pike"));

    for (entry, id) in [
        (
            r#"(
        id: "flat_remedy",
        name: "Flat remedy",
        description: "A vial with nothing curative in it.",
        weight_hg: 5,
        pickup_model: "models/methane_pouch.glb",
        pickup_size_m: (0.62, 0.6, 0.62),
        kind: Consumable(effect: Heal(strength: 0), duration_s: 0.8),
    ),"#,
            "flat_remedy",
        ),
        (
            r#"(
        id: "instant_remedy",
        name: "Instant remedy",
        description: "A vial with no time to drink it.",
        weight_hg: 5,
        pickup_model: "models/methane_pouch.glb",
        pickup_size_m: (0.62, 0.6, 0.62),
        kind: Consumable(effect: Heal(strength: 10), duration_s: 0.0),
    ),"#,
            "instant_remedy",
        ),
        (
            r#"(
        id: "bad_outcrop_material",
        name: "Bad outcrop material",
        description: "A material pointing at a non-model outcrop path.",
        weight_hg: 5,
        pickup_model: "models/frost_crystal.glb",
        outcrop_model: Some("textures/not_a_model.png"),
        pickup_size_m: (0.62, 0.6, 0.62),
        kind: Material,
    ),"#,
            "bad_outcrop_material",
        ),
    ] {
        let file = append_entry(
            include_str!("../../../../data/items/catalog.item.ron"),
            entry,
        );
        let invalid: Items = ron::from_str(&file).expect("invalid item entry parses");
        let error = invalid
            .validate()
            .expect_err("invalid item entry must fail validation");
        assert!(
            error.contains(Items::PATH) && error.contains(id),
            "unexpected error: {error}"
        );
    }
}

#[test]
fn frontier_materials_load_as_outcrop_materials_and_validate_in_loot_tables() {
    let items = test_items();
    for (kind, has_outcrop) in [
        (ItemKind::TholinResin, true),
        (ItemKind::FrostCrystal, true),
        (ItemKind::BasaltCord, false),
    ] {
        let def = &items[kind];
        assert!(def.gear().is_none(), "{kind} must not be gear");
        assert!(!def.is_quest_item(), "{kind} must not be a quest item");
        assert_eq!(def.outcrop_model().is_some(), has_outcrop);
        if let Some(outcrop) = def.outcrop_model() {
            assert_ne!(
                outcrop, def.pickup_model,
                "{kind} outcrop must be distinct from its loose pickup"
            );
        }
    }

    // Confirms #1095 Clan caster loot tables can reference frost_crystal directly.
    let caster_entry = r#"
    (
        id: "loot_probe_caster",
        level: 3,
        name: "Loot probe caster",
        health: 40,
        xp: 60,
        loot: [(reward: Item("frost_crystal"), min: 1, max: 2, chance: 0.5)],
        behavior: Roach(
            speed_mps: 3.0,
            bite: (range_m: 1.5, windup_seconds: 0.5, recovery_seconds: 0.9, damage: 10),
        ),
    ),
"#;
    let enemies: Enemies = ron::from_str(&append_entry(
        include_str!("../../../../data/enemies/catalog.enemy.ron"),
        caster_entry,
    ))
    .expect("enemy catalog with frost_crystal loot parses");
    enemies
        .validate(items)
        .expect("frost_crystal must validate as enemy loot");
}

#[test]
fn carried_weight_saturates_for_large_authored_weights() {
    use crate::{attributes::MAX_RANK, equipment::Equipment, inventory::Inventory};

    let pike_hg = u64::MAX / 2 + 1;
    let entry = RELAY_PIKE
        .replace("weight_hg: 51", &format!("weight_hg: {pike_hg}"))
        .replace("profile: Spear", "profile: Shortsword");
    let file = append_entry(
        include_str!("../../../../data/items/catalog.item.ron"),
        &entry,
    );
    let items: Items = ron::from_str(&file).expect("large item weights parse");
    items.validate().expect("large item weights validate");
    let pike = ItemKind::parse("relay_pike").expect("fixture item ID");
    let mut bag = Inventory::default();
    let mut equipment = Equipment::default();

    assert!(bag.add(pike, 2, &items));
    assert_eq!(bag.carried_weight_hg(&equipment, &items), u64::MAX);
    assert_eq!(
        equipment.equip(&mut bag, pike, MAX_RANK, MAX_RANK, &items),
        Ok(true)
    );
    assert_eq!(equipment.weight_hg(&items), pike_hg);
    assert_eq!(bag.carried_weight_hg(&equipment, &items), u64::MAX);
    assert!(!crate::attributes::CarryLimits::default().allows_movement(u64::MAX));

    assert_eq!(
        equipment.equip(&mut bag, pike, MAX_RANK, MAX_RANK, &items),
        Ok(true)
    );
    assert_eq!(bag.count(pike), 0);
    assert_eq!(equipment.weight_hg(&items), u64::MAX);
}

#[test]
fn out_of_range_enemy_levels_fail_validation() {
    let items = variant_items();

    for level in [0, crate::level::MAX_LEVEL + 1] {
        let file = include_str!("../../../../data/enemies/catalog.enemy.ron").replacen(
            "level: 1",
            &format!("level: {level}"),
            1,
        );
        let invalid: Enemies =
            ron::from_str(&file).expect("out-of-range level parses as raw value");
        let error = invalid
            .validate(&items)
            .expect_err("out-of-range enemy level must fail boot validation");
        assert!(
            error.contains(Enemies::PATH) && error.contains("ice_worm") && error.contains("level")
        );
    }
}

#[test]
fn initial_tradables_have_positive_base_values_and_non_positive_is_rejected() {
    let items = test_items();
    assert_eq!(items[ItemKind::BeaconCore].base_value(), None);
    assert_eq!(items[ItemKind::CellarKey].base_value(), None);

    let zero_value = include_str!("../../../../data/items/catalog.item.ron").replacen(
        "base_value: Some(10)",
        "base_value: Some(0)",
        1,
    );
    let invalid: Items = ron::from_str(&zero_value).expect("zero base_value parses");
    let error = invalid
        .validate()
        .expect_err("non-positive base_value must fail validation");
    assert!(error.contains(Items::PATH) && error.contains("scrap"));

    let priced_core = include_str!("../../../../data/items/catalog.item.ron").replacen(
        "id: \"beacon_core\",",
        "id: \"beacon_core\", base_value: Some(50),",
        1,
    );
    let invalid: Items = ron::from_str(&priced_core).expect("priced beacon_core parses");
    let error = invalid
        .validate()
        .expect_err("beacon_core cannot have a base value");
    assert!(error.contains(Items::PATH) && error.contains("beacon_core"));

    let priced_key = include_str!("../../../../data/items/catalog.item.ron").replacen(
        "id: \"cellar_key\",",
        "id: \"cellar_key\", base_value: Some(50),",
        1,
    );
    let invalid: Items = ron::from_str(&priced_key).expect("priced cellar_key parses");
    let error = invalid
        .validate()
        .expect_err("cellar_key cannot have a base value");
    assert!(error.contains(Items::PATH) && error.contains("cellar_key"));
}

#[test]
fn the_cellar_key_is_a_unique_quest_item_outside_ordinary_stacks() {
    let items = test_items();
    let key = &items[ItemKind::CellarKey];
    assert!(key.is_quest_item(), "the cellar key is a quest item");
    assert!(
        ItemKind::CellarKey.is_unique_quest_item(),
        "the cellar key exists at most once per inventory"
    );
    assert!(!key.stacks(), "the cellar key never stacks");
    assert!(key.gear().is_none(), "the cellar key equips nowhere");
    assert!(
        items
            .validate_stack(crate::inventory::Pickup {
                item: ItemKind::CellarKey,
                quantity: 1,
            })
            .is_err(),
        "the cellar key rides in no ordinary stack"
    );
}

#[test]
fn healing_potion_is_a_stacking_consumable() {
    let items = test_items();
    let potion = &items[ItemKind::HealingPotion];
    assert!(
        potion.stacks(),
        "remedies move as ordinary inventory stacks"
    );
    let strength = match potion.consumable_effect() {
        Some(ConsumableEffect::Heal { strength }) => strength,
        other => panic!("healing_potion must be a healing consumable, got {other:?}"),
    };
    assert!(strength > 0, "heal strength is a positive catalog value");
    let duration_s = potion
        .use_duration_s()
        .expect("healing_potion carries a use duration");
    assert!(
        duration_s.is_finite() && duration_s > 0.0,
        "use duration is a positive catalog value"
    );
    items
        .validate_stack(crate::inventory::Pickup {
            item: ItemKind::HealingPotion,
            quantity: 3,
        })
        .expect("potions ride as ordinary inventory stacks");
}

#[test]
fn healing_potion_is_crafted_at_a_station_from_mycelium() {
    let recipes = test_recipes();
    let recipe = recipes
        .get(ContentId::new("healing_potion"))
        .expect("the remedy recipe is cataloged");
    assert_eq!(
        recipe.station,
        RecipeStation::CraftingStation,
        "potions are prepared at a station, never in the field"
    );
    assert!(
        recipe
            .ingredients
            .iter()
            .any(|stack| stack.item == ItemKind::Mycelium),
        "the remedy cost centres on mycelium"
    );
    assert_eq!(recipe.output.item, ItemKind::HealingPotion);
    assert!(recipe.output.quantity > 0, "the recipe produces potions");
}

#[test]
fn full_catalog_selection_includes_optional_catalogs() {
    let catalogs = load_catalogs(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
        CatalogSelection::ALL,
    )
    .expect("shipped data root validates");
    assert!(catalogs.statuses.is_some());
    assert!(catalogs.dialogue.is_some());
    assert!(catalogs.quests.is_some());
}

/// Minimal encounter entries for every placement the shipped defeat
/// requirements name, so a fixture placements catalog still resolves
/// the shipped quests' references during a full data-root validation.
fn named_defeat_encounters() -> String {
    use crate::quest::{
        CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, INN_INFESTATION,
        INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE, test_journal,
    };
    let journal = test_journal();
    let mut named = std::collections::BTreeSet::new();
    for (quest, objective) in [
        (CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
        (INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE),
        (INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE),
    ] {
        named.extend(
            journal
                .defeat_requirement(quest, objective)
                .expect("shipped defeat requirement")
                .placements,
        );
    }
    named
        .iter()
        .map(|id| {
            format!(
                r#"(id: "{id}", enemy: "relay_roach", area: "nivalis_basin", position: (0.0, 0.0, 0.0)),"#
            )
        })
        .collect::<Vec<_>>()
        .join("\n                    ")
}

#[test]
fn boot_and_tool_validation_identify_invalid_guard_posts() {
    let temp = TempDataRoot::copy_shipped("guard-posts");
    let placement_path = temp.path().join(catalog_relative_path::<Placements>());
    let guard_post = |id: &str, npc: &str, facing_xz: (f32, f32), consequential: bool| {
        format!(
            "(id: {id:?}, npc: {npc:?}, position: (0.0, 0.0, 0.0),
                facing_xz: {facing_xz:?}, interaction_height_m: 0.4,
                consequential: {consequential})"
        )
    };
    let named_encounters = named_defeat_encounters();
    let catalog = |encounter_id: &str, posts: &[&str]| {
        let posts = posts.join(", ");
        format!(
            r#"(
                starter_stock: [(chest: Lamp, stacks: []), (chest: Supply, stacks: []),
                    (chest: Gear, stacks: [])],
                pickups: [],
                encounters: [(id: {encounter_id:?}, enemy: "relay_roach",
                    area: "nivalis_basin", position: (0.0, 0.0, 0.0)),
                    (id: "clara_camp_leader", enemy: "clan_caster",
                    area: "clara_abbey", position: (0.0, 0.0, 0.0), consequential: true,
                    defense_group: Some("clan_hunting_camp"), speaker: Some("clara_camp_leader")),
                    {named_encounters}],
                guard_posts: [{posts}],
                npc_routes: [
                    (id: "ilo_waystone_rounds", area: "nivalis_basin", stops: [Home(pause_seconds: 1.0)]),
                ],
                npc_placements: [
                    (id: "inn_counter", npc: "innkeeper", area: "nivalis_basin", position: (0.0, 0.0, 0.0), facing_xz: (0.0, 1.0)),
                    (id: "road_camp", npc: "ilo", area: "nivalis_basin", position: (2.0, 0.0, 0.0), facing_xz: (0.0, 1.0)),
                ],
            )"#
        )
    };
    let forward = (0.0, 1.0);
    let west = &guard_post("guard_west", "sella", forward, true);
    let east = &guard_post("guard_east", "orren", forward, true);
    let roach = "fixture_roach";
    let valid = catalog(roach, &[west, east]);
    std::fs::write(&placement_path, &valid).expect("test placement catalog writes");
    validate_data_root(temp.path()).expect("the fixture with two consequential posts validates");

    let items = test_items();
    let enemies = test_enemies();
    let npcs = test_npcs();
    let backgrounds = test_backgrounds();
    let assert_rejected = |catalog: &str, npcs: &Npcs, entry: &str, reason: &str| {
        let placements: Placements = ron::from_str(catalog).expect("invalid entries still parse");
        let boot_error = validate_catalogs(ValidationCatalogs {
            areas: &test_areas(),
            items,
            shops: test_shops(),
            enemies,
            placements: &placements,
            npcs,
            powers: test_powers(),
            recipes: test_recipes(),
            locations: test_locations(),
            backgrounds: &backgrounds,
            skills: test_skills(),
            statuses: test_statuses(),
        })
        .expect_err("boot rejects an invalid guard post")
        .to_string();
        std::fs::write(&placement_path, catalog).expect("test placement catalog writes");
        let tool_error =
            validate_data_root(temp.path()).expect_err("tools reject an invalid guard post");
        for error in [boot_error, tool_error] {
            assert!(error.contains(entry) && error.contains(reason), "{error}");
        }
    };
    for (catalog, entry, reason) in [
        (catalog(roach, &[west]), "guard_east", "Missing"),
        (
            catalog(roach, &[west, west]),
            "guard_west",
            "Duplicate encounter",
        ),
        (
            catalog("guard_west", &[west, east]),
            "guard_west",
            "Duplicate encounter",
        ),
        (
            catalog(
                roach,
                &[west, &guard_post("guard_east", "sella", forward, true)],
            ),
            "guard_east",
            "repeats guard assignment sella",
        ),
        (
            catalog(
                roach,
                &[
                    west,
                    &guard_post("guard_east", "missing_guard", forward, true),
                ],
            ),
            "guard_east",
            "missing_guard",
        ),
        (
            catalog(
                roach,
                &[
                    &guard_post("guard_west", "sella", (f32::INFINITY, 0.0), true),
                    east,
                ],
            ),
            "guard_west",
            "finite facing",
        ),
        (
            catalog(
                roach,
                &[west, &guard_post("guard_east", "orren", forward, false)],
            ),
            "guard_east",
            "must set consequential: true",
        ),
    ] {
        assert_rejected(&catalog, &npcs, entry, reason);
    }

    // NPC definitions are a prerequisite of placements, so an unarmed guard
    // is reported before any post builds its loadout.
    let unarmed = r#"[(id: "sella", name: "Sella", role: guard, equipment: [])]"#;
    let parsed: Npcs = ron::from_str(unarmed).expect("an unarmed guard still parses");
    std::fs::write(temp.path().join(catalog_relative_path::<Npcs>()), unarmed)
        .expect("test NPC catalog writes");
    assert_rejected(&valid, &parsed, "entry sella", "main-hand melee weapon")
}

#[test]
fn unknown_manual_power_reports_the_item_catalog_and_reference() {
    let temp = TempDataRoot::copy_shipped("manual-power-reference");
    let path = temp.path().join("items/catalog.item.ron");
    let catalog = std::fs::read_to_string(&path).expect("item catalog reads");
    let invalid = catalog.replacen(
        "Manual(power: \"heal\")",
        "Manual(power: \"missing_power\")",
        1,
    );
    assert_ne!(invalid, catalog, "the shipped Heal manual must exist");
    std::fs::write(path, invalid).expect("invalid item catalog writes");

    let error = validate_data_root(temp.path()).expect_err("unknown Power must fail validation");
    assert!(
        error.starts_with("items/catalog.item.ron: "),
        "unexpected error: {error}"
    );
    assert!(error.contains("heal_manual"), "unexpected error: {error}");
    assert!(error.contains("missing_power"), "unexpected error: {error}");
}

#[test]
fn each_catalog_selection_reads_and_checks_only_its_stages() {
    let save_temp = TempDataRoot::copy_shipped("save-subset");
    std::fs::remove_file(save_temp.path().join("dialogue/catalog.dialogue.ron"))
        .expect("dialogue catalog removes");
    std::fs::write(save_temp.path().join("quests/catalog.quest.ron"), "(")
        .expect("corrupt quest catalog writes");
    load_catalogs(save_temp.path(), CatalogSelection::SAVE)
        .expect("save catalog loading ignores missing dialogue and invalid quests");
    let fixture_error = load_catalogs(save_temp.path(), CatalogSelection::FIXTURE)
        .err()
        .expect("fixture creation reads quests")
        .to_string();
    assert!(
        fixture_error.starts_with("quests/catalog.quest.ron: "),
        "{fixture_error}"
    );
    let full_error =
        validate_data_root(save_temp.path()).expect_err("full validation still checks dialogue");
    assert!(full_error.starts_with("dialogue/catalog.dialogue.ron: "));

    let sim_temp = TempDataRoot::copy_shipped("sim-subset");
    for unread in [
        "dialogue/catalog.dialogue.ron",
        "skills/catalog.skill.ron",
        "statuses/catalog.status.ron",
        "world/catalog.world.ron",
    ] {
        std::fs::remove_file(sim_temp.path().join(unread)).expect("unread catalog removes");
    }
    let sim_catalogs = load_catalogs(sim_temp.path(), CatalogSelection::SIM)
        .expect("sim catalog loading ignores dialogue, skills, statuses and world rules");
    assert!(sim_catalogs.world_rules.is_none());
    assert!(sim_catalogs.dialogue.is_none());
    assert!(sim_catalogs.skills.is_none());
    assert!(sim_catalogs.statuses.is_none());
    assert!(sim_catalogs.quests.is_some());

    // Quests read locations, so no selection that runs them tolerates a gap.
    std::fs::write(
        sim_temp.path().join(catalog_relative_path::<Locations>()),
        r#"(
            locations: [(id: "nivalis", name: "Nivalis", kind: Settlement,
                position: (0.0, 0.0, 5.0), radius_m: 45.0, xp: 0)],
            landmarks: [],
            regions: [],
        )"#,
    )
    .expect("starting location alone writes");
    let sim_error = load_catalogs(sim_temp.path(), CatalogSelection::SIM)
        .err()
        .expect("quests name locations the catalog no longer defines")
        .to_string();
    assert!(sim_error.contains("quests/"), "{sim_error}");

    let fixture_temp = TempDataRoot::copy_shipped("fixture-subset");
    std::fs::remove_file(fixture_temp.path().join("dialogue/catalog.dialogue.ron"))
        .expect("dialogue catalog removes");
    load_catalogs(fixture_temp.path(), CatalogSelection::FIXTURE)
        .expect("fixture creation ignores dialogue");

    let full_temp = TempDataRoot::copy_shipped("full-selection");
    for path in VALIDATED_CATALOG_PATHS {
        let file = full_temp.path().join(path);
        let held = std::fs::read(&file).expect("selected catalog reads");
        std::fs::remove_file(&file).expect("selected catalog removes");
        let error = validate_data_root(full_temp.path()).expect_err("ALL reads every catalog");
        assert!(error.starts_with(&format!("{path}: ")), "{error}");
        std::fs::write(file, held).expect("selected catalog restores");
    }
}

#[test]
fn validated_callbacks_fire_only_after_the_complete_selected_request_succeeds() {
    // A complete authored locations file whose second record names an
    // unknown area: the failure is a cross-reference discovered after the
    // locations file itself validates, so no buffered path may be reported.
    let failing = TempDataRoot::copy_shipped("validated-callback-failure");
    let locations_path = catalog_relative_path::<Locations>();
    std::fs::write(
        failing.path().join(locations_path),
        r#"(
            locations: [
                (id: "nivalis", name: "Nivalis", kind: Settlement, position: (0.0, 0.0, 5.0), radius_m: 45.0, xp: 0),
                (id: "nowhere_port", name: "Nowhere Port", kind: Facility, area: "nonexistent_area", position: (1.0, 0.0, 1.0), radius_m: 10.0, xp: 7),
            ],
            landmarks: [],
            regions: [],
        )"#,
    )
    .expect("write minimal locations catalog");
    let mut reported: Vec<String> = Vec::new();
    let error = load_catalogs_with_report(
        failing.path(),
        CatalogSelection::ALL,
        |path| reported.push(path.to_owned()),
        |_| {},
    )
    .err()
    .expect("a location naming an unknown area must fail validation")
    .to_string();
    assert!(
        reported.is_empty(),
        "no catalog may be reported after a failure: {reported:?}"
    );
    for expected in [
        locations_path,
        "nowhere_port",
        "field area",
        "nonexistent_area",
    ] {
        assert!(error.contains(expected), "{error}");
    }

    // Complete success under ALL reports the full shared order exactly once.
    let complete = TempDataRoot::copy_shipped("validated-callback-success");
    let mut reported: Vec<String> = Vec::new();
    load_catalogs_with_report(
        complete.path(),
        CatalogSelection::ALL,
        |path| reported.push(path.to_owned()),
        |_| {},
    )
    .expect("shipped catalogs load");
    assert_eq!(reported, VALIDATED_CATALOG_PATHS);

    // A subset selection reports the shared order filtered to its catalogs:
    // SIM loads the mandatory catalogs plus locations, quests and facts.
    let sim = TempDataRoot::copy_shipped("validated-callback-sim");
    let mut reported: Vec<String> = Vec::new();
    load_catalogs_with_report(
        sim.path(),
        CatalogSelection::SIM,
        |path| reported.push(path.to_owned()),
        |_| {},
    )
    .expect("sim catalogs load");
    let excluded = [
        catalog_relative_path::<Skills>(),
        catalog_relative_path::<Statuses>(),
        <DialogueCatalog as ModularCatalog>::PATH,
        <WorldRules as ModularCatalog>::PATH,
    ];
    let expected: Vec<String> = VALIDATED_CATALOG_PATHS
        .iter()
        .filter(|path| !excluded.contains(path))
        .map(|path| (*path).to_owned())
        .collect();
    assert_eq!(reported, expected);
}

#[test]
fn skill_graph_validation_runs_at_boot_in_save_loading_and_in_the_validator() {
    let mut invalid = test_skills().clone();
    let stranded = invalid
        .ids()
        .find(|id| !invalid.centre_links.contains(id))
        .expect("the shipped graph has a perk beyond the centre entries");
    invalid
        .links
        .retain(|link| link.from != stranded && link.to != stranded);
    let boot_error = validate_catalogs(ValidationCatalogs {
        areas: &test_areas(),
        items: test_items(),
        shops: test_shops(),
        enemies: test_enemies(),
        placements: test_placements(),
        npcs: &test_npcs(),
        powers: test_powers(),
        recipes: test_recipes(),
        locations: test_locations(),
        backgrounds: &test_backgrounds(),
        skills: &invalid,
        statuses: test_statuses(),
    })
    .expect_err("boot rejects a skill graph with an unreachable perk")
    .to_string();
    assert!(boot_error.contains(&stranded.to_string()), "{boot_error}");

    let temp = TempDataRoot::copy_shipped("skill-graph");
    // Authored as RON text because the CLI path reads files, not parsed data.
    std::fs::write(
        temp.path().join("skills/catalog.skill.ron"),
        r#"(
            centre: (x: 0.0, y: 0.0),
            centre_links: ["footwork"],
            modifier_groups: [
                (id: "movement_speed", target: MovementSpeed, policy: Additive),
                (id: "melee_damage", target: MeleeDamage, policy: Additive),
            ],
            skills: [(
                id: "footwork",
                name: "Footwork",
                description: "Entry perk.",
                position: (x: 0.0, y: 3.0),
                ranks: [(
                    description: "Rank one.",
                    requirements: [(attribute: Strength, minimum: 5)],
                    effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5)],
                )],
            ), (
                id: "stranded",
                name: "Stranded",
                description: "No route from the centre.",
                position: (x: 3.0, y: 0.0),
                ranks: [(
                    description: "Rank one.",
                    requirements: [(attribute: Strength, minimum: 5)],
                    effects: [Modifier(target: MeleeDamage, group: "melee_damage", percent: 5)],
                )],
            )],
            links: [],
        )"#,
    )
    .expect("invalid skill catalog writes");
    let tool_error = validate_data_root(temp.path()).expect_err("the validator rejects the graph");
    assert!(
        tool_error.starts_with("skills/catalog.skill.ron: "),
        "{tool_error}"
    );
    assert!(tool_error.contains("stranded"), "{tool_error}");
    let save_error = load_catalogs(temp.path(), CatalogSelection::SAVE)
        .err()
        .expect("save catalog loading rejects the graph");
    assert!(save_error.to_string().contains("stranded"), "{save_error}");
}

#[test]
fn dialogue_skill_requirements_fail_content_validation() {
    // Read the shipped perk and its cap from the catalog so retuning the
    // graph cannot silently change what "impossible" means here.
    let known = test_skills()
        .skills
        .first()
        .expect("the shipped graph defines a perk");
    let known_id = known.id.to_string();
    let above_cap =
        u8::try_from(known.max_rank() + 1).expect("the shipped rank cap fits a rank byte");
    let dialogue_with_requirement = |skill_id: &str, minimum_rank: u8| {
        let profiles = test_npcs()
            .ids()
            .chain(test_placements().encounter_speakers())
            .map(|id| {
                if id == NpcId::Nemi {
                    format!(
                        r#"(id: "{}", name: "Nemi", topics: [(
                id: "route",
                label: "Ask about the route",
                requires_skill: Some((id: "{skill_id}", minimum_rank: {minimum_rank})),
                reply: Text("Follow the blue lamps."),
            )])"#,
                        id.key()
                    )
                } else {
                    format!(
                        r#"(id: "{}", name: "Speaker", topics: [(id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps."))])"#,
                        id.key()
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let notices = all_notice_entries();
        format!("(profiles: [{profiles}], notices: [{notices}], {MINIMAL_BED_REFUSALS})")
    };
    let cases: [(String, u8); 3] = [
        ("missing_perk".to_owned(), 1),
        (known_id.clone(), 0),
        (known_id.clone(), above_cap),
    ];
    for (skill_id, minimum_rank) in cases {
        let temp = TempDataRoot::copy_shipped("dialogue-skill-requirement");
        // Authored as RON text because the CLI path reads files, not parsed data.
        std::fs::write(
            temp.path().join("dialogue/catalog.dialogue.ron"),
            dialogue_with_requirement(&skill_id, minimum_rank),
        )
        .expect("dialogue catalog writes");
        let error = validate_data_root(temp.path())
            .expect_err("an invalid skill requirement must fail validation");
        assert!(
            error.starts_with("dialogue/catalog.dialogue.ron: "),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("nemi/route") && error.contains(&skill_id),
            "the error must name the topic and skill: {error}"
        );
    }

    let temp = TempDataRoot::copy_shipped("dialogue-skill-requirement-valid");
    std::fs::write(
        temp.path().join("dialogue/catalog.dialogue.ron"),
        dialogue_with_requirement(&known_id, 1),
    )
    .expect("dialogue catalog writes");
    validate_data_root(temp.path()).expect("a requirement the perk can meet validates");
}

#[test]
fn skill_inspect_references_fail_content_validation_without_their_perk() {
    let temp = TempDataRoot::copy_shipped("skill-inspect-requirement");
    // Replace dialogue with a skill-gate-free catalog so validation reaches
    // the code-authored inspection check instead of stopping at dialogue gates.
    let profiles = test_npcs()
        .ids()
        .chain(test_placements().encounter_speakers())
        .map(|id| {
            format!(
                r#"(id: "{}", name: "Speaker", topics: [(id: "route", label: "Ask about the route", reply: Text("Follow the blue lamps."))])"#,
                id.key()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let notices = all_notice_entries();
    std::fs::write(
        temp.path().join("dialogue/catalog.dialogue.ron"),
        format!("(profiles: [{profiles}], notices: [{notices}], {MINIMAL_BED_REFUSALS})"),
    )
    .expect("dialogue catalog writes");
    // Authored as RON text because the CLI path reads files, not parsed data.
    std::fs::write(
        temp.path().join("skills/catalog.skill.ron"),
        r#"(
            centre: (x: 0.0, y: 0.0),
            centre_links: ["footwork"],
            modifier_groups: [
                (id: "movement_speed", target: MovementSpeed, policy: Additive),
            ],
            skills: [(
                id: "footwork",
                name: "Footwork",
                description: "Entry perk.",
                position: (x: 0.0, y: 3.0),
                ranks: [(
                    description: "Rank one.",
                    requirements: [(attribute: Strength, minimum: 5)],
                    effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5)],
                )],
            )],
            links: [],
        )"#,
    )
    .expect("skill catalog writes");
    let error = validate_data_root(temp.path())
        .expect_err("a skill inspection naming a missing perk must fail validation");
    let inspect = crate::dungeon::HATCH_INSPECT;
    assert!(
        error.contains(inspect.label) && error.contains(inspect.requires.id.as_str()),
        "the error must name the inspection and skill: {error}"
    );
}

#[test]
fn recipe_skill_requirements_fail_content_validation() {
    // Read the shipped perk and its cap from the catalog so retuning the
    // graph cannot silently change what "impossible" means here.
    let known = test_skills()
        .skills
        .first()
        .expect("the shipped graph defines a perk");
    let known_id = known.id.to_string();
    let above_cap =
        u8::try_from(known.max_rank() + 1).expect("the shipped rank cap fits a rank byte");
    let recipe_with_requirement = |skill_id: &str, minimum_rank: u8| {
        // Appended to the shipped catalog so backgrounds keep their recipes.
        append_entry(
            include_str!("../../../../data/recipes/catalog.recipe.ron"),
            &format!(
                r#"
    (
        id: "gated_pouch",
        station: CraftingStation,
        ingredients: [(item: "scrap", quantity: 1)],
        output: (item: "methane_pouch", quantity: 1),
        requires_skill: Some((id: "{skill_id}", minimum_rank: {minimum_rank})),
    ),
"#
            ),
        )
    };
    let cases: [(String, u8); 3] = [
        ("missing_perk".to_owned(), 1),
        (known_id.clone(), 0),
        (known_id.clone(), above_cap),
    ];
    for (skill_id, minimum_rank) in cases {
        let temp = TempDataRoot::copy_shipped("recipe-skill-requirement");
        // Authored as RON text because the CLI path reads files, not parsed data.
        std::fs::write(
            temp.path().join("recipes/catalog.recipe.ron"),
            recipe_with_requirement(&skill_id, minimum_rank),
        )
        .expect("recipe catalog writes");
        let error = validate_data_root(temp.path())
            .expect_err("an invalid skill requirement must fail validation");
        assert!(
            error.starts_with("recipes/catalog.recipe.ron: "),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("gated_pouch") && error.contains(&skill_id),
            "the error must name the recipe and skill: {error}"
        );
    }

    let temp = TempDataRoot::copy_shipped("recipe-skill-requirement-valid");
    std::fs::write(
        temp.path().join("recipes/catalog.recipe.ron"),
        recipe_with_requirement(&known_id, 1),
    )
    .expect("recipe catalog writes");
    validate_data_root(temp.path()).expect("a requirement the perk can meet validates");
}

#[test]
fn inn_requirements_name_existing_consequential_roach_placements() {
    use crate::quest::{
        INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE,
        test_journal,
    };

    let placements = test_placements();
    let enemies = test_enemies();
    let journal = test_journal();
    let storeroom_requirement = journal
        .defeat_requirement(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
        .expect("inn storeroom defeat requirement");
    let cellar_requirement = journal
        .defeat_requirement(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE)
        .expect("inn cellar defeat requirement");

    assert_eq!(storeroom_requirement.placements.len(), 1);
    let storeroom = &storeroom_requirement.placements[0];
    let entry = placements
        .encounters()
        .find(|entry| entry.id == *storeroom)
        .expect("storeroom roach exists");
    assert_eq!(entry.area, crate::world::AreaId::NivalisBasin);
    assert!(entry.consequential);
    assert_eq!(
        enemies
            .get(entry.enemy)
            .expect("storeroom enemy")
            .archetype(),
        EnemyArchetype::Roach
    );

    assert!(!cellar_requirement.placements.is_empty());
    let mut cellar_archetypes = Vec::new();
    for id in &cellar_requirement.placements {
        let entry = placements
            .encounters()
            .find(|entry| entry.id == *id)
            .expect("cellar encounter exists");
        assert_eq!(entry.area, crate::world::AreaId::InnCellar);
        assert!(entry.consequential);
        let archetype = enemies.get(entry.enemy).expect("cellar enemy").archetype();
        assert!(matches!(
            archetype,
            EnemyArchetype::Roach | EnemyArchetype::ChargerRoach | EnemyArchetype::SpitterRoach
        ));
        cellar_archetypes.push(archetype);
    }
    for required in [
        EnemyArchetype::Roach,
        EnemyArchetype::ChargerRoach,
        EnemyArchetype::SpitterRoach,
    ] {
        assert!(
            cellar_archetypes.contains(&required),
            "inn cellar requirement must include {required:?}"
        );
    }

    // Identical roaches elsewhere are never named by the requirements,
    // so defeating them cannot satisfy the hunt.
    for disposable in ["relay_roach", "cave_split_roach", "cave_gallery_roach"] {
        let id = ContentId::new(disposable);
        let entry = placements
            .encounters()
            .find(|entry| entry.id == id)
            .expect("disposable roach exists");
        assert!(!entry.consequential);
        assert!(!storeroom_requirement.placements.contains(&id));
        assert!(!cellar_requirement.placements.contains(&id));
    }
}

const DRY_HUSHCAP: &str = r#"
    (
        id: "dry_hushcap",
        level: 2,
        name: "Dry hushcap",
        health: 42,
        xp: 45,
        behavior: Hushcap(
            spit: (
                sight_m: 8.0,
                windup_seconds: 0.85,
                recovery_seconds: 1.25,
                speed_mps: 9.0,
                travel_m: 10.0,
                radius_m: 0.14,
                damage: 24,
                muzzle: (0.0, 1.01, 0.56),
            ),
        ),
    ),
"#;

#[test]
fn boot_validation_rejects_hushcap_placements_without_mycelium() {
    let items = variant_items();
    let file = append_entry(
        include_str!("../../../../data/enemies/catalog.enemy.ron"),
        DRY_HUSHCAP,
    );
    let enemies: Enemies = ron::from_str(&file).expect("variant enemies parse");
    enemies
        .validate(&items)
        .expect("dry hushcap definition validates");
    let mut placements: Placements =
        ron::from_str(PLACED_CONTENT).expect("fixture placements parse");
    placements.encounters_mut()[0].enemy = ContentId::new("dry_hushcap");
    let error = placements
        .validate(&items, &enemies, &test_npcs())
        .expect_err("a hushcap placement without mycelium loot must fail");
    assert!(error.contains("basin_roach_site"), "{error}");
    assert!(error.contains("Mycelium"), "{error}");
}

#[test]
fn boot_validation_rejects_invalid_sawjaw_chambers_and_placements() {
    let cases: [(&str, fn(&mut Placements), &[&str]); 11] = [
        (
            "sawjaw missing chamber",
            |placements| {
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("bat_cave_west_sawjaw"))
                    .expect("west sawjaw")
                    .chamber = None;
            },
            &["bat_cave_west_sawjaw", "missing a chamber"],
        ),
        (
            "sawjaw unknown chamber",
            |placements| {
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("bat_cave_west_sawjaw"))
                    .expect("west sawjaw")
                    .chamber = Some(ContentId::new("missing_chamber"));
            },
            &["bat_cave_west_sawjaw", "missing_chamber"],
        ),
        (
            "sawjaw position outside chamber",
            |placements| {
                let min_x = placements.sawjaw_chambers()[0].chamber.min[0];
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("bat_cave_west_sawjaw"))
                    .expect("west sawjaw")
                    .position[0] = min_x - 5.0;
            },
            &["bat_cave_west_sawjaw", "outside chamber", "bat_cave"],
        ),
        (
            "non-sawjaw sets chamber",
            |placements| {
                placements
                    .encounters_mut()
                    .iter_mut()
                    .find(|entry| entry.id == ContentId::new("near_trail_worm"))
                    .expect("near trail worm")
                    .chamber = Some(ContentId::new("bat_cave"));
            },
            &["near_trail_worm", "only valid for Sawjaw"],
        ),
        (
            "duplicate chamber id",
            |placements| {
                let duplicate = placements.sawjaw_chambers()[0];
                placements.sawjaw_chambers_mut().push(duplicate);
            },
            &["bat_cave", "Duplicate Sawjaw chamber"],
        ),
        (
            "inverted chamber footprint",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.chamber.min[0] = entry.chamber.max[0];
            },
            &["bat_cave", "chamber.min < chamber.max"],
        ),
        (
            "inverted flight footprint",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.flight_xz.min[1] = entry.flight_xz.max[1];
            },
            &["bat_cave", "flight_xz.min < flight_xz.max"],
        ),
        (
            "flight_xz outside chamber",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.flight_xz.max[0] = entry.chamber.max[0] + 1.0;
            },
            &["bat_cave", "within chamber"],
        ),
        (
            "floor_y not below min_y",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.floor_y = entry.min_y;
            },
            &["bat_cave", "floor_y < min_y < max_y"],
        ),
        (
            "min_y not below max_y",
            |placements| {
                let entry = &mut placements.sawjaw_chambers_mut()[0];
                entry.min_y = entry.max_y;
            },
            &["bat_cave", "floor_y < min_y < max_y"],
        ),
        (
            "non-finite bound",
            |placements| {
                placements.sawjaw_chambers_mut()[0].max_y = f32::NAN;
            },
            &["bat_cave", "non-finite"],
        ),
    ];

    for (name, mutate, expected) in cases {
        let mut placements = test_placements().clone();
        mutate(&mut placements);
        let error = validate_catalogs(ValidationCatalogs {
            areas: &test_areas(),
            items: test_items(),
            shops: test_shops(),
            enemies: test_enemies(),
            placements: &placements,
            npcs: &test_npcs(),
            powers: test_powers(),
            recipes: test_recipes(),
            locations: test_locations(),
            backgrounds: &test_backgrounds(),
            skills: test_skills(),
            statuses: test_statuses(),
        })
        .expect_err(&format!("{name}: validation must fail"))
        .to_string();
        assert!(
            error.contains(Placements::PATH),
            "{name}: expected {} in {error}",
            Placements::PATH
        );
        for needle in expected {
            assert!(
                error.contains(needle),
                "{name}: expected {needle:?} in {error}"
            );
        }
    }
}

/// Add one entry to the front of the dialogue catalog's speaker list.
fn with_profile(dialogue: &str, profile: &str) -> String {
    let (head, tail) = dialogue
        .split_once("profiles: [")
        .expect("the dialogue catalog lists speaker profiles");
    format!("{head}profiles: [{profile}{tail}")
}

fn edit_catalog(temp: &TempDataRoot, relative: &str, edit: impl FnOnce(&str) -> String) {
    let path = temp.path().join(relative);
    let file = std::fs::read_to_string(&path).expect("temp catalog reads");
    std::fs::write(path, edit(&file)).expect("temp catalog writes");
}

const QUARTERMASTER_PROFILE: &str = r#"(id: "quartermaster", name: "Quartermaster",
    topics: [(id: "stores", label: "Ask about the stores", reply: Text("All counted."))]),"#;

fn errand(depends_on: &str, starts_when: &str) -> String {
    format!(
        r#"(id: "count_stores", title: "Count the Stores", summary: "Count.", completion: "Counted.",
        completion_xp: 10, depends_on: ["{depends_on}"], starts_when: [{starts_when}], first_objective: "count",
        objectives: [(id: "count", title: "Count", directions: "Count the stores.",
            transitions: [(when: HasFact("accepted_find_your_footing"), to: Complete)])]),"#
    )
}

fn root_with_quartermaster(name: &str, quest: &str) -> TempDataRoot {
    let temp = TempDataRoot::copy_shipped(name);
    edit_catalog(&temp, catalog_relative_path::<Npcs>(), |file| {
        append_entry(file, r#"(id: "quartermaster", name: "Quartermaster"),"#)
    });
    edit_catalog(&temp, "dialogue/campaign.dialogue.ron", |file| {
        with_profile(file, QUARTERMASTER_PROFILE)
    });
    edit_catalog(&temp, "quests/campaign.quest.ron", |file| {
        append_entry(file, quest)
    });
    temp
}

#[test]
fn new_npc_and_quest_keys_need_no_rust_registration() {
    let temp = root_with_quartermaster("new-identity", &errand("quartermaster", "SessionStart"));
    let catalogs = load_catalogs(temp.path(), CatalogSelection::ALL).expect("authored keys load");
    assert!(catalogs.world_rules.is_some(), "ALL selects world rules");
    let npc = NpcId::parse("quartermaster").expect("a valid key");
    let quest = crate::quest::QuestId::parse("count_stores").expect("a valid key");
    assert!(catalogs.npcs.persists_in_checkpoint(npc));
    let mut journal = crate::quest::QuestJournal::new_with_auto_track(
        catalogs.quests.expect("quests were selected"),
        crate::world::WorldLayout::Campaign,
        true,
    );
    assert_eq!(
        journal.status(quest),
        Some(crate::quest::QuestStatus::Active)
    );
    journal.record_npc_death(npc, catalogs.npcs.name(npc));
    assert_eq!(
        journal.status(quest),
        Some(crate::quest::QuestStatus::Failed)
    );
}

#[test]
fn every_guard_must_hold_a_post() {
    let temp = TempDataRoot::copy_shipped("unposted-guard");
    edit_catalog(&temp, "npcs/catalog.npc.ron", |file| {
        file.replacen(
            '[',
            r#"[
    (id: "relief", name: "Relief", role: guard, attributes: (vitality: 15, strength: 98),
        equipment: [(slot: MainHand, item: "guard_polearm")]),"#,
            1,
        )
    });
    let error = validate_data_root(temp.path()).expect_err("the guard never spawns");
    for part in ["relief", "no guard post"] {
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn broken_identity_references_name_the_record_and_field() {
    let cases = [
        // (dependency, start condition, expected parts of the error)
        (
            "ghost",
            "SessionStart",
            ["count_stores", "depends_on", "ghost"],
        ),
        // A quest key is not an NPC key, and the reverse.
        (
            "last_light",
            "SessionStart",
            ["count_stores", "depends_on", "last_light"],
        ),
        (
            "nemi",
            r#"QuestCompleted("quartermaster")"#,
            ["count_stores", "starts_when", "quartermaster"],
        ),
    ];
    for (depends_on, starts_when, expected) in cases {
        let temp = root_with_quartermaster("broken-identity", &errand(depends_on, starts_when));
        let error = validate_data_root(temp.path()).expect_err("the reference is broken");
        for part in expected {
            assert!(error.contains(part), "{error}");
        }
    }

    let temp = TempDataRoot::copy_shipped("unknown-speaker");
    edit_catalog(&temp, "dialogue/campaign.dialogue.ron", |file| {
        with_profile(file, QUARTERMASTER_PROFILE)
    });
    let error = validate_data_root(temp.path()).expect_err("no such NPC");
    for part in ["Quartermaster", "field id", "quartermaster"] {
        assert!(error.contains(part), "{error}");
    }
}

fn assert_catalog_edits_rejected(cases: &[(&str, Vec<(&str, &str, &str)>, &[&str])]) {
    fn replace_once(file: &str, target: &str, replacement: &str) -> String {
        let (head, tail) = file
            .split_once(target)
            .unwrap_or_else(|| panic!("fixture must contain {target:?}"));
        format!("{head}{replacement}{tail}")
    }
    for (name, edits, expected) in cases {
        let temp = TempDataRoot::copy_shipped(name);
        for (path, payload, kind) in edits {
            edit_catalog(&temp, path, |file| match *kind {
                "append_npc" | "append_list" => append_entry(file, payload),
                "add_profile" => with_profile(file, payload),
                "replace_tovan_unlock" => replace_once(file, r#"UnlockShop("tovan")"#, payload),
                "replace_field" => {
                    let (target, replacement) = payload
                        .split_once('|')
                        .expect("replace_field payload uses target|replacement");
                    replace_once(file, target, replacement)
                }
                "add_encounter" => replace_once(
                    file,
                    "encounters: [",
                    &format!("encounters: [\n        {payload}"),
                ),
                "add_npc_placement" => replace_once(
                    file,
                    "npc_placements: [",
                    &format!("npc_placements: [\n        {payload},"),
                ),
                other => unreachable!("unknown edit kind {other}"),
            });
        }
        let error =
            validate_data_root(temp.path()).expect_err(&format!("{name} must fail validation"));
        for part in *expected {
            assert!(
                error.contains(part),
                "{name}: expected {part:?} in {error:?}"
            );
        }
    }
}

#[test]
fn broken_merchant_and_placement_references_are_rejected() {
    let cases = [
        (
            "broken-npc-loadout",
            vec![(
                "npcs/catalog.npc.ron",
                r#"(id: "quartermaster", name: "Quartermaster", equipment: [(slot: Body, item: "no_such_armor")]),"#,
                "append_npc",
            )],
            &["quartermaster", "no_such_armor"][..],
        ),
        (
            "unknown-npc-shop",
            vec![
                (
                    "npcs/catalog.npc.ron",
                    r#"(id: "quartermaster", name: "Quartermaster", shop: Some("missing_shop")),"#,
                    "append_npc",
                ),
                (
                    "dialogue/campaign.dialogue.ron",
                    QUARTERMASTER_PROFILE,
                    "add_profile",
                ),
            ],
            &["quartermaster", "field shop", "missing_shop"],
        ),
        (
            "shop-on-guard",
            vec![
                (
                    "shops/catalog.shop.ron",
                    r#"(id: "guard_shop", purse: 50, stock: []),"#,
                    "append_list",
                ),
                (
                    "npcs/catalog.npc.ron",
                    r#"id: "sella",|id: "sella", shop: Some("guard_shop"),"#,
                    "replace_field",
                ),
            ],
            &["sella", "field shop", "guards"],
        ),
        (
            "shop-on-nemi",
            vec![
                (
                    "shops/catalog.shop.ron",
                    r#"(id: "nemi_shop", purse: 50, stock: []),"#,
                    "append_list",
                ),
                (
                    "npcs/catalog.npc.ron",
                    r#"id: "nemi",|id: "nemi", shop: Some("nemi_shop"),"#,
                    "replace_field",
                ),
            ],
            &["nemi", "field shop", "Nemi"],
        ),
        (
            "duplicate-shop-owner",
            vec![
                (
                    "npcs/catalog.npc.ron",
                    r#"(id: "quartermaster", name: "Quartermaster", shop: Some("tovan")),"#,
                    "append_npc",
                ),
                (
                    "dialogue/campaign.dialogue.ron",
                    QUARTERMASTER_PROFILE,
                    "add_profile",
                ),
            ],
            &["quartermaster", "tovan", "already owned"],
        ),
        (
            "unknown-unlock-shop",
            vec![(
                "dialogue/caravan.dialogue.ron",
                r#"UnlockShop("missing_shop")"#,
                "replace_tovan_unlock",
            )],
            &["UnlockShop", "unknown shop missing_shop"],
        ),
        (
            "unknown-encounter-enemy",
            vec![(
                "world/catalog.placement.ron",
                r#"(id: "extra_bad", enemy: "no_such_enemy", area: "nivalis_basin", position: (12.0, 0.0, 12.0)),"#,
                "add_encounter",
            )],
            &["extra_bad", "no_such_enemy"],
        ),
        (
            "npc-placement-unknown-npc",
            vec![(
                "world/catalog.placement.ron",
                r#"(id: "qm_post", npc: "ghost", area: "nivalis_basin", position: (2.0, 0.0, 2.0), facing_xz: (0.0, 1.0))"#,
                "add_npc_placement",
            )],
            &["qm_post", "unknown NPC ghost"],
        ),
        (
            "npc-placement-guard-role",
            vec![(
                "world/catalog.placement.ron",
                r#"(id: "sella_dup", npc: "sella", area: "nivalis_basin", position: (2.0, 0.0, 2.0), facing_xz: (0.0, 1.0))"#,
                "add_npc_placement",
            )],
            &["sella_dup", "civilian", "sella"],
        ),
        (
            "npc-placement-wrong-area",
            vec![
                (
                    "npcs/catalog.npc.ron",
                    r#"(id: "quartermaster", name: "Quartermaster", area: "old_relay"),"#,
                    "append_npc",
                ),
                (
                    "dialogue/campaign.dialogue.ron",
                    QUARTERMASTER_PROFILE,
                    "add_profile",
                ),
                (
                    "world/catalog.placement.ron",
                    r#"(id: "qm_post", npc: "quartermaster", area: "nivalis_basin", position: (2.0, 0.0, 2.0), facing_xz: (0.0, 1.0))"#,
                    "add_npc_placement",
                ),
            ],
            &["qm_post", "field area", "old_relay"],
        ),
        (
            "npc-placement-dedicated-mechanic",
            vec![(
                "world/catalog.placement.ron",
                r#"(id: "nemi_dup", npc: "nemi", area: "nivalis_basin", position: (2.0, 0.0, 2.0), facing_xz: (0.0, 1.0))"#,
                "add_npc_placement",
            )],
            &["nemi_dup", "dedicated mechanic", "nemi"],
        ),
    ];
    assert_catalog_edits_rejected(&cases);
}
