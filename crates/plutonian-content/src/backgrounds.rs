use crate::{
    AttributeId, Catalog, ContentId, EquipmentSlot, GearEntry, ItemKind, Items, LoadoutPlan,
    LoadoutRanks, Pickup, Powers, Recipes, StackPolicy, plan_loadout,
};
use serde::Deserialize;
use std::collections::BTreeSet;
use strum::VariantArray;

/// The eight starting professions a new character picks from after name entry.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(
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

/// Starting scrip tier named by a background.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
enum ScripTier {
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
    const fn grant(self, tier: ScripTier) -> u64 {
        match tier {
            ScripTier::None => self.none,
            ScripTier::Low => self.low,
            ScripTier::Medium => self.medium,
            ScripTier::High => self.high,
        }
    }
}

/// Attribute ranks authored for one background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartingRanks {
    values: [u8; 7],
}

impl StartingRanks {
    /// The authored rank for the requested attribute.
    pub const fn rank(self, attribute: AttributeId) -> u8 {
        match attribute {
            AttributeId::Vitality => self.values[0],
            AttributeId::Endurance => self.values[1],
            AttributeId::Agility => self.values[2],
            AttributeId::Strength => self.values[3],
            AttributeId::Marksmanship => self.values[4],
            AttributeId::Focus => self.values[5],
            AttributeId::Charm => self.values[6],
        }
    }

    /// The ranks consulted by the shared gear planner.
    pub const fn loadout(self) -> LoadoutRanks {
        LoadoutRanks {
            strength: self.rank(AttributeId::Strength),
            marksmanship: self.rank(AttributeId::Marksmanship),
        }
    }
}

/// Validated, engine-free inputs for constructing a character's starting state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartingInputs {
    pub ranks: StartingRanks,
    pub loadout: LoadoutPlan,
    /// Authored order is kept so the first starting Power remains active.
    pub powers: Vec<ContentId>,
    pub recipes: Vec<ContentId>,
    pub scrip: u64,
}

/// Authored starting professions and their shared scrip tiers.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Deserialize)]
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
    gear: Vec<GearEntry>,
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
    fn build(&self) -> Result<StartingRanks, String> {
        let values = [
            self.vitality,
            self.endurance,
            self.agility,
            self.strength,
            self.marksmanship,
            self.focus,
            self.charm,
        ];
        for (id, rank) in [
            AttributeId::Vitality,
            AttributeId::Endurance,
            AttributeId::Agility,
            AttributeId::Strength,
            AttributeId::Marksmanship,
            AttributeId::Focus,
            AttributeId::Charm,
        ]
        .into_iter()
        .zip(values)
        {
            if !(1..=crate::MAX_RANK).contains(&rank) {
                return Err(format!("{id:?} must be in 1..={}", crate::MAX_RANK));
            }
        }
        Ok(StartingRanks { values })
    }
}

