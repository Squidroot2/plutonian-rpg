//! Pure loadout and starting-stock planning shared by gameplay and offline validation.
//!
//! Planning validates authored gear and inventory entries without building live
//! containers or allocating one entry per authored unit.

use crate::{
    AttributeId, DEFAULT_RANK, EquipmentSlot, ItemKind, Items, MAX_RANK, MIN_RANK, NpcId, Pickup,
    allows_copies, check_equip, checked_total, next_key_after_add,
};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Attribute ranks authored for one NPC or Clan fighter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ActorRanks {
    vitality: u8,
    endurance: u8,
    agility: u8,
    strength: u8,
    marksmanship: u8,
    focus: u8,
}

impl Default for ActorRanks {
    fn default() -> Self {
        Self {
            vitality: DEFAULT_RANK,
            endurance: DEFAULT_RANK,
            agility: DEFAULT_RANK,
            strength: DEFAULT_RANK,
            marksmanship: DEFAULT_RANK,
            focus: DEFAULT_RANK,
        }
    }
}

impl ActorRanks {
    /// The authored rank for `id`; `Charm` uses [`DEFAULT_RANK`].
    pub const fn rank(self, id: AttributeId) -> u8 {
        match id {
            AttributeId::Vitality => self.vitality,
            AttributeId::Endurance => self.endurance,
            AttributeId::Agility => self.agility,
            AttributeId::Strength => self.strength,
            AttributeId::Marksmanship => self.marksmanship,
            AttributeId::Focus => self.focus,
            AttributeId::Charm => DEFAULT_RANK,
        }
    }

    /// The ranks consulted by the shared gear planner.
    pub const fn loadout(self) -> LoadoutRanks {
        LoadoutRanks {
            strength: self.strength,
            marksmanship: self.marksmanship,
        }
    }

    /// Reject any authored rank outside `MIN_RANK..=MAX_RANK`.
    pub fn validate(&self) -> Result<(), String> {
        for (id, rank) in [
            (AttributeId::Vitality, self.vitality),
            (AttributeId::Endurance, self.endurance),
            (AttributeId::Agility, self.agility),
            (AttributeId::Strength, self.strength),
            (AttributeId::Marksmanship, self.marksmanship),
            (AttributeId::Focus, self.focus),
        ] {
            if !(MIN_RANK..=MAX_RANK).contains(&rank) {
                return Err(format!("{id:?} must be in {MIN_RANK}..={MAX_RANK}"));
            }
        }
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_loadout_ranks(&mut self, strength: u8, marksmanship: u8) {
        self.strength = strength;
        self.marksmanship = marksmanship;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_rank(&mut self, id: AttributeId, rank: u8) {
        match id {
            AttributeId::Vitality => self.vitality = rank,
            AttributeId::Endurance => self.endurance = rank,
            AttributeId::Agility => self.agility = rank,
            AttributeId::Strength => self.strength = rank,
            AttributeId::Marksmanship => self.marksmanship = rank,
            AttributeId::Focus => self.focus = rank,
            AttributeId::Charm => {}
        }
    }
}

/// One authored piece of worn equipment pairing a slot with an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GearEntry {
    pub slot: EquipmentSlot,
    pub item: ItemKind,
}

/// Attribute ranks consulted when checking authored equipment requirements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadoutRanks {
    pub strength: u8,
    pub marksmanship: u8,
}

/// Which unique-item rules apply to authored inventory stacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackPolicy {
    /// Reject zero quantities, unique quest items, and uniquely transferable items.
    Ordinary,
    /// Allow a single copy of a uniquely transferable item whose `initial_holder`
    /// matches this NPC.
    AllowUniqueHolder(NpcId),
}

/// A validated loadout ready to materialize into live inventory and equipment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadoutPlan {
    slots: BTreeMap<EquipmentSlot, ItemKind>,
    stacks: Vec<Pickup>,
    next_key: u32,
}

impl LoadoutPlan {
    /// Canonical slot assignments, ordered so `MainHand` precedes `OffHand`.
    pub fn slots(&self) -> &BTreeMap<EquipmentSlot, ItemKind> {
        &self.slots
    }

    pub fn get(&self, slot: EquipmentSlot) -> Option<ItemKind> {
        self.slots.get(&slot).copied()
    }

    /// Validated inventory stacks in authored order.
    pub fn stacks(&self) -> &[Pickup] {
        &self.stacks
    }

