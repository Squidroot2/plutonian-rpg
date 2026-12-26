use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, UNIX_EPOCH},
};

/// Committed inspector fixture in inspect/create JSON form.
///
/// Tests build a current-version binary from this source with the save
/// tool's create-from-JSON command, so editing the JSON changes what the
/// tests inspect.
const INSPECTOR_JSON: &str = include_str!("../../../tests/fixtures/inspector.json");

struct TestDirectory(PathBuf);
impl TestDirectory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "plutonian-inspector-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create inspector test directory");
        Self(path)
    }
}
impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn inspect(args: &[&Path], json: bool, data_home: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_plutonian-save"));
    command.arg("inspect");
    if json {
        command.arg("--json");
    }
    command.args(args);
    if let Some(home) = data_home {
        command.env("XDG_DATA_HOME", home);
    }
    command.output().expect("run inspector")
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plutonian-save"))
        .args(args)
        .output()
        .expect("run save CLI")
}

#[test]
fn invalid_arguments_use_clap_usage_errors() {
    for args in [
        &["unknown-command"][..],
        &["inspect", "--unknown-flag"],
        &["inspect", "first.save", "second.save"],
    ] {
        let result = cli(args);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            error.starts_with("error:") && error.contains("Usage:"),
            "{error}"
        );
    }
}

#[test]
fn real_game_save_reports_text_and_json_without_changing_any_files() {
    let dir = TestDirectory::new();
    let file = inspector_save(&dir.0.join("game.save"));
    let neighbor = dir.0.join("neighbor.txt");
    fs::write(&neighbor, b"unchanged").expect("write neighbor");
    let before = checksum(&fs::read(&file).expect("read save"));
    let text = inspect(&[&file], false, None);
    let json = inspect(&[&file], true, None);
    assert!(text.status.success());
    assert!(json.status.success());
    let report = String::from_utf8(text.stdout).expect("text is UTF-8");
    let data: serde_json::Value = serde_json::from_slice(&json.stdout).expect("JSON report");
    assert_eq!(
        data["format_version"],
        u64::from(plutonian_game::runtime::save::SAVE_FORMAT_VERSION)
    );
    assert_eq!(data["player_name"], "Smoke");
    assert!(report.contains("Smoke") && report.contains("last_light") && report.contains("dead"));
    assert!(data["journal"]["progress"].get("last_light").is_some());
    assert_eq!(
        data["journal"]["tracked"],
        serde_json::json!(["contain_the_hushcaps"]),
        "the tracked choices round-trip through inspection"
    );
    assert_eq!(data["encounters"]["relay_roach"]["actor"]["dead"], true);
    assert_eq!(
        data["corpse_loot"]["guard_west"],
        serde_json::json!([{"item": "guard_polearm", "quantity": 1}]),
        "the fixture's dead guard round-trips its corpse stacks through the wire format"
    );
    assert_eq!(
        data["progression"]["skills"],
        serde_json::json!({"footwork": 1}),
        "confirmed perk ranks round-trip through inspection"
    );
    assert!(report.contains("footwork"));
    let progress_keys: std::collections::BTreeSet<&str> = data["progression"]["progress"]
        .as_object()
        .expect("progress object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        progress_keys,
        std::collections::BTreeSet::from([
            "granted_skill_points",
            "level",
            "skill_unspent",
            "unspent"
        ]),
        "progress stores level, both stored unspent pools, and the granted total"
    );
    assert_eq!(
        checksum(&fs::read(&file).expect("read inspected save")),
        before
    );
    assert_eq!(fs::read(&neighbor).expect("read neighbor"), b"unchanged");
    assert_eq!(fs::read_dir(&dir.0).expect("list directory").count(), 2);
}

#[test]
fn explicit_and_default_directories_select_the_newest_save() {
    let dir = TestDirectory::new();
    let saves = dir.0.join("plutonian-rpg");
    fs::create_dir(&saves).expect("save directory");
    let old = saves.join("old.save");
    let new = saves.join("new.save");
    fs::write(&old, b"bad header").expect("old save");
    inspector_save(&new);
    for (path, seconds) in [(&old, 100), (&new, 200)] {
        fs::File::options()
            .write(true)
            .open(path)
            .expect("open save")
            .set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(seconds)))
            .expect("set save time");
    }
    assert!(inspect(&[&saves], true, None).status.success());
    assert!(inspect(&[], true, Some(&dir.0)).status.success());
    fs::File::options()
        .write(true)
        .open(&old)
        .expect("open old save")
        .set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(300)))
        .expect("make bad save newest");
    let bad = inspect(&[&saves], false, None);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Invalid or unsupported save header"));
}

