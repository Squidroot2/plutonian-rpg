//! Actor attribute ranks and the gameplay capabilities derived from them.
use crate::{
    GameState,
    combat::{CombatSystems, Dead, Defense, Health, HealthRecovery, Uumma},
    content::{ContentId, Skills},
    food::Meal,
    inventory::{HECTOGRAMS_PER_KILOGRAM, format_weight_kg},
    level::Level,
    player::{MovementTuning, Player, Stamina},
    skills::{
        SkillRanks, SkillViolation, dependent_skills, next_rank_gate, purchase_violations,
        stranded_skills_after_removal, validate_learned_build,
    },
};
use az::CheckedAs;
use bevy::{ecs::query::QueryData, prelude::*};
use std::collections::BTreeMap;
use strum::VariantArray;

pub const MIN_RANK: u8 = 1;
pub const DEFAULT_RANK: u8 = 10;
pub const MAX_RANK: u8 = 100;
const WEAPON_SPEED_PER_AGILITY_RANK: f32 = 0.01;

#[derive(Clone, Copy, Debug, Eq, PartialEq, VariantArray, serde::Deserialize)]
pub enum AttributeId {
    Vitality,
    Endurance,
    Agility,
    Strength,
    Marksmanship,
    Focus,
    Charm,
}

impl From<AttributeId> for usize {
    fn from(id: AttributeId) -> Self {
        match id {
            AttributeId::Vitality => 0,
            AttributeId::Endurance => 1,
            AttributeId::Agility => 2,
            AttributeId::Strength => 3,
            AttributeId::Marksmanship => 4,
            AttributeId::Focus => 5,
            AttributeId::Charm => 6,
        }
    }
}

impl AttributeId {
    /// Return the stable lowercase key used to save and restore this rank.
    pub fn key(self) -> &'static str {
        match self {
            Self::Vitality => "vitality",
            Self::Endurance => "endurance",
            Self::Agility => "agility",
            Self::Strength => "strength",
            Self::Marksmanship => "marksmanship",
            Self::Focus => "focus",
            Self::Charm => "charm",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Vitality => "Vitality",
            Self::Endurance => "Endurance",
            Self::Agility => "Agility",
            Self::Strength => "Strength",
            Self::Marksmanship => "Marksmanship",
            Self::Focus => "Focus",
            Self::Charm => "Charm",
        }
    }

    /// Plain-language summary of what this attribute governs, shown on the
    /// sleep allocation screen and future character inspection panels.
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Vitality => "Maximum health and passive healing",
            Self::Endurance => "Maximum stamina, stamina recovery, and carry capacity",
            Self::Agility => "Action speed and lower jump and dodge stamina costs",
            Self::Strength => "Melee damage, cheaper shield blocks, and heavy gear",
            Self::Marksmanship => "Ranged weapon damage",
            Self::Focus => "Maximum Uumma, Uumma recovery, and Power strength",
            Self::Charm => "Merchant prices and dialogue options",
        }
    }
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AttributeRanks([u8; AttributeId::VARIANTS.len()]);

impl Default for AttributeRanks {
    fn default() -> Self {
        Self([DEFAULT_RANK; AttributeId::VARIANTS.len()])
    }
}

impl AttributeRanks {
    /// Agility-derived playback rate; action durations are divided by this
    /// value. It scales melee strikes, ranged reloads and post-fire recovery,
    /// shield raise and lowering, guard actions, and power casts.
    pub fn weapon_speed(&self) -> f32 {
        1.0 + (f32::from(self.rank(AttributeId::Agility)) - f32::from(DEFAULT_RANK))
            * WEAPON_SPEED_PER_AGILITY_RANK
    }
    pub fn from_array(ranks: [u8; AttributeId::VARIANTS.len()]) -> Self {
        Self(ranks)
    }

    pub fn rank(&self, id: AttributeId) -> u8 {
        self.0[usize::from(id)]
    }

    pub fn with_rank(mut self, id: AttributeId, rank: u8) -> Self {
        assert!(
            (MIN_RANK..=MAX_RANK).contains(&rank),
            "starting rank must be valid"
        );
        self.0[usize::from(id)] = rank;
        self
    }

    /// Shared actor components without the Focus pool; NPCs and guards use
    /// these, while casters also take `focus_components`.
    pub(crate) fn actor_components(self) -> impl Bundle {
        let effects = self.effects();
        self.actor_components_with_effects(&effects)
    }

    pub(crate) fn actor_components_with_effects(
        self,
        effects: &AttributeEffects,
    ) -> impl Bundle + use<> {
        (
            self,
            Health::new(effects.health),
            Defense::default(),
            HealthRecovery::character(effects.health_per_second),
            Stamina::new(effects.stamina, effects.stamina_per_second),
            effects.costs,
            effects.carry,
            effects.melee,
            effects.ranged,
            effects.block_cost,
            effects.price,
        )
    }

