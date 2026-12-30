use super::composition::ModularCatalog;
pub(crate) use super::test_support::variant_items;
use super::test_support::{RELAY_PIKE, TempDataRoot, append_entry, validate_data_root};
use super::*;
use crate::dialogue::DialogueCatalog;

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
        &plutonian_content::test_support::read_shipped_text::<Enemies>(),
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
fn carried_weight_saturates_for_large_authored_weights() {
    use crate::{attributes::MAX_RANK, equipment::Equipment, inventory::Inventory};

    let pike_hg = u64::MAX / 2 + 1;
    let entry = RELAY_PIKE
        .replace("weight_hg: 51", &format!("weight_hg: {pike_hg}"))
        .replace("profile: Spear", "profile: Shortsword");
    let file = append_entry(
        &plutonian_content::test_support::read_shipped_text::<Items>(),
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

    // SAVE runs the skill stage, including the code-authored inspections.
    std::fs::write(
        save_temp.path().join(catalog_relative_path::<Skills>()),
        r#"(
            centre: (x: 0.0, y: 0.0),
            centre_links: ["footwork"],
            modifier_groups: [(id: "movement_speed", target: MovementSpeed, policy: Additive)],
            skills: [(id: "footwork", name: "Footwork", description: "Entry perk.",
                position: (x: 0.0, y: 3.0),
                ranks: [(description: "Rank one.",
                    requirements: [(attribute: Strength, minimum: 5)],
                    effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5)])])],
            links: [],
        )"#,
    )
    .expect("skill catalog without the inspected perk writes");
    let skill_error = load_catalogs(save_temp.path(), CatalogSelection::SAVE)
        .err()
        .expect("save loading rejects a missing inspected perk")
        .to_string();
    let inspect = crate::dungeon::HATCH_INSPECT;
    assert!(
        skill_error.starts_with("skills/catalog.skill.ron: ")
            && skill_error.contains(inspect.label)
            && skill_error.contains(inspect.requires.id.as_str()),
        "{skill_error}"
    );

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
        &plutonian_content::test_support::read_shipped_text::<Enemies>(),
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

const ERRAND: &str = r#"(id: "count_stores", title: "Count the Stores", summary: "Count.",
    completion: "Counted.", completion_xp: 10, depends_on: ["quartermaster"],
    starts_when: [SessionStart], first_objective: "count",
    objectives: [(id: "count", title: "Count", directions: "Count the stores.",
        transitions: [(when: HasFact("accepted_find_your_footing"), to: Complete)])]),"#;

#[test]
fn new_npc_and_quest_keys_need_no_rust_registration() {
    let temp = TempDataRoot::copy_shipped("new-identity");
    edit_catalog(&temp, catalog_relative_path::<Npcs>(), |file| {
        append_entry(file, r#"(id: "quartermaster", name: "Quartermaster"),"#)
    });
    edit_catalog(&temp, "dialogue/campaign.dialogue.ron", |file| {
        with_profile(file, QUARTERMASTER_PROFILE)
    });
    edit_catalog(&temp, "quests/campaign.quest.ron", |file| {
        append_entry(file, ERRAND)
    });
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
