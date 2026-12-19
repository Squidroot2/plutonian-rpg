//! Player-owned Orbit perk ranks and the pure rules that govern them.
//!
//! Confirmed ranks live on the player keyed by stable skill ID. The skill
//! balance is never stored beside them: it is the number of even levels
//! reached minus the sum of purchased ranks, so repeating a level update or
//! an XP award cannot grant extra points. Draft proposals (#787), saved
//! checkpoints (#788), perk effects (#789), authored content gates
//! (#793, #795) and the Orbit view (#796) all read these same checks over
//! confirmed — or, for a draft, proposed — ranks.
use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use crate::{
    attributes::{AttributeId, AttributeRanks},
    content::{ContentId, Skills},
    level::{Level, MAX_LEVEL},
};

/// Confirmed Orbit ranks owned by the player, keyed by stable skill ID.
///
/// An absent skill has rank zero and only positive ranks are stored, which
/// keeps the map the canonical form of a learned build: setting a rank to
/// zero clears its entry. The type is inserted by the `Player` requirement
/// alone, so NPCs carry no skill progression.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillRanks(BTreeMap<ContentId, u8>);

impl SkillRanks {
    /// The confirmed rank of one skill, or zero when it was never learned.
    pub(crate) fn rank(&self, skill: ContentId) -> u8 {
        self.0.get(&skill).copied().unwrap_or(0)
    }

    /// Set one skill's rank. Zero clears the entry, matching "absent is
    /// rank zero". Whether the rank exists in the catalog and fits its cap
    /// is [`validate_learned_build`]'s question, not this one's.
    pub(crate) fn set_rank(&mut self, skill: ContentId, rank: u8) {
        if rank == 0 {
            self.0.remove(&skill);
        } else {
            self.0.insert(skill, rank);
        }
    }

    /// [`Self::set_rank`] as a builder, for assembling a build in one pass.
    pub(crate) fn with_rank(mut self, skill: ContentId, rank: u8) -> Self {
        self.set_rank(skill, rank);
        self
    }

    /// Every learned rank, in stable-ID order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (ContentId, u8)> + '_ {
        self.0.iter().map(|(&skill, &rank)| (skill, rank))
    }

    /// Purchased ranks summed: the skill points this build has spent.
    pub(crate) fn spent_points(&self) -> u32 {
        self.0
            .values()
            .fold(0u32, |total, &rank| total.saturating_add(u32::from(rank)))
    }
}

/// Skill points earned by reaching `level`: one for each even level, so a
/// jump from level 3 to level 6 earns the points for levels 4 and 6.
#[allow(
    dead_code,
    reason = "consumed by the level-up totals in #797 and the Orbit balances in #796"
)]
pub(crate) fn earned_skill_points(level: Level) -> u32 {
    // MAX_LEVEL caps a corrupt level at the level-cap budget.
    level.get().min(MAX_LEVEL) / 2
}

/// Points available to spend at `level` with `ranks` learned: earned minus
/// purchased, banked remainder included. An overspent build saturates at
/// zero; [`validate_learned_build`] reports the overspend itself.
#[allow(
    dead_code,
    reason = "consumed by the shared rest draft in #787 and the Orbit balances in #796"
)]
pub(crate) fn available_skill_points(level: Level, ranks: &SkillRanks) -> u32 {
    earned_skill_points(level).saturating_sub(ranks.spent_points())
}

/// A requirement for a confirmed rank, as authored by content consumers
/// such as dialogue topics (#793) and world interactions (#795).
/// The check reads confirmed ranks only — never a draft proposal — and an
/// absent skill counts as rank zero, so it satisfies no positive minimum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    dead_code,
    reason = "authored consumers land with dialogue gating in #793 and world interactions in #795"
)]
pub(crate) struct HasSkill {
    pub(crate) id: ContentId,
    pub(crate) minimum_rank: u8,
}

#[allow(
    dead_code,
    reason = "authored consumers land with dialogue gating in #793 and world interactions in #795"
)]
impl HasSkill {
    /// Whether `ranks` hold at least [`Self::minimum_rank`] of [`Self::id`].
    pub(crate) fn matches(self, ranks: &SkillRanks) -> bool {
        ranks.rank(self.id) >= self.minimum_rank
    }

