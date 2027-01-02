use az::CheckedAs;
use plutonian_asset_contracts::timing::weapon_timing;
use plutonian_content::{
    ContentId, Enemies, EnemyArchetype, EnemyDefinition, EquipmentSlot, ItemKind, Items, Level,
    NpcId, Npcs, PowerTargeting, Powers, WeaponKind,
};
use plutonian_game::{
    attributes::AttributeRanks,
    combat::mitigated_damage,
    content::{clan_loadout, enemy_body, enemy_melee, npc_loadout},
    equipment::Equipment,
    ranged::POST_FIRE_RECOVERY_S,
};
use strum::VariantArray;

#[derive(Clone, Copy)]
pub(crate) struct Cadence {
    pub(crate) first_hit_s: f64,
    pub(crate) interval_s: f64,
}

impl Cadence {
    pub(crate) fn from_frames(impact_s: f32, recovery_s: f32, speed: f32) -> Self {
        Self {
            first_hit_s: f64::from(impact_s / speed),
            interval_s: f64::from(recovery_s / speed),
        }
    }

    pub(crate) fn time_for(self, hits: u32) -> f64 {
        self.first_hit_s + f64::from(hits.saturating_sub(1)) * self.interval_s
    }
}

pub(crate) struct EnemyStats {
    #[allow(
        dead_code,
        reason = "used by simulator tests to select representative rows"
    )]
    archetype: EnemyArchetype,
    pub(crate) name: String,
    pub(crate) level: Level,
    pub(crate) health: u32,
    pub(crate) defense: u16,
    pub(crate) damage: u16,
    pub(crate) cadence: Cadence,
    pub(crate) xp: u16,
}

pub(crate) fn enemy_stats(
    items: &Items,
    enemies: &Enemies,
    npcs: &Npcs,
    powers: &Powers,
) -> Result<Vec<EnemyStats>, String> {
    EnemyArchetype::VARIANTS
        .iter()
        .copied()
        .filter(|archetype| !archetype.is_passive())
        .map(|archetype| enemy_stats_for(archetype, items, enemies, npcs, powers))
        .collect()
}

fn enemy_stats_for(
    archetype: EnemyArchetype,
    items: &Items,
    enemies: &Enemies,
    npcs: &Npcs,
    powers: &Powers,
) -> Result<EnemyStats, String> {
    let definition = enemies.get(archetype.id())?;
    match archetype {
        EnemyArchetype::Worm
        | EnemyArchetype::Centiworm
        | EnemyArchetype::GulletMoth
        | EnemyArchetype::Sawjaw
        | EnemyArchetype::Broodmother
        | EnemyArchetype::Roach => {
            let melee = enemy_melee(definition, 0.0);
            Ok(EnemyStats {
                archetype,
                name: melee.body.name,
                level: melee.body.level,
                health: u32::from(melee.body.health),
                defense: 0,
                damage: melee.bite.damage,
                cadence: Cadence {
                    first_hit_s: f64::from(melee.bite.windup),
                    interval_s: f64::from(melee.bite.windup + melee.bite.recovery),
                },
                xp: definition.xp(),
            })
        }
        EnemyArchetype::ChargerRoach => {
            let body = enemy_body(definition);
            let charge = definition.charge();
            let rush_seconds = charge.range / charge.rush_speed;
            Ok(EnemyStats {
                archetype,
                name: body.name,
                level: body.level,
                health: u32::from(body.health),
                defense: 0,
                damage: charge.damage,
                cadence: Cadence {
                    first_hit_s: f64::from(charge.windup + rush_seconds),
                    interval_s: f64::from(charge.windup + rush_seconds + charge.recovery),
                },
                xp: definition.xp(),
            })
        }
        EnemyArchetype::SpitterRoach => {
            let body = enemy_body(definition);
            let config = definition.spitter_config();
            Ok(EnemyStats {
                archetype,
                name: body.name,
                level: body.level,
                health: u32::from(body.health),
                defense: 0,
                damage: config.spit.damage,
                cadence: Cadence {
                    first_hit_s: f64::from(config.spit.windup_seconds),
                    interval_s: f64::from(
                        config.spit.windup_seconds + config.spit.recovery_seconds,
                    ),
                },
                xp: definition.xp(),
            })
        }
        EnemyArchetype::Hushcap => {
            let body = enemy_body(definition);
            let spit = definition.spit();
            Ok(EnemyStats {
                archetype,
                name: body.name,
                level: body.level,
                health: u32::from(body.health),
                defense: 0,
                damage: spit.damage,
                cadence: Cadence {
                    first_hit_s: f64::from(spit.windup_seconds),
                    interval_s: f64::from(spit.windup_seconds + spit.recovery_seconds),
                },
                xp: definition.xp(),
            })
        }
        EnemyArchetype::Guard => guard_stats(archetype, definition, items, npcs),
        EnemyArchetype::ClanHunter => {
            let (ranks, _, equipment) = clan_loadout(definition, items)?;
            melee_humanoid_stats(archetype, definition, items, &ranks, &equipment)
                .ok_or_else(|| "the clan hunter needs a main-hand weapon".to_owned())
        }
        EnemyArchetype::ClanCaster => caster_stats(archetype, definition, items, powers),
        EnemyArchetype::FrostPuff => {
            unreachable!("passive wildlife is excluded from combat matchup simulation")
        }
    }
}

