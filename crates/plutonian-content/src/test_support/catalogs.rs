use super::read_shipped;
use crate::{Items, Powers, Statuses};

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
