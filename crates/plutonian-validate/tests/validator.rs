use plutonian_content::{
    Entry, ModularCatalog, Npcs, Placements, QuestCatalog, VALIDATED_CATALOG_PATHS,
    catalog_relative_path, parse_entry, test_support::TempDataRoot,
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
fn a_rule_failure_is_one_diagnostic_naming_its_catalog_once() {
    let temp = TempDataRoot::copy_shipped("validate-rule-owner");
    let path = catalog_relative_path::<Npcs>();
    let file = temp.path().join(path);
    let text = fs::read_to_string(&file).expect("read shipped NPCs");
    let group = r#"protection: Some("nivalis_outpost")"#;
    assert!(text.contains(group));
    let broken = text.replacen(group, r#"protection: Some("no_such_group")"#, 1);
    fs::write(file, broken).expect("write broken NPCs");

    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-validate"))
        .arg("--data-root")
        .arg(temp.path())
        .output()
        .expect("run validator");

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.starts_with(&format!("{path}: entry ")), "{stderr}");
    assert_eq!(stderr.matches(path).count(), 1, "{stderr}");
    assert!(!stderr.contains("data://"), "{stderr}");
    for needle in ["field protection", "no_such_group"] {
        assert!(stderr.contains(needle), "{needle}: {stderr}");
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
                    transitions: [(when: Predicate(HasFact("talked_to_nemi")), to: Complete)],
                )],
            )
        ]"#,
    )
    .expect("write probe quest module");
    add_quest_module(root, "validation_probe.quest.ron");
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

/// List one more module after those the shipped quest manifest names.
fn add_quest_module(root: &Path, module: &str) {
    let manifest = root.join(QuestCatalog::PATH);
    let entry = fs::read(&manifest).expect("read quest manifest");
    let Ok(Entry::Modules(paths)) = parse_entry::<QuestCatalog>(&entry) else {
        panic!("the quest catalog lists modules");
    };
    let names: Vec<&str> = paths
        .iter()
        .map(|path| {
            path.rsplit_once('/')
                .map_or(path.as_str(), |(_, name)| name)
        })
        .chain([module])
        .collect();
    fs::write(manifest, format!("Modules({names:?})")).expect("write quest manifest");
}
