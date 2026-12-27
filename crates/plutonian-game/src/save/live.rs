use super::*;
use crate::{
    combat::{HealthRecovery, LiveHealthRecovery, RestoredCorpse},
    crossing::{
        Caravan, CaravanBody, CrossingGate, SavedCaravan, apply_saved_pose, settled_components,
        village::{Homebound, SavedHomebound},
    },
    enemy::{CorpseDrop, SavedCorpseDrop},
    gullet_moth::{BoundedFlight, CORPSE_GROUND_OFFSET},
    inventory::LoosePickupId,
    sawjaw::{CORPSE_GROUND_OFFSET as SAWJAW_CORPSE_GROUND_OFFSET, SawjawFlight},
};

/// Exact live state of one actor at the moment its Area went absent.
///
/// Health is part of the record because a bed checkpoint deliberately
/// stores living actors at full health instead; the live record keeps the
/// wound so a failed transfer can rebuild the source unchanged.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LiveActor {
    pub(super) position: [f32; 3],
    pub(super) rotation: [f32; 4],
    /// Captured with the rest of the actor transform so restoration
    /// rebuilds it exactly. Appearance scale is not part of it: that lives
    /// on the visual child, derived from the catalog profile at spawn.
    pub(super) scale: [f32; 3],
    pub(super) health: f64,
    pub(super) maximum: f64,
    pub(super) dead: bool,
    pub(super) recovery: Option<LiveHealthRecovery>,
}

impl LiveActor {
    pub(super) fn capture(
        transform: &Transform,
        health: &Health,
        dead: bool,
        recovery: Option<&HealthRecovery>,
    ) -> Self {
        Self {
            position: transform.translation.to_array(),
            rotation: transform.rotation.to_array(),
            scale: transform.scale.to_array(),
            health: health.current(),
            maximum: health.maximum(),
            dead,
            recovery: (!dead)
                .then_some(recovery)
                .flatten()
                .map(HealthRecovery::snapshot),
        }
    }

    fn saved(&self) -> SavedActor {
        SavedActor {
            position: self.position,
            rotation: self.rotation,
            dead: self.dead,
        }
    }
}

/// One encounter's live record, keyed by its stable encounter ID.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LiveEncounter {
    pub(super) actor: LiveActor,
    pub(super) class: EncounterClass,
    pub(super) corpse_loot: Vec<Pickup>,
    pub(super) player_contributed: bool,
    /// The corpse fall in progress at capture, if any. Absent for a
    /// corpse that already settled, which restoration leaves alone.
    pub(super) corpse_drop: Option<SavedCorpseDrop>,
}

/// One named NPC's live record, keyed by its stable NPC ID.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LiveNpc {
    pub(super) actor: LiveActor,
    pub(super) flee: SavedFleeState,
    /// Remaining corpse stacks while the NPC is dead (the innkeeper's
    /// unlooted cellar key and other contents); empty while living.
    pub(super) corpse_loot: Vec<Pickup>,
    pub(super) player_contributed: bool,
    /// Remaining homeward progress for a caravan resident still walking
    /// home when its Area went absent.
    pub(super) homebound: Option<SavedHomebound>,
}

/// Everything needed to rebuild one absent Area from authored content
/// plus this record, without replaying kills, loot rolls, or rewards.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct LiveAreaState {
    pub(super) encounters: BTreeMap<EncounterId, LiveEncounter>,
    /// These records still use checkpoint pose and full-health semantics.
    checkpoint_encounters: BTreeSet<EncounterId>,
    /// NPC records seeded from a checkpoint rather than captured live;
    /// restored living at full health like checkpoint encounters.
    checkpoint_npcs: BTreeSet<NpcId>,
    /// Remaining loose pickup stacks in this Area, keyed by nothing but
    /// their stack, owning Area, and pose: loose pickups have no stable
    /// ID, so identical stacks at one pose stay distinct entries.
    /// Authored pickups are excluded; they rebuild from the placement
    /// catalog and the collected-ID set instead.
    pub(super) pickups: Vec<SavedPickup>,
    pub(super) npcs: BTreeMap<NpcId, LiveNpc>,
    /// Full merchant clones, so a later restock keeps each trader's own
    /// baseline stock and purse.
    pub(super) merchants: BTreeMap<ContentId, Merchant>,
    pub(super) caravan: Option<SavedCaravan>,
    /// Elapsed lift of the Crossing gate, so an opening interrupted by
    /// leaving the Surface resumes instead of snapping fully open.
    pub(super) gate_elapsed: Option<f32>,
}

/// Partially evicted entities inside a resident Area.
///
/// Kept separate from whole-Area `areas` records so whole-Area re-entry
/// snapshots and idempotent `restore_area_records` calls never leak stale
/// entries into a resident Area's checkpoint or sleep merges.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct EvictedArea {
    pub(super) state: LiveAreaState,
    pub(super) merchant_positions: BTreeMap<ContentId, [f32; 3]>,
    pub(super) pickups: BTreeMap<LoosePickupId, SavedPickup>,
    pub(super) unkeyed_pickups: Vec<SavedPickup>,
}

