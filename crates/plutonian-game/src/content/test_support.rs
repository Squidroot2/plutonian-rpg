use super::*;
pub use plutonian_content::test_support::TempDataRoot;
pub(super) use plutonian_content::test_support::{RELAY_PIKE, append_entry};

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
