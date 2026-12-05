//! Player progression built on the shared actor level type.
use std::collections::BTreeMap;

use bevy::prelude::*;
use strum::VariantArray;

use crate::{
    attributes::{AttributeId, AttributeRanks, DEFAULT_RANK, MAX_RANK},
    food::Meal,
    level::Level,
};

const POINTS_PER_LEVEL: u32 = 3;

/// Player progression state that is saved, restored, and advanced together.
///
/// Level gains and their unspent attribute points share an owner and lifecycle,
/// so keeping them together avoids coordinating separate components.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct CharacterProgress {
    pub(crate) level: Level,
    pub(crate) unspent: u32,
}

impl Default for CharacterProgress {
    fn default() -> Self {
        Self {
            level: Level::FIRST,
            unspent: 0,
        }
    }
}

impl CharacterProgress {
    /// Record an absolute level and grant points for each newly reached level.
    pub(crate) fn advance_to(&mut self, level: Level) -> u32 {
        if level <= self.level || !level.is_valid() {
            return 0;
        }
        let previous_points = self.unspent;
        let points = (level.get() - self.level.get()).saturating_mul(POINTS_PER_LEVEL);
        self.level = level;
        self.unspent = self.unspent.saturating_add(points);
        self.unspent - previous_points
    }
}

#[derive(
    Clone,
    Default,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedProgress {
    ranks: BTreeMap<String, u8>,
    progress: CharacterProgress,
}

impl SavedProgress {
    pub(crate) fn level(&self) -> Level {
        self.progress.level
    }

    pub(crate) fn capture(ranks: &AttributeRanks, progress: CharacterProgress) -> Self {
        Self {
            ranks: AttributeId::VARIANTS
                .iter()
                .map(|id| (id.key().into(), ranks.rank(*id)))
                .collect(),
            progress,
        }
    }

    pub(crate) fn ranks(&self) -> AttributeRanks {
        let mut rank_array = [0; AttributeId::VARIANTS.len()];
        for (i, rank) in rank_array.iter_mut().enumerate() {
            let attr = AttributeId::VARIANTS
                .get(i)
                .expect("Index is always within variant bounds");
            *rank = self.ranks.get(attr.key()).copied().unwrap_or(DEFAULT_RANK);
        }
        AttributeRanks::from_array(rank_array)
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.progress.level.is_valid()
            && self
                .ranks
                .values()
                .all(|rank| (1..=MAX_RANK).contains(rank))
    }

    /// Construct all player capabilities before the first gameplay tick.
    /// A loaded checkpoint starts with full pools at the limits from its
    /// restored ranks and meal.
    pub(crate) fn player_components(&self, meal: Meal) -> impl Bundle {
        let ranks = self.ranks();
        let effects = ranks.effects().with_meal(meal);
        (
            ranks.actor_components_with_effects(&effects),
            effects.focus_components(),
            self.progress,
            meal,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_rank_round_trips_and_missing_focus_uses_the_default() {
        let ranks = AttributeRanks::default().with_rank(AttributeId::Focus, 8);
        let saved = SavedProgress::capture(&ranks, CharacterProgress::default());
        assert_eq!(saved.ranks().rank(AttributeId::Focus), 8);
        let mut legacy = saved;
        legacy.ranks.remove(AttributeId::Focus.key());
        assert_eq!(legacy.ranks().rank(AttributeId::Focus), DEFAULT_RANK);
        assert!(legacy.is_valid());
    }

    #[test]
    fn charm_rank_round_trips_and_missing_charm_uses_the_default() {
        let ranks = AttributeRanks::default().with_rank(AttributeId::Charm, 12);
        let saved = SavedProgress::capture(&ranks, CharacterProgress::default());
        assert_eq!(saved.ranks().rank(AttributeId::Charm), 12);
        let mut legacy = saved;
        legacy.ranks.remove(AttributeId::Charm.key());
        assert_eq!(legacy.ranks().rank(AttributeId::Charm), DEFAULT_RANK);
        assert!(legacy.is_valid());
    }
}
