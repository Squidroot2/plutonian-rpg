use super::model::{Cadence, EnemyStats, WeaponAttack, hits_to_kill, whole_health};
use crate::profiles::StartingProfile;
use plutonian_content::{Backgrounds, EquipmentSlot, ItemKind, Items};
use plutonian_game::{attributes::AttributeRanks, combat::mitigated_damage, equipment::Equipment};

pub(crate) fn write_enemy_summary(out: &mut String, enemies: &[EnemyStats]) {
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
            cadence_label(enemy.cadence),
            enemy.xp,
        ));
    }
    out.push('\n');
}

/// The configured XP summary, written from the enemy rows already prepared
/// for this report, immediately before the modeled route.
pub(crate) fn write_configured_xp(out: &mut String, enemies: &[EnemyStats]) {
    out.push_str("## Experience\n\n### Configured enemy XP\n\n");
    out.push_str("| Enemy | Level | Configured XP |\n|---|---:|---:|\n");
    for enemy in enemies {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            enemy.name,
            enemy.level.get(),
            enemy.xp
        ));
    }
}

fn cadence_label(cadence: Cadence) -> String {
    format!("{:.2} + {:.2}", cadence.first_hit_s, cadence.interval_s)
}

fn damage_label(weapon: &WeaponAttack) -> String {
    if weapon.ranged {
        format!("{} × {}", weapon.pellets, weapon.damage_per_hit)
    } else {
        weapon.damage_per_hit.to_string()
    }
}

fn form_label(weapon: &WeaponAttack) -> String {
    if weapon.ranged {
        format!("Ranged {:?}", weapon.weapon)
    } else {
        format!("{:?}", weapon.weapon)
    }
}

pub(crate) fn offense_table(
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
            form_label(&weapon),
            damage_label(&weapon),
            cadence_label(weapon.cadence),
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

pub(crate) fn write_starting_offense(
    out: &mut String,
    backgrounds: &Backgrounds,
    profiles: &[StartingProfile],
    items: &Items,
    enemies: &[EnemyStats],
) {
    for profile in profiles {
        let weapons = EquipmentSlot::HANDS
            .into_iter()
            .filter_map(|slot| profile.equipment.get(slot));
        out.push_str(&offense_table(
            items,
            weapons,
            enemies,
            backgrounds.name(profile.id),
            &profile.ranks,
        ));
    }
}

pub(crate) fn starting_defense_table(
    backgrounds: &Backgrounds,
    profiles: &[StartingProfile],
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
    for profile in profiles {
        let health = whole_health(profile.ranks.effects().health);
        let defense = profile.equipment.total_defense(items, false);
        out.push_str(&format!(
            "| {} | {} | {} |",
            backgrounds.name(profile.id),
            health,
            defense
        ));
        out.push_str(&defense_cells(enemies, health, defense));
        out.push('\n');
    }
    out.push('\n');
    out
}

pub(crate) fn armor_defense_table(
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

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_asset_contracts::timing::weapon_timing;
    use plutonian_content::{
        AttributeId, DEFAULT_RANK,
        test_support::{test_items, test_powers, test_recipes},
    };
    use strum::VariantArray;

    fn weapon_row<'a>(table: &'a str, weapon: &str) -> &'a str {
        table
            .lines()
            .find(|line| line.starts_with(&format!("| {weapon} |")))
            .expect("weapon row exists")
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
        let profiles = StartingProfile::prepare(&backgrounds, items, powers, test_recipes());
        let profile = profiles
            .iter()
            .find(|profile| profile.id == id)
            .expect("prepared profile for the fixture background");
        let item = profile
            .equipment
            .get(EquipmentSlot::MainHand)
            .expect("fixture has a main-hand weapon");
        let definition = &items[item];
        let (weapon, stats) = definition.attack().expect("fixture weapon is melee");
        let damage = profile
            .ranks
            .effects()
            .melee_multiplier()
            .scale(stats.damage);
        let (impact, recovery) = weapon_timing(weapon);
        let cadence = Cadence::from_frames(impact, recovery, profile.ranks.weapon_speed());
        let mut table = String::new();
        write_starting_offense(&mut table, &backgrounds, &profiles, items, &[]);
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
            &AttributeRanks::from_array([DEFAULT_RANK; AttributeId::VARIANTS.len()]),
        );
        let baseline_row = weapon_row(&baseline, definition.name());
        let expected_damage = damage.to_string();
        let expected_cadence = cadence_label(cadence);
        assert!(row.contains(&expected_damage), "{row}");
        assert!(row.contains(&expected_cadence), "{row}");
        assert_ne!(row, baseline_row);
    }
}
