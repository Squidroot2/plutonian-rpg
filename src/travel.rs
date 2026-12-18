//! Pure sustained-travel calculations shared by the balance simulator
//! and future live tuning trials.
//!
//! A candidate describes gait speeds, the stamina pool, sprint drain and
//! walking recovery without touching health, Uumma or any live default.
//! The shipped candidate is derived from the gameplay gait speeds, sprint
//! drain, pool and recovery formulas, so the baseline comparison and the
//! game cannot drift apart. The comparison assumes level ground and a
//! permitted sprint direction, with no burden, bonuses or other actions:
//! continuous running against repeating a full sprint followed by walking
//! back to full stamina.

use crate::{
    attributes::{
        DEFAULT_RANK, MAX_RANK, RESOURCE_MAXIMUM_BASE, RESOURCE_MAXIMUM_PER_RANK,
        STAMINA_RECOVERY_RATE,
    },
    player::{Pace, SPRINT_STAMINA_PER_SECOND, WALK_STAMINA_RECOVERY_FACTOR},
};
use az::CheckedAs;
use std::collections::BTreeSet;

/// Endurance ranks shown even when they are not near a crossover.
pub const REPRESENTATIVE_RANKS: [u8; 6] = [1, DEFAULT_RANK, 25, 50, 75, MAX_RANK];

const REFERENCE_WALK_SPEED_MPS: f64 = 2.5;
const REFERENCE_RUN_SPEED_MPS: f64 = 5.0;
const REFERENCE_SPRINT_SPEED_MPS: f64 = 7.0;
const REFERENCE_FLAT_DRAIN_PER_SECOND: f64 = 26.0;
const REFERENCE_EFFICIENT_POOL_BASE: f64 = 90.0;
const REFERENCE_EFFICIENT_POOL_PER_RANK: f64 = 1.0;
const REFERENCE_EFFICIENT_DRAIN_PER_SECOND: f64 = 16.0;
const REFERENCE_EFFICIENT_DRAIN_EXPONENT: f64 = 3.0;

/// Adjustable sustained-travel inputs, with units in the field names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelCandidate {
    /// Walking gait speed, in metres per second.
    pub walk_speed_mps: f64,
    /// Steady running gait speed, in metres per second.
    pub run_speed_mps: f64,
    /// Sprint gait speed, in metres per second.
    pub sprint_speed_mps: f64,
    /// Stamina pool at Endurance rank zero, extrapolated from the growth line.
    pub stamina_base: f64,
    /// Stamina gained per Endurance rank.
    pub stamina_per_endurance_rank: f64,
    /// Sprint drain before any Endurance discount, in stamina per second.
    pub sprint_drain_per_second: f64,
    /// Fraction of sprint drain removed at maximum Endurance, from 0 to 1.
    pub sprint_drain_endurance_fraction: f64,
    /// Shape of the Endurance sprint-drain discount curve.
    pub sprint_drain_exponent: f64,
    /// Seconds to refill an empty pool to full while walking.
    pub walk_refill_seconds: f64,
    /// Seconds to refill an empty pool to full while standing.
    pub standing_refill_seconds: f64,
}

impl Default for TravelCandidate {
    fn default() -> Self {
        Self::shipped()
    }
}

impl TravelCandidate {
    /// The shipped gameplay values, read from the owning formulas.
    pub fn shipped() -> Self {
        let walking_rate_fraction = STAMINA_RECOVERY_RATE * f64::from(WALK_STAMINA_RECOVERY_FACTOR);
        let walk_refill_seconds = 1.0 / walking_rate_fraction;
        Self {
            walk_speed_mps: f64::from(Pace::Walk.speed()),
            run_speed_mps: f64::from(Pace::Run.speed()),
            sprint_speed_mps: f64::from(Pace::Sprint.speed()),
            stamina_base: f64::from(RESOURCE_MAXIMUM_BASE),
            stamina_per_endurance_rank: f64::from(RESOURCE_MAXIMUM_PER_RANK),
            sprint_drain_per_second: f64::from(SPRINT_STAMINA_PER_SECOND),
            sprint_drain_endurance_fraction: 0.0,
            sprint_drain_exponent: 1.0,
            walk_refill_seconds,
            standing_refill_seconds: walk_refill_seconds * f64::from(WALK_STAMINA_RECOVERY_FACTOR),
        }
    }

