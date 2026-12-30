use super::{BackgroundId, Backgrounds, Items, Powers, Recipes, StartingInputs};
use crate::{
    attributes::{AttributeId, AttributeRanks},
    crafting::KnownRecipes,
    equipment::Equipment,
    inventory::Inventory,
    powers::KnownPowers,
    trading::Scrip,
};

/// Runtime state materialized from validated authored starting inputs.
pub struct StartingState {
    pub ranks: AttributeRanks,
    pub inventory: Inventory,
    pub equipment: Equipment,
    pub powers: KnownPowers,
    pub recipes: KnownRecipes,
    pub scrip: Scrip,
}

/// Convert shared authored inputs into the gameplay types owned by their systems.
pub fn build_starting_state(
    backgrounds: &Backgrounds,
    id: BackgroundId,
    items: &Items,
    powers: &Powers,
    recipes: &Recipes,
) -> StartingState {
    let inputs: StartingInputs = backgrounds
        .starting_inputs(id, items, powers, recipes)
        .expect("background starting inputs must validate before character creation");
    let ranks = [
        AttributeId::Vitality,
        AttributeId::Endurance,
        AttributeId::Agility,
        AttributeId::Strength,
        AttributeId::Marksmanship,
        AttributeId::Focus,
        AttributeId::Charm,
    ]
    .into_iter()
    .fold(AttributeRanks::default(), |ranks, attribute| {
        ranks.with_rank(attribute, inputs.ranks.rank(attribute))
    });
    let (inventory, equipment) =
        super::loadout::materialize_loadout(&inputs.loadout, &ranks, items);
    let active = inputs.powers.first().copied();
    StartingState {
        ranks,
        inventory,
        equipment,
        powers: KnownPowers {
            known: inputs.powers.into_iter().collect(),
            active,
        },
        recipes: KnownRecipes(inputs.recipes.into_iter().collect()),
        scrip: Scrip(inputs.scrip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{test_backgrounds, test_items, test_powers, test_recipes};
    use std::collections::BTreeSet;

    #[test]
    fn materializes_the_cataloged_starting_state_for_every_background() {
        let backgrounds = test_backgrounds();
        let items = test_items();
        let powers = test_powers();
        let recipes = test_recipes();
        for id in backgrounds.ordered() {
            let inputs = backgrounds
                .starting_inputs(id, items, powers, recipes)
                .expect("validated starting inputs");
            let state = build_starting_state(&backgrounds, id, items, powers, recipes);
            for attribute in [
                AttributeId::Vitality,
                AttributeId::Endurance,
                AttributeId::Agility,
                AttributeId::Strength,
                AttributeId::Marksmanship,
                AttributeId::Focus,
                AttributeId::Charm,
            ] {
                assert_eq!(state.ranks.rank(attribute), inputs.ranks.rank(attribute));
            }
            for (slot, item) in inputs.loadout.slots() {
                assert_eq!(state.equipment.get(*slot), Some(*item));
            }
            for stack in inputs.loadout.stacks() {
                assert_eq!(state.inventory.count(stack.item), stack.quantity);
            }
            let expected_powers: BTreeSet<_> = inputs.powers.iter().copied().collect();
            assert_eq!(state.powers.known, expected_powers);
            assert_eq!(state.powers.active, inputs.powers.first().copied());
            let expected_recipes: BTreeSet<_> = inputs.recipes.iter().copied().collect();
            assert_eq!(state.recipes.0, expected_recipes);
            assert_eq!(state.scrip, Scrip(inputs.scrip));
        }
    }
}