    /// Check this requirement against a catalog, so a consumer can reject
    /// an authored reference to a missing skill or an impossible rank
    /// before it ever gates content.
    pub(crate) fn validate(self, catalog: &Skills) -> Result<(), String> {
        let skill = catalog
            .get(self.id)
            .ok_or_else(|| format!("unknown skill {}", self.id))?;
        if self.minimum_rank == 0 || usize::from(self.minimum_rank) > skill.max_rank() {
            return Err(format!(
                "skill {} minimum_rank {} is outside 1..={}",
                self.id,
                self.minimum_rank,
                skill.max_rank()
            ));
        }
        Ok(())
    }
}

/// One reason a build — or the next rank of one perk — is not legal.
/// Blockers are reported separately so callers can name the missing
/// points, the unmet attribute, the rank cap, or the disconnected perk
/// instead of collapsing them into one refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "reported by the shared rest draft in #787, checkpoint restoration in #788, and the Orbit view in #796"
)]
pub(crate) enum SkillViolation {
    /// A learned (or requested) ID the catalog does not define.
    UnknownSkill(ContentId),
    /// `rank` exceeds the perk's defined ranks: a learned rank above the
    /// cap, or the next rank being bought at the cap.
    RankAboveCap {
        skill: ContentId,
        rank: u8,
        max_rank: usize,
    },
    /// The build's purchased ranks exceed the points earned by its level.
    Overspent { spent: u32, earned: u32 },
    /// Buying the next rank needs a point the balance does not have.
    NoSkillPointsRemaining,
    /// A permanent attribute rank below one rank's minimum.
    MissingAttribute {
        skill: ContentId,
        rank: u8,
        attribute: AttributeId,
        required: u8,
        current: u8,
    },
    /// Not reachable from the free centre through learned perks.
    Disconnected { skill: ContentId },
}

impl std::fmt::Display for SkillViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownSkill(skill) => write!(f, "unknown skill {skill}"),
            Self::RankAboveCap {
                skill,
                rank,
                max_rank,
            } => write!(f, "skill {skill} rank {rank} exceeds its cap of {max_rank}"),
            Self::Overspent { spent, earned } => {
                write!(f, "spent {spent} skill points with only {earned} earned")
            }
            Self::NoSkillPointsRemaining => f.write_str("no skill points remaining"),
            Self::MissingAttribute {
                skill,
                rank,
                attribute,
                required,
                current,
            } => write!(
                f,
                "skill {skill} rank {rank} requires {} {required}, current {current}",
                attribute.name()
            ),
            Self::Disconnected { skill } => {
                write!(f, "skill {skill} is not connected to the centre")
            }
        }
    }
}

/// The separate gates on buying the next rank of one perk. Empty blockers
/// mean the rank may be bought; each blocker names one missing condition.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "consumed by the shared rest draft in #787 and the Orbit view in #796"
)]
pub(crate) struct NextRankGate {
    pub(crate) skill: ContentId,
    pub(crate) current_rank: u8,
    pub(crate) blockers: Vec<SkillViolation>,
}

#[allow(
    dead_code,
    reason = "consumed by the shared rest draft in #787 and the Orbit view in #796"
)]
impl NextRankGate {
    pub(crate) fn is_eligible(&self) -> bool {
        self.blockers.is_empty()
    }

    /// The exact attribute shortfall for one attribute, if any, so a view
    /// can show current against required without re-reading the catalog.
    pub(crate) fn missing_attribute(&self, attribute: AttributeId) -> Option<&SkillViolation> {
        self.blockers.iter().find(|blocker| {
            matches!(
                blocker,
                SkillViolation::MissingAttribute {
                    attribute: missing,
                    ..
                } if *missing == attribute
            )
        })
    }
}

/// Learned perks reachable from the free centre: centre-touching perks
/// first, then outward through neighbours that hold at least one rank.
/// A perk's first rank is what opens its adjoining paths, so reachability
/// follows learned ranks, never positions or catalog order.
fn reachable_learned(catalog: &Skills, ranks: &SkillRanks) -> BTreeSet<ContentId> {
    let mut reached = BTreeSet::new();
    let mut pending: Vec<ContentId> = catalog
        .centre_links
        .iter()
        .copied()
        .filter(|id| ranks.rank(*id) > 0)
        .collect();
    while let Some(id) = pending.pop() {
        if !reached.insert(id) {
            continue;
        }
        pending.extend(
            catalog
                .neighbours(id)
                .into_iter()
                .filter(|neighbour| ranks.rank(*neighbour) > 0 && !reached.contains(neighbour)),
        );
    }
    reached
}

