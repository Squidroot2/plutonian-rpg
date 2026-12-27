use super::*;

pub fn validate_data_root(root: &std::path::Path) -> Result<(), String> {
    load_catalogs(root, CatalogSelection::ALL)
        .map(drop)
        .map_err(|error| error.to_string())
}

pub(super) const RELAY_PIKE: &str = r#"
    (
        id: "relay_pike",
        name: "Relay pike",
        description: "A long pike of relay alloy.",
        weight_hg: 51,
        pickup_model: "models/trident.glb",
        pickup_size_m: (0.58, 0.23, 2.3),
        kind: Weapon(profile: Spear, worn_model: "models/trident_worn.glb",
            melee: Some((minimum_strength: 1, stats: (damage: 27, reach_m: 3.5, contact_radius_m: 0.12))), ranged: None),
    ),
"#;

pub(super) fn append_entry(file: &str, entry: &str) -> String {
    let list = file
        .trim_end()
        .strip_suffix(']')
        .expect("fixture list ends at its closing bracket");
    format!("{list}{entry}]")
}

pub fn variant_items() -> Items {
    let file = append_entry(
        include_str!("../../../../data/items/catalog.item.ron"),
        RELAY_PIKE,
    );
    let items: Items = ron::from_str(&file).expect("variant items parse");
    items.validate().expect("variant items validate");
    items
}

/// Temporary copy of the shipped catalog files for testing loader failures and subset isolation,
/// cleaned up automatically on drop.
pub struct TempDataRoot(std::path::PathBuf);

fn copy_tree(source: &std::path::Path, destination: &std::path::Path) {
    std::fs::create_dir_all(destination).expect("temp catalog directory creates");
    for entry in std::fs::read_dir(source).expect("shipped data lists") {
        let entry = entry.expect("shipped data entry reads");
        let target = destination.join(entry.file_name());
        if entry.file_type().expect("shipped data type reads").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("shipped catalog copies");
        }
    }
}

impl TempDataRoot {
    pub fn copy_shipped(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "plutonian-rpg-catalog-test-{name}-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("stale temp data root can be removed");
        }
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        copy_tree(&source, &dir);
        Self(dir)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDataRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
