use plutonian_game::content::{
    Enemies, Npcs, Placements, VALIDATED_CATALOG_PATHS, catalog_relative_path,
    test_support::TempDataRoot,
};
use std::{fs, path::Path, process::Command};

/// The placements catalog path and its index in the shared validation
/// order, derived from `VALIDATED_CATALOG_PATHS` so a new catalog cannot
/// leave these tests with a stale copy of the order (or of the prefix
/// reported before placements).
fn placements_and_index() -> (&'static str, usize) {
    let placements = catalog_relative_path::<Placements>();
    let index = VALIDATED_CATALOG_PATHS
        .iter()
        .position(|path| *path == placements)
        .expect("placements catalog is in the validation order");
    (placements, index)
}

#[test]
fn reports_catalogs_in_order_and_stops_at_the_first_failure() {
    let temp = TempDataRoot::copy_shipped("validate-report");
    let root = temp.path();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(root)
            .output()
            .expect("run validator")
    };
    let (placements, placements_index) = placements_and_index();
    let output = run();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("UTF-8 report");
    assert!(
        reported.lines().eq(VALIDATED_CATALOG_PATHS
            .iter()
            .map(|path| format!("Validated {path}")))
    );

    fs::write(root.join(placements), "(").expect("write malformed catalog");
    let output = run();
    assert!(!output.status.success());
    let partial = String::from_utf8(output.stdout).expect("UTF-8 partial report");
    assert!(partial.lines().eq(reported.lines().take(placements_index)));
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
    let (placements, placements_index) = placements_and_index();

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
    let last = VALIDATED_CATALOG_PATHS
        .last()
        .expect("validation order is not empty");
    assert!(stdout.ends_with(&format!("Validated {last}\n")), "{stdout}");

    // Stable output: an identical run reports byte-identical streams.
    let second = run(root);
    assert_eq!(second.stdout, first.stdout);
    assert_eq!(second.stderr, first.stderr);

    // A warning followed by an error still fails at the first error.
    fs::write(root.join(placements), "(").expect("write malformed catalog");
    let output = run(root);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut lines = stderr.lines();
    assert_eq!(lines.next(), Some("warning: controlled test diagnostic"));
    assert!(
        lines
            .next()
            .is_some_and(|line| line.starts_with(&format!("{placements}: "))),
        "{stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout
            .lines()
            .eq(VALIDATED_CATALOG_PATHS[..placements_index]
                .iter()
                .map(|path| format!("Validated {path}")))
    );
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
