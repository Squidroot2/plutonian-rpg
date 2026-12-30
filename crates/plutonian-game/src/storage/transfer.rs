use crate::{
    content::Items,
    inventory::{Inventory, InventoryKey, ItemKind},
    storage::{ChestId, WeaponRackStorage},
};
use bevy::prelude::{Entity, Event};

/// Choose whether a chest operation moves one unit or a counted stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferAmount {
    One,
    Stack,
}

/// Move the selected entry between a backpack and a chest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChestMove {
    /// Move from the backpack into the chosen chest.
    Deposit {
        key: InventoryKey,
        item: ItemKind,
        amount: TransferAmount,
    },
    /// Move from the chosen chest into the backpack.
    Withdraw {
        key: InventoryKey,
        item: ItemKind,
        amount: TransferAmount,
    },
}

/// Move exactly one weapon between a backpack and the weapon rack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RackMove {
    /// Move a selected backpack entry into the first free rack slot.
    Deposit { key: InventoryKey, item: ItemKind },
    /// Retrieve a weapon only if the selected rack slot still matches.
    Withdraw {
        slot: usize,
        item: ItemKind,
        loaded: bool,
    },
}

/// A storage operation refused to mutate its source or destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// The selected key, item, or rack slot no longer matches its source.
    StaleSource,
    /// A whole-stack operation was requested for an individual entry.
    InvalidStackOperation,
    /// A rack deposit selected an item that is not a catalogued weapon.
    NotWeapon,
    /// No rack slot is free for the selected weapon.
    RackFull,
    /// The destination inventory rejected the transfer.
    DestinationRejected,
}

/// The live chest or rack associated with an open storage screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageDestination {
    Chest { entity: Entity, id: ChestId },
    Rack { entity: Entity },
}

impl StorageDestination {
    pub fn title(self) -> &'static str {
        match self {
            Self::Chest { id, .. } => id.name(),
            Self::Rack { .. } => crate::storage::RACK_NAME,
        }
    }
}

/// A keyed request to transfer an item through the active storage screen.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageTransfer {
    Chest {
        entity: Entity,
        id: ChestId,
        operation: ChestMove,
    },
    Rack {
        entity: Entity,
        operation: RackMove,
    },
}

impl StorageTransfer {
    pub fn destination(self) -> StorageDestination {
        match self {
            Self::Chest { entity, id, .. } => StorageDestination::Chest { entity, id },
            Self::Rack { entity, .. } => StorageDestination::Rack { entity },
        }
    }
}

/// The typed outcome of an active storage transfer attempt.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageTransferResolved {
    pub request: StorageTransfer,
    pub result: Result<(), StorageError>,
}

/// Transfer an entry between the backpack and a chosen chest.
pub(crate) fn transfer_chest(
    movement: ChestMove,
    chest: &mut Inventory,
    backpack: &mut Inventory,
) -> Result<(), StorageError> {
    let (key, item, amount, source, destination) = match movement {
        ChestMove::Deposit { key, item, amount } => (key, item, amount, backpack, chest),
        ChestMove::Withdraw { key, item, amount } => (key, item, amount, chest, backpack),
    };
    let quantity = {
        let entry = source
            .entry(key)
            .filter(|entry| entry.item == item)
            .ok_or(StorageError::StaleSource)?;
        match amount {
            TransferAmount::One => 1,
            TransferAmount::Stack if entry.is_stack() => entry.quantity(),
            TransferAmount::Stack => return Err(StorageError::InvalidStackOperation),
        }
    };

    if source.transfer_entry(destination, key, quantity) {
        Ok(())
    } else {
        Err(StorageError::DestinationRejected)
    }
}