impl EvictedArea {
    fn is_empty(&self) -> bool {
        self.state.encounters.is_empty()
            && self.state.npcs.is_empty()
            && self.state.merchants.is_empty()
            && self.pickups.is_empty()
            && self.unkeyed_pickups.is_empty()
    }
}

/// A loose pickup record with its optional in-run stable identity.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AbsentPickup {
    pub(super) id: Option<LoosePickupId>,
    pub(super) saved: SavedPickup,
}

/// The current run's records for Areas that are not resident.
///
/// This is independent of `RunSave`: the checkpoint governs explicit
/// loads and combat-death rollback, while these records preserve live
/// wounds, disposable corpse loot, and convoy progress across an Area
/// round trip. Starting or loading a run replaces them.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct LiveAreaRecords {
    areas: [LiveAreaState; Area::COUNT],
    evicted: [EvictedArea; Area::COUNT],
    absent: [bool; Area::COUNT],
    next_pickup_id: u64,
}

fn area_index(area: Area) -> usize {
    match area {
        Area::Surface => 0,
        Area::OldRelay => 1,
        Area::WormNest => 2,
        Area::InnCellar => 3,
        Area::ClaraAbbey => 4,
    }
}

impl LiveAreaRecords {
    pub(super) fn state(&self, area: Area) -> &LiveAreaState {
        &self.areas[area_index(area)]
    }

    fn state_mut(&mut self, area: Area) -> &mut LiveAreaState {
        &mut self.areas[area_index(area)]
    }

    pub(super) fn evicted(&self, area: Area) -> &EvictedArea {
        &self.evicted[area_index(area)]
    }

    pub(super) fn evicted_mut(&mut self, area: Area) -> &mut EvictedArea {
        &mut self.evicted[area_index(area)]
    }

    /// Return the authoritative absent record set for `area`: whole-Area
    /// capture when the Area is absent, or partially evicted Cell records
    /// while the Area is resident.
    fn active_absent_state(&self, area: Area) -> &LiveAreaState {
        if self.is_absent(area) {
            self.state(area)
        } else {
            &self.evicted(area).state
        }
    }

    /// Allocate a monotonically increasing in-run identity for a loose pickup.
    pub(crate) fn alloc_pickup_id(&mut self) -> LoosePickupId {
        self.next_pickup_id = self.next_pickup_id.wrapping_add(1);
        LoosePickupId(self.next_pickup_id)
    }

    /// Whether any evicted living actor inside a resident Area still has
    /// missing health or an active recovery delay to tick with gameplay time.
    pub(crate) fn has_evicted_recovery(&self) -> bool {
        Area::VARIANTS.iter().copied().any(|area| {
            if self.is_absent(area) {
                return false;
            }
            let state = &self.evicted(area).state;
            state
                .encounters
                .values()
                .any(|record| actor_needs_recovery_tick(&record.actor))
                || state
                    .npcs
                    .values()
                    .any(|record| actor_needs_recovery_tick(&record.actor))
        })
    }

    /// Advance natural health recovery on evicted living actors in lockstep
    /// with resident `FixedUpdate` ticks.
    pub(crate) fn advance_evicted_recovery(&mut self, delta: std::time::Duration) {
        for area in Area::VARIANTS.iter().copied() {
            if self.is_absent(area) {
                continue;
            }
            let state = &mut self.evicted_mut(area).state;
            for record in state.encounters.values_mut() {
                advance_actor_recovery(&mut record.actor, delta);
            }
            for record in state.npcs.values_mut() {
                advance_actor_recovery(&mut record.actor, delta);
            }
        }
    }

    pub fn is_absent(&self, area: Area) -> bool {
        self.absent[area_index(area)]
    }

    /// Whether `area` currently holds any evicted Cell records while resident.
    pub fn has_evicted(&self, area: Area) -> bool {
        !self.evicted(area).is_empty()
    }

    pub(crate) fn crossing_gate_elapsed(&self) -> Option<f32> {
        self.state(Area::Surface).gate_elapsed
    }

    /// The authored IDs of every encounter recorded dead in an absent
    /// Area, for callers reconciling quest progress with the persistent
    /// encounter facts a rebuild will restore.
    pub(crate) fn defeated_encounters(
        &self,
    ) -> std::collections::BTreeSet<crate::content::ContentId> {
        let mut defeated = std::collections::BTreeSet::new();
        for area in Area::VARIANTS.iter().copied() {
            for (id, record) in &self.active_absent_state(area).encounters {
                if record.actor.dead
                    && let EncounterId::Added(content) = id
                {
                    defeated.insert(*content);
                }
            }
        }
        defeated
    }

    pub(crate) fn set_absent(&mut self, area: Area, absent: bool) {
        self.absent[area_index(area)] = absent;
    }

