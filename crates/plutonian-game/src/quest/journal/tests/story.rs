use super::*;

#[test]
fn a_completed_relay_exit_opens_the_cave_quest_once_for_friendly_players() {
    let mut journal = test_journal();
    journal.record(QuestAction::ReturnedThroughRelayHatch);
    assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    journal.record(QuestAction::EnteredRelay);
    journal.offer_cavern_report();
    assert_eq!(journal.status(OLD_RELAY), Some(QuestStatus::Active));
    assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);

    journal.record(QuestAction::OpenedArchiveGate);
    journal.record(QuestAction::ReadSurveyLog);
    journal.take_completion_xp();
    assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);
    journal.offer_cavern_report();
    assert!(journal.expects_fact(FactId::new("reported_archive_hushcap")));
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    journal.offer_cavern_report();
    assert!(!journal.expects_fact(FactId::new("reported_archive_hushcap")));
    assert_eq!(journal.progress[&CONTAIN_THE_HUSHCAPS].completed, [0]);
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn the_relay_warning_replaces_nemis_briefing_on_the_solo_route() {
    for attacked_before_return in [true, false] {
        let mut journal = test_relay_journal();
        if attacked_before_return {
            journal.record(QuestAction::AttackedNemi);
        }
        journal.offer_cavern_report();
        if !attacked_before_return {
            journal.record(QuestAction::AttackedNemi);
        }
        assert_eq!(
            journal.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(!journal.expects_fact(FactId::new("reported_archive_hushcap")));
        assert_eq!(journal.progress[&CONTAIN_THE_HUSHCAPS].completed, [0]);
    }
}

#[test]
fn qualifying_defeats_can_open_the_gate_before_the_report_is_delivered() {
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    defeat_cavern_hushcaps(&mut journal);
    assert!(journal.defeat_satisfied(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE));
    assert!(journal.expects_fact(FactId::new("reported_archive_hushcap")));
    assert!(!journal.is_complete(CONTAIN_THE_HUSHCAPS));
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    // The early defeats carry through to the return objective;
    // completion XP is paid at the report, not at the fifth defeat.
    assert_eq!(
        journal.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
    assert_eq!(journal.take_completion_xp(), 0);
    journal.record_fact(FactId::new("reported_cavern_hushcaps"));
    assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
    let reward: u64 = u64::from(
        journal
            .catalog
            .completion_xp(CONTAIN_THE_HUSHCAPS)
            .expect("contain reward"),
    );
    assert_eq!(journal.take_completion_xp(), reward);
    journal.record_fact(FactId::new("reported_cavern_hushcaps"));
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn the_solo_route_completes_contain_without_reporting_or_greeting() {
    for attacked_before_report in [true, false] {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        if attacked_before_report {
            journal.record(QuestAction::AttackedNemi);
        } else {
            journal.record_fact(FactId::new("reported_archive_hushcap"));
            journal.record(QuestAction::AttackedNemi);
        }
        defeat_cavern_hushcaps(&mut journal);
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(CONTAIN_THE_HUSHCAPS)
                .expect("contain reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        assert_eq!(journal.status(GREET_THE_CARAVAN), None);
        assert!(!journal.has_fact(FactId::new("accepted_greet_caravan")));
    }
}

#[test]
fn contain_snapshots_restore_at_defeat_and_return_without_starting_greeting() {
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    let at_defeat = journal.snapshot();
    let mut restored =
        restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &at_defeat)
            .expect("active-at-defeat snapshot restores");
    assert_eq!(
        restored.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    assert!(!restored.expects_fact(FactId::new("reported_cavern_hushcaps")));
    defeat_cavern_hushcaps(&mut restored);
    assert!(restored.expects_fact(FactId::new("reported_cavern_hushcaps")));

    let at_return = restored.snapshot();
    let mut restored =
        restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &at_return)
            .expect("active-at-return snapshot restores");
    assert_eq!(restored.take_completion_xp(), 0);
    restored.record_fact(FactId::new("reported_cavern_hushcaps"));
    assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
    assert_eq!(restored.status(GREET_THE_CARAVAN), None);

    // A completed snapshot (the pre-change save shape) never starts
    // greeting the caravan retroactively.
    let completed = restored.snapshot();
    let mut restored =
        restore_test_journal_from(journal.catalog, WorldLayout::Campaign, &completed)
            .expect("completed snapshot restores");
    assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
    assert_eq!(restored.status(GREET_THE_CARAVAN), None);
    restored.record_fact(FactId::new("reported_cavern_hushcaps"));
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn early_core_recovery_credits_the_objective_without_skipping_the_meeting() {
    let mut journal = test_journal();
    journal.record(QuestAction::RecoveredCore);
    journal.record(QuestAction::RecoveredCore);
    assert!(journal.expects_fact(crate::quest::TALKED_TO_NEMI));
    assert!(!journal.expects_fact(FactId::new("returned_beacon_core")));
    assert!(!journal.beacon_powered());
    assert_eq!(journal.progress[&LAST_LIGHT].completed, [1]);

    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    assert!(journal.expects_fact(FactId::new("returned_beacon_core")));
    assert!(!journal.beacon_powered());
    assert_eq!(journal.progress[&LAST_LIGHT].completed, [1, 0]);

    journal.record_fact(FactId::new("returned_beacon_core"));
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.beacon_powered());
    assert_eq!(journal.progress[&LAST_LIGHT].completed, [1, 0, 2]);
}

#[test]
fn early_hatch_discovery_runs_alongside_last_light_and_keeps_relay_steps_in_order() {
    let mut journal = test_journal();
    journal.record(QuestAction::InspectedSealedHatch);
    journal.record(QuestAction::InspectedSealedHatch);
    journal.record(QuestAction::EnteredRelay);
    assert_eq!(
        journal
            .entries()
            .map(|(_, progress)| progress.completed.len())
            .collect::<Vec<_>>(),
        [0, 0]
    );
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    assert_eq!(
        journal
            .entries()
            .map(|(_, progress)| progress.completed.len())
            .collect::<Vec<_>>(),
        [1, 0]
    );
    journal.record(QuestAction::RecoveredCore);
    journal.record(QuestAction::RecoveredCore);
    assert!(!journal.is_complete(LAST_LIGHT));
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.is_complete(LAST_LIGHT));
    assert!(journal.expects(QuestAction::EnteredRelay));
    journal.record(QuestAction::EnteredRelay);
    journal.record(QuestAction::ReadSurveyLog);
    assert!(!journal.is_complete(OLD_RELAY));
    journal.record(QuestAction::OpenedArchiveGate);
    journal.record(QuestAction::ReadSurveyLog);
    journal.record(QuestAction::ReadSurveyLog);
    assert!(journal.is_complete(OLD_RELAY));
    assert_eq!(journal.entries().count(), 3);
}

/// A journal where the player slept before either beacon route,
/// then restored the beacon by that route.
fn beacon_route_journal(solo_route: bool) -> QuestJournal {
    let mut journal = test_journal();
    journal.record(QuestAction::RestedAtBed);
    assert_eq!(
        journal.status(REST_BEFORE_THE_RELAY),
        None,
        "sleeping before the beacon cannot pre-complete the rest quest"
    );
    if solo_route {
        for action in [
            QuestAction::AttackedNemi,
            QuestAction::RecoveredCore,
            QuestAction::InstalledCore,
        ] {
            journal.record(action);
        }
    } else {
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
    }
    journal
}

#[test]
fn rest_quest_starts_once_beside_the_relay_from_either_beacon_route() {
    let expected_xp = u64::from(
        test_journal()
            .catalog
            .completion_xp(REST_BEFORE_THE_RELAY)
            .expect("rest quest XP"),
    );
    for solo_route in [false, true] {
        let mut journal = beacon_route_journal(solo_route);
        assert!(journal.beacon_powered());
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active),
            "the rest quest must open alongside the Relay objective"
        );
        assert_eq!(
            journal
                .entries()
                .filter(|(quest, _)| quest.id == REST_BEFORE_THE_RELAY)
                .count(),
            1,
            "the rest quest starts exactly once"
        );
        assert!(
            journal.expects(QuestAction::EnteredRelay),
            "the powered hatch stays usable at once, before any rest"
        );
        journal.take_completion_xp();
        // Re-recording the beacon finale must not restart the
        // rest quest or pay its reward a second time.
        if solo_route {
            journal.record(QuestAction::InstalledCore);
        } else {
            journal.record_fact(FactId::new("returned_beacon_core"));
        }
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record(QuestAction::RestedAtBed);
        assert!(journal.is_complete(REST_BEFORE_THE_RELAY));
        assert_eq!(journal.take_completion_xp(), expected_xp);
        journal.record(QuestAction::RestedAtBed);
        assert_eq!(journal.take_completion_xp(), 0);
    }
}

