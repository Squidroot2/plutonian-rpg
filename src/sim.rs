//! Deterministic, headless balance tables built from the shipped catalogs.
//!
//! The simulator never owns a copy of the combat or progression formulas:
//! it calls the same mitigation, attribute, weapon, and experience functions
//! as the game. It models direct hits only, with no AI, movement, stamina,
//! blocking, hit protection, or projectile travel.

use crate::{
    attributes::{AttributeId, AttributeRanks, DEFAULT_RANK, MAX_RANK, MovementCosts},
    combat::mitigated_damage,
    content::{
        Backgrounds, CatalogSelection, ContentId, Enemies, EnemyArchetype, EnemyDefinition, Items,
        NpcId, Npcs, Placements, PowerTargeting, Powers, Recipes, load_catalogs,
    },
    equipment::{Equipment, EquipmentSlot},
    experience::{Experience, ExperienceReward},
    inventory::ItemKind,
    level::Level,
    player::CharacterProgress,
    quest::{self, QuestCatalog, QuestId},
    ranged::POST_FIRE_RECOVERY_S,
    travel::{TravelCandidate, crossover, full_bar_actions, selected_ranks},
};
use az::CheckedAs;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use strum::VariantArray;

const DEFAULT_RANK_PROFILES: [u8; 4] = [DEFAULT_RANK, 25, 50, 100];
const AGILITY_REPRESENTATIVES: [u8; 8] = [1, DEFAULT_RANK, 25, 50, 75, 90, 99, MAX_RANK];
const TRAIL_AND_RELAY_STEPS: usize = 6;

/// Inputs for one simulator run.
#[derive(Clone, Debug)]
pub struct SimOptions {
    pub data_root: PathBuf,
    pub rank_values: Vec<u8>,
    /// Optional candidate overrides starting from the shipped travel values.
    pub travel_candidate: Option<TravelCandidate>,
}

impl Default for SimOptions {
    fn default() -> Self {
        Self {
            data_root: PathBuf::from("data"),
            rank_values: DEFAULT_RANK_PROFILES.to_vec(),
            travel_candidate: None,
        }
    }
}

/// Load the authored catalogs and render the deterministic balance report.
pub fn run(options: &SimOptions) -> Result<String, String> {
    if options
        .rank_values
        .iter()
        .any(|&rank| !(1..=MAX_RANK).contains(&rank))
    {
        return Err(format!("ranks must be in 1..={MAX_RANK}"));
    }
    if let Some(candidate) = &options.travel_candidate {
        candidate.validate()?;
    }
    let catalogs = SimCatalogs::load(&options.data_root)?;
    report(
        &catalogs,
        &options.rank_values,
        options.travel_candidate.as_ref(),
    )
}

struct SimCatalogs {
    items: Items,
    enemies: Enemies,
    npcs: Npcs,
    placements: Placements,
    backgrounds: Backgrounds,
    powers: Powers,
    recipes: Recipes,
    quests: QuestCatalog,
}

impl SimCatalogs {
    fn load(root: &Path) -> Result<Self, String> {
        let catalogs =
            load_catalogs(root, CatalogSelection::SIM).map_err(|error| error.to_string())?;
        Ok(Self {
            items: catalogs.items,
            enemies: catalogs.enemies,
            npcs: catalogs.npcs,
            placements: catalogs.placements,
            backgrounds: catalogs.backgrounds,
            powers: catalogs.powers,
            recipes: catalogs.recipes,
            quests: catalogs
                .quests
                .expect("SIM catalog selection always loads quests"),
        })
    }
}

fn report(
    catalogs: &SimCatalogs,
    rank_values: &[u8],
    travel_candidate: Option<&TravelCandidate>,
) -> Result<String, String> {
    let mut out = String::from(
        "# Combat balance simulation\n\n\
         Direct-hit model for the combat tables: no AI, movement, blocking, hit protection, or projectile travel.\n\
         Ranged rows start loaded and count direct-hit shots with every pellet landing.\n\
         Times are seconds from the start of the attack; cells are hits-to-kill (time-to-kill).\n\
         The sustained-travel section at the end models stamina arithmetic on level ground separately;\n\
         it simulates no collisions, AI, or attack timing.\n\n",
    );
    let enemies = enemy_stats(
        &catalogs.items,
        &catalogs.enemies,
        &catalogs.npcs,
        &catalogs.powers,
    )?;
    write_enemy_summary(&mut out, &enemies);

    let mut profiles = vec![(
        format!("Baseline ranks / all-ranks {DEFAULT_RANK}"),
        AttributeRanks::default(),
    )];
    let mut seen = BTreeSet::from([DEFAULT_RANK]);
    for &rank in rank_values {
        if seen.insert(rank) {
            profiles.push((format!("All ranks {rank}"), all_ranks(rank)));
        }
    }
    for (label, ranks) in &profiles {
        out.push_str(&offense_table(
            &catalogs.items,
            catalogs.items.ids(),
            &enemies,
            label,
            ranks,
        ));
    }
    write_starting_offense(
        &mut out,
        &catalogs.backgrounds,
        &catalogs.powers,
        &catalogs.recipes,
        &catalogs.items,
        &enemies,
    );
    for (label, ranks) in &profiles {
        out.push_str(&armor_defense_table(
            &catalogs.items,
            &enemies,
            label,
            ranks,
        ));
    }
    out.push_str(&starting_defense_table(
        &catalogs.backgrounds,
        &catalogs.powers,
        &catalogs.recipes,
        &catalogs.items,
        &enemies,
    ));
    write_experience(&mut out, catalogs)?;
    write_travel(&mut out, catalogs, travel_candidate)?;
    Ok(out)
}

fn all_ranks(rank: u8) -> AttributeRanks {
    AttributeRanks::from_array([rank; AttributeId::VARIANTS.len()])
}

