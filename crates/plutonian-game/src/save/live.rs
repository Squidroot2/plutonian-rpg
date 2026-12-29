use super::*;
use crate::{
    combat::{HealthRecovery, RestoredCorpse},
    crossing::{
        Caravan, CaravanBody, CrossingGate, SavedCaravan, apply_saved_pose, settled_components,
        village::{Homebound, SavedHomebound},
    },
    enemy::{CorpseDrop, SavedCorpseDrop},
    gullet_moth::{BoundedFlight, CORPSE_GROUND_OFFSET},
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
    /// Remaining delay before natural recovery resumes, so a failed
    /// transfer does not shorten or extend it.
    pub(super) recovery_wait: Option<std::time::Duration>,
}

impl LiveActor {
    fn capture(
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
            recovery_wait: recovery.map(HealthRecovery::wait),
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
    pub(super) corpse_loot: SavedCorpseLoot,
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
    /// Remaining corpse contents while the NPC is dead (the innkeeper's
    /// unlooted cellar key and other contents); empty while living.
    pub(super) corpse_loot: SavedCorpseLoot,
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
    pub(super) merchants: BTreeMap<ShopId, Merchant>,
    pub(super) caravan: Option<SavedCaravan>,
    /// Elapsed lift of the Crossing gate, so an opening interrupted by
    /// leaving Nivalis Basin resumes instead of snapping fully open.
    pub(super) gate_elapsed: Option<f32>,
}

/// The current run's records for Areas that are not resident.
///
/// This is independent of `RunSave`: the checkpoint governs explicit
/// loads and combat-death rollback, while these records preserve live
/// wounds, disposable corpse loot, and convoy progress across an Area
/// round trip. Starting or loading a run replaces them.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct LiveAreaRecords {
    areas: BTreeMap<AreaId, LiveAreaState>,
    absent: BTreeSet<AreaId>,
}

fn default_state() -> &'static LiveAreaState {
    static DEFAULT: std::sync::LazyLock<LiveAreaState> =
        std::sync::LazyLock::new(|| LiveAreaState {
            encounters: BTreeMap::new(),
            checkpoint_encounters: BTreeSet::new(),
            checkpoint_npcs: BTreeSet::new(),
            pickups: Vec::new(),
            npcs: BTreeMap::new(),
            merchants: BTreeMap::new(),
            caravan: None,
            gate_elapsed: None,
        });
    &DEFAULT
}

impl LiveAreaRecords {
    pub(super) fn state(&self, area: AreaId) -> &LiveAreaState {
        self.areas.get(&area).unwrap_or_else(|| default_state())
    }

    fn state_mut(&mut self, area: AreaId) -> &mut LiveAreaState {
        self.areas.entry(area).or_default()
    }

    pub fn is_absent(&self, area: AreaId) -> bool {
        self.absent.contains(&area)
    }

    pub(crate) fn crossing_gate_elapsed(&self) -> Option<f32> {
        self.state(AreaId::NivalisBasin).gate_elapsed
    }

    /// The authored IDs of every encounter recorded dead in an absent
    /// Area, for callers reconciling quest progress with the persistent
    /// encounter facts a rebuild will restore.
    pub(crate) fn defeated_encounters(
        &self,
    ) -> std::collections::BTreeSet<crate::content::ContentId> {
        let mut defeated = std::collections::BTreeSet::new();
        for area in self.absent.iter().copied() {
            if !self.is_absent(area) {
                continue;
            }
            for (id, record) in &self.state(area).encounters {
                if record.actor.dead
                    && let EncounterId::Added(content) = id
                {
                    defeated.insert(*content);
                }
            }
        }
        defeated
    }

    pub(crate) fn set_absent(&mut self, area: AreaId, absent: bool) {
        if absent {
            self.absent.insert(area);
        } else {
            self.absent.remove(&area);
        }
    }

