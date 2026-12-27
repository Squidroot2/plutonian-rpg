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
    content::{Enemies, Npcs},
    crossing::village::Homebound,
    enemy::{
        CorpseDrop, MeleePhase, MeleePursuit,
        ranged::{RangedAttack, SpitProjectile},
        spawn_variant,
    },
    guard::spawn_guard_post,
    gullet_moth::{BoundedFlight, FlightPhase},
    inventory::spawn_pickup_with_id,
    loading::EnemyVisuals,
    ranged::RangedShot,
    sawjaw::{SawjawFlight, SawjawPhase},
    spitter_roach::{SpitterPhase, SpitterPursuit},
    world::{cell_of, own_in_area},
};
use bevy::gltf::Gltf;

/// Generous horizontal/vertical actor half-extent added around a projectile's
/// swept corridor so an eligible target near the line of fire stays resident.
const TARGET_CORRIDOR_MARGIN_M: f32 = 1.5;

/// Summary of one controlled Cell eviction pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellEvictionReport {
    pub evicted: usize,
    pub retained: usize,
}

/// Stable identities of evicted actors whose captured pose lies inside a Cell.
///
/// Callers that spawn only the authored placements of a Cell must also check
/// this set so moved NPCs and standalone merchants whose authored placement
/// belongs to another Cell are reconstructed where they were evicted.
/// Encounters (`EncounterId::Added` and `EncounterId::Guard`) are additionally
/// reconstructed automatically by [`reload_cell_records`] when the required
/// catalog resources are present.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvictedCellActors {
    pub encounters: Vec<EncounterId>,
    pub npcs: Vec<NpcId>,
    pub merchants: Vec<ContentId>,
}

