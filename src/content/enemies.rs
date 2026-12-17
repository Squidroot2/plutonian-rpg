use super::{Catalog, ContentId, Items, positive};
use crate::{
    charger_roach::Charge,
    combat::HealthRecovery,
    enemy::{Bite, EnemyBody, GroundMelee, GroundMovement, LootEntry, ranged::Spit},
    inventory::Pickup,
    level::{Level, MAX_LEVEL},
    spitter_roach::SpitterConfig,
};
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, time::Duration};
use strum::VariantArray;

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(crate) enum EnemyArchetype {
    Worm,
    Centiworm,
    GulletMoth,
    Sawjaw,
    Broodmother,
    Roach,
    ChargerRoach,
    SpitterRoach,
    Hushcap,
    Guard,
}

impl EnemyArchetype {
    pub(crate) const fn id(self) -> ContentId {
        ContentId::new(match self {
            Self::Worm => "ice_worm",
            Self::Centiworm => "centiworm",
            Self::GulletMoth => "gullet_moth",
            Self::Sawjaw => "sawjaw",
            Self::Broodmother => "broodmother",
            Self::Roach => "relay_roach",
            Self::ChargerRoach => "charger_roach",
            Self::SpitterRoach => "spitter_roach",
            Self::Hushcap => "hushcap",
            Self::Guard => "outpost_guard",
        })
    }
}

#[derive(Asset, TypePath, Resource, Clone)]
pub(crate) struct Enemies(BTreeMap<ContentId, EnemyDefinition>);

impl<'de> Deserialize<'de> for Enemies {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let entries = Vec::<EnemyDefinition>::deserialize(deserializer)?;
        let mut definitions = BTreeMap::new();
        for entry in entries {
            let id = entry.id;
            if definitions.insert(id, entry).is_some() {
                return Err(D::Error::custom(format!("Duplicate enemy ID {id}")));
            }
        }
        Ok(Self(definitions))
    }
}

impl Catalog for Enemies {
    const PATH: &'static str = "data://enemies/catalog.enemy.ron";
    const EXTENSION: &'static str = "enemy.ron";
}

impl Enemies {
    pub(crate) fn get(&self, id: ContentId) -> Result<&EnemyDefinition, String> {
        self.0
            .get(&id)
            .ok_or_else(|| format!("Missing enemy definition {id}"))
    }