    fn reference_speeds(mut self) -> Self {
        self.walk_speed_mps = REFERENCE_WALK_SPEED_MPS;
        self.run_speed_mps = REFERENCE_RUN_SPEED_MPS;
        self.sprint_speed_mps = REFERENCE_SPRINT_SPEED_MPS;
        self
    }

    /// The #187 speed-only trial: trial speeds over the shipped pool, flat drain and recovery.
    pub fn reference_speed_only() -> Self {
        Self::shipped().reference_speeds()
    }

    /// The #187 raise-flat-drain trial.
    pub fn reference_flat_drain() -> Self {
        let mut candidate = Self::reference_speed_only();
        candidate.sprint_drain_per_second = REFERENCE_FLAT_DRAIN_PER_SECOND;
        candidate
    }

    /// The #187 sprint-efficiency trial, with free sprinting at maximum Endurance.
    pub fn reference_endurance_efficiency() -> Self {
        let mut candidate = Self::reference_speed_only();
        candidate.stamina_base = REFERENCE_EFFICIENT_POOL_BASE;
        candidate.stamina_per_endurance_rank = REFERENCE_EFFICIENT_POOL_PER_RANK;
        candidate.sprint_drain_per_second = REFERENCE_EFFICIENT_DRAIN_PER_SECOND;
        candidate.sprint_drain_endurance_fraction = 1.0;
        candidate.sprint_drain_exponent = REFERENCE_EFFICIENT_DRAIN_EXPONENT;
        candidate
    }

    /// The three #187 starting trials, in table order.
    pub fn reference_trials() -> [(&'static str, Self); 3] {
        [
            (
                "Reference trial — change speeds only",
                Self::reference_speed_only(),
            ),
            (
                "Reference trial — raise flat drain",
                Self::reference_flat_drain(),
            ),
            (
                "Reference trial — shift growth into sprint efficiency",
                Self::reference_endurance_efficiency(),
            ),
        ]
    }

    /// Reject parameters whose travel figures would be undefined or non-finite.
    pub fn validate(&self) -> Result<(), String> {
        for (name, speed) in [
            ("walk speed", self.walk_speed_mps),
            ("run speed", self.run_speed_mps),
            ("sprint speed", self.sprint_speed_mps),
        ] {
            require_positive(name, speed)?;
        }
        require_non_negative("stamina base", self.stamina_base)?;
        require_non_negative(
            "stamina gained per Endurance rank",
            self.stamina_per_endurance_rank,
        )?;
        for rank in [1, MAX_RANK] {
            let pool = self.stamina_pool(rank);
            if !pool.is_finite() || pool <= 0.0 {
                return Err(format!(
                    "stamina pool must be positive and finite at Endurance {rank}"
                ));
            }
        }
        require_non_negative("sprint drain", self.sprint_drain_per_second)?;
        if !self.sprint_drain_endurance_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.sprint_drain_endurance_fraction)
        {
            return Err(
                "sprint drain Endurance fraction must be finite and between 0 and 1".to_owned(),
            );
        }
        require_non_negative("sprint drain exponent", self.sprint_drain_exponent)?;
        require_positive("walking refill seconds", self.walk_refill_seconds)?;
        require_positive("standing refill seconds", self.standing_refill_seconds)
    }

    /// Stamina pool for one Endurance rank: base plus growth per rank.
    pub fn stamina_pool(&self, endurance_rank: u8) -> f64 {
        self.stamina_base + self.stamina_per_endurance_rank * f64::from(endurance_rank)
    }

