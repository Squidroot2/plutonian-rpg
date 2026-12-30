use super::*;
pub use plutonian_content::test_support::TempDataRoot;
pub(super) use plutonian_content::test_support::{RELAY_PIKE, append_entry};

/// A complete minimal Locations catalog whose second record names an
/// unknown area: the failure is a cross-reference discovered after the
/// locations file itself validates, so no buffered path may be reported
/// and loading must fail rather than publish partial catalogs.
pub const UNKNOWN_AREA_LOCATIONS: &str = r#"(
    locations: [
        (id: "nivalis", name: "Nivalis", kind: Settlement, position: (0.0, 0.0, 5.0), radius_m: 45.0, xp: 0),
        (id: "nowhere_port", name: "Nowhere Port", kind: Facility, area: "nonexistent_area", position: (1.0, 0.0, 1.0), radius_m: 10.0, xp: 7),
    ],
    landmarks: [],
    regions: [],
)"#;

pub fn validate_data_root(root: &std::path::Path) -> Result<(), String> {
    load_catalogs(root, CatalogSelection::ALL)
        .map(drop)
        .map_err(|error| error.to_string())
}

pub fn variant_items() -> Items {
    let file = append_entry(
        &plutonian_content::test_support::read_shipped_text::<Items>(),
        RELAY_PIKE,
    );
    let items: Items = ron::from_str(&file).expect("variant items parse");
    items.validate().expect("variant items validate");
    items
}