#[test]
fn attack_before_conversation_opens_the_solo_route_and_keeps_relay_waiting() {
    let mut journal = test_journal();
    journal.record(QuestAction::InspectedSealedHatch);
    journal.record(QuestAction::AttackedNemi);
    assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
    assert_eq!(journal.status(RELIGHT_BEACON), Some(QuestStatus::Active));
    assert!(journal.expects(QuestAction::RecoveredCore));
    assert!(!journal.expects(QuestAction::EnteredRelay));
    assert!(!journal.beacon_powered());

    journal.record(QuestAction::RecoveredCore);
    journal.record(QuestAction::InstalledCore);
    assert!(journal.beacon_powered());
    assert!(journal.expects(QuestAction::EnteredRelay));
    assert!(journal.is_complete(RELIGHT_BEACON));
    assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
}

#[test]
fn attack_with_a_core_skips_solo_recovery_and_keeps_actual_objective_history() {
    let mut journal = test_journal();
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record(QuestAction::AttackedNemi);
    journal.record(QuestAction::AttackedNemi);
    let last_light = journal.progress.get(&LAST_LIGHT).expect("started quest");
    assert_eq!(last_light.completed, [0, 1]);
    assert!(
        matches!(&last_light.outcome, QuestOutcome::Failed(reason) if reason.contains("attacked Nemi"))
    );
    assert!(journal.expects(QuestAction::InstalledCore));
    assert!(!journal.expects_fact(FactId::new("returned_beacon_core")));
    journal.record(QuestAction::InstalledCore);
    assert_eq!(
        journal
            .progress
            .get(&RELIGHT_BEACON)
            .expect("solo quest")
            .completed,
        [1]
    );
    assert!(journal.expects(QuestAction::EnteredRelay));
}