/// Check the next rank of `skill` against `ranks`, the permanent
/// `attributes`, and the points earned by `level`. This is the one check
/// previews, draft edits and purchases share. Only permanent attribute
/// ranks count: temporary bonuses such as meals adjust pools in
/// `AttributeEffects`, never the ranks read here, so they cannot meet a
/// minimum. Every blocker that applies is reported.
#[allow(
    dead_code,
    reason = "consumed by the shared rest draft in #787 and the Orbit view in #796"
)]
pub(crate) fn next_rank_gate(
    catalog: &Skills,
    ranks: &SkillRanks,
    attributes: &AttributeRanks,
    level: Level,
    skill: ContentId,
) -> NextRankGate {
    let current_rank = ranks.rank(skill);
    let mut blockers = Vec::new();
    let Some(definition) = catalog.get(skill) else {
        blockers.push(SkillViolation::UnknownSkill(skill));
        return NextRankGate {
            skill,
            current_rank,
            blockers,
        };
    };
    let max_rank = definition.max_rank();
    let at_cap = usize::from(current_rank) >= max_rank;
    if at_cap {
        blockers.push(SkillViolation::RankAboveCap {
            skill,
            rank: current_rank.saturating_add(1),
            max_rank,
        });
    }
    if available_skill_points(level, ranks) == 0 {
        blockers.push(SkillViolation::NoSkillPointsRemaining);
    }
    if !at_cap {
        let next = &definition.ranks[usize::from(current_rank)];
        let next_rank = current_rank.saturating_add(1);
        for requirement in &next.requirements {
            let current = attributes.rank(requirement.attribute);
            if current < requirement.minimum {
                blockers.push(SkillViolation::MissingAttribute {
                    skill,
                    rank: next_rank,
                    attribute: requirement.attribute,
                    required: requirement.minimum,
                    current,
                });
            }
        }
    }
    // Connectivity is judged on the build the purchase would leave: the
    // candidate at its next rank, reached from the centre through learned
    // neighbours (either side of a hybrid qualifies).
    let prospective = ranks
        .clone()
        .with_rank(skill, current_rank.saturating_add(1));
    if !reachable_learned(catalog, &prospective).contains(&skill) {
        blockers.push(SkillViolation::Disconnected { skill });
    }
    NextRankGate {
        skill,
        current_rank,
        blockers,
    }
}

