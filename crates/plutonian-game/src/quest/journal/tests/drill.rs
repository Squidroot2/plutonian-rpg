use super::*;

fn footing_progress(journal: &QuestJournal) -> &QuestProgress {
    &journal.progress[&FIND_YOUR_FOOTING]
}

#[test]
fn footing_drill_pays_once_at_the_report_after_the_ordered_exercises() {
    let reward = test_journal()
        .completion_reward(FIND_YOUR_FOOTING)
        .expect("footing reward");
    let mut journal = test_journal();

    // Nothing counts before Orren's offer is explicitly accepted,
    // and recording exercises early earns no retroactive credit:
    // each objective wants a fresh action while it is current.
    for action in FOOTING_STEPS {
        journal.record(action);
    }
    assert_eq!(journal.status(FIND_YOUR_FOOTING), None);
    assert_eq!(journal.take_completion_xp(), 0);
    assert!(
        journal.can_start_on_fact(FIND_YOUR_FOOTING, FactId::new("accepted_find_your_footing")),
        "explicit acceptance is the only start"
    );

    journal.record_fact(FactId::new("accepted_find_your_footing"));
    assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
    assert!(journal.is_tracked(FIND_YOUR_FOOTING));
    assert!(journal.expects(QuestAction::RanToBeacon));

    // Out-of-order and duplicate actions never skip a step, and
    // no exercise pays before the report.
    journal.record(QuestAction::SprintJumpedWideFissure);
    assert!(journal.expects(QuestAction::RanToBeacon));
    for (index, action) in FOOTING_STEPS[..].iter().copied().enumerate() {
        journal.record(action);
        journal.record(action);
        assert_eq!(
            footing_progress(&journal).completed.len(),
            index + 2,
            "step {action:?} credits exactly its own objective after speak_to_orren"
        );
        assert_eq!(journal.take_completion_xp(), 0);
    }

    // Only the valid report at the final objective pays, once.
    assert!(journal.expects_fact(FactId::new("reported_find_your_footing")));
    journal.record_fact(FactId::new("reported_find_your_footing"));
    assert!(journal.is_complete(FIND_YOUR_FOOTING));
    assert!(!journal.is_tracked(FIND_YOUR_FOOTING));
    assert_eq!(journal.take_completion_xp(), reward);
    journal.record_fact(FactId::new("reported_find_your_footing"));
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    assert_eq!(
        journal.take_completion_xp(),
        0,
        "repeated reports and re-acceptance pay nothing"
    );
}