    /// Walking recovery at one Endurance rank, in stamina per second.
    pub fn walking_recovery_at(&self, endurance_rank: u8) -> f64 {
        self.stamina_pool(endurance_rank) / self.walk_refill_seconds
    }

    /// Standing recovery at one Endurance rank, in stamina per second.
    pub fn standing_recovery_at(&self, endurance_rank: u8) -> f64 {
        self.stamina_pool(endurance_rank) / self.standing_refill_seconds
    }

    /// Sprint drain at one Endurance rank, in stamina per second.
    ///
    /// The discount is `fraction × (rank / maximum rank)^exponent`, so a
    /// fraction of 1 makes sprinting free at maximum Endurance.
    pub fn sprint_drain_at(&self, endurance_rank: u8) -> f64 {
        let rank_fraction = f64::from(endurance_rank) / f64::from(MAX_RANK);
        let discount =
            self.sprint_drain_endurance_fraction * rank_fraction.powf(self.sprint_drain_exponent);
        self.sprint_drain_per_second * (1.0 - discount)
    }

    /// One-rank comparison; a zero sprint drain gives an unlimited sprint.
    pub fn case(&self, endurance_rank: u8) -> Result<TravelCase, String> {
        self.validate()?;
        let pool = self.stamina_pool(endurance_rank);
        let drain = self.sprint_drain_at(endurance_rank);
        let walking_recovery = self.walking_recovery_at(endurance_rank);
        let standing_recovery = self.standing_recovery_at(endurance_rank);
        let (duration, distance, cycle_speed) = if drain == 0.0 {
            (None, None, self.sprint_speed_mps)
        } else {
            let duration = pool / drain;
            let distance = duration * self.sprint_speed_mps;
            let cycle_speed = (distance + self.walk_speed_mps * self.walk_refill_seconds)
                / (duration + self.walk_refill_seconds);
            (Some(duration), Some(distance), cycle_speed)
        };
        let case = TravelCase {
            endurance_rank,
            stamina_pool: pool,
            sprint_drain_per_second: drain,
            walking_recovery_per_second: walking_recovery,
            standing_recovery_per_second: standing_recovery,
            walking_refill_seconds: self.walk_refill_seconds,
            standing_refill_seconds: self.standing_refill_seconds,
            sprint_duration_seconds: duration,
            sprint_distance_m: distance,
            cycle_speed_mps: cycle_speed,
            run_speed_mps: self.run_speed_mps,
            outcome: outcome_of(cycle_speed, self.run_speed_mps)?,
        };
        case.validate_finite()?;
        Ok(case)
    }

    /// Every valid Endurance rank, in ascending order.
    pub fn sweep(&self) -> Result<Vec<TravelCase>, String> {
        (1..=MAX_RANK).map(|rank| self.case(rank)).collect()
    }
}

/// Strict comparison of the sprint-walk cycle against steady running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleOutcome {
    /// Steady running covers more ground per unit time.
    CycleSlower,
    /// Both strategies cover ground at the same unrounded speed.
    Tie,
    /// The cycle covers more ground per unit time.
    CycleFaster,
}

impl CycleOutcome {
    /// Short report label for the outcome.
    pub fn label(self) -> &'static str {
        match self {
            Self::CycleSlower => "running faster",
            Self::Tie => "tie",
            Self::CycleFaster => "cycle faster",
        }
    }
}