fn write_enemy_summary(out: &mut String, enemies: &[EnemyStats]) {
    out.push_str("## Enemy combat stats\n\n");
    out.push_str(
        "| Enemy | Level | Health | Defense | Damage per hit | First hit + interval (s) | Configured XP |\n\
         |---|---:|---:|---:|---:|---:|---:|\n",
    );
    for enemy in enemies {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            enemy.name,
            enemy.level.get(),
            enemy.health,
            enemy.defense,
            enemy.damage,
            enemy.cadence.label(),
            enemy.xp,
        ));
    }
    out.push('\n');
}

#[derive(Clone, Copy)]
struct Cadence {
    first_hit_s: f64,
    interval_s: f64,
}

impl Cadence {
    fn from_frames(impact_s: f32, recovery_s: f32, speed: f32) -> Self {
        Self {
            first_hit_s: f64::from(impact_s / speed),
            interval_s: f64::from(recovery_s / speed),
        }
    }

    fn label(self) -> String {
        format!("{:.2} + {:.2}", self.first_hit_s, self.interval_s)
    }

    fn time_for(self, hits: u32) -> f64 {
        self.first_hit_s + f64::from(hits.saturating_sub(1)) * self.interval_s
    }
}

struct EnemyStats {
    archetype: EnemyArchetype,
    name: String,
    level: Level,
    health: u32,
    defense: u16,
    damage: u16,
    cadence: Cadence,
    xp: u16,
}

impl EnemyStats {
    fn reward(&self) -> ExperienceReward {
        // Archetype rows carry no placement class: guards are always
        // consequential, and clan rows model their disposable
        // patrol placements (story camps pay the flat configured XP
        // in the enemy summary instead).
        if self.archetype == EnemyArchetype::Guard {
            ExperienceReward::new(self.xp)
        } else {
            ExperienceReward::disposable(self.xp, self.level)
        }
    }
}

fn enemy_stats(
    items: &Items,
    enemies: &Enemies,
    npcs: &Npcs,
    powers: &Powers,
) -> Result<Vec<EnemyStats>, String> {
    EnemyArchetype::VARIANTS
        .iter()
        .copied()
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
            let melee = definition.melee(0.0);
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
            let body = definition.body();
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
            let body = definition.body();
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
            let body = definition.body();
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
            let (ranks, _, equipment) = definition.clan_loadout(items)?;
            melee_humanoid_stats(archetype, definition, items, &ranks, &equipment)
                .ok_or_else(|| "the clan hunter needs a main-hand weapon".to_owned())
        }
        EnemyArchetype::ClanCaster => caster_stats(archetype, definition, items, powers),
    }
}