    /// Next container key after staging the planned gear and adding all stacks.
    pub fn next_key(&self) -> u32 {
        self.next_key
    }
}

/// Validate authored gear and starting inventory stacks without building live containers.
///
/// Errors name the caller's own list fields (`gear_field` and `inventory_field`)
/// and the offending entry index.
pub fn plan_loadout(
    gear: &[GearEntry],
    ranks: LoadoutRanks,
    inventory: &[Pickup],
    items: &Items,
    gear_field: &str,
    inventory_field: &str,
    stack_policy: StackPolicy,
) -> Result<LoadoutPlan, String> {
    let mut staged = BTreeMap::new();
    for (index, piece) in gear.iter().enumerate() {
        items
            .require(piece.item)
            .map_err(|error| format!("field {gear_field}[{index}].item: {error}"))?;
        if staged.insert(piece.slot, (piece.item, index)).is_some() {
            return Err(format!(
                "field {gear_field}[{index}].slot: Duplicate slot {:?}",
                piece.slot
            ));
        }
    }

    let mut slots = BTreeMap::new();
    let mut next_key = 1_u32;
    // `BTreeMap<EquipmentSlot, _>` visits MainHand before OffHand, so two-handed
    // reservations apply regardless of authored order.
    for (slot, (item, index)) in staged {
        let main_hand = slots
            .get(&EquipmentSlot::MainHand)
            .map(|&held| &items[held]);
        check_equip(
            &items[item],
            slot,
            ranks.strength,
            ranks.marksmanship,
            main_hand,
        )
        .map_err(|refusal| {
            format!(
                "field {gear_field}[{index}]: {item} in {slot:?}: {}",
                refusal.message()
            )
        })?;
        // Staging equips each piece through the bag, consuming one key per piece.
        next_key = next_key_after_add(item, items[item].stacks(), 0, 1, next_key).ok_or_else(
            || {
                format!(
                    "field {gear_field}[{index}]: Cannot stage {item} in {slot:?}: key limit exceeded"
                )
            },
        )?;
        slots.insert(slot, item);
    }

    let (stacks, next_key) = stage_stacks(
        inventory,
        items,
        inventory_field,
        stack_policy,
        next_key,
        false,
    )?;

    Ok(LoadoutPlan {
        slots,
        stacks,
        next_key,
    })
}

/// Validate authored container stacks without building a live container.
///
/// Unlike [`plan_loadout`], each item may appear at most once in `stacks`
/// and key allocation starts at 1.
pub fn plan_stock_stacks(
    stacks: &[Pickup],
    items: &Items,
    field: &str,
) -> Result<Vec<Pickup>, String> {
    let (planned, _) = stage_stacks(stacks, items, field, StackPolicy::Ordinary, 1, true)?;
    Ok(planned)
}

fn validate_stack_policy(stack: Pickup, items: &Items, policy: StackPolicy) -> Result<(), String> {
    match policy {
        StackPolicy::Ordinary => items.validate_stack(stack),
        StackPolicy::AllowUniqueHolder(actor) => {
            items.require(stack.item)?;
            if let Some(holder) = items[stack.item].initial_holder() {
                if actor != holder || stack.quantity != 1 {
                    return Err(format!(
                        "Only {holder} may carry one {}, not {actor} x{}",
                        stack.item, stack.quantity
                    ));
                }
                Ok(())
            } else {
                items.validate_stack(stack)
            }
        }
    }
}