/// Return the evicted encounters, NPCs, and standalone merchants whose
/// captured pose lies inside `cell` of `area`.
pub fn evicted_actors_in_cell(
    world: &World,
    area: Area,
    cell: [i64; 2],
    width_m: f32,
) -> Result<EvictedCellActors, String> {
    let _ = cell_of(Vec3::ZERO, width_m)?;
    let evicted = world.resource::<LiveAreaRecords>().evicted(area);
    let mut actors = EvictedCellActors::default();
    for (&id, record) in &evicted.state.encounters {
        if cell_of(Vec3::from_array(record.actor.position), width_m)? == cell {
            actors.encounters.push(id);
        }
    }
    let mut npc_merchant_ids = BTreeSet::new();
    for (&id, record) in &evicted.state.npcs {
        if cell_of(Vec3::from_array(record.actor.position), width_m)? == cell {
            actors.npcs.push(id);
            npc_merchant_ids.insert(ContentId::new(id.key()));
        }
    }
    for (&id, &pos) in &evicted.merchant_positions {
        if !npc_merchant_ids.contains(&id) && cell_of(Vec3::from_array(pos), width_m)? == cell {
            actors.merchants.push(id);
        }
    }
    Ok(actors)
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
    if world.get::<Dead>(entity).is_some() {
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
/// corpses, active statuses, active pursuit/return, or living targets along
/// any active projectile's swept path) remain resident and are counted in
/// `CellEvictionReport::retained`.
pub fn evict_cell(
    world: &mut World,
    area: Area,
    cell: [i64; 2],
    width_m: f32,
) -> Result<CellEvictionReport, String> {
    let _ = cell_of(Vec3::ZERO, width_m)?;
    let Some(instance) = find_area_instance(world, area) else {
        return Ok(CellEvictionReport::default());
    };
    let corridors = active_projectile_corridors(world);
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
        if is_in_flight_consequence(world, entity)
            || is_projectile_target(world, entity, &corridors)
        {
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
/// Evicted encounters (`EncounterId::Added` and `EncounterId::Guard`) whose
/// captured pose lies in `cell` but were absent from `fresh_entities` are
/// reconstructed automatically when the world holds the catalog resources.
/// Callers should also query [`evicted_actors_in_cell`] to supply fresh
/// instances for moved NPCs and standalone merchants whose authored
/// placement belongs to another Cell.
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
                continue;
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
        if apply_evicted_merchant(world, area, entity, cell, width_m)? {
            restored += 1;
        } else if has_evicted_merchant_elsewhere(world, area, entity, cell, width_m)? {
            duplicates.push(entity);
        }
    }

    for entity in duplicates {
        let _ = world.try_despawn(entity);
    }

    // Reconstruct moved encounters whose captured pose lies in `cell` even
    // when the Cell loader only spawned authored placements for `cell`.
    restored += respawn_unmatched_encounters(world, area, cell, width_m, &live_encounters)?;
    restored += respawn_evicted_pickups(world, area, cell, width_m)?;
    Ok(restored)
}

fn active_projectile_corridors(world: &mut World) -> Vec<(Entity, Vec3, Vec3, f32)> {
    let mut corridors = Vec::new();
    let mut ranged = world.query::<(&RangedShot, &Transform)>();
    for (shot, transform) in ranged.iter(world) {
        corridors.push(shot.swept_corridor(transform.translation));
    }
    let mut spit = world.query::<(&SpitProjectile, &Transform)>();
    for (shot, transform) in spit.iter(world) {
        corridors.push(shot.swept_corridor(transform.translation));
    }
    corridors
}

fn is_projectile_target(
    world: &World,
    entity: Entity,
    corridors: &[(Entity, Vec3, Vec3, f32)],
) -> bool {
    if corridors.is_empty()
        || world.get::<Dead>(entity).is_some()
        || world.get::<Health>(entity).is_none()
    {
        return false;
    }
    let Some(transform) = world.get::<Transform>(entity) else {
        return false;
    };
    let point = transform.translation;
    corridors.iter().any(|&(source, start, end, radius)| {
        if entity == source {
            return false;
        }
        let max_dist = radius + TARGET_CORRIDOR_MARGIN_M;
        point_segment_distance_sq(point, start, end) <= max_dist * max_dist
    })
}

fn point_segment_distance_sq(point: Vec3, start: Vec3, end: Vec3) -> f32 {
    let segment = end - start;
    let len_sq = segment.length_squared();
    if len_sq <= f32::EPSILON {
        return point.distance_squared(start);
    }
    let t = ((point - start).dot(segment) / len_sq).clamp(0.0, 1.0);
    let closest = start + segment * t;
    point.distance_squared(closest)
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
        let id = merchant.id();
        evicted.state.merchants.insert(id, merchant);
        evicted
            .merchant_positions
            .insert(id, transform.translation.to_array());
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

fn merchant_record_id(world: &World, area: Area, entity: Entity) -> Option<ContentId> {
    let by_npc = world
        .get::<NpcId>(entity)
        .map(|npc| ContentId::new(npc.key()));
    let by_component = world.get::<Merchant>(entity).map(Merchant::id);
    let merchants = &world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .state
        .merchants;
    by_npc
        .filter(|id| merchants.contains_key(id))
        .or_else(|| by_component.filter(|id| merchants.contains_key(id)))
}

fn apply_evicted_merchant(
    world: &mut World,
    area: Area,
    entity: Entity,
    cell: [i64; 2],
    width_m: f32,
) -> Result<bool, String> {
    let Some(id) = merchant_record_id(world, area, entity) else {
        return Ok(false);
    };
    let pos_matches = match world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .merchant_positions
        .get(&id)
        .copied()
    {
        Some(pos) => cell_of(Vec3::from_array(pos), width_m)? == cell,
        None => true,
    };
    if !pos_matches {
        return Ok(false);
    }
    let mut records = world.resource_mut::<LiveAreaRecords>();
    let evicted = records.evicted_mut(area);
    let merchant = evicted
        .state
        .merchants
        .remove(&id)
        .expect("evicted merchant checked above");
    evicted.merchant_positions.remove(&id);
    world.entity_mut(entity).insert(merchant);
    Ok(true)
}

fn has_evicted_merchant_elsewhere(
    world: &World,
    area: Area,
    entity: Entity,
    cell: [i64; 2],
    width_m: f32,
) -> Result<bool, String> {
    let Some(id) = merchant_record_id(world, area, entity) else {
        return Ok(false);
    };
    let Some(pos) = world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .merchant_positions
        .get(&id)
        .copied()
    else {
        return Ok(false);
    };
    Ok(cell_of(Vec3::from_array(pos), width_m)? != cell)
}

fn respawn_unmatched_encounters(
    world: &mut World,
    area: Area,
    cell: [i64; 2],
    width_m: f32,
    live_encounters: &BTreeSet<EncounterId>,
) -> Result<usize, String> {
    let mut matching = Vec::new();
    for (&id, record) in &world
        .resource::<LiveAreaRecords>()
        .evicted(area)
        .state
        .encounters
    {
        if !live_encounters.contains(&id)
            && cell_of(Vec3::from_array(record.actor.position), width_m)? == cell
        {
            matching.push(id);
        }
    }
    let mut count = 0;
    for id in matching {
        let Some(entity) = spawn_encounter_from_catalog(world, area, id) else {
            continue;
        };
        world.flush();
        if apply_evicted_encounter(world, area, entity, id, cell, width_m)? {
            count += 1;
        }
    }
    Ok(count)
}

fn spawn_encounter_from_catalog(world: &mut World, area: Area, id: EncounterId) -> Option<Entity> {
    match id {
        EncounterId::Added(content_id) => {
            if !world.contains_resource::<Placements>()
                || !world.contains_resource::<Enemies>()
                || !world.contains_resource::<EnemyVisuals>()
            {
                return None;
            }
            world.resource_scope(|world, placements: Mut<Placements>| {
                let entry = placements
                    .encounters()
                    .find(|entry| entry.id == content_id && entry.area == area)?;
                world.resource_scope(|world, enemies: Mut<Enemies>| {
                    let definition = enemies.get(entry.enemy).ok()?;
                    world.resource_scope(|world, visuals: Mut<EnemyVisuals>| {
                        let chamber = entry
                            .chamber
                            .and_then(|chamber_id| placements.sawjaw_chamber(chamber_id));
                        let home = Transform::from_translation(entry.position.into())
                            .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()));
                        let mut commands = world.commands();
                        let entity = spawn_variant(
                            &mut commands,
                            &visuals,
                            definition,
                            home,
                            entry.area,
                            id,
                            entry.class(),
                            chamber,
                        );
                        own_in_area(&mut commands, entity, area);
                        Some(entity)
                    })
                })
            })
        }
        EncounterId::Guard(post) => {
            if area != Area::Surface
                || !world.contains_resource::<Placements>()
                || !world.contains_resource::<GameAssets>()
                || !world.contains_resource::<Assets<Gltf>>()
                || !world.contains_resource::<Enemies>()
                || !world.contains_resource::<crate::content::Npcs>()
                || !world.contains_resource::<Items>()
            {
                return None;
            }
            world.resource_scope(|world, placements: Mut<Placements>| {
                let entry = placements
                    .guard_posts()
                    .find(|entry| entry.post() == post)?;
                world.resource_scope(|world, assets: Mut<GameAssets>| {
                    world.resource_scope(|world, models: Mut<Assets<Gltf>>| {
                        world.resource_scope(|world, enemies: Mut<Enemies>| {
                            world.resource_scope(|world, npcs: Mut<Npcs>| {
                                world.resource_scope(|world, items: Mut<Items>| {
                                    let mut commands = world.commands();
                                    let entity = spawn_guard_post(
                                        &mut commands,
                                        entry,
                                        &assets,
                                        &models,
                                        &enemies,
                                        &npcs,
                                        &items,
                                    );
                                    own_in_area(&mut commands, entity, area);
                                    Some(entity)
                                })
                            })
                        })
                    })
                })
            })
        }
    }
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