/// A second quest opts in through data alone: the declaration
/// blocks starts while the alarm stands, clearing restores
/// eligibility (even for a start recorded while blocked),
/// raising it fails only declared active quests with the
/// authored reason, completed quests stand, and quests
/// without the declaration are unaffected throughout,
/// including across restore and rollback.
#[test]
fn guard_hostility_declaration_drives_start_blocking_and_active_failure() {
    let declared: QuestDefinition = ron::from_str(
        r#"(
        id: "hostile_fixture", title: "Fixture", summary: "s", completion: "c",
        completion_xp: 10,
        guard_hostility: Some("The guards turned hostile."),
        starts_when: [Predicate(HasFact("accepted_hostile_fixture"))],
        first_objective: "step",
        objectives: [(id: "step", title: "Step", directions: "Go.",
            transitions: [(when: Action(RanToBeacon), to: Complete)])],
    )"#,
    )
    .expect("fixture quest parses");
    let plain: QuestDefinition = ron::from_str(
        r#"(
        id: "plain_fixture", title: "Fixture", summary: "s", completion: "c",
        completion_xp: 10,
        starts_when: [Predicate(HasFact("accepted_plain_fixture"))],
        first_objective: "step",
        objectives: [(id: "step", title: "Step", directions: "Go.",
            transitions: [(when: Action(RanToBeacon), to: Complete)])],
    )"#,
    )
    .expect("fixture quest parses");
    let declared_id = declared.id;
    let plain_id = plain.id;
    let accepted_declared = FactId::new("accepted_hostile_fixture");
    let accepted_plain = FactId::new("accepted_plain_fixture");

    // Blocked acceptance while hostile; a quest without the
    // declaration starts anyway. Clearing the alarm restores
    // eligibility even though the start fact was recorded
    // while blocked.
    let mut journal = fixture_journal(vec![declared.clone(), plain.clone()]);
    journal.sync_guard_hostility(true);
    assert!(
        !journal.can_start_on_fact(declared_id, accepted_declared),
        "hostility blocks the declared quest's offer"
    );
    assert!(journal.can_start_on_fact(plain_id, accepted_plain));
    journal.record_fact(accepted_plain);
    assert_eq!(
        journal.status(plain_id),
        Some(QuestStatus::Active),
        "undeclared quests are unaffected by hostility"
    );
    journal.record_fact(accepted_declared);
    assert_eq!(journal.status(declared_id), None, "the start is blocked");
    journal.sync_guard_hostility(false);
    assert_eq!(
        journal.status(declared_id),
        Some(QuestStatus::Active),
        "clearing restores eligibility without a new acceptance"
    );

    // Hostility while active fails only the declared quest,
    // with its authored reason; repeating the alarm is a no-op.
    journal.sync_guard_hostility(true);
    assert_eq!(
        journal.status(declared_id),
        Some(QuestStatus::Failed),
        "the declared active quest fails"
    );
    let authored_reason = declared
        .guard_hostility
        .as_deref()
        .expect("the fixture declares its reason");
    assert!(
        matches!(&journal.progress[&declared_id].outcome, QuestOutcome::Failed(r) if r.as_str() == authored_reason),
        "the authored reason is recorded"
    );
    assert_eq!(
        journal.status(plain_id),
        Some(QuestStatus::Active),
        "the undeclared active quest is untouched"
    );
    journal.sync_guard_hostility(false);
    assert_eq!(
        journal.status(declared_id),
        Some(QuestStatus::Failed),
        "clearing never resurrects a failed quest"
    );

    // Hostility after completion leaves the completed quest.
    let mut journal = fixture_journal(vec![declared.clone()]);
    journal.record_fact(accepted_declared);
    journal.record(QuestAction::RanToBeacon);
    assert!(journal.is_complete(declared_id));
    assert_eq!(journal.take_completion_xp(), 10);
    journal.sync_guard_hostility(true);
    assert!(journal.is_complete(declared_id));

    // Restore both ways: a friendly checkpoint taken before the
    // failure rolls back to the active drill, and seeding the
    // hostile mirror from a checkpoint fails it again.
    let mut journal = fixture_journal(vec![declared]);
    journal.record_fact(accepted_declared);
    let friendly = journal.snapshot();
    journal.sync_guard_hostility(true);
    assert_eq!(journal.status(declared_id), Some(QuestStatus::Failed));
    let catalog = journal.catalog.clone();
    let fixture_facts: FactCatalog = ron::from_str(
        r#"[(id: "accepted_hostile_fixture", description: "x"), (id: "accepted_plain_fixture", description: "x")]"#,
    )
    .expect("fixture facts parse");
    let restore = |saved: &SavedJournal| {
        QuestJournal::from_snapshot(
            catalog.clone(),
            WorldLayout::Campaign,
            saved,
            &crate::content::test_npcs(),
            &fixture_facts,
            Default::default(),
        )
        .expect("fixture checkpoint restores")
    };
    let mut rolled_back = restore(&friendly);
    assert_eq!(rolled_back.status(declared_id), Some(QuestStatus::Active));
    assert!(!rolled_back.guard_hostile());
    rolled_back.sync_guard_hostility(true);
    assert_eq!(
        rolled_back.status(declared_id),
        Some(QuestStatus::Failed),
        "a hostile checkpoint fails the declared quest on seeding"
    );
    let friendly_again = restore(&friendly);
    assert_eq!(
        friendly_again.status(declared_id),
        Some(QuestStatus::Active)
    );
    assert!(!friendly_again.guard_hostile());
}