    pub(super) fn for_new_session(
        checkpoint: Option<&Snapshot>,
        npcs: &Npcs,
        placements: &Placements,
        due: &[Area],
        startup: Area,
    ) -> Self {
        let mut records = Self::default();
        for area in Area::VARIANTS.iter().copied() {
            if area != startup {
                records.set_absent(area, true);
            }
        }
        let Some(save) = checkpoint else {
            return records;
        };
        for pickup in &save.pickups {
            if pickup.area != startup {
                records.state_mut(pickup.area).pickups.push(pickup.clone());
            }
        }
        for (id, class, area) in placements
            .encounters()
            .map(|entry| (EncounterId::Added(entry.id), entry.class(), entry.area))
            .chain(placements.guard_posts().map(|entry| {
                (
                    EncounterId::Guard(entry.post()),
                    entry.class(),
                    Area::Surface,
                )
            }))
            .filter(|(_, _, area)| *area != startup)
        {
            let Some(saved) = save.encounters.get(&id) else {
                continue;
            };
            if class.is_disposable() && due.contains(&area) {
                continue;
            }
            let state = records.state_mut(area);
            state.checkpoint_encounters.insert(id);
            state.encounters.insert(
                id,
                LiveEncounter {
                    actor: LiveActor {
                        position: saved.actor.position,
                        rotation: saved.actor.rotation,
                        scale: Vec3::ONE.to_array(),
                        health: 0.0,
                        maximum: 0.0,
                        dead: saved.actor.dead,
                        recovery: None,
                    },
                    class,
                    corpse_loot: save.corpse_loot.get(&id).cloned().unwrap_or_default(),
                    player_contributed: save.experience.encounter_contributions.contains(&id),
                    corpse_drop: None,
                },
            );
        }
        for (&id, saved) in &save.npcs {
            let area = npcs.area(id);
            if area != startup {
                let contributed = save.experience.npc_contributions.contains(&id);
                records.seed_npc(area, id, saved, contributed);
            }
        }
        if startup != Area::Surface {
            // Merchants live on the Surface, so an interior startup seeds
            // their checkpoint state as absent records for the first
            // Surface build to restore, exactly as a departure capture
            // would. The caravan's route state and the gate's elapsed lift
            // are live-only and rebuild from authored content and the
            // journal, as they do for a tent load.
            let state = records.state_mut(Area::Surface);
            for (&id, saved) in &save.merchants {
                state.merchants.insert(id, Merchant::from_saved(id, saved));
            }
        }
        records
    }

    /// Seed an absent Area with one checkpoint NPC record for its first
    /// build to restore.
    fn seed_npc(&mut self, area: Area, id: NpcId, saved: &SavedNpc, player_contributed: bool) {
        let state = self.state_mut(area);
        state.checkpoint_npcs.insert(id);
        state.npcs.insert(
            id,
            LiveNpc {
                actor: LiveActor {
                    position: saved
                        .authored_post(id)
                        .map_or(saved.actor.position, |post| post.to_array()),
                    rotation: saved.actor.rotation,
                    scale: Vec3::ONE.to_array(),
                    health: 0.0,
                    maximum: 0.0,
                    dead: saved.actor.dead,
                    recovery: None,
                },
                flee: saved.flee.clone(),
                corpse_loot: saved.corpse_loot.clone(),
                player_contributed,
                homebound: None,
            },
        );
    }

    /// Apply one sleep turnover to absent records: heal every living
    /// record to its captured maximum, sweep disposable corpse loot,
    /// restock absent merchants, and — for areas due for renewal — drop
    /// the disposable encounter records and forget renewing pickups so
    /// rebuilding the Area brings them back. Resident areas keep their
    /// entity path; their records are only refreshed on the next capture.
    pub(super) fn apply_sleep(
        &mut self,
        next_day: u32,
        due: &[Area],
        placements: &Placements,
        collected: &mut CollectedPickups,
    ) {
        for area in Area::VARIANTS.iter().copied() {
            let absent = self.is_absent(area);
            apply_sleep_to_state(self.state_mut(area), next_day, area, due);
            apply_sleep_to_state(&mut self.evicted_mut(area).state, next_day, area, due);
            if absent && due.contains(&area) {
                for entry in placements.renewing_pickups(area) {
                    collected.0.remove(&entry.id);
                }
            }
        }
    }

