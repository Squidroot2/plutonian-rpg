use super::{
    live::{
        ActorRestoreMode, LiveActor, LiveEncounter, LiveNpc, restore_encounter_entity,
        restore_npc_entity,
    },
    *,
};
use crate::{
    charger_roach::{ChargerPhase, ChargerPursuit},
    combat::{DeathLifetime, HealthRecovery, LootedCorpseFade},
    crossing::village::Homebound,
    enemy::{
        CorpseDrop, MeleePhase, MeleePursuit,
        ranged::{RangedAttack, SpitProjectile},
    },
    gullet_moth::{BoundedFlight, FlightPhase},
    inventory::spawn_pickup_with_id,
    ranged::RangedShot,
    sawjaw::{SawjawFlight, SawjawPhase},
    spitter_roach::{SpitterPhase, SpitterPursuit},
    world::cell_of,
};
use bevy::gltf::Gltf;

/// Summary of one controlled Cell eviction pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellEvictionReport {
    pub evicted: usize,
    pub retained: usize,
}

/// Whether `entity` carries an active in-flight consequence whose state
/// cannot yet be safely replaced by an absent record without changing
/// gameplay outcomes or losing live deadlines.
pub fn is_in_flight_consequence(world: &World, entity: Entity) -> bool {
    if world.get::<Player>(entity).is_some()
        || world.get::<RangedShot>(entity).is_some()
        || world.get::<SpitProjectile>(entity).is_some()
        || world.get::<CorpseDrop>(entity).is_some()
        || world.get::<LootedCorpseFade>(entity).is_some()
        || world.get::<DeathLifetime>(entity).is_some()
    {
        return true;
    }
    let dead = world.get::<Dead>(entity).is_some();
    if dead {
        return false;
    }
    if world
        .get::<ActorStatuses>(entity)
        .is_some_and(|statuses| !statuses.is_empty())
    {
        return true;
    }
    world
        .get::<MeleePursuit>(entity)
        .is_some_and(|pursuit| !matches!(pursuit.phase, MeleePhase::Waiting))
        || world
            .get::<ChargerPursuit>(entity)
            .is_some_and(|pursuit| !matches!(pursuit.phase, ChargerPhase::Waiting))
        || world
            .get::<SpitterPursuit>(entity)
            .is_some_and(|pursuit| !matches!(pursuit.phase, SpitterPhase::Waiting))
        || world
            .get::<RangedAttack>(entity)
            .is_some_and(RangedAttack::engaged)
        || world
            .get::<BoundedFlight>(entity)
            .is_some_and(|flight| !matches!(flight.phase, FlightPhase::Patrol))
        || world
            .get::<SawjawFlight>(entity)
            .is_some_and(|flight| !matches!(flight.phase, SawjawPhase::Roosting))
}

/// Evict evictable gameplay entities currently positioned inside `cell`
/// of a resident `area`, preserving their exact live state by stable
/// gameplay identity so reloading the Cell restores them seamlessly.
///
/// Entities carrying in-flight consequences (projectiles, falling or fading
/// corpses, active statuses, or active pursuit/return) remain resident and
/// are counted in `CellEvictionReport::retained`.
pub fn evict_cell(
    world: &mut World,
    area: Area,
    cell: [i64; 2],
    width_m: f32,
) -> Result<CellEvictionReport, String> {
    // Validate width once up front.
    let _ = cell_of(Vec3::ZERO, width_m)?;
    let Some(instance) = find_area_instance(world, area) else {
        return Ok(CellEvictionReport::default());
    };
    let candidates: Vec<Entity> = {
        let mut query = world.query::<(Entity, &AreaMember, &Transform)>();
        query
            .iter(world)
            .filter_map(|(entity, member, transform)| {
                (member.0 == instance && cell_of(transform.translation, width_m).ok() == Some(cell))
                    .then_some(entity)
            })
            .collect()
    };
    let mut report = CellEvictionReport::default();
    let mut to_despawn = Vec::new();
    for entity in candidates {
        if world.get::<Player>(entity).is_some() {
            continue;
        }
        if is_in_flight_consequence(world, entity) {
            report.retained += 1;
            continue;
        }
        if !is_evictable_record_entity(world, entity) {
            continue;
        }
        capture_evicted_entity(world, area, entity);
        to_despawn.push(entity);
    }
    for entity in to_despawn {
        if world.despawn(entity) {
            report.evicted += 1;
        }
    }
    Ok(report)
}

