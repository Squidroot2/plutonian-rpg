use super::{Catalog, ContentId, Powers, positive};
use crate::{
    attributes::PowerStrengthMultiplier,
    equipment::{Handedness, WeaponKind},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum percentage reduction allowed before a value would invert below zero.
const MAX_DECREASE_PERCENT: f32 = 100.0;
/// Maximum percentage increase allowed on a single status or group cap.
const MAX_INCREASE_PERCENT: f32 = 1_000.0;
/// Upper bound on concurrent instances in one status group on a single recipient.
const MAX_GROUP_INSTANCES: u32 = 64;

/// The gameplay quantity a status group adjusts.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusQuantity {
    MovementSpeed,
    PowerCost,
    MeleeDamage,
    MeleeReach,
    RangedDamage,
    RangedSpread,
    /// Defense subtracted from each incoming hit, on top of worn gear.
    Defense,
    /// Health restored per second of active gameplay time.
    HealthRegeneration,
}

impl StatusQuantity {
    /// Capability a recipient must support for this quantity to take effect,
    /// or `None` when every living actor can carry it.
    pub(crate) fn required_capability(self) -> Option<ActorCapability> {
        match self {
            Self::MovementSpeed => Some(ActorCapability::Movement),
            Self::PowerCost => Some(ActorCapability::Casting),
            Self::MeleeDamage | Self::MeleeReach => Some(ActorCapability::MeleeAttack),
            Self::RangedDamage | Self::RangedSpread => Some(ActorCapability::RangedAttack),
            Self::Defense | Self::HealthRegeneration => None,
        }
    }

    /// Whether only elapsed time can end an effect on this quantity,
    /// because no action spends its uses.
    fn needs_duration(self) -> bool {
        matches!(self, Self::Defense | Self::HealthRegeneration)
    }
}

/// Direction of change for a status group and its member effects.
/// Increases and reductions live in separate groups so strongest-only
/// selection always has a single ordering.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusDirection {
    Increase,
    Decrease,
}

/// Unit used by a status group's magnitude bounds and member strengths.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusUnit {
    /// Percentage change relative to the baseline value.
    Percent,
    /// Flat delta in the affected quantity's native unit.
    Flat,
}

/// How active instances in one status group combine before clamping to the group cap.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusCombinationPolicy {
    /// Sum signed fractional changes and add to the neutral factor of one.
    Additive,
    /// Multiply individual instance factors.
    Multiplicative,
    /// Keep only the single largest change from neutral, with the earliest
    /// accepted instance winning ties.
    Strongest,
}

/// How a newly admitted grant interacts with existing instances on the recipient.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusReapplicationPolicy {
    /// Reset the matching source's duration and restore its use budget without banking spares.
    Refresh,
    /// Retire every existing instance in the group and install only the new grant.
    Replace,
    /// Admit a separate instance with its own expiry for each accepted grant.
    Accumulate,
}

/// Catalog-defined stacking group for temporary status effects.
/// Each group owns one quantity, unit, direction, combination rule,
/// reapplication rule, instance limit, and magnitude bounds.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StatusGroupDefinition {
    pub id: ContentId,
    pub quantity: StatusQuantity,
    pub direction: StatusDirection,
    pub unit: StatusUnit,
    pub combination: StatusCombinationPolicy,
    pub reapplication: StatusReapplicationPolicy,
    pub max_instances: u32,
    #[serde(default)]
    pub min_magnitude: Option<f32>,
    pub max_magnitude: f32,
}

