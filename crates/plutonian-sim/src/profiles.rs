use plutonian_content::{BackgroundId, Backgrounds, Items, Powers, Recipes};
use plutonian_game::{
    attributes::AttributeRanks, content::build_starting_state, equipment::Equipment,
};

/// Authored starting ranks and equipment for one background.
///
/// Display names are resolved from the backgrounds catalog by ID at the
/// point of use, so a profile carries no catalog text of its own.
pub(crate) struct StartingProfile {
    pub(crate) id: BackgroundId,
    pub(crate) ranks: AttributeRanks,
    pub(crate) equipment: Equipment,
}

impl StartingProfile {
    /// Resolve every background's starting state once, in authored order,
    /// retaining only the ranks and equipment the report sections consume.
    pub(crate) fn prepare(
        backgrounds: &Backgrounds,
        items: &Items,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Vec<Self> {
        backgrounds
            .ordered()
            .map(|id| {
                let state = build_starting_state(backgrounds, id, items, powers, recipes);
                Self {
                    id,
                    ranks: state.ranks,
                    equipment: state.equipment,
                }
            })
            .collect()
    }
}