fn guard_stats(
    archetype: EnemyArchetype,
    definition: &EnemyDefinition,
    items: &Items,
    npcs: &Npcs,
) -> Result<EnemyStats, String> {
    let (ranks, _, equipment) = npcs.loadout(NpcId::Sella, items);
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
    Some(EnemyStats {
        archetype,
        name: definition.name().to_owned(),
        level: definition.level(),
        health: whole_health(effects.health),
        defense: equipment.total_defense(items, false),
        damage: effects.melee_multiplier().scale(stats.damage),
        cadence: Cadence::from_frames(weapon.timing().0, weapon.timing().1, ranks.weapon_speed()),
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
    let (ranks, _, equipment) = definition.clan_loadout(items)?;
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

fn whole_health(health: f64) -> u32 {
    health
        .checked_as::<u32>()
        .expect("attribute-derived health is a whole number in range")
}

fn hits_to_kill(health: u32, damage_per_hit: u32) -> u32 {
    assert!(damage_per_hit > 0, "a valid hit always deals damage");
    health.div_ceil(damage_per_hit)
}

struct WeaponAttack {
    name: String,
    form: String,
    damage: String,
    damage_per_hit: u16,
    pellets: u32,
    cadence: Cadence,
}

impl WeaponAttack {
    fn new(items: &Items, item: ItemKind, ranks: &AttributeRanks) -> Option<Self> {
        let definition = &items[item];
        let effects = ranks.effects();
        let speed = ranks.weapon_speed();
        if let Some((weapon, stats)) = definition.attack() {
            let damage = effects.melee_multiplier().scale(stats.damage);
            return Some(Self {
                name: definition.name().to_owned(),
                form: format!("{weapon:?}"),
                damage: damage.to_string(),
                damage_per_hit: damage,
                pellets: 1,
                cadence: Cadence::from_frames(weapon.timing().0, weapon.timing().1, speed),
            });
        }
        let (weapon, details) = definition.ranged()?;
        let per_pellet = effects.ranged_multiplier().scale(details.stats.damage);
        Some(Self {
            name: definition.name().to_owned(),
            form: format!("Ranged {weapon:?}"),
            damage: format!("{} × {per_pellet}", details.stats.pellets),
            damage_per_hit: per_pellet,
            pellets: u32::from(details.stats.pellets),
            cadence: Cadence {
                first_hit_s: 0.0,
                interval_s: f64::from(POST_FIRE_RECOVERY_S / speed)
                    + f64::from(details.stats.reload_s / speed),
            },
        })
    }

    fn damage_against(&self, defense: u16) -> u32 {
        u32::from(mitigated_damage(self.damage_per_hit, defense)).saturating_mul(self.pellets)
    }

    fn hits_against(&self, enemy: &EnemyStats) -> u32 {
        hits_to_kill(enemy.health, self.damage_against(enemy.defense))
    }
}

fn offense_table(
    items: &Items,
    weapon_candidates: impl IntoIterator<Item = ItemKind>,
    enemies: &[EnemyStats],
    label: &str,
    ranks: &AttributeRanks,
) -> String {
    let mut out = format!("## Offense — {label}\n\n");
    out.push_str(
        "Cells are hits-to-kill (time-to-kill). Ranged cells start loaded and count direct-hit shots with every pellet landing.\n\n",
    );
    out.push_str("| Weapon | Form | Damage | First hit + interval (s) |");
    for enemy in enemies {
        out.push_str(&format!(" {} |", enemy.name));
    }
    out.push_str("\n|---|---|---:|---:|");
    for _ in enemies {
        out.push_str("---:|");
    }
    out.push('\n');
    for item in weapon_candidates {
        let Some(weapon) = WeaponAttack::new(items, item, ranks) else {
            continue;
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} |",
            weapon.name,
            weapon.form,
            weapon.damage,
            weapon.cadence.label(),
        ));
        for enemy in enemies {
            let hits = weapon.hits_against(enemy);
            out.push_str(&format!(
                " {} ({:.2}s) |",
                hits,
                weapon.cadence.time_for(hits)
            ));
        }
        out.push('\n');
    }
    out.push('\n');
    out
}

fn write_starting_offense(
    out: &mut String,
    backgrounds: &Backgrounds,
    powers: &Powers,
    recipes: &Recipes,
    items: &Items,
    enemies: &[EnemyStats],
) {
    for id in backgrounds.ordered() {
        let state = backgrounds.starting_state(id, items, powers, recipes);
        let weapons = EquipmentSlot::HANDS
            .into_iter()
            .filter_map(|slot| state.equipment.get(slot));
        out.push_str(&offense_table(
            items,
            weapons,
            enemies,
            backgrounds.name(id),
            &state.ranks,
        ));
    }
}

fn starting_defense_table(
    backgrounds: &Backgrounds,
    powers: &Powers,
    recipes: &Recipes,
    items: &Items,
    enemies: &[EnemyStats],
) -> String {
    let mut out = String::from(
        "## Player survivability — starting backgrounds\n\n\
         Each row uses that background's actual starting ranks and equipment. Shields and blocking are not counted.\n\
         Cells are hits-to-die (time-to-die).\n\n",
    );
    out.push_str("| Background | Health | Defense |");
    for enemy in enemies {
        out.push_str(&format!(" {} |", enemy.name));
    }
    out.push_str("\n|---|---:|---:|");
    for _ in enemies {
        out.push_str("---:|");
    }
    out.push('\n');
    for id in backgrounds.ordered() {
        let state = backgrounds.starting_state(id, items, powers, recipes);
        let health = whole_health(state.ranks.effects().health);
        let defense = state.equipment.total_defense(items, false);
        out.push_str(&format!(
            "| {} | {} | {} |",
            backgrounds.name(id),
            health,
            defense
        ));
        out.push_str(&defense_cells(enemies, health, defense));
        out.push('\n');
    }
    out.push('\n');
    out
}

fn armor_defense_table(
    items: &Items,
    enemies: &[EnemyStats],
    label: &str,
    ranks: &AttributeRanks,
) -> String {
    let mut out = format!("## Player survivability — {label}\n\n");
    out.push_str(
        "Every row is one body armor plus one helmet, including empty slots. Health comes from the rank profile; shields and blocking are not counted.\n\
         Cells are hits-to-die (time-to-die).\n\n",
    );
    out.push_str("| Armor set | Health | Defense |");
    for enemy in enemies {
        out.push_str(&format!(" {} |", enemy.name));
    }
    out.push_str("\n|---|---:|---:|");
    for _ in enemies {
        out.push_str("---:|");
    }
    out.push('\n');

    let bodies = armor_slots(items, EquipmentSlot::Body);
    let helmets = armor_slots(items, EquipmentSlot::Helmet);
    let health = whole_health(ranks.effects().health);
    for body in &bodies {
        for helmet in &helmets {
            let mut equipment = Equipment::default();
            if let Some(body) = *body {
                equipment.slots.insert(EquipmentSlot::Body, body);
            }
            if let Some(helmet) = *helmet {
                equipment.slots.insert(EquipmentSlot::Helmet, helmet);
            }
            let defense = equipment.total_defense(items, false);
            let name = armor_set_name(items, *body, *helmet);
            out.push_str(&format!("| {name} | {health} | {defense} |"));
            out.push_str(&defense_cells(enemies, health, defense));
            out.push('\n');
        }
    }
    out.push('\n');
    out
}

fn armor_slots(items: &Items, slot: EquipmentSlot) -> Vec<Option<ItemKind>> {
    std::iter::once(None)
        .chain(
            items
                .ids()
                .filter(|&item| items[item].gear().is_some_and(|gear| gear.slot == slot))
                .map(Some),
        )
        .collect()
}

fn armor_set_name(items: &Items, body: Option<ItemKind>, helmet: Option<ItemKind>) -> String {
    match (body, helmet) {
        (None, None) => "Unarmored".to_owned(),
        (Some(body), None) => items[body].name().to_owned(),
        (None, Some(helmet)) => items[helmet].name().to_owned(),
        (Some(body), Some(helmet)) => {
            format!("{} + {}", items[body].name(), items[helmet].name())
        }
    }
}

fn defense_cells(enemies: &[EnemyStats], health: u32, defense: u16) -> String {
    let mut out = String::new();
    for enemy in enemies {
        let per_hit = u32::from(mitigated_damage(enemy.damage, defense));
        let hits = hits_to_kill(health, per_hit);
        out.push_str(&format!(
            " {} ({:.2}s) |",
            hits,
            enemy.cadence.time_for(hits)
        ));
    }
    out
}

struct RouteStep {
    id: ContentId,
    quest: Option<QuestId>,
    note: String,
}

fn route_steps(quests: &QuestCatalog) -> Vec<RouteStep> {
    let mut steps = vec![
        RouteStep {
            id: ContentId::new("near_trail_worm"),
            quest: None,
            note: "Trail".to_owned(),
        },
        RouteStep {
            id: ContentId::new("far_trail_worm"),
            quest: None,
            note: "Trail".to_owned(),
        },
        RouteStep {
            id: ContentId::new("cavern_worm"),
            quest: Some(quest::LAST_LIGHT),
            note: "Core cavern, then return to Nemi".to_owned(),
        },
        RouteStep {
            id: ContentId::new("relay_roach"),
            quest: None,
            note: "Old Relay".to_owned(),
        },
        RouteStep {
            id: ContentId::new("relay_junction_worm"),
            quest: None,
            note: "Old Relay".to_owned(),
        },
        RouteStep {
            id: ContentId::new("relay_archive_hushcap"),
            quest: Some(quest::OLD_RELAY),
            note: "Old Relay archive (optional kill)".to_owned(),
        },
    ];
    let cavern_requirement = quests
        .defeat_requirement(
            quest::CONTAIN_THE_HUSHCAPS,
            quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
        .expect("shipped cavern defeat requirement");
    let cavern_goal = usize::try_from(cavern_requirement.threshold).expect("threshold fits usize");
    for (index, &id) in cavern_requirement.placements.iter().enumerate() {
        let required = index < cavern_goal;
        steps.push(RouteStep {
            id,
            quest: (index + 1 == cavern_goal).then_some(quest::CONTAIN_THE_HUSHCAPS),
            note: if required {
                format!(
                    "Cavern Hushcap {index}/{goal}{report}",
                    index = index + 1,
                    goal = cavern_goal,
                    report = if index + 1 == cavern_goal {
                        // The quest completes at the report to Nemi that
                        // follows this defeat, not at the defeat itself.
                        ", then report to Nemi"
                    } else {
                        ""
                    },
                )
            } else {
                format!("Optional cavern Hushcap {}", index + 1)
            },
        });
    }
    steps
}

struct RouteTotals {
    configured_kill_xp: u64,
    awarded_kill_xp: u64,
    quest_xp: u64,
    level: Level,
    progress: String,
}

fn write_experience(out: &mut String, catalogs: &SimCatalogs) -> Result<(), String> {
    out.push_str("## Experience\n\n### Configured enemy XP\n\n");
    out.push_str("| Enemy | Level | Configured XP |\n|---|---:|---:|\n");
    let enemies = enemy_stats(
        &catalogs.items,
        &catalogs.enemies,
        &catalogs.npcs,
        &catalogs.powers,
    )?;
    for enemy in &enemies {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            enemy.name,
            enemy.level.get(),
            enemy.xp
        ));
    }

    out.push_str(
        "\n### Main quest route XP\n\n\
         The route covers the trail, Old Relay, and all eight cavern Hushcaps; the first five Hushcaps complete the required defeat objective (the quest's completion XP is added there as shorthand for the report to Nemi that follows it in play) and the last three are optional.\n\
         Kills are counted as available along the route, whether or not a player must fight them.\n\
         Kill XP uses the level falloff at the level reached when each encounter dies, and quest completion XP is added at its route step.\n\n\
         | Step | Encounter | Enemy | Configured kill XP | Quest XP | Awarded kill XP | Level after | XP toward next |\n\
         |---:|---|---|---:|---:|---:|---:|---:|\n",
    );
    let mut progress = CharacterProgress::default();
    let mut xp = Experience::default();
    let mut configured_kill_xp = 0_u64;
    let mut awarded_kill_xp = 0_u64;
    let mut quest_xp_total = 0_u64;
    let mut level_ups = Vec::new();
    let mut main_totals = None;
    let steps = route_steps(&catalogs.quests);
    let main_route_steps = TRAIL_AND_RELAY_STEPS
        + usize::try_from(
            catalogs
                .quests
                .defeat_requirement(
                    quest::CONTAIN_THE_HUSHCAPS,
                    quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
                )
                .expect("shipped cavern defeat requirement")
                .threshold,
        )
        .expect("threshold fits usize");
    for (index, step) in steps.iter().enumerate() {
        let enemy_id = placed_enemy(&catalogs.placements, step.id)?;
        let definition = catalogs.enemies.get(enemy_id)?;
        let enemy = enemy_stats_for(
            definition.archetype(),
            &catalogs.items,
            &catalogs.enemies,
            &catalogs.npcs,
            &catalogs.powers,
        )?;
        let kill_award = enemy.reward().amount_at(progress.level);
        let quest_award = step
            .quest
            .map(|id| quest_xp(catalogs, id))
            .transpose()?
            .unwrap_or(0);
        let previous_level = progress.level;
        xp.gain(kill_award + quest_award, &mut progress);
        configured_kill_xp += u64::from(enemy.xp);
        awarded_kill_xp += kill_award;
        quest_xp_total += quest_award;
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            index + 1,
            step.note,
            enemy.name,
            enemy.xp,
            quest_award,
            kill_award,
            progress.level.get(),
            xp_progress(xp, progress.level),
        ));
        if progress.level > previous_level {
            for level in (previous_level.get() + 1)..=progress.level.get() {
                level_ups.push(format!(
                    "level {level} after step {} ({})",
                    index + 1,
                    step.note
                ));
            }
        }
        if index + 1 == main_route_steps {
            main_totals = Some(RouteTotals {
                configured_kill_xp,
                awarded_kill_xp,
                quest_xp: quest_xp_total,
                level: progress.level,
                progress: xp_progress(xp, progress.level),
            });
        }
    }
    let all_totals = RouteTotals {
        configured_kill_xp,
        awarded_kill_xp,
        quest_xp: quest_xp_total,
        level: progress.level,
        progress: xp_progress(xp, progress.level),
    };
    out.push('\n');
    if let Some(main) = main_totals {
        write_route_totals(out, "Main route through the five-Hushcap objective", &main);
    }
    write_route_totals(
        out,
        "All listed encounters (adds three optional cavern Hushcaps)",
        &all_totals,
    );
    out.push_str("**Level-ups:** ");
    if level_ups.is_empty() {
        out.push_str("none on this route.");
    } else {
        out.push_str(&level_ups.join("; "));
        out.push('.');
    }
    out.push('\n');
    Ok(())
}

