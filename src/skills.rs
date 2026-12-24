//! Player-owned Orbit perk ranks and the pure rules that govern them.
//!
//! Confirmed ranks live on the player keyed by stable skill ID, beside the
//! stored pool of unspent skill points in
//! [`CharacterProgress`](crate::player::CharacterProgress). Reaching a new
//! even level grants one point into that pool exactly once, and buying a
//! rank spends one point from it, so the pool is the single source of truth
//! for the balance and a console grant can add points to it. Draft
//! proposals (#787), saved checkpoints (#788), perk effects (#789), authored
//! content gates (#793, #795) and the Orbit view (#796) all read these same
//! checks over confirmed — or, for a draft, proposed — ranks and pool.
use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, AttributeUpdates},
    content::{
        ContentId, MIN_MODIFIER_PERCENT, ModifierGroupDefinition, ModifierPolicy, SkillCondition,
        SkillEffect, SkillModifierTarget, Skills,
    },
    equipment::WeaponKind,
    level::{Level, MAX_LEVEL},
    player::Player,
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
/// jump from level 3 to level 6 earns the points for levels 4 and 6. This
/// total is the allowance a complete skill-point account must explain:
/// [`CharacterProgress::advance_to`](crate::player::CharacterProgress::advance_to)
/// grants the difference between successive levels into the stored pool, and
/// [`validate_learned_build`] checks spent ranks plus the banked pool
/// against this total plus any recorded granted points.
pub(crate) fn earned_skill_points(level: Level) -> u32 {
    // MAX_LEVEL caps a corrupt level at the level-cap budget.
    level.get().min(MAX_LEVEL) / 2
}

/// A requirement for a confirmed rank, as authored by content consumers
/// such as dialogue topics (#793), recipes (#794) and world interactions (#795).
/// The check reads confirmed ranks only — never a draft proposal — and an
/// absent skill counts as rank zero, so it satisfies no positive minimum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HasSkill {
    pub(crate) id: ContentId,
    pub(crate) minimum_rank: u8,
}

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
    /// Purchased ranks plus the banked pool do not account for every point
    /// earned by the level and recorded as granted: the build overspent, or
    /// points were manufactured or destroyed without a recorded grant.
    SkillPointMismatch {
        spent: u32,
        pool: u32,
        earned: u32,
        granted: u32,
    },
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
            Self::SkillPointMismatch {
                spent,
                pool,
                earned,
                granted,
            } => write!(
                f,
                "spent {spent} skill points with {pool} banked does not account for {} earned and granted skill points",
                earned.saturating_add(*granted)
            ),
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
pub(crate) fn reachable_learned(catalog: &Skills, ranks: &SkillRanks) -> BTreeSet<ContentId> {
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

/// Learned perks in `ranks` that lowering `attribute` from `current` to
/// `new_rank` would newly leave short of a requirement, in stable-ID order.
/// A requirement already unmet at `current` does not block the change.
#[allow(
    dead_code,
    reason = "used by the shared rest draft in #787 to block attribute undos required by perks"
)]
pub(crate) fn dependent_skills(
    catalog: &Skills,
    ranks: &SkillRanks,
    attribute: AttributeId,
    current: u8,
    new_rank: u8,
) -> Vec<ContentId> {
    let mut dependent = Vec::new();
    for (skill, rank) in ranks.iter() {
        let Some(definition) = catalog.get(skill) else {
            continue;
        };
        let checked_ranks = usize::from(rank).min(definition.max_rank());
        let fails = definition.ranks[..checked_ranks].iter().any(|rank_def| {
            rank_def.requirements.iter().any(|req| {
                req.attribute == attribute && req.minimum > new_rank && req.minimum <= current
            })
        });
        if fails {
            dependent.push(skill);
        }
    }
    dependent
}

/// Learned perks that would lose their last route to the centre if one rank
/// of `removed` were undone, in stable-ID order. Removing a rank above 1
/// leaves the perk learned, so it never strands neighbours, and perks that
/// are already disconnected are not reported.
#[allow(
    dead_code,
    reason = "used by the shared rest draft in #787 to block skill undos that strand perks"
)]
pub(crate) fn stranded_skills_after_removal(
    catalog: &Skills,
    ranks: &SkillRanks,
    removed: ContentId,
) -> Vec<ContentId> {
    let current = ranks.rank(removed);
    if current != 1 {
        return Vec::new();
    }
    let prospective = ranks.clone().with_rank(removed, 0);
    newly_stranded(catalog, ranks, &prospective)
}

/// Learned perks connected in `before` that are still learned but cut off
/// from the centre in `after`, in stable-ID order.
pub(crate) fn newly_stranded(
    catalog: &Skills,
    before: &SkillRanks,
    after: &SkillRanks,
) -> Vec<ContentId> {
    let was_reached = reachable_learned(catalog, before);
    let reached = reachable_learned(catalog, after);
    after
        .iter()
        .map(|(skill, _)| skill)
        .filter(|skill| was_reached.contains(skill) && !reached.contains(skill))
        .collect()
}

