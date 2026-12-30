//! Shared runtime state and confirmed-event processing for temporary status effects.
//!
//! Temporary statuses live on the recipient actor (`ActorStatuses`), decoupled from
//! learned perk ranks and from the originating actor. Originating mechanics emit
//! [`ConfirmedStatusEvent`] only after settling costs and consequences; applying
//! a status never emits another hit, cast, or confirmation.
use crate::{
    GameState,
    attributes::PowerStrengthMultiplier,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health},
    content::{
        ActorCapability, ActorKind, ConsumableEffect, ContentId, ItemKind, Items, Powers,
        StatusAttackKind, StatusCombinationPolicy, StatusDefinition, StatusDirection,
        StatusEventCondition, StatusGroupDefinition, StatusQuantity, StatusReapplicationPolicy,
        StatusRecipient, StatusStrength, StatusTriggerEvent, StatusUnit, Statuses,
        weapon_attack_kind,
    },
    dialogue::Dialogue,
    equipment::{Handedness, WeaponKind},
    weapon::{Hand, WeaponAttack},
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Eligibility metadata for an actor that can receive temporary statuses.
/// Kept on the owning entity so players, NPCs, and enemies share one path.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct StatusProfile {
    pub(crate) kind: ActorKind,
    pub(crate) capabilities: BTreeSet<ActorCapability>,
}

impl StatusProfile {
    pub(crate) fn new(
        kind: ActorKind,
        capabilities: impl IntoIterator<Item = ActorCapability>,
    ) -> Self {
        Self {
            kind,
            capabilities: capabilities.into_iter().collect(),
        }
    }

    pub(crate) fn has_capability(&self, capability: ActorCapability) -> bool {
        self.capabilities.contains(&capability)
    }

    /// Why this actor can never carry `definition`, or `None` when it can.
    pub(crate) fn ineligibility(&self, definition: &StatusDefinition) -> Option<StatusRejection> {
        if !definition.eligible_actors.contains(&self.kind) {
            Some(StatusRejection::IneligibleActor)
        } else if !definition
            .required_capabilities
            .iter()
            .all(|&capability| self.has_capability(capability))
        {
            Some(StatusRejection::MissingCapability)
        } else {
            None
        }
    }
}

/// Identifies the origin of a status grant on a recipient.
/// Repeated grants from the same actor, granting capability or item definition,
/// and status effect ID share this identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatusSourceKey {
    pub effect_id: ContentId,
    pub grant_id: ContentId,
    pub source_actor: Entity,
}

/// Unique handle identifying one accepted status instance on a recipient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatusInstanceId(pub(crate) u64);

/// Event identifier supplied by an originating mechanic to reject duplicate delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatusEventId(pub u64);

/// When a status source's cooldown begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CooldownTrigger {
    /// Started immediately when a purely timed status is admitted.
    OnAdmission,
    /// Started when the last use of a limited-use status is committed (#902).
    OnLastUse,
}

/// Outcome of committing a reserved use on an active status instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "outcome fields are asserted by lifecycle tests and read by status presentation in #897"
)]
pub struct UseCommitOutcome {
    /// True when this commit exhausted the instance and removed it.
    pub expired: bool,
    /// True when this commit started the source key's cooldown.
    pub cooldown_started: bool,
}

/// One admitted temporary status instance owned by a recipient actor.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusInstance {
    pub(crate) id: StatusInstanceId,
    pub key: StatusSourceKey,
    pub group_id: ContentId,
    /// Strength snapshotted at admission so source changes or loss cannot mutate it.
    pub(crate) strength: StatusStrength,
    pub remaining_s: Option<f64>,
    pub(crate) duration_s: Option<f64>,
    pub remaining_uses: Option<u32>,
    pub reserved_uses: u32,
    pub(crate) max_uses: Option<u32>,
    pub(crate) cooldown_s: Option<f64>,
    pub(crate) cooldown_trigger: CooldownTrigger,
    pub(crate) accepted_order: u64,
}

impl StatusInstance {
    /// Uses currently unreserved and available to claim for a new action.
    pub fn available_uses(&self) -> Option<u32> {
        self.remaining_uses
            .map(|remaining| remaining.saturating_sub(self.reserved_uses))
    }

    fn view(&self, suppressed: bool) -> StatusInstanceView {
        StatusInstanceView {
            id: self.id,
            key: self.key,
            group_id: self.group_id,
            strength: self.strength,
            remaining_s: self.remaining_s,
            remaining_uses: self.remaining_uses,
            reserved_uses: self.reserved_uses,
            available_uses: self.available_uses(),
            suppressed,
            accepted_order: self.accepted_order,
        }
    }
}

/// Reason a candidate status grant was rejected at admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusRejection {
    DuplicateEvent,
    UnknownEffect,
    UnknownGroup,
    ConditionFailed,
    MissingRecipient,
    DefeatedRecipient,
    IneligibleActor,
    MissingCapability,
    SourceCoolingDown,
    GroupAtCapacity,
}

/// Read-only view of one status instance on an actor.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusInstanceView {
    pub id: StatusInstanceId,
    pub key: StatusSourceKey,
    pub group_id: ContentId,
    pub strength: StatusStrength,
    pub remaining_s: Option<f64>,
    pub remaining_uses: Option<u32>,
    pub reserved_uses: u32,
    pub(crate) available_uses: Option<u32>,
    pub suppressed: bool,
    pub accepted_order: u64,
}