    pub fn effects(&self) -> AttributeEffects {
        AttributeEffects::from(self)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct MovementCosts {
    pub jump: f32,
    pub dodge: f32,
}

const BASE_JUMP_MOVEMENT_COST: f32 = 20.0;
const BASE_DODGE_MOVEMENT_COST: f32 = 25.0;
const AGILITY_CURVE_RANK_OFFSET: u8 = 5;

impl Default for MovementCosts {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl MovementCosts {
    fn for_rank(rank: u8) -> Self {
        // Shift all ranks together to make the curve less steep at low ranks.
        let rank_offset = f64::from(AGILITY_CURVE_RANK_OFFSET);
        let maximum_rank_with_offset = f64::from(MAX_RANK) + rank_offset;
        let baseline_rank_with_offset = f64::from(DEFAULT_RANK) + rank_offset;
        let rank_with_offset = f64::from(rank) + rank_offset;

        // The logarithm makes each additional rank save less stamina than the last.
        // At maximum rank the ratio is 1, so its logarithm is zero.
        let rank_weight = (maximum_rank_with_offset / rank_with_offset).ln();
        let baseline_weight = (maximum_rank_with_offset / baseline_rank_with_offset).ln();

        // Normalize the curve so the default rank pays exactly the base costs.
        let scale = (rank_weight / baseline_weight)
            .checked_as::<f32>()
            .expect("Scale will always fit within bounds of f32");
        Self {
            jump: BASE_JUMP_MOVEMENT_COST * scale,
            dodge: BASE_DODGE_MOVEMENT_COST * scale,
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct CarryLimits {
    pub capacity_hg: u64,
    movement_limit_hg: u64,
}

impl Default for CarryLimits {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

const BASE_CARRY_CAPACITY_HG: u64 = 500;

impl CarryLimits {
    pub fn within_capacity(self, weight_hg: u64) -> bool {
        weight_hg <= self.capacity_hg
    }

    pub fn allows_movement(self, weight_hg: u64) -> bool {
        weight_hg <= self.movement_limit_hg
    }

    pub(crate) fn ground_speed(self, weight_hg: u64, desired: f32) -> f32 {
        if !self.allows_movement(weight_hg) {
            0.0
        } else if !self.within_capacity(weight_hg) {
            desired.min(crate::player::Pace::Walk.speed())
        } else {
            desired
        }
    }

    fn for_rank(rank: u8) -> Self {
        let capacity_hg = BASE_CARRY_CAPACITY_HG + u64::from(rank) * HECTOGRAMS_PER_KILOGRAM;
        let movement_limit_hg = capacity_hg * 6 / 5;
        Self {
            capacity_hg,
            // The walk-only limit rounds down to a whole kilogram.
            movement_limit_hg: movement_limit_hg - movement_limit_hg % HECTOGRAMS_PER_KILOGRAM,
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct MeleeDamageMultiplier(DamageSkillMultiplier);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct DamageSkillMultiplier(u16);

impl DamageSkillMultiplier {
    const BASE_PERCENTS: u16 = 90;

    fn for_rank(rank: u8) -> Self {
        Self(Self::BASE_PERCENTS + u16::from(rank))
    }

    fn percent(self) -> u16 {
        self.0
    }

    fn scale(self, damage: u16) -> u16 {
        let scaled = (u32::from(damage) * u32::from(self.0) + 50) / 100;
        u16::try_from(scaled.min(u32::from(u16::MAX)))
            .expect("scaled damage is clamped to u16::MAX")
    }
}

impl Default for MeleeDamageMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl MeleeDamageMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn percent(self) -> u16 {
        self.0.percent()
    }

    pub fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct PowerStrengthMultiplier(DamageSkillMultiplier);

impl Default for PowerStrengthMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl PowerStrengthMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    fn percent(self) -> u16 {
        self.0.percent()
    }

    pub fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }

    /// Scale a status strength, which keeps its fraction.
    pub fn scale_amount(self, amount: f32) -> f32 {
        amount * f32::from(self.percent()) / 100.0
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct RangedDamageMultiplier(DamageSkillMultiplier);

impl Default for RangedDamageMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl RangedDamageMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn percent(self) -> u16 {
        self.0.percent()
    }

    pub fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

const BLOCK_STAMINA_PER_DAMAGE: f64 = 0.5;

/// Strength-derived stamina cost multiplier for blocked hits:
/// `cost = incoming_damage * 0.5 * 100 / (90 + rank)`.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct BlockCostMultiplier(DamageSkillMultiplier);

impl Default for BlockCostMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl BlockCostMultiplier {
    pub(crate) fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn cost(self, incoming_damage: u16) -> f64 {
        f64::from(incoming_damage)
            * BLOCK_STAMINA_PER_DAMAGE
            * (100.0 / f64::from(self.0.percent()))
    }
}

/// Charm-derived price multiplier for trading: `(90 + rank)%`.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct PriceMultiplier(DamageSkillMultiplier);

impl Default for PriceMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl PriceMultiplier {
    pub fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn percent(self) -> u16 {
        self.0.percent()
    }
}

pub(crate) const RESOURCE_MAXIMUM_BASE: u16 = 60;
pub(crate) const RESOURCE_MAXIMUM_PER_RANK: u16 = 4;
const HEALTH_RECOVERY_RATE: f64 = 0.10;
pub(crate) const STAMINA_RECOVERY_RATE: f64 = 0.25;
const UUMMA_RECOVERY_RATE: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeEffects {
    pub health: f64,
    pub(crate) health_per_second: f64,
    pub stamina: f64,
    pub stamina_per_second: f64,
    pub uumma: f64,
    pub(crate) uumma_per_second: f64,
    costs: MovementCosts,
    carry: CarryLimits,
    melee: MeleeDamageMultiplier,
    ranged: RangedDamageMultiplier,
    power: PowerStrengthMultiplier,
    block_cost: BlockCostMultiplier,
    price: PriceMultiplier,
    weapon_speed: f32,
}

impl From<&AttributeRanks> for AttributeEffects {
    fn from(ranks: &AttributeRanks) -> Self {
        let maximum = |id| {
            f64::from(RESOURCE_MAXIMUM_BASE + RESOURCE_MAXIMUM_PER_RANK * u16::from(ranks.rank(id)))
        };
        let health = maximum(AttributeId::Vitality);
        let stamina = maximum(AttributeId::Endurance);
        let uumma = maximum(AttributeId::Focus);
        Self {
            health,
            health_per_second: health * HEALTH_RECOVERY_RATE,
            stamina,
            stamina_per_second: stamina * STAMINA_RECOVERY_RATE,
            uumma,
            uumma_per_second: uumma * UUMMA_RECOVERY_RATE,
            costs: MovementCosts::for_rank(ranks.rank(AttributeId::Agility)),
            carry: CarryLimits::for_rank(ranks.rank(AttributeId::Endurance)),
            melee: MeleeDamageMultiplier::for_rank(ranks.rank(AttributeId::Strength)),
            ranged: RangedDamageMultiplier::for_rank(ranks.rank(AttributeId::Marksmanship)),
            power: PowerStrengthMultiplier::for_rank(ranks.rank(AttributeId::Focus)),
            block_cost: BlockCostMultiplier::for_rank(ranks.rank(AttributeId::Strength)),
            price: PriceMultiplier::for_rank(ranks.rank(AttributeId::Charm)),
            weapon_speed: ranks.weapon_speed(),
        }
    }
}

impl AttributeEffects {
    pub fn with_meal(mut self, meal: Meal) -> Self {
        let effects = meal.effects();
        if let Some(bonus) = effects.health {
            bonus.apply(&mut self.health, &mut self.health_per_second);
        }
        if let Some(bonus) = effects.stamina {
            bonus.apply(&mut self.stamina, &mut self.stamina_per_second);
        }
        if let Some(bonus) = effects.uumma {
            bonus.apply(&mut self.uumma, &mut self.uumma_per_second);
        }
        self
    }

    /// A caster's Focus pool components: Uumma and power-strength scaling.
    pub(crate) fn focus_components(&self) -> (Uumma, PowerStrengthMultiplier) {
        (Uumma::new(self.uumma, self.uumma_per_second), self.power)
    }

    pub fn melee_multiplier(&self) -> MeleeDamageMultiplier {
        self.melee
    }

    pub fn power_strength(&self) -> PowerStrengthMultiplier {
        self.power
    }

    pub fn ranged_multiplier(&self) -> RangedDamageMultiplier {
        self.ranged
    }

    pub fn movement_costs(&self) -> MovementCosts {
        self.costs
    }

    pub fn describe(&self, id: AttributeId) -> String {
        match id {
            AttributeId::Vitality => {
                format!("{} HP, {:.1} HP/s", self.health, self.health_per_second)
            }
            AttributeId::Endurance => format!(
                "{:.0} stamina, {:.0} stamina/s, {} kg capacity",
                self.stamina,
                self.stamina_per_second,
                format_weight_kg(self.carry.capacity_hg)
            ),
            AttributeId::Agility => format!(
                "{:.2} jump, {:.2} dodge stamina, {:.0}% weapon speed",
                self.costs.jump,
                self.costs.dodge,
                self.weapon_speed * 100.0
            ),
            AttributeId::Strength => format!("{}% melee damage", self.melee.0.percent()),
            AttributeId::Marksmanship => format!("{}% ranged damage", self.ranged.0.percent()),
            AttributeId::Focus => format!(
                "{} Uumma, {:.1} Uumma/s, {}% power strength",
                self.uumma,
                self.uumma_per_second,
                self.power.percent()
            ),
            AttributeId::Charm => format!("{}% price multiplier", self.price.percent()),
        }
    }
}

/// Reasons a draft allocation request cannot be applied or validated.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "allocation draft errors serve the sleep allocation screen (#739), bed commit path (#740), and shared Orbit draft (#787/#798)"
)]
pub enum AllocationError {
    InvalidStartingRank {
        id: AttributeId,
        rank: u8,
    },
    AttributeAtMaxRank(AttributeId),
    NoPointsRemaining,
    NoDraftIncrease(AttributeId),
    AttributeRequiredBySkills {
        attribute: AttributeId,
        dependent: Vec<ContentId>,
    },
    ExceedsMaxRank {
        id: AttributeId,
        rank: u8,
        added: u8,
    },
    ExceedsBudget {
        requested: u32,
        available: u32,
    },
    BelowStartingRank(AttributeId),
    BudgetMismatch {
        expected: u32,
        actual: u32,
    },
    SkillPurchaseBlocked {
        skill: ContentId,
        blockers: Vec<SkillViolation>,
    },
    NoDraftSkillIncrease(ContentId),
    SkillRemovalStrandsPerks {
        skill: ContentId,
        stranded: Vec<ContentId>,
    },
    InvalidSkillBuild(Vec<SkillViolation>),
    SkillBelowStartingRank {
        skill: ContentId,
        starting: u8,
        proposed: u8,
    },
    SkillBudgetMismatch {
        expected_remaining: u32,
        expected_spent: u32,
        actual_remaining: u32,
        actual_spent: u32,
    },
    LevelMismatch {
        expected: Level,
        actual: Level,
    },
}

fn format_skill_ids(ids: &[ContentId]) -> String {
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_skill_violations(violations: &[SkillViolation]) -> String {
    violations
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

impl std::fmt::Display for AllocationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidStartingRank { id, rank } => {
                write!(
                    f,
                    "{} rank {rank} is outside {MIN_RANK}..={MAX_RANK}",
                    id.name()
                )
            }
            Self::AttributeAtMaxRank(_) => f.write_str("Maximum rank"),
            Self::NoPointsRemaining => f.write_str("No unspent attribute points"),
            Self::NoDraftIncrease(_) => f.write_str("No increases to undo in this draft"),
            Self::AttributeRequiredBySkills {
                attribute,
                dependent,
            } => {
                write!(
                    f,
                    "{} is required by {}",
                    attribute.name(),
                    format_skill_ids(dependent)
                )
            }
            Self::ExceedsMaxRank { id, rank, added } => {
                write!(
                    f,
                    "{} rank {rank} plus {added} exceeds {MAX_RANK}",
                    id.name()
                )
            }
            Self::ExceedsBudget {
                requested,
                available,
            } => {
                write!(
                    f,
                    "Requested {requested} points with only {available} available"
                )
            }
            Self::BelowStartingRank(id) => {
                write!(f, "{} cannot be lowered below its starting rank", id.name())
            }
            Self::BudgetMismatch { expected, actual } => {
                write!(
                    f,
                    "Allocation accounts for {actual} points instead of {expected}"
                )
            }
            Self::SkillPurchaseBlocked { skill, blockers } => {
                write!(
                    f,
                    "Cannot learn {skill}: {}",
                    format_skill_violations(blockers)
                )
            }
            Self::NoDraftSkillIncrease(_) => f.write_str("No skill ranks to undo in this draft"),
            Self::SkillRemovalStrandsPerks { skill, stranded } => {
                write!(
                    f,
                    "Removing {skill} would disconnect {}",
                    format_skill_ids(stranded)
                )
            }
            Self::InvalidSkillBuild(violations) => {
                write!(
                    f,
                    "Invalid skill build: {}",
                    format_skill_violations(violations)
                )
            }
            Self::SkillBelowStartingRank {
                skill,
                starting,
                proposed,
            } => {
                write!(
                    f,
                    "Skill {skill} rank {proposed} is below starting rank {starting}"
                )
            }
            Self::SkillBudgetMismatch {
                expected_remaining,
                expected_spent,
                actual_remaining,
                actual_spent,
            } => {
                write!(
                    f,
                    "Skill allocation reports {actual_spent} spent / {actual_remaining} remaining instead of {expected_spent} spent / {expected_remaining} remaining"
                )
            }
            Self::LevelMismatch { expected, actual } => {
                write!(
                    f,
                    "Allocation targets level {} instead of projected level {}",
                    actual.get(),
                    expected.get()
                )
            }
        }
    }
}

/// Player choice that ends a pending rest's allocation draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocationOutcome {
    Confirm,
    SpendLater,
    Cancel,
}

/// Permanent before-and-after effects for one attribute in a pending draft.
///
/// Both sides omit temporary meal bonuses because meals expire overnight
/// whether or not the player allocates points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributePreview {
    pub(crate) id: AttributeId,
    pub starting_rank: u8,
    pub proposed_rank: u8,
    pub added: u8,
    pub(crate) before: AttributeEffects,
    pub(crate) after: AttributeEffects,
}

impl AttributePreview {
    pub fn before_description(&self) -> String {
        self.before.describe(self.id)
    }

    pub fn after_description(&self) -> String {
        self.after.describe(self.id)
    }
}

/// Validated morning ranks and remaining banked balances produced by a draft.
///
/// Private fields ensure sleep systems only commit allocations that passed
/// rank-cap, attribute-requirement, graph-reachability, and budget checks.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "validated allocations are returned to the bed commit path in #740 and #798"
)]
pub struct ValidatedAllocation {
    ranks: AttributeRanks,
    remaining_points: u32,
    spent_points: u32,
    skills: SkillRanks,
    projected_level: Level,
    remaining_skill_points: u32,
    spent_skill_points: u32,
}

#[allow(
    dead_code,
    reason = "validated allocation accessors and revalidation are consumed by #740 and #798"
)]
impl ValidatedAllocation {
    pub fn ranks(&self) -> &AttributeRanks {
        &self.ranks
    }

    pub fn remaining_points(&self) -> u32 {
        self.remaining_points
    }

    pub fn spent_points(&self) -> u32 {
        self.spent_points
    }

    pub fn skills(&self) -> &SkillRanks {
        &self.skills
    }

    pub fn projected_level(&self) -> Level {
        self.projected_level
    }

    pub fn remaining_skill_points(&self) -> u32 {
        self.remaining_skill_points
    }

    pub fn spent_skill_points(&self) -> u32 {
        self.spent_skill_points
    }

    /// Revalidate attribute ranks and budget against the live confirmed ranks
    /// and projected attribute budget at the sleep commit point.
    pub(crate) fn validate_against(
        &self,
        starting: &AttributeRanks,
        available_points: u32,
    ) -> Result<(), AllocationError> {
        validate_rank_bounds(starting)?;
        validate_rank_bounds(&self.ranks)?;
        let mut spent: u32 = 0;
        for &id in AttributeId::VARIANTS {
            let start = starting.rank(id);
            let proposed = self.ranks.rank(id);
            let added = proposed
                .checked_sub(start)
                .ok_or(AllocationError::BelowStartingRank(id))?;
            spent = spent
                .checked_add(u32::from(added))
                .ok_or(AllocationError::BudgetMismatch {
                    expected: available_points,
                    actual: u32::MAX,
                })?;
        }
        let actual =
            spent
                .checked_add(self.remaining_points)
                .ok_or(AllocationError::BudgetMismatch {
                    expected: available_points,
                    actual: u32::MAX,
                })?;
        if actual != available_points || spent != self.spent_points {
            return Err(AllocationError::BudgetMismatch {
                expected: available_points,
                actual,
            });
        }
        Ok(())
    }

