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
    assert!(partial.lines().eq(reported.lines().take(3)));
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

fn copy_data(root: &Path) {
    // Copy the catalogs the validator needs for a fully valid root.
    for directory in [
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
