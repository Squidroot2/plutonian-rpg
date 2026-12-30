//! What the player carries, wears, and stores: the runtime section,
//! its stored form, and the checks and repairs that need only the two.
use crate::{
    attributes::{AttributeId, AttributeRanks},
    content::{ItemKind, Items},
    equipment::{Equipment, EquipmentSlot},
    inventory::{EquippedConsumable, Inventory, InventoryEntry},
    lantern::LanternState,
    save::content_ids::{parse_item, string_item},
    storage::{ChestStorage, WeaponRackStorage},
    trading::Scrip,
};
use std::io;
use strum::VariantArray;

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredGear {
    pub(in crate::save) inventory: Inventory<String>,
    pub(in crate::save) equipment: Equipment<String>,
    pub(in crate::save) chests: ChestStorage<String>,
    pub(in crate::save) weapon_rack: WeaponRackStorage<String>,
    pub(in crate::save) scrip: Scrip,
    pub(in crate::save) equipped_consumable: Option<String>,
    pub(in crate::save) lantern: LanternState,
}

/// The gear half of a checkpoint, with the membership of [`StoredGear`].
#[derive(Clone)]
pub(crate) struct GearCheckpoint {
    pub(crate) inventory: Inventory,
    pub(crate) equipment: Equipment,
    pub(crate) chests: ChestStorage,
    pub(crate) weapon_rack: WeaponRackStorage,
    pub(crate) scrip: Scrip,
    pub(crate) equipped_consumable: Option<ItemKind>,
    pub(crate) lantern: LanternState,
}

impl GearCheckpoint {
    pub(in crate::save) fn capture(
        inventory: &Inventory,
        equipment: &Equipment,
        chests: &ChestStorage,
        weapon_rack: &WeaponRackStorage,
        scrip: Scrip,
        equipped_consumable: &EquippedConsumable,
        lantern: LanternState,
    ) -> Self {
        Self {
            inventory: inventory.clone(),
            equipment: equipment.clone(),
            chests: chests.clone(),
            weapon_rack: weapon_rack.clone(),
            scrip,
            equipped_consumable: equipped_consumable.kind(),
            lantern,
        }
    }

    pub(in crate::save) fn to_stored(&self) -> StoredGear {
        StoredGear {
            inventory: string_inventory(&self.inventory),
            equipment: Equipment {
                slots: self
                    .equipment
                    .slots
                    .iter()
                    .map(|(&slot, &id)| (slot, string_item(id)))
                    .collect(),
                loaded: self.equipment.loaded.clone(),
            },
            chests: ChestStorage(
                self.chests
                    .0
                    .iter()
                    .map(|(&chest, inventory)| (chest, string_inventory(inventory)))
                    .collect(),
            ),
            weapon_rack: WeaponRackStorage {
                slots: self.weapon_rack.slots.map(|slot| slot.map(string_item)),
                loaded: self.weapon_rack.loaded,
            },
            scrip: self.scrip,
            equipped_consumable: self.equipped_consumable.map(string_item),
            lantern: self.lantern,
        }
    }

    pub(in crate::save) fn from_stored(stored: StoredGear) -> io::Result<Self> {
        let StoredGear {
            inventory,
            equipment,
            chests,
            weapon_rack,
            scrip,
            equipped_consumable,
            lantern,
        } = stored;
        let [first, second] = weapon_rack.slots;
        let parse_slot = |slot: Option<String>| slot.as_deref().map(parse_item).transpose();
        Ok(Self {
            inventory: parse_inventory(inventory)?,
            equipment: Equipment {
                slots: equipment
                    .slots
                    .into_iter()
                    .map(|(slot, id)| Ok((slot, parse_item(&id)?)))
                    .collect::<io::Result<_>>()?,
                loaded: equipment.loaded,
            },
            chests: ChestStorage(
                chests
                    .0
                    .into_iter()
                    .map(|(chest, inventory)| Ok((chest, parse_inventory(inventory)?)))
                    .collect::<io::Result<_>>()?,
            ),
            weapon_rack: WeaponRackStorage {
                slots: [parse_slot(first)?, parse_slot(second)?],
                loaded: weapon_rack.loaded,
            },
            scrip,
            equipped_consumable: equipped_consumable.as_deref().map(parse_item).transpose()?,
            lantern,
        })
    }