/// Reconcile freshly spawned entities for `cell` against evicted records
/// and live entities in `area`, restoring evicted state seamlessly without
/// Area re-entry resets, duplicate spawns, loot re-rolls, XP, or discovery.
///
/// Returns the number of records restored or loose pickups respawned.
pub fn reload_cell_records(
    world: &mut World,
    area: Area,
    cell: [i64; 2],
    width_m: f32,
    fresh_entities: &[Entity],
) -> Result<usize, String> {
    let _ = cell_of(Vec3::ZERO, width_m)?;
    let fresh_set: std::collections::HashSet<Entity> = fresh_entities.iter().copied().collect();
    let mut restored = 0;
    let mut duplicates = Vec::new();

    // 1. Remove collected authored pickups from the fresh batch.
    if let Some(collected) = world.get_resource::<CollectedPickups>() {
        let collected_ids = collected.0.clone();
        for &entity in fresh_entities {
            if let Some(placed) = world.get::<PlacedPickup>(entity)
                && collected_ids.contains(&placed.id)
            {
                duplicates.push(entity);
            }
        }
    }

    // 2. Reconcile encounters, NPCs, and merchants.
    let (live_encounters, live_npcs) = existing_actor_ids(world, &fresh_set);
    for &entity in fresh_entities {
        if duplicates.contains(&entity) {
            continue;
        }
        if let Some(&id) = world.get::<EncounterId>(entity) {
            if live_encounters.contains(&id) {
                duplicates.push(entity);
                continue;
            }
            if apply_evicted_encounter(world, area, entity, id, cell, width_m)? {
                restored += 1;
            } else if has_evicted_encounter_elsewhere(world, area, id, cell, width_m)? {
                duplicates.push(entity);
            }
        }
        if let Some(&id) = world.get::<NpcId>(entity) {
            if live_npcs.contains(&id) {
                duplicates.push(entity);
                continue;
            }
            if apply_evicted_npc(world, area, entity, id, cell, width_m)? {
                restored += 1;
            } else if has_evicted_npc_elsewhere(world, area, id, cell, width_m)? {
                duplicates.push(entity);
                continue;
            }
        }
        if apply_evicted_merchant(world, area, entity) {
            restored += 1;
        }
    }

    for entity in duplicates {
        let _ = world.try_despawn(entity);
    }

    // 3. Respawn evicted loose pickups whose captured pose lies in `cell`.
    restored += respawn_evicted_pickups(world, area, cell, width_m)?;
    Ok(restored)
}

fn find_area_instance(world: &mut World, area: Area) -> Option<Entity> {
    world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
}

fn is_evictable_record_entity(world: &World, entity: Entity) -> bool {
    world.get::<EncounterId>(entity).is_some()
        || world.get::<NpcId>(entity).is_some_and(|_| {
            world.get::<FleeState>(entity).is_some()
                || world.get::<Homebound>(entity).is_some()
                || world.get::<Merchant>(entity).is_some()
        })
        || world.get::<Merchant>(entity).is_some()
        || (world.get::<Pickup>(entity).is_some()
            && world.get::<PickupArea>(entity).is_some()
            && world.get::<PlacedPickup>(entity).is_none())
}

