//! The one transfer of a unique item's single copy from its current
//! holder to the player.
//!
//! An item whose catalog definition names an `initial_holder` exists
//! exactly once: it starts with that NPC, and gameplay transfers it
//! to the player exactly once, by handover, by corpse loot, or by a
//! console grant. Every path goes through this module so the same
//! ownership and uniqueness checks apply everywhere: the item must
//! be uniquely transferable, its copy must not have been issued yet,
//! the current holder must actually hold it, and the player's bag
//! must accept it. Checks all run before any mutation, so a failed
//! transfer leaves both inventories, the issuance record and quest
//! state unchanged, and a retry after making room succeeds once.
//!
//! Issuance (recorded in the journal) is distinct from holding: the
//! copy sits with the holder until the transfer, then with the
//! player, and the save layer keeps exactly one copy accounted for
//! at every checkpoint.

use crate::{
    content::{ItemKind, Items},
    inventory::{Inventory, Pickup},
    quest::QuestJournal,
};
use std::fmt;

/// Why a unique-item transfer did not happen. Every variant leaves
/// both inventories, issuance and quest state unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniqueTransferError {
    /// The item is not in the catalog.
    UnknownItem,
    /// The item names no initial holder, so gameplay never
    /// transfers a single copy of it.
    NotTransferable,
    /// The single copy has already been issued to the player, by
    /// whichever path got there first.
    AlreadyIssued,
    /// The current holder does not hold the single copy.
    HolderHasNoCopy,
    /// The player's bag cannot accept the copy right now.
    BagCannotHold,
}

impl fmt::Display for UniqueTransferError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::UnknownItem => "unknown item",
            Self::NotTransferable => "not a uniquely transferable item",
            Self::AlreadyIssued => "already issued",
            Self::HolderHasNoCopy => "the holder has no copy to transfer",
            Self::BagCannotHold => "the backpack cannot hold it",
        })
    }
}

impl std::error::Error for UniqueTransferError {}

/// Whether the single copy may be issued to `player` right now:
/// known, uniquely transferable, not yet issued, and the bag can
/// take it. The holder's copy is checked by the callers below.
fn check_issuable(
    item: ItemKind,
    items: &Items,
    journal: &QuestJournal,
    player: &Inventory,
) -> Result<(), UniqueTransferError> {
    if items.require(item).is_err() {
        return Err(UniqueTransferError::UnknownItem);
    }
    if !items[item].is_unique_transferable() {
        return Err(UniqueTransferError::NotTransferable);
    }
    if journal.is_unique_item_issued(item) {
        return Err(UniqueTransferError::AlreadyIssued);
    }
    if !player.can_add(item, 1, items) {
        return Err(UniqueTransferError::BagCannotHold);
    }
    Ok(())
}

/// Whether transferring the item from `holder`'s inventory to the
/// player's can succeed right now, without changing anything.
/// Dialogue effects check this against a projected player bag
/// before committing a whole outcome.
pub fn can_transfer_unique_item_from_inventory(
    item: ItemKind,
    items: &Items,
    journal: &QuestJournal,
    holder: &Inventory,
    player: &Inventory,
) -> Result<(), UniqueTransferError> {
    check_issuable(item, items, journal, player)?;
    if holder.count(item) != 1 {
        return Err(UniqueTransferError::HolderHasNoCopy);
    }
    Ok(())
}

/// Transfer the item's single copy from a living holder's inventory
/// to the player's, recording issuance. All checks run first; on
/// failure neither inventory nor the journal changes.
pub fn transfer_unique_item_from_inventory(
    item: ItemKind,
    items: &Items,
    journal: &mut QuestJournal,
    holder: &mut Inventory,
    player: &mut Inventory,
) -> Result<(), UniqueTransferError> {
    can_transfer_unique_item_from_inventory(item, items, journal, holder, player)?;
    assert!(
        holder.remove(item, 1),
        "checked holder carries the single copy"
    );
    assert!(player.add(item, 1, items), "checked bag accepts the copy");
    journal.record_unique_item_issued(item);
    Ok(())
}

