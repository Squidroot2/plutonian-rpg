use super::*;

/// A two-objective quest for tracking tests: `advance_on` moves
/// step to finish, `complete_on` completes from finish.
fn tracking_quest(
    id: QuestId,
    starts_when: Vec<Condition>,
    advance_on: QuestAction,
    complete_on: QuestAction,
) -> QuestDefinition {
    QuestDefinition {
        source: SourcePath::default(),
        id,
        title: "Tracking Quest".into(),
        summary: "Summary".into(),
        completion: "Done".into(),
        completion_xp: 10,
        outpost_only: false,
        requires_beacon: false,
        depends_on: Vec::new(),
        critical: false,
        guard_hostility: None,
        starts_when,
        first_objective: "step".into(),
        interrupts: Vec::new(),
        objectives: vec![
            Objective {
                id: "step".into(),
                title: "Step".into(),
                directions: "Directions".into(),
                carry_goal: None,
                transitions: vec![Transition {
                    when: Condition::Action(advance_on),
                    to: Destination::Objective("finish".into()),
                    credit: true,
                    credit_early: false,
                }],
            },
            Objective {
                id: "finish".into(),
                title: "Finish".into(),
                directions: "Directions".into(),
                carry_goal: None,
                transitions: vec![Transition {
                    when: Condition::Action(complete_on),
                    to: Destination::Complete,
                    credit: true,
                    credit_early: false,
                }],
            },
        ],
    }
}

/// A quest whose first objective settles as soon as it starts,
/// so it resolves within the same action that started it.
fn immediately_resolving_quest(id: QuestId, to: Destination) -> QuestDefinition {
    QuestDefinition {
        source: SourcePath::default(),
        id,
        title: "Transient Quest".into(),
        summary: "Summary".into(),
        completion: "Done".into(),
        completion_xp: 10,
        outpost_only: false,
        requires_beacon: false,
        depends_on: Vec::new(),
        critical: false,
        guard_hostility: None,
        starts_when: vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
            ContentId::new("inn"),
        ))],
        first_objective: "step".into(),
        interrupts: Vec::new(),
        objectives: vec![Objective {
            id: "step".into(),
            title: "Step".into(),
            directions: "Directions".into(),
            carry_goal: None,
            transitions: vec![Transition {
                when: Condition::Predicate(QuestPredicate::LocationDiscovered(ContentId::new(
                    "inn",
                ))),
                to,
                credit: true,
                credit_early: false,
            }],
        }],
    }
}

fn journal_with_tracking_quests(extra: Vec<QuestDefinition>, auto_track: bool) -> QuestJournal {
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().extend(extra);
    catalog.validate().expect("valid tracking test catalog");
    QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, auto_track)
}

fn tracked_ids(journal: &QuestJournal) -> Vec<&str> {
    journal.tracked_quests().iter().map(|id| id.key()).collect()
}

#[test]
fn simultaneous_starts_track_in_catalog_order_and_evict_the_oldest() {
    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::DefeatedBroodmother,
            ),
            tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                    ContentId::new("inn"),
                ))],
                QuestAction::RanToBeacon,
                QuestAction::EnteredWormNest,
            ),
            tracking_quest(
                QuestId::new("tracking_delta"),
                vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                    ContentId::new("inn"),
                ))],
                QuestAction::SightedBroodmother,
                QuestAction::JumpedNarrowFissure,
            ),
        ],
        true,
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
    );

    let revision = journal.revision();
    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert_eq!(
        journal.status(QuestId::new("tracking_gamma")),
        Some(QuestStatus::Active)
    );
    assert_eq!(
        journal.status(QuestId::new("tracking_delta")),
        Some(QuestStatus::Active)
    );
    // Gamma joined before delta (catalog order), evicting the
    // last light and then alpha as each fourth addition landed.
    assert_eq!(
        tracked_ids(&journal),
        ["tracking_beta", "tracking_gamma", "tracking_delta"]
    );
    assert_eq!(
        journal.revision(),
        revision.wrapping_add(1),
        "one action bumps the revision once, however much tracking changed"
    );
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn tracking_a_fourth_quest_manually_evicts_the_oldest_tracked_quest() {
    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::DefeatedBroodmother,
            ),
            tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                    ContentId::new("inn"),
                ))],
                QuestAction::RanToBeacon,
                QuestAction::EnteredWormNest,
            ),
        ],
        false,
    );
    assert!(journal.track_quest(LAST_LIGHT));
    assert!(journal.track_quest(QuestId::new("tracking_alpha")));
    assert!(journal.track_quest(QuestId::new("tracking_beta")));
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
    );

    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert_eq!(
        journal.status(QuestId::new("tracking_gamma")),
        Some(QuestStatus::Active)
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"],
        "auto-tracking off leaves the new quest untracked"
    );

    assert!(journal.track_quest(QuestId::new("tracking_gamma")));
    assert_eq!(
        tracked_ids(&journal),
        ["tracking_alpha", "tracking_beta", "tracking_gamma"],
        "the manually checked oldest quest is evicted for a fourth"
    );
    assert!(!journal.is_tracked(LAST_LIGHT));
}