    /// The checkpoint view of absent encounters: disposable records in a
    /// due area are omitted exactly as resident capture omits them, and
    /// only consequential corpses keep their remaining loot.
    pub(super) fn absent_encounters(
        &self,
        due: &[Area],
    ) -> (
        BTreeMap<EncounterId, SavedEncounter>,
        BTreeMap<EncounterId, Vec<Pickup>>,
        BTreeSet<EncounterId>,
    ) {
        let mut encounters = BTreeMap::new();
        let mut corpse_loot = BTreeMap::new();
        let mut contributions = BTreeSet::new();
        for area in Area::VARIANTS.iter().copied() {
            for (id, record) in &self.active_absent_state(area).encounters {
                if record.class.is_disposable() && due.contains(&area) {
                    continue;
                }
                encounters.insert(
                    *id,
                    SavedEncounter {
                        actor: record.actor.saved(),
                    },
                );
                if record.actor.dead
                    && record.class.is_consequential()
                    && !record.corpse_loot.is_empty()
                {
                    corpse_loot.insert(*id, record.corpse_loot.clone());
                }
                if !record.actor.dead
                    && record.class.is_consequential()
                    && record.player_contributed
                {
                    contributions.insert(*id);
                }
            }
        }
        (encounters, corpse_loot, contributions)
    }

    /// The checkpoint view of absent loose pickups, in capture order.
    /// Resident Areas contribute their entities at bed-save time, so
    /// merging this with the resident capture cannot duplicate a stack.
    pub(super) fn absent_pickups(&self) -> Vec<AbsentPickup> {
        let mut pickups = Vec::new();
        for area in Area::VARIANTS.iter().copied() {
            if self.is_absent(area) {
                pickups.extend(
                    self.state(area)
                        .pickups
                        .iter()
                        .cloned()
                        .map(|saved| AbsentPickup { id: None, saved }),
                );
            } else {
                let evicted = self.evicted(area);
                pickups.extend(evicted.pickups.iter().map(|(&id, saved)| AbsentPickup {
                    id: Some(id),
                    saved: saved.clone(),
                }));
                pickups.extend(
                    evicted
                        .unkeyed_pickups
                        .iter()
                        .cloned()
                        .map(|saved| AbsentPickup { id: None, saved }),
                );
            }
        }
        pickups
    }

    pub(super) fn absent_npcs(&self, catalog: &Npcs) -> BTreeMap<NpcId, SavedNpc> {
        let mut npcs = BTreeMap::new();
        for area in Area::VARIANTS.iter().copied() {
            for (&id, record) in &self.active_absent_state(area).npcs {
                if !catalog.persists_in_checkpoint(id) {
                    continue;
                }
                npcs.insert(
                    id,
                    SavedNpc {
                        actor: record.actor.saved(),
                        flee: record.flee.clone(),
                        corpse_loot: record.corpse_loot.clone(),
                    },
                );
            }
        }
        npcs
    }

    pub(super) fn absent_merchants(&self, next_day: u32) -> BTreeMap<ContentId, SavedMerchant> {
        let mut merchants = BTreeMap::new();
        for area in Area::VARIANTS.iter().copied() {
            for (&id, merchant) in &self.active_absent_state(area).merchants {
                merchants.insert(id, merchant.saved_after_sleep(next_day));
            }
        }
        merchants
    }

    /// Whether the absent record keeps Nemi's pending contribution credit.
    pub(super) fn absent_nemi_contributed(&self) -> bool {
        self.active_absent_state(Area::Surface)
            .npcs
            .get(&NpcId::Nemi)
            .is_some_and(|record| !record.actor.dead && record.player_contributed)
    }
}

fn apply_sleep_to_state(state: &mut LiveAreaState, next_day: u32, area: Area, due: &[Area]) {
    for record in state.encounters.values_mut() {
        heal_record(&mut record.actor);
        if record.actor.dead && record.class.is_disposable() {
            record.corpse_loot.clear();
        }
    }
    for record in state.npcs.values_mut() {
        heal_record(&mut record.actor);
    }
    for merchant in state.merchants.values_mut() {
        merchant.restock_if_due(next_day);
    }
    if due.contains(&area) {
        state
            .encounters
            .retain(|_, record| !record.class.is_disposable());
        state
            .checkpoint_encounters
            .retain(|id| state.encounters.contains_key(id));
    }
}

fn heal_record(actor: &mut LiveActor) {
    if !actor.dead {
        actor.health = actor.maximum;
        if let Some(recovery) = &mut actor.recovery {
            recovery.wait = std::time::Duration::ZERO;
        }
    }
}

fn actor_needs_recovery_tick(actor: &LiveActor) -> bool {
    !actor.dead
        && actor
            .recovery
            .is_some_and(|recovery| actor.health < actor.maximum || !recovery.wait.is_zero())
}

fn advance_actor_recovery(actor: &mut LiveActor, delta: std::time::Duration) {
    if actor.dead {
        return;
    }
    let Some(recovery) = &mut actor.recovery else {
        return;
    };
    if actor.health < actor.maximum {
        let active = delta.saturating_sub(recovery.wait);
        actor.health =
            (actor.health + active.as_secs_f64() * recovery.points_per_second).min(actor.maximum);
    }
    recovery.wait = recovery.wait.saturating_sub(delta);
}

