use super::items::ConsumableEffect;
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
            facing_xz: (1.0, 0.0), interaction_height_m: 0.4, consequential: true),
        (id: "guard_east", npc: "orren", position: (-4.0, 0.0, -11.0),
            facing_xz: (1.0, 0.0), interaction_height_m: 0.4, consequential: true),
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
    ] {
        let file = append_entry(include_str!("../../data/items/catalog.item.ron"), entry);
        let invalid: Items = ron::from_str(&file).expect("invalid consumable parses");
        let error = invalid
            .validate()
            .expect_err("invalid consumable must fail validation");
        assert!(
            error.contains(Items::PATH) && error.contains(id),
            "unexpected error: {error}"
        );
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
    assert_eq!(items[ItemKind::BeaconCore].base_value(), None);
    assert_eq!(items[ItemKind::CellarKey].base_value(), None);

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
        "id: \"beacon_core\",",
        "id: \"beacon_core\", base_value: Some(50),",
        1,
    );
    let invalid: Items = ron::from_str(&priced_core).expect("priced beacon_core parses");
    let error = invalid
        .validate()
        .expect_err("beacon_core cannot have a base value");
    assert!(error.contains(Items::PATH) && error.contains("beacon_core"));

    let priced_key = include_str!("../../data/items/catalog.item.ron").replacen(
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
        None => panic!("healing_potion must be a consumable"),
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
            "skills/catalog.skill.ron",
            "statuses/catalog.status.ron",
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
    assert!(catalogs.statuses.is_some());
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
            "skills/catalog.skill.ron",
            "statuses/catalog.status.ron",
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
    let guard_post = |id: &str, npc: &str, facing_xz: (f32, f32), consequential: bool| {
        format!(
            "(id: {id:?}, npc: {npc:?}, position: (0.0, 0.0, 0.0),
                facing_xz: {facing_xz:?}, interaction_height_m: 0.4,
                consequential: {consequential})"
        )
    };
    let catalog = |encounter_id: &str, posts: &[&str]| {
        let posts = posts.join(", ");
        format!(
            r#"(
                starter_stock: [(chest: Lamp, stacks: []), (chest: Supply, stacks: []),
                    (chest: Gear, stacks: [])],
                pickups: [],
                encounters: [(id: {encounter_id:?}, enemy: "relay_roach",
                    area: Surface, position: (0.0, 0.0, 0.0))],
                guard_posts: [{posts}],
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
        let boot_error = validate_catalogs(
            items,
            enemies,
            &placements,
            npcs,
            test_powers(),
            test_recipes(),
            &backgrounds,
            test_skills(),
            test_statuses(),
        )
        .expect_err("boot rejects an invalid guard post");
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

    // The loader validates the first post's loadout before checking unrelated NPC definitions.
    let unarmed = "[(id: sella, equipment: [])]";
    let parsed: Npcs = ron::from_str(unarmed).expect("an unarmed guard still parses");
    std::fs::write(temp.path().join(catalog_relative_path::<Npcs>()), unarmed)
        .expect("test NPC catalog writes");
    assert_rejected(
        &valid,
        &parsed,
        "guard_west (sella)",
        "main-hand melee weapon",
    )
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
    std::fs::remove_file(sim_temp.path().join("skills/catalog.skill.ron"))
        .expect("skill catalog removes");
    std::fs::remove_file(sim_temp.path().join("statuses/catalog.status.ron"))
        .expect("status catalog removes");
    let sim_catalogs = load_catalogs(sim_temp.path(), CatalogSelection::SIM)
        .expect("sim catalog loading ignores missing locations, dialogue, skills, and statuses");
    assert!(sim_catalogs.locations.is_none());
    assert!(sim_catalogs.dialogue.is_none());
    assert!(sim_catalogs.skills.is_none());
    assert!(sim_catalogs.statuses.is_none());
    assert!(sim_catalogs.quests.is_some());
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
    let boot_error = validate_catalogs(
        test_items(),
        test_enemies(),
        test_placements(),
        &test_npcs(),
        test_powers(),
        test_recipes(),
        &test_backgrounds(),
        &invalid,
        test_statuses(),
    )
    .expect_err("boot rejects a skill graph with an unreachable perk");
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
    let save_error = read_save_catalogs(temp.path())
        .err()
        .expect("save catalog loading rejects the graph");
    assert!(save_error.to_string().contains("stranded"), "{save_error}");
}

#[test]
fn triggered_status_perks_validate_against_the_status_catalog() {
    let statuses = test_statuses();
    test_skills()
        .validate_status_triggers(statuses)
        .expect("shipped perk triggers reference shipped confirmed-hit statuses");

    let mut unknown = test_skills().clone();
    for effect in &mut test_skill_mut(&mut unknown, "battlemage").ranks[0].effects {
        if let SkillEffect::TriggeredStatus { status, .. } = effect {
            *status = ContentId::new("no_such_status");
        }
    }
    let error = unknown
        .validate_status_triggers(statuses)
        .expect_err("unknown triggered status must fail validation");
    assert!(error.contains("unknown status"), "{error}");

    let mut wrong_trigger = statuses.clone();
    for definition in &mut wrong_trigger.statuses {
        if definition.id == ContentId::new("next_cast_discount") {
            definition.trigger = StatusTriggerEvent::ConfirmedCast;
        }
    }
    let error = test_skills()
        .validate_status_triggers(&wrong_trigger)
        .expect_err("cast-triggered statuses are not perk triggers yet");
    assert!(error.contains("only support confirmed hits"), "{error}");

    let mut impossible = test_skills().clone();
    for effect in &mut test_skill_mut(&mut impossible, "battlemage").ranks[0].effects {
        if let SkillEffect::TriggeredStatus { conditions, .. } = effect {
            *conditions = vec![SkillCondition::Stationary];
        }
    }
    let error = impossible
        .validate()
        .expect_err("stationary is not a confirmed-hit fact");
    assert!(error.contains("not a confirmed-hit weapon fact"), "{error}");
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
        format!(
            r#"(profiles: [(id: "traveller", name: "Traveller", topics: [(
                id: "route",
                label: "Ask about the route",
                requires_skill: Some((id: "{skill_id}", minimum_rank: {minimum_rank})),
                reply: Text("Follow the blue lamps."),
            )])])"#
        )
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
            error.contains("traveller/route") && error.contains(&skill_id),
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
    std::fs::write(
        temp.path().join("dialogue/catalog.dialogue.ron"),
        r#"(profiles: [(id: "traveller", name: "Traveller", topics: [(
            id: "route",
            label: "Ask about the route",
            reply: Text("Follow the blue lamps."),
        )])])"#,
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
            include_str!("../../data/recipes/catalog.recipe.ron"),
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
fn inn_infestation_roster_derives_from_authored_placements_and_rejects_substitutes() {
    use std::collections::BTreeSet;

    let placements = test_placements();
    let enemies = test_enemies();
    let roster = placements
        .inn_infestation_roster()
        .expect("shipped placements expose the inn infestation roster");

    let storeroom = placements
        .encounters()
        .find(|entry| entry.id == roster.storeroom())
        .expect("storeroom roach exists");
    assert_eq!(storeroom.area, crate::world::Area::Surface);
    assert!(storeroom.consequential);
    assert_eq!(storeroom.group, Some(EncounterGroup::InnInfestation));
    assert_eq!(
        enemies
            .get(storeroom.enemy)
            .expect("storeroom enemy")
            .archetype(),
        EnemyArchetype::Roach
    );

    assert!(!roster.cellar().is_empty());
    let mut cellar_archetypes = Vec::new();
    for &id in roster.cellar() {
        let entry = placements
            .encounters()
            .find(|entry| entry.id == id)
            .expect("cellar encounter exists");
        assert_eq!(entry.area, crate::world::Area::InnCellar);
        assert!(entry.consequential);
        assert_eq!(entry.group, Some(EncounterGroup::InnInfestation));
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
            "inn cellar roster must include {required:?}"
        );
    }
    assert_eq!(roster.total(), 1 + roster.cellar().len());
    assert_eq!(roster.all().count(), roster.total());

    let mut defeated = BTreeSet::new();
    for disposable in ["relay_roach", "cave_split_roach", "cave_gallery_roach"] {
        let id = ContentId::new(disposable);
        let entry = placements
            .encounters()
            .find(|entry| entry.id == id)
            .expect("disposable roach exists");
        assert!(!entry.consequential);
        assert_eq!(entry.group, None);
        assert!(!roster.contains(id));
        defeated.insert(id);
    }
    assert_eq!(roster.cleared_count(&defeated), 0);
    assert!(!roster.cellar_cleared(&defeated));
    assert!(!roster.is_cleared(&defeated));

    defeated.extend(roster.all());
    assert_eq!(roster.cleared_count(&defeated), roster.total());
    assert!(roster.cellar_cleared(&defeated));
    assert!(roster.is_cleared(&defeated));
}