#[test]
fn unchecking_and_rechecking_makes_a_quest_the_newest_tracked() {
    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::DefeatedBroodmother,
            ),
        ],
        true,
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
    );

    let revision = journal.revision();
    assert!(journal.untrack_quest(QuestId::new("tracking_alpha")));
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key(), "tracking_beta"]);
    assert_eq!(journal.revision(), revision.wrapping_add(1));

    assert!(journal.track_quest(QuestId::new("tracking_alpha")));
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_beta", "tracking_alpha"],
        "rechecking makes the quest newest"
    );
    assert_eq!(journal.revision(), revision.wrapping_add(2));

    // Checking an already tracked quest does not reorder it newest.
    assert!(!journal.track_quest(LAST_LIGHT));
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_beta", "tracking_alpha"]
    );
    assert_eq!(journal.revision(), revision.wrapping_add(2));

    let restored = restore_test_journal_from(
        journal.catalog.clone(),
        WorldLayout::Campaign,
        &journal.snapshot(),
    )
    .expect("checkpoint restores");
    assert_eq!(
        restored.tracked_quests(),
        journal.tracked_quests(),
        "a checkpoint keeps tracking order, not catalog order"
    );
}

#[test]
fn duplicate_and_invalid_tracking_requests_change_nothing() {
    let mut journal = test_journal();
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
    let revision = journal.revision();

    assert!(!journal.track_quest(LAST_LIGHT), "duplicate check");
    assert!(
        !journal.track_quest(QuestId::new("missing_quest")),
        "unknown quest"
    );
    assert!(!journal.track_quest(OLD_RELAY), "unstarted quest");
    assert!(!journal.untrack_quest(OLD_RELAY), "not tracked");
    assert!(
        !journal.untrack_quest(QuestId::new("missing_quest")),
        "unknown uncheck"
    );
    assert!(!journal.toggle_tracked(QuestId::new("missing_quest")));
    assert!(!journal.toggle_tracked(OLD_RELAY), "unstarted toggle");
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
    assert_eq!(journal.revision(), revision);

    assert!(journal.toggle_tracked(LAST_LIGHT), "toggle unchecks");
    assert!(tracked_ids(&journal).is_empty());
    assert_eq!(journal.revision(), revision.wrapping_add(1));
    assert!(journal.toggle_tracked(LAST_LIGHT), "toggle rechecks");
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
    assert_eq!(journal.revision(), revision.wrapping_add(2));

    // A completed quest can no longer be tracked.
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.is_complete(LAST_LIGHT));
    assert!(!journal.is_tracked(LAST_LIGHT));
    let revision = journal.revision();
    assert!(!journal.track_quest(LAST_LIGHT));
    assert!(!journal.toggle_tracked(LAST_LIGHT));
    assert_eq!(journal.revision(), revision);
}

