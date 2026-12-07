use std::collections::BTreeMap;

use bevy::prelude::*;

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
pub(crate) struct InventoryKey(pub(crate) u32);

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
pub(crate) struct InventoryEntry<I = ItemKind> {
    pub(crate) key: InventoryKey,
    pub(crate) item: I,
    pub(crate) contents: EntryContents,
}

impl<I> InventoryEntry<I> {
    pub(crate) fn quantity(&self) -> u32 {
        match self.contents {
            EntryContents::Stack { quantity } => quantity,
            EntryContents::Individual { .. } => 1,
        }
    }

    pub(crate) fn loaded(&self) -> bool {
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
    pub(crate) entries: Vec<InventoryEntry<I>>,
    pub(crate) next_key: u32,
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
    pub(crate) fn entries(&self) -> impl Iterator<Item = &InventoryEntry> {
        self.entries.iter()
    }

    fn index_of(&self, key: InventoryKey) -> Option<usize> {
        self.entries
            .binary_search_by_key(&key, |entry| entry.key)
            .ok()
    }

    pub(crate) fn entry(&self, key: InventoryKey) -> Option<&InventoryEntry> {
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
            let Some(quantity) = total.checked_add(entry.quantity()) else {
                return false;
            };
            if quantity > Self::kind_limit(entry.item) {
                return false;
            }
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
    pub(crate) fn kind_limit(item: ItemKind) -> u32 {
        if item == ItemKind::BeaconCore {
            1
        } else {
            u32::MAX
        }
    }

    pub fn loaded_count(&self, item: ItemKind) -> u32 {
        self.entries_of(item)
            .map(|entry| u32::from(entry.loaded()))
            .sum()
    }

    fn entries_of(&self, item: ItemKind) -> impl Iterator<Item = &InventoryEntry> {
        self.entries().filter(move |entry| entry.item == item)
    }

    /// Switch the first eligible copy's chamber state without changing its key.
    pub(crate) fn set_one_loaded(&mut self, item: ItemKind, loaded: bool, items: &Items) {
        assert!(
            items[item].ranged().is_some(),
            "only ranged weapons have chambers"
        );
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.item == item && entry.loaded() != loaded)
            .expect("a copy with the opposite chamber state must exist");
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
        let count = self.count(item);
        if quantity == 0 || quantity > Self::kind_limit(item) - count {
            return None;
        }
        let new_entries = if stacks {
            u32::from(count == 0)
        } else {
            quantity
        };
        self.next_key.checked_add(new_entries)
    }

    /// Store `quantity` units, `loaded` of which are loaded ranged copies.
    pub(crate) fn deposit(
        &mut self,
        item: ItemKind,
        quantity: u32,
        loaded: u32,
        items: &Items,
    ) -> bool {
        if items.require(item).is_err()
            || loaded > quantity
            || (loaded != 0 && items[item].ranged().is_none())
        {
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
    pub(crate) fn take_entry(
        &mut self,
        key: InventoryKey,
        quantity: u32,
    ) -> Option<InventoryEntry> {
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
    pub(crate) fn transfer_entry(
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
        let first = self.entries_of(item).next()?;
        if matches!(first.contents, EntryContents::Stack { .. }) {
            self.take_entry(first.key, quantity)?;
            return Some(0);
        }
        if quantity == 0 || quantity > self.count(item) {
            return None;
        }
        let loaded = self.loaded_count(item).min(quantity);
        let (mut loaded_left, mut empty_left) = (loaded, quantity - loaded);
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
        Some(loaded)
    }

    /// Remove the first copy with the requested chamber state.
    pub(crate) fn take_copy(&mut self, item: ItemKind, loaded: bool) -> Option<u32> {
        let key = self
            .entries_of(item)
            .find(|entry| entry.loaded() == loaded)?
            .key;
        self.take_entry(key, 1)
            .map(|entry| u32::from(entry.loaded()))
    }

    pub(crate) fn remove(&mut self, item: ItemKind, quantity: u32) -> bool {
        self.take(item, quantity).is_some()
    }

    pub(crate) fn transfer_to(
        &mut self,
        destination: &mut Self,
        item: ItemKind,
        quantity: u32,
    ) -> bool {
        let Some(first) = self.entries_of(item).next() else {
            return false;
        };
        if matches!(first.contents, EntryContents::Stack { .. }) {
            return self.transfer_entry(destination, first.key, quantity);
        }
        if quantity == 1 {
            let key = self
                .entries_of(item)
                .find(|entry| entry.loaded())
                .map_or(first.key, |entry| entry.key);
            return self.transfer_entry(destination, key, 1);
        }
        let loaded = self.loaded_count(item).min(quantity);
        if quantity > self.count(item) || !destination.insert(item, quantity, loaded, false) {
            return false;
        }
        self.take(item, quantity)
            .expect("the source quantity was validated");
        true
    }
}
