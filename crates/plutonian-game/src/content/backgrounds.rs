use super::{Catalog, ContentId, Items, Powers, Recipes};
use crate::{
    attributes::{AttributeId, AttributeRanks, MAX_RANK},
    crafting::KnownRecipes,
    equipment::{Equipment, EquipmentSlot},
    inventory::{Inventory, ItemKind, Pickup},
    powers::KnownPowers,
    trading::Scrip,
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use strum::VariantArray;

/// The eight starting professions a new character picks from after name entry.
/// A background only decides starting state; it has no ongoing effects.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    VariantArray,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundId {
    Soldier,
    Rogue,
    Explorer,
    Trapper,
    Mystic,
    Miner,
    Trader,
    Guard,
}

impl BackgroundId {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Soldier => "soldier",
            Self::Rogue => "rogue",
            Self::Explorer => "explorer",
            Self::Trapper => "trapper",
            Self::Mystic => "mystic",
            Self::Miner => "miner",
            Self::Trader => "trader",
            Self::Guard => "guard",
        }
    }
}

/// Starting scrip tier named by a background; the amounts live in the catalog as tuning.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(crate) enum ScripTier {
    None,
    Low,
    Medium,
    High,
}

/// Authored scrip grant per tier, shared by every background that names the tier.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScripAmounts {
    none: u64,
    low: u64,
    medium: u64,
    high: u64,
}

impl ScripAmounts {
    fn grant(self, tier: ScripTier) -> Scrip {
        Scrip(match tier {
            ScripTier::None => self.none,
            ScripTier::Low => self.low,
            ScripTier::Medium => self.medium,
            ScripTier::High => self.high,
        })
    }
}

/// Everything one background grants a new character at spawn.
pub struct StartingState {
    pub ranks: AttributeRanks,
    pub inventory: Inventory,
    pub equipment: Equipment,
    pub powers: KnownPowers,
    pub recipes: KnownRecipes,
    pub scrip: Scrip,
}

#[derive(Asset, TypePath, Resource, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backgrounds {
    scrip: ScripAmounts,
    backgrounds: Vec<BackgroundDefinition>,
}

