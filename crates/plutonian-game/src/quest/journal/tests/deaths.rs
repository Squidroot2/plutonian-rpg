use super::*;

#[test]
fn a_quest_with_partial_craft_credit_stays_loadable_after_tovan_dies() {
    let mut catalog = test_journal().catalog;
    let id = QuestId::new("partial_craft");
    let mut quest = quest_with_dependency(id, vec![Condition::SessionStart], false);
    quest.objectives[0].transitions[0].when = Condition::Crafted {
        item: ItemKind::MethanePouch,
        quantity: 2,
    };
    catalog.quests_mut().push(quest);
    catalog.validate().expect("valid crafting quest");

    let mut journal =
        QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
    journal.record_craft(ItemKind::MethanePouch, 1);
    assert_eq!(journal.status(id), Some(QuestStatus::Active));
    assert_eq!(journal.progress[&id].crafted, 1);

    assert!(!journal.record_npc_death(NpcId::Tovan, "Tovan"));
    assert_eq!(journal.status(id), Some(QuestStatus::Failed));
    assert_eq!(journal.take_completion_xp(), 0);

    let encoded = bitcode::encode(&journal.snapshot());
    let snapshot = bitcode::decode(&encoded).expect("saved quest journal decodes");
    let restored = restore_test_journal_from(catalog, WorldLayout::Campaign, &snapshot)
        .expect("a failed quest's former craft credit must not invalidate the save");
    assert_eq!(restored.status(id), Some(QuestStatus::Failed));
    assert_eq!(restored.progress[&id].crafted, 0);
}

#[test]
fn critical_active_quest_fails_and_triggers_doom_when_depended_npc_dies() {
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().push(quest_with_dependency(
        QuestId::new("tovan_critical"),
        vec![Condition::SessionStart],
        true,
    ));
    catalog.validate().expect("valid critical quest");

    let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
    assert_eq!(
        journal.status(QuestId::new("tovan_critical")),
        Some(QuestStatus::Active)
    );

    let doom = journal.record_npc_death(NpcId::Tovan, "Tovan");
    assert!(doom);
    assert_eq!(
        journal.status(QuestId::new("tovan_critical")),
        Some(QuestStatus::Failed)
    );
}

#[test]
fn critical_untaken_quest_triggers_doom_without_journal_entry_when_depended_npc_dies() {
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().push(quest_with_dependency(
        QuestId::new("tovan_critical"),
        vec![Condition::Predicate(QuestPredicate::HasFact(
            TALKED_TO_NEMI,
        ))],
        true,
    ));
    catalog.validate().expect("valid critical quest");

    let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
    assert_eq!(journal.status(QuestId::new("tovan_critical")), None);

    let doom = journal.record_npc_death(NpcId::Tovan, "Tovan");
    assert!(doom);
    assert_eq!(journal.status(QuestId::new("tovan_critical")), None);

    // Even if the trigger action happens afterwards, the quest is never offered.
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    assert_eq!(journal.status(QuestId::new("tovan_critical")), None);
}
