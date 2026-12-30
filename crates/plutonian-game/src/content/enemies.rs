use super::{
    ActorRanks, Catalog, ContentId, GearEntry, Items, LoadoutPlan, StackPolicy,
    loadout::{attribute_ranks, materialize_loadout},
    plan_loadout, positive,
};
use crate::{
    attributes::AttributeRanks,
    charger_roach::Charge,
    combat::HealthRecovery,
    enemy::{Bite, EnemyBody, GroundMelee, GroundMovement, LootEntry, LootReward, ranged::Spit},
    equipment::{Equipment, EquipmentSlot},
    inventory::{Inventory, Pickup},
    level::{Level, MAX_LEVEL},
    spitter_roach::SpitterConfig,
};
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, time::Duration};
use strum::VariantArray;

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum EnemyArchetype {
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
    ClanCaster,
    ClanHunter,
}

impl EnemyArchetype {
    pub const fn id(self) -> ContentId {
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
            Self::ClanCaster => "clan_caster",
            Self::ClanHunter => "clan_hunter",
        })
    }

    /// Whether this archetype is a camp fighter spawned by the Clan
    /// module rather than by the creature spawner.
    pub(crate) const fn is_clan(self) -> bool {
        matches!(self, Self::ClanCaster | Self::ClanHunter)
    }
}

