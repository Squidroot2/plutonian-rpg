use std::{fs, path::Path, process::Command};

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

fn copy_data(root: &Path) {
    for directory in ["items", "enemies", "npcs", "world", "dialogue", "quests"] {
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
