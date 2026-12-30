//! Atomic transfers of rewards from a corpse to the player.

use crate::{
    content::Items,
    interaction::CorpseLoot,
    inventory::{Inventory, Pickup, UniqueTransferError, transfer_unique_item_from_corpse_stacks},
    quest::QuestJournal,
    trading::Scrip,
};

/// A snapshot of a reward row shown for one corpse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LootSelection {
    Stack {
        index: usize,
        expected: Pickup,
        stack_count: usize,
    },
    Scrip {
        expected: u64,
    },
}

impl LootSelection {
    /// Capture a stack and the corpse's current stack count.
    pub fn stack(corpse: &CorpseLoot, index: usize) -> Option<Self> {
        let expected = *corpse.stacks.get(index)?;
        Some(Self::Stack {
            index,
            expected,
            stack_count: corpse.stacks.len(),
        })
    }
}

/// Why a corpse reward could not be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LootError {
    StaleSelection,
    InvalidReward,
    BagRejected,
    MissingJournal,
    UniqueTransfer(UniqueTransferError),
    ScripOverflow,
}

/// The post-transaction state needed by the loot screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootTaken {
    pub emptied: bool,
}

/// Move one selected reward from a corpse to the player.
///
/// Selection and reward validation happen before mutation. A refusal
/// leaves the corpse, player inventory, scrip balance, and issuance
/// journal unchanged.
pub fn take_corpse_loot(
    selection: LootSelection,
    items: &Items,
    corpse: &mut CorpseLoot,
    inventory: &mut Inventory,
    scrip: &mut Scrip,
    journal: Option<&mut QuestJournal>,
) -> Result<LootTaken, LootError> {
    match selection {
        LootSelection::Stack {
            index,
            expected,
            stack_count,
        } => {
            if stack_count != corpse.stacks.len()
                || corpse
                    .stacks
                    .get(index)
                    .is_none_or(|stack| *stack != expected)
            {
                return Err(LootError::StaleSelection);
            }
            if expected.quantity == 0 || items.require(expected.item).is_err() {
                return Err(LootError::InvalidReward);
            }

            if items[expected.item].is_unique_transferable() {
                if expected.quantity != 1
                    || corpse
                        .stacks
                        .iter()
                        .filter(|stack| stack.item == expected.item)
                        .count()
                        != 1
                {
                    return Err(LootError::UniqueTransfer(
                        UniqueTransferError::HolderHasNoCopy,
                    ));
                }
                let journal = journal.ok_or(LootError::MissingJournal)?;
                transfer_unique_item_from_corpse_stacks(
                    expected.item,
                    items,
                    journal,
                    &mut corpse.stacks,
                    inventory,
                )
                .map_err(LootError::UniqueTransfer)?;
            } else if inventory.add(expected.item, expected.quantity, items) {
                corpse.stacks.remove(index);
            } else {
                return Err(LootError::BagRejected);
            }
        }
        LootSelection::Scrip { expected } => {
            if expected != corpse.scrip {
                return Err(LootError::StaleSelection);
            }
            if expected == 0 {
                return Err(LootError::InvalidReward);
            }
            let updated = scrip
                .0
                .checked_add(expected)
                .ok_or(LootError::ScripOverflow)?;
            scrip.0 = updated;
            corpse.scrip = 0;
        }
    }

    Ok(LootTaken {
        emptied: corpse.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{ItemKind, test_items},
        inventory::Pickup,
        quest::test_journal,
        world::AreaId,
    };

    fn make_corpse(stacks: Vec<Pickup>, scrip: u64) -> CorpseLoot {
        CorpseLoot {
            stacks,
            scrip,
            area: AreaId::NivalisBasin,
        }
    }

    #[test]
    fn mixed_rewards_can_be_taken_in_either_order() {
        const STARTING_SCRIP: u64 = 7;
        const REWARD_SCRIP: u64 = 19;
        let items = test_items();

        for stack_first in [true, false] {
            let mut corpse = make_corpse(
                vec![Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 2,
                }],
                REWARD_SCRIP,
            );
            let mut inventory = Inventory::default();
            let mut scrip = Scrip(STARTING_SCRIP);
            let mut journal = test_journal();
            let stack_selection = LootSelection::stack(&corpse, 0).expect("the stack exists");
            let scrip_selection = LootSelection::Scrip {
                expected: corpse.scrip,
            };
            let selections = if stack_first {
                [stack_selection, scrip_selection]
            } else {
                [scrip_selection, stack_selection]
            };

            let first = take_corpse_loot(
                selections[0],
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            )
            .expect("the first mixed reward transfers");
            assert!(!first.emptied);
            assert_eq!(
                inventory.count(ItemKind::WormMeat),
                if stack_first { 2 } else { 0 }
            );
            assert_eq!(
                scrip.get(),
                STARTING_SCRIP + if stack_first { 0 } else { REWARD_SCRIP }
            );
            assert_eq!(
                corpse.stacks,
                if stack_first {
                    Vec::new()
                } else {
                    vec![Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 2,
                    }]
                }
            );
            assert_eq!(corpse.scrip, if stack_first { REWARD_SCRIP } else { 0 });

            let second = take_corpse_loot(
                selections[1],
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            )
            .expect("the second mixed reward transfers");
            assert!(second.emptied);
            assert_eq!(inventory.count(ItemKind::WormMeat), 2);
            assert_eq!(scrip.get(), STARTING_SCRIP + REWARD_SCRIP);
            assert!(corpse.stacks.is_empty());
            assert_eq!(corpse.scrip, 0);
        }
    }

    #[test]
    fn full_bag_rejection_is_atomic_and_the_same_selection_can_retry() {
        let items = test_items();
        let mut corpse = make_corpse(
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
            13,
        );
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::WormMeat, u32::MAX, items));
        let mut scrip = Scrip(5);
        let mut journal = test_journal();
        let selection = LootSelection::stack(&corpse, 0).expect("the stack exists");
        let corpse_before = (corpse.stacks.clone(), corpse.scrip);
        let inventory_before = inventory.clone();

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::BagRejected)
        );
        assert_eq!((corpse.stacks.clone(), corpse.scrip), corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(scrip, Scrip(5));
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        assert!(inventory.remove(ItemKind::WormMeat, u32::MAX));
        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: false })
        );
        assert_eq!(inventory.count(ItemKind::WormMeat), 1);
        assert_eq!(corpse.stacks, Vec::new());
        assert_eq!(corpse.scrip, 13);
        assert_eq!(scrip, Scrip(5));
    }

    #[test]
    fn scrip_ignores_a_full_bag_and_overflow_is_atomic() {
        let items = test_items();
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::WormMeat, u32::MAX, items));
        let inventory_before = inventory.clone();
        let mut scrip = Scrip(40);
        let mut journal = test_journal();
        let mut corpse = make_corpse(
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
            15,
        );

        assert_eq!(
            take_corpse_loot(
                LootSelection::Scrip { expected: 15 },
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: false })
        );
        assert_eq!(scrip, Scrip(55));
        assert_eq!(inventory, inventory_before);
        assert_eq!(corpse.scrip, 0);
        assert_eq!(
            corpse.stacks,
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }]
        );

        let mut overflow_corpse = make_corpse(Vec::new(), 15);
        scrip = Scrip(u64::MAX - 5);
        let scrip_before = scrip;
        assert_eq!(
            take_corpse_loot(
                LootSelection::Scrip { expected: 15 },
                items,
                &mut overflow_corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::ScripOverflow)
        );
        assert_eq!(overflow_corpse.scrip, 15);
        assert!(overflow_corpse.stacks.is_empty());
        assert_eq!(scrip, scrip_before);
        assert_eq!(inventory, inventory_before);
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
    }

    #[test]
    fn stale_identical_stack_replay_cannot_take_the_next_copy() {
        let items = test_items();
        let mut corpse = make_corpse(
            vec![
                Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 1,
                },
                Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 1,
                },
            ],
            9,
        );
        let mut inventory = Inventory::default();
        let mut scrip = Scrip(4);
        let mut journal = test_journal();
        let selection = LootSelection::stack(&corpse, 0).expect("the stack exists");

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: false })
        );
        let corpse_before = (corpse.stacks.clone(), corpse.scrip);
        let inventory_before = inventory.clone();
        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::StaleSelection)
        );
        assert_eq!((corpse.stacks.clone(), corpse.scrip), corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(inventory.count(ItemKind::WormMeat), 1);
        assert_eq!(scrip, Scrip(4));
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
    }

    #[test]
    fn invalid_rewards_leave_corpse_and_player_unchanged() {
        let items = test_items();
        let unknown = ItemKind::parse("unlisted_loot").expect("the content ID parses");
        let mut inventory = Inventory::default();
        let mut scrip = Scrip(2);
        let mut journal = test_journal();

        for reward in [
            Pickup {
                item: unknown,
                quantity: 1,
            },
            Pickup {
                item: ItemKind::WormMeat,
                quantity: 0,
            },
        ] {
            let mut corpse = make_corpse(vec![reward], 8);
            let corpse_before = (corpse.stacks.clone(), corpse.scrip);
            let inventory_before = inventory.clone();
            let selection = LootSelection::stack(&corpse, 0).expect("the stack exists");
            assert_eq!(
                take_corpse_loot(
                    selection,
                    items,
                    &mut corpse,
                    &mut inventory,
                    &mut scrip,
                    Some(&mut journal),
                ),
                Err(LootError::InvalidReward)
            );
            assert_eq!((corpse.stacks.clone(), corpse.scrip), corpse_before);
            assert_eq!(inventory, inventory_before);
            assert_eq!(scrip, Scrip(2));
            assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
        }

        for (balance, expected, error) in [
            (0, 0, LootError::InvalidReward),
            (8, 7, LootError::StaleSelection),
        ] {
            let mut corpse = make_corpse(Vec::new(), balance);
            let corpse_before = corpse.scrip;
            let inventory_before = inventory.clone();
            assert_eq!(
                take_corpse_loot(
                    LootSelection::Scrip { expected },
                    items,
                    &mut corpse,
                    &mut inventory,
                    &mut scrip,
                    Some(&mut journal),
                ),
                Err(error)
            );
            assert_eq!(corpse.scrip, corpse_before);
            assert_eq!(inventory, inventory_before);
            assert_eq!(scrip, Scrip(2));
            assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
        }
    }

    #[test]
    fn unique_loot_requires_a_journal_records_issuance_and_propagates_issuance_errors() {
        let items = test_items();
        let mut corpse = make_corpse(
            vec![Pickup {
                item: ItemKind::CellarKey,
                quantity: 1,
            }],
            0,
        );
        let mut inventory = Inventory::default();
        let mut scrip = Scrip(3);
        let mut journal = test_journal();
        let inventory_before = inventory.clone();

        for stacks in [
            vec![Pickup {
                item: ItemKind::CellarKey,
                quantity: 2,
            }],
            vec![
                Pickup {
                    item: ItemKind::CellarKey,
                    quantity: 1,
                },
                Pickup {
                    item: ItemKind::CellarKey,
                    quantity: 1,
                },
            ],
        ] {
            let mut malformed_corpse = make_corpse(stacks, 0);
            let selection =
                LootSelection::stack(&malformed_corpse, 0).expect("the unique stack exists");
            let corpse_before = malformed_corpse.stacks.clone();
            assert_eq!(
                take_corpse_loot(
                    selection,
                    items,
                    &mut malformed_corpse,
                    &mut inventory,
                    &mut scrip,
                    Some(&mut journal),
                ),
                Err(LootError::UniqueTransfer(
                    UniqueTransferError::HolderHasNoCopy
                ))
            );
            assert_eq!(malformed_corpse.stacks, corpse_before);
            assert_eq!(inventory, inventory_before);
            assert_eq!(scrip, Scrip(3));
            assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
        }

        let selection = LootSelection::stack(&corpse, 0).expect("the unique stack exists");
        let corpse_before = corpse.stacks.clone();
        let inventory_before = inventory.clone();

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                None
            ),
            Err(LootError::MissingJournal)
        );
        assert_eq!(corpse.stacks, corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(scrip, Scrip(3));
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: true })
        );
        assert!(corpse.stacks.is_empty());
        assert_eq!(inventory.count(ItemKind::CellarKey), 1);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));

        corpse.stacks.push(Pickup {
            item: ItemKind::CellarKey,
            quantity: 1,
        });
        let selection = LootSelection::stack(&corpse, 0).expect("the reappeared stack exists");
        let corpse_before = corpse.stacks.clone();
        let inventory_before = inventory.clone();
        let scrip_before = scrip;
        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::UniqueTransfer(
                UniqueTransferError::AlreadyIssued
            ))
        );
        assert_eq!(corpse.stacks, corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(scrip, scrip_before);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));
    }
}
