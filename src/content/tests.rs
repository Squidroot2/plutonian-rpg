use super::*;

const RELAY_PIKE: &str = r#"
    (
        id: "relay_pike",
        name: "Relay pike",
        description: "A long pike of relay alloy.",
        weight_hg: 51,
        pickup_model: "models/trident.glb",
        pickup_size_m: (0.58, 0.23, 2.3),
        kind: Weapon(profile: Spear, worn_model: "models/trident_worn.glb",
            melee: Some((minimum_strength: 1, stats: (damage: 27, reach_m: 3.5, contact_radius_m: 0.12))), ranged: None),
    ),
"#;
const BASIN_ROACH: &str = r#"
    (
        id: "basin_roach",
        level: 1,
        name: "Basin roach",
        health: 51,
        xp: 82,
        loot: [(item: "relay_pike", min: 2, max: 2, chance: 1.0)],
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
    pickups: [(id: "relay_pike_cache", area: Surface, position: (5.5, 2.0, 3.0),
        stack: (item: "relay_pike", quantity: 1))],
    encounters: [
        (id: "basin_roach_site", enemy: "basin_roach", area: Surface,
            position: (7.0, 2.0, 110.0)),
        (id: "basin_roach_queen", enemy: "basin_roach", area: Surface,
            position: (9.0, 2.0, 110.0), consequential: true),
    ],
    guard_posts: [
        (id: "guard_west", npc: "sella", position: (-4.0, 0.0, -8.0),
            facing_xz: (1.0, 0.0), interaction_height_m: 0.4),
        (id: "guard_east", npc: "orren", position: (-4.0, 0.0, -11.0),
            facing_xz: (1.0, 0.0), interaction_height_m: 0.4),
    ],
)
"#;

fn append_entry(file: &str, entry: &str) -> String {
    let list = file
        .trim_end()
        .strip_suffix(']')
        .expect("fixture list ends at its closing bracket");
    format!("{list}{entry}]")
}

pub(crate) fn variant_items() -> Items {
    let file = append_entry(
        include_str!("../../data/items/catalog.item.ron"),
        RELAY_PIKE,
    );
    let items: Items = ron::from_str(&file).expect("variant items parse");
    items.validate().expect("variant items validate");
    items
}

