use super::*;
pub(super) use plutonian_content::test_support::{RELAY_PIKE, append_entry};
pub use plutonian_content::test_support::{TempDataRoot, UNKNOWN_AREA_LOCATIONS};

pub fn variant_items() -> Items {
    let file = append_entry(
        &plutonian_content::test_support::read_shipped_text::<Items>(),
        RELAY_PIKE,
    );
    let items: Items = ron::from_str(&file).expect("variant items parse");
    items.validate().expect("variant items validate");
    items
}