/// Seeding checkpoint hostility and deaths settles only once both
/// are recorded: the hostility failure of the declared quest must
/// not settle-start a dependent quest whose dependency is already
/// dead in the same checkpoint.
#[test]
fn seeding_hostility_and_deaths_together_never_starts_a_dead_dependent() {
    let declared: QuestDefinition = ron::from_str(
        r#"(
        id: "hostile_seed_fixture", title: "Fixture", summary: "s", completion: "c",
        completion_xp: 10,
        guard_hostility: Some("The guards turned hostile."),
        starts_when: [Predicate(HasFact("accepted_hostile_seed"))],
        first_objective: "step",
        objectives: [(id: "step", title: "Step", directions: "Go.",
            transitions: [(when: Action(RanToBeacon), to: Complete)])],
    )"#,
    )
    .expect("fixture quest parses");
    let dependent: QuestDefinition = ron::from_str(
        r#"(
        id: "dead_dependent_fixture", title: "Fixture", summary: "s", completion: "c",
        completion_xp: 10,
        depends_on: ["orla"],
        starts_when: [Predicate(HasFact("accepted_hostile_seed"))],
        first_objective: "step",
        objectives: [(id: "step", title: "Step", directions: "Go.",
            transitions: [(when: Action(RanToBeacon), to: Complete)])],
    )"#,
    )
    .expect("fixture quest parses");
    let declared_id = declared.id;
    let dependent_id = dependent.id;

    // A save taken while the declared quest was active, before the
    // dependent quest existed in the catalog: its start fact is
    // recorded but it has not started.
    let mut staged = fixture_journal(vec![declared.clone()]);
    staged.record_fact(FactId::new("accepted_hostile_seed"));
    assert_eq!(staged.status(declared_id), Some(QuestStatus::Active));
    let saved = staged.snapshot();
    let fixture_facts: FactCatalog =
        ron::from_str(r#"[(id: "accepted_hostile_seed", description: "x")]"#)
            .expect("fixture facts parse");
    let catalog = fixture_journal(vec![declared.clone(), dependent.clone()]).catalog;
    let restore = || {
        QuestJournal::from_snapshot(
            catalog.clone(),
            WorldLayout::Campaign,
            &saved,
            &crate::content::test_npcs(),
            &fixture_facts,
            Default::default(),
        )
        .expect("fixture checkpoint restores")
    };

    // Hostile checkpoint, Orla dead: the declared quest fails and
    // the single settle must not start the dependent quest.
    let mut seeded = restore();
    seeded.seed_hostility_and_dead_npcs(true, [NpcId::Orla]);
    assert_eq!(seeded.status(declared_id), Some(QuestStatus::Failed));
    assert_eq!(
        seeded.status(dependent_id),
        None,
        "the dead dependency blocks the dependent start in the same settle"
    );

    // Sensitivity control: without the death seeded, the same
    // settle does start the dependent quest.
    let mut unseeded = restore();
    unseeded.seed_hostility_and_dead_npcs(true, std::iter::empty());
    assert_eq!(unseeded.status(declared_id), Some(QuestStatus::Failed));
    assert_eq!(
        unseeded.status(dependent_id),
        Some(QuestStatus::Active),
        "the start fact alone would have started it"
    );
}

#[test]
fn footing_snapshots_restore_mid_drill_completion_and_hostile_failure_together() {
    let reward = test_journal()
        .completion_reward(FIND_YOUR_FOOTING)
        .expect("footing reward");
    let mut journal = journal_accepting_footing();
    assert_eq!(advance_footing(&mut journal, 3), 0);
    assert!(journal.is_tracked(FIND_YOUR_FOOTING));
    let mid_drill = journal.snapshot();
    assert!(
        mid_drill
            .tracked
            .iter()
            .any(|id| id == FIND_YOUR_FOOTING.key()),
        "tracking rides in the checkpoint beside the steps"
    );

    let mut restored = restore_test_journal(&mid_drill);
    assert_eq!(
        restored.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Active)
    );
    assert_eq!(footing_progress(&restored).completed, [0, 1, 2, 3]);
    assert!(restored.expects(QuestAction::ReachedTrainingGround));
    assert!(restored.is_tracked(FIND_YOUR_FOOTING));
    assert_eq!(restored.take_completion_xp(), 0);

    // Drive the restored drill to its report from its restored
    // step and pay exactly once.
    let mut restored = restore_test_journal(&mid_drill);
    for action in FOOTING_STEPS[3..].iter().copied() {
        restored.record(action);
        assert_eq!(restored.take_completion_xp(), 0);
    }
    restored.record_fact(FactId::new("reported_find_your_footing"));
    assert!(restored.is_complete(FIND_YOUR_FOOTING));
    assert_eq!(restored.take_completion_xp(), reward);
    restored.record_fact(FactId::new("reported_find_your_footing"));
    assert_eq!(restored.take_completion_xp(), 0);

    let completed = restore_test_journal(&restored.snapshot());
    assert!(completed.is_complete(FIND_YOUR_FOOTING));
    assert!(!completed.is_tracked(FIND_YOUR_FOOTING));

    journal.sync_guard_hostility(true);
    // A checkpoint saved after the failure restores the failure,
    // and re-syncing its hostility cannot reopen the drill.
    let failed = restore_test_journal(&journal.snapshot());
    assert_eq!(failed.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
    let mut failed = failed;
    failed.sync_guard_hostility(true);
    failed.record_fact(FactId::new("reported_find_your_footing"));
    assert_eq!(failed.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
    assert_eq!(failed.take_completion_xp(), 0);
}