#[test]
fn auto_tracking_preference_only_affects_future_activations() {
    // With auto-tracking off before session start, session-start quests
    // activate untracked.
    let pre_session = journal_with_tracking_quests(
        vec![tracking_quest(
            QuestId::new("tracking_alpha"),
            vec![Condition::SessionStart],
            QuestAction::CaravanArrived,
            QuestAction::LitRoadWaystones,
        )],
        false,
    );
    assert!(!pre_session.auto_track_enabled());
    assert_eq!(pre_session.status(LAST_LIGHT), Some(QuestStatus::Active));
    assert_eq!(
        pre_session.status(QuestId::new("tracking_alpha")),
        Some(QuestStatus::Active)
    );
    assert!(tracked_ids(&pre_session).is_empty());

    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                    ContentId::new("inn"),
                ))],
                QuestAction::RanToBeacon,
                QuestAction::EnteredWormNest,
            ),
            tracking_quest(
                QuestId::new("tracking_delta"),
                vec![Condition::Predicate(QuestPredicate::HasFact(FactId::new(
                    "asked_about_waystones",
                )))],
                QuestAction::SightedBroodmother,
                QuestAction::JumpedNarrowFissure,
            ),
        ],
        true,
    );
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);

    let revision = journal.revision();
    journal.set_auto_track_enabled(false);
    assert!(!journal.auto_track_enabled());
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
    assert_eq!(
        journal.revision(),
        revision,
        "the preference alone must not notify revision consumers"
    );

    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert_eq!(
        journal.status(QuestId::new("tracking_gamma")),
        Some(QuestStatus::Active)
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key()],
        "activations while off are not tracked"
    );

    journal.set_auto_track_enabled(true);
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key()],
        "turning it back on does not retroactively track gamma"
    );

    journal.record_fact(FactId::new("asked_about_waystones"));
    assert_eq!(
        journal.status(QuestId::new("tracking_delta")),
        Some(QuestStatus::Active)
    );
    assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key(), "tracking_delta"]);
    assert!(!journal.is_tracked(QuestId::new("tracking_gamma")));
}

#[test]
fn objective_advancement_never_reorders_or_tracks_a_quest() {
    let mut tracked = journal_with_tracking_quests(
        vec![tracking_quest(
            QuestId::new("tracking_alpha"),
            vec![Condition::SessionStart],
            QuestAction::LitRoadWaystones,
            QuestAction::DefeatedBroodmother,
        )],
        true,
    );
    assert_eq!(tracked_ids(&tracked), [LAST_LIGHT.key(), "tracking_alpha"]);
    tracked.record_fact(crate::quest::TALKED_TO_NEMI);
    assert!(
        matches!(
            tracked.progress[&LAST_LIGHT].outcome,
            QuestOutcome::Active(1)
        ),
        "the last light objective advanced"
    );
    assert_eq!(tracked_ids(&tracked), [LAST_LIGHT.key(), "tracking_alpha"]);
    tracked.record(QuestAction::LitRoadWaystones);
    assert!(
        matches!(
            tracked.progress[&QuestId::new("tracking_alpha")].outcome,
            QuestOutcome::Active(1)
        ),
        "alpha's objective advanced"
    );
    assert_eq!(
        tracked_ids(&tracked),
        [LAST_LIGHT.key(), "tracking_alpha"],
        "objective changes keep tracking order"
    );

    let mut untracked = journal_with_tracking_quests(
        vec![tracking_quest(
            QuestId::new("tracking_gamma"),
            vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                ContentId::new("inn"),
            ))],
            QuestAction::RanToBeacon,
            QuestAction::EnteredWormNest,
        )],
        false,
    );
    untracked.sync_discovered_locations([ContentId::new("inn")]);
    untracked.record(QuestAction::RanToBeacon);
    assert!(
        matches!(
            untracked.progress[&QuestId::new("tracking_gamma")].outcome,
            QuestOutcome::Active(1)
        ),
        "gamma's objective advanced while untracked"
    );
    assert!(untracked.expects(QuestAction::EnteredWormNest));
    assert!(
        tracked_ids(&untracked).is_empty(),
        "advancing an untracked quest never checks it"
    );
}

#[test]
fn completion_removes_a_tracked_quest_without_backfilling() {
    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::LitRoadWaystones,
                QuestAction::DefeatedBroodmother,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::JumpedNarrowFissure,
            ),
            tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                    ContentId::new("inn"),
                ))],
                QuestAction::RanToBeacon,
                QuestAction::EnteredWormNest,
            ),
        ],
        false,
    );
    assert!(journal.track_quest(LAST_LIGHT));
    assert!(journal.track_quest(QuestId::new("tracking_alpha")));
    assert!(journal.track_quest(QuestId::new("tracking_beta")));
    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert_eq!(
        journal.status(QuestId::new("tracking_gamma")),
        Some(QuestStatus::Active)
    );
    assert!(!journal.is_tracked(QuestId::new("tracking_gamma")));
    journal.take_completion_xp();

    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.is_complete(LAST_LIGHT));
    assert!(!journal.is_tracked(LAST_LIGHT));
    assert_eq!(
        tracked_ids(&journal),
        ["tracking_alpha", "tracking_beta"],
        "the freed slot stays empty instead of backfilling gamma"
    );
    assert!(!journal.is_tracked(QuestId::new("tracking_gamma")));
    let reward = u64::from(
        journal
            .catalog
            .completion_xp(LAST_LIGHT)
            .expect("last light reward"),
    );
    assert_eq!(journal.take_completion_xp(), reward);
}