    pub(super) fn for_new_session(
        checkpoint: Option<&Snapshot>,
        npcs: &Npcs,
        placements: &Placements,
        rules: Option<&crate::content::WorldRules>,
        area_ids: &[AreaId],
        due: &[AreaId],
        startup: AreaId,
    ) -> Self {
        let mut records = Self::default();
        for &area in area_ids {
            records.state_mut(area);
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
                    AreaId::NivalisBasin,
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
                        recovery_wait: None,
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
                records.seed_npc(area, (id, saved), contributed, placements, rules);
            }
        }
        // Seed merchants in absent Areas before their first build restores them.
        for (&id, saved) in &save.merchants {
            let area = merchant_home(npcs, id);
            if area != startup {
                records
                    .state_mut(area)
                    .merchants
                    .insert(id, Merchant::from_saved(id, saved));
            }
        }
        records
    }

    /// Seed an absent Area with one checkpoint NPC record for its first
    /// build to restore.
    fn seed_npc(
        &mut self,
        area: AreaId,
        (id, saved): (NpcId, &SavedNpc),
        player_contributed: bool,
        placements: &Placements,
        rules: Option<&crate::content::WorldRules>,
    ) {
        let state = self.state_mut(area);
        state.checkpoint_npcs.insert(id);
        state.npcs.insert(
            id,
            LiveNpc {
                actor: LiveActor {
                    position: saved
                        .authored_post(id, placements, rules)
                        .map_or(saved.actor.position, |post| post.to_array()),
                    rotation: saved.actor.rotation,
                    scale: Vec3::ONE.to_array(),
                    health: 0.0,
                    maximum: 0.0,
                    dead: saved.actor.dead,
                    recovery_wait: None,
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
    /// the disposable encounter records so rebuilding the Area brings
    /// them back. Renewing pickups forget their gathered state on their
    /// own due days, independently of encounter renewal. Resident areas
    /// keep their entity path; their records are only refreshed on the
    /// next capture.
    pub(super) fn apply_sleep(
        &mut self,
        next_day: u32,
        due: &[AreaId],
        due_pickups: &[ContentId],
        placements: &Placements,
        collected: &mut CollectedPickups,
    ) {
        let known: Vec<AreaId> = self.areas.keys().copied().collect();
        for area in known {
            let absent = self.is_absent(area);
            let state = self.state_mut(area);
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
            if absent {
                for entry in placements.renewing_pickups(area) {
                    if due_pickups.contains(&entry.id) {
                        collected.0.remove(&entry.id);
                    }
                }
            }
        }
    }

    /// The checkpoint view of absent encounters: disposable records in a
    /// due area are omitted exactly as resident capture omits them, and
    /// only consequential corpses keep their remaining loot.
    pub(super) fn absent_encounters(
        &self,
        due: &[AreaId],
    ) -> (
        BTreeMap<EncounterId, SavedEncounter>,
        BTreeMap<EncounterId, SavedCorpseLoot>,
        BTreeSet<EncounterId>,
    ) {
        let mut encounters = BTreeMap::new();
        let mut corpse_loot = BTreeMap::new();
        let mut contributions = BTreeSet::new();
        for area in self.absent.iter().copied() {
            if !self.is_absent(area) {
                continue;
            }
            for (id, record) in &self.state(area).encounters {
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
    pub(super) fn absent_pickups(&self) -> Vec<SavedPickup> {
        let mut pickups = Vec::new();
        for area in self.absent.iter().copied() {
            if self.is_absent(area) {
                pickups.extend(self.state(area).pickups.iter().cloned());
            }
        }
        pickups
    }

    pub(super) fn absent_npcs(&self, catalog: &Npcs) -> BTreeMap<NpcId, SavedNpc> {
        let mut npcs = BTreeMap::new();
        for area in self.absent.iter().copied() {
            if !self.is_absent(area) {
                continue;
            }
            for (&id, record) in &self.state(area).npcs {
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

    pub(super) fn absent_merchants(&self, next_day: u32) -> BTreeMap<ShopId, SavedMerchant> {
        let mut merchants = BTreeMap::new();
        for area in self.absent.iter().copied() {
            if !self.is_absent(area) {
                continue;
            }
            for (&id, merchant) in &self.state(area).merchants {
                merchants.insert(id, merchant.saved_after_sleep(next_day));
            }
        }
        merchants
    }

    /// Whether the absent record keeps Nemi's pending contribution credit.
    pub(super) fn absent_nemi_contributed(&self) -> bool {
        self.is_absent(AreaId::NivalisBasin)
            && self
                .state(AreaId::NivalisBasin)
                .npcs
                .get(&NpcId::Nemi)
                .is_some_and(|record| !record.actor.dead && record.player_contributed)
    }
}

fn heal_record(actor: &mut LiveActor) {
    if !actor.dead {
        actor.health = actor.maximum;
    }
}

/// Record the named NPCs who live in `area`. Travelling caravan villagers
/// carry no flee state yet and rebuild from the convoy's route progress.
fn capture_npc_records(world: &mut World, area: AreaId, state: &mut LiveAreaState) {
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
                    Some(loot) if dead && !loot.is_empty() => SavedCorpseLoot {
                        stacks: loot.stacks.clone(),
                        scrip: loot.scrip,
                    },
                    _ => SavedCorpseLoot::default(),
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

fn merchant_home(npcs: &Npcs, id: ShopId) -> AreaId {
    npcs.shop_owner(id)
        .map_or_else(AreaId::default, |owner| npcs.area(owner))
}

/// Snapshot one resident Area into the live records and mark it absent.
///
/// Only stable IDs are recorded; nothing here serializes entity IDs.
/// Named NPCs and merchant stock are captured with the Area they live in.
pub fn capture_area_records(world: &mut World, area: AreaId) {
    let mut state = LiveAreaState::default();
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
                        corpse_loot: SavedCorpseLoot {
                            stacks: loot.stacks.clone(),
                            scrip: loot.scrip,
                        },
                        player_contributed: reward.player_contributed,
                        corpse_drop: drop.map(CorpseDrop::snapshot),
                    },
                );
            }
        }
    }
    {
        let mut query = world.query::<(&Pickup, &Transform, &PickupArea, Option<&PlacedPickup>)>();
        for (stack, transform, owner, placed) in query.iter(world) {
            if placed.is_none() && owner.0 == area {
                state.pickups.push(SavedPickup {
                    stack: *stack,
                    area: owner.0,
                    position: transform.translation.to_array(),
                });
            }
        }
    }
    capture_npc_records(world, area, &mut state);
    let mut query = world.query::<&Merchant>();
    let npcs = world.resource::<Npcs>();
    for merchant in query
        .iter(world)
        .filter(|merchant| merchant_home(npcs, merchant.id()) == area)
    {
        state.merchants.insert(merchant.id(), merchant.clone());
    }
    if area == AreaId::NivalisBasin {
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
pub fn restore_area_records(world: &mut World, area: AreaId, mode: LiveRestoreMode) {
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
    for (entity, id, regenerates) in found {
        let record = state
            .encounters
            .get(&id)
            .expect("record found while collecting entities");
        let checkpoint = state.checkpoint_encounters.contains(&id);
        restore_encounter_entity(world, entity, record, checkpoint, regenerates, mode);
    }
}

fn restore_encounter_entity(
    world: &mut World,
    entity: Entity,
    record: &LiveEncounter,
    checkpoint: bool,
    regenerates: bool,
    mode: LiveRestoreMode,
) {
    let actor = &record.actor;
    // Living actors keep the freshly spawned transform on successful
    // Area re-entry: it already sits at the authored post, corrected
    // against the terrain. Writing the raw catalog pose over it
    // would discard that grounding. Recovery and corpses take the
    // exact captured pose instead.
    // Living Sawjaws resume roosting even when the checkpoint was made
    // in another area. Their old hold may no longer exist.
    let keep_fresh_pose = mode == LiveRestoreMode::Reentry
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
        } else if checkpoint || (mode == LiveRestoreMode::Reentry && regenerates) {
            health.restore();
        } else {
            health.set_current(actor.health);
        }
    }
    if !actor.dead
        && mode == LiveRestoreMode::Recovery
        && let Some(wait) = actor.recovery_wait
        && let Some(mut recovery) = world.get_mut::<HealthRecovery>(entity)
    {
        recovery.set_wait(wait);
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
        loot.stacks.clone_from(&record.corpse_loot.stacks);
        loot.scrip = record.corpse_loot.scrip;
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
    for (entity, id, regenerates) in found {
        let record = state
            .npcs
            .get(&id)
            .expect("record found while collecting entities");
        let checkpoint = state.checkpoint_npcs.contains(&id);
        restore_npc_entity(world, entity, id, record, checkpoint, regenerates, mode);
    }
}

fn restore_npc_entity(
    world: &mut World,
    entity: Entity,
    id: NpcId,
    record: &LiveNpc,
    checkpoint: bool,
    regenerates: bool,
    mode: LiveRestoreMode,
) {
    let actor = &record.actor;
    // A calm living patroller restarts at their authored post on
    // re-entry (the fresh spawn pose), as on checkpoint restore:
    // route progress is transient. Corpses, mid-flight poses, and
    // NPCs no world rule assigns a route keep the captured pose.
    let reset_to_authored_post = mode == LiveRestoreMode::Reentry
        && !actor.dead
        && record.flee.is_calm()
        && world
            .get_resource::<crate::content::WorldRules>()
            .is_some_and(|rules| rules.assigns_route_to(id));
    if !reset_to_authored_post && let Some(mut transform) = world.get_mut::<Transform>(entity) {
        *transform = actor_transform(actor);
    }
    if let Some(mut health) = world.get_mut::<Health>(entity) {
        if actor.dead {
            health.set_current(0.0);
        } else if checkpoint || (mode == LiveRestoreMode::Reentry && regenerates) {
            health.restore();
        } else {
            health.set_current(actor.health);
        }
    }
    if !actor.dead
        && mode == LiveRestoreMode::Recovery
        && let Some(wait) = actor.recovery_wait
        && let Some(mut recovery) = world.get_mut::<HealthRecovery>(entity)
    {
        recovery.set_wait(wait);
    }
    let mut behaviors = world.resource::<Npcs>().hit_behaviors(id);
    if !reset_to_authored_post {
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
            loot.stacks.clone_from(&record.corpse_loot.stacks);
            loot.scrip = record.corpse_loot.scrip;
        } else {
            loot.stacks.clear();
            loot.scrip = 0;
        }
    }
    // As on checkpoint restore, a rebuilt dead holder's fresh
    // catalog bag must not hide a second copy of its unique item
    // beside the corpse stacks: the bag copy goes whenever the item
    // was already issued to the player or the saved corpse stacks
    // already carry it, since the stacks are authoritative now.
    if actor.dead {
        let candidates: Vec<crate::content::ItemKind> = world
            .get::<Inventory>(entity)
            .map(|bag| {
                bag.entries()
                    .map(|entry| entry.item)
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let journal = world.get_resource::<QuestJournal>();
        let duplicates: Vec<crate::content::ItemKind> = candidates
            .into_iter()
            .filter(|&item| {
                journal.is_some_and(|journal| journal.is_unique_item_issued(item))
                    || record
                        .corpse_loot
                        .stacks
                        .iter()
                        .any(|stack| stack.item == item)
            })
            .collect();
        if !duplicates.is_empty()
            && let Some(mut bag) = world.get_mut::<Inventory>(entity)
        {
            for item in duplicates {
                // The whole rebuilt bag quantity goes: the saved
                // corpse stacks are authoritative for every copy.
                let quantity = bag.count(item);
                assert!(
                    bag.remove(item, quantity),
                    "the catalogued holder carries {item} until it is issued"
                );
            }
        }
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
    // only when the convoy parks, so match records by the NPC's authored
    // shop ID as well as by any Merchant component already attached.
    let found: Vec<(Entity, ShopId)> = {
        let mut query = world.query::<(Entity, Option<&NpcId>, Option<&Merchant>)>();
        let npcs = world.resource::<Npcs>();
        query
            .iter(world)
            .filter_map(|(entity, npc, merchant)| {
                let record_id = npc
                    .and_then(|&id| npcs.shop(id))
                    .filter(|shop| state.merchants.contains_key(shop))
                    .or_else(|| {
                        merchant
                            .map(Merchant::id)
                            .filter(|id| state.merchants.contains_key(id))
                    });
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
fn restore_pickups(world: &mut World, area: AreaId, state: &LiveAreaState) {
    let mut remaining = state.pickups.clone();
    let existing: Vec<(Entity, Pickup, AreaId, [f32; 3])> = {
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
