use super::*;

#[test]
fn quest_transitions_fire_once_per_status_change_and_stay_silent_on_restore() {
    let title_of = |journal: &QuestJournal, id: QuestId| -> String {
        journal
            .catalog
            .get(id)
            .expect("shipped quest exists")
            .title
            .clone()
    };
    let entry = |journal: &QuestJournal, id: QuestId, kind: QuestTransitionKind| QuestTransition {
        quest_id: id,
        title: title_of(journal, id),
        kind,
    };

    // SessionStart quests must not emit transitions on a fresh journal.
    let mut journal = test_journal();
    assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Active));
    assert!(journal.pending_transitions().is_empty());

    // Objective progress without a status change emits nothing.
    let rev_before = journal.revision();
    journal.record_fact(TALKED_TO_NEMI);
    assert!(journal.revision() > rev_before);
    assert!(journal.pending_transitions().is_empty());

    // Starting a quest queues Started with the catalog title; draining never bumps revision.
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    let expected_start = vec![entry(
        &journal,
        FIND_YOUR_FOOTING,
        QuestTransitionKind::Started,
    )];
    let rev_before_take = journal.revision();
    assert_eq!(journal.take_transitions(), expected_start);
    assert_eq!(journal.revision(), rev_before_take);
    assert!(journal.pending_transitions().is_empty());

    // Completing a quest with chained starts preserves the causal order.
    journal.record(QuestAction::RecoveredCore);
    assert!(journal.pending_transitions().is_empty());
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert_eq!(
        journal.take_transitions(),
        vec![
            entry(&journal, LAST_LIGHT, QuestTransitionKind::Completed),
            entry(&journal, OLD_RELAY, QuestTransitionKind::Started),
            entry(
                &journal,
                REST_BEFORE_THE_RELAY,
                QuestTransitionKind::Started,
            ),
        ]
    );

    // Starting and completing in one outcome collapses to Completed.
    let mut collapsed = test_journal();
    collapsed.record(QuestAction::LitRoadWaystones);
    collapsed.record_fact(FactId::new("accepted_waystone_repair"));
    assert_eq!(collapsed.status(WAYSTONE_REPAIR), Some(QuestStatus::Active));
    assert_eq!(
        collapsed.take_transitions(),
        vec![entry(
            &collapsed,
            WAYSTONE_REPAIR,
            QuestTransitionKind::Started
        )]
    );
    // Simulate one dialogue outcome recording both facts before draining.
    let mut same_outcome = test_journal();
    same_outcome.record(QuestAction::LitRoadWaystones);
    same_outcome
        .facts
        .insert(FactId::new("accepted_waystone_repair"));
    same_outcome
        .facts
        .insert(FactId::new("reported_waystone_repair"));
    same_outcome.settle(None);
    assert_eq!(
        same_outcome.take_transitions(),
        vec![entry(
            &same_outcome,
            WAYSTONE_REPAIR,
            QuestTransitionKind::Completed,
        )]
    );

    // Guard hostility fails an active declared quest once.
    journal.sync_guard_hostility(true);
    assert_eq!(
        journal.take_transitions(),
        vec![entry(
            &journal,
            FIND_YOUR_FOOTING,
            QuestTransitionKind::Failed,
        )]
    );
    journal.sync_guard_hostility(true);
    assert!(journal.pending_transitions().is_empty());

    // NPC death fails dependent active quests once.
    journal.record_fact(FactId::new("accepted_orla_cooking"));
    let _ = journal.take_transitions();
    journal.record_npc_death(NpcId::Orla, "Orla");
    assert_eq!(
        journal.take_transitions(),
        vec![entry(&journal, LEARN_TO_COOK, QuestTransitionKind::Failed)]
    );
    journal.record_npc_death(NpcId::Orla, "Orla");
    assert!(journal.pending_transitions().is_empty());

    // Interrupt fails an active quest and queues any quest it starts.
    let mut interrupted = test_journal();
    interrupted.record(QuestAction::AttackedNemi);
    assert_eq!(
        interrupted.take_transitions(),
        vec![
            entry(&interrupted, LAST_LIGHT, QuestTransitionKind::Failed),
            entry(&interrupted, RELIGHT_BEACON, QuestTransitionKind::Started),
        ]
    );

    // Restoring from a snapshot stays silent even when restore reconciles progress.
    let mut saved_source = test_journal();
    saved_source.record_fact(TALKED_TO_NEMI);
    saved_source.record(QuestAction::RecoveredCore);
    saved_source.record_fact(FactId::new("returned_beacon_core"));
    saved_source.record(QuestAction::EnteredRelay);
    saved_source.record(QuestAction::OpenedArchiveGate);
    saved_source.record(QuestAction::ReadSurveyLog);
    saved_source.record(QuestAction::ReturnedThroughRelayHatch);
    let saved = saved_source.snapshot();
    let restored = restore_test_journal(&saved);
    assert!(restored.pending_transitions().is_empty());
}

#[test]
fn a_coalesced_status_keeps_its_first_queue_position() {
    let mut journal = test_journal();
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    journal.record_fact(FactId::new("accepted_waystone_repair"));
    journal.sync_guard_hostility(true);

    let pending: Vec<_> = journal
        .take_transitions()
        .into_iter()
        .map(|transition| (transition.quest_id, transition.kind))
        .collect();
    assert_eq!(
        pending,
        [
            (FIND_YOUR_FOOTING, QuestTransitionKind::Failed),
            (WAYSTONE_REPAIR, QuestTransitionKind::Started),
        ]
    );
}
