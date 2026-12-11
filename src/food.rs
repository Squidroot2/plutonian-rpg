//! The player's one meal and its pool bonuses until the next sleep.

use crate::{
    GameState,
    combat::Dead,
    content::{ItemKind, Items},
    inventory::{Inventory, InventoryKey, InventoryNotice},
    player::Player,
    quest::{QuestAction, QuestJournal},
};
use bevy::prelude::*;

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(crate) enum PoolBonus {
    Fortify(u16),
    Quicken(f64),
}

impl PoolBonus {
    pub(crate) fn apply(self, maximum: &mut f64, per_second: &mut f64) {
        match self {
            Self::Fortify(points) => *maximum += f64::from(points),
            Self::Quicken(rate) => *per_second += rate,
        }
    }

    fn is_valid(self) -> bool {
        match self {
            Self::Fortify(points) => points > 0,
            Self::Quicken(rate) => rate.is_finite() && rate > 0.0,
        }
    }

    fn describe(self, pool: &str) -> String {
        match self {
            Self::Fortify(points) => format!("+{points} max {pool}"),
            Self::Quicken(rate) => format!("+{rate} {pool}/s"),
        }
    }
}

#[derive(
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
#[serde(default, deny_unknown_fields)]
pub(crate) struct MealEffects {
    pub(crate) health: Option<PoolBonus>,
    pub(crate) stamina: Option<PoolBonus>,
    pub(crate) uumma: Option<PoolBonus>,
}

impl MealEffects {
    pub(crate) fn is_valid(self) -> bool {
        let bonuses = [self.health, self.stamina, self.uumma];
        bonuses.iter().any(Option::is_some)
            && bonuses.into_iter().flatten().all(PoolBonus::is_valid)
    }

    pub(crate) fn describe(self) -> String {
        [
            ("health", self.health),
            ("stamina", self.stamina),
            ("Uumma", self.uumma),
        ]
        .into_iter()
        .filter_map(|(pool, bonus)| Some(bonus?.describe(pool)))
        .collect::<Vec<_>>()
        .join(", ")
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
pub(crate) struct Meal(Option<MealEffects>);

impl Meal {
    #[cfg(test)]
    pub(crate) fn eaten(effects: MealEffects) -> Self {
        Self(Some(effects))
    }

    pub(crate) fn has_eaten(self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn effects(self) -> MealEffects {
        self.0.unwrap_or_default()
    }

    pub(crate) fn is_valid(self) -> bool {
        self.0.is_none_or(MealEffects::is_valid)
    }
}

#[derive(Event)]
pub(crate) struct EatFood(pub(crate) InventoryKey);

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
        if item == ItemKind::BraisedWorm {
            journal.record(QuestAction::AteBraisedWorm);
        }
        notice.0 = format!(
            "Ate {}. The effects last until you sleep.",
            items[item].name()
        );
    }
}