/// Read-only summary of one status group's evaluation for a quantity.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusGroupEvaluation {
    pub(crate) group_id: ContentId,
    pub(crate) unit: StatusUnit,
    pub(crate) direction: StatusDirection,
    pub(crate) combination: StatusCombinationPolicy,
    pub(crate) raw_magnitude: f64,
    pub(crate) clamped_magnitude: f64,
    pub(crate) factor: f64,
    pub(crate) flat_delta: f64,
    pub contributors: Vec<StatusInstanceView>,
    pub suppressed: Vec<StatusInstanceView>,
}

/// Read-only evaluation of all status groups affecting one quantity on an actor.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusQuantityEvaluation {
    pub(crate) quantity: StatusQuantity,
    pub(crate) factor: f64,
    pub(crate) flat_delta: f64,
    pub groups: Vec<StatusGroupEvaluation>,
    pub(crate) contributors: Vec<StatusInstanceView>,
    pub(crate) cooldowns: Vec<(StatusSourceKey, f64)>,
}

impl StatusQuantityEvaluation {
    /// Apply this evaluation to a baseline value derived with permanent modifiers.
    #[allow(dead_code, reason = "consumed by Power cost evaluation in #902")]
    pub(crate) fn apply_to(&self, baseline: f64) -> f64 {
        baseline * self.factor + self.flat_delta
    }
}

/// Which live instances a quantity evaluation may consider.
#[derive(Clone, Copy)]
enum QuantityFilter<'a> {
    /// Every live instance.
    All,
    /// Contributors selected over every live instance, minus those with no
    /// unreserved use left; suppressed entries never promote.
    Available,
    /// Only the named instances.
    Among(&'a [StatusInstanceId]),
}

/// Per-actor component holding active temporary status instances and per-source cooldowns.
#[derive(Component, Clone, Debug, Default)]
pub struct ActorStatuses {
    instances: Vec<StatusInstance>,
    cooldowns: BTreeMap<StatusSourceKey, f64>,
    next_instance_id: u64,
    next_order: u64,
    /// Incremented only when instances or cooldowns are added, refreshed,
    /// replaced, cleared, or expire — never on routine countdown ticks.
    composition_revision: u64,
}

#[allow(
    dead_code,
    reason = "remaining actor status inspection helpers are consumed in #901, #903, and #897"
)]
impl ActorStatuses {
    /// Remove every active status instance, reservation, and cooldown from this actor.
    pub fn clear(&mut self) {
        if !self.is_empty() {
            self.composition_revision = self.composition_revision.wrapping_add(1);
        }
        self.instances.clear();
        self.cooldowns.clear();
    }

    pub(crate) const fn composition_revision(&self) -> u64 {
        self.composition_revision
    }

    pub fn is_empty(&self) -> bool {
        self.instances.is_empty() && self.cooldowns.is_empty()
    }

    /// Remap every [`StatusSourceKey::source_actor`] through `remap` when
    /// reconstructing an Area's actors during transfer rollback.
    pub(crate) fn remap_source_actors(&mut self, mut remap: impl FnMut(Entity) -> Entity) {
        for instance in &mut self.instances {
            instance.key.source_actor = remap(instance.key.source_actor);
        }
        self.cooldowns = std::mem::take(&mut self.cooldowns)
            .into_iter()
            .map(|(mut key, remaining)| {
                key.source_actor = remap(key.source_actor);
                (key, remaining)
            })
            .collect();
    }

    pub fn instances(&self) -> &[StatusInstance] {
        &self.instances
    }

    pub fn instance(&self, id: StatusInstanceId) -> Option<&StatusInstance> {
        self.instances.iter().find(|instance| instance.id == id)
    }

    pub fn cooldown_remaining(&self, key: &StatusSourceKey) -> Option<f64> {
        self.cooldowns.get(key).copied()
    }

    pub fn cooldowns(&self) -> &BTreeMap<StatusSourceKey, f64> {
        &self.cooldowns
    }

    pub fn is_cooling_down(&self, key: &StatusSourceKey) -> bool {
        self.cooldowns
            .get(key)
            .is_some_and(|remaining| *remaining > 0.0)
    }

    /// Advance active durations and cooldowns by `delta_s` in gameplay time.
    /// Expiring an instance or releasing a cooldown never starts a new cooldown.
    pub fn advance(&mut self, delta_s: f64) {
        if delta_s <= 0.0 || !delta_s.is_finite() {
            return;
        }
        let prev_instances = self.instances.len();
        let prev_cooldowns = self.cooldowns.len();
        self.instances
            .retain_mut(|instance| match &mut instance.remaining_s {
                Some(remaining) => {
                    *remaining -= delta_s;
                    *remaining > 0.0
                }
                None => true,
            });
        self.cooldowns.retain(|_, remaining| {
            *remaining -= delta_s;
            *remaining > 0.0
        });
        if self.instances.len() != prev_instances || self.cooldowns.len() != prev_cooldowns {
            self.composition_revision = self.composition_revision.wrapping_add(1);
        }
    }

