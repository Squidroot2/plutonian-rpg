//! Deterministic, headless balance tables built from the shipped catalogs.
//!
//! The simulator never owns a copy of the combat or progression formulas:
//! it calls the same mitigation, attribute, weapon, and experience functions
//! as the game. It models direct hits only, with no AI, movement, stamina,
//! blocking, hit protection, or projectile travel.
//!
//! Module ownership: this module owns options, validation, catalog loading
//! (`CatalogSelection::SIM`), rank selection, and report section order.
//! `combat::model` owns enemy and weapon construction, cadence, and
//! hit/time calculations, using the shared melee timing from
//! `plutonian-asset-contracts`.
//! `combat::tables` owns the Markdown rendering of the combat tables.
//! `profiles` prepares the starting profiles once, `progression` owns the
//! modeled route rewards, and the travel formulas stay in gameplay.

use crate::{
    combat::{
        armor_defense_table, enemy_stats, offense_table, starting_defense_table,
        write_configured_xp, write_enemy_summary, write_starting_offense,
    },
    profiles::StartingProfile,
    progression::write_route,
    travel,
};
use plutonian_content::{
    AttributeId, Backgrounds, CatalogSelection, DEFAULT_RANK, Enemies, Items, MAX_RANK, Npcs,
    Placements, Powers, QuestCatalog, Recipes, load_catalogs,
};
use plutonian_game::{attributes::AttributeRanks, travel::TravelCandidate};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use strum::VariantArray;

const DEFAULT_RANK_PROFILES: [u8; 4] = [DEFAULT_RANK, 25, 50, 100];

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

    let mut rank_profiles = vec![(
        format!("Baseline ranks / all-ranks {DEFAULT_RANK}"),
        AttributeRanks::default(),
    )];
    let mut seen = BTreeSet::from([DEFAULT_RANK]);
    for &rank in rank_values {
        if seen.insert(rank) {
            rank_profiles.push((format!("All ranks {rank}"), all_ranks(rank)));
        }
    }
    for (label, ranks) in &rank_profiles {
        out.push_str(&offense_table(
            &catalogs.items,
            catalogs.items.ids(),
            &enemies,
            label,
            ranks,
        ));
    }
    let starting_profiles = StartingProfile::prepare(
        &catalogs.backgrounds,
        &catalogs.items,
        &catalogs.powers,
        &catalogs.recipes,
    );
    write_starting_offense(
        &mut out,
        &catalogs.backgrounds,
        &starting_profiles,
        &catalogs.items,
        &enemies,
    );
    for (label, ranks) in &rank_profiles {
        out.push_str(&armor_defense_table(
            &catalogs.items,
            &enemies,
            label,
            ranks,
        ));
    }
    out.push_str(&starting_defense_table(
        &catalogs.backgrounds,
        &starting_profiles,
        &catalogs.items,
        &enemies,
    ));
    write_configured_xp(&mut out, &enemies);
    write_route(
        &mut out,
        &catalogs.placements,
        &catalogs.enemies,
        &catalogs.quests,
    )?;
    travel::write_travel(
        &mut out,
        &catalogs.backgrounds,
        &starting_profiles,
        travel_candidate,
    )?;
    Ok(out)
}

fn all_ranks(rank: u8) -> AttributeRanks {
    AttributeRanks::from_array([rank; AttributeId::VARIANTS.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_content::test_support::shipped_data_root;

    #[test]
    fn custom_travel_candidate_is_reported_deterministically_and_validated() {
        let mut candidate = TravelCandidate::shipped();
        candidate.sprint_speed_mps = 9.0;
        let options = SimOptions {
            data_root: shipped_data_root(),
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
            data_root: shipped_data_root(),
            travel_candidate: Some(invalid),
            ..SimOptions::default()
        };
        let error = run(&invalid_options).expect_err("invalid candidate must be rejected");
        assert!(error.contains("walk speed"), "{error}");
    }
}
