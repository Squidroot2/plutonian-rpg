use super::*;

#[test]
fn quest_snapshot_survives_catalog_reordering_and_rejects_missing_objectives() {
    let mut journal = test_journal();
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    let mut saved = journal.snapshot();
    let mut catalog = journal.catalog;
    catalog.quests_mut().reverse();
    for quest in catalog.quests_mut() {
        quest.objectives.reverse();
    }
    let mut restored = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
        .expect("quest IDs and objective IDs are independent of order");
    assert!(restored.expects_fact(FactId::new("returned_beacon_core")));
    restored.record_fact(FactId::new("returned_beacon_core"));
    assert!(restored.beacon_powered());

    saved
        .progress
        .get_mut(LAST_LIGHT.key())
        .expect("Last Light saved")
        .outcome = SavedOutcome::Active("removed_objective".into());
    assert!(restore_test_journal_from(catalog, WorldLayout::Campaign, &saved).is_err());
}

#[test]
fn only_new_completions_award_xp_after_partial_progress_failure_or_loading() {
    let mut journal = test_journal();
    journal.record_fact(FactId::new("returned_beacon_core"));
    journal.record(QuestAction::RecoveredCore);
    assert_eq!(journal.take_completion_xp(), 0);
    journal.record(QuestAction::AttackedNemi);
    assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
    assert_eq!(journal.take_completion_xp(), 0);

    let active_checkpoint = journal.snapshot();
    journal.record(QuestAction::InstalledCore);
    journal.record(QuestAction::InstalledCore);
    assert_eq!(journal.take_completion_xp(), 70);
    assert_eq!(journal.take_completion_xp(), 0);

    let completed_checkpoint = journal.snapshot();
    let mut restored = restore_test_journal_from(
        journal.catalog.clone(),
        WorldLayout::Campaign,
        &completed_checkpoint,
    )
    .expect("completed quest checkpoint");
    assert!(restored.is_complete(RELIGHT_BEACON));
    restored.record(QuestAction::InstalledCore);
    assert_eq!(restored.take_completion_xp(), 0);

    let mut restored =
        restore_test_journal_from(journal.catalog, WorldLayout::Campaign, &active_checkpoint)
            .expect("active quest checkpoint");
    assert_eq!(restored.take_completion_xp(), 0);
    restored.record(QuestAction::InstalledCore);
    assert_eq!(restored.take_completion_xp(), 70);
}
