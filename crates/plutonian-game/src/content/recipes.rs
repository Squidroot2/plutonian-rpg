use super::{Catalog, ContentId, ItemKind, Items, Skills};
use crate::skills::{HasSkill, SkillRanks};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Asset, TypePath, Resource, Clone)]
pub struct Recipes(BTreeMap<ContentId, Recipe>);

impl<'de> Deserialize<'de> for Recipes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let mut entries = BTreeMap::new();
        for recipe in Vec::<Recipe>::deserialize(deserializer)? {
            let id = recipe.id;
            if entries.insert(id, recipe).is_some() {
                return Err(D::Error::custom(format!("Duplicate recipe ID {id}")));
            }
        }
        Ok(Self(entries))
    }
}

impl Catalog for Recipes {
    const PATH: &'static str = "data://recipes/catalog.recipe.ron";
    const EXTENSION: &'static str = "recipe.ron";
}

impl Recipes {
    pub fn get(&self, id: ContentId) -> Option<&Recipe> {
        self.0.get(&id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Recipe> {
        self.0.values()
    }

    pub fn insert_fixture(&mut self, recipe: Recipe) {
        assert!(
            self.0.insert(recipe.id, recipe).is_none(),
            "capture recipe IDs must not replace authored recipes"
        );
    }

    pub(crate) fn validate(&self, items: &Items) -> Result<(), String> {
        for recipe in self.0.values() {
            let mut seen = BTreeSet::new();
            if recipe.ingredients.is_empty() {
                return Err(format!("Recipe {} has no ingredients", recipe.id));
            }
            for (field, stack) in recipe
                .ingredients
                .iter()
                .enumerate()
                .map(|(index, stack)| (format!("ingredients[{index}]"), stack))
                .chain([("output".to_owned(), &recipe.output)])
            {
                items
                    .require(stack.item)
                    .map_err(|error| format!("Recipe {} field {field}.item: {error}", recipe.id))?;
                if stack.quantity == 0 {
                    return Err(format!(
                        "Recipe {} field {field}.quantity: item {} has zero quantity",
                        recipe.id, stack.item
                    ));
                }
            }
            for (index, stack) in recipe.ingredients.iter().enumerate() {
                if !seen.insert(stack.item) {
                    return Err(format!(
                        "Recipe {} repeats ingredient {}",
                        recipe.id, stack.item
                    ));
                }
                // A uniquely transferable copy is never a consumable
                // ingredient: spending it would strand its issuance
                // record with no copy anywhere. Consumption policy
                // lives here in recipe validation, separate from the
                // uniqueness custody checks in the save layer.
                if items[stack.item].is_unique_transferable() {
                    return Err(format!(
                        "Recipe {} field ingredients[{index}].item: {} is uniquely transferable and cannot be consumed by crafting",
                        recipe.id, stack.item
                    ));
                }
            }
            // Nor can crafting mint one: unique quest items (and
            // transferable ones) are never recipe outputs.
            if recipe.output.item.is_unique_quest_item()
                || items[recipe.output.item].is_unique_transferable()
            {
                return Err(format!(
                    "Recipe {} field output.item: {} is a unique quest item and cannot be crafted",
                    recipe.id, recipe.output.item
                ));
            }
        }
        Ok(())
    }

    /// Cross-catalog check: every `requires_skill` must name a skill in
    /// the Orbit catalog at a rank the perk can actually reach.
    pub(crate) fn validate_skill_requirements(&self, skills: &Skills) -> Result<(), String> {
        for recipe in self.0.values() {
            if let Some(requirement) = recipe.requires_skill
                && let Err(error) = requirement.validate(skills)
            {
                return Err(format!(
                    "Recipe {} field requires_skill: {error}",
                    recipe.id
                ));
            }
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_recipes() -> &'static Recipes {
    static RECIPES: std::sync::OnceLock<Recipes> = std::sync::OnceLock::new();
    RECIPES.get_or_init(|| {
        let recipes: Recipes = plutonian_content::test_support::read_shipped();
        recipes
            .validate(crate::content::test_items())
            .expect("bundled recipes are valid");
        recipes
    })
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: ContentId,
    pub station: RecipeStation,
    pub ingredients: Vec<RecipeStack>,
    pub output: RecipeStack,
    /// Optional confirmed-rank access requirement, alongside knowing the
    /// recipe and reaching its station. Tutorial recipes leave this unset
    /// so every build can learn and craft them.
    #[serde(default)]
    pub requires_skill: Option<HasSkill>,
}

impl Recipe {
    /// Whether `ranks` satisfy this recipe's optional confirmed-rank
    /// requirement. The check reads confirmed ranks only — never a draft
    /// proposal — and an ungated recipe is open to every build.
    pub fn skill_requirement_met(&self, ranks: &SkillRanks) -> bool {
        self.requires_skill
            .is_none_or(|requirement| ranks.satisfies(requirement))
    }
}

#[derive(Component, Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum RecipeStation {
    CookingPot,
    CraftingStation,
}

impl RecipeStation {
    pub fn name(self) -> &'static str {
        match self {
            Self::CookingPot => "Cooking pot",
            Self::CraftingStation => "Crafting station",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeStack {
    pub item: ItemKind,
    pub quantity: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_items_and_zero_quantities() {
        for (ron, expected) in [
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"missing",quantity:1)],output:(item:"scrap",quantity:1))]"#,
                "field ingredients[0].item: Missing item definition missing",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:0)],output:(item:"scrap",quantity:1))]"#,
                "field ingredients[0].quantity: item scrap has zero quantity",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"missing",quantity:1))]"#,
                "field output.item: Missing item definition missing",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"scrap",quantity:0))]"#,
                "field output.quantity: item scrap has zero quantity",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1),(item:"scrap",quantity:1)],output:(item:"scrap",quantity:1))]"#,
                "repeats ingredient scrap",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"cellar_key",quantity:1)],output:(item:"scrap",quantity:1))]"#,
                "cellar_key is uniquely transferable and cannot be consumed",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"cellar_key",quantity:1))]"#,
                "cellar_key is a unique quest item and cannot be crafted",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"beacon_core",quantity:1))]"#,
                "beacon_core is a unique quest item and cannot be crafted",
            ),
        ] {
            let recipes: Recipes = ron::from_str(ron).expect("valid recipe syntax");
            let error = recipes
                .validate(crate::content::test_items())
                .expect_err("invalid recipe");
            assert!(
                error.contains("Recipe bad") && error.contains(expected),
                "{error}"
            );
        }
    }

    #[test]
    fn skill_requirement_names_the_recipe_field_and_missing_skill() {
        let recipes: Recipes = ron::from_str(
            r#"[(id:"gated",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"scrap",quantity:1),requires_skill:Some((id:"missing_perk",minimum_rank:1)))]"#,
        )
        .expect("valid recipe syntax");
        let error = recipes
            .validate_skill_requirements(crate::content::test_skills())
            .expect_err("a recipe requiring an unknown skill must be rejected");
        for needle in ["gated", "requires_skill", "missing_perk"] {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}