    /// Revalidate both attribute and skill ranks, both balances, and the
    /// projected level against the live confirmed state at commit.
    /// `skill_pool` is the stored pool at the projected level, including
    /// any points the projected rest itself earned, and
    /// `granted_skill_points` is the recorded granted total.
    pub(crate) fn validate_against_with_skills(
        &self,
        catalog: &Skills,
        starting: &AttributeRanks,
        available_points: u32,
        starting_skills: &SkillRanks,
        projected_level: Level,
        skill_pool: u32,
        granted_skill_points: u32,
    ) -> Result<(), AllocationError> {
        if self.projected_level != projected_level {
            return Err(AllocationError::LevelMismatch {
                expected: projected_level,
                actual: self.projected_level,
            });
        }
        self.validate_against(starting, available_points)?;
        validate_learned_build(
            catalog,
            starting_skills,
            projected_level,
            skill_pool,
            granted_skill_points,
        )
        .map_err(AllocationError::InvalidSkillBuild)?;
        let expected_spent = validate_skill_progression(starting_skills, &self.skills)?;
        let expected_remaining =
            skill_pool
                .checked_sub(expected_spent)
                .ok_or(AllocationError::SkillBudgetMismatch {
                    expected_remaining: 0,
                    expected_spent: skill_pool,
                    actual_remaining: self.remaining_skill_points,
                    actual_spent: self.spent_skill_points,
                })?;
        if expected_spent != self.spent_skill_points
            || expected_remaining != self.remaining_skill_points
        {
            return Err(AllocationError::SkillBudgetMismatch {
                expected_remaining,
                expected_spent,
                actual_remaining: self.remaining_skill_points,
                actual_spent: self.spent_skill_points,
            });
        }
        validate_learned_build(
            catalog,
            &self.skills,
            projected_level,
            self.remaining_skill_points,
            granted_skill_points,
        )
        .map_err(AllocationError::InvalidSkillBuild)?;
        let illegal = purchase_violations(catalog, starting_skills, &self.skills, &self.ranks);
        if !illegal.is_empty() {
            return Err(AllocationError::InvalidSkillBuild(illegal));
        }
        Ok(())
    }
}

fn validate_skill_progression(
    starting: &SkillRanks,
    proposed: &SkillRanks,
) -> Result<u32, AllocationError> {
    for (skill, start_rank) in starting.iter() {
        let proposed_rank = proposed.rank(skill);
        if proposed_rank < start_rank {
            return Err(AllocationError::SkillBelowStartingRank {
                skill,
                starting: start_rank,
                proposed: proposed_rank,
            });
        }
    }
    let mut spent: u32 = 0;
    for (skill, proposed_rank) in proposed.iter() {
        let start_rank = starting.rank(skill);
        let added = proposed_rank.saturating_sub(start_rank);
        spent = spent.saturating_add(u32::from(added));
    }
    Ok(spent)
}

fn validate_rank_bounds(ranks: &AttributeRanks) -> Result<(), AllocationError> {
    for &id in AttributeId::VARIANTS {
        let rank = ranks.rank(id);
        if !(MIN_RANK..=MAX_RANK).contains(&rank) {
            return Err(AllocationError::InvalidStartingRank { id, rank });
        }
    }
    Ok(())
}

/// Validate a proposed set of per-attribute increases against starting ranks
/// and the full projected point balance for one rest.
#[allow(
    dead_code,
    reason = "used by draft confirmation and batch validation for #739/#740"
)]
pub(crate) fn validate_increases(
    starting: &AttributeRanks,
    available_points: u32,
    increases: [u8; AttributeId::VARIANTS.len()],
) -> Result<ValidatedAllocation, AllocationError> {
    validate_rank_bounds(starting)?;
    let mut proposed = starting.0;
    let mut spent: u32 = 0;
    for &id in AttributeId::VARIANTS {
        let index = usize::from(id);
        let start = starting.rank(id);
        let added = increases[index];
        let next = start
            .checked_add(added)
            .filter(|&rank| rank <= MAX_RANK)
            .ok_or(AllocationError::ExceedsMaxRank {
                id,
                rank: start,
                added,
            })?;
        proposed[index] = next;
        spent = spent
            .checked_add(u32::from(added))
            .ok_or(AllocationError::ExceedsBudget {
                requested: u32::MAX,
                available: available_points,
            })?;
    }
    if spent > available_points {
        return Err(AllocationError::ExceedsBudget {
            requested: spent,
            available: available_points,
        });
    }
    Ok(ValidatedAllocation {
        ranks: AttributeRanks::from_array(proposed),
        remaining_points: available_points - spent,
        spent_points: spent,
        skills: SkillRanks::default(),
        projected_level: Level::FIRST,
        remaining_skill_points: 0,
        spent_skill_points: 0,
    })
}

/// Transient attribute and skill allocation draft for a single pending rest.
///
/// This type intentionally carries no serialization, save, UI, or catalog
/// references so draft choices stay separate from live `AttributeRanks`,
/// `SkillRanks`, `CharacterProgress`, pools, content access, and checkpoints
/// until a sleep commits a [`ValidatedAllocation`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "draft model powers the sleep allocation screen (#739), bed commit path (#740), and shared Orbit draft (#787/#798)"
)]
pub struct AttributeAllocationDraft {
    starting: AttributeRanks,
    increases: [u8; AttributeId::VARIANTS.len()],
    available_points: u32,
    spent_points: u32,
    starting_skills: SkillRanks,
    skill_increases: BTreeMap<ContentId, u8>,
    projected_level: Level,
    /// Stored pool at the projected level, including any points the
    /// projected rest itself earned: the budget this draft spends from.
    available_skill_points: u32,
    /// Recorded granted total at the projected level, carried through so
    /// build validation accounts for granted points.
    granted_skill_points: u32,
    spent_skill_points: u32,
}

#[allow(
    dead_code,
    reason = "draft methods power the sleep allocation screen (#739), bed commit path (#740), and shared Orbit draft (#787/#798)"
)]
impl AttributeAllocationDraft {
    /// Start an attribute-only draft from confirmed ranks and the full
    /// projected attribute budget for this rest.
    pub fn new(starting: AttributeRanks, available_points: u32) -> Result<Self, AllocationError> {
        validate_rank_bounds(&starting)?;
        Ok(Self {
            starting,
            increases: [0; AttributeId::VARIANTS.len()],
            available_points,
            spent_points: 0,
            starting_skills: SkillRanks::default(),
            skill_increases: BTreeMap::new(),
            projected_level: Level::FIRST,
            available_skill_points: 0,
            granted_skill_points: 0,
            spent_skill_points: 0,
        })
    }

    /// Start a shared draft covering both attributes and Orbit skills using
    /// the projected level including rest XP. `skill_pool` is the stored
    /// pool at that projected level — the live pool plus any skill points
    /// the projected rest itself earns — and `granted_skill_points` is the
    /// recorded granted total carried beside it.
    pub fn new_with_skills(
        starting: AttributeRanks,
        available_points: u32,
        starting_skills: SkillRanks,
        projected_level: Level,
        skill_pool: u32,
        granted_skill_points: u32,
        catalog: &Skills,
    ) -> Result<Self, AllocationError> {
        validate_rank_bounds(&starting)?;
        validate_learned_build(
            catalog,
            &starting_skills,
            projected_level,
            skill_pool,
            granted_skill_points,
        )
        .map_err(AllocationError::InvalidSkillBuild)?;
        Ok(Self {
            starting,
            increases: [0; AttributeId::VARIANTS.len()],
            available_points,
            spent_points: 0,
            starting_skills,
            skill_increases: BTreeMap::new(),
            projected_level,
            available_skill_points: skill_pool,
            granted_skill_points,
            spent_skill_points: 0,
        })
    }

    pub(crate) fn starting_ranks(&self) -> &AttributeRanks {
        &self.starting
    }

    pub fn proposed_ranks(&self) -> AttributeRanks {
        let mut ranks = self.starting.0;
        for (rank, added) in ranks.iter_mut().zip(self.increases) {
            *rank = rank.saturating_add(added);
        }
        AttributeRanks::from_array(ranks)
    }

    pub fn available_points(&self) -> u32 {
        self.available_points
    }

    pub fn spent_points(&self) -> u32 {
        self.spent_points
    }

    pub fn remaining_points(&self) -> u32 {
        self.available_points - self.spent_points
    }

    pub fn projected_level(&self) -> Level {
        self.projected_level
    }

    pub fn starting_skills(&self) -> &SkillRanks {
        &self.starting_skills
    }

    pub fn proposed_skills(&self) -> SkillRanks {
        let mut skills = self.starting_skills.clone();
        for (&skill, &added) in &self.skill_increases {
            let next = skills.rank(skill).saturating_add(added);
            skills.set_rank(skill, next);
        }
        skills
    }

    pub fn available_skill_points(&self) -> u32 {
        self.available_skill_points
    }

    pub fn granted_skill_points(&self) -> u32 {
        self.granted_skill_points
    }

    pub fn spent_skill_points(&self) -> u32 {
        self.spent_skill_points
    }

    pub fn remaining_skill_points(&self) -> u32 {
        self.available_skill_points - self.spent_skill_points
    }

    pub fn starting_skill_rank(&self, skill: ContentId) -> u8 {
        self.starting_skills.rank(skill)
    }

    pub fn added_skill_ranks(&self, skill: ContentId) -> u8 {
        self.skill_increases.get(&skill).copied().unwrap_or(0)
    }

    pub fn proposed_skill_rank(&self, skill: ContentId) -> u8 {
        self.starting_skill_rank(skill)
            .saturating_add(self.added_skill_ranks(skill))
    }

    pub fn has_changes(&self) -> bool {
        self.spent_points > 0 || self.spent_skill_points > 0
    }

    pub fn starting_rank(&self, id: AttributeId) -> u8 {
        self.starting.rank(id)
    }

    pub fn added(&self, id: AttributeId) -> u8 {
        self.increases[usize::from(id)]
    }

    pub fn proposed_rank(&self, id: AttributeId) -> u8 {
        self.starting_rank(id).saturating_add(self.added(id))
    }

    pub fn can_increase(&self, id: AttributeId) -> Result<(), AllocationError> {
        if self.proposed_rank(id) >= MAX_RANK {
            return Err(AllocationError::AttributeAtMaxRank(id));
        }
        if self.remaining_points() == 0 {
            return Err(AllocationError::NoPointsRemaining);
        }
        Ok(())
    }

    pub fn can_decrease(&self, id: AttributeId) -> Result<(), AllocationError> {
        if self.added(id) == 0 {
            return Err(AllocationError::NoDraftIncrease(id));
        }
        Ok(())
    }

    /// Check whether undoing one draft point of `id` keeps every confirmed
    /// and proposed perk's attribute minimums satisfied.
    pub fn can_decrease_with_skills(
        &self,
        catalog: &Skills,
        id: AttributeId,
    ) -> Result<(), AllocationError> {
        self.can_decrease(id)?;
        let lowered_rank = self.proposed_rank(id) - 1;
        let dependent = dependent_skills(
            catalog,
            &self.proposed_skills(),
            id,
            self.proposed_rank(id),
            lowered_rank,
        );
        if !dependent.is_empty() {
            return Err(AllocationError::AttributeRequiredBySkills {
                attribute: id,
                dependent,
            });
        }
        Ok(())
    }

    pub fn can_buy_skill(&self, catalog: &Skills, skill: ContentId) -> Result<(), AllocationError> {
        let gate = next_rank_gate(
            catalog,
            &self.proposed_skills(),
            &self.proposed_ranks(),
            self.remaining_skill_points(),
            skill,
        );
        if gate.is_eligible() {
            Ok(())
        } else {
            Err(AllocationError::SkillPurchaseBlocked {
                skill,
                blockers: gate.blockers,
            })
        }
    }

