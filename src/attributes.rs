//! Actor attribute ranks and the gameplay capabilities derived from them.
use crate::{
    GameState,
    combat::{CombatSystems, Dead, Defense, Health, HealthRecovery, Uumma},
    experience::{Experience, ExperienceUpdates},
    food::Meal,
    inventory::HECTOGRAMS_PER_KILOGRAM,
    player::{CharacterProgress, MovementTuning, Player, Stamina},
    ui::{
        format_weight_kg,
        menu_ui::{MenuTab, PlayerMenu},
    },
};
use az::CheckedAs;
use bevy::{ecs::query::QueryData, picking::hover::PickingInteraction, prelude::*};
use strum::VariantArray;

#[cfg(test)]
use crate::level::Level;

pub(crate) const MIN_RANK: u8 = 1;
pub(crate) const DEFAULT_RANK: u8 = 10;
pub(crate) const MAX_RANK: u8 = 100;
const WEAPON_SPEED_PER_AGILITY_RANK: f32 = 0.01;

#[derive(Clone, Copy, Debug, Eq, PartialEq, VariantArray, serde::Deserialize)]
pub(crate) enum AttributeId {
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
    pub(crate) fn key(self) -> &'static str {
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

    pub(crate) fn name(self) -> &'static str {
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
    pub(crate) fn purpose(self) -> &'static str {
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
pub(crate) struct AttributeRanks([u8; AttributeId::VARIANTS.len()]);

impl Default for AttributeRanks {
    fn default() -> Self {
        Self([DEFAULT_RANK; AttributeId::VARIANTS.len()])
    }
}

impl AttributeRanks {
    /// Agility-derived playback rate; action durations are divided by this
    /// value. It scales melee strikes, ranged reloads and post-fire recovery,
    /// shield raise and lowering, guard actions, and power casts.
    pub(crate) fn weapon_speed(&self) -> f32 {
        1.0 + (f32::from(self.rank(AttributeId::Agility)) - f32::from(DEFAULT_RANK))
            * WEAPON_SPEED_PER_AGILITY_RANK
    }
    pub(crate) fn from_array(ranks: [u8; AttributeId::VARIANTS.len()]) -> Self {
        Self(ranks)
    }

    pub(crate) fn rank(&self, id: AttributeId) -> u8 {
        self.0[usize::from(id)]
    }

    pub(crate) fn with_rank(mut self, id: AttributeId, rank: u8) -> Self {
        assert!(
            (MIN_RANK..=MAX_RANK).contains(&rank),
            "starting rank must be valid"
        );
        self.0[usize::from(id)] = rank;
        self
    }

    /// Shared actor components without the Focus pool; NPCs and guards use
    /// these while the player alone also takes `focus_components`.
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