#[cfg(windows)]
#[test]
fn inspector_finds_windows_saves_without_a_unix_home() {
    let dir = TestDirectory::new();
    let saves = dir.0.join("plutonian-rpg");
    fs::create_dir(&saves).expect("save directory");
    inspector_save(&saves.join("player.save"));
    let output = Command::new(env!("CARGO_BIN_EXE_plutonian-save"))
        .arg("inspect")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env("LOCALAPPDATA", &dir.0)
        .output()
        .expect("run inspector");
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn invalid_and_missing_saves_fail_without_panicking() {
    let dir = TestDirectory::new();
    let file = dir.0.join("invalid.save");
    let generated = inspector_save(&dir.0.join("valid.save"));
    let valid = fs::read(&generated).expect("read generated save");
    fs::remove_file(&generated).expect("remove generated save");
    let mut wrong_version = valid.clone();
    wrong_version[4] = 12;
    for bytes in [
        wrong_version.as_slice(),
        &valid[..6],
        &vec![0; 1024 * 1024 + 1],
    ] {
        fs::write(&file, bytes).expect("write invalid save");
        let result = inspect(&[&file], true, None);
        assert_eq!(result.status.code(), Some(1));
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.starts_with("Could not inspect save: "), "{error}");
        assert!(
            error.contains("Invalid")
                || error.contains("EOF")
                || error.contains("large")
                || error.contains("decode")
                || error.contains("end"),
            "{error}"
        );
    }
    fs::remove_file(&file).expect("remove invalid save");
    let result = inspect(&[&dir.0], false, None);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).starts_with("Could not inspect save: "));
    assert!(String::from_utf8_lossy(&result.stderr).contains("No .save files"));
}

const GOLDEN_JSON: &str =
    include_str!("../../../golden-saves/after-old-relay/after-old-relay.json");

fn create(input: &Path, output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plutonian-save"))
        .args(["create"])
        .arg(input)
        .arg("--output")
        .arg(output)
        .env(
            "BEVY_ASSET_ROOT",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        )
        .output()
        .expect("run save creator")
}