fn guard_stats(
    archetype: EnemyArchetype,
    definition: &EnemyDefinition,
    items: &Items,
    npcs: &Npcs,
) -> Result<EnemyStats, String> {
    let (ranks, _, equipment) = npc_loadout(npcs, NpcId::Sella, items);
    melee_humanoid_stats(archetype, definition, items, &ranks, &equipment)
        .ok_or_else(|| "the guard needs a main-hand weapon".to_owned())
}

/// Direct-hit stats for a melee humanoid from its loadout, or `None`
/// when the loadout carries no main-hand weapon.
fn melee_humanoid_stats(
    archetype: EnemyArchetype,
    definition: &EnemyDefinition,
    items: &Items,
    ranks: &AttributeRanks,
    equipment: &Equipment,
) -> Option<EnemyStats> {
    let effects = ranks.effects();
    let (weapon, stats) = equipment
        .get(EquipmentSlot::MainHand)
        .and_then(|item| items[item].attack())?;
    let (impact_s, recovery_s) = weapon_timing(weapon);
    Some(EnemyStats {
        archetype,
        name: definition.name().to_owned(),
        level: definition.level(),
        health: whole_health(effects.health),
        defense: equipment.total_defense(items, false),
        damage: effects.melee_multiplier().scale(stats.damage),
        cadence: Cadence::from_frames(impact_s, recovery_s, ranks.weapon_speed()),
        xp: definition.xp(),
    })
}

/// Direct-hit stats for a Clan Caster: Crystal Bolt damage at its cast
/// cadence, plus the planted recovery between casts.
///
/// Damage carries the Caster's Focus power scaling, as `finish_cast`
/// applies it. The cadence is the opening-pool burst: sustained fire
/// is limited by the Uumma pool and its recovery, which this
/// direct-hit model does not simulate.
fn caster_stats(
    archetype: EnemyArchetype,
    definition: &EnemyDefinition,
    items: &Items,
    powers: &Powers,
) -> Result<EnemyStats, String> {
    let (ranks, _, equipment) = clan_loadout(definition, items)?;
    let bolt = powers.get(ContentId::new("crystal_bolt"))?;
    let PowerTargeting::Projectile { damage, .. } = bolt.targeting else {
        return Err("crystal_bolt must be a projectile Power".to_owned());
    };
    let config = definition.clan_caster_config();
    let cast_seconds = f64::from(bolt.cast_seconds()) / f64::from(ranks.weapon_speed());
    Ok(EnemyStats {
        archetype,
        name: definition.name().to_owned(),
        level: definition.level(),
        health: whole_health(ranks.effects().health),
        defense: equipment.total_defense(items, false),
        damage: ranks.effects().power_strength().scale(damage),
        cadence: Cadence {
            first_hit_s: cast_seconds,
            interval_s: cast_seconds + f64::from(config.recovery_seconds),
        },
        xp: definition.xp(),
    })
}

pub(crate) fn whole_health(health: f64) -> u32 {
    health
        .checked_as::<u32>()
        .expect("attribute-derived health is a whole number in range")
}

pub(crate) fn hits_to_kill(health: u32, damage_per_hit: u32) -> u32 {
    assert!(damage_per_hit > 0, "a valid hit always deals damage");
    health.div_ceil(damage_per_hit)
}

pub(crate) struct WeaponAttack {
    pub(crate) name: String,
    pub(crate) weapon: WeaponKind,
    pub(crate) ranged: bool,
    pub(crate) damage_per_hit: u16,
    pub(crate) pellets: u32,
    pub(crate) cadence: Cadence,
}

