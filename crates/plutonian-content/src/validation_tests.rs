use super::*;
use crate::{
    HATCH_INSPECT_REQUIREMENT, load_catalogs, load_catalogs_with_report,
    test_support::{TempDataRoot, UNKNOWN_AREA_LOCATIONS},
};

fn validate_data_root(root: &std::path::Path) -> Result<(), String> {
    load_catalogs(root, CatalogSelection::ALL)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// A status that only a Power could grant, and that none does.
const UNGRANTED_STATUS: &str = r#"(id: "ungranted_ward", name: "Ward", description: "Ward.",
    group: "defense_ward", trigger: ConfirmedCast, recipient: SourceActor,
    eligible_actors: [Player], required_capabilities: [Casting],
    strength: (direction: Increase, amount: 1.0, unit: Flat), duration_s: Some(1.0)),"#;

#[test]
fn each_rule_failure_names_only_the_record_that_must_change() {
    let ungranted = format!("statuses: [{UNGRANTED_STATUS}");
    for (path, from, to, needles) in [
        (
            catalog_relative_path::<Statuses>(),
            "statuses: [",
            ungranted.as_str(),
            &[
                "ungranted_ward",
                "field trigger",
                "ConfirmedCast",
                "no Power grants",
            ],
        ),
        (
            catalog_relative_path::<Powers>(),
            r#"status: "mending""#,
            r#"status: "no_such_status""#,
            &[
                "mending",
                "field targeting",
                "unknown status",
                "no_such_status",
            ],
        ),
        (
            catalog_relative_path::<Npcs>(),
            r#"protection: Some("nivalis_outpost")"#,
            r#"protection: Some("no_such_group")"#,
            &[
                "entry ",
                "field protection",
                "unknown defense group",
                "no_such_group",
            ],
        ),
    ] {
        let temp = TempDataRoot::copy_shipped("rule-owner");
        let file = temp.path().join(path);
        let text = std::fs::read_to_string(&file).expect("shipped catalog reads");
        assert!(text.contains(from), "{path} lacks {from}");
        std::fs::write(file, text.replacen(from, to, 1)).expect("broken catalog writes");

        let error = validate_data_root(temp.path()).expect_err("the broken rule is rejected");
        assert!(error.starts_with(&format!("{path}: ")), "{error}");
        assert_eq!(error.matches(".ron").count(), 1, "{error}");
        assert!(!error.contains("data://"), "{error}");
        for needle in needles {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}

#[test]
fn each_catalog_selection_reads_and_checks_only_its_stages() {
    let save_temp = TempDataRoot::copy_shipped("save-subset");
    std::fs::remove_file(save_temp.path().join("dialogue/catalog.dialogue.ron"))
        .expect("dialogue catalog removes");
    std::fs::write(save_temp.path().join("quests/catalog.quest.ron"), "(")
        .expect("corrupt quest catalog writes");
    std::fs::write(save_temp.path().join("world/catalog.world.ron"), "(")
        .expect("corrupt world rule catalog writes");
    load_catalogs(save_temp.path(), CatalogSelection::SAVE)
        .expect("save catalog loading ignores missing dialogue, invalid quests and world rules");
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
    let inspect = HATCH_INSPECT_REQUIREMENT;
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
    ] {
        std::fs::remove_file(sim_temp.path().join(unread)).expect("unread catalog removes");
    }
    std::fs::write(sim_temp.path().join("world/catalog.world.ron"), "(")
        .expect("corrupt world rule catalog writes");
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
                position_local: (0.0, 0.0, 5.0), radius_m: 45.0, xp: 0)],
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
    std::fs::write(failing.path().join(locations_path), UNKNOWN_AREA_LOCATIONS)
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

#[test]
fn shared_validation_names_the_exact_landmark_vertex_without_a_duplicate_prefix() {
    // The second landmark vertex is non-finite: the shared common stage
    // runs the standalone locations check first, so its specific
    // diagnostic must survive with the locations catalog named exactly
    // once. A minimal authored catalog keeps the test independent of
    // shipped geometry.
    let temp = TempDataRoot::copy_shipped("coordinate-vertex");
    let path = catalog_relative_path::<Locations>();
    std::fs::write(
        temp.path().join(path),
        r#"(
            locations: [(id: "nivalis", name: "Nivalis", kind: Settlement,
                position_local: (0.0, 0.0, 5.0), radius_m: 45.0, xp: 0)],
            landmarks: [(id: "test_escarpment", geometry_local: Escarpment([
                (0.0, 0.0, 0.0), (NaN, 0.0, 1.0), (1.0, 0.0, 1.0)]))],
            regions: [],
        )"#,
    )
    .expect("broken locations write");

    let error = validate_data_root(temp.path()).expect_err("the broken vertex is rejected");
    assert!(error.starts_with(&format!("{path}: ")), "{error}");
    assert_eq!(error.matches(".ron").count(), 1, "{error}");
    for needle in ["test_escarpment", "geometry_local", "vertex 1", "NaN"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn a_readable_site_resolves_a_notice_from_a_later_dialogue_module() {
    let temp = TempDataRoot::copy_shipped("readable-later-module");
    std::fs::write(
        temp.path().join("dialogue/zz_readable.dialogue.ron"),
        r#"(notices: [(id: "authored_only_sign", text: "A sign.")])"#,
    )
    .expect("write later dialogue module");
    let manifest = temp.path().join("dialogue/catalog.dialogue.ron");
    let modules = std::fs::read_to_string(&manifest).expect("shipped manifest reads");
    std::fs::write(
        manifest,
        modules.replacen("\n])", "\n    \"zz_readable.dialogue.ron\",\n])", 1),
    )
    .expect("list the later module");
    let areas = temp.path().join("areas/catalog.area.ron");
    let shipped = std::fs::read_to_string(&areas).expect("shipped Areas read");
    let list = r#"readable_notices: ["#;
    let site = r#"(id: "sign", name: "Sign", prompt: "Read",
        anchor_local: (0.0, 0.0, 0.0), notice: "authored_only_sign"),"#;
    std::fs::write(areas, shipped.replacen(list, &format!("{list}{site}"), 1))
        .expect("write readable site");

    validate_data_root(temp.path()).expect("the later module supplies the notice");
}