pub(crate) fn variant_enemies(items: &Items) -> Enemies {
    let file = append_entry(
        include_str!("../../data/enemies/catalog.enemy.ron"),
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
fn malformed_catalogs_identify_the_invalid_entry_or_reference() {
    let items = variant_items();
    let enemies = variant_enemies(&items);

    let file = append_entry(
        include_str!("../../data/items/catalog.item.ron"),
        &RELAY_PIKE.replace("\"relay_pike\"", "\"trident\""),
    );
    let Err(error) = ron::from_str::<Items>(&file) else {
        panic!("duplicate item IDs must be rejected");
    };
    assert!(error.to_string().contains("Duplicate item ID trident"));

    let file = append_entry(
        include_str!("../../data/items/catalog.item.ron"),
        &RELAY_PIKE.replace("reach_m: 3.5", "reach_m: -3.5"),
    );
    let invalid: Items = ron::from_str(&file).expect("negative reach still parses");
    let error = invalid
        .validate()
        .expect_err("negative reach must be rejected");
    assert!(error.contains(Items::PATH) && error.contains("relay_pike"));

    let file = append_entry(
        include_str!("../../data/enemies/catalog.enemy.ron"),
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
}

#[test]
fn catalog_weights_require_whole_non_negative_hectograms() {
    for field in ["weight_hg: -1,", "weight_hg: 0.1,", ""] {
        let entry = RELAY_PIKE.replace("weight_hg: 51,", field);
        assert!(ron::from_str::<Items>(&format!("[{entry}]")).is_err());
    }
}

#[test]
fn carried_weight_saturates_for_large_authored_weights() {
    use crate::{attributes::MAX_RANK, equipment::Equipment, inventory::Inventory};

    let pike_hg = u64::MAX / 2 + 1;
    let entry = RELAY_PIKE
        .replace("weight_hg: 51", &format!("weight_hg: {pike_hg}"))
        .replace("profile: Spear", "profile: Shortsword");
    let file = append_entry(include_str!("../../data/items/catalog.item.ron"), &entry);
    let items: Items = ron::from_str(&file).expect("large item weights parse");
    items.validate().expect("large item weights validate");
    let pike = ItemKind::parse("relay_pike").expect("fixture item ID");
    let mut bag = Inventory::default();
    let mut equipment = Equipment::default();

    assert!(bag.add(pike, 2));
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
fn shipped_enemy_levels_are_authored_and_out_of_range_levels_fail_validation() {
    let items = variant_items();
    let enemies = variant_enemies(&items);
    for (id, level) in [
        ("ice_worm", 1),
        ("relay_roach", 1),
        ("hushcap", 2),
        ("outpost_guard", 3),
    ] {
        assert_eq!(
            enemies
                .get(ContentId::new(id))
                .expect("shipped enemy exists")
                .level()
                .get(),
            level
        );
    }

    for level in [0, crate::level::MAX_LEVEL + 1] {
        let file = include_str!("../../data/enemies/catalog.enemy.ron").replacen(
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
fn the_shipped_tuber_feeds_stamina_alone() {
    let items = test_items();
    let effects = items[ItemKind::Tuber]
        .food_effects()
        .expect("the tuber is food");
    assert!(effects.stamina.is_some(), "a starchy tuber feeds stamina");
    assert!(
        effects.health.is_none() && effects.uumma.is_none(),
        "each food source feeds one pool"
    );
}

#[test]
fn initial_tradables_have_positive_base_values_and_non_positive_is_rejected() {
    let items = test_items();
    assert_eq!(items[ItemKind::BeaconCore].base_value(), None);

    let zero_value = include_str!("../../data/items/catalog.item.ron").replacen(
        "base_value: Some(10)",
        "base_value: Some(0)",
        1,
    );
    let invalid: Items = ron::from_str(&zero_value).expect("zero base_value parses");
    let error = invalid
        .validate()
        .expect_err("non-positive base_value must fail validation");
    assert!(error.contains(Items::PATH) && error.contains("scrap"));

    let priced_core = include_str!("../../data/items/catalog.item.ron").replacen(
        "id: \"beacon_core\",\n        name: \"Beacon power core\",",
        "id: \"beacon_core\",\n        name: \"Beacon power core\",\n        base_value: Some(50),",
        1,
    );
    let invalid: Items = ron::from_str(&priced_core).expect("priced beacon_core parses");
    let error = invalid
        .validate()
        .expect_err("beacon_core cannot have a base value");
    assert!(error.contains(Items::PATH) && error.contains("beacon_core"));
}

/// Temporary copy of the shipped catalog files for testing loader failures and subset isolation,
/// cleaned up automatically on drop.
struct TempDataRoot(std::path::PathBuf);

impl TempDataRoot {
    fn copy_shipped(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "plutonian-rpg-catalog-test-{name}-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("stale temp data root can be removed");
        }
        let source = std::path::Path::new("data");
        for relative in [
            "items/catalog.item.ron",
            "enemies/catalog.enemy.ron",
            "world/catalog.placement.ron",
            "npcs/catalog.npc.ron",
            "powers/catalog.power.ron",
            "recipes/catalog.recipe.ron",
            "locations/catalog.location.ron",
            "backgrounds/catalog.background.ron",
            "dialogue/catalog.dialogue.ron",
            "quests/catalog.quest.ron",
        ] {
            let dst = dir.join(relative);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).expect("temp catalog parent directory creates");
            }
            std::fs::copy(source.join(relative), dst).expect("shipped catalog copies");
        }
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDataRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn validator_reports_every_catalog_in_order_and_prefixes_errors() {
    let mut reported = Vec::new();
    let catalogs = load_catalogs_with_report(
        std::path::Path::new("data"),
        CatalogSelection::ALL,
        |path| reported.push(path.to_owned()),
    )
    .expect("shipped data root validates");
    assert!(catalogs.locations.is_some());
    assert!(catalogs.dialogue.is_some());
    assert!(catalogs.quests.is_some());
    assert_eq!(
        reported,
        vec![
            "items/catalog.item.ron",
            "enemies/catalog.enemy.ron",
            "world/catalog.placement.ron",
            "npcs/catalog.npc.ron",
            "powers/catalog.power.ron",
            "recipes/catalog.recipe.ron",
            "locations/catalog.location.ron",
            "backgrounds/catalog.background.ron",
            "dialogue/catalog.dialogue.ron",
            "quests/catalog.quest.ron",
        ]
    );
    validate_data_root(std::path::Path::new("data")).expect("validate_data_root succeeds");

    let temp = TempDataRoot::copy_shipped("error-prefix");
    std::fs::write(temp.path().join("world/catalog.placement.ron"), "(")
        .expect("corrupt placement catalog writes");
    let mut reported_before_failure = Vec::new();
    let error = load_catalogs_with_report(temp.path(), CatalogSelection::ALL, |path| {
        reported_before_failure.push(path.to_owned());
    })
    .err()
    .expect("corrupt placement catalog must fail");
    assert_eq!(
        reported_before_failure,
        vec!["items/catalog.item.ron", "enemies/catalog.enemy.ron"]
    );
    assert!(
        error.starts_with("world/catalog.placement.ron: "),
        "unexpected error: {error}"
    );
    let validator_error =
        validate_data_root(temp.path()).expect_err("validate_data_root must fail");
    assert!(
        validator_error.starts_with("world/catalog.placement.ron: "),
        "unexpected validator error: {validator_error}"
    );
}

#[test]
fn boot_and_tool_validation_identify_invalid_guard_posts() {
    let temp = TempDataRoot::copy_shipped("guard-posts");
    let placement_path = temp.path().join(catalog_relative_path::<Placements>());
    let shipped = include_str!("../../data/world/catalog.placement.ron");
    let east = shipped
        .lines()
        .find(|line| line.contains("\"guard_east\""))
        .expect("shipped east post");
    let items = test_items();
    let enemies = test_enemies();
    let npcs = test_npcs();
    for (catalog, entry, reason) in [
        (shipped.replace(east, ""), "guard_east", "Missing"),
        (
            shipped.replacen("\"guard_east\"", "\"guard_west\"", 1),
            "guard_west",
            "Duplicate encounter",
        ),
        (
            shipped.replacen("\"near_trail_worm\"", "\"guard_west\"", 1),
            "guard_west",
            "Duplicate encounter",
        ),
        (
            shipped.replacen("\"orren\"", "\"sella\"", 1),
            "guard_east",
            "repeats guard assignment sella",
        ),
        (
            shipped.replacen("\"orren\"", "\"missing_guard\"", 1),
            "guard_east",
            "missing_guard",
        ),
        (
            shipped.replacen("facing_xz: (1.0, 0.30)", "facing_xz: (inf, 0.0)", 1),
            "guard_west",
            "finite",
        ),
    ] {
        let placements: Placements = ron::from_str(&catalog).expect("invalid entries still parse");
        let boot_error = validate_catalogs(
            items,
            enemies,
            &placements,
            &npcs,
            test_powers(),
            test_recipes(),
            &test_backgrounds(),
        )
        .expect_err("boot rejects an invalid guard post");
        std::fs::write(&placement_path, catalog).expect("test placement catalog writes");
        let tool_error =
            validate_data_root(temp.path()).expect_err("tools reject an invalid guard post");
        for error in [boot_error, tool_error] {
            assert!(error.contains(entry) && error.contains(reason), "{error}");
        }
    }

    std::fs::write(&placement_path, shipped).expect("restore shipped test placements");
    let npcs = include_str!("../../data/npcs/catalog.npc.ron").replacen(
        "(slot: MainHand, item: \"guard_polearm\"),",
        "",
        1,
    );
    let parsed: Npcs = ron::from_str(&npcs).expect("an unarmed guard still parses");
    let boot_error = validate_catalogs(
        items,
        enemies,
        test_placements(),
        &parsed,
        test_powers(),
        test_recipes(),
        &test_backgrounds(),
    )
    .expect_err("boot rejects an unarmed guard");
    std::fs::write(temp.path().join(catalog_relative_path::<Npcs>()), npcs)
        .expect("test NPC catalog writes");
    let tool_error = validate_data_root(temp.path()).expect_err("tools reject an unarmed guard");
    for error in [boot_error, tool_error] {
        assert!(
            error.contains("guard_west") && error.contains("sella") && error.contains("main-hand"),
            "{error}"
        );
    }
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
fn save_and_sim_catalog_subsets_ignore_unrelated_catalogs() {
    let save_temp = TempDataRoot::copy_shipped("save-subset");
    std::fs::remove_file(save_temp.path().join("dialogue/catalog.dialogue.ron"))
        .expect("dialogue catalog removes");
    std::fs::write(save_temp.path().join("quests/catalog.quest.ron"), "(")
        .expect("corrupt quest catalog writes");
    read_save_catalogs(save_temp.path())
        .expect("save catalog loading ignores missing dialogue and invalid quests");
    let full_error =
        validate_data_root(save_temp.path()).expect_err("full validation still checks dialogue");
    assert!(full_error.starts_with("dialogue/catalog.dialogue.ron: "));

    let sim_temp = TempDataRoot::copy_shipped("sim-subset");
    std::fs::remove_file(sim_temp.path().join("locations/catalog.location.ron"))
        .expect("locations catalog removes");
    std::fs::remove_file(sim_temp.path().join("dialogue/catalog.dialogue.ron"))
        .expect("dialogue catalog removes");
    let sim_catalogs = load_catalogs(sim_temp.path(), CatalogSelection::SIM)
        .expect("sim catalog loading ignores missing locations and dialogue");
    assert!(sim_catalogs.locations.is_none());
    assert!(sim_catalogs.dialogue.is_none());
    assert!(sim_catalogs.quests.is_some());
}
