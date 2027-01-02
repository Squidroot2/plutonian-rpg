//! Authored enemy definitions and their static checks. Spawning, combat and
//! loot rolls belong to gameplay.

use crate::{
    ActorCapability, ActorKind, ActorRanks, AttributeId, Bite, Catalog, Charge, ContentId,
    EquipmentSlot, GearEntry, Items, Level, LoadoutPlan, LootEntry, LootReward, MAX_LEVEL, Pickup,
    PowerTargeting, Powers, Spit, SpitterConfig, StackPolicy, Statuses, attacks::require_positive,
    plan_loadout,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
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
    FrostPuff,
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
            Self::FrostPuff => "frost_puff",
            Self::Guard => "outpost_guard",
            Self::ClanCaster => "clan_caster",
            Self::ClanHunter => "clan_hunter",
        })
    }

    /// Whether this archetype is a camp fighter spawned by the Clan
    /// module rather than by the creature spawner.
    pub const fn is_clan(self) -> bool {
        matches!(self, Self::ClanCaster | Self::ClanHunter)
    }

    /// Whether this archetype is non-hostile wildlife that flees rather than attacks.
    pub const fn is_passive(self) -> bool {
        matches!(self, Self::FrostPuff)
    }
}

/// Authored enemy definitions loaded from `data://enemies/catalog.enemy.ron`.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone)]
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

    pub fn validate(&self, items: &Items) -> Result<(), String> {
        for &archetype in EnemyArchetype::VARIANTS {
            let id = archetype.id();
            let entry = self.get(id)?;
            if entry.archetype() != archetype {
                return Err(format!("entry {id} must use {archetype:?}"));
            }
        }
        for (&id, entry) in &self.0 {
            entry
                .validate(items)
                .map_err(|error| format!("entry {id}: {error}"))?;
        }
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn clan_ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.0
            .iter()
            .filter(|(_, entry)| entry.archetype().is_clan())
            .map(|(&id, _)| id)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn authored_clan_gear(&self, id: ContentId) -> &[GearEntry] {
        match &self.0[&id].behavior {
            EnemyBehavior::ClanCaster { equipment, .. }
            | EnemyBehavior::ClanHunter { equipment, .. } => equipment,
            _ => unreachable!("only Clan fighters carry an authored loadout"),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_test_clan_loadout(
        &mut self,
        id: ContentId,
        strength: u8,
        marksmanship: u8,
        gear: Vec<GearEntry>,
    ) {
        let entry = self.0.get_mut(&id).expect("shipped clan fighter");
        let (attributes, equipment) = match &mut entry.behavior {
            EnemyBehavior::ClanCaster {
                attributes,
                equipment,
                ..
            }
            | EnemyBehavior::ClanHunter {
                attributes,
                equipment,
                ..
            } => (attributes, equipment),
            _ => unreachable!("only Clan fighters carry an authored loadout"),
        };
        attributes.set_loadout_ranks(strength, marksmanship);
        *equipment = gear;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_test_clan_caster_powers(&mut self, id: ContentId, powers: Vec<ContentId>) {
        let entry = self.0.get_mut(&id).expect("shipped clan caster");
        match &mut entry.behavior {
            EnemyBehavior::ClanCaster {
                powers: authored, ..
            } => *authored = powers,
            _ => unreachable!("only Clan Casters carry authored Powers"),
        }
    }

    /// Every Power a Clan Caster is authored to cast must exist, use a
    /// supported casting behavior, and require no more Focus than its
    /// starting rank, so a catalog rename or Focus retune fails boot
    /// instead of stranding the Caster with unusable casts.
    pub fn validate_powers(&self, items: &Items, powers: &Powers) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            if entry.archetype() != EnemyArchetype::ClanCaster {
                continue;
            }
            let (ranks, _) = entry
                .plan_clan_loadout(items)
                .map_err(|error| format!("entry {id}: {error}"))?;
            let focus = ranks.rank(AttributeId::Focus);
            let authored_powers = entry.clan_caster_powers();
            if authored_powers.is_empty() {
                return Err(format!(
                    "entry {id}: field powers: a Clan Caster must know at least one Power"
                ));
            }
            let mut seen = BTreeSet::new();
            for &power_id in authored_powers {
                if !seen.insert(power_id) {
                    return Err(format!(
                        "entry {id}: field powers: duplicate Power {power_id}"
                    ));
                }
                let power = powers
                    .get(power_id)
                    .map_err(|error| format!("entry {id}: field powers: {error}"))?;
                if !matches!(
                    power.targeting,
                    PowerTargeting::SelfHeal { .. }
                        | PowerTargeting::SelfStatus { .. }
                        | PowerTargeting::Projectile { .. }
                        | PowerTargeting::OutwardPulse { .. }
                ) {
                    return Err(format!(
                        "entry {id}: field powers: {power_id} uses unsupported Clan Caster targeting"
                    ));
                }
                if focus < power.min_focus {
                    return Err(format!(
                        "entry {id}: field attributes.focus: starting Focus {focus} cannot cast {power_id} (minimum {})",
                        power.min_focus
                    ));
                }
            }
        }
        Ok(())
    }

    /// Every `SelfStatus` Power a Clan Caster knows must be eligible for an
    /// enemy with casting capability so casts are never silently refused.
    pub fn validate_caster_statuses(
        &self,
        powers: &Powers,
        statuses: &Statuses,
    ) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            if entry.archetype() != EnemyArchetype::ClanCaster {
                continue;
            }
            for &power_id in entry.clan_caster_powers() {
                let Ok(power) = powers.get(power_id) else {
                    continue;
                };
                let PowerTargeting::SelfStatus { status } = power.targeting else {
                    continue;
                };
                let Some(definition) = statuses.get(status) else {
                    continue;
                };
                if !definition.eligible_actors.contains(&ActorKind::Enemy) {
                    return Err(format!(
                        "entry {id}: field powers: {power_id} grants status {status}, which excludes Enemy actors"
                    ));
                }
                if let Some(&missing) = definition.required_capabilities.iter().find(|&&cap| {
                    !matches!(cap, ActorCapability::Movement | ActorCapability::Casting)
                }) {
                    return Err(format!(
                        "entry {id}: field powers: {power_id} grants status {status}, which requires unsupported capability {missing:?}"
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
    behavior: EnemyBehavior,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// Species-specific authored inputs, tagged by archetype.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum EnemyBehavior {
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
    FrostPuff {
        flee_speed_mps: f32,
        return_speed_mps: f32,
        walk_alert_m: f32,
        sprint_alert_m: f32,
        safe_distance_m: f32,
        safe_seconds: f32,
        group_alert_m: f32,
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
        #[serde(default = "default_clan_caster_powers")]
        powers: Vec<ContentId>,
    },
    ClanHunter {
        speed_mps: f32,
        sight_m: f32,
        leash_m: f32,
        attributes: ActorRanks,
        equipment: Vec<GearEntry>,
    },
}

/// The default Powers every Clan Caster learns when its catalog entry
/// omits `powers`, shared by validation and spawning so they cannot drift.
pub const CLAN_CASTER_POWERS: [ContentId; 2] =
    [ContentId::new("crystal_bolt"), ContentId::new("heal")];

fn default_clan_caster_powers() -> Vec<ContentId> {
    CLAN_CASTER_POWERS.to_vec()
}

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

/// Movement and flight tuning for one Frost Puff definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrostPuffConfig {
    pub flee_speed_mps: f32,
    pub return_speed_mps: f32,
    pub walk_alert_m: f32,
    pub sprint_alert_m: f32,
    pub safe_distance_m: f32,
    pub safe_seconds: f32,
    pub group_alert_m: f32,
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
            EnemyBehavior::Worm { .. } => EnemyArchetype::Worm,
            EnemyBehavior::Centiworm { .. } => EnemyArchetype::Centiworm,
            EnemyBehavior::GulletMoth { .. } => EnemyArchetype::GulletMoth,
            EnemyBehavior::Sawjaw { .. } => EnemyArchetype::Sawjaw,
            EnemyBehavior::Broodmother { .. } => EnemyArchetype::Broodmother,
            EnemyBehavior::Roach { .. } => EnemyArchetype::Roach,
            EnemyBehavior::ChargerRoach { .. } => EnemyArchetype::ChargerRoach,
            EnemyBehavior::SpitterRoach { .. } => EnemyArchetype::SpitterRoach,
            EnemyBehavior::Hushcap { .. } => EnemyArchetype::Hushcap,
            EnemyBehavior::FrostPuff { .. } => EnemyArchetype::FrostPuff,
            EnemyBehavior::Guard { .. } => EnemyArchetype::Guard,
            EnemyBehavior::ClanCaster { .. } => EnemyArchetype::ClanCaster,
            EnemyBehavior::ClanHunter { .. } => EnemyArchetype::ClanHunter,
        }
    }

    /// Authored health. Guards and Clan fighters derive theirs from attributes.
    pub fn health(&self) -> Option<u16> {
        self.health
    }

    pub fn behavior(&self) -> &EnemyBehavior {
        &self.behavior
    }

    pub fn loot_table(&self) -> &[LootEntry] {
        &self.loot
    }

    pub fn clan_caster_config(&self) -> ClanCasterConfig {
        match &self.behavior {
            EnemyBehavior::ClanCaster {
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

    pub fn clan_caster_powers(&self) -> &[ContentId] {
        match &self.behavior {
            EnemyBehavior::ClanCaster { powers, .. } => powers,
            _ => unreachable!("only Clan Casters carry authored Powers"),
        }
    }

    pub fn clan_hunter_config(&self) -> ClanHunterConfig {
        match &self.behavior {
            EnemyBehavior::ClanHunter {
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

    /// Plan a Clan fighter's starting attributes and equipment under the same
    /// equip rules as an NPC loadout.
    ///
    /// # Panics
    /// If this definition is not a Clan fighter.
    pub fn plan_clan_loadout(&self, items: &Items) -> Result<(ActorRanks, LoadoutPlan), String> {
        let (attributes, equipment) = match &self.behavior {
            EnemyBehavior::ClanCaster {
                attributes,
                equipment,
                ..
            }
            | EnemyBehavior::ClanHunter {
                attributes,
                equipment,
                ..
            } => (attributes, equipment),
            _ => unreachable!("only Clan fighters carry an authored loadout"),
        };
        attributes
            .validate()
            .map_err(|error| format!("field attributes: {error}"))?;
        let plan = plan_loadout(
            equipment,
            attributes.loadout(),
            &[],
            items,
            "equipment",
            "inventory",
            StackPolicy::Ordinary,
        )?;
        Ok((*attributes, plan))
    }

    pub fn spitter_config(&self) -> SpitterConfig {
        match &self.behavior {
            EnemyBehavior::SpitterRoach {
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
            EnemyBehavior::Hushcap { spit } => *spit,
            _ => unreachable!("only Hushcaps use spit attacks"),
        }
    }

    pub fn charge(&self) -> Charge {
        match &self.behavior {
            EnemyBehavior::ChargerRoach { charge } => *charge,
            _ => unreachable!("only Charger roaches use charge attacks"),
        }
    }

    pub fn frost_puff_config(&self) -> FrostPuffConfig {
        match &self.behavior {
            EnemyBehavior::FrostPuff {
                flee_speed_mps,
                return_speed_mps,
                walk_alert_m,
                sprint_alert_m,
                safe_distance_m,
                safe_seconds,
                group_alert_m,
            } => FrostPuffConfig {
                flee_speed_mps: *flee_speed_mps,
                return_speed_mps: *return_speed_mps,
                walk_alert_m: *walk_alert_m,
                sprint_alert_m: *sprint_alert_m,
                safe_distance_m: *safe_distance_m,
                safe_seconds: *safe_seconds,
                group_alert_m: *group_alert_m,
            },
            _ => unreachable!("only Frost Puffs use flight wildlife tuning"),
        }
    }

    fn validate(&self, items: &Items) -> Result<(), String> {
        if !self.level.is_valid() {
            return Err(format!("field level: must be in 1..={MAX_LEVEL}"));
        }
        if self.name.trim().is_empty() {
            return Err("field name: is required".into());
        }
        if !self.archetype().is_passive() && self.xp == 0 {
            return Err("field xp: must be positive".into());
        }
        if self.archetype() == EnemyArchetype::Guard {
            if self.health.is_some() {
                return Err("field health: Guard health comes from the NPC's attributes".into());
            }
            if !self.loot.is_empty() {
                return Err("field loot: Guard loot comes from the NPC's loadout".into());
            }
        } else {
            if self.archetype().is_clan() {
                if self.health.is_some() {
                    return Err("field health: Clan health comes from the attributes".into());
                }
            } else if self.health.is_none_or(|health| health == 0) {
                return Err("field health: creatures need positive health".into());
            }
            self.validate_loot(items)?;
        }
        self.validate_behavior(items)
    }

    fn validate_loot(&self, items: &Items) -> Result<(), String> {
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
        Ok(())
    }

    fn validate_behavior(&self, items: &Items) -> Result<(), String> {
        match &self.behavior {
            EnemyBehavior::Broodmother {
                speed_mps,
                bite,
                regeneration_delay_seconds,
                regeneration_health_per_second,
            } => {
                require_positive([
                    ("speed_mps", *speed_mps),
                    ("regeneration_delay_seconds", *regeneration_delay_seconds),
                    (
                        "regeneration_health_per_second",
                        *regeneration_health_per_second,
                    ),
                ])?;
                bite.validate()
            }
            EnemyBehavior::Worm { speed_mps, bite }
            | EnemyBehavior::Centiworm { speed_mps, bite }
            | EnemyBehavior::GulletMoth { speed_mps, bite }
            | EnemyBehavior::Sawjaw { speed_mps, bite }
            | EnemyBehavior::Roach { speed_mps, bite } => {
                require_positive([("speed_mps", *speed_mps)])?;
                bite.validate()
            }
            EnemyBehavior::ChargerRoach { charge } => charge.validate(),
            EnemyBehavior::SpitterRoach { .. } => self.spitter_config().validate(),
            EnemyBehavior::Guard { speed_mps } => require_positive([("speed_mps", *speed_mps)]),
            EnemyBehavior::Hushcap { spit } => spit.validate(),
            EnemyBehavior::FrostPuff {
                flee_speed_mps,
                return_speed_mps,
                walk_alert_m,
                sprint_alert_m,
                safe_distance_m,
                safe_seconds,
                group_alert_m,
            } => {
                require_positive([
                    ("flee_speed_mps", *flee_speed_mps),
                    ("return_speed_mps", *return_speed_mps),
                    ("walk_alert_m", *walk_alert_m),
                    ("sprint_alert_m", *sprint_alert_m),
                    ("safe_distance_m", *safe_distance_m),
                    ("safe_seconds", *safe_seconds),
                    ("group_alert_m", *group_alert_m),
                ])?;
                if walk_alert_m > sprint_alert_m {
                    return Err("field walk_alert_m: must not exceed sprint_alert_m".into());
                }
                if safe_distance_m <= sprint_alert_m {
                    return Err("field safe_distance_m: must exceed sprint_alert_m".into());
                }
                Ok(())
            }
            EnemyBehavior::ClanCaster {
                speed_mps,
                preferred_range_m,
                sight_m,
                leash_m,
                heal_below_health_fraction,
                recovery_seconds,
                ..
            } => {
                let (_, plan) = self.plan_clan_loadout(items)?;
                require_positive([
                    ("speed_mps", *speed_mps),
                    ("preferred_range_m", *preferred_range_m),
                    ("sight_m", *sight_m),
                    ("leash_m", *leash_m),
                    ("heal_below_health_fraction", *heal_below_health_fraction),
                    ("recovery_seconds", *recovery_seconds),
                ])?;
                if preferred_range_m >= sight_m || preferred_range_m >= leash_m {
                    return Err(
                        "field preferred_range_m: must be under both sight_m and leash_m".into(),
                    );
                }
                if *heal_below_health_fraction > 1.0 {
                    return Err("field heal_below_health_fraction: must not exceed 1".into());
                }
                if plan.get(EquipmentSlot::Body).is_none() {
                    return Err("field equipment: a Clan Caster needs a Body piece".into());
                }
                Ok(())
            }
            EnemyBehavior::ClanHunter {
                speed_mps,
                sight_m,
                leash_m,
                ..
            } => {
                let (_, plan) = self.plan_clan_loadout(items)?;
                require_positive([
                    ("speed_mps", *speed_mps),
                    ("sight_m", *sight_m),
                    ("leash_m", *leash_m),
                ])?;
                if sight_m > leash_m {
                    return Err("field sight_m: must not exceed leash_m".into());
                }
                if !plan
                    .get(EquipmentSlot::MainHand)
                    .is_some_and(|item| items[item].attack().is_some())
                {
                    return Err(
                        "field equipment: a Clan Hunter needs a main-hand weapon that attacks"
                            .into(),
                    );
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{test_enemies, test_items, test_powers};

    const WORM: ContentId = ContentId::new("ice_worm");

    /// The shipped enemies after `mutate` edits one definition, and the
    /// rejection they must produce.
    fn rejection(mutate: impl FnOnce(&mut EnemyDefinition)) -> String {
        let mut enemies = test_enemies().clone();
        mutate(enemies.0.get_mut(&WORM).expect("the shipped ice worm"));
        let error = enemies
            .validate(test_items())
            .expect_err("an invalid enemy must fail validation");
        assert!(error.contains(WORM.as_str()), "{error}");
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

        let frost_puff = test_enemies()
            .get(EnemyArchetype::FrostPuff.id())
            .expect("shipped frost puff");
        assert_eq!(frost_puff.xp(), 0);
        assert!(test_enemies().validate(test_items()).is_ok());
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

    #[test]
    fn invalid_species_inputs_are_rejected_naming_the_enemy_and_field() {
        type Mutate = fn(&mut EnemyDefinition);
        let cases: [(&str, Mutate, &str); 6] = [
            ("ice_worm", |enemy| enemy.health = None, "field health"),
            (
                "ice_worm",
                |enemy| match &mut enemy.behavior {
                    EnemyBehavior::Worm { bite, .. } => bite.damage = 0,
                    _ => unreachable!("the ice worm bites"),
                },
                "field bite.damage",
            ),
            (
                "clan_caster",
                |enemy| match &mut enemy.behavior {
                    EnemyBehavior::ClanCaster { equipment, .. } => equipment.clear(),
                    _ => unreachable!("a Caster"),
                },
                "field equipment",
            ),
            (
                "clan_hunter",
                |enemy| match &mut enemy.behavior {
                    EnemyBehavior::ClanHunter { equipment, .. } => {
                        equipment.retain(|piece| piece.slot != EquipmentSlot::MainHand);
                    }
                    _ => unreachable!("a Hunter"),
                },
                "field equipment",
            ),
            (
                "clan_hunter",
                |enemy| match &mut enemy.behavior {
                    EnemyBehavior::ClanHunter { equipment, .. } => {
                        equipment[0].item = crate::ItemKind::parse("missing_item").expect("a key");
                    }
                    _ => unreachable!("a Hunter"),
                },
                "equipment[0]",
            ),
            (
                "clan_hunter",
                |enemy| match &mut enemy.behavior {
                    EnemyBehavior::ClanHunter { attributes, .. } => {
                        attributes.set_rank(AttributeId::Strength, 0);
                    }
                    _ => unreachable!("a Hunter"),
                },
                "field attributes",
            ),
        ];
        for (id, mutate, field) in cases {
            let mut enemies = test_enemies().clone();
            mutate(
                enemies
                    .0
                    .get_mut(&ContentId::new(id))
                    .expect("shipped enemy"),
            );
            let error = enemies
                .validate(test_items())
                .expect_err("an invalid enemy must fail validation");
            assert!(error.contains(id) && error.contains(field), "{error}");
        }
    }

    #[test]
    fn clan_caster_powers_validate_list_targeting_focus_and_status_eligibility() {
        let caster = ContentId::new("clan_caster");
        let overseer = ContentId::new("clan_overseer");
        let vault_caster = ContentId::new("clan_vault_caster");
        let base_powers = test_powers();
        let items = test_items();

        // Default shipped casters stay valid and keep their expected loadouts.
        test_enemies()
            .validate_powers(items, base_powers)
            .expect("shipped Clan Casters validate");
        assert_eq!(
            test_enemies()
                .get(caster)
                .expect("clan_caster")
                .clan_caster_powers(),
            &CLAN_CASTER_POWERS
        );
        assert!(
            test_enemies()
                .get(overseer)
                .expect("clan_overseer")
                .clan_caster_powers()
                .contains(&ContentId::new("crystal_lance"))
        );
        assert!(
            test_enemies()
                .get(vault_caster)
                .expect("clan_vault_caster")
                .clan_caster_powers()
                .contains(&ContentId::new("frost_pulse"))
        );

        let list_cases: [(Vec<ContentId>, &str); 4] = [
            (Vec::new(), "at least one Power"),
            (
                vec![CLAN_CASTER_POWERS[0], CLAN_CASTER_POWERS[0]],
                "duplicate Power",
            ),
            (vec![ContentId::new("missing_power")], "missing_power"),
            (
                vec![ContentId::new("second_wind")],
                "unsupported Clan Caster targeting",
            ),
        ];
        for (list, needle) in list_cases {
            let mut enemies = test_enemies().clone();
            enemies.set_test_clan_caster_powers(caster, list);
            let error = enemies
                .validate_powers(items, base_powers)
                .expect_err("invalid Clan Caster power list must fail");
            assert!(
                error.contains(caster.as_str()) && error.contains(needle),
                "{needle}: {error}"
            );
        }

        // Raised past any authored rank, since the shipped minimums admit every Caster.
        let mut powers = base_powers.clone();
        powers.set_test_min_focus(ContentId::new("crystal_lance"), u8::MAX);
        let error = test_enemies()
            .validate_powers(items, &powers)
            .expect_err("too little Focus to cast");
        assert!(
            error.contains(overseer.as_str()) && error.contains("attributes.focus"),
            "{error}"
        );

        let mut statuses = crate::test_support::test_statuses().clone();
        let ward = statuses
            .statuses
            .iter_mut()
            .find(|status| status.id == ContentId::new("crystalline_ward"))
            .expect("shipped crystalline_ward");
        ward.eligible_actors = vec![ActorKind::Player];
        let error = test_enemies()
            .validate_caster_statuses(base_powers, &statuses)
            .expect_err("SelfStatus excluding Enemy must fail");
        assert!(
            error.contains(overseer.as_str()) && error.contains("crystalline_ward"),
            "{error}"
        );
    }

    #[test]
    fn scrip_and_item_rewards_are_accepted_together() {
        let mut enemies = test_enemies().clone();
        enemies.0.get_mut(&WORM).expect("the shipped ice worm").loot = [
            "(reward: Scrip, min: 1, max: 5, chance: 0.5)",
            r#"(reward: Item("worm_meat"), min: 1, max: 2, chance: 1.0)"#,
        ]
        .map(|entry| ron::from_str(entry).expect("a valid entry parses"))
        .to_vec();
        enemies
            .validate(test_items())
            .expect("both rewards are valid");
    }
}
