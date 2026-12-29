use plutonian_game::content::{
    Enemies, Locations, Npcs, Placements, VALIDATED_CATALOG_PATHS, catalog_relative_path,
    test_support::TempDataRoot,
};
use std::{fs, path::Path, process::Command};

#[test]
fn reports_catalogs_in_order_only_after_complete_success() {
    let temp = TempDataRoot::copy_shipped("validate-report");
    let root = temp.path();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(root)
            .output()
            .expect("run validator")
    };
    let placements = catalog_relative_path::<Placements>();
    let output = run();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout.clone()).expect("UTF-8 report");
    assert!(
        reported.lines().eq(VALIDATED_CATALOG_PATHS
            .iter()
            .map(|path| format!("Validated {path}")))
    );

    // Stable output: an identical run reports byte-identical streams.
    let second = run();
    assert_eq!(second.stdout, output.stdout);
    assert_eq!(second.stderr, output.stderr);

    // Malformed input fails at the first error and reports no success lines.
    fs::write(root.join(placements), "(").expect("write malformed catalog");
    let output = run();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).starts_with(&format!("{placements}: ")));
}

#[test]
fn rejects_invalid_loot_entries_with_enemy_and_entry_details() {
    let temp = TempDataRoot::copy_shipped("validate-loot");
    let root = temp.path();
    let enemies_path = catalog_relative_path::<Enemies>();
    let enemies = root.join(enemies_path);
    let content = fs::read_to_string(&enemies).expect("read fixture enemies");
    let original = "(reward: Item(\"worm_meat\"), min: 1, max: 1, chance: 1.0)";
    for (entry, item) in [
        (
            "(reward: Item(\"missing_item\"), min: 1, max: 1, chance: 1.0)",
            "missing_item",
        ),
        (
            "(reward: Item(\"worm_meat\"), min: 1, max: 1, chance: 0.0)",
            "worm_meat",
        ),
        (
            "(reward: Item(\"worm_meat\"), min: 1, max: 1, chance: 1.1)",
            "worm_meat",
        ),
        (
            "(reward: Item(\"worm_meat\"), min: 0, max: 1, chance: 1.0)",
            "worm_meat",
        ),
        (
            "(reward: Item(\"worm_meat\"), min: 2, max: 1, chance: 1.0)",
            "worm_meat",
        ),
        ("(reward: Scrip, min: 0, max: 5, chance: 0.5)", "scrip"),
        ("(reward: Scrip, min: 6, max: 5, chance: 0.5)", "scrip"),
        ("(reward: Scrip, min: 1, max: 5, chance: 0.0)", "scrip"),
        ("(reward: Scrip, min: 1, max: 5, chance: 1.1)", "scrip"),
    ] {
        let broken = content.replacen(original, entry, 1);
        assert_ne!(content, broken, "fixture must contain worm loot");
        fs::write(&enemies, broken).expect("write broken enemy fixture");
        let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(root)
            .output()
            .expect("run validator");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{entry}");
        for expected in [enemies_path, "ice_worm", "loot entry 0", item] {
            assert!(stderr.contains(expected), "{entry}: {stderr}");
        }
    }
}

