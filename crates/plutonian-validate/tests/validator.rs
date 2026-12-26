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
    assert!(partial.lines().eq(reported.lines().take(2)));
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
fn rejects_a_skill_graph_with_an_unreachable_perk() {
    let root = std::env::temp_dir().join(format!(
        "plutonian-validate-skills-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    copy_data(&root);
    // Authored as RON text because the CLI reads files, not parsed data.
    fs::write(
        root.join("skills/catalog.skill.ron"),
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
    .expect("write broken skill fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(&root)
        .output()
        .expect("run validator");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    for expected in ["skills/catalog.skill.ron", "stranded", "unreachable"] {
        assert!(stderr.contains(expected), "{stderr}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_a_status_catalog_with_invalid_group_reference() {
    let root = std::env::temp_dir().join(format!(
        "plutonian-validate-statuses-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    copy_data(&root);
    fs::write(
        root.join("statuses/catalog.status.ron"),
        r#"(
            groups: [(
                id: "movement_speed_slow",
                quantity: MovementSpeed,
                direction: Decrease,
                unit: Percent,
                combination: Additive,
                reapplication: Accumulate,
                max_instances: 2,
                max_magnitude: 50.0,
            )],
            statuses: [(
                id: "broken_slow",
                name: "Broken Slow",
                description: "Points at a missing group.",
                group: "missing_group",
                trigger: ConfirmedHit,
                recipient: TargetActor,
                eligible_actors: [Enemy],
                required_capabilities: [Movement],
                strength: (direction: Decrease, amount: 20.0, unit: Percent),
                duration_s: Some(4.0),
            )],
        )"#,
    )
    .expect("write broken status fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(&root)
        .output()
        .expect("run validator");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    for expected in [
        "statuses/catalog.status.ron",
        "broken_slow",
        "missing_group",
    ] {
        assert!(stderr.contains(expected), "{stderr}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_sawjaw_placements_with_missing_or_unknown_chamber() {
    let root = std::env::temp_dir().join(format!(
        "plutonian-validate-sawjaw-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    copy_data(&root);
    let placements = root.join("world/catalog.placement.ron");
    let original = fs::read_to_string(&placements).expect("read fixture placements");
    for (case, replacement, needle) in [
        ("missing chamber", "", "missing a chamber"),
        (
            "unknown chamber",
            ", chamber: Some(\"missing_chamber\")",
            "missing_chamber",
        ),
    ] {
        let broken = original
            .lines()
            .map(|line| {
                if line.contains("\"bat_cave_west_sawjaw\"") {
                    line.replacen(", chamber: Some(\"bat_cave\")", replacement, 1)
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert_ne!(original, broken, "{case}: fixture must contain west sawjaw");
        fs::write(&placements, broken).expect("write broken placements fixture");
        let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
            .arg("--data-root")
            .arg(&root)
            .output()
            .expect("run validator");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{case}: {stderr}");
        for expected in [
            "world/catalog.placement.ron",
            "bat_cave_west_sawjaw",
            needle,
        ] {
            assert!(stderr.contains(expected), "{case}: {stderr}");
        }
    }
    let _ = fs::remove_dir_all(&root);
}

fn copy_data(root: &Path) {
    // Every catalog the loader validates up to and including the skill
    // graph, plus dialogue and quests for a fully valid root.
    for directory in [
        "items",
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