/// Check the next rank of `skill` against `ranks`, the permanent
/// `attributes`, and the stored pool of unspent skill points available to
/// spend (`skill_points`, after any draft spending). This is the one check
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
    skill_points: u32,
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
    if skill_points == 0 {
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

/// Check a learned build the way commit, capture and restoration must:
/// every rank known and within its cap, and the skill-point account
/// balanced. All violations found are reported together.
///
/// Attribute minimums and centre connectivity deliberately are not checked
/// here: they gate buying a rank ([`next_rank_gate`] and
/// [`purchase_violations`]), while a confirmed build stays loadable so the
/// developer console's bypasses survive sleeping and saving.
///
/// The account balances when spent ranks plus the stored pool
/// (`skill_points`) equal the points earned by `level` plus the recorded
/// granted total (`granted_skill_points`). Ordinary play only earns points
/// by levelling, so the granted total stays zero: an overspent build, a pool
/// inflated without a recorded grant, and points destroyed without a
/// refund all fail. A console grant that raises the pool records itself in
/// the granted total, so a checkpoint written after one still validates and
/// loads back.
pub(crate) fn validate_learned_build(
    catalog: &Skills,
    ranks: &SkillRanks,
    level: Level,
    skill_points: u32,
    granted_skill_points: u32,
) -> Result<(), Vec<SkillViolation>> {
    let mut violations = Vec::new();
    let earned = earned_skill_points(level);
    let spent = ranks.spent_points();
    let accounted = spent.saturating_add(skill_points);
    let allowance = earned.saturating_add(granted_skill_points);
    if accounted != allowance {
        violations.push(SkillViolation::SkillPointMismatch {
            spent,
            pool: skill_points,
            earned,
            granted: granted_skill_points,
        });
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
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Attribute and connectivity violations among the ranks `proposed` adds to
/// `starting`. Ranks already confirmed are not re-judged, so a build made
/// with a console bypass can still be extended by legal purchases.
pub(crate) fn purchase_violations(
    catalog: &Skills,
    starting: &SkillRanks,
    proposed: &SkillRanks,
    attributes: &AttributeRanks,
) -> Vec<SkillViolation> {
    let reached = reachable_learned(catalog, proposed);
    let mut violations = Vec::new();
    for (skill, rank) in proposed.iter() {
        let start = starting.rank(skill);
        if rank <= start {
            continue;
        }
        let Some(definition) = catalog.get(skill) else {
            violations.push(SkillViolation::UnknownSkill(skill));
            continue;
        };
        let bought = definition
            .ranks
            .iter()
            .zip(1u8..=rank)
            .skip(usize::from(start));
        for (definition_rank, rank_number) in bought {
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
        if !reached.contains(&skill) {
            violations.push(SkillViolation::Disconnected { skill });
        }
    }
    violations
}

/// Facts supplied by the action evaluating passive skill modifiers.
/// Unset defaults match only unconditional modifiers, so conditional
/// benefits and drawbacks stay inactive unless the owning action provides
/// the facts they depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillContext {
    pub(crate) stationary: bool,
    pub(crate) aiming: bool,
    pub(crate) weapon_kind: Option<WeaponKind>,
}

fn condition_matches(condition: SkillCondition, context: &SkillContext) -> bool {
    match condition {
        SkillCondition::Stationary => context.stationary,
        SkillCondition::Aiming => context.aiming,
        SkillCondition::WeaponHandedness(handedness) => context
            .weapon_kind
            .is_some_and(|kind| kind.handedness() == handedness),
        SkillCondition::WeaponKind(kind) => context.weapon_kind == Some(kind),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CompiledConditional {
    percent: i32,
    conditions: Vec<SkillCondition>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CompiledGroup {
    policy: ModifierPolicy,
    min_percent: Option<i32>,
    max_percent: Option<i32>,
    /// Unclamped unconditional modifiers sorted ascending by percent so
    /// combination does not depend on catalog order and drawbacks cancel
    /// before group caps apply.
    unconditional: Vec<i32>,
    /// Conditional modifiers from the current confirmed ranks, sorted
    /// canonically so evaluation does not depend on catalog order.
    conditional: Vec<CompiledConditional>,
}

impl CompiledGroup {
    fn new(definition: &ModifierGroupDefinition) -> Self {
        Self {
            policy: definition.policy,
            min_percent: definition.min_percent,
            max_percent: definition.max_percent,
            unconditional: Vec::new(),
            conditional: Vec::new(),
        }
    }

    fn sort(&mut self) {
        self.unconditional.sort_unstable();
        for modifier in &mut self.conditional {
            modifier.conditions.sort_unstable();
        }
        self.conditional.sort();
    }

    fn evaluate(&self, context: Option<&SkillContext>) -> f64 {
        let mut conditional_index = 0;
        let next_matching = |index: &mut usize| -> Option<i32> {
            let context = context?;
            while let Some(modifier) = self.conditional.get(*index) {
                *index += 1;
                if modifier
                    .conditions
                    .iter()
                    .all(|&condition| condition_matches(condition, context))
                {
                    return Some(modifier.percent);
                }
            }
            None
        };
        match self.policy {
            ModifierPolicy::Additive => {
                let mut total = 0i64;
                let mut any = !self.unconditional.is_empty();
                for &percent in &self.unconditional {
                    total += i64::from(percent);
                }
                while let Some(percent) = next_matching(&mut conditional_index) {
                    total += i64::from(percent);
                    any = true;
                }
                if !any {
                    return 1.0;
                }
                percent_to_factor(clamp_i64(total, self.min_percent, self.max_percent))
            }
            ModifierPolicy::Multiplicative => {
                // Merge both percent-sorted slices without allocating so the
                // multiplication order stays identical across catalog orders.
                let mut unconditional_index = 0;
                let mut next_cond = next_matching(&mut conditional_index);
                let mut product = 1.0f64;
                let mut any = false;
                loop {
                    let next_percent = match (
                        self.unconditional.get(unconditional_index).copied(),
                        next_cond,
                    ) {
                        (Some(u), Some(c)) if u <= c => {
                            unconditional_index += 1;
                            u
                        }
                        (_, Some(c)) => {
                            next_cond = next_matching(&mut conditional_index);
                            c
                        }
                        (Some(u), None) => {
                            unconditional_index += 1;
                            u
                        }
                        (None, None) => break,
                    };
                    product *= 1.0 + f64::from(next_percent) / 100.0;
                    any = true;
                }
                if !any {
                    return 1.0;
                }
                clamp_factor(product, self.min_percent, self.max_percent)
            }
            ModifierPolicy::Strongest => {
                let mut strongest: Option<i32> = None;
                let pick = |best: &mut Option<i32>, percent: i32| {
                    let replace = best.is_none_or(|current| {
                        (percent.unsigned_abs(), percent) > (current.unsigned_abs(), current)
                    });
                    if replace {
                        *best = Some(percent);
                    }
                };
                for &percent in &self.unconditional {
                    pick(&mut strongest, percent);
                }
                while let Some(percent) = next_matching(&mut conditional_index) {
                    pick(&mut strongest, percent);
                }
                let Some(strongest) = strongest else {
                    return 1.0;
                };
                percent_to_factor(clamp_i64(
                    i64::from(strongest),
                    self.min_percent,
                    self.max_percent,
                ))
            }
        }
    }
}

fn clamp_i64(value: i64, min_percent: Option<i32>, max_percent: Option<i32>) -> i64 {
    let mut clamped = value;
    if let Some(min) = min_percent {
        clamped = clamped.max(i64::from(min));
    }
    if let Some(max) = max_percent {
        clamped = clamped.min(i64::from(max));
    }
    clamped
}

fn percent_to_factor(percent: i64) -> f64 {
    let floored = percent.max(i64::from(MIN_MODIFIER_PERCENT));
    let bounded = i32::try_from(floored).unwrap_or(i32::MAX);
    (1.0 + f64::from(bounded) / 100.0).max(0.0)
}

fn clamp_factor(product: f64, min_percent: Option<i32>, max_percent: Option<i32>) -> f64 {
    let mut clamped = product;
    if let Some(min) = min_percent {
        clamped = clamped.max(1.0 + f64::from(min) / 100.0);
    }
    if let Some(max) = max_percent {
        clamped = clamped.min(1.0 + f64::from(max) / 100.0);
    }
    clamped.max(0.0)
}

/// Passive modifier capabilities compiled from the player's confirmed
/// [`SkillRanks`] against the [`Skills`] catalog.
///
/// Only the current rank of each learned perk contributes, so upgrading a
/// perk replaces its previous rank's effects and rebuilding never doubles a
/// bonus. Distinct modifier groups for the same target compose
/// multiplicatively in stable group-ID order. Owning mechanics keep their
/// own bounds, and NPCs never carry this component.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub(crate) struct SkillModifiers {
    groups: BTreeMap<SkillModifierTarget, BTreeMap<ContentId, CompiledGroup>>,
    unconditional: BTreeMap<SkillModifierTarget, f64>,
}

impl SkillModifiers {
    /// Compile confirmed `ranks` against `catalog`, rejecting unknown
    /// skills, over-cap ranks, conflicting modifier group policies, invalid
    /// group references, out-of-range or zero percents, and repeated or
    /// conflicting conditions.
    pub(crate) fn derive(catalog: &Skills, ranks: &SkillRanks) -> Result<Self, String> {
        let group_defs = catalog.modifier_group_map()?;
        let mut groups: BTreeMap<SkillModifierTarget, BTreeMap<ContentId, CompiledGroup>> =
            BTreeMap::new();
        for (skill, rank) in ranks.iter() {
            let Some(rank_index) = usize::from(rank).checked_sub(1) else {
                continue;
            };
            let definition = catalog
                .get(skill)
                .ok_or_else(|| format!("unknown skill {skill}"))?;
            let rank_definition = definition.ranks.get(rank_index).ok_or_else(|| {
                format!(
                    "skill {skill} rank {rank} exceeds its cap of {}",
                    definition.max_rank()
                )
            })?;
            for effect in &rank_definition.effects {
                effect.validate(skill, usize::from(rank), &group_defs)?;
                let SkillEffect::Modifier {
                    target,
                    group,
                    percent,
                    conditions,
                } = effect;
                let group_def = group_defs
                    .get(group)
                    .expect("effect validation guarantees its modifier group exists");
                let entry = groups
                    .entry(*target)
                    .or_default()
                    .entry(*group)
                    .or_insert_with(|| CompiledGroup::new(group_def));
                if conditions.is_empty() {
                    entry.unconditional.push(*percent);
                } else {
                    entry.conditional.push(CompiledConditional {
                        percent: *percent,
                        conditions: conditions.clone(),
                    });
                }
            }
        }
        let mut unconditional = BTreeMap::new();
        for (&target, target_groups) in &mut groups {
            let mut factor = 1.0;
            for group in target_groups.values_mut() {
                group.sort();
                factor *= group.evaluate(None);
            }
            unconditional.insert(target, factor);
        }
        Ok(Self {
            groups,
            unconditional,
        })
    }

    /// Multiplier for `target` under the action facts in `context`.
    /// Returns `1.0` when no confirmed perk affects `target` under `context`.
    pub(crate) fn multiplier(&self, target: SkillModifierTarget, context: &SkillContext) -> f64 {
        let Some(groups) = self.groups.get(&target) else {
            return 1.0;
        };
        if groups.values().all(|group| group.conditional.is_empty()) {
            return self.unconditional_multiplier(target);
        }
        groups
            .values()
            .fold(1.0, |factor, group| factor * group.evaluate(Some(context)))
    }

    /// Cached multiplier for `target` using unconditional modifiers only.
    pub(crate) fn unconditional_multiplier(&self, target: SkillModifierTarget) -> f64 {
        self.unconditional.get(&target).copied().unwrap_or(1.0)
    }
}

/// Scale `base_damage` by an attribute percentage and a confirmed skill
/// multiplier, bounded by `max_multiplier`.
///
/// Actors with no skill modifier keep exact integer rounding identical to
/// `DamageSkillMultiplier::scale`; modified hits round half up with a small
/// floating-point tolerance and saturate to `u16::MAX`.
pub(crate) fn scale_damage_with_skill(
    base_damage: u16,
    attribute_percent: u16,
    skill_multiplier: f64,
    max_multiplier: f64,
) -> u16 {
    use az::SaturatingAs as _;

    if base_damage == 0 || skill_multiplier <= 0.0 {
        return 0;
    }
    let clamped = skill_multiplier.clamp(0.0, max_multiplier);
    if (clamped - 1.0).abs() <= f64::EPSILON {
        let scaled = (u32::from(base_damage) * u32::from(attribute_percent) + 50) / 100;
        return u16::try_from(scaled.min(u32::from(u16::MAX)))
            .expect("scaled damage is clamped to u16::MAX");
    }
    let scaled = f64::from(base_damage) * (f64::from(attribute_percent) / 100.0) * clamped;
    (scaled + 0.5 + 1e-9)
        .floor()
        .clamp(0.0, f64::from(u16::MAX))
        .saturating_as::<u16>()
}

/// Refreshes player-owned [`SkillModifiers`] when entering play and whenever
/// confirmed [`SkillRanks`] change during `AttributeUpdates`.
pub(crate) struct SkillsPlugin;

impl Plugin for SkillsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(GameState::Playing),
            sync_skill_modifiers.run_if(resource_exists::<Skills>),
        )
        .add_systems(
            Update,
            sync_skill_modifiers
                .in_set(AttributeUpdates)
                .run_if(in_state(GameState::Playing))
                .run_if(resource_exists::<Skills>),
        );
    }
}

fn sync_skill_modifiers(
    skills: Res<Skills>,
    mut players: Query<
        (&SkillRanks, &mut SkillModifiers),
        (
            With<Player>,
            Or<(Changed<SkillRanks>, Added<SkillModifiers>)>,
        ),
    >,
) {
    for (ranks, mut modifiers) in &mut players {
        match SkillModifiers::derive(&skills, ranks) {
            Ok(derived) => {
                modifiers.set_if_neq(derived);
            }
            Err(error) => {
                warn!("Could not derive skill modifiers: {error}");
                modifiers.set_if_neq(SkillModifiers::default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{
            BackgroundId, ContentId, SkillBuilder, SkillDefinition, Skills, SkillsBuilder,
            test_backgrounds, test_conditional_modifier, test_items, test_modifier, test_powers,
            test_recipes, test_requirement, test_skill_mut, test_skills,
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
        assert_eq!(
            CharacterProgress::default().skill_unspent,
            0,
            "level 1 starts with an empty pool"
        );

        // A jump from 3 to 6 crosses the even levels 4 and 6: the pool
        // gains those two points on top of the one from level 2.
        let mut progress = CharacterProgress::default();
        progress.advance_to(level(3));
        assert_eq!(progress.skill_unspent, 1);
        progress.advance_to(level(6));
        assert_eq!(progress.skill_unspent, 3);
        // Repeating the same or an older level grants nothing more and
        // never lowers the level.
        assert_eq!(progress.advance_to(level(6)), 0);
        assert_eq!(progress.advance_to(level(4)), 0);
        assert_eq!(progress.level, level(6));
        assert_eq!(progress.skill_unspent, 3);
        // Repeated XP actions at the same level grant nothing either.
        let mut xp = Experience::default();
        let mut acted = CharacterProgress::default();
        let award: u64 = (1..6)
            .map(|value| Experience::required(level(value)).expect("threshold below the cap"))
            .sum();
        xp.gain(award, &mut acted);
        assert_eq!(acted.level, level(6));
        assert_eq!(acted.skill_unspent, 3);
        xp.gain(0, &mut acted);
        xp.gain(1, &mut acted);
        assert_eq!(acted.skill_unspent, 3);

        // Banked remainder: ranks bought from the pool leave the rest
        // banked, and the account explains every earned point at the cap.
        let ranks = SkillRanks::default()
            .with_rank(footwork, 2)
            .with_rank(take_aim, 1);
        assert_eq!(ranks.spent_points(), 3);
        let mut banked = CharacterProgress::default();
        banked.advance_to(level(6));
        banked.skill_unspent -= ranks.spent_points();
        assert_eq!(banked.skill_unspent, 0);
        banked.advance_to(Level::MAX);
        assert_eq!(
            banked.skill_unspent + ranks.spent_points(),
            earned_skill_points(Level::MAX),
            "the level cap accounts for every earned point, spent or banked"
        );
    }

    #[test]
    fn background_ranks_open_the_entry_and_upgrade_ranks_they_meet() {
        let catalog = test_skills();
        for background in BackgroundId::VARIANTS {
            let attributes = background_ranks(*background);
            for entry in catalog.ids().filter(|id| catalog.touches_centre(*id)) {
                let definition = skill(catalog, entry.as_str());
                // Entry rank: one banked point, connected by the centre,
                // so only attribute minimums can block.
                let gate = next_rank_gate(catalog, &SkillRanks::default(), &attributes, 1, entry);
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
                let upgrade = next_rank_gate(catalog, &learned, &attributes, 1, entry);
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

    /// Shortest route from the free centre to `target` (inclusive of
    /// `target`), using graph links only so tests never hardcode ring depth.
    fn shortest_path_from_centre(catalog: &Skills, target: ContentId) -> Vec<ContentId> {
        let mut queue = std::collections::VecDeque::new();
        let mut seen = BTreeSet::new();
        for &entry in &catalog.centre_links {
            if seen.insert(entry) {
                queue.push_back(vec![entry]);
            }
        }
        while let Some(path) = queue.pop_front() {
            let last = *path.last().expect("path is non-empty");
            if last == target {
                return path;
            }
            for neighbour in catalog.neighbours(last) {
                if seen.insert(neighbour) {
                    let mut next = path.clone();
                    next.push(neighbour);
                    queue.push_back(next);
                }
            }
        }
        panic!("catalog skill {target} must be reachable from centre");
    }

    /// Permanent ranks meeting every minimum along `path` up to rank 1,
    /// plus `target` at rank 1.
    fn attributes_meeting_path(
        catalog: &Skills,
        path: &[ContentId],
        target: &SkillDefinition,
    ) -> AttributeRanks {
        let mut attributes = attributes_meeting(target, 1);
        for &id in path {
            let def = catalog.get(id).expect("path skill exists in catalog");
            for requirement in &def.ranks[0].requirements {
                let raised = attributes
                    .rank(requirement.attribute)
                    .max(requirement.minimum);
                attributes = attributes.with_rank(requirement.attribute, raised);
            }
        }
        attributes
    }

    #[test]
    fn hybrids_need_every_minimum_and_open_from_either_neighbour() {
        let catalog = test_skills();
        let hybrids: Vec<&SkillDefinition> = ["skirmisher", "hunter", "alchemist", "battlemage"]
            .into_iter()
            .map(|id| skill(catalog, id))
            .collect();
        for definition in hybrids {
            assert!(
                definition.ranks[0].requirements.len() > 1,
                "{} must require multiple permanent attributes",
                definition.id
            );
            let meeting = attributes_meeting(definition, 1);
            let neighbours = catalog.neighbours(definition.id);
            assert!(
                neighbours.len() > 1,
                "{} connects both neighbouring branches",
                definition.id
            );
            // No learned neighbour: disconnected, however strong the build.
            let stranded =
                next_rank_gate(catalog, &SkillRanks::default(), &meeting, 1, definition.id);
            assert_eq!(
                stranded.blockers,
                [SkillViolation::Disconnected {
                    skill: definition.id
                }],
                "{} without a learned neighbour",
                definition.id
            );
            // Either neighbour's shortest route from the centre at rank one
            // opens the hybrid, with no extra branch spend.
            for &neighbour in &neighbours {
                let path = shortest_path_from_centre(catalog, neighbour);
                let mut ranks = SkillRanks::default();
                for &node in &path {
                    ranks.set_rank(node, 1);
                }
                let path_attrs = attributes_meeting_path(catalog, &path, definition);
                // One banked point beyond the path's spent ranks.
                let gate = next_rank_gate(catalog, &ranks, &path_attrs, 1, definition.id);
                assert!(
                    gate.is_eligible(),
                    "{} opens from {} via {:?} holding rank one, blockers: {:?}",
                    definition.id,
                    neighbour,
                    path,
                    gate.blockers
                );
            }
            // Dropping any single minimum below its requirement blocks,
            // and that attribute is the one reported.
            let first_neighbour = neighbours[0];
            let path = shortest_path_from_centre(catalog, first_neighbour);
            let mut ranks = SkillRanks::default();
            for &node in &path {
                ranks.set_rank(node, 1);
            }
            let path_attrs = attributes_meeting_path(catalog, &path, definition);
            for requirement in &definition.ranks[0].requirements {
                if requirement.minimum < 2 {
                    continue;
                }
                let short = path_attrs
                    .clone()
                    .with_rank(requirement.attribute, requirement.minimum - 1);
                let gate = next_rank_gate(catalog, &ranks, &short, 1, definition.id);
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
        let still_focus = skill(catalog, "still_focus");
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
        let ranks = SkillRanks::default()
            .with_rank(concentration.id, 1)
            .with_rank(still_focus.id, 1);
        // One banked point beyond the two spent ranks, so only the
        // permanent minimums can block.
        let gate = next_rank_gate(catalog, &ranks, attributes, 1, battlemage.id);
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
        let gate = next_rank_gate(catalog, &capped, &meeting, 1, definition.id);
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

        // An empty pool: the points gate alone blocks an otherwise
        // qualified centre entry rank.
        let gate = next_rank_gate(catalog, &SkillRanks::default(), &meeting, 0, definition.id);
        assert_eq!(gate.blockers, [SkillViolation::NoSkillPointsRemaining]);

        // Unknown IDs report themselves, whatever the build holds.
        let missing = ContentId::new("missing_perk");
        let gate = next_rank_gate(catalog, &SkillRanks::default(), &meeting, 1, missing);
        assert_eq!(gate.blockers, [SkillViolation::UnknownSkill(missing)]);
    }

    fn synthetic() -> Skills {
        SkillsBuilder::new()
            .centre_link("alpha")
            .modifier_group(
                "movement_speed",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "melee_damage",
                SkillModifierTarget::MeleeDamage,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "ranged_damage",
                SkillModifierTarget::RangedDamage,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "power_cost",
                SkillModifierTarget::PowerCost,
                ModifierPolicy::Additive,
            )
            .skill(SkillBuilder::new("alpha").rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(
                    SkillModifierTarget::MovementSpeed,
                    "movement_speed",
                    5,
                )],
            ))
            .skill(SkillBuilder::new("beta").rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(
                    SkillModifierTarget::MeleeDamage,
                    "melee_damage",
                    5,
                )],
            ))
            .skill(SkillBuilder::new("gamma").rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(
                    SkillModifierTarget::RangedDamage,
                    "ranged_damage",
                    5,
                )],
            ))
            .skill(SkillBuilder::new("delta").rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(
                    SkillModifierTarget::PowerCost,
                    "power_cost",
                    -5,
                )],
            ))
            .link("alpha", "delta")
            .link("delta", "beta")
            .link("beta", "gamma")
            .link("gamma", "delta")
            .build_validated()
    }

    #[test]
    fn learned_builds_are_rejected_for_every_broken_rule() {
        let catalog = test_skills();
        let footwork = skill(catalog, "footwork");
        let close_quarters = skill(catalog, "close_quarters");
        let cases: Vec<(&str, SkillRanks, Level, u32, u32, Vec<SkillViolation>)> = vec![
            (
                "an empty build at level 1",
                SkillRanks::default(),
                Level::FIRST,
                0,
                0,
                Vec::new(),
            ),
            (
                "a connected build within budget",
                SkillRanks::default()
                    .with_rank(footwork.id, 1)
                    .with_rank(close_quarters.id, 1),
                level_for_points(2),
                0,
                0,
                Vec::new(),
            ),
            (
                "a connected build with a banked pool",
                SkillRanks::default().with_rank(footwork.id, 1),
                level(4),
                1,
                0,
                Vec::new(),
            ),
            (
                "a granted pool balances earned plus granted",
                SkillRanks::default().with_rank(footwork.id, 1),
                level(2),
                2,
                2,
                Vec::new(),
            ),
            (
                "an unknown skill ID",
                SkillRanks::default().with_rank(ContentId::new("missing_perk"), 1),
                level(2),
                0,
                0,
                vec![SkillViolation::UnknownSkill(ContentId::new("missing_perk"))],
            ),
            (
                "overspending at level 1",
                SkillRanks::default().with_rank(footwork.id, 1),
                Level::FIRST,
                0,
                0,
                vec![SkillViolation::SkillPointMismatch {
                    spent: 1,
                    pool: 0,
                    earned: 0,
                    granted: 0,
                }],
            ),
            (
                "an inflated pool without a recorded grant",
                SkillRanks::default().with_rank(footwork.id, 1),
                level(2),
                1,
                0,
                vec![SkillViolation::SkillPointMismatch {
                    spent: 1,
                    pool: 1,
                    earned: 1,
                    granted: 0,
                }],
            ),
            (
                "points destroyed without a refund",
                SkillRanks::default().with_rank(footwork.id, 1),
                level(4),
                0,
                0,
                vec![SkillViolation::SkillPointMismatch {
                    spent: 1,
                    pool: 0,
                    earned: 2,
                    granted: 0,
                }],
            ),
        ];
        for (case, ranks, level, pool, granted, expected) in &cases {
            let result = validate_learned_build(catalog, ranks, *level, *pool, *granted);
            if expected.is_empty() {
                assert_eq!(result, Ok(()), "{case}");
            } else {
                assert_eq!(result, Err(expected.clone()), "{case}");
            }
        }

        over_cap_rank_is_rejected(catalog, footwork);
    }

    fn over_cap_rank_is_rejected(catalog: &Skills, footwork: &SkillDefinition) {
        let max_rank = u8::try_from(footwork.max_rank()).expect("shipped rank counts fit in u8");
        let over_cap = SkillRanks::default().with_rank(footwork.id, max_rank.saturating_add(1));
        assert_eq!(
            validate_learned_build(
                catalog,
                &over_cap,
                Level::MAX,
                earned_skill_points(Level::MAX).saturating_sub(over_cap.spent_points()),
                0,
            ),
            Err(vec![SkillViolation::RankAboveCap {
                skill: footwork.id,
                rank: max_rank.saturating_add(1),
                max_rank: footwork.max_rank(),
            }]),
            "a rank above the cap"
        );
    }

    #[test]
    fn purchases_are_judged_on_attributes_and_paths_only_for_new_ranks() {
        let catalog = test_skills();
        let footwork = skill(catalog, "footwork");
        let required = footwork.ranks[0].requirements[0];
        let short =
            attributes_meeting(footwork, 1).with_rank(required.attribute, required.minimum - 1);
        let learned = SkillRanks::default().with_rank(footwork.id, 1);
        assert_eq!(
            purchase_violations(catalog, &SkillRanks::default(), &learned, &short),
            vec![SkillViolation::MissingAttribute {
                skill: footwork.id,
                rank: 1,
                attribute: required.attribute,
                required: required.minimum,
                current: required.minimum - 1,
            }],
            "an unmet permanent minimum blocks the purchase"
        );
        assert_eq!(
            purchase_violations(catalog, &learned, &learned, &short),
            Vec::new(),
            "a confirmed rank is not judged again"
        );
        assert_eq!(
            validate_learned_build(catalog, &learned, level(2), 0, 0),
            Ok(()),
            "a confirmed bypassed build stays loadable"
        );

        // Mutually connected ranks forming a cycle whose only route to the
        // centre runs through an unlearned perk are still disconnected.
        let synthetic = synthetic();
        let cycle = SkillRanks::default()
            .with_rank(ContentId::new("beta"), 1)
            .with_rank(ContentId::new("gamma"), 1)
            .with_rank(ContentId::new("delta"), 1);
        let attributes = AttributeRanks::default().with_rank(AttributeId::Strength, 5);
        let violations =
            purchase_violations(&synthetic, &SkillRanks::default(), &cycle, &attributes);
        assert_eq!(
            violations,
            ["beta", "delta", "gamma"].map(|id| SkillViolation::Disconnected {
                skill: ContentId::new(id)
            }),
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
        assert_eq!(
            app.world()
                .get::<CharacterProgress>(player)
                .expect("the player owns progression with the skill pool")
                .skill_unspent,
            0
        );
        let modifiers = app
            .world()
            .get::<SkillModifiers>(player)
            .expect("the player owns derived skill modifiers");
        assert_eq!(*modifiers, SkillModifiers::default());
    }

    fn assert_factor(actual: f64, expected: f64, label: &str) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "{label}: expected {expected}, got {actual}"
        );
    }

    fn skills_app(catalog: Skills, state: GameState) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin, SkillsPlugin))
            .insert_state(state)
            .insert_resource(catalog);
        app
    }

    fn modifier_fixture() -> Skills {
        SkillsBuilder::new()
            .centre_links(&["stride", "steady", "heft", "ward"])
            .capped_modifier_group(
                "speed_add",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Additive,
                -50,
                25,
            )
            .capped_modifier_group(
                "speed_aim",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Multiplicative,
                -40,
                10,
            )
            .capped_modifier_group(
                "melee_add",
                SkillModifierTarget::MeleeDamage,
                ModifierPolicy::Additive,
                -50,
                50,
            )
            .capped_modifier_group(
                "melee_stance",
                SkillModifierTarget::MeleeDamage,
                ModifierPolicy::Strongest,
                -30,
                20,
            )
            .capped_modifier_group(
                "ranged_mul",
                SkillModifierTarget::RangedDamage,
                ModifierPolicy::Multiplicative,
                -40,
                40,
            )
            .capped_modifier_group(
                "power_strong",
                SkillModifierTarget::PowerCost,
                ModifierPolicy::Strongest,
                -50,
                -5,
            )
            .skill(
                SkillBuilder::new("stride")
                    .rank(
                        vec![test_requirement(AttributeId::Endurance, 5)],
                        vec![test_modifier(
                            SkillModifierTarget::MovementSpeed,
                            "speed_add",
                            5,
                        )],
                    )
                    .rank(
                        vec![test_requirement(AttributeId::Endurance, 10)],
                        vec![test_modifier(
                            SkillModifierTarget::MovementSpeed,
                            "speed_add",
                            12,
                        )],
                    ),
            )
            .skill(SkillBuilder::new("swift").rank(
                vec![test_requirement(AttributeId::Agility, 5)],
                vec![test_modifier(
                    SkillModifierTarget::MovementSpeed,
                    "speed_add",
                    8,
                )],
            ))
            .skill(SkillBuilder::new("steady").rank(
                vec![test_requirement(AttributeId::Marksmanship, 5)],
                vec![
                    test_conditional_modifier(
                        SkillModifierTarget::RangedDamage,
                        "ranged_mul",
                        15,
                        vec![SkillCondition::Stationary],
                    ),
                    test_conditional_modifier(
                        SkillModifierTarget::MovementSpeed,
                        "speed_aim",
                        -20,
                        vec![SkillCondition::Aiming],
                    ),
                ],
            ))
            .skill(SkillBuilder::new("heft").rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![
                    test_conditional_modifier(
                        SkillModifierTarget::MeleeDamage,
                        "melee_add",
                        10,
                        vec![SkillCondition::WeaponHandedness(
                            crate::equipment::Handedness::TwoHanded,
                        )],
                    ),
                    test_conditional_modifier(
                        SkillModifierTarget::MeleeDamage,
                        "melee_stance",
                        8,
                        vec![SkillCondition::WeaponKind(
                            crate::equipment::WeaponKind::Staff,
                        )],
                    ),
                ],
            ))
            .skill(SkillBuilder::new("ward").rank(
                vec![test_requirement(AttributeId::Focus, 5)],
                vec![test_conditional_modifier(
                    SkillModifierTarget::PowerCost,
                    "power_strong",
                    -10,
                    vec![SkillCondition::Aiming],
                )],
            ))
            .link("stride", "swift")
            .build_validated()
    }

    fn policy_fixture() -> Skills {
        use SkillModifierTarget::{MeleeDamage, MovementSpeed, PowerCost, RangedDamage};
        let s = SkillCondition::Stationary;
        let a = SkillCondition::Aiming;
        let specs = [
            ("add_a", MeleeDamage, "add_capped", 30, vec![]),
            ("add_b", MeleeDamage, "add_capped", 5, vec![]),
            ("add_drawback", MeleeDamage, "add_capped", -20, vec![a]),
            ("add_unbounded_a", RangedDamage, "add_floor", -70, vec![]),
            ("add_unbounded_b", RangedDamage, "add_floor", -50, vec![]),
            ("mul_a", MovementSpeed, "mul_primary", 20, vec![]),
            ("mul_b", MovementSpeed, "mul_primary", 20, vec![]),
            ("mul_extra", MovementSpeed, "mul_secondary", -10, vec![]),
            ("str_neg_small", PowerCost, "strong_cost", -5, vec![]),
            ("str_neg_big", PowerCost, "strong_cost", -15, vec![]),
            ("str_pos_tie", PowerCost, "strong_cost", 10, vec![s]),
            ("str_neg_tie", PowerCost, "strong_cost", -10, vec![s]),
            ("str_cap", PowerCost, "strong_cost", -45, vec![a]),
        ];
        let mut builder = SkillsBuilder::new()
            .capped_modifier_group("add_capped", MeleeDamage, ModifierPolicy::Additive, -25, 20)
            .modifier_group("add_floor", RangedDamage, ModifierPolicy::Additive)
            .capped_modifier_group(
                "mul_primary",
                MovementSpeed,
                ModifierPolicy::Multiplicative,
                -20,
                30,
            )
            .modifier_group(
                "mul_secondary",
                MovementSpeed,
                ModifierPolicy::Multiplicative,
            )
            .capped_modifier_group("strong_cost", PowerCost, ModifierPolicy::Strongest, -30, 15);
        for (id, target, group, percent, conditions) in specs {
            let effect = if conditions.is_empty() {
                test_modifier(target, group, percent)
            } else {
                test_conditional_modifier(target, group, percent, conditions)
            };
            builder = builder.centre_link(id).skill(SkillBuilder::new(id).rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![effect],
            ));
        }
        builder.build_validated()
    }

    #[test]
    fn upgrading_replaces_previous_rank_composes_unrelated_perks_and_repeated_sync_does_not_double()
    {
        let catalog = modifier_fixture();
        let stride = skill(&catalog, "stride").id;
        let swift = skill(&catalog, "swift").id;
        let heft = skill(&catalog, "heft").id;
        let mut app = skills_app(catalog, GameState::Playing);
        let player = app.world_mut().spawn(Player::default()).id();
        let ctx = SkillContext {
            weapon_kind: Some(crate::equipment::WeaponKind::Spear),
            ..SkillContext::default()
        };

        // Rank 1 alone.
        app.world_mut()
            .get_mut::<SkillRanks>(player)
            .expect("player ranks")
            .set_rank(stride, 1);
        app.update();
        let modifiers = app
            .world()
            .get::<SkillModifiers>(player)
            .expect("modifiers");
        assert_factor(
            modifiers.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.05,
            "rank 1 speed",
        );

        // Upgrade to rank 2: replaces rank 1 (1.12, not 1.17).
        app.world_mut()
            .get_mut::<SkillRanks>(player)
            .expect("player ranks")
            .set_rank(stride, 2);
        app.update();
        let modifiers = app
            .world()
            .get::<SkillModifiers>(player)
            .expect("modifiers");
        assert_factor(
            modifiers.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.12,
            "rank 2 replaces rank 1",
        );

        // Unrelated perks compose on the same target and stay independent on others.
        {
            let mut ranks = app
                .world_mut()
                .get_mut::<SkillRanks>(player)
                .expect("player ranks");
            ranks.set_rank(swift, 1);
            ranks.set_rank(heft, 1);
        }
        app.update();
        let modifiers = app
            .world()
            .get::<SkillModifiers>(player)
            .expect("modifiers");
        assert_factor(
            modifiers.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.20,
            "unrelated speed perks compose additively",
        );
        assert_factor(
            modifiers.multiplier(SkillModifierTarget::MeleeDamage, &ctx),
            1.10,
            "unrelated melee perk applies independently",
        );

        // Repeated idle ticks and a no-op rank mutation never double the benefit.
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .get_mut::<SkillRanks>(player)
            .expect("player ranks")
            .set_changed();
        app.update();
        let after_repeat = app
            .world()
            .get::<SkillModifiers>(player)
            .expect("modifiers");
        assert_factor(
            after_repeat.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.20,
            "repeated sync does not double",
        );

        // Clearing a rank removes its contribution.
        app.world_mut()
            .get_mut::<SkillRanks>(player)
            .expect("player ranks")
            .set_rank(stride, 0);
        app.update();
        let modifiers = app
            .world()
            .get::<SkillModifiers>(player)
            .expect("modifiers");
        assert_factor(
            modifiers.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.08,
            "clearing stride leaves only swift",
        );
    }

    #[test]
    fn same_frame_rank_change_syncs_before_combat_detect() {
        #[derive(Resource, Default)]
        struct ObservedSpeed(Option<f64>);

        let catalog = modifier_fixture();
        let stride = skill(&catalog, "stride").id;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            crate::attributes::AttributesPlugin,
            SkillsPlugin,
        ))
        .insert_state(GameState::Playing)
        .insert_resource(catalog)
        .init_resource::<crate::ui::menu_ui::PlayerMenu>()
        .init_resource::<ObservedSpeed>()
        .add_systems(
            Update,
            (|player: Single<&SkillModifiers, With<Player>>,
              mut observed: ResMut<ObservedSpeed>| {
                observed.0 =
                    Some(player.unconditional_multiplier(SkillModifierTarget::MovementSpeed));
            })
            .in_set(crate::combat::CombatSystems::Detect),
        );

        let player = app.world_mut().spawn(Player::default()).id();
        app.update();
        app.world_mut()
            .get_mut::<SkillRanks>(player)
            .expect("player ranks")
            .set_rank(stride, 1);
        app.update();
        let seen = app
            .world()
            .resource::<ObservedSpeed>()
            .0
            .expect("detect probe ran");
        assert_factor(
            seen,
            1.05,
            "CombatSystems::Detect sees the same-frame skill modifier update",
        );
    }

    #[test]
    fn conditional_benefit_and_drawback_evaluate_per_action_context_alongside_unconditional_passive()
     {
        use crate::equipment::WeaponKind;

        let catalog = modifier_fixture();
        let ranks = SkillRanks::default()
            .with_rank(skill(&catalog, "stride").id, 1)
            .with_rank(skill(&catalog, "steady").id, 1)
            .with_rank(skill(&catalog, "heft").id, 1)
            .with_rank(skill(&catalog, "ward").id, 1);
        let modifiers = SkillModifiers::derive(&catalog, &ranks).expect("modifiers derive");

        // Each row represents a changing action context between actions.
        let cases = [
            (
                "moving hip-fire unarmed",
                SkillContext::default(),
                1.05,
                1.0,
                1.0,
                1.0,
            ),
            (
                "stationary hip-fire unarmed",
                SkillContext {
                    stationary: true,
                    aiming: false,
                    weapon_kind: None,
                },
                1.05,
                1.15,
                1.0,
                1.0,
            ),
            (
                "moving aiming musket",
                SkillContext {
                    stationary: false,
                    aiming: true,
                    weapon_kind: Some(WeaponKind::Musket),
                },
                1.05 * 0.80,
                1.0,
                // Musket is two-handed, so WeaponHandedness(TwoHanded) matches
                // when queried directly; melee actions only pass melee weapons.
                1.10,
                0.90,
            ),
            (
                "stationary aiming musket",
                SkillContext {
                    stationary: true,
                    aiming: true,
                    weapon_kind: Some(WeaponKind::Musket),
                },
                1.05 * 0.80,
                1.15,
                1.10,
                0.90,
            ),
            (
                "one-handed shortsword",
                SkillContext {
                    weapon_kind: Some(WeaponKind::Shortsword),
                    ..SkillContext::default()
                },
                1.05,
                1.0,
                1.0,
                1.0,
            ),
            (
                "two-handed spear",
                SkillContext {
                    weapon_kind: Some(WeaponKind::Spear),
                    ..SkillContext::default()
                },
                1.05,
                1.0,
                1.10,
                1.0,
            ),
            (
                "two-handed staff",
                SkillContext {
                    weapon_kind: Some(WeaponKind::Staff),
                    ..SkillContext::default()
                },
                1.05,
                1.0,
                1.10 * 1.08,
                1.0,
            ),
        ];
        for (label, context, speed, ranged, melee, power) in cases {
            assert_factor(
                modifiers.multiplier(SkillModifierTarget::MovementSpeed, &context),
                speed,
                &format!("{label} speed"),
            );
            assert_factor(
                modifiers.multiplier(SkillModifierTarget::RangedDamage, &context),
                ranged,
                &format!("{label} ranged"),
            );
            assert_factor(
                modifiers.multiplier(SkillModifierTarget::MeleeDamage, &context),
                melee,
                &format!("{label} melee"),
            );
            assert_factor(
                modifiers.multiplier(SkillModifierTarget::PowerCost, &context),
                power,
                &format!("{label} power cost"),
            );
        }
    }

    #[test]
    fn combination_policies_and_limits_are_deterministic_across_catalog_order() {
        let catalog = policy_fixture();
        let mut reversed = catalog.clone();
        reversed.modifier_groups.reverse();
        reversed.skills.reverse();
        reversed.centre_links.reverse();
        reversed.links.reverse();
        for skill in &mut reversed.skills {
            for rank in &mut skill.ranks {
                rank.effects.reverse();
                for effect in &mut rank.effects {
                    let SkillEffect::Modifier { conditions, .. } = effect;
                    conditions.reverse();
                }
            }
        }
        reversed.validate().expect("reversed catalog stays valid");

        // Additive cap clamps after combining unconditional (+30) and drawback (-20).
        let add_ranks = SkillRanks::default()
            .with_rank(ContentId::new("add_a"), 1)
            .with_rank(ContentId::new("add_drawback"), 1);
        let add_mods = SkillModifiers::derive(&catalog, &add_ranks).expect("additive derives");
        assert_eq!(
            add_mods,
            SkillModifiers::derive(&reversed, &add_ranks).expect("reversed additive derives")
        );
        assert_factor(
            add_mods.multiplier(SkillModifierTarget::MeleeDamage, &SkillContext::default()),
            1.20,
            "additive capped without drawback",
        );
        assert_factor(
            add_mods.multiplier(
                SkillModifierTarget::MeleeDamage,
                &SkillContext {
                    aiming: true,
                    ..SkillContext::default()
                },
            ),
            1.10,
            "additive drawback cancels unclamped bonus before cap",
        );

        // Unbounded additive drawbacks floor at 0.0 instead of inverting negative.
        let floor_ranks = SkillRanks::default()
            .with_rank(ContentId::new("add_unbounded_a"), 1)
            .with_rank(ContentId::new("add_unbounded_b"), 1);
        let floor_mods = SkillModifiers::derive(&catalog, &floor_ranks).expect("floor derives");
        assert_factor(
            floor_mods.unconditional_multiplier(SkillModifierTarget::RangedDamage),
            0.0,
            "additive floors at zero multiplier",
        );

        // Multiplicative combines within each capped group, then across groups.
        let mul_ranks = SkillRanks::default()
            .with_rank(ContentId::new("mul_a"), 1)
            .with_rank(ContentId::new("mul_b"), 1)
            .with_rank(ContentId::new("mul_extra"), 1);
        let mul_mods = SkillModifiers::derive(&catalog, &mul_ranks).expect("mul derives");
        assert_eq!(
            mul_mods,
            SkillModifiers::derive(&reversed, &mul_ranks).expect("reversed mul derives")
        );
        assert_factor(
            mul_mods.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.30 * 0.90,
            "multiplicative clamps primary group at +30% then composes secondary -10%",
        );

        // Strongest picks largest magnitude, breaks exact ties positive, and clamps.
        let strong_ranks = SkillRanks::default()
            .with_rank(ContentId::new("str_neg_small"), 1)
            .with_rank(ContentId::new("str_neg_big"), 1);
        let strong_mods =
            SkillModifiers::derive(&catalog, &strong_ranks).expect("strongest derives");
        assert_eq!(
            strong_mods,
            SkillModifiers::derive(&reversed, &strong_ranks).expect("reversed strongest derives")
        );
        assert_factor(
            strong_mods.unconditional_multiplier(SkillModifierTarget::PowerCost),
            0.85,
            "strongest keeps larger negative discount",
        );

        let tie_ranks = SkillRanks::default()
            .with_rank(ContentId::new("str_pos_tie"), 1)
            .with_rank(ContentId::new("str_neg_tie"), 1)
            .with_rank(ContentId::new("str_cap"), 1);
        let tie_mods = SkillModifiers::derive(&catalog, &tie_ranks).expect("tie derives");
        assert_eq!(
            tie_mods,
            SkillModifiers::derive(&reversed, &tie_ranks).expect("reversed tie derives")
        );
        assert_factor(
            tie_mods.multiplier(
                SkillModifierTarget::PowerCost,
                &SkillContext {
                    stationary: true,
                    ..SkillContext::default()
                },
            ),
            1.10,
            "exact magnitude tie resolves positive regardless of catalog order",
        );
        assert_factor(
            tie_mods.multiplier(
                SkillModifierTarget::PowerCost,
                &SkillContext {
                    aiming: true,
                    ..SkillContext::default()
                },
            ),
            0.70,
            "strongest clamps below min_percent",
        );
    }

    #[test]
    fn draft_has_no_effect_restoration_matches_and_npcs_are_unchanged() {
        use crate::attributes::{
            BlockCostMultiplier, CarryLimits, MeleeDamageMultiplier, MovementCosts,
            PriceMultiplier, RangedDamageMultiplier,
        };
        use crate::combat::{Health, HealthRecovery};
        use crate::player::Stamina;

        let catalog = modifier_fixture();
        let confirmed = SkillRanks::default()
            .with_rank(skill(&catalog, "stride").id, 1)
            .with_rank(skill(&catalog, "steady").id, 1);
        let draft = confirmed
            .clone()
            .with_rank(skill(&catalog, "stride").id, 2)
            .with_rank(skill(&catalog, "swift").id, 1);

        let mut live = skills_app(catalog.clone(), GameState::Playing);
        let player = live
            .world_mut()
            .spawn((Player::default(), confirmed.clone()))
            .id();
        let npc = live
            .world_mut()
            .spawn(AttributeRanks::default().actor_components())
            .id();
        // A separate entity holding proposed ranks (like a draft) never
        // affects the player or receives derived modifiers.
        let bystander = live.world_mut().spawn(draft.clone()).id();
        live.update();

        let live_mods = live
            .world()
            .get::<SkillModifiers>(player)
            .expect("live modifiers")
            .clone();
        assert_factor(
            live_mods.unconditional_multiplier(SkillModifierTarget::MovementSpeed),
            1.05,
            "draft does not affect confirmed modifiers",
        );
        assert!(live.world().get::<SkillModifiers>(bystander).is_none());
        assert!(live.world().get::<SkillRanks>(npc).is_none());
        assert!(live.world().get::<SkillModifiers>(npc).is_none());
        let baseline = AttributeRanks::default().effects();
        let npc_ref = live.world().entity(npc);
        assert_eq!(
            npc_ref.get::<Health>().expect("npc health").maximum(),
            baseline.health
        );
        assert_eq!(
            npc_ref
                .get::<HealthRecovery>()
                .expect("npc recovery")
                .rate(),
            baseline.health_per_second
        );
        assert_eq!(
            npc_ref.get::<Stamina>().expect("npc stamina").tuning(),
            (baseline.stamina, baseline.stamina_per_second)
        );
        assert_eq!(
            npc_ref.get::<MovementCosts>(),
            Some(&baseline.movement_costs())
        );
        assert_eq!(
            npc_ref.get::<MeleeDamageMultiplier>(),
            Some(&baseline.melee_multiplier())
        );
        assert_eq!(
            npc_ref.get::<RangedDamageMultiplier>(),
            Some(&baseline.ranged_multiplier())
        );
        assert!(npc_ref.get::<CarryLimits>().is_some());
        assert!(npc_ref.get::<BlockCostMultiplier>().is_some());
        assert!(npc_ref.get::<PriceMultiplier>().is_some());

        // Restoring a player in Loading derives the exact same values on
        // entering Playing before any Playing Update tick runs.
        let mut restored_app = skills_app(catalog, GameState::Loading);
        let restored = restored_app
            .world_mut()
            .spawn((Player::default(), confirmed))
            .id();
        restored_app
            .world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        restored_app
            .world_mut()
            .run_schedule(bevy::state::state::StateTransition);
        assert_eq!(
            restored_app.world().get::<SkillModifiers>(restored),
            Some(&live_mods),
            "restored player derives identical modifiers on entering play"
        );
        // Replacing confirmed ranks with an empty build clears modifiers.
        restored_app
            .world_mut()
            .entity_mut(restored)
            .insert(SkillRanks::default());
        restored_app.update();
        assert_eq!(
            restored_app.world().get::<SkillModifiers>(restored),
            Some(&SkillModifiers::default())
        );
    }

    #[test]
    fn derive_rejects_unknown_skills_over_cap_ranks_and_invalid_group_references() {
        let base = modifier_fixture();
        let stride = skill(&base, "stride").id;
        let max_rank =
            u8::try_from(skill(&base, "stride").max_rank()).expect("fixture rank count fits in u8");

        // Built unvalidated so the duplicate reaches `derive` itself.
        let duplicate_group = SkillsBuilder::new()
            .centre_link("stride")
            .modifier_group(
                "speed_add",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "speed_add",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Strongest,
            )
            .skill(SkillBuilder::new("stride").rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(
                    SkillModifierTarget::MovementSpeed,
                    "speed_add",
                    5,
                )],
            ))
            .build();
        let mut missing_group = base.clone();
        missing_group.modifier_groups.clear();
        let mut mismatched_target = base.clone();
        mismatched_target.modifier_groups[0].target = SkillModifierTarget::MeleeDamage;
        let mut zero_percent = base.clone();
        test_skill_mut(&mut zero_percent, "stride").ranks[0].effects[0] = SkillEffect::Modifier {
            target: SkillModifierTarget::MovementSpeed,
            group: ContentId::new("speed_add"),
            percent: 0,
            conditions: Vec::new(),
        };
        let mut conflicting_conditions = base.clone();
        test_skill_mut(&mut conflicting_conditions, "stride").ranks[0].effects[0] =
            SkillEffect::Modifier {
                target: SkillModifierTarget::MovementSpeed,
                group: ContentId::new("speed_add"),
                percent: 5,
                conditions: vec![
                    SkillCondition::WeaponHandedness(crate::equipment::Handedness::OneHanded),
                    SkillCondition::WeaponKind(crate::equipment::WeaponKind::Spear),
                ],
            };

        let stride_rank_one = SkillRanks::default().with_rank(stride, 1);
        for (label, catalog, ranks, expected) in [
            (
                "unknown skill",
                &base,
                SkillRanks::default().with_rank(ContentId::new("missing_perk"), 1),
                "missing_perk",
            ),
            (
                "rank above cap",
                &base,
                SkillRanks::default().with_rank(stride, max_rank.saturating_add(1)),
                "exceeds its cap",
            ),
            (
                "duplicate group with conflicting policy",
                &duplicate_group,
                stride_rank_one.clone(),
                "duplicate modifier group",
            ),
            (
                "missing modifier group",
                &missing_group,
                stride_rank_one.clone(),
                "unknown modifier group",
            ),
            (
                "group target mismatch",
                &mismatched_target,
                stride_rank_one.clone(),
                "which targets",
            ),
            (
                "zero percent effect",
                &zero_percent,
                stride_rank_one.clone(),
                "percent 0",
            ),
            (
                "conflicting weapon conditions",
                &conflicting_conditions,
                stride_rank_one,
                "conflicting weapon conditions",
            ),
        ] {
            let error = SkillModifiers::derive(catalog, &ranks).expect_err(label);
            assert!(error.contains(expected), "{label}: {error}");
        }
    }

    fn background_at_level(id: BackgroundId, target_level: Level) -> (AttributeRanks, u32) {
        let mut progress = CharacterProgress::default();
        progress.advance_to(target_level);
        (background_ranks(id), progress.unspent)
    }

    fn can_fund_build(
        catalog: &Skills,
        base: &AttributeRanks,
        attr_budget: u32,
        level: Level,
        ranks: &SkillRanks,
    ) -> Result<(), String> {
        let mut raised = base.clone();
        let mut spent_attrs = 0u32;
        for (id, rank) in ranks.iter() {
            let def = catalog
                .get(id)
                .ok_or_else(|| format!("unknown skill {id}"))?;
            for rank_def in &def.ranks[..usize::from(rank).min(def.max_rank())] {
                for req in &rank_def.requirements {
                    let current = raised.rank(req.attribute);
                    if current < req.minimum {
                        spent_attrs += u32::from(req.minimum - current);
                        raised = raised.with_rank(req.attribute, req.minimum);
                    }
                }
            }
        }
        if spent_attrs > attr_budget {
            return Err(format!(
                "needs {spent_attrs} attribute points, only {attr_budget} earned"
            ));
        }
        // The pool a build at `level` banks after buying `ranks`.
        let pool = earned_skill_points(level).saturating_sub(ranks.spent_points());
        let mut violations = purchase_violations(catalog, &SkillRanks::default(), ranks, &raised);
        if let Err(account) = validate_learned_build(catalog, ranks, level, pool, 0) {
            violations.extend(account);
        }
        if violations.is_empty() {
            Ok(())
        } else {
            Err(format!("{violations:?}"))
        }
    }

    fn sample_context(conditions: &[SkillCondition]) -> SkillContext {
        let mut ctx = SkillContext::default();
        for &cond in conditions {
            match cond {
                SkillCondition::Stationary => ctx.stationary = true,
                SkillCondition::Aiming => ctx.aiming = true,
                SkillCondition::WeaponKind(kind) => ctx.weapon_kind = Some(kind),
                SkillCondition::WeaponHandedness(crate::equipment::Handedness::OneHanded) => {
                    ctx.weapon_kind.get_or_insert(WeaponKind::Shortsword);
                }
                SkillCondition::WeaponHandedness(crate::equipment::Handedness::TwoHanded) => {
                    ctx.weapon_kind.get_or_insert(WeaponKind::Spear);
                }
            }
        }
        ctx
    }

    fn perk_branch_lists() -> [(&'static str, &'static [&'static str]); 4] {
        [
            (
                "Melee",
                &[
                    "footwork",
                    "wide_sweep",
                    "close_quarters",
                    "long_reach",
                    "heavy_swing",
                ],
            ),
            (
                "Ranged",
                &[
                    "take_aim",
                    "split_shot",
                    "on_the_move",
                    "steady_aim",
                    "sniper",
                ],
            ),
            (
                "Noncombat",
                &[
                    "gatherer",
                    "batch_work",
                    "surveyor",
                    "field_craft",
                    "trail_stride",
                ],
            ),
            (
                "Powers",
                &[
                    "concentration",
                    "composure",
                    "still_focus",
                    "overchannel",
                    "deep_well",
                ],
            ),
        ]
    }

    #[test]
    fn shipped_catalog_enforces_four_branches_hybrid_ring_and_live_effects() {
        let catalog = test_skills();
        let total_ranks: u32 = catalog
            .skills
            .iter()
            .map(|def| u32::try_from(def.max_rank()).expect("rank count fits in u32"))
            .sum();
        assert!(
            total_ranks > earned_skill_points(Level::MAX),
            "universal mastery must exceed the level-cap budget ({total_ranks} vs {})",
            earned_skill_points(Level::MAX)
        );
        for (branch, ids) in perk_branch_lists() {
            assert!(ids.len() >= 5, "{branch} has entry, mid, and outer perks");
            for id in ids {
                assert!(catalog.get(ContentId::new(id)).is_some(), "{branch}: {id}");
            }
        }
        for def in &catalog.skills {
            let mut prev_effects: Option<BTreeMap<SkillModifierTarget, i32>> = None;
            for (idx, rank_def) in def.ranks.iter().enumerate() {
                let rank_num = u8::try_from(idx + 1).expect("rank fits in u8");
                let ranks = SkillRanks::default().with_rank(def.id, rank_num);
                let mods = SkillModifiers::derive(catalog, &ranks).expect("rank derives");
                let mut magnitudes: BTreeMap<SkillModifierTarget, i32> = BTreeMap::new();
                for effect in &rank_def.effects {
                    let SkillEffect::Modifier {
                        target,
                        percent,
                        conditions,
                        ..
                    } = effect;
                    if *target == SkillModifierTarget::PowerCost {
                        assert!(
                            conditions
                                .iter()
                                .all(|c| matches!(c, SkillCondition::Stationary)),
                            "{} rank {rank_num}: PowerCost cannot use conditions unevaluated by power_cast_context",
                            def.id
                        );
                    }
                    let ctx = sample_context(conditions);
                    let factor = mods.multiplier(*target, &ctx);
                    assert!(
                        (factor - 1.0).abs() > 1e-9,
                        "{} rank {rank_num} {target:?} must change its live multiplier under {ctx:?}",
                        def.id
                    );
                    magnitudes.insert(
                        *target,
                        magnitudes.get(target).copied().unwrap_or(0) + percent,
                    );
                }
                if let Some(prev) = &prev_effects {
                    let improved = magnitudes.iter().any(|(target, &pct)| {
                        let old = prev.get(target).copied().unwrap_or(0);
                        match target {
                            SkillModifierTarget::RangedSpread
                            | SkillModifierTarget::PowerCost
                            | SkillModifierTarget::CraftingCost => pct < old,
                            _ => pct > old,
                        }
                    });
                    assert!(
                        improved,
                        "{} rank {rank_num} must improve a benefit or soften a drawback over rank {}",
                        def.id, idx
                    );
                }
                prev_effects = Some(magnitudes);
            }
        }
    }

    #[test]
    fn all_backgrounds_can_pursue_every_branch_within_earned_budgets_and_cap_specialists() {
        #[derive(Clone, Copy)]
        enum CapRank {
            Max,
            BelowMax,
        }

        let catalog = test_skills();
        let branches = perk_branch_lists();
        let entry_ids: Vec<ContentId> = catalog.centre_links.clone();
        let entry_level = level_for_points(1);
        for &background in BackgroundId::VARIANTS {
            let (base, early_pts) = background_at_level(background, entry_level);
            for &entry in &entry_ids {
                let build = SkillRanks::default().with_rank(entry, 1);
                can_fund_build(catalog, &base, early_pts, entry_level, &build).unwrap_or_else(
                    |err| {
                        panic!(
                            "{background:?} cannot afford entry {entry} at level {}: {err}",
                            entry_level.get()
                        )
                    },
                );
            }
            let (cap_base, cap_pts) = background_at_level(background, Level::MAX);
            for (branch, ids) in branches {
                let mut maxed = SkillRanks::default();
                for id in ids {
                    let def = skill(catalog, id);
                    let max_r = u8::try_from(def.max_rank()).expect("rank fits in u8");
                    maxed.set_rank(def.id, max_r);
                }
                can_fund_build(catalog, &cap_base, cap_pts, Level::MAX, &maxed).unwrap_or_else(
                    |err| panic!("{background:?} cannot max {branch} by level cap: {err}"),
                );
            }
        }

        let total_ranks: u32 = catalog
            .skills
            .iter()
            .map(|def| u32::try_from(def.max_rank()).expect("rank fits in u32"))
            .sum();

        // Representative early builds stay affordable well within early progression.
        for (label, bg, ids) in [
            (
                "Mystic reaching Battlemage",
                BackgroundId::Mystic,
                &["concentration", "still_focus", "battlemage"][..],
            ),
            (
                "Rogue reaching Skirmisher",
                BackgroundId::Rogue,
                &["footwork", "close_quarters", "skirmisher"][..],
            ),
            (
                "Trader unlocking Surveyor dialogue",
                BackgroundId::Trader,
                &["gatherer", "surveyor"][..],
            ),
            (
                "Explorer reaching Gatherer and Wide Sweep",
                BackgroundId::Explorer,
                &["gatherer", "footwork", "wide_sweep"][..],
            ),
        ] {
            let build = ids.iter().fold(SkillRanks::default(), |ranks, id| {
                ranks.with_rank(ContentId::new(id), 1)
            });
            let earliest = (1..=MAX_LEVEL)
                .map(level)
                .find(|&lvl| {
                    let (base, pts) = background_at_level(bg, lvl);
                    can_fund_build(catalog, &base, pts, lvl, &build).is_ok()
                })
                .unwrap_or_else(|| panic!("early build '{label}' is unaffordable by level cap"));
            assert!(
                earliest.get() < MAX_LEVEL / 4,
                "early build '{label}' took until level {}, expected early progression",
                earliest.get()
            );
        }

        // Representative level-cap specialists leaving meaningful choices unbought.
        let resolve_rank = |id: &str, kind: CapRank| {
            let max_r = skill(catalog, id).max_rank();
            let target = match kind {
                CapRank::Max => max_r,
                CapRank::BelowMax => max_r.saturating_sub(1).max(1),
            };
            u8::try_from(target).expect("rank fits in u8")
        };
        for (label, bg, primary, extras) in [
            (
                "Soldier Melee + Skirmisher",
                BackgroundId::Soldier,
                "Melee",
                &[
                    ("skirmisher", CapRank::Max),
                    ("take_aim", CapRank::BelowMax),
                    ("split_shot", CapRank::BelowMax),
                ][..],
            ),
            (
                "Mystic Powers + Battlemage + Melee",
                BackgroundId::Mystic,
                "Powers",
                &[
                    ("battlemage", CapRank::Max),
                    ("wide_sweep", CapRank::Max),
                    ("footwork", CapRank::BelowMax),
                ][..],
            ),
            (
                "Trapper Ranged + Hunter + Noncombat",
                BackgroundId::Trapper,
                "Ranged",
                &[
                    ("hunter", CapRank::Max),
                    ("batch_work", CapRank::Max),
                    ("gatherer", CapRank::BelowMax),
                ][..],
            ),
            (
                "Trader Noncombat + Alchemist + Powers",
                BackgroundId::Trader,
                "Noncombat",
                &[
                    ("alchemist", CapRank::Max),
                    ("composure", CapRank::BelowMax),
                    ("concentration", CapRank::BelowMax),
                ][..],
            ),
        ] {
            let (_, primary_ids) = branches
                .iter()
                .find(|(name, _)| *name == primary)
                .expect("primary branch exists");
            let mut build = SkillRanks::default();
            for &id in *primary_ids {
                build.set_rank(ContentId::new(id), resolve_rank(id, CapRank::Max));
            }
            for &(id, kind) in extras {
                build.set_rank(ContentId::new(id), resolve_rank(id, kind));
            }
            let (base, pts) = background_at_level(bg, Level::MAX);
            can_fund_build(catalog, &base, pts, Level::MAX, &build)
                .unwrap_or_else(|err| panic!("cap build '{label}' failed: {err}"));
            assert!(
                build.spent_points() < total_ranks,
                "cap build '{label}' must leave unbought choices"
            );
        }
    }

    #[test]
    fn shipped_ring_traverses_all_four_hybrids_from_one_entry_and_activates_both_sides() {
        let catalog = test_skills();
        let ring = [
            "footwork",
            "close_quarters",
            "skirmisher",
            "split_shot",
            "take_aim",
            "on_the_move",
            "hunter",
            "batch_work",
            "gatherer",
            "surveyor",
            "alchemist",
            "composure",
            "concentration",
            "still_focus",
            "battlemage",
            "wide_sweep",
        ];
        let mut ring_ranks = SkillRanks::default();
        for id in ring {
            ring_ranks.set_rank(ContentId::new(id), 1);
        }
        let (base, pts) = background_at_level(BackgroundId::Guard, Level::MAX);
        can_fund_build(catalog, &base, pts, Level::MAX, &ring_ranks)
            .expect("full hybrid ring build is valid within level-cap budget");

        // Removing any one non-entry node on the ring leaves every remaining
        // perk reachable through the other side of the ring.
        for drop in ["wide_sweep", "take_aim", "gatherer", "concentration"] {
            let reduced = ring_ranks.clone().with_rank(ContentId::new(drop), 0);
            can_fund_build(catalog, &base, pts, Level::MAX, &reduced)
                .unwrap_or_else(|err| panic!("removing {drop} must not strand the ring: {err}"));
        }

        // Each hybrid perk produces live effects on both of its neighbouring branches.
        let one_handed = SkillContext {
            weapon_kind: Some(WeaponKind::Shortsword),
            ..SkillContext::default()
        };
        let pistol = SkillContext {
            weapon_kind: Some(WeaponKind::Pistol),
            ..SkillContext::default()
        };
        let stationary = SkillContext {
            stationary: true,
            ..SkillContext::default()
        };
        let staff = SkillContext {
            weapon_kind: Some(WeaponKind::Staff),
            ..SkillContext::default()
        };
        let mods_for = |id: &str| {
            SkillModifiers::derive(
                catalog,
                &SkillRanks::default().with_rank(ContentId::new(id), 1),
            )
            .expect("hybrid derives")
        };

        let skirmisher = mods_for("skirmisher");
        assert!(skirmisher.multiplier(SkillModifierTarget::MeleeDamage, &one_handed) > 1.0);
        assert!(skirmisher.multiplier(SkillModifierTarget::RangedDamage, &pistol) > 1.0);

        let hunter = mods_for("hunter");
        assert!(hunter.multiplier(SkillModifierTarget::RangedDamage, &stationary) > 1.0);
        assert!(hunter.unconditional_multiplier(SkillModifierTarget::CraftingCost) < 1.0);

        let alchemist = mods_for("alchemist");
        assert!(
            alchemist.multiplier(SkillModifierTarget::PowerCost, &SkillContext::default()) < 1.0
        );
        assert!(alchemist.unconditional_multiplier(SkillModifierTarget::CraftingCost) < 1.0);

        let battlemage = mods_for("battlemage");
        assert!(battlemage.multiplier(SkillModifierTarget::MeleeDamage, &staff) > 1.0);
        assert!(
            battlemage.multiplier(SkillModifierTarget::PowerCost, &SkillContext::default()) < 1.0
        );
    }
}
