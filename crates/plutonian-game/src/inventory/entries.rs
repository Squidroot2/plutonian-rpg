use std::collections::BTreeMap;

use bevy::prelude::*;

use plutonian_content::{allows_copies, checked_total, next_key_after_add};

use crate::content::{ItemKind, Items};

/// Identifies an entry within one container. Removed keys are never reused.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct InventoryKey(pub u32);

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub(crate) enum EntryContents {
    Stack { quantity: u32 },
    Individual { loaded: bool },
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct InventoryEntry<I = ItemKind> {
    pub key: InventoryKey,
    pub item: I,
    pub(crate) contents: EntryContents,
}

impl<I> InventoryEntry<I> {
    pub fn is_stack(&self) -> bool {
        matches!(self.contents, EntryContents::Stack { .. })
    }

    pub fn quantity(&self) -> u32 {
        match self.contents {
            EntryContents::Stack { quantity } => quantity,
            EntryContents::Individual { .. } => 1,
        }
    }

    pub fn loaded(&self) -> bool {
        matches!(self.contents, EntryContents::Individual { loaded: true })
    }
}

#[derive(
    Component,
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Inventory<I = ItemKind> {
    /// Acquisition order, with gaps for removed entries.
    pub entries: Vec<InventoryEntry<I>>,
    pub next_key: u32,
}

impl<I> Default for Inventory<I> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            next_key: 1,
        }
    }
}

impl Inventory {
    pub fn entries(&self) -> impl Iterator<Item = &InventoryEntry> {
        self.entries.iter()
    }

    fn index_of(&self, key: InventoryKey) -> Option<usize> {
        self.entries
            .binary_search_by_key(&key, |entry| entry.key)
            .ok()
    }

    pub fn entry(&self, key: InventoryKey) -> Option<&InventoryEntry> {
        self.index_of(key).map(|index| &self.entries[index])
    }

    /// Structural checks shared by the binary decoder and catalog-aware loading.
    pub(crate) fn valid_entries(&self) -> bool {
        let mut previous_key = 0;
        let mut totals = BTreeMap::<ItemKind, (u32, bool)>::new();
        for entry in self.entries() {
            if entry.key.0 <= previous_key || entry.quantity() == 0 {
                return false;
            }
            previous_key = entry.key.0;
            let counted = matches!(entry.contents, EntryContents::Stack { .. });
            let (total, was_counted) = totals.entry(entry.item).or_insert((0, counted));
            if *total != 0 && (counted || *was_counted) {
                return false;
            }
            let Some(quantity) = checked_total(entry.item, *total, entry.quantity()) else {
                return false;
            };
            *total = quantity;
        }
        self.next_key > previous_key
    }

    pub(crate) fn validate_catalog(&self, items: &Items) -> Result<(), String> {
        for entry in self.entries() {
            items.require(entry.item)?;
            let definition = &items[entry.item];
            if definition.stacks() != matches!(entry.contents, EntryContents::Stack { .. }) {
                return Err(format!(
                    "Invalid saved inventory entry shape for {}",
                    entry.item
                ));
            }
            if entry.loaded() && definition.ranged().is_none() {
                return Err(format!(
                    "Invalid saved inventory chamber state for {}",
                    entry.item
                ));
            }
        }
        Ok(())
    }

    pub fn count(&self, item: ItemKind) -> u32 {
        self.entries_of(item).map(InventoryEntry::quantity).sum()
    }

    /// Aggregate arithmetic/quest limit, independent of per-entry stackability.
    pub fn kind_limit(item: ItemKind) -> u32 {
        plutonian_content::kind_limit(item)
    }

    pub fn loaded_count(&self, item: ItemKind) -> u32 {
        self.entries_of(item)
            .map(|entry| u32::from(entry.loaded()))
            .sum()
    }

    pub fn entries_of(&self, item: ItemKind) -> impl Iterator<Item = &InventoryEntry> {
        self.entries().filter(move |entry| entry.item == item)
    }

