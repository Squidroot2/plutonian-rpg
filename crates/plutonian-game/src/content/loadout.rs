//! Game-side materializer turning a validated [`LoadoutPlan`] into live containers.

use crate::{
    attributes::{AttributeId, AttributeRanks},
    content::{ActorRanks, Items, LoadoutPlan},
    equipment::Equipment,
    inventory::Inventory,
};

pub(crate) fn attribute_ranks(ranks: &ActorRanks) -> Result<AttributeRanks, String> {
    ranks.validate()?;
    Ok([
        AttributeId::Vitality,
        AttributeId::Endurance,
        AttributeId::Agility,
        AttributeId::Strength,
        AttributeId::Marksmanship,
        AttributeId::Focus,
    ]
    .into_iter()
    .fold(AttributeRanks::default(), |acc, id| {
        acc.with_rank(id, ranks.rank(id))
    }))
}

/// Consume a validated [`LoadoutPlan`] through the live `Inventory` and
/// `Equipment` owners so staging keys, slot invariants, and unloaded chambers
/// match runtime rules.
pub(crate) fn materialize_loadout(
    plan: &LoadoutPlan,
    ranks: &AttributeRanks,
    items: &Items,
) -> (Inventory, Equipment) {
    let mut bag = Inventory::default();
    let mut equipment = Equipment::default();
    let strength = ranks.rank(AttributeId::Strength);
    let marksmanship = ranks.rank(AttributeId::Marksmanship);
    for (&slot, &item) in plan.slots() {
        assert!(
            bag.add(item, 1, items),
            "each planned gear copy is equipped in the same pass"
        );
        equipment
            .equip_in(&mut bag, slot, item, strength, marksmanship, items)
            .expect("planned equipment satisfies live equip invariants");
    }
    for &stack in plan.stacks() {
        assert!(
            bag.add(stack.item, stack.quantity, items),
            "planned inventory stack fits in the bag"
        );
    }
    assert_eq!(
        bag.next_key,
        plan.next_key(),
        "materialized bag key progression must match the planner"
    );
    debug_assert!(bag.valid_entries());
    debug_assert!(equipment.valid_slots(items));
    (bag, equipment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::MAX_RANK,
        content::{
            BackgroundId, EnemyArchetype, GearEntry, NpcId, build_starting_state, test_backgrounds,
            test_enemies, test_items, test_npcs, test_powers, test_recipes,
        },
        equipment::EquipmentSlot,
        inventory::{ItemKind, Pickup},
    };
    use std::collections::BTreeMap;
    use strum::VariantArray;

    fn gear(slot: EquipmentSlot, item: ItemKind) -> GearEntry {
        GearEntry { slot, item }
    }

    fn stack(item: ItemKind, quantity: u32) -> Pickup {
        Pickup { item, quantity }
    }

    fn remaining_totals(bag: &Inventory) -> BTreeMap<ItemKind, u32> {
        let mut totals = BTreeMap::new();
        for entry in bag.entries() {
            *totals.entry(entry.item).or_insert(0) += entry.quantity();
        }
        totals
    }

    #[test]
    fn authored_gear_table_agrees_across_backgrounds_npcs_and_clan_fighters() {
        use EquipmentSlot::{Body, Helmet, MainHand, OffHand};

        let items = test_items().with_test_minimum_marksmanship(ItemKind::MethaneMusket, 5);
        let items = &items;
        let powers = test_powers();
        let recipes = test_recipes();
        let trident_strength = items[ItemKind::Trident]
            .gear()
            .expect("trident is gear")
            .minimum_strength;
        assert!(trident_strength > 1, "trident must gate Strength above 1");
        let musket_marksmanship = items[ItemKind::MethaneMusket]
            .ranged_minimum()
            .expect("musket is ranged");
        let missing = ItemKind::parse("missing_blade").expect("valid item key");

        // (label, strength, marksmanship, gear, expected error needles or None for valid).
        let gear_cases: [(&str, u8, u8, Vec<GearEntry>, Option<&[&str]>); 7] = [
            (
                "valid one-handed pair in reversed order",
                MAX_RANK,
                MAX_RANK,
                vec![
                    gear(OffHand, ItemKind::CarapaceShield),
                    gear(MainHand, ItemKind::Shortsword),
                    gear(Body, ItemKind::FieldArmor),
                ],
                None,
            ),
            (
                "reversed two-handed conflict",
                MAX_RANK,
                MAX_RANK,
                vec![
                    gear(OffHand, ItemKind::CarapaceShield),
                    gear(MainHand, ItemKind::FieldSpear),
                    gear(Body, ItemKind::FieldArmor),
                ],
                Some(&["[0]", "carapace_shield", "both hands"]),
            ),
            (
                "duplicate slot",
                MAX_RANK,
                MAX_RANK,
                vec![
                    gear(Body, ItemKind::FieldArmor),
                    gear(MainHand, ItemKind::Shortsword),
                    gear(Helmet, ItemKind::FieldHelmet),
                    gear(Helmet, ItemKind::ReinforcedHelmet),
                ],
                Some(&["[3].slot", "Duplicate slot Helmet"]),
            ),
            (
                "unknown item",
                MAX_RANK,
                MAX_RANK,
                vec![gear(Body, ItemKind::FieldArmor), gear(MainHand, missing)],
                Some(&["[1].item", "missing_blade"]),
            ),
            (
                "insufficient strength",
                trident_strength - 1,
                MAX_RANK,
                vec![
                    gear(Body, ItemKind::FieldArmor),
                    gear(MainHand, ItemKind::Trident),
                ],
                Some(&["[1]", "trident", "Strength"]),
            ),
            (
                "insufficient marksmanship",
                MAX_RANK,
                musket_marksmanship - 1,
                vec![
                    gear(Body, ItemKind::FieldArmor),
                    gear(MainHand, ItemKind::MethaneMusket),
                ],
                Some(&["[1]", "methane_musket", "Marksmanship"]),
            ),
            (
                "wrong slot",
                MAX_RANK,
                MAX_RANK,
                vec![
                    gear(Body, ItemKind::FieldHelmet),
                    gear(MainHand, ItemKind::Shortsword),
                ],
                Some(&["[0]", "field_helmet", "cannot be equipped"]),
            ),
        ];

        let clan_id = EnemyArchetype::ClanCaster.id();
        for (label, strength, marksmanship, authored, expected) in gear_cases {
            let mut backgrounds = test_backgrounds().clone();
            backgrounds.set_test_loadout(
                BackgroundId::Soldier,
                strength,
                marksmanship,
                authored.clone(),
                Vec::new(),
            );
            let bg_result = backgrounds.validate(items, powers, recipes);

            let mut npcs = test_npcs();
            npcs.set_test_loadout(
                NpcId::Sella,
                strength,
                marksmanship,
                authored.clone(),
                Vec::new(),
            );
            let npc_result = npcs.validate(items);

            let mut enemies = test_enemies().clone();
            enemies.set_test_clan_loadout(clan_id, strength, marksmanship, authored);
            let clan_result = enemies.validate(items);

            let results = [
                ("background", "field gear", bg_result),
                ("npc", "field equipment", npc_result),
                ("clan", "field equipment", clan_result),
            ];
            for (consumer, list_field, result) in results {
                match expected {
                    None => assert!(result.is_ok(), "{label} ({consumer}): {result:?}"),
                    Some(needles) => {
                        let error = result.expect_err(&format!("{label} ({consumer}) must fail"));
                        assert!(
                            error.contains(list_field),
                            "{label} ({consumer}): missing {list_field} in {error}"
                        );
                        for needle in needles {
                            assert!(
                                error.contains(needle),
                                "{label} ({consumer}): missing {needle} in {error}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn authored_stack_table_agrees_across_backgrounds_and_npcs() {
        use EquipmentSlot::{MainHand, OffHand};

        let items = test_items();
        let powers = test_powers();
        let recipes = test_recipes();

        let stack_cases: [(&str, Vec<Pickup>, &[&str]); 3] = [
            (
                "unique quest item in ordinary stack",
                vec![stack(ItemKind::BeaconCore, 1)],
                &["field inventory[0].item", "beacon_core"],
            ),
            (
                "aggregate stack overflow",
                vec![stack(ItemKind::Scrap, u32::MAX), stack(ItemKind::Scrap, 1)],
                &["field inventory[1].quantity", "scrap"],
            ),
            (
                "key exhaustion accounting for staged gear",
                vec![stack(ItemKind::Shortsword, u32::MAX - 1)],
                &["field inventory[0].quantity", "shortsword"],
            ),
        ];
        for (label, inventory, needles) in stack_cases {
            let staged = vec![
                gear(MainHand, ItemKind::Shortsword),
                gear(OffHand, ItemKind::CarapaceShield),
            ];
            let mut backgrounds = test_backgrounds().clone();
            backgrounds.set_test_loadout(
                BackgroundId::Soldier,
                MAX_RANK,
                MAX_RANK,
                staged.clone(),
                inventory.clone(),
            );
            let bg_error = backgrounds
                .validate(items, powers, recipes)
                .expect_err(&format!("{label} (background) must fail"));

            let mut npcs = test_npcs();
            npcs.set_test_loadout(NpcId::Sella, MAX_RANK, MAX_RANK, staged, inventory);
            let npc_error = npcs
                .validate(items)
                .expect_err(&format!("{label} (npc) must fail"));

            for (consumer, error) in [("background", bg_error), ("npc", npc_error)] {
                for needle in needles {
                    assert!(
                        error.contains(needle),
                        "{label} ({consumer}): missing {needle} in {error}"
                    );
                }
            }
        }
    }

    fn assert_materialized_matches_authored(
        label: &str,
        authored_gear: &[GearEntry],
        authored_inventory: &[Pickup],
        bag: &Inventory,
        equipment: &Equipment,
        items: &Items,
    ) {
        let expected_slots: BTreeMap<EquipmentSlot, ItemKind> = authored_gear
            .iter()
            .map(|piece| (piece.slot, piece.item))
            .collect();
        assert_eq!(equipment.slots, expected_slots, "{label}: equipped slots");
        assert!(
            equipment.valid_slots(items),
            "{label}: equipment slot invariants"
        );
        for slot in EquipmentSlot::VARIANTS {
            assert!(
                !equipment.is_loaded(*slot),
                "{label}: authored {slot:?} starts unloaded"
            );
        }

        let mut expected_bag = BTreeMap::new();
        for &stack in authored_inventory {
            *expected_bag.entry(stack.item).or_insert(0) += stack.quantity;
        }
        assert_eq!(
            remaining_totals(bag),
            expected_bag,
            "{label}: remaining bag"
        );
        assert!(bag.valid_entries(), "{label}: bag invariants");
        for entry in bag.entries() {
            assert!(
                !entry.loaded(),
                "{label}: authored {} starts unloaded",
                entry.item
            );
        }
    }

    #[test]
    fn shipped_background_npc_and_clan_loadouts_validate_and_materialize() {
        let items = test_items();
        let powers = test_powers();
        let recipes = test_recipes();

        let backgrounds = test_backgrounds();
        for &id in BackgroundId::VARIANTS {
            let inputs = backgrounds
                .starting_inputs(id, items, powers, recipes)
                .expect("background inputs validate");
            let state = build_starting_state(&backgrounds, id, items, powers, recipes);
            let authored_gear: Vec<GearEntry> = backgrounds
                .gear(id)
                .map(|(slot, item)| GearEntry { slot, item })
                .collect();
            assert_materialized_matches_authored(
                id.key(),
                &authored_gear,
                inputs.loadout.stacks(),
                &state.inventory,
                &state.equipment,
                items,
            );
        }

        let npcs = test_npcs();
        for id in npcs.ids() {
            let (_, bag, equipment) = crate::content::npc_loadout(&npcs, id, items);
            assert_materialized_matches_authored(
                id.key(),
                npcs.authored_gear(id),
                npcs.authored_inventory(id),
                &bag,
                &equipment,
                items,
            );
        }

        let enemies = test_enemies();
        for id in enemies.clan_ids() {
            let enemy = enemies.get(id).expect("clan fighter exists");
            let (_, bag, equipment) = enemy
                .clan_loadout(items)
                .expect("shipped clan loadout materializes");
            assert_materialized_matches_authored(
                id.as_str(),
                enemies.authored_clan_gear(id),
                &[],
                &bag,
                &equipment,
                items,
            );
        }
    }
}