/// Sustained-travel figures for one Endurance rank under one candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelCase {
    /// Endurance rank this case evaluates.
    pub endurance_rank: u8,
    /// Full stamina pool, in stamina.
    pub stamina_pool: f64,
    /// Sprint drain, in stamina per second.
    pub sprint_drain_per_second: f64,
    /// Walking recovery rate, in stamina per second.
    pub walking_recovery_per_second: f64,
    /// Standing recovery rate, in stamina per second.
    pub standing_recovery_per_second: f64,
    /// Seconds to refill from empty while walking.
    pub walking_refill_seconds: f64,
    /// Seconds to refill from empty while standing.
    pub standing_refill_seconds: f64,
    /// Uninterrupted sprint duration in seconds; `None` means unlimited.
    pub sprint_duration_seconds: Option<f64>,
    /// Uninterrupted sprint distance in metres; `None` means unlimited.
    pub sprint_distance_m: Option<f64>,
    /// Full sprint plus walking refill cycle speed, in metres per second.
    pub cycle_speed_mps: f64,
    /// Steady running speed, in metres per second.
    pub run_speed_mps: f64,
    /// Cycle outcome against steady running at unrounded speeds.
    pub outcome: CycleOutcome,
}

impl TravelCase {
    fn validate_finite(&self) -> Result<(), String> {
        for (name, value) in [
            ("stamina pool", self.stamina_pool),
            ("sprint drain", self.sprint_drain_per_second),
            ("walking recovery", self.walking_recovery_per_second),
            ("standing recovery", self.standing_recovery_per_second),
            ("walking refill", self.walking_refill_seconds),
            ("standing refill", self.standing_refill_seconds),
            ("cycle speed", self.cycle_speed_mps),
            ("run speed", self.run_speed_mps),
        ] {
            require_finite(name, value)?;
        }
        for (name, value) in [
            ("sprint duration", self.sprint_duration_seconds),
            ("sprint distance", self.sprint_distance_m),
        ] {
            if let Some(value) = value {
                require_finite(name, value)?;
            }
        }
        Ok(())
    }
}

/// Where the sprint-walk cycle first strictly beats steady running.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrossoverSummary {
    /// Ranks whose unrounded cycle speed exactly equals running.
    pub tie_ranks: Vec<u8>,
    /// First rank whose cycle speed strictly exceeds running, if any.
    pub first_faster_rank: Option<u8>,
}

impl CrossoverSummary {
    /// Whether the cycle is already faster at Endurance rank 1.
    pub fn wins_from_outset(&self) -> bool {
        self.first_faster_rank == Some(1)
    }

    /// One-sentence report label distinguishing ties from a strict win.
    pub fn label(&self) -> String {
        if self.wins_from_outset() {
            return "cycling wins from the outset at Endurance 1".to_owned();
        }
        let mut label = tie_label(&self.tie_ranks);
        match self.first_faster_rank {
            Some(rank) => {
                if !label.is_empty() {
                    label.push_str("; ");
                }
                label.push_str(&format!("first strictly faster at Endurance {rank}"));
            }
            None => {
                if !label.is_empty() {
                    label.push_str("; ");
                }
                label.push_str(&format!(
                    "cycling never beats steady running in ranks 1..={MAX_RANK}"
                ));
            }
        }
        label
    }
}

/// Summarize a full sweep, keeping ties distinct from the first strict win.
pub fn crossover(cases: &[TravelCase]) -> CrossoverSummary {
    let mut summary = CrossoverSummary::default();
    for case in cases {
        match case.outcome {
            CycleOutcome::Tie => summary.tie_ranks.push(case.endurance_rank),
            CycleOutcome::CycleFaster if summary.first_faster_rank.is_none() => {
                summary.first_faster_rank = Some(case.endurance_rank);
            }
            CycleOutcome::CycleSlower | CycleOutcome::CycleFaster => {}
        }
    }
    summary
}

/// Representative ranks, extra ranks and ranks around every crossover point.
pub fn selected_ranks(summary: &CrossoverSummary, extra_ranks: &[u8]) -> Vec<u8> {
    let mut selected: BTreeSet<u8> = REPRESENTATIVE_RANKS.into_iter().collect();
    selected.extend(
        extra_ranks
            .iter()
            .copied()
            .filter(|&rank| (1..=MAX_RANK).contains(&rank)),
    );
    let around = |rank: u8, selected: &mut BTreeSet<u8>| {
        for neighbour in [rank.saturating_sub(1), rank, rank.saturating_add(1)] {
            if (1..=MAX_RANK).contains(&neighbour) {
                selected.insert(neighbour);
            }
        }
    };
    for &rank in &summary.tie_ranks {
        around(rank, &mut selected);
    }
    if let Some(rank) = summary.first_faster_rank {
        around(rank, &mut selected);
    }
    selected.into_iter().collect()
}