/// Check a complete learned build the way commit and restoration must:
/// every rank known and within its cap, every minimum of every learned
/// rank met by permanent attributes, the budget unoverspent, and every
/// learned perk reachable from the centre through learned perks. All
/// violations found are reported together.
#[allow(
    dead_code,
    reason = "consumed by checkpoint restoration in #788 and the bed commit in #800"
)]
pub(crate) fn validate_learned_build(
    catalog: &Skills,
    ranks: &SkillRanks,
    attributes: &AttributeRanks,
    level: Level,
) -> Result<(), Vec<SkillViolation>> {
    let mut violations = Vec::new();
    let earned = earned_skill_points(level);
    let spent = ranks.spent_points();
    if spent > earned {
        violations.push(SkillViolation::Overspent { spent, earned });
    }
    for (skill, rank) in ranks.iter() {
        let Some(definition) = catalog.get(skill) else {
            violations.push(SkillViolation::UnknownSkill(skill));
            continue;
        };
        let max_rank = definition.max_rank();
        if usize::from(rank) > max_rank {
            violations.push(SkillViolation::RankAboveCap {
                skill,
                rank,
                max_rank,
            });
        }
        let checked_ranks = usize::from(rank).min(max_rank);
        for (index, definition_rank) in definition.ranks[..checked_ranks].iter().enumerate() {
            let rank_number = u8::try_from(index + 1).unwrap_or(u8::MAX);
            for requirement in &definition_rank.requirements {
                let current = attributes.rank(requirement.attribute);
                if current < requirement.minimum {
                    violations.push(SkillViolation::MissingAttribute {
                        skill,
                        rank: rank_number,
                        attribute: requirement.attribute,
                        required: requirement.minimum,
                        current,
                    });
                }
            }
        }
    }
    let reached = reachable_learned(catalog, ranks);
    for (skill, rank) in ranks.iter() {
        if rank > 0 && catalog.get(skill).is_some() && !reached.contains(&skill) {
            violations.push(SkillViolation::Disconnected { skill });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{
            BackgroundId, ContentId, SkillDefinition, Skills, test_backgrounds, test_items,
            test_powers, test_recipes, test_skills,
        },
        experience::Experience,
        food::{Meal, MealEffects, PoolBonus},
        level::Level,
        player::CharacterProgress,
    };
    use strum::VariantArray;

    fn level(value: u32) -> Level {
        Level::new(value).expect("test level is valid")
    }

    fn skill<'a>(catalog: &'a Skills, id: &str) -> &'a SkillDefinition {
        catalog
            .get(ContentId::new(id))
            .expect("catalog skill exists")
    }

    fn background_ranks(id: BackgroundId) -> AttributeRanks {
        test_backgrounds()
            .starting_state(id, test_items(), test_powers(), test_recipes())
            .ranks
    }

    /// Permanent ranks meeting every minimum of `skill` up to `rank`,
    /// read from the definitions so retuning cannot break the fixtures.
    fn attributes_meeting(definition: &SkillDefinition, rank: u8) -> AttributeRanks {
        let mut attributes = AttributeRanks::default();
        for definition_rank in &definition.ranks[..usize::from(rank).min(definition.max_rank())] {
            for requirement in &definition_rank.requirements {
                let raised = attributes
                    .rank(requirement.attribute)
                    .max(requirement.minimum);
                attributes = attributes.with_rank(requirement.attribute, raised);
            }
        }
        attributes
    }

    fn level_for_points(points: u32) -> Level {
        // One point per even level: reaching twice the wanted balance
        // funds it exactly, clamped to the level cap.
        let value = (points.saturating_mul(2)).clamp(1, MAX_LEVEL);
        level(value)
    }

    #[test]
    fn skill_points_follow_even_levels_and_repeated_updates_grant_nothing() {
        let catalog = test_skills();
        let footwork = skill(catalog, "footwork").id;
        let take_aim = skill(catalog, "take_aim").id;
        // The design rule itself: one point per even level reached.
        for (value, earned) in [
            (1, 0),
            (2, 1),
            (3, 1),
            (4, 2),
            (5, 2),
            (6, 3),
            (99, 49),
            (100, 50),
        ] {
            assert_eq!(
                earned_skill_points(level(value)),
                earned,
                "level {value} has earned {earned} skill points"
            );
        }
        assert_eq!(earned_skill_points(Level::MAX), MAX_LEVEL / 2);
        let empty = SkillRanks::default();
        assert_eq!(
            available_skill_points(Level::FIRST, &empty),
            0,
            "level 1 starts empty"
        );

        // A jump from 3 to 6 crosses the even levels 4 and 6: two points.
        let mut progress = CharacterProgress::default();
        progress.advance_to(level(3));
        let before = earned_skill_points(progress.level);
        progress.advance_to(level(6));
        assert_eq!(earned_skill_points(progress.level) - before, 2);
        // Repeating the same or an older level grants nothing more.
        assert_eq!(progress.advance_to(level(6)), 0);
        assert_eq!(progress.advance_to(level(4)), 0);
        assert_eq!(earned_skill_points(progress.level), 3);
        // Repeated XP actions at the same level grant nothing either.
        let mut xp = Experience::default();
        let mut acted = CharacterProgress::default();
        let award: u64 = (1..6)
            .map(|value| Experience::required(level(value)).expect("threshold below the cap"))
            .sum();
        xp.gain(award, &mut acted);
        assert_eq!(acted.level, level(6));
        xp.gain(0, &mut acted);
        xp.gain(1, &mut acted);
        assert_eq!(earned_skill_points(acted.level), 3);

        // Banked remainder: spent ranks leave the rest of the cap budget.
        let ranks = SkillRanks::default()
            .with_rank(footwork, 2)
            .with_rank(take_aim, 1);
        assert_eq!(ranks.spent_points(), 3);
        assert_eq!(available_skill_points(level(6), &ranks), 0);
        assert_eq!(
            available_skill_points(Level::MAX, &ranks) + ranks.spent_points(),
            earned_skill_points(Level::MAX),
            "level 100 accounts for every earned point, spent or banked"
        );
        // An overspent build saturates at zero rather than wrapping.
        assert_eq!(available_skill_points(Level::FIRST, &ranks), 0);
    }

    #[test]
    fn background_ranks_open_the_entry_and_upgrade_ranks_they_meet() {
        let catalog = test_skills();
        for background in BackgroundId::VARIANTS {
            let attributes = background_ranks(*background);
            for entry in catalog.ids().filter(|id| catalog.touches_centre(*id)) {
                let definition = skill(catalog, entry.as_str());
                // Entry rank: one point at level 2, connected by the centre,
                // so only attribute minimums can block.
                let gate = next_rank_gate(
                    catalog,
                    &SkillRanks::default(),
                    &attributes,
                    level(2),
                    entry,
                );
                let unmet: Vec<_> = definition.ranks[0]
                    .requirements
                    .iter()
                    .filter(|requirement| {
                        attributes.rank(requirement.attribute) < requirement.minimum
                    })
                    .collect();
                assert_eq!(
                    gate.is_eligible(),
                    unmet.is_empty(),
                    "{background:?} entry {} eligibility",
                    entry.as_str()
                );
                for requirement in &unmet {
                    assert!(
                        gate.missing_attribute(requirement.attribute).is_some(),
                        "{background:?} must be reported short on {} for {entry}",
                        requirement.attribute.name()
                    );
                }
                // Upgrade: holding rank one, the second rank's minimums gate.
                if definition.max_rank() < 2 {
                    continue;
                }
                let learned = SkillRanks::default().with_rank(entry, 1);
                let upgrade = next_rank_gate(catalog, &learned, &attributes, level(4), entry);
                let unmet: Vec<_> = definition.ranks[1]
                    .requirements
                    .iter()
                    .filter(|requirement| {
                        attributes.rank(requirement.attribute) < requirement.minimum
                    })
                    .collect();
                assert_eq!(
                    upgrade.is_eligible(),
                    unmet.is_empty(),
                    "{background:?} upgrade of {} eligibility",
                    entry.as_str()
                );
                assert_eq!(upgrade.current_rank, 1);
            }
        }
    }

    #[test]
    fn hybrids_need_every_minimum_and_open_from_either_neighbour() {
        let catalog = test_skills();
        let hybrids: Vec<&SkillDefinition> = catalog
            .skills
            .iter()
            .filter(|definition| definition.ranks[0].requirements.len() > 1)
            .collect();
        assert!(!hybrids.is_empty(), "the shipped ring has hybrid perks");
        for definition in hybrids {
            let meeting = attributes_meeting(definition, 1);
            let neighbours = catalog.neighbours(definition.id);
            assert!(
                neighbours.len() > 1,
                "{} connects both neighbouring branches",
                definition.id
            );
            // No learned neighbour: disconnected, however strong the build.
            let stranded = next_rank_gate(
                catalog,
                &SkillRanks::default(),
                &meeting,
                Level::MAX,
                definition.id,
            );
            assert_eq!(
                stranded.blockers,
                [SkillViolation::Disconnected {
                    skill: definition.id
                }],
                "{} without a learned neighbour",
                definition.id
            );
            // Either neighbour's first rank opens the hybrid, with no
            // extra branch spend: one rank spent, two earned by level 4.
            for neighbour in &neighbours {
                let ranks = SkillRanks::default().with_rank(*neighbour, 1);
                let gate = next_rank_gate(catalog, &ranks, &meeting, level(4), definition.id);
                assert!(
                    gate.is_eligible(),
                    "{} opens from {} holding rank one, blockers: {:?}",
                    definition.id,
                    neighbour,
                    gate.blockers
                );
            }
            // Dropping any single minimum below its requirement blocks,
            // and that attribute is the one reported.
            let first_neighbour = neighbours[0];
            let ranks = SkillRanks::default().with_rank(first_neighbour, 1);
            for requirement in &definition.ranks[0].requirements {
                if requirement.minimum < 2 {
                    continue;
                }
                let short = meeting
                    .clone()
                    .with_rank(requirement.attribute, requirement.minimum - 1);
                let gate = next_rank_gate(catalog, &ranks, &short, level(4), definition.id);
                assert!(
                    !gate.is_eligible(),
                    "{} short on {}",
                    definition.id,
                    requirement.attribute.name()
                );
                assert_eq!(
                    gate.missing_attribute(requirement.attribute),
                    Some(&SkillViolation::MissingAttribute {
                        skill: definition.id,
                        rank: 1,
                        attribute: requirement.attribute,
                        required: requirement.minimum,
                        current: requirement.minimum - 1,
                    }),
                    "{} report for short {}",
                    definition.id,
                    requirement.attribute.name()
                );
            }
        }
    }

    #[test]
    fn a_meal_bonus_cannot_meet_a_permanent_attribute_minimum() {
        let catalog = test_skills();
        let battlemage = skill(catalog, "battlemage");
        let concentration = skill(catalog, "concentration");
        // Shorten one catalog minimum on the Mystic's actual starting
        // ranks, so the shortfall is derived from the definition rather
        // than from today's tuned Mystic/Battlemage relation.
        let requirement = battlemage.ranks[0].requirements[0];
        let mut permanent = background_ranks(BackgroundId::Mystic);
        let shortfall_constructed = requirement.minimum >= 2;
        if shortfall_constructed {
            permanent = permanent.with_rank(requirement.attribute, requirement.minimum - 1);
        }
        // A meal-bearing fixture: the meal fortifies pools until sleep, but
        // pools are not ranks. The gate below reads only the permanent
        // ranks carried beside the meal on the same entity, so the meal
        // cannot contribute to meeting the minimum.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let player = app
            .world_mut()
            .spawn((
                permanent,
                Meal::eaten(MealEffects {
                    health: Some(PoolBonus::Fortify(50)),
                    stamina: Some(PoolBonus::Fortify(50)),
                    uumma: Some(PoolBonus::Fortify(50)),
                }),
            ))
            .id();
        let world = app.world();
        assert!(
            world
                .get::<Meal>(player)
                .expect("the fixture carries a meal")
                .has_eaten(),
            "the temporary bonus is active on the fixture"
        );
        let attributes = world
            .get::<AttributeRanks>(player)
            .expect("the fixture carries permanent ranks");
        let ranks = SkillRanks::default().with_rank(concentration.id, 1);
        let gate = next_rank_gate(catalog, &ranks, attributes, level(4), battlemage.id);
        let unmet: Vec<SkillViolation> = battlemage.ranks[0]
            .requirements
            .iter()
            .filter(|requirement| attributes.rank(requirement.attribute) < requirement.minimum)
            .map(|requirement| SkillViolation::MissingAttribute {
                skill: battlemage.id,
                rank: 1,
                attribute: requirement.attribute,
                required: requirement.minimum,
                current: attributes.rank(requirement.attribute),
            })
            .collect();
        assert_eq!(gate.blockers, unmet);
        if shortfall_constructed {
            assert!(!gate.is_eligible());
            assert_eq!(
                gate.missing_attribute(requirement.attribute),
                Some(&SkillViolation::MissingAttribute {
                    skill: battlemage.id,
                    rank: 1,
                    attribute: requirement.attribute,
                    required: requirement.minimum,
                    current: requirement.minimum - 1,
                }),
                "the meal does not close the permanent shortfall"
            );
        }
    }

    #[test]
    fn rank_caps_and_missing_points_are_reported_separately() {
        let catalog = test_skills();
        let definition = skill(catalog, "footwork");
        let max_rank = u8::try_from(definition.max_rank()).expect("shipped rank counts fit in u8");
        let meeting = attributes_meeting(definition, max_rank);
        let capped = SkillRanks::default().with_rank(definition.id, max_rank);
        let gate = next_rank_gate(catalog, &capped, &meeting, Level::MAX, definition.id);
        assert!(
            gate.blockers.contains(&SkillViolation::RankAboveCap {
                skill: definition.id,
                rank: max_rank.saturating_add(1),
                max_rank: definition.max_rank(),
            }),
            "buying past the cap reports the cap, got {:?}",
            gate.blockers
        );
        assert!(!gate.is_eligible());

        // No points at level 1: the points gate alone blocks an otherwise
        // qualified centre entry rank.
        let gate = next_rank_gate(
            catalog,
            &SkillRanks::default(),
            &meeting,
            Level::FIRST,
            definition.id,
        );
        assert_eq!(gate.blockers, [SkillViolation::NoSkillPointsRemaining]);

        // Unknown IDs report themselves, whatever the build holds.
        let missing = ContentId::new("missing_perk");
        let gate = next_rank_gate(
            catalog,
            &SkillRanks::default(),
            &meeting,
            Level::MAX,
            missing,
        );
        assert_eq!(gate.blockers, [SkillViolation::UnknownSkill(missing)]);
    }

    /// A small ring whose beta-gamma-delta triangle is a learned cycle
    /// once delta's neighbour alpha is left unlearned.
    fn synthetic() -> Skills {
        let skills: Skills = ron::from_str(
            r#"(
                centre: (x: 0.0, y: 0.0),
                centre_links: ["alpha"],
                skills: [
                    (
                        id: "alpha",
                        name: "Alpha",
                        description: "Centre entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, percent: 5)],
                        )],
                    ),
                    (
                        id: "beta",
                        name: "Beta",
                        description: "Cycle perk.",
                        position: (x: 3.0, y: 0.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MeleeDamage, percent: 5)],
                        )],
                    ),
                    (
                        id: "gamma",
                        name: "Gamma",
                        description: "Cycle perk.",
                        position: (x: 0.0, y: -3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: RangedDamage, percent: 5)],
                        )],
                    ),
                    (
                        id: "delta",
                        name: "Delta",
                        description: "Cycle perk.",
                        position: (x: -3.0, y: 0.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: PowerCost, percent: -5)],
                        )],
                    ),
                ],
                links: [
                    (from: "alpha", to: "delta"),
                    (from: "delta", to: "beta"),
                    (from: "beta", to: "gamma"),
                    (from: "gamma", to: "delta"),
                ],
            )"#,
        )
        .expect("synthetic skill graph parses");
        skills.validate().expect("synthetic skill graph is valid");
        skills
    }

    #[test]
    fn learned_builds_are_rejected_for_every_broken_rule() {
        let catalog = test_skills();
        let footwork = skill(catalog, "footwork");
        let skirmisher = skill(catalog, "skirmisher");
        let meeting = attributes_meeting(footwork, 1);
        let cases: Vec<(&str, SkillRanks, AttributeRanks, Level, Vec<SkillViolation>)> = vec![
            (
                "an empty build at level 1",
                SkillRanks::default(),
                AttributeRanks::default(),
                Level::FIRST,
                Vec::new(),
            ),
            (
                "a connected build within budget",
                SkillRanks::default()
                    .with_rank(footwork.id, 1)
                    .with_rank(skirmisher.id, 1),
                attributes_meeting(skirmisher, 1),
                level_for_points(2),
                Vec::new(),
            ),
            (
                "an unknown skill ID",
                SkillRanks::default().with_rank(ContentId::new("missing_perk"), 1),
                AttributeRanks::default(),
                level(2),
                vec![SkillViolation::UnknownSkill(ContentId::new("missing_perk"))],
            ),
            (
                "overspending at level 1",
                SkillRanks::default().with_rank(footwork.id, 1),
                meeting.clone(),
                Level::FIRST,
                vec![SkillViolation::Overspent {
                    spent: 1,
                    earned: 0,
                }],
            ),
            (
                "a learned perk cut off from the centre",
                SkillRanks::default().with_rank(skirmisher.id, 1),
                attributes_meeting(skirmisher, 1),
                level(2),
                vec![SkillViolation::Disconnected {
                    skill: skirmisher.id,
                }],
            ),
        ];
        for (case, ranks, attributes, level, expected) in &cases {
            let result = validate_learned_build(catalog, ranks, attributes, *level);
            if expected.is_empty() {
                assert_eq!(result, Ok(()), "{case}");
            } else {
                assert_eq!(result, Err(expected.clone()), "{case}");
            }
        }

        let max_rank = u8::try_from(footwork.max_rank()).expect("shipped rank counts fit in u8");
        let over_cap = SkillRanks::default().with_rank(footwork.id, max_rank.saturating_add(1));
        assert_eq!(
            validate_learned_build(
                catalog,
                &over_cap,
                &attributes_meeting(footwork, max_rank),
                Level::MAX
            ),
            Err(vec![SkillViolation::RankAboveCap {
                skill: footwork.id,
                rank: max_rank.saturating_add(1),
                max_rank: footwork.max_rank(),
            }]),
            "a rank above the cap"
        );

        let required = footwork.ranks[0].requirements[0];
        if required.minimum >= 2 {
            let short = meeting.with_rank(required.attribute, required.minimum - 1);
            let ranks = SkillRanks::default().with_rank(footwork.id, 1);
            assert_eq!(
                validate_learned_build(catalog, &ranks, &short, level(2)),
                Err(vec![SkillViolation::MissingAttribute {
                    skill: footwork.id,
                    rank: 1,
                    attribute: required.attribute,
                    required: required.minimum,
                    current: required.minimum - 1,
                }]),
                "an unmet permanent minimum"
            );
        }

        // Mutually connected ranks forming a cycle whose only route to the
        // centre runs through an unlearned perk are still disconnected.
        let synthetic = synthetic();
        let cycle = SkillRanks::default()
            .with_rank(ContentId::new("beta"), 1)
            .with_rank(ContentId::new("gamma"), 1)
            .with_rank(ContentId::new("delta"), 1);
        let violations = validate_learned_build(
            &synthetic,
            &cycle,
            &AttributeRanks::default(),
            level_for_points(3),
        )
        .expect_err("an isolated learned cycle must be rejected");
        for id in ["beta", "gamma", "delta"] {
            assert!(
                violations.contains(&SkillViolation::Disconnected {
                    skill: ContentId::new(id)
                }),
                "cycle member {id} is reported disconnected: {violations:?}"
            );
        }
        assert!(
            violations
                .iter()
                .all(|violation| matches!(violation, SkillViolation::Disconnected { .. })),
            "only connectivity is broken in the cycle: {violations:?}"
        );
    }

    #[test]
    fn has_skill_reads_confirmed_ranks_and_validates_against_the_catalog() {
        let catalog = test_skills();
        let definition = catalog.ids().next().expect("catalog is not empty");
        let missing = ContentId::new("missing_perk");
        let empty = SkillRanks::default();
        let first = HasSkill {
            id: definition,
            minimum_rank: 1,
        };
        assert!(!first.matches(&empty), "absent counts as rank zero");
        let learned = empty.with_rank(definition, 1);
        assert!(first.matches(&learned));
        assert!(
            !HasSkill {
                id: definition,
                minimum_rank: 2,
            }
            .matches(&learned),
            "a lower rank never satisfies a higher minimum"
        );
        let max_rank = u8::try_from(
            catalog
                .get(definition)
                .expect("catalog skill exists")
                .max_rank(),
        )
        .expect("shipped rank counts fit in u8");
        let learned = learned.with_rank(definition, max_rank);
        assert!(
            HasSkill {
                id: definition,
                minimum_rank: max_rank,
            }
            .matches(&learned)
        );
        // Clearing a rank returns the skill to absent.
        assert!(!first.matches(&learned.with_rank(definition, 0)));

        for (case, requirement) in [
            ("the first rank", first),
            (
                "the cap rank",
                HasSkill {
                    id: definition,
                    minimum_rank: max_rank,
                },
            ),
        ] {
            assert_eq!(requirement.validate(catalog), Ok(()), "{case} validates");
        }
        for (case, requirement) in [
            (
                "an unknown skill",
                HasSkill {
                    id: missing,
                    minimum_rank: 1,
                },
            ),
            (
                "a zero minimum",
                HasSkill {
                    id: definition,
                    minimum_rank: 0,
                },
            ),
            (
                "a minimum above the cap",
                HasSkill {
                    id: definition,
                    minimum_rank: max_rank.saturating_add(1),
                },
            ),
        ] {
            let error = requirement.validate(catalog).expect_err(case);
            assert!(!error.is_empty(), "{case} explains itself");
        }
    }

    #[test]
    fn a_fresh_player_starts_with_no_learned_ranks() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let player = app.world_mut().spawn(crate::player::Player::default()).id();
        let ranks = app
            .world()
            .get::<SkillRanks>(player)
            .expect("the player owns confirmed skill ranks");
        assert_eq!(*ranks, SkillRanks::default());
        assert_eq!(ranks.spent_points(), 0);
        assert_eq!(available_skill_points(Level::FIRST, ranks), 0);
    }
}