    /// Admit a validated catalog definition onto this recipient.
    /// Caller must have checked eligibility, conditions, and living state.
    pub fn admit(
        &mut self,
        definition: &StatusDefinition,
        group: &StatusGroupDefinition,
        key: StatusSourceKey,
    ) -> Result<StatusInstanceId, StatusRejection> {
        if self.is_cooling_down(&key) {
            return Err(StatusRejection::SourceCoolingDown);
        }
        let cooldown_trigger = if definition.uses.is_some() {
            CooldownTrigger::OnLastUse
        } else {
            CooldownTrigger::OnAdmission
        };
        let duration_s = definition.duration_s.map(f64::from);
        let cooldown_s = definition.cooldown_s.map(f64::from);

        let id = match group.reapplication {
            StatusReapplicationPolicy::Refresh => {
                if let Some(existing) = self
                    .instances
                    .iter_mut()
                    .find(|inst| inst.group_id == group.id && inst.key == key)
                {
                    existing.remaining_s = duration_s;
                    existing.duration_s = duration_s;
                    existing.remaining_uses = definition.uses;
                    existing.max_uses = definition.uses;
                    existing.cooldown_s = cooldown_s;
                    existing.cooldown_trigger = cooldown_trigger;
                    existing.strength = definition.strength;
                    existing.id
                } else {
                    self.insert_with_capacity_check(definition, group, key, cooldown_trigger)?
                }
            }
            StatusReapplicationPolicy::Replace => {
                self.instances.retain(|inst| inst.group_id != group.id);
                self.push_instance(definition, group, key, cooldown_trigger)
            }
            StatusReapplicationPolicy::Accumulate => {
                self.insert_with_capacity_check(definition, group, key, cooldown_trigger)?
            }
        };

        if cooldown_trigger == CooldownTrigger::OnAdmission
            && let Some(cooldown) = cooldown_s
        {
            self.cooldowns.insert(key, cooldown);
        }
        self.composition_revision = self.composition_revision.wrapping_add(1);
        Ok(id)
    }

    fn insert_with_capacity_check(
        &mut self,
        definition: &StatusDefinition,
        group: &StatusGroupDefinition,
        key: StatusSourceKey,
        cooldown_trigger: CooldownTrigger,
    ) -> Result<StatusInstanceId, StatusRejection> {
        let count = self
            .instances
            .iter()
            .filter(|inst| inst.group_id == group.id)
            .count();
        let limit = usize::try_from(group.max_instances)
            .expect("validated group max_instances fits in usize");
        if count >= limit {
            return Err(StatusRejection::GroupAtCapacity);
        }
        Ok(self.push_instance(definition, group, key, cooldown_trigger))
    }

    fn push_instance(
        &mut self,
        definition: &StatusDefinition,
        group: &StatusGroupDefinition,
        key: StatusSourceKey,
        cooldown_trigger: CooldownTrigger,
    ) -> StatusInstanceId {
        self.next_instance_id += 1;
        self.next_order += 1;
        let id = StatusInstanceId(self.next_instance_id);
        let duration_s = definition.duration_s.map(f64::from);
        let cooldown_s = definition.cooldown_s.map(f64::from);
        self.instances.push(StatusInstance {
            id,
            key,
            group_id: group.id,
            strength: definition.strength,
            remaining_s: duration_s,
            duration_s,
            remaining_uses: definition.uses,
            reserved_uses: 0,
            max_uses: definition.uses,
            cooldown_s,
            cooldown_trigger,
            accepted_order: self.next_order,
        });
        id
    }

    /// Reserve one unreserved use on an active limited-use instance.
    pub fn reserve_use(&mut self, id: StatusInstanceId) -> bool {
        let Some(instance) = self.instances.iter_mut().find(|inst| inst.id == id) else {
            return false;
        };
        if instance.available_uses().is_some_and(|avail| avail > 0) {
            instance.reserved_uses += 1;
            true
        } else {
            false
        }
    }

    /// Release one previously reserved use on a still-live instance.
    /// Does nothing if the instance expired or was replaced.
    pub(crate) fn release_reservation(&mut self, id: StatusInstanceId) -> bool {
        let Some(instance) = self.instances.iter_mut().find(|inst| inst.id == id) else {
            return false;
        };
        if instance.reserved_uses == 0 {
            return false;
        }
        instance.reserved_uses -= 1;
        true
    }

    /// Commit one previously reserved use on a still-live instance.
    /// Removes the instance and starts an `OnLastUse` cooldown when the last use is spent.
    pub fn commit_reserved_use(&mut self, id: StatusInstanceId) -> Option<UseCommitOutcome> {
        let index = self.instances.iter().position(|inst| inst.id == id)?;
        let instance = &mut self.instances[index];
        if instance.reserved_uses == 0 {
            return None;
        }
        let remaining = instance.remaining_uses?;
        instance.reserved_uses -= 1;
        let next_remaining = remaining.saturating_sub(1);
        instance.remaining_uses = Some(next_remaining);
        if next_remaining > 0 {
            return Some(UseCommitOutcome {
                expired: false,
                cooldown_started: false,
            });
        }
        let removed = self.instances.remove(index);
        self.composition_revision = self.composition_revision.wrapping_add(1);
        let cooldown_started = if removed.cooldown_trigger == CooldownTrigger::OnLastUse
            && let Some(cooldown) = removed.cooldown_s
        {
            self.cooldowns.insert(removed.key, cooldown);
            true
        } else {
            false
        };
        Some(UseCommitOutcome {
            expired: true,
            cooldown_started,
        })
    }

    /// Reserve one use on each named limited-use instance, together.
    ///
    /// All-or-nothing: when any named instance is missing or has too few
    /// unreserved uses left, nothing is reserved and `false` is returned, so
    /// an overlapping request can neither reuse a reservation nor leave a
    /// partial hold behind. Duplicate IDs count as that many uses.
    pub(crate) fn reserve_uses(&mut self, ids: &[StatusInstanceId]) -> bool {
        let mut needed: BTreeMap<StatusInstanceId, u32> = BTreeMap::new();
        for &id in ids {
            let count = needed.entry(id).or_default();
            *count = count.saturating_add(1);
        }
        for (&id, &count) in &needed {
            let Some(instance) = self.instance(id) else {
                return false;
            };
            if instance
                .available_uses()
                .is_none_or(|available| available < count)
            {
                return false;
            }
        }
        for &id in ids {
            let reserved = self.reserve_use(id);
            debug_assert!(reserved, "batch reservation was validated above");
        }
        true
    }