    /// Copies of `item` the player holds in the backpack and every chest;
    /// storage still counts as carrying.
    pub(in crate::save) fn carried(&self, item: ItemKind) -> u32 {
        self.inventory.count(item)
            + self
                .chests
                .0
                .values()
                .map(|chest| chest.count(item))
                .sum::<u32>()
    }

    /// Structural checks that need no catalog.
    pub(in crate::save) fn is_valid(&self) -> bool {
        self.inventory.valid_entries()
            && self.lantern.is_valid()
            // Owned once picked up, wherever the copy is carried.
            && self.lantern.owned == (self.carried(ItemKind::IlosLantern) > 0)
            && self.chests.valid_entries()
    }

    /// Reject gear the catalog cannot describe, without changing anything.
    pub(in crate::save) fn check_catalog(&self, items: &Items) -> Result<(), String> {
        if let Some(item) = self.equipped_consumable {
            EquippedConsumable::validate_kind(items, item)?;
        }
        self.inventory.validate_catalog(items)?;
        for chest in self.chests.0.values() {
            chest.validate_catalog(items)?;
        }
        for &item in self
            .equipment
            .slots
            .values()
            .chain(self.weapon_rack.slots.iter().flatten())
        {
            items.require(item)?;
        }
        Ok(())
    }

    /// Fit worn and racked gear to the current item rules: unload chambers
    /// that cannot hold a charge and return gear that no longer fits its
    /// slot or the confirmed `ranks` to the bag.
    ///
    /// Call only after [`Self::check_catalog`] passes. On error, the item
    /// the bag refused stays equipped.
    pub(in crate::save) fn apply_item_rules(
        &mut self,
        items: &Items,
        ranks: &AttributeRanks,
    ) -> Result<(), String> {
        if !self.weapon_rack.valid_weapons(items) {
            return Err("The weapon rack holds a non-weapon item".into());
        }
        for &slot in EquipmentSlot::VARIANTS {
            if self.equipment.is_loaded(slot)
                && self
                    .equipment
                    .get(slot)
                    .is_none_or(|item| items[item].ranged().is_none())
            {
                self.equipment.set_loaded(slot, false);
            }
        }
        let WeaponRackStorage { slots, loaded } = &mut self.weapon_rack;
        for (slot, loaded) in slots.iter().zip(loaded) {
            if slot.is_none_or(|item| items[item].ranged().is_none()) {
                *loaded = false;
            }
        }
        let strength = ranks.rank(AttributeId::Strength);
        let marksmanship = ranks.rank(AttributeId::Marksmanship);
        for &slot in EquipmentSlot::VARIANTS {
            let main_hand = self.equipment.get(EquipmentSlot::MainHand);
            if let Some(item) = self.equipment.get(slot)
                && plutonian_content::check_equip(
                    &items[item],
                    slot,
                    strength,
                    marksmanship,
                    main_hand.map(|held| &items[held]),
                )
                .is_err()
            {
                self.equipment
                    .unequip(&mut self.inventory, slot, items)
                    .map_err(|reason| format!("{reason} Could not return {item} to the bag."))?;
            }
        }
        debug_assert!(self.equipment.valid_slots(items));
        Ok(())
    }
}

fn string_inventory(inventory: &Inventory) -> Inventory<String> {
    Inventory {
        next_key: inventory.next_key,
        entries: inventory
            .entries()
            .map(|entry| InventoryEntry {
                key: entry.key,
                item: string_item(entry.item),
                contents: entry.contents,
            })
            .collect(),
    }
}

fn parse_inventory(inventory: Inventory<String>) -> io::Result<Inventory> {
    Ok(Inventory {
        next_key: inventory.next_key,
        entries: inventory
            .entries
            .into_iter()
            .map(|entry| {
                Ok(InventoryEntry {
                    key: entry.key,
                    item: parse_item(&entry.item)?,
                    contents: entry.contents,
                })
            })
            .collect::<io::Result<_>>()?,
    })
}
