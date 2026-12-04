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

    pub(crate) fn validate(&self, items: &Items) -> Result<(), String> {
        for recipe in self.0.values() {
            let mut seen = BTreeSet::new();
            if recipe.ingredients.is_empty() {
                return Err(format!("Recipe {} has no ingredients", recipe.id));
            }
            for stack in recipe.ingredients.iter().chain([&recipe.output]) {
                if stack.quantity == 0 || !items.ids().any(|id| id == stack.item) {
                    return Err(format!(
                        "Recipe {} has an invalid item or quantity",
                        recipe.id
                    ));
                }
            }
            for stack in &recipe.ingredients {
                if !seen.insert(stack.item) {
                    return Err(format!("Recipe {} repeats an ingredient", recipe.id));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    pub(crate) id: ContentId,
    pub(crate) station: RecipeStation,
    pub(crate) ingredients: Vec<RecipeStack>,
    pub(crate) output: RecipeStack,
}

#[derive(Clone, Copy, Deserialize)]
pub(crate) enum RecipeStation {
    CookingPot,
    CraftingStation,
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
        for ron in [
            r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"missing",quantity:1)],output:(item:"scrap",quantity:1))]"#,
            r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:0)],output:(item:"scrap",quantity:1))]"#,
            r#"[(id:"bad",station:CraftingStation,ingredients:[(item:"scrap",quantity:1)],output:(item:"missing",quantity:1))]"#,
        ] {
            let recipes: Recipes = ron::from_str(ron).expect("valid recipe syntax");
            assert!(recipes.validate(crate::content::test_items()).is_err());
        }
    }
}