#[test]
fn completion_frees_its_slot_before_new_starts_are_tracked() {
    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::DefeatedBroodmother,
            ),
        ],
        true,
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
    );

    // Returning the core completes the last light and, in the same
    // settle, starts Old Relay and Rest Before the Relay.
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.is_complete(LAST_LIGHT));
    assert_eq!(
        journal.status(OLD_RELAY),
        Some(QuestStatus::Active),
        "old relay started in the same settle"
    );
    assert_eq!(
        journal.status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active),
        "rest started in the same settle"
    );
    assert_eq!(
        tracked_ids(&journal),
        [
            "tracking_beta",
            OLD_RELAY.key(),
            REST_BEFORE_THE_RELAY.key()
        ],
        "the completed quest's slot frees before additions, so only \
         the second addition evicts, and catalog order puts old relay first"
    );
}

#[test]
fn quests_resolving_on_start_are_never_tracked_and_evict_nobody() {
    let mut journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::DefeatedBroodmother,
            ),
            immediately_resolving_quest(QuestId::new("transient_complete"), Destination::Complete),
            immediately_resolving_quest(
                QuestId::new("transient_failure"),
                Destination::Fail("Resolved at once".into()),
            ),
        ],
        true,
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
    );

    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert_eq!(
        journal.status(QuestId::new("transient_complete")),
        Some(QuestStatus::Completed)
    );
    assert_eq!(
        journal.status(QuestId::new("transient_failure")),
        Some(QuestStatus::Failed)
    );
    assert_eq!(
        tracked_ids(&journal),
        [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"],
        "transient starts never enter tracking or evict a survivor"
    );
    let reward = u64::from(
        journal
            .catalog
            .completion_xp(QuestId::new("transient_complete"))
            .expect("transient reward"),
    );
    assert_eq!(
        journal.take_completion_xp(),
        reward,
        "immediate completion still pays its catalog XP once"
    );
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn restoring_a_snapshot_that_offers_the_cavern_report_keeps_the_saved_tracking() {
    let mut journal = test_journal();
    // Return through the hatch before the beacon route can start
    // the cavern quest, then finish Old Relay without ever being
    // offered the report in the live run.
    journal.record(QuestAction::ReturnedThroughRelayHatch);
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    for action in [
        QuestAction::EnteredRelay,
        QuestAction::OpenedArchiveGate,
        QuestAction::ReadSurveyLog,
    ] {
        journal.record(action);
    }
    assert!(journal.is_complete(OLD_RELAY));
    assert!(journal.beacon_powered());
    assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);

    let saved_tracked = tracked_ids(&journal);
    let saved = journal.snapshot();
    let restored =
        restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &saved)
            .expect("pre-hushcaps snapshot restores");
    assert_eq!(
        restored.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active),
        "the restore-time offer still starts the cavern quest"
    );
    assert_eq!(
        tracked_ids(&restored),
        saved_tracked,
        "restoring keeps the checkpoint's tracked choices"
    );
    assert!(
        !restored.is_tracked(CONTAIN_THE_HUSHCAPS),
        "starting during restore must not auto-track the quest"
    );
}