    /// Change the chamber of an existing ranged entry without changing its key.
    pub fn set_loaded(&mut self, key: InventoryKey, loaded: bool, items: &Items) {
        let index = self.index_of(key).expect("the chamber entry was validated");
        let entry = &mut self.entries[index];
        assert!(
            items[entry.item].ranged().is_some() && !entry.is_stack(),
            "only individual ranged weapons have chambers"
        );
        entry.contents = EntryContents::Individual { loaded };
    }

    pub fn add(&mut self, item: ItemKind, quantity: u32, items: &Items) -> bool {
        self.deposit(item, quantity, 0, items)
    }

    pub(crate) fn can_add(&self, item: ItemKind, quantity: u32, items: &Items) -> bool {
        self.insertion_end(item, quantity, items[item].stacks())
            .is_some()
    }

    fn insertion_end(&self, item: ItemKind, quantity: u32, stacks: bool) -> Option<u32> {
        next_key_after_add(item, stacks, self.count(item), quantity, self.next_key)
    }

    /// Store `quantity` units, `loaded` of which are loaded ranged copies.
    pub fn deposit(&mut self, item: ItemKind, quantity: u32, loaded: u32, items: &Items) -> bool {
        if items.require(item).is_err()
            || loaded > quantity
            || (loaded != 0 && items[item].ranged().is_none())
        {
            return false;
        }
        // A uniquely transferable item's single copy is enforced by
        // its definition here, at the inventory owner every add
        // funnels through, not only by the hardcoded unique list.
        if !allows_copies(&items[item], self.count(item), quantity) {
            return false;
        }
        self.insert(item, quantity, loaded, items[item].stacks())
    }

    fn insert(&mut self, item: ItemKind, quantity: u32, loaded: u32, stacks: bool) -> bool {
        let Some(next_key) = self.insertion_end(item, quantity, stacks) else {
            return false;
        };
        if stacks && let Some(entry) = self.entries.iter_mut().find(|entry| entry.item == item) {
            entry.contents = EntryContents::Stack {
                quantity: entry.quantity() + quantity,
            };
            return true;
        }
        let Ok(reserve) = usize::try_from(next_key - self.next_key) else {
            return false;
        };
        if self.entries.try_reserve(reserve).is_err() {
            return false;
        }
        for key in self.next_key..next_key {
            let contents = if stacks {
                EntryContents::Stack { quantity }
            } else {
                EntryContents::Individual {
                    loaded: key - self.next_key < loaded,
                }
            };
            self.entries.push(InventoryEntry {
                key: InventoryKey(key),
                item,
                contents,
            });
        }
        self.next_key = next_key;
        true
    }

    /// Take from exactly this entry. A partially taken stack retains its key.
    pub fn take_entry(&mut self, key: InventoryKey, quantity: u32) -> Option<InventoryEntry> {
        let index = self.index_of(key)?;
        let mut taken = self.entries[index];
        let remaining = taken.quantity().checked_sub(quantity)?;
        if quantity == 0 {
            return None;
        }
        if remaining == 0 {
            self.entries.remove(index);
        } else {
            self.entries[index].contents = EntryContents::Stack {
                quantity: remaining,
            };
            taken.contents = EntryContents::Stack { quantity };
        }
        Some(taken)
    }

    /// Move only the selected entry. The destination assigns its own key,
    /// or retains its existing stack key when merging a counted entry.
    pub fn transfer_entry(
        &mut self,
        destination: &mut Self,
        key: InventoryKey,
        quantity: u32,
    ) -> bool {
        let Some(entry) = self.entry(key) else {
            return false;
        };
        if quantity > entry.quantity()
            || !destination.insert(
                entry.item,
                quantity,
                u32::from(entry.loaded()),
                matches!(entry.contents, EntryContents::Stack { .. }),
            )
        {
            return false;
        }
        self.take_entry(key, quantity)
            .expect("the selected entry and quantity were validated");
        true
    }

    /// Remove `quantity` units, taking loaded copies first and breaking ties by key.
    pub(crate) fn take(&mut self, item: ItemKind, quantity: u32) -> Option<u32> {
        self.take_with_loaded_priority(item, quantity, true)
    }