fn placed_enemy(placements: &Placements, id: ContentId) -> Result<ContentId, String> {
    placements
        .encounters()
        .find(|entry| entry.id == id)
        .map(|entry| entry.enemy)
        .ok_or_else(|| format!("main route encounter {id} is missing from the placements catalog"))
}

fn quest_xp(catalogs: &SimCatalogs, id: QuestId) -> Result<u64, String> {
    catalogs
        .quests
        .completion_xp(id)
        .map(u64::from)
        .ok_or_else(|| format!("quest {id} is missing from the quest catalog"))
}

fn xp_progress(xp: Experience, level: Level) -> String {
    Experience::required(level).map_or_else(
        || "max level".to_owned(),
        |required| format!("{} / {required}", xp.0),
    )
}

fn write_route_totals(out: &mut String, label: &str, totals: &RouteTotals) {
    out.push_str(&format!(
        "**{label}:** {} configured kill XP, {} awarded kill XP after falloff, {} quest XP; reaches level {} with {} toward the next level.\n\n",
        totals.configured_kill_xp, totals.awarded_kill_xp, totals.quest_xp, totals.level.get(), totals.progress,
    ));
}

fn write_travel(
    out: &mut String,
    catalogs: &SimCatalogs,
    custom: Option<&TravelCandidate>,
) -> Result<(), String> {
    out.push_str(
        "## Sustained travel and Endurance crossover\n\n\
         Each case compares steady running against repeating one full grounded sprint until the stamina \
         pool empties, then walking back to full stamina, with immediate release and re-press between \
         cycles. The cycle speed is total cycle distance divided by total cycle time, compared at \
         unrounded precision; displayed speeds are rounded to two decimals.\n\n\
         The model assumes level ground, a permitted sprint direction, no burden penalty, bonuses or \
         other actions, and no collisions, AI or attack timing. Standing refill is shown because it \
         governs recovery between efforts; the travelling cycle itself walks to recover.\n\n",
    );
    let background_ranks = background_endurance_ranks(catalogs);
    let baseline_costs = AttributeRanks::default().effects().movement_costs();
    let mut cases: Vec<(&str, TravelCandidate)> =
        vec![("Shipped baseline", TravelCandidate::shipped())];
    cases.extend(TravelCandidate::reference_trials());
    if let Some(candidate) = custom {
        cases.push(("Custom candidate", *candidate));
    }
    for (name, candidate) in &cases {
        write_travel_case(out, name, candidate, &background_ranks, baseline_costs)?;
    }
    write_agility_table(out)?;
    write_background_travel(out, catalogs)
}

