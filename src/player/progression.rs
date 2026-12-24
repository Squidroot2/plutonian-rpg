//! Player progression built on the shared actor level type.
use std::collections::BTreeMap;

use bevy::prelude::*;
use strum::VariantArray;

use crate::{
    attributes::{AttributeId, AttributeRanks, DEFAULT_RANK, MAX_RANK},
    content::{ContentId, Skills},
    food::Meal,
    level::Level,
    skills::{SkillModifiers, SkillRanks, earned_skill_points, validate_learned_build},
};

const POINTS_PER_LEVEL: u32 = 3;

/// Player progression state that is saved, restored, and advanced together.
///
/// Level gains and their unspent attribute and skill points share an owner
/// and lifecycle, so keeping them together avoids coordinating separate
/// components. The skill pool lives here rather than beside the saved
/// `SkillRanks` because [`Self::advance_to`] grants into both pools in one
/// place, and every reader of the balance already reads this component.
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
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub(crate) struct CharacterProgress {
    pub(crate) level: Level,
    pub(crate) unspent: u32,
    /// Stored pool of unspent skill points: the single source of truth for
    /// the skill balance. Levelling grants into it, buying a rank spends
    /// from it, and views display it directly.
    pub(crate) skill_unspent: u32,
    /// Skill points granted from outside levelling and recorded in the
    /// granted total, so checkpoint validation can account for a pool
    /// raised above the level's earned budget. Ordinary levelling never
    /// changes it; a console grant records itself here (#780).
    pub(crate) granted_skill_points: u32,
}

impl Default for CharacterProgress {
    fn default() -> Self {
        Self {
            level: Level::FIRST,
            unspent: 0,
            skill_unspent: 0,
            granted_skill_points: 0,
        }
    }
}

impl CharacterProgress {
    /// Record an absolute level and grant points for each newly reached
    /// level: attribute points per level and one skill point per newly
    /// reached even level, each exactly once. Returns the attribute points
    /// granted; repeating the same or an older level grants nothing.
    pub(crate) fn advance_to(&mut self, level: Level) -> u32 {
        if level <= self.level || !level.is_valid() {
            return 0;
        }
        let previous_points = self.unspent;
        let points = (level.get() - self.level.get()).saturating_mul(POINTS_PER_LEVEL);
        let skill_points =
            earned_skill_points(level).saturating_sub(earned_skill_points(self.level));
        self.level = level;
        self.unspent = self.unspent.saturating_add(points);
        self.skill_unspent = self.skill_unspent.saturating_add(skill_points);
        self.unspent - previous_points
    }
}

#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
#[schemars(deny_unknown_fields)]
pub(crate) struct SavedProgress<S: Ord = ContentId> {
    ranks: BTreeMap<String, u8>,
    progress: CharacterProgress,
    skills: BTreeMap<S, u8>,
}

impl<S: Ord> Default for SavedProgress<S> {
    fn default() -> Self {
        Self {
            ranks: BTreeMap::new(),
            progress: CharacterProgress::default(),
            skills: BTreeMap::new(),
        }
    }
}