/// Build a current-version save from the committed JSON fixture.
///
/// Validates `tests/fixtures/inspector.json` into `output` with the save
/// tool's create-from-JSON command, so the JSON stays the single source.
/// The staging input is removed, leaving only the generated save behind.
fn inspector_save(output: &Path) -> PathBuf {
    let input = output.with_extension("fixture.json");
    fs::write(&input, INSPECTOR_JSON).expect("write inspector JSON fixture");
    let result = create(&input, output);
    assert!(
        result.status.success(),
        "create inspector save from JSON: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::remove_file(&input).expect("remove staging inspector JSON");
    output.to_path_buf()
}

#[test]
fn golden_fixture_and_real_bed_save_round_trip_through_create() {
    let dir = TestDirectory::new();
    let original = inspector_save(&dir.0.join("original.save"));
    let inspected = inspect(&[&original], true, None);
    assert!(inspected.status.success());

    for source in [GOLDEN_JSON.as_bytes(), &inspected.stdout] {
        let input = dir.0.join("scenario.json");
        let output = dir.0.join("created.save");
        fs::write(&input, source).expect("write input JSON");
        let result = create(&input, &output);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let round_trip = inspect(&[&output], true, None);
        assert!(round_trip.status.success());
        let parse = |bytes: &[u8]| {
            serde_json::from_slice::<serde_json::Value>(bytes).expect("parse inspection JSON")
        };
        assert_eq!(parse(source), parse(&round_trip.stdout));
    }
}

/// Documents whose saved player look is missing or invalid, with the expected error.
fn invalid_looks(fixture: &serde_json::Value) -> Vec<(serde_json::Value, &'static str)> {
    use serde_json::json;

    let with_look = |field: &str, value: serde_json::Value| {
        let mut document = fixture.clone();
        document["appearance"][field] = value;
        document
    };
    let mut missing_look = fixture.clone();
    missing_look
        .as_object_mut()
        .expect("fixture object")
        .remove("appearance");
    vec![
        (missing_look, "appearance"),
        (with_look("scale", json!(0.0)), "appearance scale"),
        (
            with_look("build", json!("bogus")),
            "Unknown body build bogus",
        ),
        (
            with_look("growth", json!("bogus")),
            "Unknown head growth bogus",
        ),
        (
            with_look("marking", json!("bogus")),
            "Unknown body marking bogus",
        ),
        (
            with_look("tints", json!({"bogus": [0.0, 0.0, 0.0]})),
            "Unknown surface role bogus",
        ),
        (
            with_look("tints", json!({"cloak": [0.0, 2.0, 0.0]})),
            "appearance tint cloak",
        ),
    ]
}

#[test]
fn malformed_and_invalid_fixtures_create_no_output() {
    use serde_json::{Value, json};

    let dir = TestDirectory::new();
    let input = dir.0.join("invalid.json");
    let output = dir.0.join("generated").join("invalid.save");
    let fixture: Value = serde_json::from_str(GOLDEN_JSON).expect("valid golden fixture JSON");
    let mut wrong_version = fixture.clone();
    wrong_version["format_version"] = json!(0);
    let mut unknown_item = fixture.clone();
    unknown_item["inventory"]["entries"][0]["item"] = json!("unknown_item");
    let mut invalid_stack = fixture.clone();
    invalid_stack["inventory"]["entries"][0]["contents"] = json!({"Stack": {"quantity": 0}});
    let mut duplicate_key = fixture.clone();
    duplicate_key["inventory"]["entries"][1]["key"] =
        duplicate_key["inventory"]["entries"][0]["key"].clone();
    let mut reused_key = fixture.clone();
    reused_key["inventory"]["next_key"] = reused_key["inventory"]["entries"][0]["key"].clone();
    let mut counted_weapon = fixture.clone();
    counted_weapon["inventory"]["entries"][0]["item"] = json!("methane_musket");
    let mut loaded_armor = fixture.clone();
    loaded_armor["chests"]["Gear"]["entries"][0]["contents"] =
        json!({"Individual": {"loaded": true}});
    let mut unknown_encounter = fixture.clone();
    unknown_encounter["encounters"]["unknown_encounter"] =
        fixture["encounters"]["relay_roach"].clone();
    let mut unknown_pickup = fixture.clone();
    unknown_pickup["collected_pickups"] = json!(["unknown_pickup"]);
    let mut unknown_quest = fixture.clone();
    unknown_quest["journal"]["progress"]["unknown_quest"] =
        fixture["journal"]["progress"]["last_light"].clone();
    let mut duplicate_tracked = fixture.clone();
    duplicate_tracked["journal"]["tracked"] =
        json!(["contain_the_hushcaps", "contain_the_hushcaps"]);
    let mut unknown_tracked = fixture.clone();
    unknown_tracked["journal"]["tracked"] = json!(["unknown_quest"]);
    let mut inactive_tracked = fixture.clone();
    inactive_tracked["journal"]["tracked"] = json!(["last_light"]);
    let mut excess_tracked = fixture.clone();
    excess_tracked["journal"]["tracked"] = json!([
        "contain_the_hushcaps",
        "last_light",
        "old_relay",
        "rest_before_the_relay"
    ]);
    let mut unknown_corpse = fixture.clone();
    unknown_corpse["corpse_loot"]["unknown_encounter"] = json!([{"item": "scrap", "quantity": 1}]);
    let mut zero_corpse = fixture.clone();
    zero_corpse["corpse_loot"]["relay_roach"] = json!([{"item": "scrap", "quantity": 0}]);
    let mut quest_corpse = fixture.clone();
    quest_corpse["corpse_loot"]["relay_roach"] = json!([{"item": "beacon_core", "quantity": 1}]);
    let mut disposable_corpse = fixture.clone();
    disposable_corpse["corpse_loot"]["relay_roach"] = json!([{"item": "scrap", "quantity": 1}]);
    let mut future_nest_kill = fixture.clone();
    future_nest_kill["world"]["worm_nest_last_kill"] = json!(1);
    let mut missing_bed = fixture.clone();
    missing_bed
        .as_object_mut()
        .expect("fixture object")
        .remove("checkpoint_bed");
    let mut unknown_waystone = fixture.clone();
    unknown_waystone["waystones"]["no_such_waystone"] = "Lit".into();
    let mut unknown_bed = fixture.clone();
    unknown_bed["checkpoint_bed"] = json!("no_such_bed");
    let mut unknown_pickup_area = fixture.clone();
    unknown_pickup_area["pickups"] = json!([{
        "area": "Nowhere",
        "position": [0.0, 0.0, 0.0],
        "stack": {"item": "battery", "quantity": 1}
    }]);
    let mut bad_skill_id = fixture.clone();
    bad_skill_id["progression"]["skills"] = json!({"Bad ID": 1});
    let mut unknown_skill = fixture.clone();
    unknown_skill["progression"]["skills"] = json!({"unknown_perk": 1});
    let mut zero_skill_rank = fixture.clone();
    zero_skill_rank["progression"]["skills"] = json!({"footwork": 0});
    let mut over_cap_skill = fixture.clone();
    over_cap_skill["experience"]["player"] = json!(0);
    over_cap_skill["progression"]["progress"]["level"] = json!(4);
    over_cap_skill["progression"]["ranks"]["strength"] = json!(10);
    over_cap_skill["progression"]["skills"] = json!({"footwork": 255});
    let mut overspent_skill = fixture.clone();
    overspent_skill["experience"]["player"] = json!(0);
    overspent_skill["progression"]["progress"]["level"] = json!(2);
    overspent_skill["progression"]["ranks"]["strength"] = json!(10);
    overspent_skill["progression"]["skills"] = json!({"footwork": 2});
    let mut missing_skills = fixture.clone();
    missing_skills["progression"]
        .as_object_mut()
        .expect("progression object")
        .remove("skills");
    let mut extra_skill_balance = fixture.clone();
    extra_skill_balance["progression"]["skill_points"] = json!(1);

    let mut cases = vec![("{".to_owned(), "EOF")];
    cases.extend(
        [
            (wrong_version, "Unsupported save format version"),
            (unknown_item, "unknown_item"),
            (invalid_stack, "Invalid save contents"),
            (duplicate_key, "Invalid save contents"),
            (reused_key, "Invalid save contents"),
            (counted_weapon, "Invalid saved inventory entry shape"),
            (loaded_armor, "Invalid saved inventory chamber state"),
            (unknown_encounter, "Unknown encounter ID unknown_encounter"),
            (unknown_pickup, "Unknown collected pickup ID unknown_pickup"),
            (unknown_quest, "Unknown saved quest unknown_quest"),
            (duplicate_tracked, "Invalid save contents"),
            (unknown_tracked, "Unknown tracked quest unknown_quest"),
            (inactive_tracked, "Tracked quest last_light is not active"),
            (excess_tracked, "Invalid save contents"),
            (unknown_corpse, "Invalid save contents"),
            (zero_corpse, "Invalid save contents"),
            (quest_corpse, "Invalid save contents"),
            (
                disposable_corpse,
                "Corpse loot for non-consequential encounter relay_roach",
            ),
            (future_nest_kill, "Invalid save contents"),
            (missing_bed, "checkpoint_bed"),
            (unknown_bed, "Unknown checkpoint bed no_such_bed"),
            (unknown_waystone, "Unknown waystone no_such_waystone"),
            (unknown_pickup_area, "Nowhere"),
            (bad_skill_id, "Invalid content ID"),
            (unknown_skill, "unknown skill unknown_perk"),
            (zero_skill_rank, "Invalid save contents"),
            (over_cap_skill, "exceeds its cap"),
            (overspent_skill, "spent 2 skill points with 1 banked"),
            (missing_skills, "skills"),
            (extra_skill_balance, "skill_points"),
        ]
        .into_iter()
        .chain(invalid_looks(&fixture))
        .map(|(data, message)| (data.to_string(), message)),
    );

    for (source, message) in cases {
        fs::write(&input, source).expect("write invalid JSON fixture");
        let result = create(&input, &output);
        assert!(!result.status.success());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.contains(message), "{error}");
        assert!(!output.parent().expect("output has parent").exists());
    }
}