fn background_endurance_ranks(catalogs: &SimCatalogs) -> Vec<u8> {
    catalogs
        .backgrounds
        .ordered()
        .map(|id| {
            catalogs
                .backgrounds
                .starting_state(id, &catalogs.items, &catalogs.powers, &catalogs.recipes)
                .ranks
                .rank(AttributeId::Endurance)
        })
        .collect()
}

fn write_travel_case(
    out: &mut String,
    name: &str,
    candidate: &TravelCandidate,
    extra_ranks: &[u8],
    baseline_costs: MovementCosts,
) -> Result<(), String> {
    let cases = candidate.sweep()?;
    let summary = crossover(&cases);
    out.push_str(&format!("### {name}\n\n"));
    write_travel_inputs(out, candidate);
    out.push_str(&format!("**Crossover:** {}.\n\n", summary.label()));
    out.push_str(&format!(
        "| Endurance | Pool (stamina) | Sprint drain (stamina/s) | Walking refill (s) | Standing refill (s) \
         | Sprint duration (s) | Sprint distance (m) | Cycle (m/s) | Running (m/s) \
         | Jumps/full bar (Agility {DEFAULT_RANK}) | Dodges/full bar (Agility {DEFAULT_RANK}) | Result |\n\
         |---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|\n",
    ));
    for rank in selected_ranks(&summary, extra_ranks) {
        let case = cases
            .iter()
            .find(|case| case.endurance_rank == rank)
            .expect("selected rank is inside the full sweep");
        out.push_str(&format!(
            "| {} | {:.2} | {:.2} | {:.2} | {:.2} | {} | {} | {:.2} | {:.2} | {} | {} | {} |\n",
            case.endurance_rank,
            case.stamina_pool,
            case.sprint_drain_per_second,
            case.walking_refill_seconds,
            case.standing_refill_seconds,
            optional_seconds(case.sprint_duration_seconds),
            optional_metres(case.sprint_distance_m),
            case.cycle_speed_mps,
            case.run_speed_mps,
            action_label(case.stamina_pool, f64::from(baseline_costs.jump))?,
            action_label(case.stamina_pool, f64::from(baseline_costs.dodge))?,
            case.outcome.label(),
        ));
    }
    out.push('\n');
    Ok(())
}

fn write_travel_inputs(out: &mut String, candidate: &TravelCandidate) {
    out.push_str(&format!(
        "- Speeds: walk {:.2} m/s, run {:.2} m/s, sprint {:.2} m/s.\n\
         - Stamina pool: {:.2} stamina + {:.2} stamina × Endurance.\n\
         - Sprint drain: {}.\n\
         - Recovery: full walking refill {:.2} s; full standing refill {:.2} s.\n\n",
        candidate.walk_speed_mps,
        candidate.run_speed_mps,
        candidate.sprint_speed_mps,
        candidate.stamina_base,
        candidate.stamina_per_endurance_rank,
        sprint_drain_description(candidate),
        candidate.walk_refill_seconds,
        candidate.standing_refill_seconds,
    ));
}

fn sprint_drain_description(candidate: &TravelCandidate) -> String {
    if candidate.sprint_drain_per_second == 0.0 {
        "0.00 stamina/s at every Endurance rank (free sprint)".to_owned()
    } else if candidate.sprint_drain_endurance_fraction == 0.0 {
        format!("flat {:.2} stamina/s", candidate.sprint_drain_per_second)
    } else if candidate.sprint_drain_endurance_fraction == 1.0 {
        let free_at = if candidate.sprint_drain_exponent == 0.0 {
            "free at every Endurance rank".to_owned()
        } else {
            format!("free at Endurance {MAX_RANK}")
        };
        format!(
            "{:.2} × (1 − (Endurance / {MAX_RANK})^{:.2}) stamina/s; {free_at}",
            candidate.sprint_drain_per_second, candidate.sprint_drain_exponent,
        )
    } else {
        format!(
            "{:.2} × (1 − {:.2} × (Endurance / {MAX_RANK})^{:.2}) stamina/s",
            candidate.sprint_drain_per_second,
            candidate.sprint_drain_endurance_fraction,
            candidate.sprint_drain_exponent,
        )
    }
}