impl Catalog for Backgrounds {
    const PATH: &'static str = "data://backgrounds/catalog.background.ron";
    const EXTENSION: &'static str = "background.ron";
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackgroundDefinition {
    id: BackgroundId,
    name: String,
    description: String,
    theme: String,
    ranks: Ranks,
    #[serde(default)]
    gear: Vec<Gear>,
    #[serde(default)]
    powers: Vec<ContentId>,
    #[serde(default)]
    recipes: Vec<ContentId>,
    scrip: ScripTier,
    #[serde(default)]
    inventory: Vec<Pickup>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ranks {
    vitality: u8,
    endurance: u8,
    agility: u8,
    strength: u8,
    marksmanship: u8,
    focus: u8,
    charm: u8,
}

impl Ranks {
    fn build(&self) -> Result<AttributeRanks, String> {
        let mut ranks = AttributeRanks::default();
        for (id, rank) in [
            (AttributeId::Vitality, self.vitality),
            (AttributeId::Endurance, self.endurance),
            (AttributeId::Agility, self.agility),
            (AttributeId::Strength, self.strength),
            (AttributeId::Marksmanship, self.marksmanship),
            (AttributeId::Focus, self.focus),
            (AttributeId::Charm, self.charm),
        ] {
            if !(1..=MAX_RANK).contains(&rank) {
                return Err(format!("{id:?} must be in 1..={MAX_RANK}"));
            }
            ranks = ranks.with_rank(id, rank);
        }
        Ok(ranks)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gear {
    slot: EquipmentSlot,
    item: ItemKind,
}

impl Gear {
    /// Equip each listed piece in slot order so the main hand precedes the off
    /// hand and two-handed reservations reject an occupied off hand.
    fn equip(
        gear: &[Self],
        ranks: &AttributeRanks,
        items: &Items,
    ) -> Result<(Inventory, Equipment), String> {
        let mut bag = Inventory::default();
        let mut slots = BTreeMap::new();
        for (index, piece) in gear.iter().enumerate() {
            items
                .require(piece.item)
                .map_err(|error| format!("field gear[{index}].item: {error}"))?;
            if slots.insert(piece.slot, piece.item).is_some() {
                return Err(format!(
                    "field gear[{index}].slot: Duplicate slot {:?}",
                    piece.slot
                ));
            }
        }
        let mut equipment = Equipment::default();
        for (slot, item) in slots {
            assert!(
                bag.add(item, 1, items),
                "each authored gear copy is equipped in the same pass"
            );
            equipment
                .equip_in(
                    &mut bag,
                    slot,
                    item,
                    ranks.rank(AttributeId::Strength),
                    ranks.rank(AttributeId::Marksmanship),
                    items,
                )
                .map_err(|reason| format!("field gear: {item} in {slot:?}: {reason}"))?;
        }
        Ok((bag, equipment))
    }
}

impl BackgroundDefinition {
    fn build(
        &self,
        amounts: ScripAmounts,
        items: &Items,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Result<StartingState, String> {
        if self.name.trim().is_empty()
            || self.description.trim().is_empty()
            || self.theme.trim().is_empty()
        {
            return Err("Name, description, and theme are required".into());
        }
        let ranks = self.ranks.build()?;
        let (mut inventory, equipment) = Gear::equip(&self.gear, &ranks, items)?;
        for (index, &stack) in self.inventory.iter().enumerate() {
            items
                .validate_stack(stack)
                .map_err(|error| format!("field inventory[{index}].item: {error}"))?;
            if !inventory.add(stack.item, stack.quantity, items) {
                return Err(format!(
                    "field inventory[{index}].quantity: Invalid inventory quantity for {}",
                    stack.item
                ));
            }
        }
        let mut known = BTreeSet::new();
        for (index, &id) in self.powers.iter().enumerate() {
            powers
                .get(id)
                .map_err(|error| format!("field powers[{index}]: {error}"))?;
            known.insert(id);
        }
        let mut known_recipes = BTreeSet::new();
        for (index, &id) in self.recipes.iter().enumerate() {
            recipes
                .get(id)
                .ok_or_else(|| format!("field recipes[{index}]: Missing recipe definition {id}"))?;
            known_recipes.insert(id);
        }
        Ok(StartingState {
            ranks,
            inventory,
            equipment,
            powers: KnownPowers {
                known,
                active: self.powers.first().copied(),
            },
            recipes: KnownRecipes(known_recipes),
            scrip: amounts.grant(self.scrip),
        })
    }
}

impl Backgrounds {
    fn get(&self, id: BackgroundId) -> &BackgroundDefinition {
        self.backgrounds
            .iter()
            .find(|entry| entry.id == id)
            .expect("shipped background definitions are required")
    }

    pub fn ordered(&self) -> impl Iterator<Item = BackgroundId> + '_ {
        self.backgrounds.iter().map(|entry| entry.id)
    }

    pub fn name(&self, id: BackgroundId) -> &str {
        &self.get(id).name
    }

    pub fn description(&self, id: BackgroundId) -> &str {
        &self.get(id).description
    }

    #[cfg(test)]
    pub(crate) fn scrip_tier(&self, id: BackgroundId) -> ScripTier {
        self.get(id).scrip
    }

    pub fn power_ids(&self, id: BackgroundId) -> &[ContentId] {
        &self.get(id).powers
    }

    #[cfg(test)]
    pub(crate) fn recipe_ids(&self, id: BackgroundId) -> &[ContentId] {
        &self.get(id).recipes
    }

    #[cfg(test)]
    pub(crate) fn extra_inventory(&self, id: BackgroundId) -> &[Pickup] {
        &self.get(id).inventory
    }

    pub fn gear(&self, id: BackgroundId) -> impl Iterator<Item = (EquipmentSlot, ItemKind)> {
        self.get(id)
            .gear
            .iter()
            .map(|piece| (piece.slot, piece.item))
    }

    #[cfg(test)]
    pub(crate) fn scrip_for(&self, tier: ScripTier) -> Scrip {
        self.scrip.grant(tier)
    }

    pub(crate) fn validate(
        &self,
        items: &Items,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for background in &self.backgrounds {
            let key = background.id.key();
            if !seen.insert(background.id) {
                return Err(format!("{}: duplicate background {key}", Self::PATH));
            }
            background
                .build(self.scrip, items, powers, recipes)
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
        }
        for id in BackgroundId::VARIANTS {
            if !seen.contains(id) {
                return Err(format!("{}: missing background {}", Self::PATH, id.key()));
            }
        }
        if self.scrip.none != 0 {
            return Err(format!(
                "{}: the None scrip tier must grant nothing",
                Self::PATH
            ));
        }
        for (tier, amount) in [
            (ScripTier::Low, self.scrip.low),
            (ScripTier::Medium, self.scrip.medium),
            (ScripTier::High, self.scrip.high),
        ] {
            if amount == 0 {
                return Err(format!(
                    "{}: the {tier:?} scrip tier must grant a positive amount",
                    Self::PATH
                ));
            }
        }
        if !(self.scrip.low <= self.scrip.medium && self.scrip.medium <= self.scrip.high) {
            return Err(format!(
                "{}: scrip tiers must not decrease from Low to High",
                Self::PATH
            ));
        }
        Ok(())
    }

    /// Build the full starting state a new character with this background spawns with.
    pub fn starting_state(
        &self,
        id: BackgroundId,
        items: &Items,
        powers: &Powers,
        recipes: &Recipes,
    ) -> StartingState {
        self.get(id)
            .build(self.scrip, items, powers, recipes)
            .expect("background starting states must build from validated catalogs")
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_backgrounds() -> Backgrounds {
    let backgrounds: Backgrounds = ron::from_str(include_str!(
        "../../../../data/backgrounds/catalog.background.ron"
    ))
    .expect("background catalog parses");
    backgrounds
        .validate(
            super::test_items(),
            super::test_powers(),
            super::test_recipes(),
        )
        .expect("background catalog validates");
    backgrounds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{test_items, test_powers, test_recipes};

    fn catalog() -> Backgrounds {
        test_backgrounds()
    }

    fn file() -> String {
        include_str!("../../../../data/backgrounds/catalog.background.ron").to_owned()
    }

    fn invalid(reason: &str, file: String) -> String {
        let catalog: Backgrounds = ron::from_str(&file).expect("an invalid entry still parses");
        catalog
            .validate(test_items(), test_powers(), test_recipes())
            .expect_err(reason)
    }

    #[test]
    fn every_background_builds_its_cataloged_starting_state() {
        let catalog = catalog();
        let items = test_items();
        let powers = test_powers();
        let recipes = test_recipes();
        for &id in BackgroundId::VARIANTS {
            let state = catalog.starting_state(id, items, powers, recipes);
            assert!(state.equipment.valid_slots(items));
            let gear: Vec<_> = catalog.gear(id).collect();
            assert!(!gear.is_empty(), "{id:?} must list starting gear");
            for (slot, item) in &gear {
                assert_eq!(state.equipment.get(*slot), Some(*item));
            }
            let expected: BTreeMap<ItemKind, u32> = catalog
                .extra_inventory(id)
                .iter()
                .map(|stack| (stack.item, stack.quantity))
                .collect();
            let carried: BTreeMap<ItemKind, u32> = state
                .inventory
                .entries()
                .map(|entry| (entry.item, state.inventory.count(entry.item)))
                .collect();
            assert_eq!(carried, expected, "{id:?} carries only its extra inventory");
            let expected_powers: BTreeSet<ContentId> =
                catalog.power_ids(id).iter().copied().collect();
            assert_eq!(state.powers.known, expected_powers);
            assert_eq!(state.powers.active, catalog.power_ids(id).first().copied());
            let expected_recipes: BTreeSet<ContentId> =
                catalog.recipe_ids(id).iter().copied().collect();
            assert_eq!(state.recipes.0, expected_recipes);
            let pouch = crate::crafting::METHANE_POUCH_RECIPE;
            if matches!(id, BackgroundId::Rogue | BackgroundId::Trapper) {
                assert!(
                    state.recipes.knows(pouch),
                    "{id:?} must start knowing the methane pouch recipe"
                );
            } else {
                assert!(
                    !state.recipes.knows(pouch),
                    "{id:?} must not start knowing the methane pouch recipe"
                );
            }
            assert_eq!(state.scrip, catalog.scrip_for(catalog.scrip_tier(id)));
            for rank in [
                AttributeId::Vitality,
                AttributeId::Endurance,
                AttributeId::Agility,
                AttributeId::Strength,
                AttributeId::Marksmanship,
                AttributeId::Focus,
                AttributeId::Charm,
            ] {
                assert!((1..=MAX_RANK).contains(&state.ranks.rank(rank)));
            }
        }
    }

    #[test]
    fn background_entries_need_known_items_powers_recipes_and_ranks_in_range() {
        let error = invalid(
            "unknown gear must be rejected",
            file().replacen("\"longsword\"", "\"missing_blade\"", 1),
        );
        assert!(error.contains("soldier") && error.contains("missing_blade"));

        let error = invalid(
            "unknown powers must be rejected",
            file().replacen("\"crystal_bolt\"", "\"missing_power\"", 1),
        );
        assert!(error.contains("mystic") && error.contains("missing_power"));

        let error = invalid(
            "unknown starting recipes must be rejected",
            file().replacen(
                "recipes: [\"methane_pouch\"]",
                "recipes: [\"missing_recipe\"]",
                1,
            ),
        );
        assert!(error.contains("rogue") && error.contains("missing_recipe"));

        let error = invalid(
            "out-of-range ranks must be rejected",
            file().replacen("vitality: 17", "vitality: 0", 1),
        );
        assert!(error.contains("soldier") && error.contains("Vitality"));

        let error = invalid(
            "two-handed main hands must leave the off hand empty",
            file().replacen(
                "(slot: Body, item: \"robes\")",
                "(slot: Body, item: \"robes\"), (slot: OffHand, item: \"light_shield\")",
                1,
            ),
        );
        assert!(error.contains("mystic") && error.contains("both hands"));

        let error = invalid(
            "gear above the background's Strength must be rejected",
            file().replacen("strength: 17", "strength: 1", 1),
        );
        assert!(error.contains("soldier") && error.contains("Strength"));
    }

    #[test]
    fn duplicate_and_missing_backgrounds_are_rejected() {
        let mut duplicated = catalog();
        let soldier = duplicated
            .backgrounds
            .iter()
            .find(|entry| entry.id == BackgroundId::Soldier)
            .expect("soldier ships in the catalog")
            .clone();
        duplicated.backgrounds.push(soldier);
        let error = duplicated
            .validate(test_items(), test_powers(), test_recipes())
            .expect_err("duplicate backgrounds must be rejected");
        assert!(error.contains("soldier") && error.contains("duplicate"));

        let mut missing = catalog();
        missing
            .backgrounds
            .retain(|entry| entry.id != BackgroundId::Guard);
        let error = missing
            .validate(test_items(), test_powers(), test_recipes())
            .expect_err("missing backgrounds must be rejected");
        assert!(error.contains("guard") && error.contains("missing"));
    }

    #[test]
    fn scrip_tiers_grant_nothing_for_none_and_rise_with_tier() {
        let catalog = catalog();
        assert_eq!(catalog.scrip_for(ScripTier::None), Scrip(0));
        assert!(catalog.scrip_for(ScripTier::Low).get() > 0);
        assert!(
            catalog.scrip_for(ScripTier::Low) <= catalog.scrip_for(ScripTier::Medium)
                && catalog.scrip_for(ScripTier::Medium) <= catalog.scrip_for(ScripTier::High)
        );

        let error = invalid(
            "the None tier must grant nothing",
            file().replacen("none: 0", "none: 5", 1),
        );
        assert!(error.contains("None"));

        let error = invalid(
            "tiers must not decrease",
            file().replacen("medium: 75", "medium: 10", 1),
        );
        assert!(error.contains("Low") || error.contains("decrease"));
    }
}
