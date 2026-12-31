use super::*;

#[test]
fn revision_bumps_on_record_and_npc_death_only_when_progress_changes() {
    let mut journal = test_journal();
    let initial = journal.revision();

    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    assert_eq!(journal.revision(), initial.wrapping_add(1));

    // A duplicate record changes neither the occurred set nor any quest.
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    assert_eq!(journal.revision(), initial.wrapping_add(1));

    // Draining completion XP is transient and never bumps.
    journal.take_completion_xp();
    assert_eq!(journal.revision(), initial.wrapping_add(1));

    journal.record_npc_death(NpcId::Orla, "Orla");
    assert_eq!(journal.revision(), initial.wrapping_add(2));
    journal.record_npc_death(NpcId::Orla, "Orla");
    assert_eq!(
        journal.revision(),
        initial.wrapping_add(2),
        "a repeated death changes nothing"
    );
}

#[test]
fn revision_bumps_on_craft_progress_and_on_new_dead_npc_insertions_only() {
    let mut catalog = test_journal().catalog;
    let id = QuestId::new("partial_craft");
    let mut quest = quest_with_dependency(id, vec![Condition::SessionStart], false);
    quest.objectives[0].transitions[0].when = Condition::Crafted {
        item: ItemKind::MethanePouch,
        quantity: 2,
    };
    catalog.quests_mut().push(quest);
    catalog.validate().expect("valid crafting quest");
    let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
    let initial = journal.revision();

    journal.record_craft(ItemKind::Mycelium, 1);
    assert_eq!(
        journal.revision(),
        initial,
        "crafting an untracked item changes no progress"
    );

    journal.record_craft(ItemKind::MethanePouch, 1);
    assert_eq!(journal.revision(), initial.wrapping_add(1));

    journal.sync_dead_npcs([NpcId::Orla]);
    assert_eq!(journal.revision(), initial.wrapping_add(2));

    journal.sync_dead_npcs([NpcId::Orla]);
    assert_eq!(
        journal.revision(),
        initial.wrapping_add(2),
        "a sync pass with no new insertion must not bump"
    );

    journal.record_craft(ItemKind::MethanePouch, 1);
    assert_eq!(journal.revision(), initial.wrapping_add(3));
    assert_eq!(journal.status(id), Some(QuestStatus::Completed));

    journal.record_craft(ItemKind::MethanePouch, 1);
    assert_eq!(
        journal.revision(),
        initial.wrapping_add(3),
        "crafting after completion changes no progress"
    );

    let restored = restore_test_journal_from(
        journal.catalog.clone(),
        WorldLayout::Campaign,
        &journal.snapshot(),
    )
    .expect("snapshot restores");
    assert_eq!(
        restored.revision(),
        QuestJournal::new_with_auto_track(journal.catalog, WorldLayout::Campaign, true).revision(),
        "snapshot restore starts at the initial revision"
    );
}