impl StatusGroupDefinition {
    fn validate(&self) -> Result<(), String> {
        if self.max_instances == 0 || self.max_instances > MAX_GROUP_INSTANCES {
            return Err(format!(
                "status group {} max_instances {} must be within 1..={MAX_GROUP_INSTANCES}",
                self.id, self.max_instances
            ));
        }
        if self.reapplication == StatusReapplicationPolicy::Replace && self.max_instances != 1 {
            return Err(format!(
                "status group {} uses Replace reapplication and must have max_instances of 1, got {}",
                self.id, self.max_instances
            ));
        }
        if self.unit == StatusUnit::Flat
            && self.combination == StatusCombinationPolicy::Multiplicative
        {
            return Err(format!(
                "status group {} cannot combine Flat units with Multiplicative policy",
                self.id
            ));
        }
        // Regeneration has no baseline to scale, and harm belongs to the hit pipeline.
        if self.quantity == StatusQuantity::HealthRegeneration
            && (self.unit, self.direction) != (StatusUnit::Flat, StatusDirection::Increase)
        {
            return Err(format!(
                "status group {} targets HealthRegeneration and must be a Flat Increase",
                self.id
            ));
        }
        validate_magnitude_value(
            &format!("status group {} max_magnitude", self.id),
            self.max_magnitude,
            self.unit,
            self.direction,
        )?;
        if let Some(min) = self.min_magnitude {
            if !min.is_finite() || min < 0.0 {
                return Err(format!(
                    "status group {} min_magnitude {min} must be finite and non-negative",
                    self.id
                ));
            }
            if min > self.max_magnitude {
                return Err(format!(
                    "status group {} min_magnitude {min} exceeds max_magnitude {}",
                    self.id, self.max_magnitude
                ));
            }
        }
        Ok(())
    }
}

/// Confirmed gameplay event that can grant a status effect.
/// Unconfirmed inputs, attempted hits, and previews never trigger statuses.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusTriggerEvent {
    /// A landed weapon hit.
    ConfirmedHit,
    /// A landed hit from a Power that names this status as its on-hit effect.
    ConfirmedPowerHit,
    /// A landed hit from a consumable (such as a thrown bomb) that names this status.
    ConfirmedConsumableHit,
    ConfirmedCast,
}

/// Attack delivery kind checked on confirmed hit triggers.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusAttackKind {
    Melee,
    Ranged,
}

/// Fact that must hold on a confirmed event for a status grant to qualify.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(deny_unknown_fields)]
pub enum StatusEventCondition {
    /// Confirmed hit must come from a melee or ranged attack.
    AttackKind(StatusAttackKind),
    /// Confirmed hit must use a weapon with the named handedness.
    WeaponHandedness(Handedness),
    /// Confirmed hit must use a weapon of the named kind.
    WeaponKind(WeaponKind),
    /// Confirmed cast or Power hit must be for the named Power ID.
    Power(ContentId),
}

/// Which actor participating in a confirmed event receives the status.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatusRecipient {
    /// Actor that initiated the confirmed event (attacker or caster).
    SourceActor,
    /// Actor struck by the confirmed event (hit victim).
    TargetActor,
}

/// Broad actor category checked for recipient eligibility.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActorKind {
    Player,
    Npc,
    Enemy,
}

/// Mechanic capability a recipient must possess to carry a status.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActorCapability {
    Movement,
    Casting,
    MeleeAttack,
    RangedAttack,
}

/// Magnitude, direction, and unit captured when a status instance is granted.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StatusStrength {
    pub direction: StatusDirection,
    pub amount: f32,
    pub unit: StatusUnit,
}

/// One authored temporary status effect definition.
/// Its `id` is the catalog effect ID; runtime source identity (originating actor
/// and granting capability or item) is supplied separately at grant time so the
/// same status definition is reusable with or without a learned perk.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StatusDefinition {
    pub id: ContentId,
    pub name: String,
    pub description: String,
    pub group: ContentId,
    pub trigger: StatusTriggerEvent,
    #[serde(default)]
    pub conditions: Vec<StatusEventCondition>,
    pub recipient: StatusRecipient,
    pub eligible_actors: Vec<ActorKind>,
    pub required_capabilities: Vec<ActorCapability>,
    pub strength: StatusStrength,
    #[serde(default)]
    pub duration_s: Option<f32>,
    #[serde(default)]
    pub uses: Option<u32>,
    #[serde(default)]
    pub cooldown_s: Option<f32>,
}

