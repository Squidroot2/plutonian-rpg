use std::{fs, path::Path, process::Command};

#[test]
fn reports_catalogs_in_order_and_stops_at_the_first_failure() {
    let root =
        std::env::temp_dir().join(format!("plutonian-validate-report-{}", std::process::id()));
    copy_data(&root);
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(&root)
            .output()
            .expect("run validator")
    };
    let catalogs = [
        "areas/catalog.area.ron",
        "items/catalog.item.ron",
        "shops/catalog.shop.ron",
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
        "facts/catalog.fact.ron",
    ];
    let output = run();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("UTF-8 report");
    assert!(
        reported
            .lines()
            .eq(catalogs.iter().map(|path| format!("Validated {path}")))
    );

    fs::write(root.join("world/catalog.placement.ron"), "(").expect("write malformed catalog");
    let output = run();
    assert!(!output.status.success());
    let partial = String::from_utf8(output.stdout).expect("UTF-8 partial report");
    assert!(partial.lines().eq(reported.lines().take(4)));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("world/catalog.placement.ron: "));
    fs::remove_dir_all(root).expect("remove validator fixture");
}

#[test]
fn rejects_invalid_loot_entries_with_enemy_and_entry_details() {
    let root = std::env::temp_dir().join(format!(
        "plutonian-validate-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    copy_data(&root);
    let enemies = root.join("enemies/catalog.enemy.ron");
    let content = fs::read_to_string(&enemies).expect("read fixture enemies");
    let original = "(item: \"worm_meat\", min: 1, max: 1, chance: 1.0)";
    for (entry, item) in [
        (
            "(item: \"missing_item\", min: 1, max: 1, chance: 1.0)",
            "missing_item",
        ),
        (
            "(item: \"worm_meat\", min: 1, max: 1, chance: 0.0)",
            "worm_meat",
        ),
        (
            "(item: \"worm_meat\", min: 1, max: 1, chance: 1.1)",
            "worm_meat",
        ),
        (
            "(item: \"worm_meat\", min: 0, max: 1, chance: 1.0)",
            "worm_meat",
        ),
        (
            "(item: \"worm_meat\", min: 2, max: 1, chance: 1.0)",
            "worm_meat",
        ),
    ] {
        let broken = content.replacen(original, entry, 1);
        assert_ne!(content, broken, "fixture must contain worm loot");
        fs::write(&enemies, broken).expect("write broken enemy fixture");
        let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(&root)
            .output()
            .expect("run validator");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{entry}");
        for expected in [
            "enemies/catalog.enemy.ron",
            "ice_worm",
            "loot entry 0",
            item,
        ] {
            assert!(stderr.contains(expected), "{entry}: {stderr}");
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn reports_a_broken_module_of_a_custom_data_root_by_path() {
    let root =
        std::env::temp_dir().join(format!("plutonian-validate-modules-{}", std::process::id()));
    copy_data(&root);
    let module = root.join("quests/waystone_road.quest.ron");
    fs::remove_file(&module).expect("remove shipped module");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(&root)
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
    fs::remove_dir_all(root).expect("remove validator fixture");
}

#[test]
fn warning_only_diagnostic_succeeds_and_precedes_a_later_error() {
    let root =
        std::env::temp_dir().join(format!("plutonian-validate-warning-{}", std::process::id()));
    copy_data(&root);
    let run = |root: &Path| {
        Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(root)
            .arg("--test-warning")
            .output()
            .expect("run validator")
    };

    let first = run(&root);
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
        stdout.ends_with("Validated facts/catalog.fact.ron\n"),
        "{stdout}"
    );

    // Stable output: an identical run reports byte-identical streams.
    let second = run(&root);
    assert_eq!(second.stdout, first.stdout);
    assert_eq!(second.stderr, first.stderr);

    // A warning followed by an error still fails at the first error.
    fs::write(root.join("world/catalog.placement.ron"), "(").expect("write malformed catalog");
    let output = run(&root);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut lines = stderr.lines();
    assert_eq!(lines.next(), Some("warning: controlled test diagnostic"));
    assert!(
        lines
            .next()
            .is_some_and(|line| line.starts_with("world/catalog.placement.ron: ")),
        "{stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            "Validated areas/catalog.area.ron",
            "Validated items/catalog.item.ron",
            "Validated shops/catalog.shop.ron",
            "Validated enemies/catalog.enemy.ron"
        ]
    );
    fs::remove_dir_all(root).expect("remove validator fixture");
}

#[test]
fn unknown_npc_loadout_item_names_record_field_and_value() {
    let root = std::env::temp_dir().join(format!(
        "plutonian-validate-npc-loadout-{}",
        std::process::id()
    ));
    copy_data(&root);
    let npcs = root.join("npcs/catalog.npc.ron");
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
        .arg(&root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        "npcs/catalog.npc.ron",
        "sella",
        "field equipment[",
        "].item",
        "missing_loadout_item",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove validator fixture");
}

#[test]
fn unknown_placement_enemy_names_record_field_and_value() {
    let root = std::env::temp_dir().join(format!(
        "plutonian-validate-placement-enemy-{}",
        std::process::id()
    ));
    copy_data(&root);
    let placements = root.join("world/catalog.placement.ron");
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
        .arg(&root)
        .output()
        .expect("run validator");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for expected in [
        "world/catalog.placement.ron",
        "relay_roach",
        "field enemy",
        "missing_enemy",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove validator fixture");
}

fn copy_data(root: &Path) {
    // Copy the catalogs the validator needs for a fully valid root.
    for directory in [
        "areas",
        "items",
        "shops",
        "enemies",
        "npcs",
        "world",
        "powers",
        "recipes",
        "locations",
        "backgrounds",
        "skills",
        "statuses",
        "dialogue",
        "quests",
        "facts",
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data")
            .join(directory);
        let destination = root.join(directory);
        fs::create_dir_all(&destination).expect("create fixture directory");
        for entry in fs::read_dir(source).expect("read shipped catalog directory") {
            let entry = entry.expect("read catalog entry");
            fs::copy(entry.path(), destination.join(entry.file_name()))
                .expect("copy catalog fixture");
        }
    }
}
