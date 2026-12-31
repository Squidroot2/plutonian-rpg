use super::*;

pub(super) fn defeat_cavern_hushcaps(journal: &mut QuestJournal) {
    let requirement = journal
        .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .expect("cavern defeat requirement");
    let threshold = usize::try_from(requirement.threshold).expect("threshold fits usize");
    for id in requirement.placements.iter().take(threshold) {
        journal.record_defeat(*id);
    }
}

pub(super) fn journal_at_cavern_return() -> QuestJournal {
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record_fact(FactId::new("reported_archive_hushcap"));
    defeat_cavern_hushcaps(&mut journal);
    assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
    assert_eq!(journal.take_completion_xp(), 0);
    journal
}

pub(super) fn fixture_journal(quests: Vec<QuestDefinition>) -> QuestJournal {
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().extend(quests);
    catalog.validate().expect("fixture catalog validates");
    QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true)
}

pub(super) fn quest_in(journal: &QuestJournal, id: QuestId) -> &QuestDefinition {
    journal
        .catalog
        .iter()
        .find(|quest| quest.id == id)
        .expect("fixture quest")
}

pub(super) fn credited_objective_ids(journal: &QuestJournal, id: QuestId) -> Vec<&str> {
    let objectives = &quest_in(journal, id).objectives;
    let mut credited: Vec<&str> = journal.progress[&id]
        .completed
        .iter()
        .map(|&index| objectives[index].id.as_str())
        .collect();
    credited.sort_unstable();
    credited
}

pub(super) fn active_objective_id(journal: &QuestJournal, id: QuestId) -> &str {
    match &journal.progress[&id].outcome {
        QuestOutcome::Active(index) => quest_in(journal, id).objectives[*index].id.as_str(),
        outcome => panic!("fixture quest should be active, got {outcome:?}"),
    }
}