fn capture_evicted_entity(world: &mut World, area: Area, entity: Entity) {
    let Some(transform) = world.get::<Transform>(entity).copied() else {
        return;
    };
    let encounter = world.get::<EncounterId>(entity).copied().and_then(|id| {
        let health = world.get::<Health>(entity)?;
        let loot = world.get::<CorpseLoot>(entity)?;
        let reward = world.get::<ExperienceReward>(entity)?;
        let class = *world.get::<EncounterClass>(entity)?;
        let dead = world.get::<Dead>(entity).is_some();
        let recovery = world.get::<HealthRecovery>(entity);
        let drop = world.get::<CorpseDrop>(entity).map(CorpseDrop::snapshot);
        Some((
            id,
            LiveEncounter {
                actor: LiveActor::capture(&transform, health, dead, recovery),
                class,
                corpse_loot: loot.stacks.clone(),
                player_contributed: reward.player_contributed,
                corpse_drop: drop,
            },
        ))
    });
    let npc = world.get::<NpcId>(entity).copied().and_then(|id| {
        let flee = world.get::<FleeState>(entity);
        let homebound = world.get::<Homebound>(entity);
        if flee.is_none() && homebound.is_none() {
            return None;
        }
        let health = world.get::<Health>(entity)?;
        let dead = world.get::<Dead>(entity).is_some();
        let recovery = world.get::<HealthRecovery>(entity);
        let loot = world.get::<CorpseLoot>(entity);
        let reward = world.get::<ExperienceReward>(entity);
        Some((
            id,
            LiveNpc {
                actor: LiveActor::capture(&transform, health, dead, recovery),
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
        ))
    });
    let merchant = world.get::<Merchant>(entity).cloned();
    let pickup = world
        .get::<Pickup>(entity)
        .copied()
        .filter(|_| world.get::<PlacedPickup>(entity).is_none())
        .zip(world.get::<PickupArea>(entity).copied())
        .map(|(stack, owner)| {
            (
                world.get::<LoosePickupId>(entity).copied(),
                SavedPickup {
                    stack,
                    area: owner.0,
                    position: transform.translation.to_array(),
                },
            )
        });

    let mut records = world.resource_mut::<LiveAreaRecords>();
    let evicted = records.evicted_mut(area);
    if let Some((id, record)) = encounter {
        evicted.state.encounters.insert(id, record);
    }
    if let Some((id, record)) = npc {
        evicted.state.npcs.insert(id, record);
    }
    if let Some(merchant) = merchant {
        evicted.state.merchants.insert(merchant.id(), merchant);
    }
    if let Some((id, saved)) = pickup {
        if let Some(id) = id {
            evicted.pickups.insert(id, saved);
        } else {
            evicted.unkeyed_pickups.push(saved);
        }
    }
}

fn existing_actor_ids(
    world: &mut World,
    fresh_set: &std::collections::HashSet<Entity>,
) -> (BTreeSet<EncounterId>, BTreeSet<NpcId>) {
    let mut encounters = BTreeSet::new();
    let mut query = world.query::<(Entity, &EncounterId)>();
    for (entity, &id) in query.iter(world) {
        if !fresh_set.contains(&entity) {
            encounters.insert(id);
        }
    }
    let mut npcs = BTreeSet::new();
    let mut query = world.query::<(Entity, &NpcId)>();
    for (entity, &id) in query.iter(world) {
        if !fresh_set.contains(&entity) {
            npcs.insert(id);
        }
    }
    (encounters, npcs)
}

fn apply_evicted_encounter(
    world: &mut World,
    area: Area,
    entity: Entity,
    id: EncounterId,
    cell: [i64; 2],
    width_m: f32,
) -> Result<bool, String> {
    let matches = world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .state
        .encounters
        .get(&id)
        .map(|record| cell_of(Vec3::from_array(record.actor.position), width_m))
        .transpose()?
        == Some(cell);
    if !matches {
        return Ok(false);
    }
    let record = world
        .resource_mut::<LiveAreaRecords>()
        .evicted_mut(area)
        .state
        .encounters
        .remove(&id)
        .expect("evicted encounter checked above");
    let regenerates = world.get::<HealthRecovery>(entity).is_some();
    restore_encounter_entity(
        world,
        entity,
        &record,
        false,
        regenerates,
        ActorRestoreMode::Cell,
    );
    Ok(true)
}

fn has_evicted_encounter_elsewhere(
    world: &World,
    area: Area,
    id: EncounterId,
    cell: [i64; 2],
    width_m: f32,
) -> Result<bool, String> {
    let Some(record) = world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .state
        .encounters
        .get(&id)
    else {
        return Ok(false);
    };
    Ok(cell_of(Vec3::from_array(record.actor.position), width_m)? != cell)
}

fn apply_evicted_npc(
    world: &mut World,
    area: Area,
    entity: Entity,
    id: NpcId,
    cell: [i64; 2],
    width_m: f32,
) -> Result<bool, String> {
    let matches = world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .state
        .npcs
        .get(&id)
        .map(|record| cell_of(Vec3::from_array(record.actor.position), width_m))
        .transpose()?
        == Some(cell);
    if !matches {
        return Ok(false);
    }
    let record = world
        .resource_mut::<LiveAreaRecords>()
        .evicted_mut(area)
        .state
        .npcs
        .remove(&id)
        .expect("evicted npc checked above");
    let regenerates = world.get::<HealthRecovery>(entity).is_some();
    restore_npc_entity(
        world,
        entity,
        id,
        &record,
        false,
        regenerates,
        ActorRestoreMode::Cell,
    );
    Ok(true)
}

fn has_evicted_npc_elsewhere(
    world: &World,
    area: Area,
    id: NpcId,
    cell: [i64; 2],
    width_m: f32,
) -> Result<bool, String> {
    let Some(record) = world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .state
        .npcs
        .get(&id)
    else {
        return Ok(false);
    };
    Ok(cell_of(Vec3::from_array(record.actor.position), width_m)? != cell)
}

fn apply_evicted_merchant(world: &mut World, area: Area, entity: Entity) -> bool {
    let by_npc = world
        .get::<NpcId>(entity)
        .map(|npc| ContentId::new(npc.key()));
    let by_component = world.get::<Merchant>(entity).map(Merchant::id);
    let record_id = {
        let merchants = &world
            .resource::<LiveAreaRecords>()
            .evicted(area)
            .state
            .merchants;
        by_npc
            .filter(|id| merchants.contains_key(id))
            .or_else(|| by_component.filter(|id| merchants.contains_key(id)))
    };
    let Some(id) = record_id else {
        return false;
    };
    let merchant = world
        .resource_mut::<LiveAreaRecords>()
        .evicted_mut(area)
        .state
        .merchants
        .remove(&id)
        .expect("evicted merchant checked above");
    world.entity_mut(entity).insert(merchant);
    true
}

fn respawn_evicted_pickups(
    world: &mut World,
    area: Area,
    cell: [i64; 2],
    width_m: f32,
) -> Result<usize, String> {
    let live_ids: BTreeSet<LoosePickupId> = {
        let mut query = world.query::<&LoosePickupId>();
        query.iter(world).copied().collect()
    };
    let live_unkeyed: Vec<SavedPickup> = {
        let mut query = world.query_filtered::<(
            &Pickup,
            &PickupArea,
            &Transform,
        ), (Without<PlacedPickup>, Without<LoosePickupId>)>();
        query
            .iter(world)
            .filter_map(|(stack, owner, transform)| {
                (owner.0 == area).then_some(SavedPickup {
                    stack: *stack,
                    area: owner.0,
                    position: transform.translation.to_array(),
                })
            })
            .collect()
    };

    let (keyed_to_spawn, unkeyed_to_spawn) = {
        let mut records = world.resource_mut::<LiveAreaRecords>();
        let evicted = records.evicted_mut(area);
        let mut keyed_keys = Vec::new();
        for (&id, saved) in &evicted.pickups {
            if cell_of(Vec3::from_array(saved.position), width_m)? == cell {
                keyed_keys.push(id);
            }
        }
        let mut keyed_to_spawn = Vec::new();
        for id in keyed_keys {
            if let Some(saved) = evicted.pickups.remove(&id)
                && !live_ids.contains(&id)
            {
                keyed_to_spawn.push((id, saved));
            }
        }
        let mut unkeyed_remaining = Vec::new();
        let mut unkeyed_to_spawn = Vec::new();
        let mut live_pool = live_unkeyed;
        for saved in std::mem::take(&mut evicted.unkeyed_pickups) {
            if cell_of(Vec3::from_array(saved.position), width_m)? == cell {
                if let Some(index) = live_pool.iter().position(|entry| entry == &saved) {
                    live_pool.remove(index);
                } else {
                    unkeyed_to_spawn.push(saved);
                }
            } else {
                unkeyed_remaining.push(saved);
            }
        }
        evicted.unkeyed_pickups = unkeyed_remaining;
        (keyed_to_spawn, unkeyed_to_spawn)
    };

    let count = keyed_to_spawn.len() + unkeyed_to_spawn.len();
    for (id, saved) in keyed_to_spawn {
        let (name, scene) = {
            let items = world.resource::<Items>();
            let assets = world.resource::<GameAssets>();
            let gltfs = world.resource::<Assets<Gltf>>();
            (
                items[saved.stack.item].name().to_owned(),
                pickup_scene(assets, gltfs, saved.stack.item),
            )
        };
        let mut commands = world.commands();
        spawn_pickup_with_id(
            &mut commands,
            scene,
            name,
            saved.stack,
            saved.area,
            saved.position.into(),
            id,
        );
    }
    for saved in unkeyed_to_spawn {
        let (name, scene) = {
            let items = world.resource::<Items>();
            let assets = world.resource::<GameAssets>();
            let gltfs = world.resource::<Assets<Gltf>>();
            (
                items[saved.stack.item].name().to_owned(),
                pickup_scene(assets, gltfs, saved.stack.item),
            )
        };
        let mut commands = world.commands();
        spawn_pickup_with_scene(
            &mut commands,
            scene,
            name,
            saved.stack,
            saved.area,
            saved.position.into(),
        );
    }
    world.flush();
    Ok(count)
}