/// Transfer the item's single copy from a dead holder's corpse
/// stacks to the player's, removing its stack and recording
/// issuance. All checks run first; on failure the stacks, the
/// player's bag and the journal are unchanged.
pub fn transfer_unique_item_from_corpse_stacks(
    item: ItemKind,
    items: &Items,
    journal: &mut QuestJournal,
    stacks: &mut Vec<Pickup>,
    player: &mut Inventory,
) -> Result<(), UniqueTransferError> {
    check_issuable(item, items, journal, player)?;
    let Some(index) = stacks
        .iter()
        .position(|stack| stack.item == item && stack.quantity == 1)
    else {
        return Err(UniqueTransferError::HolderHasNoCopy);
    };
    assert!(player.add(item, 1, items), "checked bag accepts the copy");
    stacks.remove(index);
    journal.record_unique_item_issued(item);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;

    fn holder_with(item: ItemKind, items: &Items) -> Inventory {
        let mut holder = Inventory::default();
        assert!(holder.add(item, 1, items), "holder takes {item}");
        holder
    }

    #[test]
    fn transfer_moves_the_single_copy_and_records_issuance_once() {
        let items = test_items();
        let mut journal = crate::quest::test_journal();
        let mut holder = holder_with(ItemKind::CellarKey, items);
        let mut player = Inventory::default();

        transfer_unique_item_from_inventory(
            ItemKind::CellarKey,
            items,
            &mut journal,
            &mut holder,
            &mut player,
        )
        .expect("the keeper hands over the key");
        assert_eq!(holder.count(ItemKind::CellarKey), 0);
        assert_eq!(player.count(ItemKind::CellarKey), 1);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));

        // A repeated request cannot issue a second copy, even if a
        // copy somehow reappears with the holder.
        assert!(holder.add(ItemKind::CellarKey, 1, items), "holder refilled");
        let holder_before = holder.clone();
        let player_before = player.clone();
        assert_eq!(
            transfer_unique_item_from_inventory(
                ItemKind::CellarKey,
                items,
                &mut journal,
                &mut holder,
                &mut player,
            ),
            Err(UniqueTransferError::AlreadyIssued)
        );
        assert_eq!(holder, holder_before, "the holder is unchanged");
        assert_eq!(player, player_before, "the player is unchanged");
    }

    #[test]
    fn failed_transfers_leave_everything_unchanged_and_retry_succeeds_once() {
        let items = test_items();
        let mut journal = crate::quest::test_journal();
        let mut holder = holder_with(ItemKind::CellarKey, items);

        // A bag that cannot accept anything: the transfer fails,
        // the holder keeps the copy, nothing is issued.
        let mut player = Inventory {
            next_key: u32::MAX,
            ..Default::default()
        };
        let holder_before = holder.clone();
        assert_eq!(
            transfer_unique_item_from_inventory(
                ItemKind::CellarKey,
                items,
                &mut journal,
                &mut holder,
                &mut player,
            ),
            Err(UniqueTransferError::BagCannotHold)
        );
        assert_eq!(holder, holder_before);
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        // Making room lets the retry succeed, exactly once.
        player.next_key = 1;
        transfer_unique_item_from_inventory(
            ItemKind::CellarKey,
            items,
            &mut journal,
            &mut holder,
            &mut player,
        )
        .expect("the retry succeeds once room exists");
        assert_eq!(player.count(ItemKind::CellarKey), 1);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));

        // A holder with no copy cannot transfer, issued or not:
        // an unissued run stays unissued, inventories unchanged.
        let mut journal = crate::quest::test_journal();
        let mut empty_holder = Inventory::default();
        let mut player = Inventory::default();
        assert_eq!(
            transfer_unique_item_from_inventory(
                ItemKind::CellarKey,
                items,
                &mut journal,
                &mut empty_holder,
                &mut player,
            ),
            Err(UniqueTransferError::HolderHasNoCopy)
        );
        assert_eq!(player, Inventory::default());
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        // An ordinary item is never uniquely transferable.
        let mut holder = holder_with(ItemKind::Scrap, items);
        assert_eq!(
            transfer_unique_item_from_inventory(
                ItemKind::Scrap,
                items,
                &mut journal,
                &mut holder,
                &mut player,
            ),
            Err(UniqueTransferError::NotTransferable)
        );
        assert_eq!(holder.count(ItemKind::Scrap), 1);
    }

    #[test]
    fn corpse_transfer_moves_the_stack_and_failed_capacity_keeps_it() {
        let items = test_items();
        let mut journal = crate::quest::test_journal();
        let key = Pickup {
            item: ItemKind::CellarKey,
            quantity: 1,
        };
        let scrap = Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        };
        let mut stacks = vec![key, scrap];

        let mut player = Inventory {
            next_key: u32::MAX,
            ..Default::default()
        };
        assert_eq!(
            transfer_unique_item_from_corpse_stacks(
                ItemKind::CellarKey,
                items,
                &mut journal,
                &mut stacks,
                &mut player,
            ),
            Err(UniqueTransferError::BagCannotHold)
        );
        assert_eq!(stacks, [key, scrap], "the corpse keeps its stacks");
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        player.next_key = 1;
        transfer_unique_item_from_corpse_stacks(
            ItemKind::CellarKey,
            items,
            &mut journal,
            &mut stacks,
            &mut player,
        )
        .expect("looting the corpse issues the key");
        assert_eq!(stacks, [scrap], "only the key stack leaves the corpse");
        assert_eq!(player.count(ItemKind::CellarKey), 1);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));

        // The stack is gone; a repeated request finds no copy.
        assert_eq!(
            transfer_unique_item_from_corpse_stacks(
                ItemKind::CellarKey,
                items,
                &mut journal,
                &mut stacks,
                &mut player,
            ),
            Err(UniqueTransferError::AlreadyIssued)
        );
    }

    #[test]
    fn a_second_configured_unique_key_transfers_the_same_way() {
        let vault_key = ItemKind::parse("vault_key").expect("vault key id parses");
        let items = test_items().with_test_unique_item(vault_key, crate::content::NpcId::Ilo, true);
        let mut journal = crate::quest::test_journal();
        let mut holder = holder_with(vault_key, &items);
        let mut player = Inventory::default();

        // The definition alone keeps the single copy single: an
        // inventory refuses a second copy however it is offered,
        // and the item rides in no ordinary stack anywhere.
        assert!(
            !holder.add(vault_key, 1, &items),
            "a second copy of a configured unique key is refused"
        );
        assert!(
            items
                .validate_stack(Pickup {
                    item: vault_key,
                    quantity: 1,
                })
                .is_err(),
            "a configured unique key is no ordinary stack"
        );

        transfer_unique_item_from_inventory(
            vault_key,
            &items,
            &mut journal,
            &mut holder,
            &mut player,
        )
        .expect("the second configured key transfers by the same operation");
        assert_eq!(holder.count(vault_key), 0);
        assert_eq!(player.count(vault_key), 1);
        assert!(journal.is_unique_item_issued(vault_key));
        assert!(
            !journal.is_unique_item_issued(ItemKind::CellarKey),
            "issuance is per item"
        );
        assert!(
            !player.add(vault_key, 1, &items),
            "the issued copy cannot be duplicated into the bag"
        );
    }
}