    pub(crate) fn validate(&self, items: &Items) -> Result<(), String> {
        for &archetype in EnemyArchetype::VARIANTS {
            let id = archetype.id();
            let entry = self
                .get(id)
                .map_err(|error| format!("{}: {error}", Self::PATH))?;
            if entry.archetype() != archetype {
                return Err(format!("{} entry {id} must use {archetype:?}", Self::PATH));
            }
        }
        for (&id, entry) in &self.0 {
            entry
                .validate(items)
                .map_err(|error| format!("{} entry {id}: {error}", Self::PATH))?;
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnemyDefinition {
    id: ContentId,
    #[serde(deserialize_with = "Level::deserialize_number")]
    level: Level,
    name: String,
    #[serde(default, deserialize_with = "present")]
    health: Option<u16>,
    xp: u16,
    #[serde(default)]
    loot: Vec<LootEntry>,
    behavior: Behavior,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
enum Behavior {
    Worm {
        speed_mps: f32,
        bite: Bite,
    },
    Centiworm {
        speed_mps: f32,
        bite: Bite,
    },
    GulletMoth {
        speed_mps: f32,
        bite: Bite,
    },
    Sawjaw {
        speed_mps: f32,
        bite: Bite,
    },
    Broodmother {
        speed_mps: f32,
        bite: Bite,
        regeneration_delay_seconds: f32,
        regeneration_health_per_second: f32,
    },
    Roach {
        speed_mps: f32,
        bite: Bite,
    },
    ChargerRoach {
        charge: Charge,
    },
    SpitterRoach {
        speed_mps: f32,
        preferred_range_m: f32,
        spit: Spit,
    },
    Hushcap {
        spit: Spit,
    },
    Guard {
        speed_mps: f32,
    },
}

impl EnemyDefinition {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn level(&self) -> Level {
        self.level
    }

    pub(crate) fn xp(&self) -> u16 {
        self.xp
    }

    pub(crate) fn archetype(&self) -> EnemyArchetype {
        match self.behavior {
            Behavior::Worm { .. } => EnemyArchetype::Worm,
            Behavior::Centiworm { .. } => EnemyArchetype::Centiworm,
            Behavior::GulletMoth { .. } => EnemyArchetype::GulletMoth,
            Behavior::Sawjaw { .. } => EnemyArchetype::Sawjaw,
            Behavior::Broodmother { .. } => EnemyArchetype::Broodmother,
            Behavior::Roach { .. } => EnemyArchetype::Roach,
            Behavior::ChargerRoach { .. } => EnemyArchetype::ChargerRoach,
            Behavior::SpitterRoach { .. } => EnemyArchetype::SpitterRoach,
            Behavior::Hushcap { .. } => EnemyArchetype::Hushcap,
            Behavior::Guard { .. } => EnemyArchetype::Guard,
        }
    }

    pub(crate) fn loot_table(&self) -> &[LootEntry] {
        &self.loot
    }

    pub(crate) fn body(&self) -> EnemyBody {
        EnemyBody {
            name: self.name.clone(),
            level: self.level,
            health: self
                .health
                .expect("creature health must be validated at boot"),
            experience: self.xp,
            loot: self.loot.clone(),
        }
    }

    /// Natural health regeneration for archetypes that recover while present.
    ///
    /// Only the Broodmother regenerates; every other creature returns `None`
    /// and keeps its current no-recovery behavior.
    pub(crate) fn natural_regeneration(&self) -> Option<HealthRecovery> {
        match self.behavior {
            Behavior::Broodmother {
                regeneration_delay_seconds,
                regeneration_health_per_second,
                ..
            } => Some(HealthRecovery::new(
                Duration::try_from_secs_f32(regeneration_delay_seconds)
                    .expect("validated regeneration delay is positive and finite"),
                f64::from(regeneration_health_per_second),
            )),
            _ => None,
        }
    }

    pub(crate) fn melee(&self, ground_offset: f32) -> GroundMelee {
        let (speed, bite) = match self.behavior {
            Behavior::Broodmother {
                speed_mps, bite, ..
            } => (speed_mps, bite),
            Behavior::Worm { speed_mps, bite }
            | Behavior::Centiworm { speed_mps, bite }
            | Behavior::GulletMoth { speed_mps, bite }
            | Behavior::Sawjaw { speed_mps, bite }
            | Behavior::Roach { speed_mps, bite } => (speed_mps, bite),
            _ => unreachable!("only biting creatures use this attack configuration"),
        };
        GroundMelee {
            body: self.body(),
            movement: GroundMovement::new(speed, ground_offset),
            bite,
        }
    }

    pub(crate) fn guard_role(&self) -> (&str, f32, u16) {
        match self.behavior {
            Behavior::Guard { speed_mps } => (&self.name, speed_mps, self.xp),
            _ => unreachable!("the placement must assign a validated guard role"),
        }
    }

    pub(crate) fn spitter_config(&self) -> SpitterConfig {
        match self.behavior {
            Behavior::SpitterRoach {
                speed_mps,
                preferred_range_m,
                spit,
            } => SpitterConfig {
                speed: speed_mps,
                preferred_range: preferred_range_m,
                spit,
            },
            _ => unreachable!("only Spitter roaches use mobile spit attacks"),
        }
    }

    pub(crate) fn spit(&self) -> Spit {
        match self.behavior {
            Behavior::Hushcap { spit } => spit,
            _ => unreachable!("only Hushcaps use spit attacks"),
        }
    }

    pub(crate) fn charge(&self) -> Charge {
        match self.behavior {
            Behavior::ChargerRoach { charge } => charge,
            _ => unreachable!("only Charger roaches use charge attacks"),
        }
    }

    fn validate(&self, items: &Items) -> Result<(), String> {
        if !self.level.is_valid() {
            return Err(format!("Enemy level must be in 1..={MAX_LEVEL}"));
        }
        if self.name.trim().is_empty() || self.xp == 0 {
            return Err("Name and positive XP are required".into());
        }
        if self.archetype() == EnemyArchetype::Guard {
            if self.health.is_some() || !self.loot.is_empty() {
                return Err(
                    "Guard health and loot come from the NPC's attributes and loadout".into(),
                );
            }
        } else {
            if self.health.is_none_or(|health| health == 0) {
                return Err("Creatures need positive health".into());
            }
            for (index, entry) in self.loot.iter().enumerate() {
                items
                    .validate_stack(Pickup {
                        item: entry.item,
                        quantity: entry.min,
                    })
                    .map_err(|error| format!("loot entry {index} ({}): {error}", entry.item))?;
                if entry.max < entry.min
                    || !entry.chance.is_finite()
                    || entry.chance <= 0.0
                    || entry.chance > 1.0
                {
                    return Err(format!(
                        "loot entry {index} ({}): invalid quantity range {}..={} or chance {}",
                        entry.item, entry.min, entry.max, entry.chance
                    ));
                }
            }
        }
        let valid = match self.behavior {
            Behavior::Broodmother {
                speed_mps,
                bite,
                regeneration_delay_seconds,
                regeneration_health_per_second,
            } => {
                positive(speed_mps)
                    && bite.is_valid()
                    && positive(regeneration_delay_seconds)
                    && positive(regeneration_health_per_second)
            }
            Behavior::Worm { speed_mps, bite }
            | Behavior::Centiworm { speed_mps, bite }
            | Behavior::GulletMoth { speed_mps, bite }
            | Behavior::Sawjaw { speed_mps, bite }
            | Behavior::Roach { speed_mps, bite } => positive(speed_mps) && bite.is_valid(),
            Behavior::ChargerRoach { charge } => charge.is_valid(),
            Behavior::SpitterRoach {
                speed_mps,
                preferred_range_m,
                spit,
            } => SpitterConfig {
                speed: speed_mps,
                preferred_range: preferred_range_m,
                spit,
            }
            .is_valid(),
            Behavior::Guard { speed_mps } => positive(speed_mps),
            Behavior::Hushcap { spit } => spit.is_valid(),
        };
        valid
            .then_some(())
            .ok_or_else(|| "Invalid movement or attack tuning".into())
    }
}

#[cfg(test)]
pub(crate) fn test_enemies() -> &'static Enemies {
    static ENEMIES: std::sync::OnceLock<Enemies> = std::sync::OnceLock::new();
    ENEMIES.get_or_init(|| {
        let enemies: Enemies = ron::from_str(include_str!("../../data/enemies/catalog.enemy.ron"))
            .expect("shipped enemy catalog must parse");
        enemies
            .validate(super::test_items())
            .expect("shipped enemies must validate");
        enemies
    })
}