/// Transfer one selected weapon between the backpack and the rack.
pub(crate) fn transfer_rack(
    movement: RackMove,
    items: &Items,
    rack: &mut WeaponRackStorage,
    backpack: &mut Inventory,
) -> Result<(), StorageError> {
    match movement {
        RackMove::Deposit { key, item } => {
            let entry = backpack
                .entry(key)
                .filter(|entry| entry.item == item)
                .ok_or(StorageError::StaleSource)?;
            if items.require(item).is_err() || items[item].weapon().is_none() {
                return Err(StorageError::NotWeapon);
            }
            let loaded = entry.loaded();
            if !rack.deposit(item, loaded) {
                return Err(StorageError::RackFull);
            }
            backpack
                .take_entry(key, 1)
                .expect("the selected backpack entry was validated");
            Ok(())
        }
        RackMove::Withdraw { slot, item, loaded } => {
            if rack.get(slot) != Some((item, loaded)) {
                return Err(StorageError::StaleSource);
            }
            if !backpack.deposit(item, 1, u32::from(loaded), items) {
                return Err(StorageError::DestinationRejected);
            }
            rack.withdraw(slot)
                .expect("the selected rack slot was validated");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;

    #[test]
    fn unique_items_store_in_and_retrieve_from_chests() {
        let mut chest = Inventory::default();
        let mut backpack = Inventory::default();
        assert!(backpack.add(ItemKind::CellarKey, 1, test_items()));
        let key = backpack
            .entries_of(ItemKind::CellarKey)
            .next()
            .expect("carried key")
            .key;
        assert_eq!(
            transfer_chest(
                ChestMove::Deposit {
                    key,
                    item: ItemKind::CellarKey,
                    amount: TransferAmount::One,
                },
                &mut chest,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(backpack.count(ItemKind::CellarKey), 0);
        assert_eq!(chest.count(ItemKind::CellarKey), 1);

        let chest_key = chest
            .entries_of(ItemKind::CellarKey)
            .next()
            .expect("stored key")
            .key;
        assert_eq!(
            transfer_chest(
                ChestMove::Withdraw {
                    key: chest_key,
                    item: ItemKind::CellarKey,
                    amount: TransferAmount::One,
                },
                &mut chest,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(backpack.count(ItemKind::CellarKey), 1);
        assert_eq!(chest.count(ItemKind::CellarKey), 0);
    }

    #[test]
    fn chest_one_and_stack_moves_merge_and_retrieve_by_receiving_key() {
        let mut chest = Inventory::default();
        let mut backpack = Inventory::default();
        assert!(chest.add(ItemKind::Battery, 1, test_items()));
        assert!(backpack.add(ItemKind::Mycelium, 4, test_items()));
        let backpack_key = backpack
            .entries_of(ItemKind::Mycelium)
            .next()
            .expect("backpack stack")
            .key;

        assert_eq!(
            transfer_chest(
                ChestMove::Deposit {
                    key: backpack_key,
                    item: ItemKind::Mycelium,
                    amount: TransferAmount::One,
                },
                &mut chest,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(
            backpack.entry(backpack_key).map(|entry| entry.quantity()),
            Some(3)
        );
        assert_eq!(chest.count(ItemKind::Mycelium), 1);
        let chest_key = chest
            .entries_of(ItemKind::Mycelium)
            .next()
            .expect("received stack")
            .key;
        assert_ne!(backpack_key, chest_key);

        assert_eq!(
            transfer_chest(
                ChestMove::Deposit {
                    key: backpack_key,
                    item: ItemKind::Mycelium,
                    amount: TransferAmount::Stack,
                },
                &mut chest,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(backpack.count(ItemKind::Mycelium), 0);
        assert_eq!(chest.count(ItemKind::Mycelium), 4);
        assert_eq!(
            chest.entry(chest_key).map(|entry| entry.quantity()),
            Some(4),
            "the chest keeps its key while merging the stack"
        );
        assert!(backpack.add(ItemKind::Mycelium, 2, test_items()));
        let receiving_key = backpack
            .entries_of(ItemKind::Mycelium)
            .next()
            .expect("receiving stack")
            .key;

        assert_eq!(
            transfer_chest(
                ChestMove::Withdraw {
                    key: chest_key,
                    item: ItemKind::Mycelium,
                    amount: TransferAmount::Stack,
                },
                &mut chest,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(chest.count(ItemKind::Mycelium), 0);
        assert_eq!(
            backpack.entry(receiving_key).map(|entry| entry.quantity()),
            Some(6),
            "retrieval merges into the backpack's receiving stack key"
        );
    }

    #[test]
    fn rack_moves_the_selected_pistol_in_both_directions() {
        let mut rack = WeaponRackStorage::default();
        let mut backpack = Inventory::default();
        let item = ItemKind::ScatterPistol;
        assert!(backpack.deposit(item, 2, 1, test_items()));
        let loaded = backpack.entries_of(item).next().expect("loaded pistol").key;
        let empty = backpack.entries_of(item).last().expect("empty pistol").key;
        for (key, expected_loaded) in [(empty, false), (loaded, true)] {
            assert_eq!(
                transfer_rack(
                    RackMove::Deposit { key, item },
                    test_items(),
                    &mut rack,
                    &mut backpack,
                ),
                Ok(())
            );
            assert!(backpack.entry(key).is_none());
            assert_eq!(
                rack.get(if expected_loaded { 1 } else { 0 }),
                Some((item, expected_loaded))
            );
        }
        assert_eq!(rack.get(0), Some((item, false)));
        assert_eq!(rack.get(1), Some((item, true)));

        assert_eq!(
            transfer_rack(
                RackMove::Withdraw {
                    slot: 0,
                    item,
                    loaded: false,
                },
                test_items(),
                &mut rack,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(rack.get(0), None);
        assert_eq!(rack.get(1), Some((item, true)));
        let empty_entry = backpack
            .entries_of(item)
            .next()
            .expect("withdrawn empty pistol");
        assert!(!empty_entry.loaded());

        assert_eq!(
            transfer_rack(
                RackMove::Withdraw {
                    slot: 1,
                    item,
                    loaded: true,
                },
                test_items(),
                &mut rack,
                &mut backpack,
            ),
            Ok(())
        );
        assert_eq!(rack.get(1), None);
        assert_eq!(backpack.count(item), 2);
        assert_eq!(backpack.loaded_count(item), 1);
        assert!(backpack.entries_of(item).any(|entry| entry.loaded()));
    }

    #[derive(Clone, Copy, Debug)]
    enum FailedMove {
        Chest(ChestMove),
        Rack(RackMove),
    }

    #[derive(Clone, Copy, Debug)]
    enum FailureCase {
        StaleChestKey,
        StaleChestItem,
        StackOnIndividual,
        StaleRackItem,
        StaleRackSlot,
        StaleRackLoadedFlag,
        NonWeapon,
        FullRack,
        ChestDestinationRefusal,
        RackDestinationRefusal,
    }

    #[test]
    fn refused_moves_report_their_reason_without_changing_either_side() {
        let cases = [
            FailureCase::StaleChestKey,
            FailureCase::StaleChestItem,
            FailureCase::StackOnIndividual,
            FailureCase::StaleRackItem,
            FailureCase::StaleRackSlot,
            FailureCase::StaleRackLoadedFlag,
            FailureCase::NonWeapon,
            FailureCase::FullRack,
            FailureCase::ChestDestinationRefusal,
            FailureCase::RackDestinationRefusal,
        ];

        for case in cases {
            let mut chest = Inventory::default();
            let mut backpack = Inventory::default();
            let mut rack = WeaponRackStorage::default();
            let (movement, expected) = match case {
                FailureCase::StaleChestKey => {
                    assert!(backpack.add(ItemKind::Battery, 1, test_items()));
                    (
                        FailedMove::Chest(ChestMove::Deposit {
                            key: InventoryKey(u32::MAX),
                            item: ItemKind::Battery,
                            amount: TransferAmount::One,
                        }),
                        StorageError::StaleSource,
                    )
                }
                FailureCase::StaleChestItem => {
                    assert!(backpack.add(ItemKind::Battery, 1, test_items()));
                    let key = backpack.entries().next().expect("battery").key;
                    (
                        FailedMove::Chest(ChestMove::Deposit {
                            key,
                            item: ItemKind::Scrap,
                            amount: TransferAmount::One,
                        }),
                        StorageError::StaleSource,
                    )
                }
                FailureCase::StackOnIndividual => {
                    assert!(backpack.add(ItemKind::ScatterPistol, 1, test_items()));
                    let key = backpack.entries().next().expect("pistol").key;
                    (
                        FailedMove::Chest(ChestMove::Deposit {
                            key,
                            item: ItemKind::ScatterPistol,
                            amount: TransferAmount::Stack,
                        }),
                        StorageError::InvalidStackOperation,
                    )
                }
                FailureCase::StaleRackItem => {
                    assert!(rack.deposit(ItemKind::FieldSpear, false));
                    (
                        FailedMove::Rack(RackMove::Withdraw {
                            slot: 0,
                            item: ItemKind::Trident,
                            loaded: false,
                        }),
                        StorageError::StaleSource,
                    )
                }
                FailureCase::StaleRackSlot => (
                    FailedMove::Rack(RackMove::Withdraw {
                        slot: 2,
                        item: ItemKind::FieldSpear,
                        loaded: false,
                    }),
                    StorageError::StaleSource,
                ),
                FailureCase::StaleRackLoadedFlag => {
                    assert!(rack.deposit(ItemKind::MethaneMusket, true));
                    (
                        FailedMove::Rack(RackMove::Withdraw {
                            slot: 0,
                            item: ItemKind::MethaneMusket,
                            loaded: false,
                        }),
                        StorageError::StaleSource,
                    )
                }
                FailureCase::NonWeapon => {
                    assert!(backpack.add(ItemKind::Battery, 1, test_items()));
                    let key = backpack.entries().next().expect("battery").key;
                    (
                        FailedMove::Rack(RackMove::Deposit {
                            key,
                            item: ItemKind::Battery,
                        }),
                        StorageError::NotWeapon,
                    )
                }
                FailureCase::FullRack => {
                    assert!(backpack.add(ItemKind::Shortsword, 1, test_items()));
                    let key = backpack.entries().next().expect("shortsword").key;
                    assert!(rack.deposit(ItemKind::FieldSpear, false));
                    assert!(rack.deposit(ItemKind::Trident, false));
                    (
                        FailedMove::Rack(RackMove::Deposit {
                            key,
                            item: ItemKind::Shortsword,
                        }),
                        StorageError::RackFull,
                    )
                }
                FailureCase::ChestDestinationRefusal => {
                    assert!(backpack.add(ItemKind::Battery, 1, test_items()));
                    let key = backpack.entries().next().expect("battery").key;
                    chest.next_key = u32::MAX;
                    (
                        FailedMove::Chest(ChestMove::Deposit {
                            key,
                            item: ItemKind::Battery,
                            amount: TransferAmount::One,
                        }),
                        StorageError::DestinationRejected,
                    )
                }
                FailureCase::RackDestinationRefusal => {
                    assert!(rack.deposit(ItemKind::MethaneMusket, true));
                    backpack.next_key = u32::MAX;
                    (
                        FailedMove::Rack(RackMove::Withdraw {
                            slot: 0,
                            item: ItemKind::MethaneMusket,
                            loaded: true,
                        }),
                        StorageError::DestinationRejected,
                    )
                }
            };
            let chest_before = chest.clone();
            let backpack_before = backpack.clone();
            let rack_before = rack.clone();

            let result = match movement {
                FailedMove::Chest(movement) => transfer_chest(movement, &mut chest, &mut backpack),
                FailedMove::Rack(movement) => {
                    transfer_rack(movement, test_items(), &mut rack, &mut backpack)
                }
            };
            assert_eq!(result, Err(expected), "{case:?}");
            assert_eq!(chest, chest_before, "chest changed for {case:?}");
            assert_eq!(backpack, backpack_before, "backpack changed for {case:?}");
            assert_eq!(rack, rack_before, "rack changed for {case:?}");
        }
    }
}