#[test]
fn attack_after_early_recovery_opens_the_solo_route_at_installation() {
    let mut journal = test_journal();
    journal.record(QuestAction::RecoveredCore);
    journal.record(QuestAction::AttackedNemi);

    assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
    assert_eq!(journal.progress[&LAST_LIGHT].completed, [1]);
    assert!(journal.progress[&RELIGHT_BEACON].completed.is_empty());
    assert!(journal.expects(QuestAction::InstalledCore));
    assert!(!journal.beacon_powered());

    journal.record(QuestAction::InstalledCore);
    assert!(journal.is_complete(RELIGHT_BEACON));
    assert!(journal.expects(QuestAction::EnteredRelay));
}

#[test]
fn attack_after_turn_in_preserves_the_completed_quest_and_power() {
    let mut journal = test_journal();
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    journal.record(QuestAction::AttackedNemi);
    assert!(journal.is_complete(LAST_LIGHT));
    assert!(journal.beacon_powered());
    assert!(journal.expects(QuestAction::EnteredRelay));
    assert_eq!(journal.status(RELIGHT_BEACON), None);
}

#[test]
fn worm_nest_quest_activates_without_relay_or_beacon_and_awards_xp_once() {
    let mut arena =
        QuestJournal::new_with_auto_track(test_journal().catalog, WorldLayout::SmokeArena, true);
    arena.sync_discovered_locations([ContentId::new("worm_nest")]);
    arena.record(QuestAction::EnteredWormNest);
    arena.record(QuestAction::SightedBroodmother);
    arena.record(QuestAction::DefeatedBroodmother);
    assert_eq!(arena.status(WORM_NEST), None);
    assert_eq!(arena.take_completion_xp(), 0);

    let mut journal = test_journal();
    assert_eq!(journal.status(WORM_NEST), None);
    // Out-of-order sighting before entry does not activate or skip Enter.
    journal.sync_discovered_locations([ContentId::new("worm_nest")]);
    assert_eq!(journal.status(WORM_NEST), Some(QuestStatus::Active));
    assert_eq!(
        journal.progress[&WORM_NEST].outcome,
        QuestOutcome::Active(0)
    );
    assert_eq!(journal.take_completion_xp(), 0);

    journal.record(QuestAction::DefeatedBroodmother);
    assert_eq!(
        journal.progress[&WORM_NEST].outcome,
        QuestOutcome::Active(0)
    );
    assert!(journal.progress[&WORM_NEST].completed.is_empty());

    let mut fresh = test_journal();
    fresh.sync_discovered_locations([ContentId::new("worm_nest")]);
    assert_eq!(fresh.progress[&WORM_NEST].outcome, QuestOutcome::Active(0));

    fresh.record(QuestAction::EnteredWormNest);
    assert_eq!(fresh.progress[&WORM_NEST].outcome, QuestOutcome::Active(1));
    assert_eq!(fresh.progress[&WORM_NEST].completed, [0]);

    fresh.record(QuestAction::SightedBroodmother);
    assert_eq!(fresh.progress[&WORM_NEST].outcome, QuestOutcome::Active(2));
    assert_eq!(fresh.progress[&WORM_NEST].completed, [0, 1]);
    assert_eq!(fresh.take_completion_xp(), 0);

    let expected_xp = u64::from(
        fresh
            .catalog
            .completion_xp(WORM_NEST)
            .expect("worm_nest XP"),
    );
    fresh.record(QuestAction::DefeatedBroodmother);
    assert_eq!(fresh.status(WORM_NEST), Some(QuestStatus::Completed));
    assert_eq!(fresh.progress[&WORM_NEST].completed, [0, 1, 2]);
    assert_eq!(fresh.take_completion_xp(), expected_xp);

    fresh.record(QuestAction::DefeatedBroodmother);
    assert_eq!(fresh.take_completion_xp(), 0);
}
