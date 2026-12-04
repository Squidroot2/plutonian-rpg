use super::{Catalog, ContentId, ItemKind, Items};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Asset, TypePath, Resource, Clone)]
pub(crate) struct Recipes(BTreeMap<ContentId, Recipe>);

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
    pub(crate) fn get(&self, id: ContentId) -> Option<&Recipe> {
        self.0.get(&id)
    }

    #[cfg(feature = "smoke")]
    pub(crate) fn insert_fixture(&mut self, recipe: Recipe) {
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
            for stack in recipe.ingredients.iter().chain([&recipe.output]) {
                items
                    .require(stack.item)
                    .map_err(|error| format!("Recipe {}: {error}", recipe.id))?;
                if stack.quantity == 0 {
                    return Err(format!(
                        "Recipe {} item {} has zero quantity",
                        recipe.id, stack.item
                    ));
                }
            }
            for stack in &recipe.ingredients {
                if !seen.insert(stack.item) {
                    return Err(format!(
                        "Recipe {} repeats ingredient {}",
                        recipe.id, stack.item
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn test_recipes() -> &'static Recipes {
    static RECIPES: std::sync::OnceLock<Recipes> = std::sync::OnceLock::new();
    RECIPES.get_or_init(|| {
        let recipes: Recipes = ron::from_str(include_str!("../../data/recipes/catalog.recipe.ron"))
            .expect("bundled recipe catalog");
        recipes
            .validate(crate::content::test_items())
            .expect("bundled recipes are valid");
        recipes
    })
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    pub(crate) id: ContentId,
    pub(crate) station: RecipeStation,
    pub(crate) ingredients: Vec<RecipeStack>,
    pub(crate) output: RecipeStack,
}

#[derive(Component, Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum RecipeStation {
    CookingPot,
    CraftingStation,
}

impl RecipeStation {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::CookingPot => "Cooking pot",
            Self::CraftingStation => "Crafting station",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecipeStack {
    pub(crate) item: ItemKind,
    pub(crate) quantity: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_items_and_zero_quantities() {
        for (ron, expected) in [
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"missing",quantity:1)],output:(item:"scrap",quantity:1))]"#,
                "Missing item definition missing",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:0)],output:(item:"scrap",quantity:1))]"#,
                "item scrap has zero quantity",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"missing",quantity:1))]"#,
                "Missing item definition missing",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"scrap",quantity:0))]"#,
                "item scrap has zero quantity",
            ),
            (
                r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1),(item:"scrap",quantity:1)],output:(item:"scrap",quantity:1))]"#,
                "repeats ingredient scrap",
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
}
