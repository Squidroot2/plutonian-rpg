use super::*;
use crate::{
    combat::HealthRecovery,
    crossing::{Caravan, SavedCaravan},
    gullet_moth::BoundedFlight,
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
    pub(super) health: f64,
    pub(super) maximum: f64,
    pub(super) dead: bool,
}

impl LiveActor {
    fn capture(transform: &Transform, health: &Health, dead: bool) -> Self {
        Self {
            position: transform.translation.to_array(),
            rotation: transform.rotation.to_array(),
            health: health.current(),
            maximum: health.maximum(),
            dead,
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
}

/// One named NPC's live record, keyed by its stable NPC ID.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LiveNpc {
    pub(super) actor: LiveActor,
    pub(super) flee: SavedFleeState,
    pub(super) player_contributed: bool,
}

/// Everything needed to rebuild one absent Area from authored content
/// plus this record, without replaying kills, loot rolls, or rewards.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct LiveAreaState {
    pub(super) encounters: BTreeMap<EncounterId, LiveEncounter>,
    pub(super) npcs: BTreeMap<NpcId, LiveNpc>,
    /// Full merchant clones, so a later restock keeps each trader's own
    /// baseline stock and purse.
    pub(super) merchants: BTreeMap<ContentId, Merchant>,
    pub(super) caravan: Option<SavedCaravan>,
}

/// The current run's records for Areas that are not resident.
///
/// This is independent of `RunSave`: the checkpoint governs explicit
/// loads and combat-death rollback, while these records preserve live
/// wounds, disposable corpse loot, and convoy progress across an Area
/// round trip. Starting or loading a run replaces them.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct LiveAreaRecords {
    areas: [LiveAreaState; 3],
    absent: [bool; 3],
    guards_hostile: bool,
}

fn area_index(area: Area) -> usize {
    match area {
        Area::Surface => 0,
        Area::OldRelay => 1,
        Area::WormNest => 2,
    }
}

impl LiveAreaRecords {
    pub(super) fn state(&self, area: Area) -> &LiveAreaState {
        &self.areas[area_index(area)]
    }

    fn state_mut(&mut self, area: Area) -> &mut LiveAreaState {
        &mut self.areas[area_index(area)]
    }

    pub(super) fn is_absent(&self, area: Area) -> bool {
        self.absent[area_index(area)]
    }

