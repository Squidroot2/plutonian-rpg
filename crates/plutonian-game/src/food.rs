//! The player's one meal and its pool bonuses until the next sleep.

use crate::{
    GameState,
    combat::Dead,
    content::Items,
    inventory::{Inventory, InventoryKey, InventoryNotice},
    player::Player,
    quest::QuestJournal,
};
use bevy::prelude::*;

pub use plutonian_content::{MealEffects, PoolBonus};

/// Add one meal bonus to a pool's maximum or per-second recovery.
pub(crate) fn apply_bonus(bonus: PoolBonus, maximum: &mut f64, per_second: &mut f64) {
    match bonus {
        PoolBonus::Fortify(points) => *maximum += f64::from(points),
        PoolBonus::Quicken(rate) => *per_second += rate,
    }
}

/// An active meal also marks the day's meal as spent. Save the applied
/// bonuses themselves so a checkpoint does not depend on later food tuning.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct Meal(Option<MealEffects>);

impl Meal {
    #[cfg(any(test, feature = "test-support"))]
    pub fn eaten(effects: MealEffects) -> Self {
        Self(Some(effects))
    }

    pub fn has_eaten(self) -> bool {
        self.0.is_some()
    }

    pub fn effects(self) -> MealEffects {
        self.0.unwrap_or_default()
    }

    pub(crate) fn is_valid(self) -> bool {
        self.0.is_none_or(MealEffects::is_valid)
    }
}

#[derive(Event)]
pub struct EatFood(pub InventoryKey);

pub(crate) fn eat_food(
    request: On<EatFood>,
    state: Res<State<GameState>>,
    next: Res<NextState<GameState>>,
    items: Res<Items>,
    mut players: Query<(&mut Inventory, &mut Meal), (With<Player>, Without<Dead>)>,
    mut notice: ResMut<InventoryNotice>,
    mut journal: ResMut<QuestJournal>,
) {
    if *state.get() != GameState::Playing || !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Ok((mut inventory, mut meal)) = players.single_mut() else {
        return;
    };
    let Some(item) = inventory.entry(request.0).map(|entry| entry.item) else {
        return;
    };
    let Some(effects) = items[item].food_effects() else {
        return;
    };
    if meal.has_eaten() {
        notice.0 = "You've already eaten today.".into();
    } else if inventory.take_entry(request.0, 1).is_some() {
        *meal = Meal(Some(effects));
        journal.record_consumption(item);
        notice.0 = format!(
            "Ate {}. The effects last until you sleep.",
            items[item].name()
        );
    }
}
