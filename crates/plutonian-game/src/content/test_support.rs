use super::*;

pub fn validate_data_root(root: &std::path::Path) -> Result<(), String> {
    load_catalogs(root, CatalogSelection::ALL).map(drop)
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
        for relative in [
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
        ] {
            let dst = dir.join(relative);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).expect("temp catalog parent directory creates");
            }
            std::fs::copy(source.join(relative), dst).expect("shipped catalog copies");
        }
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
