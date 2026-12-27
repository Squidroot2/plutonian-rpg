//! Opt-in seeded schedule-shuffle checks reusing canonical headless scenarios.

use crate::headless_harness::schedule_debug::{
    SCHEDULE_SHUFFLE_SEEDS, SHUFFLE_SEED_ENV, SINGLE_THREADED_ENV, ScheduleDebugConfig,
    single_threaded_from_env, with_config,
};

fn replay_command(test_filter: &str, cfg: ScheduleDebugConfig) -> String {
    let single = if cfg.single_threaded {
        format!("{SINGLE_THREADED_ENV}=1 ")
    } else {
        String::new()
    };
    format!(
        "{SHUFFLE_SEED_ENV}={} {single}cargo test --locked --features schedule-shuffle {test_filter} -- --exact",
        cfg.seed,
    )
}

fn run_across_seeds(label: &str, test_filter: &str, scenario: fn()) {
    let single_threaded = single_threaded_from_env();
    let mut failures = Vec::new();
    for seed in SCHEDULE_SHUFFLE_SEEDS {
        let cfg = ScheduleDebugConfig {
            seed,
            single_threaded,
        };
        let result = std::panic::catch_unwind(|| with_config(cfg, scenario));
        match result {
            Ok(()) => {
                eprintln!(
                    "[schedule-shuffle] {label} seed={seed} mode={}: PASS",
                    cfg.mode_label()
                );
            }
            Err(_) => {
                let cmd = replay_command(test_filter, cfg);
                eprintln!(
                    "[schedule-shuffle] {label} seed={seed} mode={}: FAIL (replay: {cmd})",
                    cfg.mode_label()
                );
                failures.push((seed, cmd));
            }
        }
    }
    if !failures.is_empty() {
        let details = failures
            .iter()
            .map(|(seed, cmd)| format!("  seed={seed}: {cmd}"))
            .collect::<Vec<_>>()
            .join("\n");
        panic!(
            "{label} failed under {} schedule-shuffle seed(s):\n{details}",
            failures.len()
        );
    }
}

#[test]
fn relay_progression_holds_across_shuffle_seeds() {
    run_across_seeds(
        "relay::old_relay_hatch_gate_and_log_follow_quest_progression",
        "headless::relay::old_relay_hatch_gate_and_log_follow_quest_progression",
        super::relay::old_relay_hatch_gate_and_log_follow_quest_progression,
    );
}

#[test]
fn area_transfer_failure_recovery_holds_across_shuffle_seeds() {
    run_across_seeds(
        "area_instances::failed_preparation_and_duplicate_requests_keep_the_resident_run_consistent",
        "headless::area_instances::failed_preparation_and_duplicate_requests_keep_the_resident_run_consistent",
        super::area_instances::failed_preparation_and_duplicate_requests_keep_the_resident_run_consistent,
    );
}

#[test]
fn sleep_checkpoint_and_death_recovery_holds_across_shuffle_seeds() {
    run_across_seeds(
        "progression::sleep_progression_loop_covers_character_tent_inn_reload_and_death_continue",
        "headless::progression::sleep_progression_loop_covers_character_tent_inn_reload_and_death_continue",
        super::progression::sleep_progression_loop_covers_character_tent_inn_reload_and_death_continue,
    );
}

#[test]
fn combat_react_phase_orders_frame_consumers_across_shuffle_seeds() {
    run_across_seeds(
        "combat_reactions::react_phase_test_reaction_precedes_frame_consumers",
        "headless::combat_reactions::react_phase_test_reaction_precedes_frame_consumers",
        super::combat_reactions::react_phase_test_reaction_precedes_frame_consumers,
    );
}

#[test]
fn hit_and_bed_request_same_frame_saves_current_state_across_shuffle_seeds() {
    run_across_seeds(
        "combat_reactions::hit_on_bed_request_frame_saves_current_alarm_and_journal",
        "headless::combat_reactions::hit_on_bed_request_frame_saves_current_alarm_and_journal",
        super::combat_reactions::hit_on_bed_request_frame_saves_current_alarm_and_journal,
    );
}