    pub(crate) fn effects(&self) -> AttributeEffects {
        AttributeEffects::from(self)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub(crate) struct MovementCosts {
    pub(crate) jump: f32,
    pub(crate) dodge: f32,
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
pub(crate) struct CarryLimits {
    pub(crate) capacity_hg: u64,
    movement_limit_hg: u64,
}

impl Default for CarryLimits {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

const BASE_CARRY_CAPACITY_HG: u64 = 500;

impl CarryLimits {
    pub(crate) fn within_capacity(self, weight_hg: u64) -> bool {
        weight_hg <= self.capacity_hg
    }

    pub(crate) fn allows_movement(self, weight_hg: u64) -> bool {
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
pub(crate) struct MeleeDamageMultiplier(DamageSkillMultiplier);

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

    pub(crate) fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct PowerStrengthMultiplier(DamageSkillMultiplier);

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

    pub(crate) fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct RangedDamageMultiplier(DamageSkillMultiplier);

impl Default for RangedDamageMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl RangedDamageMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn scale(self, damage: u16) -> u16 {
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
pub(crate) struct PriceMultiplier(DamageSkillMultiplier);

impl Default for PriceMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl PriceMultiplier {
    pub(crate) fn for_rank(rank: u8) -> Self {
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
pub(crate) struct AttributeEffects {
    pub(crate) health: f64,
    pub(crate) health_per_second: f64,
    pub(crate) stamina: f64,
    pub(crate) stamina_per_second: f64,
    pub(crate) uumma: f64,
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
    pub(crate) fn with_meal(mut self, meal: Meal) -> Self {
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

    /// The player's Focus pool components: Uumma and power-strength scaling.
    pub(crate) fn focus_components(&self) -> (Uumma, PowerStrengthMultiplier) {
        (Uumma::new(self.uumma, self.uumma_per_second), self.power)
    }

    pub(crate) fn melee_multiplier(&self) -> MeleeDamageMultiplier {
        self.melee
    }

    pub(crate) fn ranged_multiplier(&self) -> RangedDamageMultiplier {
        self.ranged
    }

    pub(crate) fn movement_costs(&self) -> MovementCosts {
        self.costs
    }

    pub(crate) fn describe(&self, id: AttributeId) -> String {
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

#[derive(Message)]
struct SpendAttribute {
    player: Entity,
    id: AttributeId,
}

/// Reasons a draft allocation request cannot be applied or validated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "allocation draft errors serve the sleep allocation screen (#739) and bed commit path (#740)"
)]
pub(crate) enum AllocationError {
    InvalidStartingRank {
        id: AttributeId,
        rank: u8,
    },
    AttributeAtMaxRank(AttributeId),
    NoPointsRemaining,
    NoDraftIncrease(AttributeId),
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
}

impl std::fmt::Display for AllocationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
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
        }
    }
}

/// Player choice that ends a pending rest's allocation draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationOutcome {
    Confirm,
    SpendLater,
    Cancel,
}

/// Permanent before-and-after effects for one attribute in a pending draft.
///
/// Both sides omit temporary meal bonuses because meals expire overnight
/// whether or not the player allocates points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AttributePreview {
    pub(crate) id: AttributeId,
    pub(crate) starting_rank: u8,
    pub(crate) proposed_rank: u8,
    pub(crate) added: u8,
    pub(crate) before: AttributeEffects,
    pub(crate) after: AttributeEffects,
}

impl AttributePreview {
    pub(crate) fn before_description(&self) -> String {
        self.before.describe(self.id)
    }

    pub(crate) fn after_description(&self) -> String {
        self.after.describe(self.id)
    }
}

/// Validated morning ranks and remaining banked balance produced by a draft.
///
/// Private fields ensure sleep systems only commit allocations that passed
/// rank-cap and budget checks.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "validated allocations are returned to the bed commit path in #740"
)]
pub(crate) struct ValidatedAllocation {
    ranks: AttributeRanks,
    remaining_points: u32,
    spent_points: u32,
}

#[allow(
    dead_code,
    reason = "validated allocation accessors and revalidation are consumed by #740"
)]
impl ValidatedAllocation {
    pub(crate) fn ranks(&self) -> &AttributeRanks {
        &self.ranks
    }

    pub(crate) fn remaining_points(&self) -> u32 {
        self.remaining_points
    }

    pub(crate) fn spent_points(&self) -> u32 {
        self.spent_points
    }

    /// Revalidate this outcome against the live confirmed ranks and projected
    /// budget at the sleep commit point.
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
    })
}

/// Transient attribute allocation draft for a single pending rest.
///
/// This type intentionally carries no serialization or save derives so draft
/// choices stay separate from live `AttributeRanks`, `CharacterProgress`,
/// pools, and checkpoints until a sleep commits a [`ValidatedAllocation`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "draft model powers the sleep allocation screen (#739) and bed commit path (#740)"
)]
pub(crate) struct AttributeAllocationDraft {
    starting: AttributeRanks,
    increases: [u8; AttributeId::VARIANTS.len()],
    available_points: u32,
    spent_points: u32,
}

#[allow(
    dead_code,
    reason = "draft methods power the sleep allocation screen (#739) and bed commit path (#740)"
)]
impl AttributeAllocationDraft {
    /// Start a draft from confirmed ranks and the full projected budget for
    /// this rest, including banked points and any projected level awards.
    pub(crate) fn new(
        starting: AttributeRanks,
        available_points: u32,
    ) -> Result<Self, AllocationError> {
        validate_rank_bounds(&starting)?;
        Ok(Self {
            starting,
            increases: [0; AttributeId::VARIANTS.len()],
            available_points,
            spent_points: 0,
        })
    }

    pub(crate) fn starting_ranks(&self) -> &AttributeRanks {
        &self.starting
    }

    pub(crate) fn proposed_ranks(&self) -> AttributeRanks {
        let mut ranks = self.starting.0;
        for (rank, added) in ranks.iter_mut().zip(self.increases) {
            *rank = rank.saturating_add(added);
        }
        AttributeRanks::from_array(ranks)
    }

    pub(crate) fn available_points(&self) -> u32 {
        self.available_points
    }

    pub(crate) fn spent_points(&self) -> u32 {
        self.spent_points
    }

    pub(crate) fn remaining_points(&self) -> u32 {
        self.available_points - self.spent_points
    }

    pub(crate) fn has_changes(&self) -> bool {
        self.spent_points > 0
    }

    pub(crate) fn starting_rank(&self, id: AttributeId) -> u8 {
        self.starting.rank(id)
    }