    fn set_absent(&mut self, area: Area, absent: bool) {
        self.absent[area_index(area)] = absent;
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
                if absent {
                    for entry in placements.renewing_pickups(area) {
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

    pub(super) fn absent_npcs(&self) -> BTreeMap<NpcId, SavedNpc> {
        let mut npcs = BTreeMap::new();
        for area in Area::VARIANTS.iter().copied() {
            if !self.is_absent(area) {
                continue;
            }
            for (&id, record) in &self.state(area).npcs {
                npcs.insert(
                    id,
                    SavedNpc {
                        actor: record.actor.saved(),
                        flee: record.flee.clone(),
                    },
                );
            }
        }
        npcs
    }

    pub(super) fn absent_merchants(&self, next_day: u32) -> BTreeMap<ContentId, SavedMerchant> {
        let mut merchants = BTreeMap::new();
        for area in Area::VARIANTS.iter().copied() {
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
        self.is_absent(Area::Surface)
            && self
                .state(Area::Surface)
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

/// Snapshot one resident Area into the live records and mark it absent.
///
/// Only stable IDs are recorded; nothing here serializes entity IDs.
/// Named NPCs, merchants, and the caravan live on the Surface, so their
/// records are captured with that Area. Travelling caravan villagers
/// carry no flee state yet and rebuild from the convoy's route progress.
#[allow(
    dead_code,
    reason = "Area unloading in #537 calls this; #534 exercises it headless"
)]
pub(super) fn capture_area_records(world: &mut World, area: Area) {
    let mut state = LiveAreaState::default();
    {
        let mut query = world.query::<(
            &EncounterId,
            &Transform,
            &Health,
            &CorpseLoot,
            &ExperienceReward,
            &EncounterClass,
            Has<Dead>,
        )>();
        for (id, transform, health, loot, reward, class, dead) in query.iter(world) {
            if loot.area == area {
                state.encounters.insert(
                    *id,
                    LiveEncounter {
                        actor: LiveActor::capture(transform, health, dead),
                        class: *class,
                        corpse_loot: loot.stacks.clone(),
                        player_contributed: reward.player_contributed,
                    },
                );
            }
        }
    }
    if area == Area::Surface {
        let mut query = world.query::<(
            &NpcId,
            &Transform,
            &Health,
            &FleeState,
            Has<Dead>,
            Option<&ExperienceReward>,
        )>();
        for (id, transform, health, flee, dead, reward) in query.iter(world) {
            state.npcs.insert(
                *id,
                LiveNpc {
                    actor: LiveActor::capture(transform, health, dead),
                    flee: flee.snapshot(),
                    player_contributed: reward.is_some_and(|reward| reward.player_contributed),
                },
            );
        }
        let mut query = world.query::<&Merchant>();
        for merchant in query.iter(world) {
            state.merchants.insert(merchant.id(), merchant.clone());
        }
        let mut query = world.query::<&Caravan>();
        if let Ok(caravan) = query.single(world) {
            state.caravan = Some(caravan.snapshot());
        }
    }
    let hostile = world
        .get_resource::<OutpostSecurity>()
        .is_some_and(|security| security.hostile);
    let mut records = world.resource_mut::<LiveAreaRecords>();
    records.guards_hostile = hostile;
    *records.state_mut(area) = state;
    records.set_absent(area, true);
}

/// How a rebuilt Area receives its live records.
#[allow(
    dead_code,
    reason = "Recovery is exercised headless in #534 and scheduled by transfers in #537"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LiveRestoreMode {
    /// Successful re-entry: natural regeneration refills living actors
    /// that recover health, and living enemies and guards return to
    /// their authored posts.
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
#[allow(
    dead_code,
    reason = "Area transfers in #537 call this; #534 exercises it headless"
)]
pub(super) fn restore_area_records(world: &mut World, area: Area, mode: LiveRestoreMode) {
    let (state, hostile) = {
        let records = world.resource::<LiveAreaRecords>();
        (records.state(area).clone(), records.guards_hostile)
    };
    let placements = world.resource::<Placements>().clone();
    if let Some(mut security) = world.get_resource_mut::<OutpostSecurity>() {
        security.hostile = hostile;
    }
    restore_encounters(world, &state, &placements, mode);
    restore_npcs(world, &state, mode);
    restore_merchants(world, &state);
    if let Some(saved) = state.caravan
        && let Ok(mut caravan) = world.query::<&mut Caravan>().single_mut(world)
    {
        caravan.restore(&saved);
    }
    world
        .resource_mut::<LiveAreaRecords>()
        .set_absent(area, false);
}

#[allow(
    dead_code,
    reason = "Area transfers in #537 call this; #534 exercises it headless"
)]
fn restore_encounters(
    world: &mut World,
    state: &LiveAreaState,
    placements: &Placements,
    mode: LiveRestoreMode,
) {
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
        let actor = &record.actor;
        let post = (mode == LiveRestoreMode::Reentry && !actor.dead)
            .then(|| authored_post(&id, placements))
            .flatten();
        let pose = post.unwrap_or_else(|| actor_transform(actor));
        let corpse_drop = if actor.dead {
            world
                .get::<BoundedFlight>(entity)
                .map(|flight| flight.corpse_drop(Vec3::from_array(actor.position).y))
        } else {
            None
        };
        if let Some(mut transform) = world.get_mut::<Transform>(entity) {
            *transform = pose;
        }
        if let Some(mut health) = world.get_mut::<Health>(entity) {
            if actor.dead {
                health.set_current(0.0);
            } else if mode == LiveRestoreMode::Reentry && regenerates {
                health.restore();
            } else {
                health.set_current(actor.health);
            }
        }
        let mut commands = world.entity_mut(entity);
        if actor.dead {
            commands.insert(Dead).remove::<Collider>();
            if let Some(drop) = corpse_drop {
                commands.insert(drop);
            }
            if record.corpse_loot.is_empty() {
                commands.insert(Visibility::Hidden);
            }
        } else {
            commands.remove::<Dead>();
        }
        if let Some(mut loot) = world.get_mut::<CorpseLoot>(entity) {
            loot.stacks.clone_from(&record.corpse_loot);
        }
        if let Some(mut reward) = world.get_mut::<ExperienceReward>(entity) {
            reward.player_contributed = record.player_contributed;
        }
    }
}

#[allow(
    dead_code,
    reason = "Area transfers in #537 call this; #534 exercises it headless"
)]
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
        let actor = &record.actor;
        if let Some(mut transform) = world.get_mut::<Transform>(entity) {
            *transform = actor_transform(actor);
        }
        if let Some(mut health) = world.get_mut::<Health>(entity) {
            if actor.dead {
                health.set_current(0.0);
            } else if mode == LiveRestoreMode::Reentry && regenerates {
                health.restore();
            } else {
                health.set_current(actor.health);
            }
        }
        if let Some(mut flee) = world.get_mut::<FleeState>(entity) {
            flee.restore(&record.flee);
        }
        if let Some(mut reward) = world.get_mut::<ExperienceReward>(entity) {
            reward.player_contributed = record.player_contributed;
        }
        let mut commands = world.entity_mut(entity);
        if actor.dead {
            commands.insert(Dead).remove::<Collider>();
        } else {
            commands.remove::<Dead>();
        }
    }
}

#[allow(
    dead_code,
    reason = "Area transfers in #537 call this; #534 exercises it headless"
)]
fn restore_merchants(world: &mut World, state: &LiveAreaState) {
    let found: Vec<(Entity, ContentId)> = {
        let mut query = world.query::<(Entity, &Merchant)>();
        query
            .iter(world)
            .filter_map(|(entity, merchant)| {
                let id = merchant.id();
                state.merchants.contains_key(&id).then_some((entity, id))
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

fn actor_transform(actor: &LiveActor) -> Transform {
    Transform {
        translation: Vec3::from_array(actor.position),
        rotation: Quat::from_array(actor.rotation),
        scale: Vec3::ONE,
    }
}

/// The authored post a living encounter returns to on re-entry: its
/// placement pose for added encounters, its guard post home for guards.
fn authored_post(id: &EncounterId, placements: &Placements) -> Option<Transform> {
    match id {
        EncounterId::Guard(post) => Some(placements.guard_post(*post).home()),
        EncounterId::Added(content) => placements
            .encounters()
            .find(|entry| entry.id == *content)
            .map(|entry| {
                Transform::from_translation(entry.position.into())
                    .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()))
            }),
    }
}