/// Whole actions purchasable from one full pool; `None` means the action is free.
pub fn full_bar_actions(pool: f64, cost: f64) -> Result<Option<u32>, String> {
    require_finite("stamina pool", pool)?;
    require_finite("action cost", cost)?;
    if pool < 0.0 || cost < 0.0 {
        return Err("stamina pool and action cost must not be negative".to_owned());
    }
    if cost == 0.0 {
        return Ok(None);
    }
    let ratio = pool / cost;
    if ratio >= f64::from(u32::MAX) {
        return Ok(Some(u32::MAX));
    }
    ratio
        .floor()
        .checked_as::<u32>()
        .map(Some)
        .ok_or_else(|| "actions per full bar out of range".to_owned())
}

fn outcome_of(cycle_speed: f64, run_speed: f64) -> Result<CycleOutcome, String> {
    match cycle_speed.partial_cmp(&run_speed) {
        Some(std::cmp::Ordering::Less) => Ok(CycleOutcome::CycleSlower),
        Some(std::cmp::Ordering::Equal) => Ok(CycleOutcome::Tie),
        Some(std::cmp::Ordering::Greater) => Ok(CycleOutcome::CycleFaster),
        None => Err("cycle and run speeds must be finite to compare".to_owned()),
    }
}

fn tie_label(tie_ranks: &[u8]) -> String {
    match tie_ranks {
        [] => String::new(),
        [rank] => format!("tie at Endurance {rank}"),
        ranks => format!(
            "ties at Endurance {}",
            ranks
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn require_finite(name: &str, value: f64) -> Result<(), String> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(format!("{name} must be finite"))
    }
}

fn require_positive(name: &str, value: f64) -> Result<(), String> {
    require_finite(name, value)?;
    if value > 0.0 {
        Ok(())
    } else {
        Err(format!("{name} must be positive"))
    }
}

fn require_non_negative(name: &str, value: f64) -> Result<(), String> {
    require_finite(name, value)?;
    if value >= 0.0 {
        Ok(())
    } else {
        Err(format!("{name} must not be negative"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::{AttributeEffects, AttributeId, AttributeRanks},
        player::{Stamina, WALK_STAMINA_RECOVERY_FACTOR},
    };

    fn summary_for(candidate: &TravelCandidate) -> CrossoverSummary {
        let cases = candidate.sweep().expect("candidate sweep builds");
        crossover(&cases)
    }

    #[test]
    fn reference_trials_reproduce_the_documented_crossovers() {
        let expected = [(vec![20], 21), (vec![50], 51), (vec![50], 51)];
        for ((_, candidate), (ties, first_faster)) in TravelCandidate::reference_trials()
            .into_iter()
            .zip(expected)
        {
            let summary = summary_for(&candidate);
            assert_eq!(summary.tie_ranks, ties);
            assert_eq!(summary.first_faster_rank, Some(first_faster));
            let cases = candidate.sweep().expect("candidate sweep builds");
            for case in &cases {
                assert!(case.cycle_speed_mps.is_finite(), "{case:?}");
            }
        }
    }

    #[test]
    fn shipped_candidate_matches_the_gameplay_pool_drain_and_recovery() {
        let candidate = TravelCandidate::shipped();
        candidate.validate().expect("shipped candidate is valid");
        for rank in [1, DEFAULT_RANK, 50, MAX_RANK] {
            let effects = AttributeRanks::default()
                .with_rank(AttributeId::Endurance, rank)
                .effects();
            let case = candidate.case(rank).expect("shipped case builds");
            assert_eq!(case.stamina_pool, effects.stamina);
            assert_eq!(
                case.sprint_drain_per_second,
                f64::from(SPRINT_STAMINA_PER_SECOND)
            );
            assert_eq!(
                case.walking_recovery_per_second,
                effects.stamina_per_second * f64::from(WALK_STAMINA_RECOVERY_FACTOR)
            );
            assert_eq!(
                case.standing_recovery_per_second,
                effects.stamina_per_second
            );
            assert_eq!(case.run_speed_mps, f64::from(Pace::Run.speed()));
        }
    }

    #[test]
    fn shipped_candidate_replays_a_full_drain_and_walking_recovery_cycle() {
        let candidate = TravelCandidate::shipped();
        let effects = AttributeEffects::from(&AttributeRanks::default());
        let case = candidate.case(DEFAULT_RANK).expect("baseline case builds");
        let step = 1.0_f32 / 64.0;
        let mut stamina = Stamina::new(effects.stamina, effects.stamina_per_second);
        let mut drained_seconds = 0.0_f64;
        while stamina.current() > 0.0 {
            stamina.drain_sprint_at(case.sprint_drain_per_second, step);
            drained_seconds += f64::from(step);
            assert!(
                drained_seconds < 10_000.0,
                "sprint must drain in bounded steps"
            );
        }
        let expected_drain = case
            .sprint_duration_seconds
            .expect("shipped drain is positive");
        assert!(
            (drained_seconds - expected_drain).abs() <= f64::from(step) + f64::EPSILON,
            "drain {drained_seconds}s vs formula {expected_drain}s"
        );

        let mut walking_seconds = 0.0_f64;
        while stamina.current() < stamina.maximum() {
            stamina.recover_walking(step);
            walking_seconds += f64::from(step);
            assert!(
                walking_seconds < 10_000.0,
                "walking must refill in bounded steps"
            );
        }
        assert!(
            (walking_seconds - case.walking_refill_seconds).abs() <= f64::from(step) + f64::EPSILON,
            "walking refill {walking_seconds}s vs formula {}s",
            case.walking_refill_seconds
        );
        assert_eq!(stamina.current(), stamina.maximum());
    }

    #[test]
    fn endurance_and_agility_change_jumps_per_full_bar_independently() {
        let baseline = AttributeRanks::default().effects();
        let baseline_costs = baseline.movement_costs();
        let pool_actions = |pool: f64| {
            full_bar_actions(pool, f64::from(baseline_costs.jump))
                .expect("baseline jump cost is valid")
        };
        let larger_pool = AttributeRanks::default()
            .with_rank(AttributeId::Endurance, MAX_RANK)
            .effects();
        assert_eq!(
            larger_pool.movement_costs(),
            baseline_costs,
            "Endurance alone must not change Agility costs"
        );
        assert!(
            pool_actions(larger_pool.stamina) > pool_actions(baseline.stamina),
            "a larger pool buys more jumps at the same cost"
        );

        let agile = AttributeRanks::default()
            .with_rank(AttributeId::Agility, MAX_RANK)
            .effects();
        assert_eq!(agile.stamina, baseline.stamina);
        assert_eq!(agile.movement_costs().jump, 0.0);
        assert_eq!(
            full_bar_actions(agile.stamina, f64::from(agile.movement_costs().jump))
                .expect("free jump cost is valid"),
            None,
            "maximum Agility jumps are free and unlimited per full bar"
        );
        let mid_agility = AttributeRanks::default()
            .with_rank(AttributeId::Agility, 50)
            .effects();
        assert!(
            full_bar_actions(
                baseline.stamina,
                f64::from(mid_agility.movement_costs().jump)
            )
            .expect("mid Agility jump cost is valid")
                > pool_actions(baseline.stamina),
            "cheaper jumps buy more jumps from the same pool"
        );
    }

    #[test]
    fn free_sprint_at_maximum_endurance_has_no_duration_or_invalid_speed() {
        let candidate = TravelCandidate::reference_endurance_efficiency();
        let case = candidate.case(MAX_RANK).expect("free sprint case builds");
        assert_eq!(case.sprint_drain_per_second, 0.0);
        assert_eq!(case.sprint_duration_seconds, None);
        assert_eq!(case.sprint_distance_m, None);
        assert_eq!(case.cycle_speed_mps, candidate.sprint_speed_mps);
        assert!(case.cycle_speed_mps.is_finite());
        assert_eq!(case.outcome, CycleOutcome::CycleFaster);

        let mut flat_free = TravelCandidate::shipped();
        flat_free.sprint_drain_per_second = 0.0;
        let early = flat_free.case(1).expect("flat free sprint case builds");
        assert_eq!(early.sprint_duration_seconds, None);
        assert_eq!(early.cycle_speed_mps, flat_free.sprint_speed_mps);
    }

    #[test]
    fn crossover_reports_outset_wins_ties_and_no_crossing() {
        assert!(summary_for(&TravelCandidate::shipped()).wins_from_outset());

        let mut never = TravelCandidate::reference_speed_only();
        never.sprint_speed_mps = never.run_speed_mps;
        let never_summary = summary_for(&never);
        assert_eq!(never_summary.first_faster_rank, None);
        assert!(
            never_summary.label().contains("never beats"),
            "{}",
            never_summary.label()
        );

        let mut outset = TravelCandidate::shipped();
        outset.sprint_drain_per_second = 0.0;
        let outset_summary = summary_for(&outset);
        assert!(outset_summary.wins_from_outset());
        assert!(outset_summary.label().contains("from the outset"));
    }

    #[test]
    fn invalid_candidates_are_rejected_without_panicking() {
        let shipped = TravelCandidate::shipped();
        let mutations: Vec<TravelCandidate> = vec![
            TravelCandidate {
                walk_speed_mps: 0.0,
                ..shipped
            },
            TravelCandidate {
                run_speed_mps: -1.0,
                ..shipped
            },
            TravelCandidate {
                sprint_speed_mps: f64::NAN,
                ..shipped
            },
            TravelCandidate {
                stamina_base: 0.0,
                stamina_per_endurance_rank: 0.0,
                ..shipped
            },
            TravelCandidate {
                stamina_base: f64::INFINITY,
                ..shipped
            },
            TravelCandidate {
                sprint_drain_per_second: -1.0,
                ..shipped
            },
            TravelCandidate {
                sprint_drain_endurance_fraction: 1.5,
                ..shipped
            },
            TravelCandidate {
                sprint_drain_exponent: -1.0,
                ..shipped
            },
            TravelCandidate {
                walk_refill_seconds: 0.0,
                ..shipped
            },
            TravelCandidate {
                standing_refill_seconds: -1.0,
                ..shipped
            },
        ];
        for candidate in mutations {
            assert!(candidate.validate().is_err(), "{candidate:?}");
            assert!(candidate.case(DEFAULT_RANK).is_err(), "{candidate:?}");
            assert!(candidate.sweep().is_err(), "{candidate:?}");
        }
        assert!(full_bar_actions(-1.0, 1.0).is_err());
        assert!(full_bar_actions(1.0, f64::NAN).is_err());
    }

    #[test]
    fn sweeps_are_deterministic_and_selected_ranks_include_crossovers() {
        let candidate = TravelCandidate::reference_flat_drain();
        assert_eq!(
            candidate.sweep().expect("first sweep builds"),
            candidate.sweep().expect("second sweep builds")
        );
        let summary = summary_for(&candidate);
        let selected = selected_ranks(&summary, &[10, 15]);
        for rank in [1, 10, 15, 25, 49, 50, 51, 52, 100] {
            assert!(
                selected.contains(&rank),
                "missing rank {rank} in {selected:?}"
            );
        }
        assert_eq!(
            selected
                .windows(2)
                .filter(|pair| pair[0] >= pair[1])
                .count(),
            0,
            "selected ranks must be strictly ascending"
        );
    }
}