impl StatusDefinition {
    fn validate(
        &self,
        groups: &BTreeMap<ContentId, &StatusGroupDefinition>,
        powers: &Powers,
    ) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("name must not be empty".into());
        }
        if self.description.trim().is_empty() {
            return Err("description must not be empty".into());
        }
        let Some(group) = groups.get(&self.group) else {
            return Err(format!(
                "field group: references unknown status group {}",
                self.group
            ));
        };
        self.validate_strength(group)?;
        self.validate_trigger(powers)?;
        self.validate_eligibility(group)?;
        if group.quantity.needs_duration() && self.duration_s.is_none() {
            return Err(format!(
                "group {} targets {:?}, so duration_s is required",
                group.id, group.quantity
            ));
        }
        self.validate_lifetime()
    }

    /// This definition with its strength multiplied by the granting caster's Power strength.
    pub(crate) fn scaled_by(&self, multiplier: PowerStrengthMultiplier) -> Self {
        let mut scaled = self.clone();
        scaled.strength.amount = multiplier.scale_amount(self.strength.amount);
        scaled
    }

    fn validate_strength(&self, group: &StatusGroupDefinition) -> Result<(), String> {
        if self.strength.unit != group.unit {
            return Err(format!(
                "strength unit {:?} is incompatible with group {} unit {:?}",
                self.strength.unit, group.id, group.unit
            ));
        }
        if self.strength.direction != group.direction {
            return Err(format!(
                "strength direction {:?} is incompatible with group {} direction {:?}",
                self.strength.direction, group.id, group.direction
            ));
        }
        validate_magnitude_value(
            "strength amount",
            self.strength.amount,
            self.strength.unit,
            self.strength.direction,
        )
    }

    fn validate_trigger(&self, powers: &Powers) -> Result<(), String> {
        if self.trigger == StatusTriggerEvent::ConfirmedCast
            && self.recipient == StatusRecipient::TargetActor
        {
            return Err(
                "ConfirmedCast trigger has no hit victim and must target SourceActor".into(),
            );
        }
        validate_event_conditions(self.trigger, &self.conditions, powers)
    }

    fn validate_eligibility(&self, group: &StatusGroupDefinition) -> Result<(), String> {
        if self.eligible_actors.is_empty() {
            return Err("must allow at least one eligible actor kind".into());
        }
        let mut seen_actors = BTreeSet::new();
        for &actor in &self.eligible_actors {
            if !seen_actors.insert(actor) {
                return Err(format!("repeats eligible actor kind {actor:?}"));
            }
        }
        if self.required_capabilities.is_empty() {
            return Err("must require at least one actor capability".into());
        }
        let mut seen_capabilities = BTreeSet::new();
        for &capability in &self.required_capabilities {
            if !seen_capabilities.insert(capability) {
                return Err(format!("repeats required capability {capability:?}"));
            }
        }
        if let Some(needed) = group.quantity.required_capability()
            && !seen_capabilities.contains(&needed)
        {
            return Err(format!(
                "group {} targets {:?}, so required_capabilities must include {:?}",
                group.id, group.quantity, needed
            ));
        }
        Ok(())
    }

    fn validate_lifetime(&self) -> Result<(), String> {
        if self.duration_s.is_none() && self.uses.is_none() {
            return Err("must specify a duration_s, uses limit, or both".into());
        }
        if let Some(duration) = self.duration_s
            && !positive(duration)
        {
            return Err(format!("duration_s {duration} must be finite and positive"));
        }
        if let Some(uses) = self.uses
            && uses == 0
        {
            return Err("uses must be at least 1 when specified".into());
        }
        if let Some(cooldown) = self.cooldown_s
            && !positive(cooldown)
        {
            return Err(format!("cooldown_s {cooldown} must be finite and positive"));
        }
        Ok(())
    }
}

/// Shared temporary status effect catalog authored in `data://statuses/catalog.status.ron`.
#[derive(Asset, TypePath, Resource, Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Statuses {
    pub groups: Vec<StatusGroupDefinition>,
    pub statuses: Vec<StatusDefinition>,
}

impl Catalog for Statuses {
    const PATH: &'static str = "data://statuses/catalog.status.ron";
    const EXTENSION: &'static str = "status.ron";
}

#[allow(
    dead_code,
    reason = "lookup helpers are consumed by runtime status application in #900"
)]
impl Statuses {
    pub fn group(&self, id: ContentId) -> Option<&StatusGroupDefinition> {
        self.groups.iter().find(|group| group.id == id)
    }

    pub fn get(&self, id: ContentId) -> Option<&StatusDefinition> {
        self.statuses.iter().find(|status| status.id == id)
    }