#[derive(Asset, TypePath, Resource, Clone)]
pub struct Enemies(BTreeMap<ContentId, EnemyDefinition>);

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
    pub fn get(&self, id: ContentId) -> Result<&EnemyDefinition, String> {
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

    #[cfg(test)]
    pub(crate) fn clan_ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.0
            .iter()
            .filter(|(_, entry)| entry.archetype().is_clan())
            .map(|(&id, _)| id)
    }

    #[cfg(test)]
    pub(crate) fn authored_clan_gear(&self, id: ContentId) -> &[GearEntry] {
        match &self.0[&id].behavior {
            Behavior::ClanCaster { equipment, .. } | Behavior::ClanHunter { equipment, .. } => {
                equipment
            }
            _ => unreachable!("only Clan fighters carry an authored loadout"),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_test_clan_loadout(
        &mut self,
        id: ContentId,
        strength: u8,
        marksmanship: u8,
        gear: Vec<GearEntry>,
    ) {
        let entry = self.0.get_mut(&id).expect("shipped clan fighter");
        let (attributes, equipment) = match &mut entry.behavior {
            Behavior::ClanCaster {
                attributes,
                equipment,
                ..
            }
            | Behavior::ClanHunter {
                attributes,
                equipment,
                ..
            } => (attributes, equipment),
            _ => unreachable!("only Clan fighters carry an authored loadout"),
        };
        attributes.set_loadout_ranks(strength, marksmanship);
        *equipment = gear;
    }

    /// Every Power a Clan Caster is authored to cast must exist, and
    /// its starting Focus must meet each Power's minimum, so a catalog
    /// rename or Focus retune fails boot instead of stranding the
    /// Caster as a passive statue whose casts silently refuse.
    pub(crate) fn validate_powers(
        &self,
        items: &Items,
        powers: &super::Powers,
    ) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            if entry.archetype() != EnemyArchetype::ClanCaster {
                continue;
            }
            let (ranks, _) = entry
                .plan_clan_loadout(items)
                .map_err(|error| format!("{} entry {id}: {error}", Self::PATH))?;
            let focus = ranks.rank(crate::attributes::AttributeId::Focus);
            for power_id in CLAN_CASTER_POWERS {
                let power = powers
                    .get(power_id)
                    .map_err(|error| format!("{} entry {id}: {error}", Self::PATH))?;
                if focus < power.min_focus {
                    return Err(format!(
                        "{} entry {id}: starting Focus {focus} cannot cast {power_id} (minimum {})",
                        Self::PATH,
                        power.min_focus
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnemyDefinition {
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

#[derive(Clone, Deserialize)]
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
    ClanCaster {
        speed_mps: f32,
        preferred_range_m: f32,
        sight_m: f32,
        leash_m: f32,
        heal_below_health_fraction: f32,
        recovery_seconds: f32,
        attributes: ActorRanks,
        equipment: Vec<GearEntry>,
    },
    ClanHunter {
        speed_mps: f32,
        sight_m: f32,
        leash_m: f32,
        attributes: ActorRanks,
        equipment: Vec<GearEntry>,
    },
}

/// The Powers every Clan Caster learns, shared by its AI controller
/// and catalog validation so the two cannot drift apart.
pub(crate) const CLAN_CASTER_POWERS: [ContentId; 2] =
    [ContentId::new("crystal_bolt"), ContentId::new("heal")];

/// Movement and casting tuning for one Clan Caster definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClanCasterConfig {
    pub speed_mps: f32,
    /// Comfortable casting distance the Caster holds from its target.
    pub preferred_range_m: f32,
    pub sight_m: f32,
    /// How far from home the Caster will pursue and search.
    pub leash_m: f32,
    /// Cast `Heal` only at or below this share of maximum health.
    pub heal_below_health_fraction: f32,
    /// Planted pause after a cast completes before the next one starts.
    pub recovery_seconds: f32,
}

/// Movement tuning for one Clan Hunter definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClanHunterConfig {
    pub speed_mps: f32,
    pub sight_m: f32,
    pub leash_m: f32,
}

impl EnemyDefinition {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn level(&self) -> Level {
        self.level
    }

    pub fn xp(&self) -> u16 {
        self.xp
    }

    pub fn archetype(&self) -> EnemyArchetype {
        match &self.behavior {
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
            Behavior::ClanCaster { .. } => EnemyArchetype::ClanCaster,
            Behavior::ClanHunter { .. } => EnemyArchetype::ClanHunter,
        }
    }

    pub fn loot_table(&self) -> &[LootEntry] {
        &self.loot
    }

    pub fn body(&self) -> EnemyBody {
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
        match &self.behavior {
            Behavior::Broodmother {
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

    pub fn melee(&self, ground_offset: f32) -> GroundMelee {
        let (speed, bite) = match &self.behavior {
            Behavior::Broodmother {
                speed_mps, bite, ..
            } => (*speed_mps, *bite),
            Behavior::Worm { speed_mps, bite }
            | Behavior::Centiworm { speed_mps, bite }
            | Behavior::GulletMoth { speed_mps, bite }
            | Behavior::Sawjaw { speed_mps, bite }
            | Behavior::Roach { speed_mps, bite } => (*speed_mps, *bite),
            _ => unreachable!("only biting creatures use this attack configuration"),
        };
        GroundMelee {
            body: self.body(),
            movement: GroundMovement::new(speed, ground_offset),
            bite,
        }
    }

    pub(crate) fn guard_role(&self) -> (&str, f32, u16) {
        match &self.behavior {
            Behavior::Guard { speed_mps } => (&self.name, *speed_mps, self.xp),
            _ => unreachable!("the placement must assign a validated guard role"),
        }
    }

    pub fn clan_caster_config(&self) -> ClanCasterConfig {
        match &self.behavior {
            Behavior::ClanCaster {
                speed_mps,
                preferred_range_m,
                sight_m,
                leash_m,
                heal_below_health_fraction,
                recovery_seconds,
                ..
            } => ClanCasterConfig {
                speed_mps: *speed_mps,
                preferred_range_m: *preferred_range_m,
                sight_m: *sight_m,
                leash_m: *leash_m,
                heal_below_health_fraction: *heal_below_health_fraction,
                recovery_seconds: *recovery_seconds,
            },
            _ => unreachable!("only Clan Casters use casting tuning"),
        }
    }

    pub fn clan_hunter_config(&self) -> ClanHunterConfig {
        match &self.behavior {
            Behavior::ClanHunter {
                speed_mps,
                sight_m,
                leash_m,
                ..
            } => ClanHunterConfig {
                speed_mps: *speed_mps,
                sight_m: *sight_m,
                leash_m: *leash_m,
            },
            _ => unreachable!("only Clan Hunters use melee escort tuning"),
        }
    }

    /// Validate a Clan fighter's starting attributes and equipment without
    /// constructing live containers.
    fn plan_clan_loadout(&self, items: &Items) -> Result<(AttributeRanks, LoadoutPlan), String> {
        let (attributes, equipment) = match &self.behavior {
            Behavior::ClanCaster {
                attributes,
                equipment,
                ..
            }
            | Behavior::ClanHunter {
                attributes,
                equipment,
                ..
            } => (attributes, equipment),
            _ => unreachable!("only Clan fighters carry an authored loadout"),
        };
        let ranks = attribute_ranks(attributes)?;
        let plan = plan_loadout(
            equipment,
            attributes.loadout(),
            &[],
            items,
            "equipment",
            "inventory",
            StackPolicy::Ordinary,
        )?;
        Ok((ranks, plan))
    }

    /// The starting attributes and worn equipment of a Clan fighter,
    /// built under the same equip rules as an NPC loadout.
    pub fn clan_loadout(
        &self,
        items: &Items,
    ) -> Result<(AttributeRanks, Inventory, Equipment), String> {
        let (ranks, plan) = self.plan_clan_loadout(items)?;
        let (bag, worn) = materialize_loadout(&plan, &ranks, items);
        Ok((ranks, bag, worn))
    }

    pub fn spitter_config(&self) -> SpitterConfig {
        match &self.behavior {
            Behavior::SpitterRoach {
                speed_mps,
                preferred_range_m,
                spit,
            } => SpitterConfig {
                speed: *speed_mps,
                preferred_range: *preferred_range_m,
                spit: *spit,
            },
            _ => unreachable!("only Spitter roaches use mobile spit attacks"),
        }
    }

    pub fn spit(&self) -> Spit {
        match &self.behavior {
            Behavior::Hushcap { spit } => *spit,
            _ => unreachable!("only Hushcaps use spit attacks"),
        }
    }

    pub fn charge(&self) -> Charge {
        match &self.behavior {
            Behavior::ChargerRoach { charge } => *charge,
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
            if self.archetype().is_clan() {
                if self.health.is_some() {
                    return Err("Clan health comes from the authored attributes".into());
                }
            } else if self.health.is_none_or(|health| health == 0) {
                return Err("Creatures need positive health".into());
            }
            for (index, entry) in self.loot.iter().enumerate() {
                let label = match entry.reward {
                    LootReward::Item(item) => {
                        items
                            .validate_stack(Pickup {
                                item,
                                quantity: entry.min,
                            })
                            .map_err(|error| format!("loot entry {index} ({item}): {error}"))?;
                        item.to_string()
                    }
                    LootReward::Scrip => "scrip".into(),
                };
                if entry.min == 0
                    || entry.max < entry.min
                    || !entry.chance.is_finite()
                    || entry.chance <= 0.0
                    || entry.chance > 1.0
                {
                    return Err(format!(
                        "loot entry {index} ({label}): invalid quantity range {}..={} or chance {}",
                        entry.min, entry.max, entry.chance
                    ));
                }
            }
        }
        let valid = match &self.behavior {
            Behavior::Broodmother {
                speed_mps,
                bite,
                regeneration_delay_seconds,
                regeneration_health_per_second,
            } => {
                positive(*speed_mps)
                    && bite.is_valid()
                    && positive(*regeneration_delay_seconds)
                    && positive(*regeneration_health_per_second)
            }
            Behavior::Worm { speed_mps, bite }
            | Behavior::Centiworm { speed_mps, bite }
            | Behavior::GulletMoth { speed_mps, bite }
            | Behavior::Sawjaw { speed_mps, bite }
            | Behavior::Roach { speed_mps, bite } => positive(*speed_mps) && bite.is_valid(),
            Behavior::ChargerRoach { charge } => charge.is_valid(),
            Behavior::SpitterRoach {
                speed_mps,
                preferred_range_m,
                spit,
            } => SpitterConfig {
                speed: *speed_mps,
                preferred_range: *preferred_range_m,
                spit: *spit,
            }
            .is_valid(),
            Behavior::Guard { speed_mps } => positive(*speed_mps),
            Behavior::Hushcap { spit } => spit.is_valid(),
            Behavior::ClanCaster {
                speed_mps,
                preferred_range_m,
                sight_m,
                leash_m,
                heal_below_health_fraction,
                recovery_seconds,
                ..
            } => {
                let (_, plan) = self.plan_clan_loadout(items)?;
                positive(*speed_mps)
                    && positive(*preferred_range_m)
                    && positive(*sight_m)
                    && positive(*leash_m)
                    && preferred_range_m < sight_m
                    && preferred_range_m < leash_m
                    && *heal_below_health_fraction > 0.0
                    && *heal_below_health_fraction <= 1.0
                    && positive(*recovery_seconds)
                    && plan.get(EquipmentSlot::Body).is_some()
            }
            Behavior::ClanHunter {
                speed_mps,
                sight_m,
                leash_m,
                ..
            } => {
                let (_, plan) = self.plan_clan_loadout(items)?;
                positive(*speed_mps)
                    && positive(*sight_m)
                    && positive(*leash_m)
                    && sight_m <= leash_m
                    && plan
                        .get(EquipmentSlot::MainHand)
                        .is_some_and(|item| items[item].attack().is_some())
            }
        };
        valid
            .then_some(())
            .ok_or_else(|| "Invalid movement or attack tuning".into())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_enemies() -> &'static Enemies {
    static ENEMIES: std::sync::OnceLock<Enemies> = std::sync::OnceLock::new();
    ENEMIES.get_or_init(|| {
        let enemies: Enemies = plutonian_content::test_support::read_shipped();
        enemies
            .validate(super::test_items())
            .expect("shipped enemies must validate");
        enemies
            .validate_powers(super::test_items(), super::test_powers())
            .expect("shipped clan casters must meet their Powers");
        enemies
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORM: ContentId = ContentId::new("ice_worm");

    /// The shipped enemies after `mutate` edits one definition, and the
    /// rejection they must produce.
    fn rejection(mutate: impl FnOnce(&mut EnemyDefinition)) -> String {
        let mut enemies = test_enemies().clone();
        mutate(enemies.0.get_mut(&WORM).expect("the shipped ice worm"));
        let error = enemies
            .validate(crate::content::test_items())
            .expect_err("an invalid enemy must fail validation");
        assert!(
            error.contains(Enemies::PATH) && error.contains(WORM.as_str()),
            "{error}"
        );
        error
    }

    /// A level as a catalog file would author it, unchecked.
    fn authored_level(value: u32) -> Level {
        let text = value.to_string();
        let mut deserializer = ron::Deserializer::from_str(&text).expect("a number parses");
        Level::deserialize_number(&mut deserializer).expect("a number is a raw level")
    }

    #[test]
    fn invalid_enemy_levels_and_rewards_are_rejected() {
        for level in [0, MAX_LEVEL + 1] {
            let error = rejection(|enemy| enemy.level = authored_level(level));
            assert!(error.contains("level"), "{error}");
        }
        rejection(|enemy| enemy.xp = 0);
    }

    #[test]
    fn invalid_loot_entries_are_rejected_naming_the_entry_and_reward() {
        for (entry, reward) in [
            (
                r#"(reward: Item("missing_item"), min: 1, max: 1, chance: 1.0)"#,
                "missing_item",
            ),
            (
                r#"(reward: Item("worm_meat"), min: 1, max: 1, chance: 0.0)"#,
                "worm_meat",
            ),
            (
                r#"(reward: Item("worm_meat"), min: 1, max: 1, chance: 1.1)"#,
                "worm_meat",
            ),
            (
                r#"(reward: Item("worm_meat"), min: 0, max: 1, chance: 1.0)"#,
                "worm_meat",
            ),
            (
                r#"(reward: Item("worm_meat"), min: 2, max: 1, chance: 1.0)"#,
                "worm_meat",
            ),
            ("(reward: Scrip, min: 0, max: 5, chance: 0.5)", "scrip"),
            ("(reward: Scrip, min: 6, max: 5, chance: 0.5)", "scrip"),
            ("(reward: Scrip, min: 1, max: 5, chance: 0.0)", "scrip"),
            ("(reward: Scrip, min: 1, max: 5, chance: 1.1)", "scrip"),
        ] {
            let loot: LootEntry = ron::from_str(entry).expect("an invalid entry still parses");
            let error = rejection(|enemy| enemy.loot = vec![loot]);
            assert!(
                error.contains("loot entry 0") && error.contains(reward),
                "{entry}: {error}"
            );
        }
    }
}