    pub fn can_undo_skill(
        &self,
        catalog: &Skills,
        skill: ContentId,
    ) -> Result<(), AllocationError> {
        if self.added_skill_ranks(skill) == 0 {
            return Err(AllocationError::NoDraftSkillIncrease(skill));
        }
        let proposed = self.proposed_skills();
        let stranded = stranded_skills_after_removal(catalog, &proposed, skill);
        if !stranded.is_empty() {
            return Err(AllocationError::SkillRemovalStrandsPerks { skill, stranded });
        }
        let next_rank = proposed.rank(skill).saturating_sub(1);
        let prospective = proposed.with_rank(skill, next_rank);
        validate_learned_build(
            catalog,
            &prospective,
            self.projected_level,
            // Undoing the draft rank refunds its point to the pool.
            self.remaining_skill_points().saturating_add(1),
            self.granted_skill_points,
        )
        .map_err(AllocationError::InvalidSkillBuild)?;
        Ok(())
    }

    pub fn can_spend_any(&self) -> bool {
        self.remaining_points() > 0
            && AttributeId::VARIANTS
                .iter()
                .any(|&id| self.proposed_rank(id) < MAX_RANK)
    }

    pub fn can_spend_any_skill(&self, catalog: &Skills) -> bool {
        self.remaining_skill_points() > 0
            && catalog
                .ids()
                .any(|id| self.can_buy_skill(catalog, id).is_ok())
    }

    pub fn increase(&mut self, id: AttributeId) -> Result<(), AllocationError> {
        self.can_increase(id)?;
        self.increases[usize::from(id)] += 1;
        self.spent_points += 1;
        Ok(())
    }

    pub fn decrease(&mut self, id: AttributeId) -> Result<(), AllocationError> {
        self.can_decrease(id)?;
        self.increases[usize::from(id)] -= 1;
        self.spent_points -= 1;
        Ok(())
    }

    /// Undo one draft point of `id`, refusing if any confirmed or proposed
    /// perk depends on that rank. On error, both tabs stay unchanged.
    pub fn decrease_with_skills(
        &mut self,
        catalog: &Skills,
        id: AttributeId,
    ) -> Result<(), AllocationError> {
        self.can_decrease_with_skills(catalog, id)?;
        self.increases[usize::from(id)] -= 1;
        self.spent_points -= 1;
        Ok(())
    }

    /// Spend one skill point on the next rank of `skill`. Consumes no
    /// attribute points and leaves both tabs unchanged if blocked.
    pub fn buy_skill(&mut self, catalog: &Skills, skill: ContentId) -> Result<(), AllocationError> {
        self.can_buy_skill(catalog, skill)?;
        let entry = self.skill_increases.entry(skill).or_insert(0);
        *entry += 1;
        self.spent_skill_points += 1;
        Ok(())
    }

    /// Undo one draft rank of `skill` and refund one skill point. Refuses
    /// previously confirmed ranks and removals that would strand perks.
    pub fn undo_skill(
        &mut self,
        catalog: &Skills,
        skill: ContentId,
    ) -> Result<(), AllocationError> {
        self.can_undo_skill(catalog, skill)?;
        let entry = self
            .skill_increases
            .get_mut(&skill)
            .expect("can_undo_skill confirmed a draft increase exists");
        *entry -= 1;
        if *entry == 0 {
            self.skill_increases.remove(&skill);
        }
        self.spent_skill_points -= 1;
        Ok(())
    }

    /// Discard all increases made on both tabs and restore both full projected
    /// balances without refunding previously confirmed ranks.
    pub fn reset(&mut self) {
        self.increases = [0; AttributeId::VARIANTS.len()];
        self.spent_points = 0;
        self.skill_increases.clear();
        self.spent_skill_points = 0;
    }

    /// Permanent derived effects at the starting ranks (meal-free).
    pub(crate) fn before_effects(&self) -> AttributeEffects {
        self.starting.effects()
    }

    /// Permanent derived effects at the proposed ranks (meal-free).
    pub(crate) fn after_effects(&self) -> AttributeEffects {
        self.proposed_ranks().effects()
    }

    pub fn preview(&self, id: AttributeId) -> AttributePreview {
        AttributePreview {
            id,
            starting_rank: self.starting_rank(id),
            proposed_rank: self.proposed_rank(id),
            added: self.added(id),
            before: self.before_effects(),
            after: self.after_effects(),
        }
    }

    pub(crate) fn previews(&self) -> [AttributePreview; AttributeId::VARIANTS.len()] {
        let before = self.before_effects();
        let after = self.after_effects();
        std::array::from_fn(|index| {
            let id = AttributeId::VARIANTS[index];
            AttributePreview {
                id,
                starting_rank: self.starting_rank(id),
                proposed_rank: self.proposed_rank(id),
                added: self.added(id),
                before,
                after,
            }
        })
    }

    /// Confirm an attribute-only draft as it stands, banking any remaining
    /// balance. Use [`Self::confirm_with_skills`] when skill ranks are proposed.
    pub(crate) fn confirm(self) -> ValidatedAllocation {
        assert_eq!(
            self.spent_skill_points, 0,
            "drafts with skill increases must confirm via confirm_with_skills"
        );
        validate_increases(&self.starting, self.available_points, self.increases)
            .expect("draft invariants enforce rank caps and available budget")
    }

    /// Validate and confirm both tabs together against `catalog`, banking any
    /// remaining attribute and skill balances.
    pub(crate) fn confirm_with_skills(
        self,
        catalog: &Skills,
    ) -> Result<ValidatedAllocation, AllocationError> {
        let mut validated =
            validate_increases(&self.starting, self.available_points, self.increases)?;
        let skills = self.proposed_skills();
        validated.skills = skills;
        validated.projected_level = self.projected_level;
        validated.remaining_skill_points = self.remaining_skill_points();
        validated.spent_skill_points = self.spent_skill_points;
        validated.validate_against_with_skills(
            catalog,
            &self.starting,
            self.available_points,
            &self.starting_skills,
            self.projected_level,
            self.available_skill_points,
            self.granted_skill_points,
        )?;
        Ok(validated)
    }

    /// Discard every proposed increase on both tabs and bank both full
    /// projected balances.
    pub fn spend_later(self) -> ValidatedAllocation {
        ValidatedAllocation {
            ranks: self.starting,
            remaining_points: self.available_points,
            spent_points: 0,
            skills: self.starting_skills,
            projected_level: self.projected_level,
            remaining_skill_points: self.available_skill_points,
            spent_skill_points: 0,
        }
    }

    /// Resolve an attribute-only draft into a sleep-authorizing allocation, or
    /// `None` when the player cancels.
    pub fn resolve(self, outcome: AllocationOutcome) -> Option<ValidatedAllocation> {
        match outcome {
            AllocationOutcome::Confirm => Some(self.confirm()),
            AllocationOutcome::SpendLater => Some(self.spend_later()),
            AllocationOutcome::Cancel => None,
        }
    }