impl WeaponAttack {
    pub(crate) fn new(items: &Items, item: ItemKind, ranks: &AttributeRanks) -> Option<Self> {
        let definition = &items[item];
        let effects = ranks.effects();
        let speed = ranks.weapon_speed();
        if let Some((weapon, stats)) = definition.attack() {
            let damage = effects.melee_multiplier().scale(stats.damage);
            let (impact_s, recovery_s) = weapon_timing(weapon);
            return Some(Self {
                name: definition.name().to_owned(),
                weapon,
                ranged: false,
                damage_per_hit: damage,
                pellets: 1,
                cadence: Cadence::from_frames(impact_s, recovery_s, speed),
            });
        }
        let (weapon, details) = definition.ranged()?;
        let per_pellet = effects.ranged_multiplier().scale(details.stats.damage);
        Some(Self {
            name: definition.name().to_owned(),
            weapon,
            ranged: true,
            damage_per_hit: per_pellet,
            pellets: u32::from(details.stats.pellets),
            cadence: Cadence {
                first_hit_s: 0.0,
                interval_s: f64::from(POST_FIRE_RECOVERY_S / speed)
                    + f64::from(details.stats.reload_s / speed),
            },
        })
    }

    pub(crate) fn damage_against(&self, defense: u16) -> u32 {
        u32::from(mitigated_damage(self.damage_per_hit, defense)).saturating_mul(self.pellets)
    }

    pub(crate) fn hits_against(&self, enemy: &EnemyStats) -> u32 {
        hits_to_kill(enemy.health, self.damage_against(enemy.defense))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{prelude::*, state::app::StatesPlugin};
    use plutonian_content::test_support::{test_enemies, test_items, test_npcs, test_powers};
    use plutonian_game::{
        GameState,
        combat::{CombatPlugin, Dead, Defense, Health, Hit},
        dialogue::Dialogue,
    };

    fn worm_enemies(health: u32) -> Enemies {
        ron::from_str(&format!(
            r#"[(
                id: "ice_worm",
                level: 1,
                name: "Fixture Worm",
                health: {health},
                xp: 35,
                loot: [],
                behavior: Worm(
                    speed_mps: 1.0,
                    bite: (range_m: 1.0, windup_seconds: 0.5, recovery_seconds: 0.5, damage: 10),
                ),
            )]"#
        ))
        .expect("fixture worm parses")
    }

    #[test]
    fn authored_enemy_health_changes_simulated_hits_to_kill() {
        let items = test_items();
        let weapon = WeaponAttack::new(items, ItemKind::Shortsword, &AttributeRanks::default())
            .expect("shortsword has stats");
        // The worm has no defense. The two healths straddle an exact
        // multiple of one hit, so a tuning change cannot collapse them.
        let per_hit = weapon.damage_against(0);
        for (health, hits) in [(2 * per_hit, 2), (2 * per_hit + 1, 3)] {
            let enemies = worm_enemies(health);
            let worm = enemy_stats_for(
                EnemyArchetype::Worm,
                items,
                &enemies,
                &test_npcs(),
                test_powers(),
            )
            .expect("fixture worm stats build");
            assert_eq!(worm.health, health);
            assert_eq!(weapon.hits_against(&worm), hits, "health {health}");
        }
    }

    fn game_hits_to_kill(weapon: &WeaponAttack, enemy: &EnemyStats) -> u32 {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .init_state::<GameState>()
            .init_resource::<Dialogue>();
        let world = app.world_mut();
        let attacker = world.spawn(Health::new(100.0)).id();
        let target = world
            .spawn((Health::new(f64::from(enemy.health)), Defense(enemy.defense)))
            .id();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut hits = 0;
        while app.world().get::<Dead>(target).is_none() {
            assert!(
                hits < 1_000,
                "the game resolver must eventually kill the target"
            );
            app.world_mut().write_message(Hit {
                source: attacker,
                target,
                damage: weapon.damage_per_hit,
                contact: None,
            });
            app.update();
            hits += 1;
        }
        hits
    }

    #[test]
    fn sim_hits_to_kill_matches_the_game_damage_path() {
        let items = test_items();
        let enemies = test_enemies();
        let npcs = test_npcs();
        let stats =
            enemy_stats(items, enemies, &npcs, test_powers()).expect("shipped enemy stats build");
        let ranks = AttributeRanks::default();
        for (weapon_id, archetype) in [
            (ItemKind::FieldSpear, EnemyArchetype::Worm),
            (ItemKind::FieldSpear, EnemyArchetype::Centiworm),
            (ItemKind::Shortsword, EnemyArchetype::Centiworm),
            (ItemKind::Shortsword, EnemyArchetype::Hushcap),
            (ItemKind::FieldSpear, EnemyArchetype::Guard),
            (ItemKind::Shortsword, EnemyArchetype::Guard),
        ] {
            let weapon = WeaponAttack::new(items, weapon_id, &ranks).expect("weapon has stats");
            let enemy = stats
                .iter()
                .find(|enemy| enemy.archetype == archetype)
                .expect("archetype stats exist");
            let simulated = weapon.hits_against(enemy);
            let resolved = game_hits_to_kill(&weapon, enemy);
            assert_eq!(simulated, resolved, "{weapon_id:?} vs {archetype:?}");
        }
    }
}
