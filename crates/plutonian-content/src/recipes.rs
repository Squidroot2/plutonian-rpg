use crate::{Catalog, ContentId, HasSkill, ItemKind, Items, Skills};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone)]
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

    pub fn validate(&self, items: &Items) -> Result<(), String> {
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
                // ingredient: spending it would strand its issuance record
                // with no copy anywhere. Consumption policy lives here,
                // separate from uniqueness custody checks in the save layer.
                if items[stack.item].is_unique_transferable() {
                    return Err(format!(
                        "Recipe {} field ingredients[{index}].item: {} is uniquely transferable and cannot be consumed by crafting",
                        recipe.id, stack.item
                    ));
                }
            }
            // Crafting cannot mint a unique quest item or another copy of a
            // uniquely transferable item.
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

    /// Cross-catalog check for skill requirements. Run this with the Skills stage.
    pub fn validate_skill_requirements(&self, skills: &Skills) -> Result<(), String> {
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

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: ContentId,
    pub station: RecipeStation,
    pub ingredients: Vec<RecipeStack>,
    pub output: RecipeStack,
    /// Optional confirmed-rank access requirement alongside recipe knowledge and station reach.
    #[serde(default)]
    pub requires_skill: Option<HasSkill>,
}

#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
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
    use crate::test_support::{test_items, test_skills};

    #[test]
    fn rejects_invalid_recipe_items_quantities_and_unique_items() {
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
            let error = recipes.validate(test_items()).expect_err("invalid recipe");
            assert!(
                error.contains("Recipe bad") && error.contains(expected),
                "{error}"
            );
        }
    }

    #[test]
    fn skill_requirements_must_name_reachable_ranks() {
        let recipe = |minimum_rank| {
            let ron = format!(
                r#"[(id:"gated",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"scrap",quantity:1),requires_skill:Some((id:"footwork",minimum_rank:{minimum_rank})))]"#
            );
            ron::from_str::<Recipes>(&ron).expect("valid recipe syntax")
        };
        let reachable = recipe(1);
        reachable
            .validate_skill_requirements(test_skills())
            .expect("reachable recipe requirement validates");
        let unreachable = recipe(u8::MAX);
        let error = unreachable
            .validate_skill_requirements(test_skills())
            .expect_err("a rank above the skill's cap is unreachable");
        for needle in ["gated", "requires_skill", "rank"] {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}
