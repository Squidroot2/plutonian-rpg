//! Learned recipes and the atomic crafting operation.

use std::collections::BTreeSet;

use bevy::prelude::*;

use crate::{
    content::{ContentId, ItemKind, Recipes},
    inventory::Inventory,
    player::Player,
};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KnownRecipes(pub(crate) BTreeSet<ContentId>);

impl KnownRecipes {
    pub(crate) fn learn(&mut self, id: ContentId) {
        self.0.insert(id);
    }

    pub(crate) fn knows(&self, id: ContentId) -> bool {
        self.0.contains(&id)
    }
}

#[derive(Event)]
pub(crate) struct CraftRequest(pub(crate) ContentId);

/// Emitted only for successful crafting, never for purchases or other item gains.
#[derive(Event)]
pub(crate) struct Crafted {
    pub(crate) item: ItemKind,
    pub(crate) quantity: u32,
}

fn craft(
    request: On<CraftRequest>,
    recipes: Res<Recipes>,
    mut players: Query<(&KnownRecipes, &mut Inventory), With<Player>>,
    mut commands: Commands,
) {
    let Ok((known, mut inventory)) = players.single_mut() else {
        return;
    };
    let Some(recipe) = recipes.get(request.0).filter(|_| known.knows(request.0)) else {
        return;
    };
    let mut result = inventory.clone();
    for ingredient in &recipe.ingredients {
        if !result.remove(ingredient.item, ingredient.quantity) {
            return;
        }
    }
    if !result.add(recipe.output.item, recipe.output.quantity) {
        return;
    }
    *inventory = result;
    commands.trigger(Crafted {
        item: recipe.output.item,
        quantity: recipe.output.quantity,
    });
}

pub(crate) struct CraftingPlugin;

impl Plugin for CraftingPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(craft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Crafts(Vec<(ItemKind, u32)>);

    #[test]
    fn only_successful_crafts_consume_and_emit() {
        let recipes: Recipes =
            ron::from_str(include_str!("../data/recipes/catalog.recipe.ron")).expect("recipe data");
        let id = ContentId::new("methane_pouch");
        let recipe = recipes.get(id).expect("methane pouch recipe").clone();
        let mut app = App::new();
        app.insert_resource(recipes)
            .init_resource::<Crafts>()
            .add_plugins(CraftingPlugin)
            .add_observer(|event: On<Crafted>, mut crafts: ResMut<Crafts>| {
                crafts.0.push((event.item, event.quantity));
            });
        let player = app.world_mut().spawn(Player::default()).id();
        for ingredient in &recipe.ingredients {
            assert!(
                app.world_mut()
                    .get_mut::<Inventory>(player)
                    .expect("inventory")
                    .add(ingredient.item, ingredient.quantity)
            );
        }
        let before = app
            .world()
            .get::<Inventory>(player)
            .expect("inventory")
            .stacks
            .clone();
        app.world_mut().trigger(CraftRequest(id));
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("inventory")
                .stacks,
            before
        );
        app.world_mut()
            .get_mut::<KnownRecipes>(player)
            .expect("known recipes")
            .learn(id);
        for short in &recipe.ingredients {
            let before = {
                let mut bag = app
                    .world_mut()
                    .get_mut::<Inventory>(player)
                    .expect("inventory");
                assert!(bag.remove(short.item, short.quantity));
                bag.stacks.clone()
            };
            app.world_mut().trigger(CraftRequest(id));
            let mut bag = app
                .world_mut()
                .get_mut::<Inventory>(player)
                .expect("inventory");
            assert_eq!(bag.stacks, before);
            assert!(bag.add(short.item, short.quantity));
        }
        assert!(app.world().resource::<Crafts>().0.is_empty());
        app.world_mut().trigger(CraftRequest(id));
        app.world_mut().flush();
        let bag = app.world().get::<Inventory>(player).expect("inventory");
        for ingredient in &recipe.ingredients {
            assert_eq!(bag.count(ingredient.item), 0);
        }
        assert_eq!(bag.count(recipe.output.item), recipe.output.quantity);
        assert_eq!(
            app.world().resource::<Crafts>().0,
            vec![(recipe.output.item, recipe.output.quantity)]
        );
        app.world_mut().trigger(CraftRequest(id));
        assert_eq!(app.world().resource::<Crafts>().0.len(), 1);
        assert!(
            app.world_mut()
                .get_mut::<Inventory>(player)
                .expect("inventory")
                .add(recipe.output.item, 1)
        );
        assert_eq!(app.world().resource::<Crafts>().0.len(), 1);
    }
}
