//! Game-side constructors turning borrowed enemy definitions into runtime values.

use super::{EnemyBehavior, EnemyDefinition, Items, loadout};
use crate::{
    attributes::AttributeRanks,
    combat::HealthRecovery,
    enemy::{EnemyBody, GroundMelee, GroundMovement},
    equipment::Equipment,
    inventory::Inventory,
};
use std::time::Duration;

pub fn enemy_body(definition: &EnemyDefinition) -> EnemyBody {
    EnemyBody {
        name: definition.name().to_owned(),
        level: definition.level(),
        health: definition
            .health()
            .expect("creature health must be validated at boot"),
        experience: definition.xp(),
        loot: definition.loot_table().to_vec(),
    }
}

/// Natural health regeneration for archetypes that recover while present.
///
/// Only the Broodmother regenerates; every other creature returns `None`
/// and keeps its current no-recovery behavior.
pub(crate) fn natural_regeneration(definition: &EnemyDefinition) -> Option<HealthRecovery> {
    match definition.behavior() {
        EnemyBehavior::Broodmother {
            regeneration_delay_seconds,
            regeneration_health_per_second,
            ..
        } => Some(HealthRecovery::new(
            Duration::try_from_secs_f32(*regeneration_delay_seconds)
                .expect("validated regeneration delay is positive and finite"),
            f64::from(*regeneration_health_per_second),
        )),
        _ => None,
    }
}

pub fn enemy_melee(definition: &EnemyDefinition, ground_offset: f32) -> GroundMelee {
    let (speed, bite) = match definition.behavior() {
        EnemyBehavior::Broodmother {
            speed_mps, bite, ..
        } => (*speed_mps, *bite),
        EnemyBehavior::Worm { speed_mps, bite }
        | EnemyBehavior::Centiworm { speed_mps, bite }
        | EnemyBehavior::GulletMoth { speed_mps, bite }
        | EnemyBehavior::Sawjaw { speed_mps, bite }
        | EnemyBehavior::Roach { speed_mps, bite } => (*speed_mps, *bite),
        _ => unreachable!("only biting creatures use this attack configuration"),
    };
    GroundMelee {
        body: enemy_body(definition),
        movement: GroundMovement::new(speed, ground_offset),
        bite,
    }
}

pub(crate) fn guard_role(definition: &EnemyDefinition) -> (&str, f32, u16) {
    match definition.behavior() {
        EnemyBehavior::Guard { speed_mps } => (definition.name(), *speed_mps, definition.xp()),
        _ => unreachable!("the placement must assign a validated guard role"),
    }
}

/// The starting attributes and worn equipment of a Clan fighter,
/// built under the same equip rules as an NPC loadout.
pub fn clan_loadout(
    definition: &EnemyDefinition,
    items: &Items,
) -> Result<(AttributeRanks, Inventory, Equipment), String> {
    let (authored, plan) = definition.plan_clan_loadout(items)?;
    let ranks = loadout::attribute_ranks(&authored)?;
    let (bag, worn) = loadout::materialize_loadout(&plan, &ranks, items);
    Ok((ranks, bag, worn))
}