    /// Release one reservation on each named instance that is still live.
    ///
    /// Expired or replaced instance IDs release nothing: a cancelling
    /// action can never hand a use back to, or take one from, a successor
    /// instance under a different ID. Returns how many were released.
    pub(crate) fn release_reservations(&mut self, ids: &[StatusInstanceId]) -> usize {
        ids.iter()
            .filter(|&&id| self.release_reservation(id))
            .count()
    }

    /// Commit one reserved use on each named instance that is still live.
    ///
    /// Instances that expired or were replaced mid-action are skipped, so a
    /// successor under a new ID is never debited for an action quoted
    /// against its predecessor. Returns one outcome per committed use, in
    /// the order the IDs were given.
    pub(crate) fn commit_reserved_uses(
        &mut self,
        ids: &[StatusInstanceId],
    ) -> Vec<UseCommitOutcome> {
        ids.iter()
            .filter_map(|&id| self.commit_reserved_use(id))
            .collect()
    }

    /// Combined movement-speed adjustment `(factor, flat_delta)` from
    /// active instances, or neutral when idle.
    pub fn movement_adjustment(&self, catalog: &Statuses) -> (f64, f64) {
        self.quantity_adjustment(catalog, StatusQuantity::MovementSpeed)
    }

    /// Combined `(factor, flat_delta)` that active instances apply to
    /// `quantity`, or neutral when idle. Allocation-free so per-tick
    /// queries stay off the allocator; the result depends only on
    /// clamped magnitudes, never on contributor views.
    pub(crate) fn quantity_adjustment(
        &self,
        catalog: &Statuses,
        quantity: StatusQuantity,
    ) -> (f64, f64) {
        let mut factor = 1.0_f64;
        let mut flat_delta = 0.0_f64;
        for group in &catalog.groups {
            if group.quantity != quantity
                || !self
                    .instances
                    .iter()
                    .any(|instance| instance.group_id == group.id)
            {
                continue;
            }
            let raw = group_raw_magnitude(
                group,
                self.instances
                    .iter()
                    .filter(|instance| instance.group_id == group.id)
                    .map(|instance| instance.strength.amount),
            );
            let clamped = clamp_magnitude(raw, group.min_magnitude, group.max_magnitude);
            let (value, flat) = group_factor(group, clamped);
            factor *= value;
            flat_delta += flat;
        }
        (factor, flat_delta)
    }

    /// Read-only evaluation of all active instances affecting `quantity`.
    pub fn evaluate_quantity(
        &self,
        catalog: &Statuses,
        quantity: StatusQuantity,
    ) -> StatusQuantityEvaluation {
        self.evaluate_quantity_filtered(catalog, quantity, QuantityFilter::All)
    }

    /// Read-only evaluation for a new action, considering only uses it could
    /// still claim.
    ///
    /// Selection runs over every live instance first, so suppressed and
    /// cap-pruned entries stay out of the result; a contributor whose uses
    /// are all reserved is then dropped without promoting a runner-up to
    /// pay in its place. Groups left with no available contributor are
    /// omitted entirely.
    pub(crate) fn evaluate_quantity_available(
        &self,
        catalog: &Statuses,
        quantity: StatusQuantity,
    ) -> StatusQuantityEvaluation {
        self.evaluate_quantity_filtered(catalog, quantity, QuantityFilter::Available)
    }

    /// Read-only evaluation considering only the named instances.
    ///
    /// This is the pruning probe behind a mechanic's quote: removing one
    /// candidate contributor and re-evaluating the rest shows whether the
    /// final bounded value would change. Suppressed determination runs
    /// within the named set alone.
    pub(crate) fn evaluate_quantity_among(
        &self,
        catalog: &Statuses,
        quantity: StatusQuantity,
        included: &[StatusInstanceId],
    ) -> StatusQuantityEvaluation {
        self.evaluate_quantity_filtered(catalog, quantity, QuantityFilter::Among(included))
    }

    fn evaluate_quantity_filtered(
        &self,
        catalog: &Statuses,
        quantity: StatusQuantity,
        filter: QuantityFilter<'_>,
    ) -> StatusQuantityEvaluation {
        let mut grouped: BTreeMap<ContentId, (&StatusGroupDefinition, Vec<&StatusInstance>)> =
            BTreeMap::new();
        for instance in &self.instances {
            if let QuantityFilter::Among(included) = filter
                && !included.contains(&instance.id)
            {
                continue;
            }
            let Some(group) = catalog.group(instance.group_id) else {
                continue;
            };
            if group.quantity != quantity {
                continue;
            }
            grouped
                .entry(group.id)
                .or_insert_with(|| (group, Vec::new()))
                .1
                .push(instance);
        }

        let mut factor = 1.0_f64;
        let mut flat_delta = 0.0_f64;
        let mut groups = Vec::with_capacity(grouped.len());
        let mut contributors = Vec::new();
        for (_, (group, mut entries)) in grouped {
            entries.sort_by_key(|inst| inst.accepted_order);
            let evaluation = match filter {
                QuantityFilter::Available => evaluate_available_group(group, &entries),
                QuantityFilter::All | QuantityFilter::Among(_) => {
                    Some(evaluate_group(group, &entries))
                }
            };
            let Some(evaluation) = evaluation else {
                continue;
            };
            factor *= evaluation.factor;
            flat_delta += evaluation.flat_delta;
            contributors.extend(evaluation.contributors.iter().cloned());
            groups.push(evaluation);
        }

        let cooldowns = self
            .cooldowns
            .iter()
            .map(|(&key, &remaining)| (key, remaining))
            .collect();

        StatusQuantityEvaluation {
            quantity,
            factor,
            flat_delta,
            groups,
            contributors,
            cooldowns,
        }
    }
}

