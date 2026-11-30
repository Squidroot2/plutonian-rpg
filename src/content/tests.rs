use super::*;

const RELAY_PIKE: &str = r#"
    (
        id: "relay_pike",
        name: "Relay pike",
        description: "A long pike of relay alloy.",
        weight_kg: 5,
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
    encounters: [(id: "basin_roach_site", enemy: "basin_roach", area: Surface,
        position: (7.0, 2.0, 110.0))],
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
        .validate(items, enemies)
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
        .validate(&items, &enemies)
        .expect_err("missing items are invalid");
    assert!(error.contains(Placements::PATH) && error.contains("missing_pike"));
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
fn initial_tradables_have_positive_base_values_and_non_positive_is_rejected() {
    let items = test_items();
    for id in [
        ItemKind::WormMeat,
        ItemKind::RoachMeat,
        ItemKind::Mycelium,
        ItemKind::MethanePouch,
        ItemKind::Scrap,
        ItemKind::MethaneIce,
    ] {
        assert!(
            items[id].base_value().is_some_and(|value| value > 0),
            "{id} must have a positive base value"
        );
    }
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
