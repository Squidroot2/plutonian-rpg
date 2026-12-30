//! Inventory and equipment decisions shared by gameplay and offline validation.
//!
//! These only decide. Entry keys, chambers, displacement and every mutation stay with the caller.

use crate::{EquipmentSlot, ItemDefinition, ItemKind};

/// Most units of `item` one container may hold, however they are split into entries.
pub fn kind_limit(item: ItemKind) -> u32 {
    if item.is_unique_quest_item() {
        1
    } else {
        u32::MAX
    }
}

/// `held + added` units of `item`, unless that overflows or passes [`kind_limit`].
pub fn checked_total(item: ItemKind, held: u32, added: u32) -> Option<u32> {
    held.checked_add(added)
        .filter(|&total| total <= kind_limit(item))
}

/// Entries that adding `added` units appends:
/// a stack needs one only while none exists, individual copies need one each.
pub fn new_entry_count(stacks: bool, held: u32, added: u32) -> u32 {
    if stacks { u32::from(held == 0) } else { added }
}

/// The key counter after adding `added` units, or `None` for a zero quantity,
/// a passed kind limit or exhausted keys.
///
/// This is the capacity preview. A deposit also checks the definition, see [`allows_copies`].
pub fn next_key_after_add(
    item: ItemKind,
    stacks: bool,
    held: u32,
    added: u32,
    next_key: u32,
) -> Option<u32> {
    if added == 0 {
        return None;
    }
    checked_total(item, held, added)?;
    next_key.checked_add(new_entry_count(stacks, held, added))
}

/// Whether a deposit keeps a uniquely transferable item down to its single copy.
pub fn allows_copies(item: &ItemDefinition, held: u32, added: u32) -> bool {
    !item.is_unique_transferable() || held.saturating_add(added) <= 1
}

/// Why an item cannot go in a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipRefusal {
    WrongSlot,
    Marksmanship,
    Strength,
    OffHandReserved,
}

impl EquipRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::WrongSlot => "This item cannot be equipped in that slot.",
            Self::Marksmanship => "Marksmanship is too low to equip this item.",
            Self::Strength => "Strength is too low to equip this item.",
            Self::OffHandReserved => "The main-hand weapon uses both hands.",
        }
    }
}

/// Whether `item` may be equipped in `slot` while `main_hand` is held.
pub fn check_equip(
    item: &ItemDefinition,
    slot: EquipmentSlot,
    strength: u8,
    marksmanship: u8,
    main_hand: Option<&ItemDefinition>,
) -> Result<(), EquipRefusal> {
    if !item.fits_slot(slot) {
        return Err(EquipRefusal::WrongSlot);
    }
    if !item.meets_requirements(strength, marksmanship) {
        let short_marksmanship = item
            .ranged_minimum()
            .is_some_and(|minimum| marksmanship < minimum);
        return Err(if short_marksmanship {
            EquipRefusal::Marksmanship
        } else {
            EquipRefusal::Strength
        });
    }
    if slot == EquipmentSlot::OffHand && main_hand.is_some_and(ItemDefinition::reserves_off_hand) {
        return Err(EquipRefusal::OffHandReserved);
    }
    Ok(())
}