    pub(crate) fn added(&self, id: AttributeId) -> u8 {
        self.increases[usize::from(id)]
    }

    pub(crate) fn proposed_rank(&self, id: AttributeId) -> u8 {
        self.starting_rank(id).saturating_add(self.added(id))
    }

    pub(crate) fn can_increase(&self, id: AttributeId) -> Result<(), AllocationError> {
        if self.proposed_rank(id) >= MAX_RANK {
            return Err(AllocationError::AttributeAtMaxRank(id));
        }
        if self.remaining_points() == 0 {
            return Err(AllocationError::NoPointsRemaining);
        }
        Ok(())
    }

    pub(crate) fn can_decrease(&self, id: AttributeId) -> Result<(), AllocationError> {
        if self.added(id) == 0 {
            return Err(AllocationError::NoDraftIncrease(id));
        }
        Ok(())
    }

    pub(crate) fn can_spend_any(&self) -> bool {
        self.remaining_points() > 0
            && AttributeId::VARIANTS
                .iter()
                .any(|&id| self.proposed_rank(id) < MAX_RANK)
    }

    pub(crate) fn increase(&mut self, id: AttributeId) -> Result<(), AllocationError> {
        self.can_increase(id)?;
        self.increases[usize::from(id)] += 1;
        self.spent_points += 1;
        Ok(())
    }

    pub(crate) fn decrease(&mut self, id: AttributeId) -> Result<(), AllocationError> {
        self.can_decrease(id)?;
        self.increases[usize::from(id)] -= 1;
        self.spent_points -= 1;
        Ok(())
    }

    /// Discard all increases made in this draft and restore the full budget
    /// for the night without refunding previously confirmed ranks.
    pub(crate) fn reset(&mut self) {
        self.increases = [0; AttributeId::VARIANTS.len()];
        self.spent_points = 0;
    }

    /// Permanent derived effects at the starting ranks (meal-free).
    pub(crate) fn before_effects(&self) -> AttributeEffects {
        self.starting.effects()
    }

    /// Permanent derived effects at the proposed ranks (meal-free).
    pub(crate) fn after_effects(&self) -> AttributeEffects {
        self.proposed_ranks().effects()
    }