#[test]
fn a_manually_unchecked_quest_stays_unchecked_when_restored_with_auto_tracking_on() {
    let mut journal = journal_with_tracking_quests(
        vec![tracking_quest(
            QuestId::new("tracking_gamma"),
            vec![Condition::Predicate(QuestPredicate::LocationDiscovered(
                ContentId::new("inn"),
            ))],
            QuestAction::RanToBeacon,
            QuestAction::EnteredWormNest,
        )],
        true,
    );
    assert!(journal.untrack_quest(LAST_LIGHT));
    assert!(tracked_ids(&journal).is_empty());
    let saved = journal.snapshot();
    assert!(
        saved.tracked.is_empty(),
        "an empty tracked list is saved as an empty list"
    );

    let mut restored =
        restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &saved)
            .expect("checkpoint restores");
    assert!(
        tracked_ids(&restored).is_empty(),
        "restore does not recheck a manually unchecked active quest"
    );
    assert!(
        restored.auto_track_enabled(),
        "the preference is runtime state; the save does not carry it"
    );

    restored.sync_discovered_locations([ContentId::new("inn")]);
    assert_eq!(
        tracked_ids(&restored),
        ["tracking_gamma"],
        "auto-tracking follows future activations only"
    );
    assert!(!restored.is_tracked(LAST_LIGHT));
}

#[test]
fn restoring_rejects_malformed_saved_tracked_lists() {
    let journal = journal_with_tracking_quests(
        vec![
            tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            ),
            tracking_quest(
                QuestId::new("tracking_beta"),
                vec![Condition::SessionStart],
                QuestAction::InspectedSealedHatch,
                QuestAction::DefeatedBroodmother,
            ),
            tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::SessionStart],
                QuestAction::SightedBroodmother,
                QuestAction::JumpedNarrowFissure,
            ),
        ],
        true,
    );
    let catalog = journal.catalog.clone();
    let mut saved = journal.snapshot();

    saved.tracked = vec![LAST_LIGHT.key().to_owned(), LAST_LIGHT.key().to_owned()];
    let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
        .err()
        .expect("a duplicate tracked ID is rejected");
    assert!(error.contains("Duplicate tracked quest"), "{error}");

    saved.tracked = vec!["missing_quest".to_owned()];
    let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
        .err()
        .expect("an unknown tracked ID is rejected");
    assert!(error.contains("Unknown tracked quest"), "{error}");

    saved.tracked = vec![OLD_RELAY.key().to_owned()];
    let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
        .err()
        .expect("an unstarted tracked quest is rejected");
    assert!(error.contains("is not active"), "{error}");

    saved.tracked = vec![
        LAST_LIGHT.key().to_owned(),
        "tracking_alpha".to_owned(),
        "tracking_beta".to_owned(),
        "tracking_gamma".to_owned(),
    ];
    let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
        .err()
        .expect("more tracked IDs than the cap is rejected");
    assert!(error.contains("exceed the limit"), "{error}");

    let mut completed = test_journal();
    completed.record_fact(crate::quest::TALKED_TO_NEMI);
    completed.record(QuestAction::RecoveredCore);
    completed.record_fact(FactId::new("returned_beacon_core"));
    assert!(completed.is_complete(LAST_LIGHT));
    let mut saved = completed.snapshot();
    saved.tracked = vec![LAST_LIGHT.key().to_owned()];
    let error = restore_test_journal_from(completed.catalog, WorldLayout::Campaign, &saved)
        .err()
        .expect("a completed tracked quest is rejected");
    assert!(error.contains("is not active"), "{error}");
}

#[test]
fn declaration_order_does_not_change_lookup_tracking_or_dependencies() {
    let mut journal = test_journal();
    journal.record_fact(FactId::new("accepted_greet_caravan"));
    journal.record_fact(FactId::new("accepted_waystone_repair"));
    let saved = journal.snapshot();
    assert!(saved.tracked.len() > 1, "the fixture tracks several quests");

    let mut catalog = journal.catalog.clone();
    catalog.quests_mut().reverse();
    let mut reordered = restore_test_journal_from(catalog, WorldLayout::Campaign, &saved)
        .expect("saved keys resolve in any order");
    assert_eq!(reordered.tracked_quests(), journal.tracked_quests());
    for (quest, _) in journal.entries() {
        assert_eq!(reordered.status(quest.id), journal.status(quest.id));
        assert_eq!(
            reordered.current_objective(quest.id),
            journal.current_objective(quest.id)
        );
    }

    journal.record_npc_death(NpcId::Ilo, "Ilo");
    reordered.record_npc_death(NpcId::Ilo, "Ilo");
    assert_eq!(reordered.status(WAYSTONE_REPAIR), Some(QuestStatus::Failed));
    for (quest, _) in journal.entries() {
        assert_eq!(reordered.status(quest.id), journal.status(quest.id));
    }
}