fn write_agility_table(out: &mut String) -> Result<(), String> {
    let baseline = AttributeRanks::default().effects();
    out.push_str(&format!(
        "### Jumps and dodges per full bar — Agility varied independently\n\n\
         Endurance stays at the baseline rank {DEFAULT_RANK}, so the pool stays at the shipped \
         {:.2} stamina while Agility varies. Costs are the shipped movement costs; a zero cost \
         is unlimited per full bar. The case tables above instead hold Agility at the baseline \
         while Endurance varies the pool.\n\n",
        baseline.stamina,
    ));
    out.push_str(
        "| Agility | Jump cost (stamina) | Jumps/full bar | Dodge cost (stamina) | Dodges/full bar |\n\
         |---:|---:|---:|---:|---:|\n",
    );
    for rank in AGILITY_REPRESENTATIVES {
        let effects = AttributeRanks::default()
            .with_rank(AttributeId::Agility, rank)
            .effects();
        let costs = effects.movement_costs();
        out.push_str(&format!(
            "| {} | {:.2} | {} | {:.2} | {} |\n",
            rank,
            f64::from(costs.jump),
            action_label(effects.stamina, f64::from(costs.jump))?,
            f64::from(costs.dodge),
            action_label(effects.stamina, f64::from(costs.dodge))?,
        ));
    }
    out.push('\n');
    Ok(())
}

fn write_background_travel(out: &mut String, catalogs: &SimCatalogs) -> Result<(), String> {
    out.push_str(
        "### Starting backgrounds (shipped pool and costs)\n\n\
         Each row uses that background's actual starting Endurance and Agility ranks.\n\n\
         | Background | Endurance | Agility | Pool (stamina) | Jump cost (stamina) \
         | Jumps/full bar | Dodge cost (stamina) | Dodges/full bar |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for id in catalogs.backgrounds.ordered() {
        let state = catalogs.backgrounds.starting_state(
            id,
            &catalogs.items,
            &catalogs.powers,
            &catalogs.recipes,
        );
        let effects = state.ranks.effects();
        let costs = effects.movement_costs();
        out.push_str(&format!(
            "| {} | {} | {} | {:.2} | {:.2} | {} | {:.2} | {} |\n",
            catalogs.backgrounds.name(id),
            state.ranks.rank(AttributeId::Endurance),
            state.ranks.rank(AttributeId::Agility),
            effects.stamina,
            f64::from(costs.jump),
            action_label(effects.stamina, f64::from(costs.jump))?,
            f64::from(costs.dodge),
            action_label(effects.stamina, f64::from(costs.dodge))?,
        ));
    }
    out.push('\n');
    Ok(())
}

fn action_label(pool: f64, cost: f64) -> Result<String, String> {
    Ok(match full_bar_actions(pool, cost)? {
        Some(actions) => actions.to_string(),
        None => "unlimited".to_owned(),
    })
}

fn optional_seconds(value: Option<f64>) -> String {
    value.map_or_else(|| "unlimited".to_owned(), |seconds| format!("{seconds:.2}"))
}