/// Record the named NPCs who live in `area`. Travelling caravan villagers
/// carry no flee state yet and rebuild from the convoy's route progress.
fn capture_npc_records(world: &mut World, area: Area, state: &mut LiveAreaState) {
    let mut query = world.query::<(
        &NpcId,
        &Transform,
        &Health,
        Option<&HealthRecovery>,
        Option<&FleeState>,
        Has<Dead>,
        Option<&ExperienceReward>,
        Option<&Homebound>,
        Option<&CorpseLoot>,
    )>();
    let npcs = world.resource::<Npcs>();
    for (id, transform, health, recovery, flee, dead, reward, homebound, loot) in query.iter(world)
    {
        if npcs.area(*id) != area || (flee.is_none() && homebound.is_none()) {
            continue;
        }
        state.npcs.insert(
            *id,
            LiveNpc {
                actor: LiveActor::capture(transform, health, dead, recovery),
                flee: flee.map_or_else(|| FleeState::civilian().snapshot(), FleeState::snapshot),
                corpse_loot: match loot {
                    Some(loot) if dead && !loot.is_empty() => loot.stacks.clone(),
                    _ => Vec::new(),
                },
                player_contributed: reward.is_some_and(|reward| reward.player_contributed),
                homebound: (!dead)
                    .then_some(homebound)
                    .flatten()
                    .map(Homebound::snapshot),
            },
        );
    }
}

/// Snapshot one resident Area into the live records and mark it absent.
///
/// Any previously evicted Cell records for `area` are merged in first so
/// resident entities always win on identity conflict and no evicted actor,
/// corpse, merchant, or loose pickup is lost across an Area transfer.
/// Only stable IDs are recorded; nothing here serializes entity IDs.
/// Named NPCs are captured with the Area they live in. Merchants and the
/// caravan live on the Surface, so their records are captured with it.
pub fn capture_area_records(world: &mut World, area: Area) {
    let evicted = std::mem::take(world.resource_mut::<LiveAreaRecords>().evicted_mut(area));
    let mut state = evicted.state;
    let mut merged_pickups = evicted.pickups;
    let mut unkeyed_pickups = evicted.unkeyed_pickups;
    {
        let mut query = world.query::<(
            &EncounterId,
            &Transform,
            &Health,
            Option<&HealthRecovery>,
            &CorpseLoot,
            &ExperienceReward,
            &EncounterClass,
            Has<Dead>,
            Option<&CorpseDrop>,
        )>();
        for (id, transform, health, recovery, loot, reward, class, dead, drop) in query.iter(world)
        {
            if loot.area == area {
                state.encounters.insert(
                    *id,
                    LiveEncounter {
                        actor: LiveActor::capture(transform, health, dead, recovery),
                        class: *class,
                        corpse_loot: loot.stacks.clone(),
                        player_contributed: reward.player_contributed,
                        corpse_drop: drop.map(CorpseDrop::snapshot),
                    },
                );
                state.checkpoint_encounters.remove(id);
            }
        }
    }
    {
        let mut query = world.query::<(
            &Pickup,
            &Transform,
            &PickupArea,
            Option<&LoosePickupId>,
            Option<&PlacedPickup>,
        )>();
        for (stack, transform, owner, id, placed) in query.iter(world) {
            if placed.is_none() && owner.0 == area {
                let saved = SavedPickup {
                    stack: *stack,
                    area: owner.0,
                    position: transform.translation.to_array(),
                };
                if let Some(&id) = id {
                    merged_pickups.insert(id, saved);
                } else {
                    if let Some(index) = unkeyed_pickups.iter().position(|entry| entry == &saved) {
                        unkeyed_pickups.remove(index);
                    }
                    unkeyed_pickups.push(saved);
                }
            }
        }
    }
    state.pickups = merged_pickups
        .into_values()
        .chain(unkeyed_pickups)
        .collect();
    capture_npc_records(world, area, &mut state);
    for id in state.npcs.keys().copied().collect::<Vec<_>>() {
        // Evicted NPCs keep checkpoint_npcs only if they were never resident.
        if world
            .query::<&NpcId>()
            .iter(world)
            .any(|resident| *resident == id)
        {
            state.checkpoint_npcs.remove(&id);
        }
    }
    if area == Area::Surface {
        let mut query = world.query::<&Merchant>();
        for merchant in query.iter(world) {
            state.merchants.insert(merchant.id(), merchant.clone());
        }
        let mut query = world.query::<&Caravan>();
        if let Ok(caravan) = query.single(world) {
            state.caravan = Some(caravan.snapshot());
        }
        let mut query = world.query::<&CrossingGate>();
        if let Ok(gate) = query.single(world) {
            state.gate_elapsed = Some(gate.elapsed());
        }
    }
    let mut records = world.resource_mut::<LiveAreaRecords>();
    *records.state_mut(area) = state;
    records.set_absent(area, true);
}

/// How a rebuilt Area receives its live records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveRestoreMode {
    /// Successful re-entry: natural regeneration refills living actors
    /// that recover health, and living enemies and guards keep their
    /// freshly spawned (terrain-grounded) authored posts.
    Reentry,
    /// Recovery from a failed transfer: exact captured health and pose,
    /// with no re-entry resets.
    Recovery,
}