fn group_raw_magnitude(group: &StatusGroupDefinition, amounts: impl Iterator<Item = f32>) -> f64 {
    match group.combination {
        StatusCombinationPolicy::Additive => amounts.map(f64::from).sum(),
        StatusCombinationPolicy::Multiplicative => {
            let mut product = 1.0_f64;
            for amount in amounts {
                let fraction = f64::from(amount) / 100.0;
                let individual = match group.direction {
                    StatusDirection::Increase => 1.0 + fraction,
                    StatusDirection::Decrease => (1.0 - fraction).max(0.0),
                };
                product *= individual;
            }
            match group.direction {
                StatusDirection::Increase => (product - 1.0) * 100.0,
                StatusDirection::Decrease => (1.0 - product) * 100.0,
            }
        }
        StatusCombinationPolicy::Strongest => amounts.map(f64::from).fold(0.0_f64, f64::max),
    }
}

fn group_factor(group: &StatusGroupDefinition, clamped_magnitude: f64) -> (f64, f64) {
    match group.unit {
        StatusUnit::Percent => {
            let fraction = clamped_magnitude / 100.0;
            let value = match group.direction {
                StatusDirection::Increase => 1.0 + fraction,
                StatusDirection::Decrease => (1.0 - fraction).max(0.0),
            };
            (value, 0.0)
        }
        StatusUnit::Flat => {
            let delta = match group.direction {
                StatusDirection::Increase => clamped_magnitude,
                StatusDirection::Decrease => -clamped_magnitude,
            };
            (1.0, delta)
        }
    }
}

fn select_capped_contributors<'a>(
    group: &StatusGroupDefinition,
    ordered_entries: &[&'a StatusInstance],
    target_clamped: f64,
) -> Vec<&'a StatusInstance> {
    const EPSILON: f64 = 1e-12;
    let max_mag = f64::from(group.max_magnitude);
    let mut selected = Vec::new();
    for &inst in ordered_entries {
        selected.push(inst);
        if group_raw_magnitude(group, selected.iter().map(|inst| inst.strength.amount)) + EPSILON
            >= max_mag
        {
            break;
        }
    }
    // Prune redundant candidates in reverse grant order, keeping earlier removals in place.
    let mut index = selected.len();
    while index > 0 {
        index -= 1;
        let removed = selected.remove(index);
        let without = clamp_magnitude(
            group_raw_magnitude(group, selected.iter().map(|inst| inst.strength.amount)),
            group.min_magnitude,
            group.max_magnitude,
        );
        if (without - target_clamped).abs() > EPSILON {
            selected.insert(index, removed);
        }
    }
    selected
}

fn evaluate_group(
    group: &StatusGroupDefinition,
    ordered_entries: &[&StatusInstance],
) -> StatusGroupEvaluation {
    let mut contributors = Vec::new();
    let mut suppressed = Vec::new();

    let raw_magnitude = group_raw_magnitude(
        group,
        ordered_entries.iter().map(|inst| inst.strength.amount),
    );
    let clamped_magnitude =
        clamp_magnitude(raw_magnitude, group.min_magnitude, group.max_magnitude);

    match group.combination {
        StatusCombinationPolicy::Additive | StatusCombinationPolicy::Multiplicative => {
            let selected = select_capped_contributors(group, ordered_entries, clamped_magnitude);
            contributors.extend(selected.into_iter().map(|inst| inst.view(false)));
        }
        StatusCombinationPolicy::Strongest => {
            let mut winner_index = 0usize;
            for (index, inst) in ordered_entries.iter().enumerate().skip(1) {
                // Strictly greater preserves the earliest accepted instance on ties.
                if inst.strength.amount > ordered_entries[winner_index].strength.amount {
                    winner_index = index;
                }
            }
            for (index, inst) in ordered_entries.iter().enumerate() {
                if index == winner_index {
                    contributors.push(inst.view(false));
                } else {
                    suppressed.push(inst.view(true));
                }
            }
        }
    }
    let (factor, flat_delta) = group_factor(group, clamped_magnitude);

    StatusGroupEvaluation {
        group_id: group.id,
        unit: group.unit,
        direction: group.direction,
        combination: group.combination,
        raw_magnitude,
        clamped_magnitude,
        factor,
        flat_delta,
        contributors,
        suppressed,
    }
}

/// Evaluate one group for a new action: select contributors over the full
/// live set, drop the ones with no unreserved use, and recompute the group
/// result from the survivors alone. Suppressed entries from the full
/// selection are carried over for display but never promoted. `None` when
/// no contributor remains available.
fn evaluate_available_group(
    group: &StatusGroupDefinition,
    ordered_entries: &[&StatusInstance],
) -> Option<StatusGroupEvaluation> {
    let full = evaluate_group(group, ordered_entries);
    let selected_ids: Vec<StatusInstanceId> = full
        .contributors
        .iter()
        .filter(|view| view.available_uses != Some(0))
        .map(|view| view.id)
        .collect();
    if selected_ids.is_empty() {
        return None;
    }
    let selected: Vec<&StatusInstance> = ordered_entries
        .iter()
        .filter(|inst| selected_ids.contains(&inst.id))
        .copied()
        .collect();
    let mut evaluation = evaluate_group(group, &selected);
    evaluation.suppressed = full.suppressed;
    Some(evaluation)
}