fn optional_metres(value: Option<f64>) -> String {
    value.map_or_else(|| "unlimited".to_owned(), |metres| format!("{metres:.2}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameState,
        combat::{CombatPlugin, Dead, Defense, Health, Hit},
        content::{
            test_backgrounds, test_enemies, test_items, test_npcs, test_powers, test_recipes,
        },
        dialogue::Dialogue,
        inventory::ItemKind,
    };
    use bevy::{prelude::*, state::app::StatesPlugin};

    fn fixture_items() -> Items {
        ron::from_str(
            r#"[
                (
                    id: "fixture_blade",
                    name: "Fixture Blade",
                    description: "Fixture weapon",
                    weight_hg: 10,
                    pickup_model: "models/shortsword.glb",
                    pickup_size_m: (0.1, 0.1, 0.1),
                    kind: Weapon(
                        profile: Shortsword,
                        worn_model: "models/shortsword_worn.glb",
                        melee: Some((minimum_strength: 1, stats: (damage: 10, reach_m: 1.0, contact_radius_m: 0.1))),
                        ranged: None,
                    ),
                ),
                (
                    id: "fixture_armor",
                    name: "Fixture Armor",
                    description: "Fixture armor",
                    weight_hg: 10,
                    pickup_model: "models/shortsword.glb",
                    pickup_size_m: (0.1, 0.1, 0.1),
                    kind: Armor(slot: Body, defense: 1, minimum_strength: 1, worn_model: "models/shortsword_worn.glb"),
                ),
            ]"#,
        )
        .expect("fixture item catalog parses")
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one authored fixture catalog covering every archetype"
    )]
    fn fixture_enemies(worm_health: u16) -> Enemies {
        let source = format!(
            r#"[
                (
                    id: "ice_worm",
                    level: 1,
                    name: "Fixture Worm",
                    health: {worm_health},
                    xp: 35,
                    loot: [],
                    behavior: Worm(
                        speed_mps: 1.0,
                        bite: (range_m: 1.0, windup_seconds: 0.5, recovery_seconds: 0.5, damage: 10),
                    ),
                ),
                (
                    id: "centiworm",
                    level: 2,
                    name: "Fixture Centiworm",
                    health: 26,
                    xp: 40,
                    loot: [],
                    behavior: Centiworm(
                        speed_mps: 4.1,
                        bite: (range_m: 1.75, windup_seconds: 0.35, recovery_seconds: 0.65, damage: 18),
                    ),
                ),
                (
                    id: "gullet_moth",
                    level: 2,
                    name: "Fixture Gullet moth",
                    health: 34,
                    xp: 45,
                    loot: [],
                    behavior: GulletMoth(
                        speed_mps: 3.4,
                        bite: (range_m: 2.0, windup_seconds: 0.75, recovery_seconds: 0.75, damage: 22),
                    ),
                ),
                (
                    id: "sawjaw",
                    level: 2,
                    name: "Fixture Sawjaw",
                    health: 30,
                    xp: 45,
                    loot: [],
                    behavior: Sawjaw(
                        speed_mps: 3.8,
                        bite: (range_m: 2.0, windup_seconds: 0.7, recovery_seconds: 0.7, damage: 20),
                    ),
                ),
                (
                    id: "broodmother",
                    level: 3,
                    name: "Fixture Broodmother",
                    health: 160,
                    xp: 180,
                    loot: [],
                    behavior: Broodmother(
                        speed_mps: 1.4,
                        bite: (range_m: 4.8, windup_seconds: 1.25, recovery_seconds: 2.05, damage: 34),
                        regeneration_delay_seconds: 6.0,
                        regeneration_health_per_second: 4.0,
                    ),
                ),
                (
                    id: "relay_roach",
                    level: 1,
                    name: "Fixture Roach",
                    health: 20,
                    xp: 25,
                    loot: [],
                    behavior: Roach(
                        speed_mps: 1.0,
                        bite: (range_m: 1.0, windup_seconds: 0.5, recovery_seconds: 0.5, damage: 10),
                    ),
                ),
                (
                    id: "charger_roach",
                    level: 2,
                    name: "Fixture Charger",
                    health: 34,
                    xp: 40,
                    loot: [],
                    behavior: ChargerRoach(
                        charge: (
                            speed_mps: 1.0,
                            rush_speed_mps: 2.0,
                            range_m: 2.0,
                            windup_seconds: 0.5,
                            recovery_seconds: 0.5,
                            wall_recovery_seconds: 1.0,
                            damage: 15,
                        ),
                    ),
                ),
                (
                    id: "spitter_roach",
                    level: 2,
                    name: "Fixture Spitter",
                    health: 24,
                    xp: 40,
                    loot: [],
                    behavior: SpitterRoach(
                        speed_mps: 1.0,
                        preferred_range_m: 4.0,
                        spit: (
                            sight_m: 6.0,
                            windup_seconds: 0.8,
                            recovery_seconds: 1.0,
                            speed_mps: 8.0,
                            travel_m: 7.0,
                            radius_m: 0.14,
                            damage: 18,
                            muzzle: (0.0, 0.01, 0.71),
                        ),
                    ),
                ),
                (
                    id: "hushcap",
                    level: 2,
                    name: "Fixture Hushcap",
                    health: 42,
                    xp: 45,
                    loot: [],
                    behavior: Hushcap(
                        spit: (
                            sight_m: 8.0,
                            windup_seconds: 0.85,
                            recovery_seconds: 1.25,
                            speed_mps: 9.0,
                            travel_m: 10.0,
                            radius_m: 0.14,
                            damage: 24,
                            muzzle: (0.0, 1.0, 0.5),
                        ),
                    ),
                ),
                (
                    id: "outpost_guard",
                    level: 3,
                    name: "Fixture Guard",
                    xp: 100,
                    behavior: Guard(speed_mps: 5.0),
                ),
                (
                    id: "clan_caster",
                    level: 4,
                    name: "Fixture Clan Caster",
                    xp: 140,
                    behavior: ClanCaster(
                        speed_mps: 4.5,
                        preferred_range_m: 12.0,
                        sight_m: 26.0,
                        leash_m: 20.0,
                        heal_below_health_fraction: 0.5,
                        recovery_seconds: 1.0,
                        attributes: (focus: 18),
                        equipment: [
                            (slot: Body, item: "fixture_armor"),
                            (slot: MainHand, item: "fixture_blade"),
                        ],
                    ),
                ),
                (
                    id: "clan_hunter",
                    level: 4,
                    name: "Fixture Clan Hunter",
                    xp: 120,
                    behavior: ClanHunter(
                        speed_mps: 5.5,
                        sight_m: 14.0,
                        leash_m: 20.0,
                        attributes: (vitality: 10),
                        equipment: [
                            (slot: Body, item: "fixture_armor"),
                            (slot: MainHand, item: "fixture_blade"),
                        ],
                    ),
                ),
            ]"#
        );
        ron::from_str(&source).expect("fixture enemy catalog parses")
    }

    fn fixture_npcs() -> Npcs {
        ron::from_str(
            r#"[
                (
                    id: "sella",
                    name: "Sella",
                    role: guard,
                    attributes: (vitality: 10, strength: 10),
                    equipment: [(slot: MainHand, item: "fixture_blade")],
                ),
                (
                    id: "orren",
                    name: "Orren",
                    role: guard,
                    attributes: (vitality: 10, strength: 10),
                    equipment: [(slot: MainHand, item: "fixture_blade")],
                ),
                (id: "nemi", name: "Nemi"),
                (id: "isera", name: "Isera"),
                (id: "vey", name: "Vey"),
                (id: "tovan", name: "Tovan"),
                (id: "orla", name: "Orla"),
            ]"#,
        )
        .expect("fixture NPC catalog parses")
    }

    fn weapon_row<'a>(table: &'a str, weapon: &str) -> &'a str {
        table
            .lines()
            .find(|line| line.starts_with(&format!("| {weapon} |")))
            .expect("weapon row exists")
    }

    fn first_enemy_cell(row: &str) -> &str {
        row.split('|').nth(5).expect("enemy cell exists").trim()
    }

    #[test]
    fn travel_section_reports_crossovers_backgrounds_and_free_actions() {
        let report = run(&SimOptions::default()).expect("shipped catalogs produce a report");
        assert!(report.contains("## Sustained travel and Endurance crossover"));
        assert!(report.contains("### Shipped baseline"));
        assert!(report.contains("unlimited"), "{report}");
        assert!(report.contains("m/s"), "{report}");
        assert!(report.contains("stamina/s"), "{report}");
        assert!(report.contains("### Starting backgrounds"), "{report}");
        let backgrounds = test_backgrounds();
        for id in backgrounds.ordered() {
            let name = backgrounds.name(id);
            assert!(report.contains(name), "missing {name}");
        }
    }

    #[test]
    fn custom_travel_candidate_is_reported_deterministically_and_validated() {
        let mut candidate = TravelCandidate::shipped();
        candidate.sprint_speed_mps = 9.0;
        let options = SimOptions {
            travel_candidate: Some(candidate),
            ..SimOptions::default()
        };
        let first = run(&options).expect("custom candidate produces a report");
        let second = run(&options).expect("custom candidate produces a report");
        assert_eq!(first, second);
        assert!(first.contains("### Custom candidate"), "{first}");
        assert!(first.contains("sprint 9.00 m/s"), "{first}");

        let mut invalid = TravelCandidate::shipped();
        invalid.walk_speed_mps = 0.0;
        let invalid_options = SimOptions {
            travel_candidate: Some(invalid),
            ..SimOptions::default()
        };
        let error = run(&invalid_options).expect_err("invalid candidate must be rejected");
        assert!(error.contains("walk speed"), "{error}");
    }

    #[test]
    fn sprint_drain_description_matches_how_far_free_sprinting_reaches() {
        let mut candidate = TravelCandidate::reference_endurance_efficiency();
        let at_maximum = sprint_drain_description(&candidate);
        assert!(
            at_maximum.contains(&format!("free at Endurance {MAX_RANK}")),
            "{at_maximum}"
        );
        candidate.sprint_drain_exponent = 0.0;
        let description = sprint_drain_description(&candidate);
        assert!(
            description.contains("free at every Endurance rank"),
            "{description}"
        );
        assert!(
            !description.contains(&format!("free at Endurance {MAX_RANK}")),
            "{description}"
        );
        let case = candidate.case(1).expect("zero-exponent free sprint builds");
        assert_eq!(case.sprint_drain_per_second, 0.0);
        assert_eq!(case.sprint_duration_seconds, None);
    }

    #[test]
    fn fixture_enemy_health_changes_the_sim_output() {
        let items = fixture_items();
        let npcs = fixture_npcs();
        let ranks = AttributeRanks::default();
        let baseline_enemies = fixture_enemies(30);
        let baseline_stats = enemy_stats(&items, &baseline_enemies, &npcs, test_powers())
            .expect("fixture enemy stats build");
        let baseline = offense_table(&items, items.ids(), &baseline_stats, "fixture", &ranks);
        let tougher_enemies = fixture_enemies(45);
        let tougher_stats = enemy_stats(&items, &tougher_enemies, &npcs, test_powers())
            .expect("tougher fixture stats build");
        let tougher = offense_table(&items, items.ids(), &tougher_stats, "fixture", &ranks);

        let weapon = WeaponAttack::new(
            &items,
            ItemKind::parse("fixture_blade").expect("fixture weapon ID is valid"),
            &ranks,
        )
        .expect("fixture weapon has stats");
        let expected = |stats: &[EnemyStats]| {
            let worm = stats
                .iter()
                .find(|enemy| enemy.archetype == EnemyArchetype::Worm)
                .expect("fixture worm exists");
            let per_hit = u32::from(mitigated_damage(weapon.damage_per_hit, worm.defense));
            worm.health.div_ceil(per_hit)
        };
        let baseline_cell = first_enemy_cell(weapon_row(&baseline, "Fixture Blade"));
        let tougher_cell = first_enemy_cell(weapon_row(&tougher, "Fixture Blade"));
        assert!(
            baseline_cell.starts_with(&format!("{} (", expected(&baseline_stats))),
            "{baseline_cell}"
        );
        assert!(
            tougher_cell.starts_with(&format!("{} (", expected(&tougher_stats))),
            "{tougher_cell}"
        );
        assert_ne!(baseline, tougher);
    }

    #[test]
    fn starting_offense_uses_the_equipped_weapon_and_authored_ranks() {
        let backgrounds: Backgrounds = ron::from_str(
            r#"(
                scrip: (none: 0, low: 1, medium: 2, high: 3),
                backgrounds: [(
                    id: soldier,
                    name: "Fixture Soldier",
                    description: "Fixture background",
                    theme: "Strength",
                    ranks: (vitality: 10, endurance: 10, agility: 40, strength: 40, marksmanship: 10, focus: 10, charm: 10),
                    gear: [(slot: MainHand, item: "shortsword")],
                    scrip: None,
                )],
            )"#,
        )
        .expect("fixture background catalog parses");
        let items = test_items();
        let powers = test_powers();
        let id = backgrounds.ordered().next().expect("fixture background");
        let state = backgrounds.starting_state(id, items, powers, test_recipes());
        let item = state
            .equipment
            .get(EquipmentSlot::MainHand)
            .expect("fixture has a main-hand weapon");
        let definition = &items[item];
        let (weapon, stats) = definition.attack().expect("fixture weapon is melee");
        let damage = state.ranks.effects().melee_multiplier().scale(stats.damage);
        let (impact, recovery) = weapon.timing();
        let cadence = Cadence::from_frames(impact, recovery, state.ranks.weapon_speed());
        let mut table = String::new();
        write_starting_offense(&mut table, &backgrounds, powers, test_recipes(), items, &[]);
        assert!(table.starts_with(&format!("## Offense — {}\n", backgrounds.name(id))));
        let row = weapon_row(&table, definition.name());
        assert_eq!(
            table.lines().filter(|line| line.starts_with("| ")).count(),
            2
        );

        let baseline = offense_table(
            items,
            items.ids(),
            &[],
            "baseline",
            &all_ranks(DEFAULT_RANK),
        );
        let baseline_row = weapon_row(&baseline, definition.name());
        let damage_label = damage.to_string();
        let cadence_label = cadence.label();
        assert!(row.contains(&damage_label), "{row}");
        assert!(row.contains(&cadence_label), "{row}");
        assert_ne!(row, baseline_row);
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