    pub(crate) fn status_ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.statuses.iter().map(|status| status.id)
    }

    /// Index and validate status groups by ID, rejecting duplicates and invalid
    /// bounds or policies.
    pub(crate) fn group_map(&self) -> Result<BTreeMap<ContentId, &StatusGroupDefinition>, String> {
        let mut groups: BTreeMap<ContentId, &StatusGroupDefinition> = BTreeMap::new();
        for group in &self.groups {
            group.validate()?;
            if groups.insert(group.id, group).is_some() {
                return Err(format!("duplicate status group ID {}", group.id));
            }
        }
        Ok(groups)
    }

    pub(crate) fn validate(&self, powers: &Powers) -> Result<(), String> {
        if self.groups.is_empty() {
            return Err(format!(
                "{}: must define at least one status group",
                Self::PATH
            ));
        }
        if self.statuses.is_empty() {
            return Err(format!("{}: must define at least one status", Self::PATH));
        }
        let groups = self
            .group_map()
            .map_err(|error| format!("{}: {error}", Self::PATH))?;
        let mut seen = BTreeSet::new();
        for status in &self.statuses {
            if !seen.insert(status.id) {
                return Err(format!(
                    "{} entry {}: duplicate status ID",
                    Self::PATH,
                    status.id
                ));
            }
            status
                .validate(&groups, powers)
                .map_err(|error| format!("{} entry {}: {error}", Self::PATH, status.id))?;
        }
        Ok(())
    }
}

fn validate_magnitude_value(
    label: &str,
    value: f32,
    unit: StatusUnit,
    direction: StatusDirection,
) -> Result<(), String> {
    if !positive(value) {
        return Err(format!("{label} {value} must be finite and positive"));
    }
    if unit == StatusUnit::Percent {
        let ceiling = match direction {
            StatusDirection::Decrease => MAX_DECREASE_PERCENT,
            StatusDirection::Increase => MAX_INCREASE_PERCENT,
        };
        if value > ceiling {
            return Err(format!(
                "{label} {value}% exceeds the {direction:?} limit of {ceiling}%"
            ));
        }
    }
    Ok(())
}

pub(crate) fn weapon_attack_kind(kind: WeaponKind) -> StatusAttackKind {
    match kind {
        WeaponKind::Spear | WeaponKind::Staff | WeaponKind::Shortsword => StatusAttackKind::Melee,
        WeaponKind::Musket | WeaponKind::Pistol => StatusAttackKind::Ranged,
    }
}