fn clamp_magnitude(raw: f64, min: Option<f32>, max: f32) -> f64 {
    let clamped_max = raw.min(f64::from(max));
    match min {
        Some(min) => clamped_max.max(f64::from(min)),
        None => clamped_max.max(0.0),
    }
}

/// Facts captured from a confirmed gameplay event when evaluating status triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmedEventFacts {
    Hit {
        attack_kind: StatusAttackKind,
        weapon_handedness: Handedness,
        weapon_kind: WeaponKind,
    },
    PowerHit {
        power_id: ContentId,
    },
    ConsumableHit {
        item: ItemKind,
    },
    Cast {
        power_id: ContentId,
        /// The caster's Power strength when the cast completed.
        strength: PowerStrengthMultiplier,
    },
}

impl ConfirmedEventFacts {
    /// The Power strength that scales a cast's grant.
    /// Statuses granted by hits keep their authored strength.
    fn grant_scale(&self) -> Option<PowerStrengthMultiplier> {
        match *self {
            Self::Cast { strength, .. } => Some(strength),
            Self::Hit { .. } | Self::PowerHit { .. } | Self::ConsumableHit { .. } => None,
        }
    }
}

/// A paid Power cast that grants its caster `status`.
///
/// This is an event rather than a queued [`ConfirmedStatusEvent`]:
/// a cast can complete on the frame a menu opens,
/// and a message left unread while paused would expire after the caster paid.
#[derive(Event, Clone, Copy, Debug)]
pub(crate) struct ConfirmedStatusCast {
    pub(crate) caster: Entity,
    pub(crate) power: ContentId,
    pub(crate) status: ContentId,
    pub(crate) strength: PowerStrengthMultiplier,
}

/// Candidate status grant supplied alongside a confirmed event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusGrantCandidate {
    pub effect_id: ContentId,
    pub grant_id: ContentId,
}

/// Confirmed gameplay event processed by the shared status system.
/// Processing this event never emits another hit, cast, or confirmation.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedStatusEvent {
    pub event_id: Option<StatusEventId>,
    pub source_actor: Entity,
    pub target_actor: Option<Entity>,
    pub facts: ConfirmedEventFacts,
    pub candidates: Vec<StatusGrantCandidate>,
}

/// Tracks processed event IDs so duplicate deliveries never grant twice.
#[derive(Resource, Default, Debug)]
pub struct StatusEventLog {
    seen: BTreeSet<StatusEventId>,
}

impl StatusEventLog {
    pub fn record_if_new(&mut self, event_id: Option<StatusEventId>) -> bool {
        match event_id {
            Some(id) => self.seen.insert(id),
            None => true,
        }
    }

    pub fn clear(&mut self) {
        self.seen.clear();
    }
}

/// Outcome of processing one candidate in a confirmed status event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusApplicationOutcome {
    Admitted {
        recipient: Entity,
        instance_id: StatusInstanceId,
        key: StatusSourceKey,
    },
    Rejected {
        key: StatusSourceKey,
        reason: StatusRejection,
    },
}

/// `definition` with its strength multiplied by the granting caster's Power strength.
pub(crate) fn scaled_by(
    definition: &StatusDefinition,
    multiplier: PowerStrengthMultiplier,
) -> StatusDefinition {
    let mut scaled = definition.clone();
    scaled.strength.amount = multiplier.scale_amount(definition.strength.amount);
    scaled
}

fn event_matches_definition(facts: &ConfirmedEventFacts, definition: &StatusDefinition) -> bool {
    let trigger_matches = matches!(
        (facts, definition.trigger),
        (
            ConfirmedEventFacts::Hit { .. },
            StatusTriggerEvent::ConfirmedHit
        ) | (
            ConfirmedEventFacts::PowerHit { .. },
            StatusTriggerEvent::ConfirmedPowerHit
        ) | (
            ConfirmedEventFacts::ConsumableHit { .. },
            StatusTriggerEvent::ConfirmedConsumableHit
        ) | (
            ConfirmedEventFacts::Cast { .. },
            StatusTriggerEvent::ConfirmedCast
        )
    );
    if !trigger_matches {
        return false;
    }
    definition
        .conditions
        .iter()
        .all(|condition| match (facts, *condition) {
            (
                ConfirmedEventFacts::Hit { attack_kind, .. },
                StatusEventCondition::AttackKind(required),
            ) => *attack_kind == required,
            (
                ConfirmedEventFacts::Hit {
                    weapon_handedness, ..
                },
                StatusEventCondition::WeaponHandedness(required),
            ) => *weapon_handedness == required,
            (
                ConfirmedEventFacts::Hit { weapon_kind, .. },
                StatusEventCondition::WeaponKind(required),
            ) => *weapon_kind == required,
            (
                ConfirmedEventFacts::Cast { power_id, .. }
                | ConfirmedEventFacts::PowerHit { power_id },
                StatusEventCondition::Power(required),
            ) => *power_id == required,
            _ => false,
        })
}

/// Schedule sets for shared temporary status effect systems.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusSystems {
    /// Advance durations and cooldowns in active gameplay time before new actions.
    Advance,
    /// Clear defeated actors and apply confirmed status events after consequences settle.
    Apply,
}

/// Registers shared per-actor status state, timers, and confirmed-event processing.
pub struct StatusesPlugin;