/// Apply one Area's records to freshly spawned entities in it.
///
/// Restoration writes state directly; it never routes through combat,
/// defeat, loot, experience, or journal systems, so rebuilding an Area
/// awards no credit. Entities are expected to be freshly spawned for
/// this Area, so their pursuit and animation state starts cleared.
pub fn restore_area_records(world: &mut World, area: Area, mode: LiveRestoreMode) {
    let state = world.resource::<LiveAreaRecords>().state(area).clone();
    restore_encounters(world, &state, mode);
    restore_npcs(world, &state, mode);
    restore_merchants(world, &state);
    restore_pickups(world, area, &state);
    if let Some(saved) = &state.caravan {
        apply_saved_pose(world, saved);
    }
    if let Some(elapsed) = state.gate_elapsed
        && let Ok((mut gate, mut transform)) = world
            .query::<(&mut CrossingGate, &mut Transform)>()
            .single_mut(world)
    {
        gate.restore(elapsed, &mut transform);
    }
    world
        .resource_mut::<LiveAreaRecords>()
        .set_absent(area, false);
}

/// Internal restore policy separating Area re-entry, transfer recovery,
/// and seamless Cell reload (which preserves exact poses and recovery timers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActorRestoreMode {
    Reentry,
    Recovery,
    Cell,
}

impl From<LiveRestoreMode> for ActorRestoreMode {
    fn from(mode: LiveRestoreMode) -> Self {
        match mode {
            LiveRestoreMode::Reentry => Self::Reentry,
            LiveRestoreMode::Recovery => Self::Recovery,
        }
    }
}

fn restore_encounters(world: &mut World, state: &LiveAreaState, mode: LiveRestoreMode) {
    let found: Vec<(Entity, EncounterId, bool)> = {
        let mut query = world.query::<(Entity, &EncounterId, Has<HealthRecovery>)>();
        query
            .iter(world)
            .filter_map(|(entity, id, regenerates)| {
                state
                    .encounters
                    .contains_key(id)
                    .then_some((entity, *id, regenerates))
            })
            .collect()
    };
    let actor_mode = ActorRestoreMode::from(mode);
    for (entity, id, regenerates) in found {
        let record = state
            .encounters
            .get(&id)
            .expect("record found while collecting entities");
        let checkpoint = state.checkpoint_encounters.contains(&id);
        restore_encounter_entity(world, entity, record, checkpoint, regenerates, actor_mode);
    }
}

pub(super) fn restore_encounter_entity(
    world: &mut World,
    entity: Entity,
    record: &LiveEncounter,
    checkpoint: bool,
    regenerates: bool,
    mode: ActorRestoreMode,
) {
    let actor = &record.actor;
    // Living actors keep the freshly spawned transform on successful
    // Area re-entry: it already sits at the authored post, corrected
    // against the terrain. Writing the raw catalog pose over it
    // would discard that grounding. Recovery, Cell reload, and corpses
    // take the exact captured pose instead.
    let keep_fresh_pose = mode == ActorRestoreMode::Reentry
        && !actor.dead
        && (!checkpoint || world.get::<SawjawFlight>(entity).is_some());
    let corpse_drop = if actor.dead {
        match &record.corpse_drop {
            Some(saved) => Some(saved.to_drop()),
            None => {
                let captured_y = Vec3::from_array(actor.position).y;
                world
                    .get::<BoundedFlight>(entity)
                    .and_then(|flight| {
                        (captured_y > flight.floor_y() + CORPSE_GROUND_OFFSET)
                            .then(|| flight.corpse_drop(flight.floor_y(), captured_y))
                    })
                    .or_else(|| {
                        world.get::<SawjawFlight>(entity).and_then(|flight| {
                            (captured_y > flight.floor_y() + SAWJAW_CORPSE_GROUND_OFFSET)
                                .then(|| flight.corpse_drop(flight.floor_y(), captured_y))
                        })
                    })
            }
        }
    } else {
        None
    };
    if !keep_fresh_pose && let Some(mut transform) = world.get_mut::<Transform>(entity) {
        *transform = actor_transform(actor);
    }
    if let Some(mut health) = world.get_mut::<Health>(entity) {
        if actor.dead {
            health.set_current(0.0);
        } else if checkpoint || (mode == ActorRestoreMode::Reentry && regenerates) {
            health.restore();
        } else {
            health.set_current(actor.health);
        }
    }
    if !actor.dead
        && matches!(mode, ActorRestoreMode::Cell | ActorRestoreMode::Recovery)
        && let Some(saved_recovery) = actor.recovery
        && let Some(mut recovery) = world.get_mut::<HealthRecovery>(entity)
    {
        recovery.set_wait(saved_recovery.wait);
    }
    let mut commands = world.entity_mut(entity);
    if actor.dead {
        commands.insert((Dead, RestoredCorpse)).remove::<Collider>();
        if let Some(drop) = corpse_drop {
            commands.insert(drop);
        }
        if record.corpse_loot.is_empty() {
            commands.insert(Visibility::Hidden);
        }
    } else {
        commands.remove::<(Dead, RestoredCorpse)>();
    }
    if let Some(mut loot) = world.get_mut::<CorpseLoot>(entity) {
        loot.stacks.clone_from(&record.corpse_loot);
    }
    if let Some(mut reward) = world.get_mut::<ExperienceReward>(entity) {
        reward.player_contributed = record.player_contributed;
    }
}