impl SavedProgress {
    pub(crate) fn level(&self) -> Level {
        self.progress.level
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(crate) fn progress(&self) -> CharacterProgress {
        self.progress
    }

    pub(crate) fn capture(
        ranks: &AttributeRanks,
        progress: CharacterProgress,
        skills: &SkillRanks,
    ) -> Self {
        Self {
            ranks: AttributeId::VARIANTS
                .iter()
                .map(|id| (id.key().into(), ranks.rank(*id)))
                .collect(),
            progress,
            skills: skills.iter().collect(),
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

    pub(crate) fn skill_ranks(&self) -> SkillRanks {
        let mut ranks = SkillRanks::default();
        for (&skill, &rank) in &self.skills {
            ranks.set_rank(skill, rank);
        }
        ranks
    }

    /// The saved pool of unspent skill points, exactly as stored beside the
    /// saved ranks and level.
    #[allow(
        dead_code,
        reason = "reconstructs the saved skill balance for #797 and #800 from the stored pool"
    )]
    pub(crate) fn skill_balance(&self) -> u32 {
        self.progress.skill_unspent
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.progress.level.is_valid()
            && self
                .ranks
                .values()
                .all(|rank| (1..=MAX_RANK).contains(rank))
            && self.skills.values().all(|&rank| rank > 0)
    }

    /// Validate confirmed perk ranks against `catalog` using the same build
    /// rules as purchases: known IDs, positive ranks within caps, permanent
    /// attribute minimums, centre reachability, and the stored skill-point
    /// account (spent ranks plus banked pool against earned plus granted).
    pub(crate) fn validate_skills(&self, catalog: &Skills) -> Result<(), String> {
        if let Some((&skill, _)) = self.skills.iter().find(|&(_, &rank)| rank == 0) {
            return Err(format!("skill {skill} has impossible rank 0"));
        }
        let skill_ranks = self.skill_ranks();
        validate_learned_build(
            catalog,
            &skill_ranks,
            &self.ranks(),
            self.progress.level,
            self.progress.skill_unspent,
            self.progress.granted_skill_points,
        )
        .map_err(|violations| {
            let details = violations
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            format!("Invalid saved skill build: {details}")
        })
    }

    pub(crate) fn to_wire(&self) -> SavedProgress<String> {
        SavedProgress {
            ranks: self.ranks.clone(),
            progress: self.progress,
            skills: self
                .skills
                .iter()
                .map(|(id, &rank)| (id.as_str().to_owned(), rank))
                .collect(),
        }
    }

    pub(crate) fn from_wire(wire: SavedProgress<String>) -> Result<Self, String> {
        let skills = wire
            .skills
            .into_iter()
            .map(|(id, rank)| Ok((ContentId::parse(&id)?, rank)))
            .collect::<Result<BTreeMap<_, _>, String>>()?;
        Ok(Self {
            ranks: wire.ranks,
            progress: wire.progress,
            skills,
        })
    }

    /// Construct all player capabilities before the first gameplay tick.
    /// A loaded checkpoint starts with full pools at the limits from its
    /// restored ranks and meal, plus derived passive skill modifiers.
    pub(crate) fn player_components(&self, meal: Meal, skills: &Skills) -> impl Bundle {
        let ranks = self.ranks();
        let effects = ranks.effects().with_meal(meal);
        let skill_ranks = self.skill_ranks();
        let skill_modifiers = SkillModifiers::derive(skills, &skill_ranks)
            .expect("validated saved skill ranks derive modifiers from the validated catalog");
        (
            ranks.actor_components_with_effects(&effects),
            effects.focus_components(),
            self.progress,
            skill_ranks,
            skill_modifiers,
            meal,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rank_round_trips_and_missing_rank_uses_the_default() {
        for id in AttributeId::VARIANTS {
            let ranks = AttributeRanks::default().with_rank(*id, 8);
            let saved = SavedProgress::capture(
                &ranks,
                CharacterProgress::default(),
                &SkillRanks::default(),
            );
            assert_eq!(saved.ranks().rank(*id), 8, "{}", id.name());
            let mut legacy = saved;
            legacy.ranks.remove(id.key());
            assert_eq!(legacy.ranks().rank(*id), DEFAULT_RANK, "{}", id.name());
            assert!(legacy.is_valid());
        }
    }

    #[test]
    fn skill_ranks_wire_round_trip_reject_bad_ids_and_reconstruct_balance() {
        let footwork = ContentId::new("footwork");
        let skills = SkillRanks::default().with_rank(footwork, 1);
        // Level 6 earned three points; one spent leaves two banked.
        let progress = CharacterProgress {
            level: Level::new(6).expect("valid level"),
            unspent: 4,
            skill_unspent: 2,
            granted_skill_points: 0,
        };
        let saved = SavedProgress::capture(&AttributeRanks::default(), progress, &skills);
        assert!(saved.is_valid());
        assert_eq!(saved.skill_ranks(), skills);
        assert_eq!(saved.skill_balance(), 2);

        let wire = saved.to_wire();
        assert_eq!(wire.skills.get("footwork"), Some(&1));
        let decoded = SavedProgress::from_wire(wire).expect("valid wire skill ID decodes");
        assert_eq!(decoded, saved);

        let mut bad_wire = saved.to_wire();
        bad_wire.skills.insert("Bad ID".into(), 1);
        assert!(SavedProgress::from_wire(bad_wire).is_err());

        let mut zero_rank = saved;
        zero_rank.skills.insert(footwork, 0);
        assert!(!zero_rank.is_valid());
    }
}