impl Plugin for StatusesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StatusEventLog>()
            .add_message::<ConfirmedStatusEvent>()
            .add_observer(grant_cast_status)
            .add_systems(
                FixedUpdate,
                (regenerate_health, advance_statuses)
                    .chain()
                    .in_set(StatusSystems::Advance)
                    .before(crate::enemy::move_ground_enemies)
                    .before(crate::npc_flight::move_fleeing_actors)
                    .run_if(in_state(GameState::Playing))
                    .run_if(|dialogue: Res<Dialogue>| !dialogue.is_open()),
            )
            .add_systems(
                Update,
                (
                    route_confirmed_hits,
                    clear_defeated_actor_statuses,
                    process_confirmed_status_events,
                )
                    .chain()
                    .in_set(StatusSystems::Apply)
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

/// Heal actors under a heal-over-time status on the same clock that expires it.
/// Unlike passive recovery, a hit does not make this wait.
fn regenerate_health(
    time: Res<Time<Fixed>>,
    catalog: Option<Res<Statuses>>,
    mut actors: Query<(&mut Health, &ActorStatuses), Without<Dead>>,
) {
    let Some(catalog) = catalog else {
        return;
    };
    for (mut health, statuses) in &mut actors {
        if statuses.instances().is_empty() || health.defeated() || health.is_full() {
            continue;
        }
        let (_, per_second) =
            statuses.quantity_adjustment(&catalog, StatusQuantity::HealthRegeneration);
        if per_second > 0.0 {
            health.recover(per_second * time.delta_secs_f64());
        }
    }
}

fn advance_statuses(time: Res<Time<Fixed>>, mut actors: Query<&mut ActorStatuses, Without<Dead>>) {
    let delta_s = time.delta_secs_f64();
    if delta_s <= 0.0 {
        return;
    }
    for mut statuses in &mut actors {
        // Avoid DerefMut on actors with nothing time-driven to advance (no
        // timed instances and no cooldowns, e.g. a uses-only charge) so
        // Changed<ActorStatuses> stays quiet between real status changes.
        if statuses.cooldowns().is_empty()
            && statuses
                .instances()
                .iter()
                .all(|instance| instance.remaining_s.is_none())
        {
            continue;
        }
        statuses.advance(delta_s);
    }
}

fn clear_defeated_actor_statuses(
    mut defeats: MessageReader<ActorDefeated>,
    mut actors: Query<&mut ActorStatuses>,
    dead: Query<Entity, Added<Dead>>,
) {
    for defeated in defeats.read() {
        if let Ok(mut statuses) = actors.get_mut(defeated.0) {
            statuses.clear();
        }
    }
    for entity in &dead {
        if let Ok(mut statuses) = actors.get_mut(entity) {
            statuses.clear();
        }
    }
}

/// Facts of the swing behind a confirmed hit, taken from the attacker's
/// in-progress swings: the swing that produced the hit, captured when it
/// began. A hit with no weapon swing (projectile, bite, fist)
/// carries no facts and routes nothing, so later equipment changes
/// cannot alter a grant. Full per-hand provenance for perk triggers
/// is #804.
fn confirmed_hit_facts(attacks: Option<&WeaponAttack>) -> Option<(ItemKind, ConfirmedEventFacts)> {
    let attacks = attacks?;
    for hand in [Hand::Main, Hand::Off] {
        let Some(swing) = attacks.current(hand) else {
            continue;
        };
        let (Some(item), Some(weapon_kind)) = (swing.item(), swing.weapon()) else {
            continue;
        };
        return Some((
            item,
            ConfirmedEventFacts::Hit {
                attack_kind: weapon_attack_kind(weapon_kind),
                weapon_handedness: weapon_kind.handedness(),
                weapon_kind,
            },
        ));
    }
    None
}

/// Route confirmed hits into the shared trigger path as movement slows to
/// the victim, keeping the original attacker as the granting source.
/// Runs after combat resolution settles consequences. Only
/// movement-speed statuses route here; perk-specific triggers (#804)
/// carry their own provenance and later actions see grants immediately.
/// A Power's hit grants only the status that Power names, whatever weapon
/// its caster happens to be swinging when it lands.
fn route_confirmed_hits(
    catalog: Option<Res<Statuses>>,
    powers: Option<Res<Powers>>,
    items: Option<Res<Items>>,
    attacks: Query<&WeaponAttack>,
    mut hits: MessageReader<ConfirmedHit>,
    mut events: MessageWriter<ConfirmedStatusEvent>,
) {
    let Some(catalog) = catalog else {
        hits.read().for_each(drop);
        return;
    };
    for hit in hits.read() {
        if let Some(power_id) = hit.power {
            let status = powers
                .as_ref()
                .and_then(|powers| powers.get(power_id).ok())
                .and_then(|power| power.targeting.on_hit_status());
            if let Some(effect_id) = status {
                events.write(ConfirmedStatusEvent {
                    event_id: None,
                    source_actor: hit.source,
                    target_actor: Some(hit.target),
                    facts: ConfirmedEventFacts::PowerHit { power_id },
                    candidates: vec![StatusGrantCandidate {
                        effect_id,
                        grant_id: power_id,
                    }],
                });
            }
            continue;
        }
        if let Some(item) = hit.consumable {
            let status = items
                .as_ref()
                .filter(|items| items.require(item).is_ok())
                .and_then(|items| match items[item].consumable_effect() {
                    Some(ConsumableEffect::ThrownBomb { on_hit_status, .. }) => on_hit_status,
                    _ => None,
                });
            if let Some(effect_id) = status {
                events.write(ConfirmedStatusEvent {
                    event_id: None,
                    source_actor: hit.source,
                    target_actor: Some(hit.target),
                    facts: ConfirmedEventFacts::ConsumableHit { item },
                    candidates: vec![StatusGrantCandidate {
                        effect_id,
                        grant_id: item.id(),
                    }],
                });
            }
            continue;
        }
        if hit.source == hit.target {
            continue;
        }
        let Some((item, facts)) = confirmed_hit_facts(attacks.get(hit.source).ok()) else {
            continue;
        };
        let candidates: Vec<StatusGrantCandidate> = catalog
            .statuses
            .iter()
            .filter(|definition| definition.trigger == StatusTriggerEvent::ConfirmedHit)
            .filter(|definition| {
                catalog
                    .group(definition.group)
                    .is_some_and(|group| group.quantity == StatusQuantity::MovementSpeed)
            })
            .map(|definition| StatusGrantCandidate {
                effect_id: definition.id,
                // The item definition behind the swing, not just its kind,
                // distinguishes grants sharing one actor and effect.
                grant_id: item.id(),
            })
            .collect();
        if candidates.is_empty() {
            continue;
        }
        events.write(ConfirmedStatusEvent {
            event_id: None,
            source_actor: hit.source,
            target_actor: Some(hit.target),
            facts,
            candidates,
        });
    }
}

fn grant_cast_status(
    cast: On<ConfirmedStatusCast>,
    catalog: Option<Res<Statuses>>,
    mut event_log: ResMut<StatusEventLog>,
    mut actors: Query<(&StatusProfile, Option<&Dead>, &mut ActorStatuses)>,
) {
    let Some(catalog) = catalog else {
        return;
    };
    apply_confirmed_event(
        &catalog,
        &mut event_log,
        &ConfirmedStatusEvent {
            event_id: None,
            source_actor: cast.caster,
            target_actor: None,
            facts: ConfirmedEventFacts::Cast {
                power_id: cast.power,
                strength: cast.strength,
            },
            candidates: vec![StatusGrantCandidate {
                effect_id: cast.status,
                grant_id: cast.power,
            }],
        },
        &mut actors,
    );
}

fn process_confirmed_status_events(
    catalog: Option<Res<Statuses>>,
    mut event_log: ResMut<StatusEventLog>,
    mut events: MessageReader<ConfirmedStatusEvent>,
    mut actors: Query<(&StatusProfile, Option<&Dead>, &mut ActorStatuses)>,
) {
    let Some(catalog) = catalog else {
        // Consume queued events even while the catalog resource is absent in minimal tests.
        events.read().for_each(drop);
        return;
    };
    for event in events.read() {
        apply_confirmed_event(&catalog, &mut event_log, event, &mut actors);
    }
}

pub(crate) fn apply_confirmed_event(
    catalog: &Statuses,
    event_log: &mut StatusEventLog,
    event: &ConfirmedStatusEvent,
    actors: &mut Query<(&StatusProfile, Option<&Dead>, &mut ActorStatuses)>,
) -> Vec<StatusApplicationOutcome> {
    if !event_log.record_if_new(event.event_id) {
        return event
            .candidates
            .iter()
            .map(|candidate| StatusApplicationOutcome::Rejected {
                key: StatusSourceKey {
                    effect_id: candidate.effect_id,
                    grant_id: candidate.grant_id,
                    source_actor: event.source_actor,
                },
                reason: StatusRejection::DuplicateEvent,
            })
            .collect();
    }

    let mut ordered = event.candidates.clone();
    ordered.sort_by_key(|candidate| (candidate.effect_id, candidate.grant_id));

    let mut outcomes = Vec::with_capacity(ordered.len());
    for candidate in ordered {
        let key = StatusSourceKey {
            effect_id: candidate.effect_id,
            grant_id: candidate.grant_id,
            source_actor: event.source_actor,
        };
        let Some(definition) = catalog.get(candidate.effect_id) else {
            outcomes.push(StatusApplicationOutcome::Rejected {
                key,
                reason: StatusRejection::UnknownEffect,
            });
            continue;
        };
        let Some(group) = catalog.group(definition.group) else {
            outcomes.push(StatusApplicationOutcome::Rejected {
                key,
                reason: StatusRejection::UnknownGroup,
            });
            continue;
        };
        if !event_matches_definition(&event.facts, definition) {
            outcomes.push(StatusApplicationOutcome::Rejected {
                key,
                reason: StatusRejection::ConditionFailed,
            });
            continue;
        }
        let recipient = match definition.recipient {
            StatusRecipient::SourceActor => event.source_actor,
            StatusRecipient::TargetActor => {
                let Some(target) = event.target_actor else {
                    outcomes.push(StatusApplicationOutcome::Rejected {
                        key,
                        reason: StatusRejection::MissingRecipient,
                    });
                    continue;
                };
                target
            }
        };
        let Ok((profile, dead, mut statuses)) = actors.get_mut(recipient) else {
            outcomes.push(StatusApplicationOutcome::Rejected {
                key,
                reason: StatusRejection::MissingRecipient,
            });
            continue;
        };
        if dead.is_some() {
            outcomes.push(StatusApplicationOutcome::Rejected {
                key,
                reason: StatusRejection::DefeatedRecipient,
            });
            continue;
        }
        if let Some(reason) = profile.ineligibility(definition) {
            outcomes.push(StatusApplicationOutcome::Rejected { key, reason });
            continue;
        }
        let scaled = event
            .facts
            .grant_scale()
            .map(|multiplier| scaled_by(definition, multiplier));
        match statuses.admit(scaled.as_ref().unwrap_or(definition), group, key) {
            Ok(instance_id) => outcomes.push(StatusApplicationOutcome::Admitted {
                recipient,
                instance_id,
                key,
            }),
            Err(reason) => outcomes.push(StatusApplicationOutcome::Rejected { key, reason }),
        }
    }
    outcomes
}