fn restore_npcs(world: &mut World, state: &LiveAreaState, mode: LiveRestoreMode) {
    let found: Vec<(Entity, NpcId, bool)> = {
        let mut query = world.query::<(Entity, &NpcId, Has<HealthRecovery>)>();
        query
            .iter(world)
            .filter_map(|(entity, id, regenerates)| {
                state
                    .npcs
                    .contains_key(id)
                    .then_some((entity, *id, regenerates))
            })
            .collect()
    };
    let actor_mode = ActorRestoreMode::from(mode);
    for (entity, id, regenerates) in found {
        let record = state
            .npcs
            .get(&id)
            .expect("record found while collecting entities");
        let checkpoint = state.checkpoint_npcs.contains(&id);
        restore_npc_entity(
            world,
            entity,
            id,
            record,
            checkpoint,
            regenerates,
            actor_mode,
        );
    }
}

pub(super) fn restore_npc_entity(
    world: &mut World,
    entity: Entity,
    id: NpcId,
    record: &LiveNpc,
    checkpoint: bool,
    regenerates: bool,
    mode: ActorRestoreMode,
) {
    let actor = &record.actor;
    let reset_ilo_to_camp = mode == ActorRestoreMode::Reentry
        && id == NpcId::Ilo
        && !actor.dead
        && record.flee.is_calm();
    if !reset_ilo_to_camp && let Some(mut transform) = world.get_mut::<Transform>(entity) {
        *transform = actor_transform(actor);
    }
    if let Some(mut health) = world.get_mut::<Health>(entity) {
        if actor.dead {
            health.set_current(0.0);
        } else if checkpoint || (mode == ActorRestoreMode::Reentry && regenerates) {
            health.restore();
        } else {
            health.set_current(actor.health);
        }
    }
    if !actor.dead
        && matches!(mode, ActorRestoreMode::Cell | ActorRestoreMode::Recovery)
        && let Some(saved_recovery) = actor.recovery
        && let Some(mut recovery) = world.get_mut::<HealthRecovery>(entity)
    {
        recovery.set_wait(saved_recovery.wait);
    }
    let ground_offset_m = if world.get::<Nemi>(entity).is_some() {
        crate::nemi::GROUND_OFFSET
    } else {
        0.0
    };
    let mut behaviors = world.resource::<Npcs>().hit_behaviors(id, ground_offset_m);
    if !reset_ilo_to_camp {
        if let Some(mut flee) = world.get_mut::<FleeState>(entity) {
            flee.restore(&record.flee);
        } else if let Some(flee) = &mut behaviors.flee {
            // Fresh caravan villagers gain their flee state only when
            // the convoy parks; a restored resident needs it now, built
            // from the same catalog profile as a fresh spawn.
            flee.restore(&record.flee);
        }
    }
    // Rebuilt actors carry the catalog's hit behaviors around the saved
    // state restored above, whichever spawn path rebuilt them.
    behaviors.ensure_in_world(&mut world.entity_mut(entity));
    if let Some(mut reward) = world.get_mut::<ExperienceReward>(entity) {
        reward.player_contributed = record.player_contributed;
    }
    if let Some(mut loot) = world.get_mut::<CorpseLoot>(entity) {
        if actor.dead {
            loot.stacks.clone_from(&record.corpse_loot);
        } else {
            loot.stacks.clear();
        }
    }
    // As on checkpoint restore, a rebuilt dead keeper's fresh catalog
    // bag must not hide a second cellar key beside the corpse stacks.
    if actor.dead
        && id == NpcId::Innkeeper
        && let Some(mut bag) = world.get_mut::<Inventory>(entity)
        && bag.count(crate::content::ItemKind::CellarKey) > 0
    {
        assert!(
            bag.remove(crate::content::ItemKind::CellarKey, 1),
            "the catalogued keeper carries the cellar key until it is issued"
        );
    }
    settle_restored_resident(world, entity, id, record);
    if id == NpcId::Auditor
        && !actor.dead
        && let Some(homebound) = &record.homebound
    {
        world.entity_mut(entity).insert((
            Homebound::restore(id, homebound),
            crate::crossing::village::travel(),
        ));
    }
    if let Some(mut relevance) = world.get_mut::<crate::simulation_level::ActorRelevance>(entity) {
        *relevance = crate::simulation_level::ActorRelevance::active();
    }
    let mut commands = world.entity_mut(entity);
    if actor.dead {
        commands.insert((Dead, RestoredCorpse)).remove::<Collider>();
    } else {
        commands.remove::<(Dead, RestoredCorpse)>();
    }
}

