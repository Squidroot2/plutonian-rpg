use super::read_shipped;
use crate::{Backgrounds, Enemies, Items, Npcs, Powers, Recipes, Shops, Statuses};

/// The shipped Power catalog.
pub fn test_powers() -> &'static Powers {
    static POWERS: std::sync::OnceLock<Powers> = std::sync::OnceLock::new();
    POWERS.get_or_init(|| {
        let powers: Powers = read_shipped();
        powers.validate().expect("bundled power catalog is valid");
        powers
    })
}

/// The shipped status catalog.
pub fn test_statuses() -> &'static Statuses {
    static STATUSES: std::sync::OnceLock<Statuses> = std::sync::OnceLock::new();
    STATUSES.get_or_init(|| {
        let statuses: Statuses = read_shipped();
        statuses
            .validate(test_powers())
            .expect("bundled status catalog is valid");
        statuses
    })
}

/// The shipped item catalog.
pub fn test_items() -> &'static Items {
    static ITEMS: std::sync::OnceLock<Items> = std::sync::OnceLock::new();
    ITEMS.get_or_init(|| {
        let items: Items = read_shipped();
        items
            .validate()
            .expect("shipped item catalog must validate");
        items
    })
}

/// The shipped enemy catalog, validated against the shipped items and Powers.
pub fn test_enemies() -> &'static Enemies {
    static ENEMIES: std::sync::OnceLock<Enemies> = std::sync::OnceLock::new();
    ENEMIES.get_or_init(|| {
        let enemies: Enemies = read_shipped();
        enemies
            .validate(test_items())
            .expect("shipped enemies must validate");
        enemies
            .validate_powers(test_items(), test_powers())
            .expect("shipped clan casters must meet their Powers");
        enemies
    })
}

/// The shipped shop catalog.
pub fn test_shops() -> &'static Shops {
    static SHOPS: std::sync::OnceLock<Shops> = std::sync::OnceLock::new();
    SHOPS.get_or_init(|| {
        let shops: Shops = read_shipped();
        shops
            .validate(test_items())
            .expect("bundled shop catalog is valid");
        shops
    })
}

/// The shipped recipe catalog.
pub fn test_recipes() -> &'static Recipes {
    static RECIPES: std::sync::OnceLock<Recipes> = std::sync::OnceLock::new();
    RECIPES.get_or_init(|| {
        let recipes: Recipes = read_shipped();
        recipes
            .validate(test_items())
            .expect("bundled recipe catalog is valid");
        recipes
    })
}

/// The shipped background catalog, validated against its starting references.
pub fn test_backgrounds() -> &'static Backgrounds {
    static BACKGROUNDS: std::sync::OnceLock<Backgrounds> = std::sync::OnceLock::new();
    BACKGROUNDS.get_or_init(|| {
        let backgrounds: Backgrounds = read_shipped();
        backgrounds
            .validate(test_items(), test_powers(), test_recipes())
            .expect("bundled background catalog is valid");
        backgrounds
    })
}

/// The shipped NPC catalog, validated against the shipped items.
pub fn test_npcs() -> Npcs {
    let npcs: Npcs = read_shipped();
    npcs.validate(test_items()).expect("NPC loadouts validate");
    npcs
}

/// An authored item entry that no shipped catalog carries, for variant catalogs.
pub const RELAY_PIKE: &str = r#"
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