#[test]
fn reports_a_broken_module_of_a_custom_data_root_by_path() {
    let temp = TempDataRoot::copy_shipped("validate-modules");
    let root = temp.path();
    let module = root.join("quests/waystone_road.quest.ron");
    fs::remove_file(&module).expect("remove shipped module");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(root)
        .output()
        .expect("run validator");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    for expected in [
        &module.display().to_string(),
        "listed in quests/catalog.quest.ron",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
}

#[test]
fn warning_only_diagnostic_succeeds_and_precedes_a_later_error() {
    let temp = TempDataRoot::copy_shipped("validate-warning");
    let root = temp.path();
    let run = |root: &Path| {
        Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(root)
            .arg("--test-warning")
            .output()
            .expect("run validator")
    };
    let placements = catalog_relative_path::<Placements>();

    let first = run(root);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let stderr = String::from_utf8_lossy(&first.stderr);
    assert_eq!(
        stderr.lines().collect::<Vec<_>>(),
        ["warning: controlled test diagnostic"]
    );
    let stdout = String::from_utf8_lossy(&first.stdout);
    assert!(
        stdout.lines().eq(VALIDATED_CATALOG_PATHS
            .iter()
            .map(|path| format!("Validated {path}"))),
        "{stdout}"
    );

    // Stable output: an identical run reports byte-identical streams.
    let second = run(root);
    assert_eq!(second.stdout, first.stdout);
    assert_eq!(second.stderr, first.stderr);

    // A warning followed by an error still fails at the first error, the
    // warning remains visible before it, and no success lines are reported.
    fs::write(root.join(placements), "(").expect("write malformed catalog");
    let output = run(root);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut lines = stderr.lines();
    assert_eq!(lines.next(), Some("warning: controlled test diagnostic"));
    assert!(
        lines
            .next()
            .is_some_and(|line| line.starts_with(&format!("{placements}: "))),
        "{stderr}"
    );
}

#[test]
fn location_naming_an_unknown_area_reports_no_success() {
    let temp = TempDataRoot::copy_shipped("validate-location-area");
    let root = temp.path();
    let locations_path = catalog_relative_path::<Locations>();
    // A complete authored locations file: the required starting record
    // plus a location naming an area the area catalog does not define.
    fs::write(
        root.join(locations_path),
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
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        locations_path,
        "nowhere_port",
        "field area",
        "nonexistent_area",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
}

#[test]
fn late_modular_reference_failure_reports_no_success() {
    let temp = TempDataRoot::copy_shipped("validate-modular-reference");
    let root = temp.path();
    // A complete authored quest module, listed last in an authored
    // manifest, whose only fault is a dependency on an unknown NPC:
    // every catalog loads, and the failure lands in the cross-reference
    // checks that run after the modular catalogs compose.
    fs::write(
        root.join("quests/validation_probe.quest.ron"),
        r#"[
            (
                id: "waystone_overture",
                title: "Waystone Overture",
                summary: "Check the road.",
                completion: "Checked.",
                completion_xp: 10,
                depends_on: ["missing_npc"],
                starts_when: [SessionStart],
                first_objective: "check_road",
                objectives: [(
                    id: "check_road",
                    title: "Check the road",
                    directions: "Walk the road.",
                    transitions: [(when: HasFact("talked_to_nemi"), to: Complete)],
                )],
            )
        ]"#,
    )
    .expect("write probe quest module");
    fs::write(
        root.join("quests/catalog.quest.ron"),
        r#"Modules([
            "campaign.quest.ron",
            "caravan.quest.ron",
            "frontier.quest.ron",
            "waystone_road.quest.ron",
            "clara_abbey.quest.ron",
            "validation_probe.quest.ron",
        ])"#,
    )
    .expect("write quest manifest");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        "quests/validation_probe.quest.ron",
        "waystone_overture",
        "depends_on",
        "missing_npc",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
}

#[test]
fn unknown_npc_loadout_item_names_record_field_and_value() {
    let temp = TempDataRoot::copy_shipped("validate-npc-loadout");
    let root = temp.path();
    let npcs_path = catalog_relative_path::<Npcs>();
    let npcs = root.join(npcs_path);
    let content = fs::read_to_string(&npcs).expect("read fixture npcs");
    let broken = content.replacen(
        r#"(slot: MainHand, item: "guard_polearm")"#,
        r#"(slot: MainHand, item: "missing_loadout_item")"#,
        1,
    );
    assert_ne!(content, broken, "fixture must contain guard equipment");
    fs::write(&npcs, broken).expect("write broken npc fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        npcs_path,
        "sella",
        "field equipment[",
        "].item",
        "missing_loadout_item",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
}

#[test]
fn unknown_placement_enemy_names_record_field_and_value() {
    let temp = TempDataRoot::copy_shipped("validate-placement-enemy");
    let root = temp.path();
    let placements_path = catalog_relative_path::<Placements>();
    let placements = root.join(placements_path);
    let content = fs::read_to_string(&placements).expect("read fixture placements");
    let broken = content.replacen(
        r#"(id: "relay_roach", enemy: "relay_roach""#,
        r#"(id: "relay_roach", enemy: "missing_enemy""#,
        1,
    );
    assert_ne!(
        content, broken,
        "fixture must contain the relay roach encounter"
    );
    fs::write(&placements, broken).expect("write broken placement fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        placements_path,
        "relay_roach",
        "field enemy",
        "missing_enemy",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
}

#[test]
fn unknown_defeat_placement_names_quest_objective_field_and_value() {
    let temp = TempDataRoot::copy_shipped("validate-defeat-placement");
    let root = temp.path();
    let quests = root.join("quests/campaign.quest.ron");
    let content = fs::read_to_string(&quests).expect("read fixture quests");
    let broken = content.replacen(r#""cave_first_west_hushcap""#, r#""nowhere_hushcap""#, 1);
    assert_ne!(
        content, broken,
        "fixture must contain the cavern defeat requirement"
    );
    fs::write(&quests, broken).expect("write broken quest fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        "quests/campaign.quest.ron",
        "contain_the_hushcaps",
        "defeat_hushcaps",
        "transitions.when",
        "nowhere_hushcap",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
}