fn validate_event_conditions(
    trigger: StatusTriggerEvent,
    conditions: &[StatusEventCondition],
    powers: &Powers,
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let mut attack_kind: Option<StatusAttackKind> = None;
    let mut handedness: Option<Handedness> = None;
    let mut weapon_kind: Option<WeaponKind> = None;
    let mut power_id: Option<ContentId> = None;
    for (index, &condition) in conditions.iter().enumerate() {
        if !seen.insert(condition) {
            return Err(format!("repeats trigger condition {condition:?}"));
        }
        match condition {
            StatusEventCondition::AttackKind(value) => {
                if trigger != StatusTriggerEvent::ConfirmedHit {
                    return Err(format!(
                        "condition {condition:?} is only valid on ConfirmedHit triggers"
                    ));
                }
                if let Some(existing) = attack_kind {
                    return Err(format!(
                        "mixes conflicting attack kind conditions {existing:?} and {value:?}"
                    ));
                }
                attack_kind = Some(value);
            }
            StatusEventCondition::WeaponHandedness(value) => {
                if trigger != StatusTriggerEvent::ConfirmedHit {
                    return Err(format!(
                        "condition {condition:?} is only valid on ConfirmedHit triggers"
                    ));
                }
                if let Some(existing) = handedness {
                    return Err(format!(
                        "mixes conflicting weapon handedness conditions {existing:?} and {value:?}"
                    ));
                }
                handedness = Some(value);
            }
            StatusEventCondition::WeaponKind(value) => {
                if trigger != StatusTriggerEvent::ConfirmedHit {
                    return Err(format!(
                        "condition {condition:?} is only valid on ConfirmedHit triggers"
                    ));
                }
                if let Some(existing) = weapon_kind {
                    return Err(format!(
                        "mixes conflicting weapon kind conditions {existing:?} and {value:?}"
                    ));
                }
                weapon_kind = Some(value);
            }
            StatusEventCondition::Power(id) => {
                if !matches!(
                    trigger,
                    StatusTriggerEvent::ConfirmedCast | StatusTriggerEvent::ConfirmedPowerHit
                ) {
                    return Err(format!(
                        "condition {condition:?} is only valid on ConfirmedCast or ConfirmedPowerHit triggers"
                    ));
                }
                if let Some(existing) = power_id {
                    return Err(format!(
                        "mixes conflicting Power conditions {existing} and {id}"
                    ));
                }
                powers.get(id).map_err(|_| {
                    format!("field conditions[{index}]: references unknown Power {id}")
                })?;
                power_id = Some(id);
            }
        }
    }
    if let (Some(required_handedness), Some(kind)) = (handedness, weapon_kind)
        && kind.handedness() != required_handedness
    {
        return Err(format!(
            "mixes conflicting weapon conditions {required_handedness:?} and {kind:?}"
        ));
    }
    if let (Some(required_attack), Some(kind)) = (attack_kind, weapon_kind)
        && weapon_attack_kind(kind) != required_attack
    {
        return Err(format!(
            "mixes conflicting attack kind {required_attack:?} and weapon kind {kind:?}"
        ));
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_statuses() -> &'static Statuses {
    static STATUSES: std::sync::OnceLock<Statuses> = std::sync::OnceLock::new();
    STATUSES.get_or_init(|| {
        let statuses: Statuses =
            ron::from_str(include_str!("../../../../data/statuses/catalog.status.ron"))
                .expect("bundled status catalog parses");
        statuses
            .validate(super::test_powers())
            .expect("bundled status catalog is valid");
        statuses
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_powers;

    fn sample_group(
        id: &str,
        combination: StatusCombinationPolicy,
        reapplication: StatusReapplicationPolicy,
    ) -> StatusGroupDefinition {
        StatusGroupDefinition {
            id: ContentId::new(id),
            quantity: StatusQuantity::MovementSpeed,
            direction: StatusDirection::Decrease,
            unit: StatusUnit::Percent,
            combination,
            reapplication,
            max_instances: if reapplication == StatusReapplicationPolicy::Replace {
                1
            } else {
                2
            },
            min_magnitude: None,
            max_magnitude: 50.0,
        }
    }

    fn sample_status(id: &str, group: &str) -> StatusDefinition {
        StatusDefinition {
            id: ContentId::new(id),
            name: "Sample Status".into(),
            description: "Applies a temporary movement reduction.".into(),
            group: ContentId::new(group),
            trigger: StatusTriggerEvent::ConfirmedHit,
            conditions: vec![StatusEventCondition::AttackKind(StatusAttackKind::Melee)],
            recipient: StatusRecipient::TargetActor,
            eligible_actors: vec![ActorKind::Player, ActorKind::Npc, ActorKind::Enemy],
            required_capabilities: vec![ActorCapability::Movement],
            strength: StatusStrength {
                direction: StatusDirection::Decrease,
                amount: 20.0,
                unit: StatusUnit::Percent,
            },
            duration_s: Some(4.0),
            uses: None,
            cooldown_s: Some(5.0),
        }
    }

    fn single_catalog(group: StatusGroupDefinition, status: StatusDefinition) -> Statuses {
        Statuses {
            groups: vec![group],
            statuses: vec![status],
        }
    }

    #[test]
    fn shipped_status_catalog_defines_reusable_discount_and_slow() {
        let statuses = test_statuses();
        let discount = statuses
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped catalog includes the next-cast discount");
        let discount_group = statuses
            .group(discount.group)
            .expect("discount references a defined group");
        assert_eq!(discount_group.quantity, StatusQuantity::PowerCost);
        assert_eq!(discount_group.direction, StatusDirection::Decrease);
        assert_eq!(discount.recipient, StatusRecipient::SourceActor);
        assert!(discount.uses.is_some());
        assert!(discount.cooldown_s.is_some());

        let slow = statuses
            .get(ContentId::new("timed_movement_slow"))
            .expect("shipped catalog includes the timed movement slow");
        let slow_group = statuses
            .group(slow.group)
            .expect("slow references a defined group");
        assert_eq!(slow_group.quantity, StatusQuantity::MovementSpeed);
        assert_eq!(slow_group.direction, StatusDirection::Decrease);
        assert_eq!(slow.recipient, StatusRecipient::TargetActor);
        assert!(slow.duration_s.is_some());
        assert!(slow.eligible_actors.contains(&ActorKind::Npc));
        assert!(slow.eligible_actors.contains(&ActorKind::Enemy));
    }

    #[test]
    fn valid_catalog_accepts_every_combination_and_reapplication_policy() {
        let combinations = [
            StatusCombinationPolicy::Additive,
            StatusCombinationPolicy::Multiplicative,
            StatusCombinationPolicy::Strongest,
        ];
        let reapplications = [
            StatusReapplicationPolicy::Refresh,
            StatusReapplicationPolicy::Replace,
            StatusReapplicationPolicy::Accumulate,
        ];
        for combination in combinations {
            for reapplication in reapplications {
                let group = sample_group("policy_group", combination, reapplication);
                let status = sample_status("policy_status", "policy_group");
                let catalog = single_catalog(group, status);
                catalog.validate(test_powers()).unwrap_or_else(|error| {
                    panic!(
                        "policy pair ({combination:?}, {reapplication:?}) should validate: {error}"
                    )
                });
            }
        }
    }

    #[test]
    fn valid_catalog_accepts_confirmed_cast_power_condition_and_flat_additive_group() {
        let power_id = test_powers()
            .ids()
            .next()
            .expect("shipped powers catalog has at least one power");
        let mut group = sample_group(
            "flat_power_discount",
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Refresh,
        );
        group.quantity = StatusQuantity::PowerCost;
        group.unit = StatusUnit::Flat;
        group.min_magnitude = Some(1.0);
        group.max_magnitude = 10.0;

        let status = StatusDefinition {
            id: ContentId::new("cast_echo"),
            name: "Cast Echo".into(),
            description: "Discounts the next cast after a confirmed cast.".into(),
            group: group.id,
            trigger: StatusTriggerEvent::ConfirmedCast,
            conditions: vec![StatusEventCondition::Power(power_id)],
            recipient: StatusRecipient::SourceActor,
            eligible_actors: vec![ActorKind::Player],
            required_capabilities: vec![ActorCapability::Casting],
            strength: StatusStrength {
                direction: StatusDirection::Decrease,
                amount: 3.0,
                unit: StatusUnit::Flat,
            },
            duration_s: Some(8.0),
            uses: Some(1),
            cooldown_s: None,
        };
        single_catalog(group, status)
            .validate(test_powers())
            .expect("valid cast-triggered flat additive status validates");
    }

    #[test]
    fn rejects_invalid_group_definitions() {
        let cases: Vec<(&str, fn(&mut StatusGroupDefinition), &str)> = vec![
            (
                "zero capacity",
                |group| group.max_instances = 0,
                "max_instances",
            ),
            (
                "excessive capacity",
                |group| group.max_instances = MAX_GROUP_INSTANCES + 1,
                "max_instances",
            ),
            (
                "replace with capacity above one",
                |group| {
                    group.reapplication = StatusReapplicationPolicy::Replace;
                    group.max_instances = 2;
                },
                "Replace",
            ),
            (
                "flat unit with multiplicative policy",
                |group| {
                    group.unit = StatusUnit::Flat;
                    group.combination = StatusCombinationPolicy::Multiplicative;
                },
                "Multiplicative",
            ),
            (
                "zero max magnitude",
                |group| group.max_magnitude = 0.0,
                "max_magnitude",
            ),
            (
                "non-finite max magnitude",
                |group| group.max_magnitude = f32::NAN,
                "max_magnitude",
            ),
            (
                "infinite max magnitude",
                |group| group.max_magnitude = f32::INFINITY,
                "max_magnitude",
            ),
            (
                "decrease percent cap above 100",
                |group| group.max_magnitude = 120.0,
                "Decrease",
            ),
            (
                "negative min magnitude",
                |group| group.min_magnitude = Some(-1.0),
                "min_magnitude",
            ),
            (
                "non-finite min magnitude",
                |group| group.min_magnitude = Some(f32::INFINITY),
                "min_magnitude",
            ),
            (
                "min magnitude above max magnitude",
                |group| {
                    group.min_magnitude = Some(60.0);
                    group.max_magnitude = 50.0;
                },
                "exceeds max_magnitude",
            ),
            (
                "percent health regeneration",
                |group| {
                    group.quantity = StatusQuantity::HealthRegeneration;
                    group.direction = StatusDirection::Increase;
                },
                "Flat Increase",
            ),
            (
                "draining health regeneration",
                |group| {
                    group.quantity = StatusQuantity::HealthRegeneration;
                    group.unit = StatusUnit::Flat;
                },
                "Flat Increase",
            ),
        ];

        for (name, mutate, expected) in cases {
            let mut group = sample_group(
                "g",
                StatusCombinationPolicy::Additive,
                StatusReapplicationPolicy::Accumulate,
            );
            mutate(&mut group);
            let mut status = sample_status("s", "g");
            status.strength.unit = group.unit;
            let error = single_catalog(group, status)
                .validate(test_powers())
                .expect_err(name);
            assert!(
                error.contains(expected),
                "case {name:?} expected {expected:?} in {error:?}"
            );
        }
    }

    fn assert_invalid_status_cases(cases: &[(&str, fn(&mut StatusDefinition), &str)]) {
        for &(name, mutate, expected) in cases {
            let group = sample_group(
                "g",
                StatusCombinationPolicy::Additive,
                StatusReapplicationPolicy::Accumulate,
            );
            let mut status = sample_status("s", "g");
            mutate(&mut status);
            let error = single_catalog(group, status)
                .validate(test_powers())
                .expect_err(name);
            assert!(
                error.contains(expected),
                "case {name:?} expected {expected:?} in {error:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_status_identity_strength_and_lifetimes() {
        let cases: Vec<(&str, fn(&mut StatusDefinition), &str)> = vec![
            ("empty name", |s| s.name = "  ".into(), "name"),
            (
                "empty description",
                |s| s.description = "".into(),
                "description",
            ),
            (
                "unknown group reference",
                |s| s.group = ContentId::new("missing_group"),
                "missing_group",
            ),
            (
                "incompatible unit",
                |s| s.strength.unit = StatusUnit::Flat,
                "incompatible with group",
            ),
            (
                "incompatible direction",
                |s| s.strength.direction = StatusDirection::Increase,
                "incompatible with group",
            ),
            (
                "zero strength",
                |s| s.strength.amount = 0.0,
                "strength amount",
            ),
            (
                "non-finite strength",
                |s| s.strength.amount = f32::NAN,
                "strength amount",
            ),
            (
                "decrease percent above 100",
                |s| s.strength.amount = 105.0,
                "Decrease",
            ),
            (
                "impossible lifetime without duration or uses",
                |s| {
                    s.duration_s = None;
                    s.uses = None;
                },
                "duration_s",
            ),
            ("zero duration", |s| s.duration_s = Some(0.0), "duration_s"),
            (
                "non-finite duration",
                |s| s.duration_s = Some(f32::INFINITY),
                "duration_s",
            ),
            ("zero uses", |s| s.uses = Some(0), "uses"),
            ("zero cooldown", |s| s.cooldown_s = Some(0.0), "cooldown_s"),
            (
                "non-finite cooldown",
                |s| s.cooldown_s = Some(f32::NEG_INFINITY),
                "cooldown_s",
            ),
        ];
        assert_invalid_status_cases(&cases);
    }

    #[test]
    fn rejects_invalid_status_triggers_and_eligibility() {
        let cases: Vec<(&str, fn(&mut StatusDefinition), &str)> = vec![
            (
                "cast targeting victim",
                |s| {
                    s.trigger = StatusTriggerEvent::ConfirmedCast;
                    s.conditions.clear();
                    s.recipient = StatusRecipient::TargetActor;
                },
                "SourceActor",
            ),
            (
                "power condition on hit trigger",
                |s| {
                    s.conditions = vec![StatusEventCondition::Power(ContentId::new("heal"))];
                },
                "ConfirmedCast",
            ),
            (
                "weapon condition on cast trigger",
                |s| {
                    s.trigger = StatusTriggerEvent::ConfirmedCast;
                    s.recipient = StatusRecipient::SourceActor;
                    s.conditions = vec![StatusEventCondition::WeaponKind(WeaponKind::Staff)];
                },
                "ConfirmedHit",
            ),
            (
                "unknown power reference",
                |s| {
                    s.trigger = StatusTriggerEvent::ConfirmedCast;
                    s.recipient = StatusRecipient::SourceActor;
                    s.conditions =
                        vec![StatusEventCondition::Power(ContentId::new("missing_power"))];
                },
                "missing_power",
            ),
            (
                "duplicate condition",
                |s| {
                    s.conditions = vec![
                        StatusEventCondition::AttackKind(StatusAttackKind::Melee),
                        StatusEventCondition::AttackKind(StatusAttackKind::Melee),
                    ];
                },
                "repeats",
            ),
            (
                "conflicting handedness and weapon kind",
                |s| {
                    s.conditions = vec![
                        StatusEventCondition::WeaponHandedness(Handedness::OneHanded),
                        StatusEventCondition::WeaponKind(WeaponKind::Staff),
                    ];
                },
                "conflicting weapon",
            ),
            (
                "conflicting attack kind and weapon kind",
                |s| {
                    s.conditions = vec![
                        StatusEventCondition::AttackKind(StatusAttackKind::Melee),
                        StatusEventCondition::WeaponKind(WeaponKind::Musket),
                    ];
                },
                "conflicting attack kind",
            ),
            (
                "empty eligible actors",
                |s| s.eligible_actors.clear(),
                "eligible actor",
            ),
            (
                "duplicate eligible actors",
                |s| s.eligible_actors = vec![ActorKind::Player, ActorKind::Player],
                "repeats eligible actor",
            ),
            (
                "missing required capability for quantity",
                |s| s.required_capabilities = vec![ActorCapability::Casting],
                "Movement",
            ),
            (
                "duplicate required capability",
                |s| {
                    s.required_capabilities =
                        vec![ActorCapability::Movement, ActorCapability::Movement]
                },
                "repeats required capability",
            ),
        ];
        assert_invalid_status_cases(&cases);
    }

    #[test]
    fn rejects_a_ward_or_regeneration_that_no_action_could_end() {
        for quantity in [StatusQuantity::Defense, StatusQuantity::HealthRegeneration] {
            let mut group = sample_group(
                "g",
                StatusCombinationPolicy::Strongest,
                StatusReapplicationPolicy::Replace,
            );
            group.quantity = quantity;
            group.unit = StatusUnit::Flat;
            group.direction = StatusDirection::Increase;
            let mut status = sample_status("s", "g");
            status.strength.unit = StatusUnit::Flat;
            status.strength.direction = StatusDirection::Increase;
            single_catalog(group, status.clone())
                .validate(test_powers())
                .expect("a timed status validates");
            status.duration_s = None;
            status.uses = Some(1);
            assert!(
                single_catalog(group, status)
                    .validate(test_powers())
                    .expect_err("uses alone never end it")
                    .contains("duration_s"),
                "{quantity:?}"
            );
        }
    }

    #[test]
    fn rejects_empty_and_duplicate_catalog_entries() {
        let group = sample_group(
            "g",
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
        );
        let status = sample_status("s", "g");

        let no_groups = Statuses {
            groups: Vec::new(),
            statuses: vec![status.clone()],
        };
        assert!(
            no_groups
                .validate(test_powers())
                .expect_err("empty groups must fail")
                .contains("status group")
        );

        let no_statuses = Statuses {
            groups: vec![group],
            statuses: Vec::new(),
        };
        assert!(
            no_statuses
                .validate(test_powers())
                .expect_err("empty statuses must fail")
                .contains("at least one status")
        );

        let duplicate_group = Statuses {
            groups: vec![group, group],
            statuses: vec![status.clone()],
        };
        assert!(
            duplicate_group
                .validate(test_powers())
                .expect_err("duplicate group ID must fail")
                .contains("duplicate status group ID")
        );

        let duplicate_status = Statuses {
            groups: vec![group],
            statuses: vec![status.clone(), status],
        };
        assert!(
            duplicate_status
                .validate(test_powers())
                .expect_err("duplicate status ID must fail")
                .contains("duplicate status ID")
        );
    }
}