impl BackgroundDefinition {
    fn starting_inputs(
        &self,
        scrip: ScripAmounts,
        items: &Items,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Result<StartingInputs, String> {
        if self.name.trim().is_empty()
            || self.description.trim().is_empty()
            || self.theme.trim().is_empty()
        {
            return Err("Name, description, and theme are required".into());
        }
        let ranks = self.ranks.build()?;
        let loadout = plan_loadout(
            &self.gear,
            ranks.loadout(),
            &self.inventory,
            items,
            "gear",
            "inventory",
            StackPolicy::Ordinary,
        )?;
        for (index, &id) in self.powers.iter().enumerate() {
            powers
                .get(id)
                .map_err(|error| format!("field powers[{index}]: {error}"))?;
        }
        for (index, &id) in self.recipes.iter().enumerate() {
            recipes
                .get(id)
                .ok_or_else(|| format!("field recipes[{index}]: Missing recipe definition {id}"))?;
        }
        Ok(StartingInputs {
            ranks,
            loadout,
            powers: self.powers.clone(),
            recipes: self.recipes.clone(),
            scrip: scrip.grant(self.scrip),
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

    /// Background IDs in authored character creation order.
    pub fn ordered(&self) -> impl Iterator<Item = BackgroundId> + '_ {
        self.backgrounds.iter().map(|entry| entry.id)
    }

    pub fn name(&self, id: BackgroundId) -> &str {
        &self.get(id).name
    }

    pub fn description(&self, id: BackgroundId) -> &str {
        &self.get(id).description
    }

    pub fn power_ids(&self, id: BackgroundId) -> &[ContentId] {
        &self.get(id).powers
    }

    pub fn gear(&self, id: BackgroundId) -> impl Iterator<Item = (EquipmentSlot, ItemKind)> {
        self.get(id)
            .gear
            .iter()
            .map(|piece| (piece.slot, piece.item))
    }

    /// Resolve a background and validate all its starting references and loadout.
    pub fn starting_inputs(
        &self,
        id: BackgroundId,
        items: &Items,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Result<StartingInputs, String> {
        self.get(id)
            .starting_inputs(self.scrip, items, powers, recipes)
            .map_err(|error| format!("{} entry {}: {error}", Self::PATH, id.key()))
    }

    pub fn validate(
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
                .starting_inputs(self.scrip, items, powers, recipes)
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

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_test_loadout(
        &mut self,
        id: BackgroundId,
        strength: u8,
        marksmanship: u8,
        gear: Vec<GearEntry>,
        inventory: Vec<Pickup>,
    ) {
        let entry = self.entry_mut(id);
        entry.ranks.strength = strength;
        entry.ranks.marksmanship = marksmanship;
        entry.gear = gear;
        entry.inventory = inventory;
    }

    #[cfg(any(test, feature = "test-support"))]
    fn entry_mut(&mut self, id: BackgroundId) -> &mut BackgroundDefinition {
        self.backgrounds
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("every background ships in the catalog")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{test_items, test_powers, test_recipes};
    use std::collections::BTreeSet;

    fn catalog() -> Backgrounds {
        crate::test_support::test_backgrounds().clone()
    }

    fn invalid(mutate: impl FnOnce(&mut Backgrounds)) -> String {
        let mut catalog = catalog();
        mutate(&mut catalog);
        catalog
            .validate(test_items(), test_powers(), test_recipes())
            .expect_err("mutated background catalog is invalid")
    }

    #[test]
    fn preserves_authored_order_and_validates_starting_inputs_for_every_background() {
        let catalog = catalog();
        catalog
            .validate(test_items(), test_powers(), test_recipes())
            .expect("shipped backgrounds validate");
        let authored_order: Vec<_> = catalog.ordered().collect();
        assert_eq!(authored_order.len(), BackgroundId::VARIANTS.len());
        for id in authored_order {
            let inputs = catalog
                .starting_inputs(id, test_items(), test_powers(), test_recipes())
                .expect("each background has valid starting inputs");
            let powers: BTreeSet<_> = inputs.powers.iter().copied().collect();
            assert_eq!(powers.len(), inputs.powers.len());
            assert!(inputs.ranks.rank(AttributeId::Vitality) >= 1);
        }
    }

    #[test]
    fn starting_inputs_preserve_each_authored_background() {
        let catalog = catalog();
        for background in &catalog.backgrounds {
            let inputs = catalog
                .starting_inputs(background.id, test_items(), test_powers(), test_recipes())
                .expect("authored background inputs validate");
            let authored_ranks = [
                (AttributeId::Vitality, background.ranks.vitality),
                (AttributeId::Endurance, background.ranks.endurance),
                (AttributeId::Agility, background.ranks.agility),
                (AttributeId::Strength, background.ranks.strength),
                (AttributeId::Marksmanship, background.ranks.marksmanship),
                (AttributeId::Focus, background.ranks.focus),
                (AttributeId::Charm, background.ranks.charm),
            ];
            for (attribute, authored_rank) in authored_ranks {
                assert_eq!(
                    inputs.ranks.rank(attribute),
                    authored_rank,
                    "{} {attribute:?}",
                    background.id.key()
                );
            }

            let expected_loadout = plan_loadout(
                &background.gear,
                inputs.ranks.loadout(),
                &background.inventory,
                test_items(),
                "gear",
                "inventory",
                StackPolicy::Ordinary,
            )
            .expect("authored loadout plans");
            assert_eq!(
                inputs.loadout,
                expected_loadout,
                "{} loadout",
                background.id.key()
            );
            assert_eq!(
                inputs.powers,
                background.powers,
                "{} powers",
                background.id.key()
            );
            assert_eq!(
                inputs.recipes,
                background.recipes,
                "{} recipes",
                background.id.key()
            );
            assert_eq!(
                inputs.scrip,
                catalog.scrip.grant(background.scrip),
                "{} scrip",
                background.id.key()
            );
        }
    }

    #[test]
    fn rejects_unknown_starting_powers_recipes_and_invalid_loadout_ranks() {
        let error = invalid(|catalog| {
            catalog
                .entry_mut(BackgroundId::Mystic)
                .powers
                .push(ContentId::new("missing_power"));
        });
        assert!(
            error.contains("mystic") && error.contains("missing_power"),
            "{error}"
        );

        let error = invalid(|catalog| {
            catalog
                .entry_mut(BackgroundId::Rogue)
                .recipes
                .push(ContentId::new("missing_recipe"));
        });
        assert!(
            error.contains("rogue") && error.contains("missing_recipe"),
            "{error}"
        );

        let error = invalid(|catalog| {
            catalog.entry_mut(BackgroundId::Soldier).ranks.vitality = 0;
        });
        assert!(
            error.contains("soldier") && error.contains("Vitality"),
            "{error}"
        );
    }

    #[test]
    fn rejects_duplicate_or_missing_backgrounds_and_decreasing_scrip_tiers() {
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
        assert!(
            error.contains("soldier") && error.contains("duplicate"),
            "{error}"
        );

        let error = invalid(|catalog| {
            catalog
                .backgrounds
                .retain(|entry| entry.id != BackgroundId::Guard);
        });
        assert!(
            error.contains("guard") && error.contains("missing"),
            "{error}"
        );

        let error = invalid(|catalog| {
            catalog.scrip.low = catalog.scrip.medium + 1;
        });
        assert!(error.contains("decrease"), "{error}");

        let error = invalid(|catalog| {
            catalog.scrip.none = 1;
        });
        assert!(error.contains("None"), "{error}");
    }
}