fn stage_stacks(
    stacks: &[Pickup],
    items: &Items,
    field: &str,
    policy: StackPolicy,
    mut next_key: u32,
    reject_duplicates: bool,
) -> Result<(Vec<Pickup>, u32), String> {
    let mut totals = BTreeMap::<ItemKind, u32>::new();
    let mut planned = Vec::with_capacity(stacks.len());
    for (index, &stack) in stacks.iter().enumerate() {
        validate_stack_policy(stack, items, policy)
            .map_err(|error| format!("field {field}[{index}].item: {error}"))?;
        let held = totals.get(&stack.item).copied().unwrap_or(0);
        if reject_duplicates && totals.contains_key(&stack.item) {
            return Err(format!(
                "field {field}[{index}].item: Duplicate {}",
                stack.item
            ));
        }
        let total = checked_total(stack.item, held, stack.quantity).ok_or_else(|| {
            format!(
                "field {field}[{index}].quantity: Invalid inventory quantity {} for {}",
                stack.quantity, stack.item
            )
        })?;
        if !allows_copies(&items[stack.item], held, stack.quantity) {
            return Err(format!(
                "field {field}[{index}].quantity: Invalid inventory quantity {} for {}",
                stack.quantity, stack.item
            ));
        }
        next_key = next_key_after_add(
            stack.item,
            items[stack.item].stacks(),
            held,
            stack.quantity,
            next_key,
        )
        .ok_or_else(|| {
            format!(
                "field {field}[{index}].quantity: Invalid inventory quantity {} for {}",
                stack.quantity, stack.item
            )
        })?;
        totals.insert(stack.item, total);
        planned.push(stack);
    }
    Ok((planned, next_key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_RANK, test_support::test_items};

    fn entry(slot: EquipmentSlot, item: ItemKind) -> GearEntry {
        GearEntry { slot, item }
    }

    fn stack(item: ItemKind, quantity: u32) -> Pickup {
        Pickup { item, quantity }
    }

    #[test]
    fn plan_loadout_tracks_canonical_slots_and_staged_keys() {
        use EquipmentSlot::{MainHand, OffHand};

        let items = test_items();
        let maxed = LoadoutRanks {
            strength: MAX_RANK,
            marksmanship: MAX_RANK,
        };

        let reversed = plan_loadout(
            &[
                entry(OffHand, ItemKind::CarapaceShield),
                entry(MainHand, ItemKind::FieldSpear),
            ],
            maxed,
            &[],
            items,
            "gear",
            "inventory",
            StackPolicy::Ordinary,
        )
        .expect_err("off hand cannot accompany a two-handed main hand");
        assert!(
            reversed.contains("field gear[0]") && reversed.contains("both hands"),
            "{reversed}"
        );

        let plan = plan_loadout(
            &[
                entry(OffHand, ItemKind::CarapaceShield),
                entry(MainHand, ItemKind::Shortsword),
            ],
            maxed,
            &[
                stack(ItemKind::Scrap, 3),
                stack(ItemKind::Scrap, 2),
                stack(ItemKind::Shortsword, 2),
            ],
            items,
            "equipment",
            "inventory",
            StackPolicy::Ordinary,
        )
        .expect("valid loadout plans");
        assert_eq!(
            plan.slots().keys().copied().collect::<Vec<_>>(),
            vec![MainHand, OffHand]
        );
        assert_eq!(plan.stacks().len(), 3);
        // 1 initial + 2 staged gear + 1 merged scrap stack + 2 shortsword copies.
        assert_eq!(plan.next_key(), 6);
    }

    #[test]
    fn plan_loadout_rejects_invalid_gear_and_stacks() {
        use EquipmentSlot::{Body, Helmet, MainHand, OffHand};

        let items = test_items();
        let vault_key = ItemKind::parse("vault_key").expect("valid key");
        let with_vault = items
            .with_test_unique_item(vault_key, NpcId::Ilo, true)
            .with_test_minimum_marksmanship(ItemKind::MethaneMusket, 5);
        let trident_strength = with_vault[ItemKind::Trident]
            .gear()
            .expect("trident is gear")
            .minimum_strength;
        assert!(trident_strength > 1, "trident must gate Strength above 1");
        let musket_marksmanship = with_vault[ItemKind::MethaneMusket]
            .ranged_minimum()
            .expect("musket is ranged");
        let missing = ItemKind::parse("missing_blade").expect("valid key");
        let maxed = LoadoutRanks {
            strength: MAX_RANK,
            marksmanship: MAX_RANK,
        };

        let cases: Vec<(
            &str,
            Vec<GearEntry>,
            LoadoutRanks,
            Vec<Pickup>,
            StackPolicy,
            &[&str],
        )> = vec![
            (
                "duplicate slot",
                vec![
                    entry(Helmet, ItemKind::FieldHelmet),
                    entry(Helmet, ItemKind::ReinforcedHelmet),
                ],
                maxed,
                vec![],
                StackPolicy::Ordinary,
                &["field equipment[1].slot", "Duplicate slot Helmet"],
            ),
            (
                "unknown gear item",
                vec![entry(Body, missing)],
                maxed,
                vec![],
                StackPolicy::Ordinary,
                &["field equipment[0].item", "missing_blade"],
            ),
            (
                "wrong slot",
                vec![entry(Body, ItemKind::FieldHelmet)],
                maxed,
                vec![],
                StackPolicy::Ordinary,
                &["field equipment[0]", "cannot be equipped in that slot"],
            ),
            (
                "insufficient strength",
                vec![entry(MainHand, ItemKind::Trident)],
                LoadoutRanks {
                    strength: trident_strength - 1,
                    marksmanship: MAX_RANK,
                },
                vec![],
                StackPolicy::Ordinary,
                &["field equipment[0]", "Strength"],
            ),
            (
                "insufficient marksmanship",
                vec![entry(MainHand, ItemKind::MethaneMusket)],
                LoadoutRanks {
                    strength: MAX_RANK,
                    marksmanship: musket_marksmanship - 1,
                },
                vec![],
                StackPolicy::Ordinary,
                &["field equipment[0]", "Marksmanship"],
            ),
            (
                "unique quest item in ordinary stack",
                vec![],
                maxed,
                vec![stack(ItemKind::BeaconCore, 1)],
                StackPolicy::Ordinary,
                &["field bag[0].item", "beacon_core"],
            ),
            (
                "transferable unique item rejected for wrong holder",
                vec![],
                maxed,
                vec![stack(vault_key, 1)],
                StackPolicy::AllowUniqueHolder(NpcId::Innkeeper),
                &["field bag[0].item", "ilo", "vault_key"],
            ),
            (
                "transferable unique item rejected when doubled in one stack",
                vec![],
                maxed,
                vec![stack(vault_key, 2)],
                StackPolicy::AllowUniqueHolder(NpcId::Ilo),
                &["field bag[0].item", "vault_key"],
            ),
            (
                "transferable unique item rejected when repeated across stacks",
                vec![],
                maxed,
                vec![stack(vault_key, 1), stack(vault_key, 1)],
                StackPolicy::AllowUniqueHolder(NpcId::Ilo),
                &["field bag[1].quantity", "vault_key"],
            ),
            (
                "stack count overflow across entries",
                vec![],
                maxed,
                vec![stack(ItemKind::Scrap, u32::MAX), stack(ItemKind::Scrap, 1)],
                StackPolicy::Ordinary,
                &["field bag[1].quantity", "scrap"],
            ),
            (
                "key exhaustion accounts for staged gear",
                vec![
                    entry(MainHand, ItemKind::Shortsword),
                    entry(OffHand, ItemKind::CarapaceShield),
                ],
                maxed,
                vec![stack(ItemKind::Shortsword, u32::MAX - 2)],
                StackPolicy::Ordinary,
                &["field bag[0].quantity", "shortsword"],
            ),
            (
                "zero quantity stack",
                vec![],
                maxed,
                vec![stack(ItemKind::Scrap, 0)],
                StackPolicy::Ordinary,
                &["field bag[0].item", "scrap"],
            ),
        ];

        for (label, gear, ranks, inv, policy, needles) in cases {
            let error = plan_loadout(&gear, ranks, &inv, &with_vault, "equipment", "bag", policy)
                .expect_err(label);
            for needle in needles {
                assert!(
                    error.contains(needle),
                    "{label}: missing {needle} in {error}"
                );
            }
        }
    }

    #[test]
    fn plan_stock_stacks_rejects_duplicates_uniques_and_overflow() {
        let items = test_items();

        let valid = plan_stock_stacks(
            &[stack(ItemKind::Scrap, 2), stack(ItemKind::Shortsword, 1)],
            items,
            "stacks",
        )
        .expect("distinct valid stock stacks pass");
        assert_eq!(valid.len(), 2);

        let dup = plan_stock_stacks(
            &[stack(ItemKind::Scrap, 1), stack(ItemKind::Scrap, 2)],
            items,
            "stacks",
        )
        .expect_err("duplicate stock items fail");
        assert!(
            dup.contains("field stacks[1].item") && dup.contains("Duplicate scrap"),
            "{dup}"
        );

        let unique = plan_stock_stacks(&[stack(ItemKind::CellarKey, 1)], items, "stacks")
            .expect_err("unique items fail in starter stock");
        assert!(
            unique.contains("field stacks[0].item") && unique.contains("cellar_key"),
            "{unique}"
        );

        let overflow = plan_stock_stacks(&[stack(ItemKind::Shortsword, u32::MAX)], items, "stacks")
            .expect_err("unallocatable individual key count fails");
        assert!(
            overflow.contains("field stacks[0].quantity") && overflow.contains("shortsword"),
            "{overflow}"
        );
    }
}