#[test]
fn schema_subcommand_describes_the_inspection_document() {
    let output = cli(&["schema"]);
    assert!(output.status.success());
    let schema: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("schema output is JSON");
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(schema["properties"]["format_version"]["type"], "integer");
    assert_eq!(schema["properties"]["checkpoint_bed"]["type"], "string");
    assert!(
        schema["required"]
            .as_array()
            .expect("schema required list")
            .iter()
            .any(|field| field == "checkpoint_bed"),
        "checkpoint_bed is required by the schema"
    );
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["properties"]["journal"]["$ref"],
        "#/$defs/SavedJournal"
    );
    assert_eq!(
        schema["$defs"]["SavedJournal"]["properties"]["tracked"]["type"], "array",
        "the schema describes the saved tracked quest IDs"
    );
    let saved_progress = &schema["$defs"]["SavedProgress"];
    assert_eq!(saved_progress["additionalProperties"], false);
    assert_eq!(saved_progress["properties"]["skills"]["type"], "object");
    assert!(
        saved_progress["required"]
            .as_array()
            .expect("SavedProgress required list")
            .iter()
            .any(|field| field == "skills"),
        "SavedProgress requires confirmed skills"
    );
    let progress_fields: std::collections::BTreeSet<&str> =
        schema["$defs"]["CharacterProgress"]["properties"]
            .as_object()
            .expect("CharacterProgress properties")
            .keys()
            .map(String::as_str)
            .collect();
    assert_eq!(
        progress_fields,
        std::collections::BTreeSet::from([
            "granted_skill_points",
            "level",
            "skill_unspent",
            "unspent"
        ]),
        "CharacterProgress exposes only level, both stored unspent pools, and the granted total"
    );

    let fixture: serde_json::Value =
        serde_json::from_str(GOLDEN_JSON).expect("golden fixture is JSON");
    assert_eq!(
        fixture["format_version"],
        u64::from(plutonian_game::runtime::save::SAVE_FORMAT_VERSION)
    );
    assert!(fixture["format_version"].is_i64());
}