    /// Resolve a shared attribute-and-skill draft into a sleep-authorizing
    /// allocation, or `Ok(None)` when the player cancels.
    pub fn resolve_with_skills(
        self,
        catalog: &Skills,
        outcome: AllocationOutcome,
    ) -> Result<Option<ValidatedAllocation>, AllocationError> {
        match outcome {
            AllocationOutcome::Confirm => self.confirm_with_skills(catalog).map(Some),
            AllocationOutcome::SpendLater => Ok(Some(self.spend_later())),
            AllocationOutcome::Cancel => Ok(None),
        }
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AttributeUpdates;

pub struct AttributesPlugin;

impl Plugin for AttributesPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(Update, AttributeUpdates.before(CombatSystems::Detect))
            .add_systems(
                Update,
                (sync_capabilities, sync_player_tuning, sync_focus)
                    .chain()
                    .in_set(AttributeUpdates)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
pub(crate) struct DerivedPools {
    pub(crate) health: &'static mut Health,
    recovery: &'static mut HealthRecovery,
    stamina: &'static mut Stamina,
    uumma: Option<&'static mut Uumma>,
}

impl DerivedPoolsItem<'_, '_> {
    pub(crate) fn apply(&mut self, effects: &AttributeEffects) {
        self.apply_without_stamina(effects);
        if self.stamina.tuning() != (effects.stamina, effects.stamina_per_second) {
            self.stamina
                .set_tuning(effects.stamina, effects.stamina_per_second);
        }
    }

    /// Everything except stamina, for an actor whose stamina tuning is
    /// owned elsewhere (an active developer movement trial on the player).
    pub(crate) fn apply_without_stamina(&mut self, effects: &AttributeEffects) {
        if self.health.maximum() != effects.health {
            self.health.set_maximum(effects.health);
        }
        if self.recovery.rate() != effects.health_per_second {
            self.recovery.set_rate(effects.health_per_second);
        }
        if let Some(pool) = &mut self.uumma
            && pool.tuning() != (effects.uumma, effects.uumma_per_second)
        {
            pool.set_maximum(effects.uumma);
            pool.set_rate(effects.uumma_per_second);
        }
    }
}

fn sync_capabilities(
    tuning: Option<Res<MovementTuning>>,
    mut actors: Query<
        (
            &AttributeRanks,
            Option<&Player>,
            Option<&Meal>,
            DerivedPools,
            &mut MovementCosts,
            &mut CarryLimits,
            &mut MeleeDamageMultiplier,
            &mut RangedDamageMultiplier,
            &mut BlockCostMultiplier,
            &mut PriceMultiplier,
        ),
        Or<(Changed<AttributeRanks>, Changed<Meal>)>,
    >,
) {
    for (
        ranks,
        player,
        meal,
        mut pools,
        mut costs,
        mut carry,
        mut melee,
        mut ranged,
        mut block_cost,
        mut price,
    ) in &mut actors
    {
        let effect = ranks.effects().with_meal(meal.copied().unwrap_or_default());
        // While a developer trial owns the player's stamina, the shipped
        // write must not touch it: lowering the maximum to a smaller
        // shipped pool would clamp a trial balance that `Pool` cannot
        // restore when the trial maximum is raised again below.
        let trial_active =
            player.is_some() && tuning.as_deref().is_some_and(|tuning| tuning.is_active());
        if trial_active {
            pools.apply_without_stamina(&effect);
        } else {
            pools.apply(&effect);
        }
        costs.set_if_neq(effect.costs);
        carry.set_if_neq(effect.carry);
        melee.set_if_neq(effect.melee);
        ranged.set_if_neq(effect.ranged);
        block_cost.set_if_neq(effect.block_cost);
        price.set_if_neq(effect.price);
    }
}

/// Resize the player's stamina from an active developer movement trial
/// after the shipped derivation above. While a trial is live,
/// `sync_capabilities` leaves the player's stamina untouched, so this
/// system owns that one component; trial edits themselves are applied
/// immediately by the developer observer. The `Changed<AttributeRanks>`
/// gate plus the shared-reference check keep idle frames from taking
/// `&mut Stamina` and bumping its change tick.
fn sync_player_tuning(
    tuning: Option<Res<MovementTuning>>,
    mut players: Query<
        (&AttributeRanks, &mut Stamina),
        (With<Player>, Without<Dead>, Changed<AttributeRanks>),
    >,
) {
    let Some(tuning) = tuning else {
        return;
    };
    if !tuning.is_active() {
        return;
    }
    for (ranks, mut stamina) in &mut players {
        if tuning.needs_stamina_sync(ranks, &stamina) {
            tuning.apply_stamina(ranks, &mut stamina);
        }
    }
}

fn sync_focus(
    mut casters: Query<(&AttributeRanks, &mut PowerStrengthMultiplier), Changed<AttributeRanks>>,
) {
    for (ranks, mut power) in &mut casters {
        power.set_if_neq(PowerStrengthMultiplier::for_rank(
            ranks.rank(AttributeId::Focus),
        ));
    }
}

/// Whether every attribute already sits at the maximum rank, so no banked
/// point can ever be spent.
pub fn all_attributes_capped(ranks: &AttributeRanks) -> bool {
    AttributeId::VARIANTS
        .iter()
        .all(|&id| ranks.rank(id) >= MAX_RANK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::BackgroundId;
    use crate::player::CharacterProgress;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn marksmanship_uses_the_melee_damage_curve() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Marksmanship), DEFAULT_RANK);
        for rank in [1, DEFAULT_RANK, 50, MAX_RANK] {
            let ranged = RangedDamageMultiplier::for_rank(rank);
            let melee = MeleeDamageMultiplier::for_rank(rank);
            assert_eq!(ranged.percent(), melee.percent(), "rank {rank}");
            assert_eq!(ranged.scale(7), melee.scale(7), "rank {rank}");
            assert_eq!(
                AttributeRanks::default()
                    .with_rank(AttributeId::Marksmanship, rank)
                    .effects()
                    .ranged,
                ranged,
                "rank {rank}"
            );
        }
        assert!(
            RangedDamageMultiplier::for_rank(MAX_RANK).scale(100)
                > RangedDamageMultiplier::for_rank(1).scale(100),
            "higher marksmanship must not lower ranged damage"
        );
    }

    #[test]
    fn focus_derives_pool_recovery_and_strength() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Focus), DEFAULT_RANK);
        for rank in [1, DEFAULT_RANK, MAX_RANK] {
            let effects = AttributeRanks::default()
                .with_rank(AttributeId::Focus, rank)
                .effects();
            let vitality = AttributeRanks::default()
                .with_rank(AttributeId::Vitality, rank)
                .effects();
            assert_eq!(effects.uumma, vitality.health, "rank {rank}");
            assert!(
                (effects.uumma_per_second - effects.uumma * UUMMA_RECOVERY_RATE).abs()
                    < f64::EPSILON,
                "rank {rank}"
            );
            assert_eq!(effects.power, PowerStrengthMultiplier::for_rank(rank));
            assert_eq!(
                effects.power.percent(),
                MeleeDamageMultiplier::for_rank(rank).percent(),
                "rank {rank}"
            );
        }
        let pool = |rank| {
            AttributeRanks::default()
                .with_rank(AttributeId::Focus, rank)
                .effects()
                .uumma
        };
        assert!(pool(1) < pool(DEFAULT_RANK) && pool(DEFAULT_RANK) < pool(MAX_RANK));
    }

    #[test]
    fn committed_ranks_raise_the_uumma_maximum_without_refilling_the_pool() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing);
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        world
            .get_mut::<Uumma>(player)
            .expect("player pool")
            .set_current(40.0);
        world
            .entity_mut(player)
            .insert(AttributeRanks::default().with_rank(AttributeId::Focus, DEFAULT_RANK + 1));
        app.update();
        let world = app.world();
        let pool = world.get::<Uumma>(player).expect("player pool");
        assert_eq!((pool.current(), pool.maximum()), (40.0, 104.0));
        assert_eq!(format!("{:.1}", pool.rate()), "5.2");
        assert_eq!(
            world
                .get::<PowerStrengthMultiplier>(player)
                .expect("player strength")
                .percent(),
            101
        );
    }

    #[test]
    fn charm_derives_the_price_multiplier() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Charm), DEFAULT_RANK);
        for rank in [1, DEFAULT_RANK, MAX_RANK] {
            let multiplier = PriceMultiplier::for_rank(rank);
            assert_eq!(
                multiplier.percent(),
                MeleeDamageMultiplier::for_rank(rank).percent(),
                "rank {rank}"
            );
            assert_eq!(
                AttributeRanks::default()
                    .with_rank(AttributeId::Charm, rank)
                    .effects()
                    .price,
                multiplier,
                "rank {rank}"
            );
        }
        assert!(
            PriceMultiplier::for_rank(MAX_RANK).percent() > PriceMultiplier::for_rank(1).percent(),
            "higher charm must not lower the price multiplier"
        );
    }

    #[test]
    fn derived_values_match_baselines_and_caps() {
        let baseline = AttributeRanks::default().effects();
        // All three pools share one rank formula at the default rank, and
        // recovery is each pool's named fraction of its maximum.
        assert_eq!(baseline.health, baseline.stamina);
        assert_eq!(baseline.health, baseline.uumma);
        assert!(
            (baseline.health_per_second - baseline.health * HEALTH_RECOVERY_RATE).abs()
                < f64::EPSILON
        );
        assert!(
            (baseline.stamina_per_second - baseline.stamina * STAMINA_RECOVERY_RATE).abs()
                < f64::EPSILON
        );
        assert!(
            (baseline.uumma_per_second - baseline.uumma * UUMMA_RECOVERY_RATE).abs() < f64::EPSILON
        );
        // The default rank pays exactly the base movement costs.
        assert!((baseline.costs.jump - BASE_JUMP_MOVEMENT_COST).abs() < f32::EPSILON);
        assert!((baseline.costs.dodge - BASE_DODGE_MOVEMENT_COST).abs() < f32::EPSILON);
        assert_eq!(
            baseline.melee,
            MeleeDamageMultiplier::for_rank(DEFAULT_RANK)
        );
        assert_eq!(
            baseline.carry.capacity_hg,
            BASE_CARRY_CAPACITY_HG + u64::from(DEFAULT_RANK) * HECTOGRAMS_PER_KILOGRAM
        );

        let minimum = AttributeRanks([MIN_RANK; AttributeId::VARIANTS.len()]).effects();
        let maximum = AttributeRanks([MAX_RANK; AttributeId::VARIANTS.len()]).effects();
        assert!(minimum.health < baseline.health && baseline.health < maximum.health);
        assert!(minimum.stamina < baseline.stamina && baseline.stamina < maximum.stamina);
        assert!(minimum.uumma < baseline.uumma && baseline.uumma < maximum.uumma);
        assert!(
            minimum.carry.capacity_hg < baseline.carry.capacity_hg
                && baseline.carry.capacity_hg < maximum.carry.capacity_hg
        );
        assert!(
            minimum.weapon_speed < baseline.weapon_speed
                && baseline.weapon_speed < maximum.weapon_speed
        );

        for rank in 1..MAX_RANK {
            let current = MovementCosts::for_rank(rank);
            let next = MovementCosts::for_rank(rank + 1);
            assert!(current.jump > next.jump && current.dodge > next.dodge);
        }
        assert_eq!((maximum.costs.jump, maximum.costs.dodge), (0.0, 0.0));
    }

    #[test]
    fn carry_limits_include_their_boundaries_to_the_last_hectogram() {
        use crate::player::Pace;

        let limits = CarryLimits::for_rank(1);
        let sprint = Pace::Sprint.speed();
        let walk = Pace::Walk.speed();
        assert!(limits.within_capacity(limits.capacity_hg));
        assert_eq!(limits.ground_speed(limits.capacity_hg, sprint), sprint);

        let above_capacity_hg = limits.capacity_hg + 1;
        assert!(!limits.within_capacity(above_capacity_hg));
        assert_eq!(limits.ground_speed(above_capacity_hg, sprint), walk);
        assert_eq!(
            limits.ground_speed(above_capacity_hg, walk / 2.0),
            walk / 2.0
        );

        assert!(limits.allows_movement(limits.movement_limit_hg));
        assert_eq!(limits.ground_speed(limits.movement_limit_hg, sprint), walk);
        let above_movement_limit_hg = limits.movement_limit_hg + 1;
        assert!(!limits.allows_movement(above_movement_limit_hg));
        assert_eq!(limits.ground_speed(above_movement_limit_hg, sprint), 0.0);
    }

    #[test]
    fn level_gains_bank_points_without_changing_ranks_or_health() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing);
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        world
            .get_mut::<Health>(player)
            .expect("player has health")
            .set_current(50.0);
        let mut progress = world
            .get_mut::<CharacterProgress>(player)
            .expect("player progress");
        assert_eq!(
            progress.advance_to(Level::new(3).expect("valid test level")),
            6
        );
        assert_eq!(
            progress.advance_to(Level::new(3).expect("valid test level")),
            0
        );
        assert_eq!(
            progress.advance_to(Level::new(2).expect("valid test level")),
            0
        );
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<CharacterProgress>(player),
            Some(&CharacterProgress {
                level: Level::new(3).expect("valid test level"),
                unspent: 6,
                skill_unspent: 1,
                granted_skill_points: 0,
            })
        );
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Vitality),
            DEFAULT_RANK
        );
        let health = world.get::<Health>(player).expect("player has health");
        assert_eq!(health.current(), 50.0);
    }

    #[test]
    fn active_tuning_trial_resizes_only_the_player_stamina_pool() {
        use crate::travel::TravelCandidate;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing);
        let player = app.world_mut().spawn(Player::default()).id();
        app.world_mut()
            .insert_resource(MovementTuning::from_candidate(
                TravelCandidate::reference_endurance_efficiency(),
            ));
        let ranks_50 = AttributeRanks::default().with_rank(AttributeId::Endurance, 50);
        app.world_mut().entity_mut(player).insert(ranks_50.clone());
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(80.0);
        app.update();
        let stamina = app.world().get::<Stamina>(player).expect("player stamina");
        let trial_pool = TravelCandidate::reference_endurance_efficiency().stamina_pool(50);
        assert_eq!(stamina.maximum(), trial_pool);
        assert_eq!(stamina.current(), 80.0, "resizing preserves the balance");

        // Below rank 10 the efficiency pool exceeds the shipped pool, so
        // a shipped-derivation write would clamp a full trial bar down
        // to the shipped cap and lose the difference for good.
        let efficiency = TravelCandidate::reference_endurance_efficiency();
        let ranks_1 = AttributeRanks::default().with_rank(AttributeId::Endurance, 1);
        let trial_pool_1 = efficiency.stamina_pool(1);
        let shipped_pool_1 = ranks_1.effects().stamina;
        assert!(
            trial_pool_1 > shipped_pool_1,
            "this scenario needs a trial pool above the shipped pool"
        );
        app.world_mut().entity_mut(player).insert(ranks_1.clone());
        app.update();
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(trial_pool_1);
        app.world_mut().entity_mut(player).insert(ranks_1);
        app.update();
        let stamina = app.world().get::<Stamina>(player).expect("player stamina");
        assert_eq!(stamina.maximum(), trial_pool_1);
        assert_eq!(
            stamina.current(),
            trial_pool_1,
            "a rank re-sync during the trial must not clamp to the shipped cap"
        );

        app.world_mut().insert_resource(MovementTuning::default());
        app.world_mut().entity_mut(player).insert(ranks_50);
        app.update();
        let stamina = app.world().get::<Stamina>(player).expect("player stamina");
        assert_eq!(
            stamina.maximum(),
            AttributeRanks::default()
                .with_rank(AttributeId::Endurance, 50)
                .effects()
                .stamina,
            "shipped tuning leaves the ordinary derivation in charge"
        );
    }

    #[test]
    fn allocation_draft_adds_removes_reallocates_resets_and_confirms_partial_spend() {
        let starting = AttributeRanks::default();
        let mut draft =
            AttributeAllocationDraft::new(starting.clone(), 5).expect("valid starting draft");

        assert_eq!(draft.available_points(), 5);
        assert_eq!(draft.spent_points(), 0);
        assert_eq!(draft.remaining_points(), 5);
        assert!(!draft.has_changes());
        assert!(draft.can_spend_any());

        draft
            .increase(AttributeId::Vitality)
            .expect("increase vitality once");
        draft
            .increase(AttributeId::Vitality)
            .expect("increase vitality twice");
        draft
            .increase(AttributeId::Strength)
            .expect("increase strength");
        draft
            .increase(AttributeId::Agility)
            .expect("increase agility");
        assert_eq!(draft.spent_points(), 4);
        assert_eq!(draft.remaining_points(), 1);
        assert!(draft.has_changes());
        assert_eq!(draft.added(AttributeId::Vitality), 2);

        // Undo one Vitality increase and reallocate that point to Focus.
        draft
            .decrease(AttributeId::Vitality)
            .expect("undo one vitality increase");
        assert_eq!(draft.added(AttributeId::Vitality), 1);
        assert_eq!(draft.remaining_points(), 2);
        draft
            .increase(AttributeId::Focus)
            .expect("reallocate freed point to focus");
        assert_eq!(draft.spent_points(), 4);
        assert_eq!(draft.remaining_points(), 1);

        let expected_ranks = starting
            .clone()
            .with_rank(
                AttributeId::Vitality,
                starting.rank(AttributeId::Vitality) + 1,
            )
            .with_rank(
                AttributeId::Strength,
                starting.rank(AttributeId::Strength) + 1,
            )
            .with_rank(
                AttributeId::Agility,
                starting.rank(AttributeId::Agility) + 1,
            )
            .with_rank(AttributeId::Focus, starting.rank(AttributeId::Focus) + 1);
        assert_eq!(draft.proposed_ranks(), expected_ranks);

        let expected_before = starting.effects();
        let expected_after = expected_ranks.effects();
        let previews = draft.previews();
        for (index, &id) in AttributeId::VARIANTS.iter().enumerate() {
            let preview = previews[index];
            assert_eq!(preview, draft.preview(id));
            assert_eq!(preview.id, id);
            assert_eq!(preview.starting_rank, starting.rank(id));
            assert_eq!(preview.proposed_rank, expected_ranks.rank(id));
            assert_eq!(preview.before, expected_before);
            assert_eq!(preview.after, expected_after);
            assert_eq!(preview.before_description(), expected_before.describe(id));
            assert_eq!(preview.after_description(), expected_after.describe(id));
        }

        // Reset restores starting ranks and the full budget for the night.
        let mut reset_draft = draft.clone();
        reset_draft.reset();
        assert_eq!(reset_draft.proposed_ranks(), starting);
        assert_eq!(reset_draft.spent_points(), 0);
        assert_eq!(reset_draft.remaining_points(), 5);
        assert!(!reset_draft.has_changes());
        assert_eq!(reset_draft.after_effects(), expected_before);

        // Confirming a partial spend keeps the chosen increases and banks the rest.
        let confirmed = draft.confirm();
        assert_eq!(confirmed.ranks(), &expected_ranks);
        assert_eq!(confirmed.spent_points(), 4);
        assert_eq!(confirmed.remaining_points(), 1);
        assert_eq!(confirmed.validate_against(&starting, 5), Ok(()));
    }

    #[test]
    fn allocation_draft_handles_several_levels_and_the_last_available_point() {
        let starting = AttributeRanks::default();
        let mut banked = CharacterProgress::default();
        let banked_award = banked.advance_to(Level::new(4).expect("valid banked level"));
        assert!(banked_award > 0);

        // Project a rest-earned level gain without mutating `banked`.
        let mut projected = banked;
        let rest_award = projected.advance_to(Level::new(6).expect("valid projected level"));
        assert!(rest_award > 0);
        assert_eq!(projected.unspent, banked.unspent + rest_award);

        let mut draft = AttributeAllocationDraft::new(starting.clone(), projected.unspent)
            .expect("valid multi-level draft");
        let spend_count = projected.unspent;
        for _ in 0..(spend_count - 1) {
            draft
                .increase(AttributeId::Endurance)
                .expect("spend before last point");
        }
        assert_eq!(draft.remaining_points(), 1);
        assert!(draft.can_spend_any());
        assert_eq!(draft.can_increase(AttributeId::Charm), Ok(()));

        draft
            .increase(AttributeId::Charm)
            .expect("spend the last available point");
        assert_eq!(draft.remaining_points(), 0);
        assert!(!draft.can_spend_any());
        assert_eq!(
            draft.increase(AttributeId::Vitality),
            Err(AllocationError::NoPointsRemaining)
        );
        assert_eq!(
            draft.can_increase(AttributeId::Vitality),
            Err(AllocationError::NoPointsRemaining)
        );

        // Releasing the last point makes another attribute spendable again.
        draft
            .decrease(AttributeId::Charm)
            .expect("undo the last point");
        assert_eq!(draft.remaining_points(), 1);
        draft
            .increase(AttributeId::Vitality)
            .expect("spend released point on vitality");
        let confirmed = draft.confirm();
        assert_eq!(confirmed.spent_points(), spend_count);
        assert_eq!(confirmed.remaining_points(), 0);
        assert_eq!(banked.unspent, banked_award, "live progress stays banked");

        // Total budget larger than u8::MAX works cleanly with u32 accounting.
        let large_budget = u32::from(u8::MAX) + 45;
        let mut large_draft =
            AttributeAllocationDraft::new(starting, large_budget).expect("valid large budget");
        let max_gain_per_stat = u32::from(MAX_RANK - DEFAULT_RANK);
        let mut total_spent = 0_u32;
        for &id in AttributeId::VARIANTS {
            for _ in 0..max_gain_per_stat {
                if large_draft.remaining_points() == 0 {
                    break;
                }
                large_draft
                    .increase(id)
                    .expect("spend within large budget and cap");
                total_spent += 1;
            }
        }
        assert_eq!(total_spent, large_budget);
        assert_eq!(large_draft.remaining_points(), 0);
    }

    #[test]
    fn allocation_draft_enforces_rank_caps_and_unspendable_balances() {
        let starting = AttributeRanks::default()
            .with_rank(AttributeId::Agility, MAX_RANK - 1)
            .with_rank(AttributeId::Strength, MAX_RANK);
        let mut draft = AttributeAllocationDraft::new(starting.clone(), 2).expect("valid draft");

        draft
            .increase(AttributeId::Agility)
            .expect("raise agility to cap");
        assert_eq!(draft.proposed_rank(AttributeId::Agility), MAX_RANK);
        assert_eq!(draft.remaining_points(), 1);
        assert_eq!(
            draft.increase(AttributeId::Agility),
            Err(AllocationError::AttributeAtMaxRank(AttributeId::Agility))
        );
        assert_eq!(
            draft.increase(AttributeId::Strength),
            Err(AllocationError::AttributeAtMaxRank(AttributeId::Strength))
        );
        assert_eq!(draft.remaining_points(), 1, "rejected cap keeps the point");

        // Even with zero points left, a capped rank reports Maximum rank first.
        draft
            .increase(AttributeId::Focus)
            .expect("spend remaining point on uncapped attribute");
        assert_eq!(
            draft.can_increase(AttributeId::Strength),
            Err(AllocationError::AttributeAtMaxRank(AttributeId::Strength))
        );
        assert_eq!(
            draft.can_increase(AttributeId::Charm),
            Err(AllocationError::NoPointsRemaining)
        );

        // Completely unspendable balance: every attribute is already capped.
        let all_capped = AttributeRanks::from_array([MAX_RANK; AttributeId::VARIANTS.len()]);
        let mut unspendable =
            AttributeAllocationDraft::new(all_capped.clone(), 7).expect("valid capped draft");
        assert!(!unspendable.can_spend_any());
        for &id in AttributeId::VARIANTS {
            assert_eq!(
                unspendable.increase(id),
                Err(AllocationError::AttributeAtMaxRank(id))
            );
            assert_eq!(
                unspendable.decrease(id),
                Err(AllocationError::NoDraftIncrease(id))
            );
        }
        let confirmed = unspendable.clone().confirm();
        assert_eq!(confirmed.ranks(), &all_capped);
        assert_eq!(confirmed.spent_points(), 0);
        assert_eq!(confirmed.remaining_points(), 7);
        let deferred = unspendable.spend_later();
        assert_eq!(deferred, confirmed);
    }

    #[test]
    fn allocation_draft_rejects_invalid_requests_and_commit_mismatches() {
        let too_low = AttributeRanks::from_array([0; AttributeId::VARIANTS.len()]);
        assert_eq!(
            AttributeAllocationDraft::new(too_low, 3),
            Err(AllocationError::InvalidStartingRank {
                id: AttributeId::Vitality,
                rank: 0,
            })
        );
        let too_high = AttributeRanks::from_array([MAX_RANK + 1; AttributeId::VARIANTS.len()]);
        assert_eq!(
            AttributeAllocationDraft::new(too_high, 3),
            Err(AllocationError::InvalidStartingRank {
                id: AttributeId::Vitality,
                rank: MAX_RANK + 1,
            })
        );

        // Cannot undo previously confirmed ranks that were not added in this draft.
        let confirmed_before = AttributeRanks::default().with_rank(AttributeId::Vitality, 18);
        let mut draft =
            AttributeAllocationDraft::new(confirmed_before.clone(), 2).expect("valid draft");
        assert_eq!(
            draft.decrease(AttributeId::Vitality),
            Err(AllocationError::NoDraftIncrease(AttributeId::Vitality))
        );
        assert_eq!(draft.proposed_rank(AttributeId::Vitality), 18);

        // Raw batch validation catches u8 overflow, cap overflow, and overspending.
        let mut overflow = [0_u8; AttributeId::VARIANTS.len()];
        overflow[usize::from(AttributeId::Vitality)] = u8::MAX;
        assert_eq!(
            validate_increases(&confirmed_before, 300, overflow),
            Err(AllocationError::ExceedsMaxRank {
                id: AttributeId::Vitality,
                rank: 18,
                added: u8::MAX,
            })
        );

        let mut over_budget = [0_u8; AttributeId::VARIANTS.len()];
        over_budget[usize::from(AttributeId::Strength)] = 2;
        over_budget[usize::from(AttributeId::Charm)] = 1;
        assert_eq!(
            validate_increases(&confirmed_before, 2, over_budget),
            Err(AllocationError::ExceedsBudget {
                requested: 3,
                available: 2,
            })
        );

        // Revalidation catches live state changes between draft and commit.
        draft
            .increase(AttributeId::Strength)
            .expect("increase strength");
        let allocation = draft.confirm();
        let higher_live_vitality = confirmed_before.clone().with_rank(
            AttributeId::Vitality,
            confirmed_before.rank(AttributeId::Vitality) + 1,
        );
        assert_eq!(
            allocation.validate_against(&higher_live_vitality, 2),
            Err(AllocationError::BelowStartingRank(AttributeId::Vitality))
        );
        assert_eq!(
            allocation.validate_against(&confirmed_before, 5),
            Err(AllocationError::BudgetMismatch {
                expected: 5,
                actual: 2,
            })
        );
    }

    #[test]
    fn spend_later_and_cancel_discard_edits_without_mutating_live_state_or_meals() {
        use crate::food::{Meal, MealEffects, PoolBonus};

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing);

        let starting_ranks = AttributeRanks::default();
        let meal = Meal::eaten(MealEffects {
            health: Some(PoolBonus::Fortify(20)),
            stamina: Some(PoolBonus::Fortify(15)),
            uumma: Some(PoolBonus::Quicken(1.5)),
        });
        let live_progress = CharacterProgress {
            level: Level::new(2).expect("valid test level"),
            unspent: 3,
            skill_unspent: 1,
            granted_skill_points: 0,
        };
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                starting_ranks.clone(),
                live_progress,
                meal,
            ))
            .id();
        app.update();

        let snapshot_live = |world: &World| {
            (
                world.get::<AttributeRanks>(player).expect("ranks").clone(),
                *world.get::<CharacterProgress>(player).expect("progress"),
                *world.get::<Meal>(player).expect("meal"),
                (
                    world.get::<Health>(player).expect("health").maximum(),
                    world
                        .get::<HealthRecovery>(player)
                        .expect("recovery")
                        .rate(),
                    world.get::<Stamina>(player).expect("stamina").tuning(),
                    world.get::<Uumma>(player).expect("uumma").tuning(),
                ),
                (
                    *world.get::<MovementCosts>(player).expect("costs"),
                    *world.get::<CarryLimits>(player).expect("carry"),
                    *world.get::<MeleeDamageMultiplier>(player).expect("melee"),
                    *world.get::<RangedDamageMultiplier>(player).expect("ranged"),
                    *world.get::<PowerStrengthMultiplier>(player).expect("power"),
                    *world.get::<BlockCostMultiplier>(player).expect("block"),
                    *world.get::<PriceMultiplier>(player).expect("price"),
                ),
            )
        };
        let before_live = snapshot_live(app.world());

        // Sanity check: the live pools currently include the meal bonus.
        let meal_boosted = starting_ranks.effects().with_meal(meal);
        assert_eq!(before_live.3.0, meal_boosted.health);
        assert_ne!(meal_boosted.health, starting_ranks.effects().health);

        // Projected budget includes extra rest-earned points beyond live progress.
        let mut projected = live_progress;
        let rest_award = projected.advance_to(Level::new(3).expect("valid projected level"));
        let mut draft = AttributeAllocationDraft::new(starting_ranks.clone(), projected.unspent)
            .expect("valid draft");
        draft
            .increase(AttributeId::Vitality)
            .expect("draft vitality");
        draft
            .increase(AttributeId::Endurance)
            .expect("draft endurance");
        draft.increase(AttributeId::Focus).expect("draft focus");

        // Previews compare permanent (meal-free) effects on comparable terms.
        let vitality_preview = draft.preview(AttributeId::Vitality);
        assert_eq!(
            vitality_preview.before.health,
            starting_ranks.effects().health
        );
        assert_eq!(
            vitality_preview.after.health,
            starting_ranks
                .clone()
                .with_rank(
                    AttributeId::Vitality,
                    starting_ranks.rank(AttributeId::Vitality) + 1
                )
                .effects()
                .health
        );
        assert_ne!(vitality_preview.before.health, before_live.3.0);

        // Undo, reset, Spend Later after editing, and cancel never touch live state.
        let mut undo_draft = draft.clone();
        undo_draft.decrease(AttributeId::Focus).expect("undo focus");
        undo_draft.reset();
        let deferred = draft
            .clone()
            .resolve(AllocationOutcome::SpendLater)
            .expect("spend later authorizes sleep");
        assert_eq!(deferred.ranks(), &starting_ranks);
        assert_eq!(deferred.spent_points(), 0);
        assert_eq!(
            deferred.remaining_points(),
            live_progress.unspent + rest_award
        );
        assert_eq!(draft.clone().resolve(AllocationOutcome::Cancel), None);
        app.update();
        assert_eq!(snapshot_live(app.world()), before_live);

        assert_morning_matches_preview(&mut app, draft, projected, &vitality_preview);
    }

    fn assert_morning_matches_preview(
        app: &mut App,
        draft: AttributeAllocationDraft,
        projected: CharacterProgress,
        vitality_preview: &AttributePreview,
    ) {
        // Confirming and applying the morning state (meal cleared) matches the preview.
        let confirmed = draft
            .resolve(AllocationOutcome::Confirm)
            .expect("confirm authorizes sleep");
        let morning = app
            .world_mut()
            .spawn((
                Player::default(),
                confirmed.ranks().clone(),
                CharacterProgress {
                    level: projected.level,
                    unspent: confirmed.remaining_points(),
                    skill_unspent: projected.skill_unspent,
                    granted_skill_points: projected.granted_skill_points,
                },
                crate::food::Meal::default(),
            ))
            .id();
        app.update();
        assert_eq!(
            app.world()
                .get::<Health>(morning)
                .expect("morning health")
                .maximum(),
            vitality_preview.after.health
        );
        assert_eq!(
            app.world()
                .get::<HealthRecovery>(morning)
                .expect("morning recovery")
                .rate(),
            vitality_preview.after.health_per_second
        );
        assert_eq!(
            app.world()
                .get::<Stamina>(morning)
                .expect("morning stamina")
                .tuning(),
            (
                vitality_preview.after.stamina,
                vitality_preview.after.stamina_per_second
            )
        );
        assert_eq!(
            app.world()
                .get::<Uumma>(morning)
                .expect("morning uumma")
                .tuning(),
            (
                vitality_preview.after.uumma,
                vitality_preview.after.uumma_per_second
            )
        );
    }

    fn skill_id(name: &str) -> ContentId {
        ContentId::new(name)
    }

    fn mystic_ranks() -> AttributeRanks {
        use crate::content::{test_backgrounds, test_items, test_powers, test_recipes};

        test_backgrounds()
            .starting_state(
                BackgroundId::Mystic,
                test_items(),
                test_powers(),
                test_recipes(),
            )
            .ranks
    }

    fn required_attribute(
        catalog: &Skills,
        skill: ContentId,
        rank: usize,
        attribute: AttributeId,
    ) -> u8 {
        catalog.get(skill).expect("skill exists in catalog").ranks[rank - 1]
            .requirements
            .iter()
            .find(|req| req.attribute == attribute)
            .expect("requirement exists on skill rank")
            .minimum
    }

    #[test]
    fn shared_draft_walks_mystic_from_banked_point_to_hybrid_without_spending_attributes() {
        use crate::content::test_skills;

        let catalog = test_skills();
        let concentration = skill_id("concentration");
        let still_focus = skill_id("still_focus");
        let battlemage = skill_id("battlemage");
        let starting = mystic_ranks();
        let str_needed = required_attribute(catalog, battlemage, 1, AttributeId::Strength);
        let str_gap = u32::from(str_needed.saturating_sub(starting.rank(AttributeId::Strength)));
        assert!(str_gap > 0, "Mystic must need Strength for Battlemage");

        // At level 2, choosing Spend Later banks the first skill point and all attribute points.
        let level_2 = Level::new(2).expect("valid level");
        let initial_attr_budget = str_gap + 2;
        let first_night = AttributeAllocationDraft::new_with_skills(
            starting.clone(),
            initial_attr_budget,
            SkillRanks::default(),
            level_2,
            1,
            0,
            catalog,
        )
        .expect("valid level 2 draft");
        assert_eq!(first_night.available_skill_points(), 1);
        let banked = first_night
            .resolve_with_skills(catalog, AllocationOutcome::SpendLater)
            .expect("spend later succeeds")
            .expect("spend later authorizes sleep");
        assert_eq!(banked.remaining_points(), initial_attr_budget);
        assert_eq!(banked.remaining_skill_points(), 1);
        assert_eq!(banked.skills(), &SkillRanks::default());

        // Project an even level rest: the banked point plus the two points
        // the rest itself earns crossing levels 4 and 6 make the pool.
        let level_6 = Level::new(6).expect("valid projected level");
        let mut draft = AttributeAllocationDraft::new_with_skills(
            banked.ranks().clone(),
            banked.remaining_points(),
            banked.skills().clone(),
            level_6,
            banked.remaining_skill_points() + 2,
            0,
            catalog,
        )
        .expect("valid projected level draft");
        assert_eq!(draft.projected_level(), level_6);
        assert_eq!(draft.available_skill_points(), 3);

        // Buy Concentration -> Still Focus from the Powers side; no attribute points are consumed.
        draft
            .buy_skill(catalog, concentration)
            .expect("buy concentration");
        draft
            .buy_skill(catalog, still_focus)
            .expect("buy still_focus");
        assert_eq!(draft.remaining_skill_points(), 1);
        assert_eq!(draft.remaining_points(), initial_attr_budget);

        // Battlemage is connected but blocked by missing Strength; both tabs stay unchanged.
        let before_invalid = draft.clone();
        let err = draft
            .buy_skill(catalog, battlemage)
            .expect_err("battlemage needs Strength");
        assert!(matches!(
            &err,
            AllocationError::SkillPurchaseBlocked { skill, blockers }
                if *skill == battlemage
                    && blockers.iter().any(|b| matches!(
                        b,
                        SkillViolation::MissingAttribute {
                            attribute: AttributeId::Strength,
                            required,
                            ..
                        } if *required == str_needed
                    ))
        ));
        assert_eq!(
            draft, before_invalid,
            "invalid edit leaves both tabs unchanged"
        );

        // Raise Strength just enough on Attributes, then buy Battlemage on Skills.
        for _ in 0..str_gap {
            draft
                .increase(AttributeId::Strength)
                .expect("raise Strength");
        }
        assert_eq!(draft.remaining_points(), initial_attr_budget - str_gap);
        draft
            .buy_skill(catalog, battlemage)
            .expect("buy battlemage after raising Strength");
        assert_eq!(draft.remaining_skill_points(), 0);
        assert_eq!(
            draft.remaining_points(),
            initial_attr_budget - str_gap,
            "skill purchase consumes zero attribute points"
        );
        assert_eq!(draft.proposed_skill_rank(concentration), 1);
        assert_eq!(draft.proposed_skill_rank(still_focus), 1);
        assert_eq!(draft.proposed_skill_rank(battlemage), 1);

        let confirmed = draft
            .confirm_with_skills(catalog)
            .expect("confirm valid hybrid draft");
        assert_eq!(
            confirmed.validate_against_with_skills(
                catalog,
                &starting,
                initial_attr_budget,
                &SkillRanks::default(),
                level_6,
                3,
                0,
            ),
            Ok(())
        );
    }

    #[test]
    fn shared_draft_blocks_required_attribute_and_only_route_undo_until_second_route_exists() {
        use crate::content::test_skills;

        let catalog = test_skills();
        let concentration = skill_id("concentration");
        let still_focus = skill_id("still_focus");
        let battlemage = skill_id("battlemage");
        let footwork = skill_id("footwork");
        let wide_sweep = skill_id("wide_sweep");
        let starting = mystic_ranks();
        let str_needed = required_attribute(catalog, battlemage, 1, AttributeId::Strength);
        let str_gap = u32::from(str_needed.saturating_sub(starting.rank(AttributeId::Strength)));
        let level_10 = Level::new(10).expect("valid level"); // 5 skill points

        let mut draft = AttributeAllocationDraft::new_with_skills(
            starting,
            str_gap,
            SkillRanks::default(),
            level_10,
            5,
            0,
            catalog,
        )
        .expect("valid draft");
        for _ in 0..str_gap {
            draft
                .increase(AttributeId::Strength)
                .expect("raise Strength");
        }
        draft
            .buy_skill(catalog, concentration)
            .expect("buy concentration");
        draft
            .buy_skill(catalog, still_focus)
            .expect("buy still_focus");
        draft
            .buy_skill(catalog, battlemage)
            .expect("buy battlemage");

        // Blocking Strength undo names Battlemage and leaves both tabs unchanged.
        let snapshot = draft.clone();
        assert_eq!(
            draft.decrease_with_skills(catalog, AttributeId::Strength),
            Err(AllocationError::AttributeRequiredBySkills {
                attribute: AttributeId::Strength,
                dependent: vec![battlemage],
            })
        );
        assert_eq!(draft, snapshot);

        // Blocking the only route undo names Battlemage and leaves both tabs unchanged.
        assert_eq!(
            draft.undo_skill(catalog, still_focus),
            Err(AllocationError::SkillRemovalStrandsPerks {
                skill: still_focus,
                stranded: vec![battlemage],
            })
        );
        assert_eq!(draft, snapshot);

        // Completing a second route (Footwork -> Wide Sweep) allows undoing Still Focus and refunds 1 point.
        draft.buy_skill(catalog, footwork).expect("buy footwork");
        draft
            .buy_skill(catalog, wide_sweep)
            .expect("buy wide_sweep as second route");
        assert_eq!(draft.remaining_skill_points(), 0);
        draft
            .undo_skill(catalog, still_focus)
            .expect("undo still_focus once second route exists");
        assert_eq!(draft.proposed_skill_rank(still_focus), 0);
        assert_eq!(draft.proposed_skill_rank(battlemage), 1);
        assert_eq!(draft.proposed_skill_rank(footwork), 1);
        assert_eq!(draft.proposed_skill_rank(wide_sweep), 1);
        assert_eq!(draft.remaining_skill_points(), 1);
        assert_eq!(draft.spent_skill_points(), 4);

        // Strength is still required by Battlemage (and Footwork/Wide Sweep if lowered enough).
        let after_second_route = draft.clone();
        let str_err = draft
            .decrease_with_skills(catalog, AttributeId::Strength)
            .expect_err("Strength still required by battlemage");
        assert!(matches!(
            str_err,
            AllocationError::AttributeRequiredBySkills {
                attribute: AttributeId::Strength,
                ref dependent,
            } if dependent.contains(&battlemage)
        ));
        assert_eq!(draft, after_second_route);
    }

    #[test]
    fn shared_draft_covers_upgrade_partial_confirm_unspendable_reset_spend_later_and_cancel() {
        use crate::content::test_skills;

        let catalog = test_skills();
        let concentration = skill_id("concentration");
        let confirmed_skills = SkillRanks::default().with_rank(concentration, 1);
        let starting = mystic_ranks();
        // Level 6 earns 3 points total; 1 is already spent on confirmed Concentration rank 1.
        let level_6 = Level::new(6).expect("valid level");

        let mut draft = AttributeAllocationDraft::new_with_skills(
            starting.clone(),
            3,
            confirmed_skills.clone(),
            level_6,
            2,
            0,
            catalog,
        )
        .expect("valid upgrade draft");
        assert_eq!(draft.available_skill_points(), 2);

        // Previously confirmed ranks cannot be undone.
        assert_eq!(
            draft.undo_skill(catalog, concentration),
            Err(AllocationError::NoDraftSkillIncrease(concentration))
        );

        // Upgrade Concentration to rank 2 and raise Vitality, then verify Reset.
        draft
            .buy_skill(catalog, concentration)
            .expect("upgrade concentration to rank 2");
        draft
            .increase(AttributeId::Vitality)
            .expect("increase vitality");
        assert_eq!(draft.proposed_skill_rank(concentration), 2);
        assert_eq!(draft.remaining_skill_points(), 1);
        assert_eq!(draft.remaining_points(), 2);
        assert!(draft.has_changes());

        let mut reset_draft = draft.clone();
        reset_draft.reset();
        assert_eq!(reset_draft.proposed_ranks(), starting);
        assert_eq!(reset_draft.proposed_skills(), confirmed_skills);
        assert_eq!(reset_draft.remaining_points(), 3);
        assert_eq!(reset_draft.remaining_skill_points(), 2);
        assert!(!reset_draft.has_changes());

        // Spend Later discards both tabs' edits and banks both full projected balances.
        let deferred = draft
            .clone()
            .resolve_with_skills(catalog, AllocationOutcome::SpendLater)
            .expect("spend later succeeds")
            .expect("spend later authorizes sleep");
        assert_eq!(deferred.ranks(), &starting);
        assert_eq!(deferred.skills(), &confirmed_skills);
        assert_eq!(deferred.remaining_points(), 3);
        assert_eq!(deferred.remaining_skill_points(), 2);
        assert_eq!(deferred.spent_points(), 0);
        assert_eq!(deferred.spent_skill_points(), 0);

        // Cancel authorizes nothing.
        assert_eq!(
            draft
                .clone()
                .resolve_with_skills(catalog, AllocationOutcome::Cancel),
            Ok(None)
        );

        // Partial confirm persists both upgrades and banks both remainders.
        let confirmed = draft
            .resolve_with_skills(catalog, AllocationOutcome::Confirm)
            .expect("confirm succeeds")
            .expect("confirm authorizes sleep");
        assert_eq!(confirmed.skills().rank(concentration), 2);
        assert_eq!(confirmed.remaining_skill_points(), 1);
        assert_eq!(confirmed.spent_skill_points(), 1);
        assert_eq!(confirmed.remaining_points(), 2);
        assert_eq!(confirmed.spent_points(), 1);

        // Unspendable skill balance: low attributes block every entry perk.
        let low_attrs = AttributeRanks::from_array([MIN_RANK; AttributeId::VARIANTS.len()]);
        let unspendable = AttributeAllocationDraft::new_with_skills(
            low_attrs.clone(),
            0,
            SkillRanks::default(),
            Level::new(4).expect("valid level"),
            2,
            0,
            catalog,
        )
        .expect("valid unspendable draft");
        assert!(!unspendable.can_spend_any_skill(catalog));
        let banked = unspendable
            .confirm_with_skills(catalog)
            .expect("unspendable balance can still confirm");
        assert_eq!(banked.remaining_skill_points(), 2);
        assert_eq!(banked.spent_skill_points(), 0);
    }

    #[test]
    fn shared_draft_keeps_a_bypassed_build_and_still_gates_new_purchases() {
        use crate::content::test_skills;

        let catalog = test_skills();
        // Long Reach alone is both disconnected and short of Strength.
        let bypassed = SkillRanks::default().with_rank(skill_id("long_reach"), 1);
        let footwork = skill_id("footwork");
        let level_6 = Level::new(6).expect("valid level");
        let mut draft = AttributeAllocationDraft::new_with_skills(
            AttributeRanks::default(),
            1,
            bypassed.clone(),
            level_6,
            2,
            0,
            catalog,
        )
        .expect("a bypassed build still opens the sleep screen");

        assert!(matches!(
            draft.buy_skill(catalog, skill_id("long_reach")),
            Err(AllocationError::SkillPurchaseBlocked { .. })
        ));
        draft
            .increase(AttributeId::Strength)
            .expect("raise Strength");
        draft
            .decrease_with_skills(catalog, AttributeId::Strength)
            .expect("an already unmet minimum does not block the undo");
        draft.buy_skill(catalog, footwork).expect("buy footwork");
        draft
            .undo_skill(catalog, footwork)
            .expect("an already stranded perk does not block the undo");
        draft.buy_skill(catalog, footwork).expect("buy footwork");

        let confirmed = draft
            .confirm_with_skills(catalog)
            .expect("legal purchases confirm beside bypassed ranks");
        assert_eq!(confirmed.skills(), &bypassed.with_rank(footwork, 1));
        assert_eq!(confirmed.remaining_skill_points(), 1);
    }

    #[test]
    fn shared_draft_validation_rejects_stale_or_inconsistent_proposals() {
        use crate::content::test_skills;

        let catalog = test_skills();
        let concentration = skill_id("concentration");
        let starting = mystic_ranks();
        let level_4 = Level::new(4).expect("valid level");
        let mut draft = AttributeAllocationDraft::new_with_skills(
            starting.clone(),
            2,
            SkillRanks::default(),
            level_4,
            2,
            0,
            catalog,
        )
        .expect("valid draft");
        draft
            .buy_skill(catalog, concentration)
            .expect("buy concentration");
        let proposal = draft
            .confirm_with_skills(catalog)
            .expect("confirm valid draft");

        // Wrong projected level.
        assert_eq!(
            proposal.validate_against_with_skills(
                catalog,
                &starting,
                2,
                &SkillRanks::default(),
                Level::new(6).expect("valid level"),
                3,
                0,
            ),
            Err(AllocationError::LevelMismatch {
                expected: Level::new(6).expect("valid level"),
                actual: level_4,
            })
        );

        // Live confirmed skill rank advanced past the proposal.
        let live_skills = SkillRanks::default().with_rank(concentration, 2);
        assert_eq!(
            // The live pool already spent both points on the two ranks.
            proposal.validate_against_with_skills(
                catalog,
                &starting,
                2,
                &live_skills,
                level_4,
                0,
                0,
            ),
            Err(AllocationError::SkillBelowStartingRank {
                skill: concentration,
                starting: 2,
                proposed: 1,
            })
        );

        // Live confirmed skill already contains the proposed rank -> budget mismatch.
        let already_learned = SkillRanks::default().with_rank(concentration, 1);
        assert_eq!(
            proposal.validate_against_with_skills(
                catalog,
                &starting,
                2,
                &already_learned,
                level_4,
                1,
                0,
            ),
            Err(AllocationError::SkillBudgetMismatch {
                expected_remaining: 1,
                expected_spent: 0,
                actual_remaining: 1,
                actual_spent: 1,
            })
        );

        // Starting draft with an unknown skill is rejected immediately.
        let invalid_starting = SkillRanks::default().with_rank(skill_id("missing_perk"), 1);
        assert!(matches!(
            AttributeAllocationDraft::new_with_skills(
                starting,
                2,
                invalid_starting,
                level_4,
                1,
                0,
                catalog,
            ),
            Err(AllocationError::InvalidSkillBuild(_))
        ));
    }
}