fn assert_inn_placement_rejected(catalog: &str, expected: &[&str]) {
    let placements: Placements = ron::from_str(catalog).expect("invalid test catalog still parses");
    let boot_error = validate_catalogs(
        test_items(),
        test_enemies(),
        &placements,
        &test_npcs(),
        test_powers(),
        test_recipes(),
        &test_backgrounds(),
        test_skills(),
        test_statuses(),
    )
    .expect_err("boot validation must reject invalid inn infestation placement");
    for needle in expected {
        assert!(
            boot_error.contains(needle),
            "expected {needle:?} in validation error: {boot_error}"
        );
    }
}

#[test]
fn boot_validation_rejects_invalid_inn_infestation_placements() {
    let raw = include_str!("../../data/world/catalog.placement.ron");

    let non_consequential: String = raw
        .lines()
        .map(|line| {
            if line.contains("\"inn_storeroom_roach\"") {
                line.replacen(", consequential: true", "", 1)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_ne!(non_consequential, raw);
    assert_inn_placement_rejected(
        &non_consequential,
        &["inn_storeroom_roach", "consequential: true"],
    );

    let ungrouped_cellar: String = raw
        .lines()
        .map(|line| {
            if line.contains("\"inn_cellar_lane_charger\"") {
                line.replacen(", group: Some(InnInfestation)", "", 1)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_ne!(ungrouped_cellar, raw);
    assert_inn_placement_rejected(
        &ungrouped_cellar,
        &["inn_cellar_lane_charger", "InnInfestation"],
    );

    let duplicate_surface = raw.replacen(
        "(id: \"inn_storeroom_roach\",",
        "(id: \"inn_storeroom_roach_extra\", enemy: \"relay_roach\", area: Surface, position: (-93.0, -1.14, 508.0), consequential: true, group: Some(InnInfestation)),\n        (id: \"inn_storeroom_roach\",",
        1,
    );
    assert_ne!(duplicate_surface, raw);
    assert_inn_placement_rejected(&duplicate_surface, &["Duplicate Surface inn infestation"]);

    let surface_charger = raw.replacen(
        "\"inn_storeroom_roach\", enemy: \"relay_roach\"",
        "\"inn_storeroom_roach\", enemy: \"charger_roach\"",
        1,
    );
    assert_ne!(surface_charger, raw);
    assert_inn_placement_rejected(&surface_charger, &["inn_storeroom_roach", "Roach"]);

    let cellar_boss = raw.replacen(
        "\"inn_cellar_lane_charger\", enemy: \"charger_roach\"",
        "\"inn_cellar_lane_charger\", enemy: \"broodmother\"",
        1,
    );
    assert_ne!(cellar_boss, raw);
    assert_inn_placement_rejected(
        &cellar_boss,
        &["inn_cellar_lane_charger", "roach archetype"],
    );

    let wrong_area = raw.replacen(
        "(id: \"relay_roach\", enemy: \"relay_roach\", area: OldRelay, position: (7.0, -8.8, -20.5), yaw_degrees: 0.0),",
        "(id: \"relay_roach\", enemy: \"relay_roach\", area: OldRelay, position: (7.0, -8.8, -20.5), yaw_degrees: 0.0, consequential: true, group: Some(InnInfestation)),",
        1,
    );
    assert_ne!(wrong_area, raw);
    assert_inn_placement_rejected(&wrong_area, &["relay_roach", "OldRelay"]);

    let surface_only: String = raw
        .lines()
        .filter(|line| !line.contains("area: InnCellar"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_inn_placement_rejected(&surface_only, &["Area::InnCellar"]);

    let cellar_only: String = raw
        .lines()
        .filter(|line| !line.contains("\"inn_storeroom_roach\""))
        .collect::<Vec<_>>()
        .join("\n");
    assert_inn_placement_rejected(&cellar_only, &["Surface storeroom roach"]);
}

#[test]
fn status_catalog_loads_at_boot_and_validates_in_boot_and_tool_paths() {
    let mut app = crate::headless_harness::game();
    crate::headless_harness::step_until(&mut app, 20_000, |world| {
        let state = *world
            .resource::<bevy::prelude::State<crate::GameState>>()
            .get();
        assert_ne!(
            state,
            crate::GameState::Failed,
            "boot failed: {:?}",
            world.resource::<crate::loading::LoadStatus>().error
        );
        state == crate::GameState::Title
    });
    let loaded = app.world().resource::<Statuses>();
    assert!(loaded.get(ContentId::new("next_cast_discount")).is_some());
    assert!(loaded.get(ContentId::new("timed_movement_slow")).is_some());

    let mut invalid = test_statuses().clone();
    invalid.statuses[0].group = ContentId::new("missing_group");
    let boot_error = validate_catalogs(
        test_items(),
        test_enemies(),
        test_placements(),
        &test_npcs(),
        test_powers(),
        test_recipes(),
        &test_backgrounds(),
        test_skills(),
        &invalid,
    )
    .expect_err("boot validation rejects a status referencing a missing group");
    assert!(boot_error.contains("missing_group"), "{boot_error}");

    let temp = TempDataRoot::copy_shipped("status-catalog");
    std::fs::write(
        temp.path().join("statuses/catalog.status.ron"),
        r#"(
            groups: [(
                id: "power_cost_discount",
                quantity: PowerCost,
                direction: Decrease,
                unit: Percent,
                combination: Strongest,
                reapplication: Refresh,
                max_instances: 1,
                max_magnitude: 50.0,
            )],
            statuses: [(
                id: "bad_lifetime",
                name: "Bad Lifetime",
                description: "Neither timed nor limited-use.",
                group: "power_cost_discount",
                trigger: ConfirmedHit,
                recipient: SourceActor,
                eligible_actors: [Player],
                required_capabilities: [Casting],
                strength: (direction: Decrease, amount: 25.0, unit: Percent),
            )],
        )"#,
    )
    .expect("invalid status catalog writes");
    let tool_error =
        validate_data_root(temp.path()).expect_err("validator rejects an impossible lifetime");
    assert!(
        tool_error.starts_with("statuses/catalog.status.ron: "),
        "{tool_error}"
    );
    assert!(tool_error.contains("bad_lifetime"), "{tool_error}");
}