    pub(crate) fn preview(&self, id: AttributeId) -> AttributePreview {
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

    /// Confirm the draft as it stands, banking any remaining balance.
    pub(crate) fn confirm(self) -> ValidatedAllocation {
        validate_increases(&self.starting, self.available_points, self.increases)
            .expect("draft invariants enforce rank caps and available budget")
    }

    /// Discard every proposed increase and bank the full projected balance.
    pub(crate) fn spend_later(self) -> ValidatedAllocation {
        ValidatedAllocation {
            ranks: self.starting,
            remaining_points: self.available_points,
            spent_points: 0,
        }
    }

    /// Resolve the draft into a sleep-authorizing allocation, or `None` when
    /// the player cancels.
    pub(crate) fn resolve(self, outcome: AllocationOutcome) -> Option<ValidatedAllocation> {
        match outcome {
            AllocationOutcome::Confirm => Some(self.confirm()),
            AllocationOutcome::SpendLater => Some(self.spend_later()),
            AllocationOutcome::Cancel => None,
        }
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct AttributeUpdates;

pub(crate) struct AttributesPlugin;

impl Plugin for AttributesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SpendAttribute>()
            .add_systems(
                Update,
                (
                    apply_spends,
                    sync_capabilities,
                    sync_player_tuning,
                    sync_focus,
                )
                    .chain()
                    .in_set(AttributeUpdates)
                    .before(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (tick_spend_flash, refresh_character, style_spend_buttons)
                    .chain()
                    .after(AttributeUpdates)
                    .after(ExperienceUpdates),
            );
    }
}

fn apply_spends(
    mut players: Query<
        (Entity, &mut AttributeRanks, &mut CharacterProgress),
        (With<Player>, Without<Dead>),
    >,
    mut spends: MessageReader<SpendAttribute>,
    menu: Res<PlayerMenu>,
    buttons: Query<(Entity, &SpendButton)>,
    mut commands: Commands,
) {
    let Ok((player, mut ranks, mut progress)) = players.single_mut() else {
        spends.clear();
        return;
    };
    if !menu.accepts(MenuTab::Character) {
        spends.clear();
        return;
    }
    for spend in spends.read().filter(|spend| spend.player == player) {
        let rank = ranks.rank(spend.id);
        if progress.unspent > 0 && rank < MAX_RANK {
            ranks.0[usize::from(spend.id)] = rank + 1;
            progress.unspent -= 1;
            for (entity, button) in &buttons {
                if button.0 == spend.id {
                    commands.entity(entity).insert(SpendFlash::new());
                }
            }
        }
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
    mut players: Query<
        (&AttributeRanks, &mut PowerStrengthMultiplier),
        (With<Player>, Changed<AttributeRanks>),
    >,
) {
    for (ranks, mut power) in &mut players {
        power.set_if_neq(PowerStrengthMultiplier::for_rank(
            ranks.rank(AttributeId::Focus),
        ));
    }
}

const ATTRIBUTE_NAME_WIDTH_PX: f32 = 128.0;
const ATTRIBUTE_RANK_WIDTH_PX: f32 = 40.0;
const SPEND_BUTTON_MIN_SIZE_PX: f32 = 34.0;
const SPEND_FLASH_DURATION_SECS: f32 = 0.22;

const TABLE_BORDER_COLOR: Color = Color::srgba(0.50, 0.65, 0.78, 0.20);

const SPEND_HOVER_BG: Color = Color::srgb(0.16, 0.36, 0.43);
const SPEND_PRESSED_BG: Color = Color::srgb(0.22, 0.48, 0.56);
const SPEND_FLASH_BG: Color = Color::srgb(0.55, 0.46, 0.18);
const SPEND_FLASH_BORDER: Color = Color::srgb(1.0, 0.88, 0.45);
const SPEND_DISABLED_BORDER: Color = Color::srgba(0.35, 0.42, 0.48, 0.28);
const SPEND_ENABLED_TEXT: Color = Color::WHITE;
const SPEND_DISABLED_TEXT: Color = Color::srgba(0.55, 0.60, 0.65, 0.45);
const RANK_FLASH_TEXT: Color = Color::srgb(1.0, 0.88, 0.45);
/// Matches the `text_style` color in `ui.rs` so the ranks sit at the same
/// tone as the attribute names.
const RANK_TEXT: Color = Color::srgb(0.78, 0.90, 0.94);

#[derive(Component)]
enum CharacterText {
    Name,
    Progress,
    Background,
    AttributeName(AttributeId),
    AttributeRank(AttributeId),
}

#[derive(Component)]
struct SpendButton(AttributeId);

#[derive(Component)]
struct SpendButtonLabel;

#[derive(Component)]
struct SpendFlash(Timer);

impl SpendFlash {
    fn new() -> Self {
        Self(Timer::from_seconds(
            SPEND_FLASH_DURATION_SECS,
            TimerMode::Once,
        ))
    }
}

#[derive(Component)]
struct AttributeDetails(AttributeId);

pub(crate) fn spawn_character(page: &mut ChildSpawnerCommands) {
    use crate::{
        ui::menu_ui,
        ui::{mono_text_style, text_style},
    };

    page.spawn(menu_ui::scroll_pane(MenuTab::Character, percent(100)))
        .with_children(|pane| {
            pane.spawn((CharacterText::Name, Text::default(), text_style(18.0)));
            pane.spawn((CharacterText::Progress, Text::default(), text_style(18.0)));
            pane.spawn((CharacterText::Background, Text::default(), text_style(18.0)));
            pane.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    width: percent(100),
                    margin: UiRect::top(px(8)),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BorderColor::all(TABLE_BORDER_COLOR),
            ))
            .with_children(|table| {
                for (index, id) in AttributeId::VARIANTS.iter().enumerate() {
                    let bottom_border = if index + 1 < AttributeId::VARIANTS.len() {
                        UiRect::bottom(px(1))
                    } else {
                        UiRect::ZERO
                    };
                    table
                        .spawn((
                            Node {
                                width: percent(100),
                                align_items: AlignItems::Center,
                                column_gap: px(16),
                                padding: UiRect::axes(px(10), px(6)),
                                border: bottom_border,
                                ..default()
                            },
                            BorderColor::all(TABLE_BORDER_COLOR),
                        ))
                        .with_children(|row| {
                            row.spawn((
                                CharacterText::AttributeName(*id),
                                Text::new(id.name()),
                                text_style(15.0),
                                Node {
                                    width: px(ATTRIBUTE_NAME_WIDTH_PX),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                            ))
                            .observe(show_attribute_details)
                            .observe(hide_attribute_details);
                            row.spawn((
                                CharacterText::AttributeRank(*id),
                                Text::default(),
                                mono_text_style(15.0),
                                TextLayout::justify(Justify::Right),
                                Node {
                                    width: px(ATTRIBUTE_RANK_WIDTH_PX),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                            ))
                            .observe(show_attribute_details)
                            .observe(hide_attribute_details);
                            row.spawn((
                                AttributeDetails(*id),
                                Text::new(""),
                                text_style(13.0),
                                Node {
                                    flex_grow: 1.0,
                                    min_width: px(0),
                                    ..default()
                                },
                                Visibility::Hidden,
                                Pickable::IGNORE,
                            ));
                            row.spawn((
                                SpendButton(*id),
                                Node {
                                    min_width: px(SPEND_BUTTON_MIN_SIZE_PX),
                                    min_height: px(SPEND_BUTTON_MIN_SIZE_PX),
                                    padding: UiRect::axes(px(10), px(4)),
                                    border: UiRect::all(px(1)),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                bevy::ui::FocusPolicy::Pass,
                                BackgroundColor(menu_ui::DISABLED),
                                BorderColor::all(SPEND_DISABLED_BORDER),
                            ))
                            .with_child((
                                SpendButtonLabel,
                                Text::new("+"),
                                text_style(20.0),
                                Pickable::IGNORE,
                            ))
                            .observe(spend_click)
                            .observe(show_rank_up_details)
                            .observe(hide_rank_up_details);
                        });
                }
            });
        });
}

fn show_attribute_details(
    over: On<PointerOver>,
    labels: Query<&CharacterText>,
    ranks: Single<&AttributeRanks, With<Player>>,
    mut details: Query<(&AttributeDetails, &mut Text, &mut Visibility)>,
) {
    let Ok(CharacterText::AttributeName(id) | CharacterText::AttributeRank(id)) =
        labels.get(over.entity)
    else {
        return;
    };
    for (detail, mut text, mut visibility) in &mut details {
        if detail.0 == *id {
            text.0 = ranks.effects().describe(*id);
            *visibility = Visibility::Visible;
        }
    }
}

fn hide_attribute_details(
    out: On<PointerOut>,
    labels: Query<&CharacterText>,
    mut details: Query<(&AttributeDetails, &mut Visibility)>,
) {
    let Ok(CharacterText::AttributeName(id) | CharacterText::AttributeRank(id)) =
        labels.get(out.entity)
    else {
        return;
    };
    for (detail, mut visibility) in &mut details {
        if detail.0 == *id {
            *visibility = Visibility::Hidden;
        }
    }
}

fn show_rank_up_details(
    over: On<PointerOver>,
    buttons: Query<&SpendButton>,
    ranks: Single<&AttributeRanks, With<Player>>,
    progress: Single<&CharacterProgress, With<Player>>,
    mut details: Query<(&AttributeDetails, &mut Text, &mut Visibility)>,
) {
    let Ok(button) = buttons.get(over.entity) else {
        return;
    };
    let id = button.0;
    for (detail, mut text, mut visibility) in &mut details {
        if detail.0 == id {
            let rank = ranks.rank(id);
            let enabled = progress.unspent > 0 && rank < MAX_RANK;
            let value = if enabled {
                let mut next = (*ranks).clone();
                next.0[usize::from(id)] += 1;
                format!("Next rank: {}", next.effects().describe(id))
            } else if rank >= MAX_RANK {
                "Maximum rank".to_string()
            } else {
                "No unspent attribute points".to_string()
            };
            text.0 = value;
            *visibility = Visibility::Visible;
        }
    }
}

fn hide_rank_up_details(
    out: On<PointerOut>,
    buttons: Query<&SpendButton>,
    mut details: Query<(&AttributeDetails, &mut Visibility)>,
) {
    let Ok(button) = buttons.get(out.entity) else {
        return;
    };
    for (detail, mut visibility) in &mut details {
        if detail.0 == button.0 {
            *visibility = Visibility::Hidden;
        }
    }
}

fn spend_click(
    click: On<PointerClick>,
    buttons: Query<&SpendButton>,
    player: Single<Entity, (With<Player>, Without<Dead>)>,
    menu: Res<PlayerMenu>,
    mut spends: MessageWriter<SpendAttribute>,
) {
    if click.button == PointerButton::Primary
        && menu.accepts(MenuTab::Character)
        && let Ok(button) = buttons.get(click.entity)
    {
        spends.write(SpendAttribute {
            player: *player,
            id: button.0,
        });
    }
}

fn tick_spend_flash(
    time: Res<Time>,
    mut commands: Commands,
    mut flashes: Query<(Entity, &mut SpendFlash)>,
) {
    for (entity, mut flash) in &mut flashes {
        flash.0.tick(time.delta());
        if flash.0.is_finished() {
            commands.entity(entity).remove::<SpendFlash>();
        }
    }
}

fn refresh_character(
    menu: Res<PlayerMenu>,
    players: Query<
        (
            Ref<AttributeRanks>,
            Ref<CharacterProgress>,
            Ref<Experience>,
            &crate::player::PlayerName,
            Option<&crate::content::BackgroundId>,
        ),
        (With<Player>, Without<Dead>),
    >,
    backgrounds: Option<Res<crate::content::Backgrounds>>,
    mut texts: Query<(&CharacterText, &mut Text)>,
) {
    let Ok((ranks, progress, xp, name, background)) = players.single() else {
        return;
    };
    if !menu.is_on(MenuTab::Character)
        || !(menu.is_changed() || ranks.is_changed() || progress.is_changed() || xp.is_changed())
    {
        return;
    }
    for (label, mut text) in &mut texts {
        let value = match *label {
            CharacterText::Name => name.0.clone(),
            CharacterText::Progress => {
                let experience = Experience::required(progress.level).map_or_else(
                    || "Max level".into(),
                    |required| format!("{} / {required} XP", xp.0),
                );
                format!(
                    "Level {} | {experience} | {} unspent points",
                    progress.level.get(),
                    progress.unspent
                )
            }
            CharacterText::Background => {
                let profession = background
                    .copied()
                    .map(|id| {
                        backgrounds
                            .as_deref()
                            .map(|catalog| catalog.name(id))
                            .unwrap_or(id.key())
                    })
                    .unwrap_or("—");
                format!("Profession: {profession}")
            }
            CharacterText::AttributeName(id) => id.name().to_string(),
            CharacterText::AttributeRank(id) => ranks.rank(id).to_string(),
        };
        text.set_if_neq(Text::new(value));
    }
}

fn style_spend_buttons(
    menu: Res<PlayerMenu>,
    players: Query<(&AttributeRanks, &CharacterProgress), (With<Player>, Without<Dead>)>,
    mut buttons: Query<(
        &SpendButton,
        Option<&PickingInteraction>,
        Option<&SpendFlash>,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut label_texts: Query<&mut TextColor, With<SpendButtonLabel>>,
    mut rank_texts: Query<(&CharacterText, &mut TextColor), Without<SpendButtonLabel>>,
) {
    use crate::ui::menu_ui::{DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED};

    if !menu.is_on(MenuTab::Character) {
        return;
    }
    let Ok((ranks, progress)) = players.single() else {
        return;
    };
    let mut flashing_ranks = [false; AttributeId::VARIANTS.len()];
    for (button, interaction, flash, mut bg_color, mut border_color, children) in &mut buttons {
        let enabled = progress.unspent > 0 && ranks.rank(button.0) < MAX_RANK;
        let flashing = flash.is_some_and(|f| !f.0.is_finished());
        if flashing {
            flashing_ranks[usize::from(button.0)] = true;
        }
        let (bg, border, label_color) = if flashing {
            (SPEND_FLASH_BG, SPEND_FLASH_BORDER, SPEND_ENABLED_TEXT)
        } else if !enabled {
            (DISABLED, SPEND_DISABLED_BORDER, SPEND_DISABLED_TEXT)
        } else {
            match interaction.copied().unwrap_or(PickingInteraction::None) {
                PickingInteraction::Pressed => {
                    (SPEND_PRESSED_BG, MENU_SELECTED_BORDER, SPEND_ENABLED_TEXT)
                }
                PickingInteraction::Hovered => {
                    (SPEND_HOVER_BG, MENU_SELECTED_BORDER, SPEND_ENABLED_TEXT)
                }
                PickingInteraction::None => (SELECTED, MENU_IDLE_BORDER, SPEND_ENABLED_TEXT),
            }
        };
        bg_color.set_if_neq(BackgroundColor(bg));
        border_color.set_if_neq(BorderColor::all(border));
        for child in children {
            if let Ok(mut color) = label_texts.get_mut(*child) {
                color.set_if_neq(TextColor(label_color));
            }
        }
    }
    for (label, mut color) in &mut rank_texts {
        if let CharacterText::AttributeRank(id) = *label {
            let target = if flashing_ranks[usize::from(id)] {
                RANK_FLASH_TEXT
            } else {
                RANK_TEXT
            };
            color.set_if_neq(TextColor(target));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{content::BackgroundId, interaction::pointer_click};
    use bevy::state::app::StatesPlugin;

    /// The Character tab shows the saved profession from the backgrounds catalog.
    #[test]
    fn character_tab_shows_the_chosen_profession() {
        use crate::{content::test_backgrounds, player::PlayerName, ui::menu_ui::PlayerMenu};
        use bevy::ecs::system::RunSystemOnce;

        for (background, expected) in [
            (Some(BackgroundId::Guard), "Profession: Guard"),
            (None, "Profession: —"),
        ] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
                .insert_state(GameState::Playing)
                .insert_resource(test_backgrounds())
                .init_resource::<PlayerMenu>();
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
            let mut player = world.spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                CharacterProgress::default(),
            ));
            if let Some(id) = background {
                player.insert(id);
            }
            world
                .run_system_once(|mut commands: Commands| {
                    commands
                        .spawn(Node::default())
                        .with_children(spawn_character);
                })
                .expect("spawn the Character tab");
            app.update();
            let mut texts = app.world_mut().query::<&Text>();
            let shown: Vec<String> = texts.iter(app.world()).map(|text| text.0.clone()).collect();
            assert!(
                shown.iter().any(|text| text == expected),
                "the Character tab must show {expected}, got {shown:?}"
            );
        }
    }

    #[test]
    fn marksmanship_uses_the_melee_damage_curve() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Marksmanship), DEFAULT_RANK);
        assert_eq!(
            ranks.effects().describe(AttributeId::Marksmanship),
            "100% ranged damage"
        );
        for (rank, percent) in [(1, 91), (10, 100), (50, 140), (100, 190)] {
            let multiplier = RangedDamageMultiplier::for_rank(rank);
            assert_eq!(multiplier.0.percent(), percent);
            assert_eq!(multiplier.scale(100), percent);
            assert_eq!(
                multiplier.scale(7),
                MeleeDamageMultiplier::for_rank(rank).scale(7)
            );
        }
    }

    #[test]
    fn focus_derives_pool_recovery_and_strength() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Focus), DEFAULT_RANK);
        assert_eq!(
            ranks.effects().describe(AttributeId::Focus),
            "100 Uumma, 5.0 Uumma/s, 100% power strength"
        );
        for (rank, pool, recovery, strength) in [
            (1, 64.0, "3.2", 91),
            (10, 100.0, "5.0", 100),
            (100, 460.0, "23.0", 190),
        ] {
            let effects = AttributeRanks::default()
                .with_rank(AttributeId::Focus, rank)
                .effects();
            assert_eq!(effects.uumma, pool);
            assert_eq!(format!("{:.1}", effects.uumma_per_second), recovery);
            assert_eq!(effects.power.percent(), strength);
        }
    }

    #[test]
    fn focus_spends_raise_the_uumma_maximum_without_refilling_the_pool() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 1,
                },
            ))
            .id();
        world
            .get_mut::<Uumma>(player)
            .expect("player pool")
            .set_current(40.0);
        world.write_message(SpendAttribute {
            player,
            id: AttributeId::Focus,
        });
        app.update();
        let world = app.world();
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Focus),
            DEFAULT_RANK + 1
        );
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
    fn charm_derives_price_multiplier_and_accepts_character_tab_spends() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Charm), DEFAULT_RANK);
        assert_eq!(
            ranks.effects().describe(AttributeId::Charm),
            "100% price multiplier"
        );
        for (rank, percent) in [(1, 91), (10, 100), (100, 190)] {
            let multiplier = PriceMultiplier::for_rank(rank);
            assert_eq!(multiplier.percent(), percent);
            assert_eq!(
                AttributeRanks::default()
                    .with_rank(AttributeId::Charm, rank)
                    .effects()
                    .price,
                multiplier
            );
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 1,
                },
            ))
            .id();
        let button = world
            .spawn(SpendButton(AttributeId::Charm))
            .observe(spend_click)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.trigger(pointer_click(button, window, camera));
        app.update();
        let world = app.world();
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Charm),
            DEFAULT_RANK + 1
        );
        assert_eq!(
            world
                .get::<PriceMultiplier>(player)
                .expect("player price multiplier")
                .percent(),
            101
        );
    }

    #[test]
    fn derived_values_match_baselines_and_caps() {
        let baseline = AttributeRanks::default().effects();
        assert_eq!((baseline.health, baseline.health_per_second), (100.0, 10.0));
        assert_eq!(
            (baseline.stamina, baseline.stamina_per_second),
            (100.0, 25.0)
        );
        assert_eq!((baseline.uumma, baseline.uumma_per_second), (100.0, 5.0));
        assert_eq!((baseline.costs.jump, baseline.costs.dodge), (20.0, 25.0));
        assert_eq!(
            (baseline.carry.capacity_hg, baseline.carry.movement_limit_hg),
            (600, 720)
        );
        assert_eq!(baseline.melee.scale(7), 7);
        assert!((baseline.weapon_speed - 1.0).abs() < f32::EPSILON);

        let minimum = AttributeRanks([1; AttributeId::VARIANTS.len()]).effects();
        assert_eq!((minimum.health, minimum.stamina), (64.0, 64.0));
        assert_eq!(
            (minimum.carry.capacity_hg, minimum.carry.movement_limit_hg),
            (510, 610)
        );
        assert_eq!(format!("{:.2}", minimum.costs.jump), "29.42");
        assert_eq!(format!("{:.2}", minimum.costs.dodge), "36.77");

        let maximum = AttributeRanks([MAX_RANK; AttributeId::VARIANTS.len()]).effects();
        assert_eq!((maximum.health, maximum.health_per_second), (460.0, 46.0));
        assert_eq!(
            (maximum.stamina, maximum.stamina_per_second),
            (460.0, 115.0)
        );
        assert_eq!(
            (maximum.carry.capacity_hg, maximum.carry.movement_limit_hg),
            (1500, 1800)
        );
        assert_eq!((maximum.melee.scale(10), maximum.melee.scale(7)), (19, 13));
        assert!((maximum.weapon_speed - 1.9).abs() < 1e-6);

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
    fn level_gains_and_character_clicks_apply_once_without_refilling_health() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world.spawn(Player::default()).id();
        world
            .get_mut::<Health>(player)
            .expect("player has health")
            .set_current(50.0);
        let button = world
            .spawn(SpendButton(AttributeId::Vitality))
            .observe(spend_click)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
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
        for _ in 0..7 {
            world.trigger(pointer_click(button, window, camera));
        }
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<CharacterProgress>(player),
            Some(&CharacterProgress {
                level: Level::new(3).expect("valid test level"),
                unspent: 0
            })
        );
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Vitality),
            16
        );
        let health = world.get::<Health>(player).expect("player has health");
        assert_eq!((health.current(), health.maximum()), (50.0, 124.0));
        assert_eq!(
            world
                .get::<HealthRecovery>(player)
                .expect("player recovery")
                .rate(),
            12.4
        );
    }

    #[test]
    fn leaving_the_character_tab_discards_pending_spends() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Inventory);
        let player = world
            .spawn((
                Player::default(),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 3,
                },
            ))
            .id();
        world.write_message(SpendAttribute {
            player,
            id: AttributeId::Endurance,
        });
        app.update();
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Character);
        app.update();
        assert_eq!(
            app.world()
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Endurance),
            DEFAULT_RANK,
        );
        assert_eq!(
            app.world()
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            3
        );
    }

    #[test]
    fn a_capped_attribute_keeps_the_point_available_for_another_rank() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                AttributeRanks::default().with_rank(AttributeId::Agility, MAX_RANK),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 1,
                },
            ))
            .id();
        world.write_message(SpendAttribute {
            player,
            id: AttributeId::Agility,
        });
        app.update();
        assert_eq!(
            app.world()
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            1
        );
        assert_eq!(
            app.world()
                .get::<MovementCosts>(player)
                .expect("movement costs")
                .dodge,
            0.0
        );
    }

    #[test]
    fn active_tuning_trial_resizes_only_the_player_stamina_pool() {
        use crate::travel::TravelCandidate;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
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

    fn character_ui_test_app(unspent: u32, ranks: AttributeRanks) -> (App, Entity) {
        use crate::{content::test_backgrounds, player::PlayerName};
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(test_backgrounds())
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                ranks,
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent,
                },
            ))
            .id();
        world
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(spawn_character);
            })
            .expect("spawn the Character tab");
        app.update();
        (app, player)
    }

    #[test]
    fn character_tab_renders_attribute_names_and_ranks_in_separate_columns() {
        let ranks = AttributeRanks::default().with_rank(AttributeId::Vitality, 14);
        let (mut app, _) = character_ui_test_app(1, ranks.clone());

        let mut names = app
            .world_mut()
            .query::<(&CharacterText, &Text, &TextLayout)>();
        for id in AttributeId::VARIANTS {
            let name_found = names.iter(app.world()).any(|(label, text, _)| {
                matches!(*label, CharacterText::AttributeName(entry) if entry == *id)
                    && text.0 == id.name()
            });
            assert!(name_found, "missing AttributeName cell for {}", id.name());

            let rank_found = names.iter(app.world()).any(|(label, text, layout)| {
                matches!(*label, CharacterText::AttributeRank(entry) if entry == *id)
                    && text.0 == ranks.rank(*id).to_string()
                    && layout.justify == Justify::Right
            });
            assert!(
                rank_found,
                "missing right-aligned AttributeRank cell for {}",
                id.name()
            );
        }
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
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();

        let starting_ranks = AttributeRanks::default();
        let meal = Meal::eaten(MealEffects {
            health: Some(PoolBonus::Fortify(20)),
            stamina: Some(PoolBonus::Fortify(15)),
            uumma: Some(PoolBonus::Quicken(1.5)),
        });
        let live_progress = CharacterProgress {
            level: Level::new(2).expect("valid test level"),
            unspent: 3,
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
                },
                Meal::default(),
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
}
