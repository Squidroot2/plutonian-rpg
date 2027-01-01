use plutonian_content::{AttributeId, Backgrounds, DEFAULT_RANK, MAX_RANK};
use plutonian_game::{
    attributes::{AttributeRanks, MovementCosts},
    travel::{TravelCandidate, crossover, full_bar_actions, selected_ranks},
};

use crate::profiles::StartingProfile;

const AGILITY_REPRESENTATIVES: [u8; 8] = [1, DEFAULT_RANK, 25, 50, 75, 90, 99, MAX_RANK];

pub(crate) fn write_travel(
    out: &mut String,
    backgrounds: &Backgrounds,
    profiles: &[StartingProfile],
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
    let background_ranks = background_endurance_ranks(profiles);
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
    write_background_travel(out, backgrounds, profiles)
}

fn background_endurance_ranks(profiles: &[StartingProfile]) -> Vec<u8> {
    profiles
        .iter()
        .map(|profile| profile.ranks.rank(AttributeId::Endurance))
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

fn write_background_travel(
    out: &mut String,
    backgrounds: &Backgrounds,
    profiles: &[StartingProfile],
) -> Result<(), String> {
    out.push_str(
        "### Starting backgrounds (shipped pool and costs)\n\n\
         Each row uses that background's actual starting Endurance and Agility ranks.\n\n\
         | Background | Endurance | Agility | Pool (stamina) | Jump cost (stamina) \
         | Jumps/full bar | Dodge cost (stamina) | Dodges/full bar |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for profile in profiles {
        let effects = profile.ranks.effects();
        let costs = effects.movement_costs();
        out.push_str(&format!(
            "| {} | {} | {} | {:.2} | {:.2} | {} | {:.2} | {} |\n",
            backgrounds.name(profile.id),
            profile.ranks.rank(AttributeId::Endurance),
            profile.ranks.rank(AttributeId::Agility),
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
}