/// Release a rebuilt caravan resident from its wagon the way parking
/// does: detach it, give it the settled body, and resume either its
/// homeward walk or its life as a speaker at home. Travelling villagers
/// rebuilt from route progress carry no record and are left riding.
fn settle_restored_resident(world: &mut World, entity: Entity, id: NpcId, record: &LiveNpc) {
    if !NpcId::CARAVAN.contains(&id) {
        return;
    }
    let Some(body) = world.get::<CaravanBody>(entity) else {
        return;
    };
    let size = body.size;
    let mut commands = world.entity_mut(entity);
    commands
        .remove::<ChildOf>()
        .insert(settled_components(size));
    let mut commands = world.entity_mut(entity);
    if let Some(homebound) = &record.homebound {
        commands.insert((
            Homebound::restore(id, homebound),
            crate::crossing::village::travel(),
        ));
    } else {
        // Hit behaviors were ensured by the restore above; settling a
        // restored resident only grants the speaker.
        let speaker = crate::crossing::village::speaker(world.resource::<Npcs>(), id);
        world.entity_mut(entity).insert(speaker);
    }
}

fn restore_merchants(world: &mut World, state: &LiveAreaState) {
    // A trader rebuilt with its caravan gains the Merchant component
    // only when the convoy parks, so match records by NPC as well as by
    // any merchant component the fresh spawn already carries.
    let found: Vec<(Entity, ContentId)> = {
        let mut query = world.query::<(Entity, &NpcId, Option<&Merchant>)>();
        query
            .iter(world)
            .filter_map(|(entity, npc, merchant)| {
                let by_npc = ContentId::new(npc.key());
                let record_id = if state.merchants.contains_key(&by_npc) {
                    Some(by_npc)
                } else {
                    merchant
                        .map(Merchant::id)
                        .filter(|id| state.merchants.contains_key(id))
                };
                record_id.map(|id| (entity, id))
            })
            .collect()
    };
    for (entity, id) in found {
        let merchant = state
            .merchants
            .get(&id)
            .expect("record found while collecting entities")
            .clone();
        world.entity_mut(entity).insert(merchant);
    }
}

/// Reconcile freshly spawned loose pickups with this Area's record.
///
/// Unlike actors, loose pickups have no authored fresh spawn to mutate,
/// so the rebuilt Area may arrive with checkpoint or seed stacks (or
/// none at all). Keep only the stacks the record still holds — a pickup
/// collected before leaving must not reappear — and spawn any recorded
/// stack the fresh build missed as a full pickup entity with its scene,
/// matching identical stacks one-to-one so duplicates in the record
/// stay distinct. Authored pickups rebuild from the placement catalog
/// and are left untouched. Restoring again matches every record entry
/// and changes nothing. Spawning a missed stack requires the `Items`,
/// `GameAssets`, and `Assets<Gltf>` resources in the world, as the
/// running game always has them.
fn restore_pickups(world: &mut World, area: Area, state: &LiveAreaState) {
    let mut remaining = state.pickups.clone();
    let existing: Vec<(Entity, Pickup, Area, [f32; 3])> = {
        let mut query = world.query::<(
            Entity,
            &Pickup,
            &PickupArea,
            &Transform,
            Option<&PlacedPickup>,
        )>();
        query
            .iter(world)
            .filter_map(|(entity, stack, owner, transform, placed)| {
                (placed.is_none() && owner.0 == area).then_some((
                    entity,
                    *stack,
                    owner.0,
                    transform.translation.to_array(),
                ))
            })
            .collect()
    };
    for (entity, stack, owner, position) in existing {
        match remaining.iter().position(|record| {
            record.stack == stack && record.area == owner && record.position == position
        }) {
            Some(index) => {
                remaining.remove(index);
            }
            None => {
                world.despawn(entity);
            }
        }
    }
    for pickup in remaining {
        // Resolve the display name and scene from catalogs before
        // taking Commands from the world, so the restored stack spawns
        // as a visible pickup exactly like a fresh one.
        let (name, scene) = {
            let items = world.resource::<Items>();
            let assets = world.resource::<GameAssets>();
            let gltfs = world.resource::<Assets<Gltf>>();
            (
                items[pickup.stack.item].name().to_owned(),
                pickup_scene(assets, gltfs, pickup.stack.item),
            )
        };
        let mut commands = world.commands();
        spawn_pickup_with_scene(
            &mut commands,
            scene,
            name,
            pickup.stack,
            pickup.area,
            pickup.position.into(),
        );
    }
}

fn actor_transform(actor: &LiveActor) -> Transform {
    Transform {
        translation: Vec3::from_array(actor.position),
        rotation: Quat::from_array(actor.rotation),
        scale: Vec3::from_array(actor.scale),
    }
}