    /// Remove unloaded copies first, breaking ties by key.
    pub(crate) fn take_unloaded_first(&mut self, item: ItemKind, quantity: u32) -> Option<u32> {
        self.take_with_loaded_priority(item, quantity, false)
    }

    fn take_with_loaded_priority(
        &mut self,
        item: ItemKind,
        quantity: u32,
        loaded_first: bool,
    ) -> Option<u32> {
        let first = self.entries_of(item).next()?;
        if matches!(first.contents, EntryContents::Stack { .. }) {
            self.take_entry(first.key, quantity)?;
            return Some(0);
        }
        if quantity == 0 || quantity > self.count(item) {
            return None;
        }
        let loaded = self.loaded_count(item).min(quantity);
        let loaded_to_remove = if loaded_first {
            loaded
        } else {
            quantity.saturating_sub(self.count(item) - self.loaded_count(item))
        };
        let (mut loaded_left, mut empty_left) = (loaded_to_remove, quantity - loaded_to_remove);
        self.entries.retain(|entry| {
            if entry.item != item {
                return true;
            }
            let left = if entry.loaded() {
                &mut loaded_left
            } else {
                &mut empty_left
            };
            if *left == 0 {
                return true;
            }
            *left -= 1;
            false
        });
        Some(loaded_to_remove)
    }

    pub fn remove(&mut self, item: ItemKind, quantity: u32) -> bool {
        self.take(item, quantity).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{NpcId, test_items};

    /// Guards the live bag drifting from the decisions offline validation reads.
    #[test]
    fn deposits_agree_with_the_shared_inventory_constraints() {
        let vault_key = ItemKind::parse("vault_key").expect("vault key id parses");
        let items = test_items().with_test_unique_item(vault_key, NpcId::Ilo, true);
        let stack = ItemKind::Scrap;
        let single = ItemKind::Shortsword;
        let last = u32::MAX;
        // Item, units held, next key, units added, capacity preview, deposit.
        let rows = [
            (stack, 0, 1, 0, false, false),
            (stack, 0, 1, 3, true, true),
            (stack, 2, 2, 3, true, true),
            (stack, last, 2, 1, false, false),
            // A held stack needs no new key, a first one does.
            (stack, 2, last, 1, true, true),
            (stack, 0, last, 1, false, false),
            (single, 0, 1, 2, true, true),
            (single, 0, last - 1, 1, true, true),
            (single, 0, last - 1, 2, false, false),
            (ItemKind::BeaconCore, 1, 2, 1, false, false),
            (vault_key, 0, 1, 1, true, true),
            // Only the deposit reads the definition's single-copy rule.
            (vault_key, 1, 2, 1, true, false),
        ];
        for (item, held, next_key, added, previews, deposits) in rows {
            let case = format!("{item}: {held} held, key {next_key}, add {added}");
            let stacks = items[item].stacks();
            let mut bag = Inventory {
                next_key,
                ..default()
            };
            if held != 0 {
                let contents = if stacks {
                    EntryContents::Stack { quantity: held }
                } else {
                    EntryContents::Individual { loaded: false }
                };
                bag.entries.push(InventoryEntry {
                    key: InventoryKey(1),
                    item,
                    contents,
                });
            }
            let expected_key = next_key_after_add(item, stacks, held, added, next_key);
            assert_eq!(expected_key.is_some(), previews, "{case}");
            assert_eq!(bag.can_add(item, added, &items), previews, "{case}");
            assert_eq!(
                previews && allows_copies(&items[item], held, added),
                deposits,
                "{case}"
            );
            let before = bag.clone();
            assert_eq!(bag.add(item, added, &items), deposits, "{case}");
            if deposits {
                assert_eq!(Some(bag.next_key), expected_key, "{case}");
                assert_eq!(bag.count(item), held + added, "{case}");
            } else {
                assert_eq!(bag, before, "{case}");
            }
        }
    }
}
