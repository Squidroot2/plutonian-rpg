use super::*;

fn fixture_quest(ron: &str) -> QuestDefinition {
    ron::from_str(ron).expect("fixture quest parses")
}

#[test]
fn an_action_interrupt_wins_over_a_matching_success_edge() {
    let quest = fixture_quest(
        r#"(
        id: "interrupt_race",
        title: "Race",
        summary: "Summary",
        completion: "Done",
        completion_xp: 10,
        starts_when: [SessionStart],
        first_objective: "step",
        interrupts: [(on: RanToBeacon, reason: "Broke the race.")],
        objectives: [(id: "step", title: "Step", directions: "Go.",
            transitions: [(when: Action(RanToBeacon), to: Complete)])],
    )"#,
    );
    let id = quest.id;
    let mut journal = fixture_journal(vec![quest]);
    journal.take_transitions();
    let revision = journal.revision();

    journal.record(QuestAction::RanToBeacon);
    assert_eq!(journal.status(id), Some(QuestStatus::Failed));
    assert!(journal.progress[&id].completed.is_empty());
    assert_eq!(journal.take_completion_xp(), 0);
    assert_eq!(journal.revision(), revision.wrapping_add(1));
    let transitions: Vec<_> = journal
        .take_transitions()
        .into_iter()
        .map(|transition| (transition.quest_id, transition.kind))
        .collect();
    assert_eq!(transitions, [(id, QuestTransitionKind::Failed)]);

    journal.record(QuestAction::RanToBeacon);
    assert_eq!(journal.revision(), revision.wrapping_add(1));
    assert_eq!(journal.take_completion_xp(), 0);
    assert!(journal.pending_transitions().is_empty());
}

#[test]
fn repeated_action_advances_successive_objectives_once_each() {
    let quest = fixture_quest(
        r#"(
        id: "repeated_action",
        title: "Repeated",
        summary: "Summary",
        completion: "Done",
        completion_xp: 10,
        starts_when: [SessionStart],
        first_objective: "first",
        objectives: [
            (id: "first", title: "First", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Objective("second"))]),
            (id: "second", title: "Second", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)]),
        ],
    )"#,
    );
    let id = quest.id;
    let mut journal = fixture_journal(vec![quest]);
    journal.take_transitions();
    let reward = journal.completion_reward(id).expect("fixture reward");
    let revision = journal.revision();

    journal.record(QuestAction::RanToBeacon);
    assert_eq!(journal.current_objective(id), Some("second"));
    assert_eq!(journal.progress[&id].completed, [0]);
    assert_eq!(journal.revision(), revision.wrapping_add(1));
    assert!(journal.pending_transitions().is_empty());
    assert_eq!(journal.take_completion_xp(), 0);

    journal.record(QuestAction::RanToBeacon);
    assert!(journal.is_complete(id));
    assert_eq!(journal.progress[&id].completed, [0, 1]);
    assert_eq!(journal.revision(), revision.wrapping_add(2));
    assert_eq!(journal.take_completion_xp(), reward);
    let transitions: Vec<_> = journal
        .take_transitions()
        .into_iter()
        .map(|transition| (transition.quest_id, transition.kind))
        .collect();
    assert_eq!(transitions, [(id, QuestTransitionKind::Completed)]);

    journal.record(QuestAction::RanToBeacon);
    assert_eq!(journal.revision(), revision.wrapping_add(2));
    assert_eq!(journal.take_completion_xp(), 0);
    assert!(journal.pending_transitions().is_empty());
}

#[test]
fn partial_crafts_survive_a_save_and_a_surplus_batch_does_not_spill() {
    let quest = fixture_quest(
        r#"(
        id: "craft_chain",
        title: "Craft Chain",
        summary: "Summary",
        completion: "Done",
        completion_xp: 10,
        starts_when: [SessionStart],
        first_objective: "first",
        objectives: [
            (id: "first", title: "First", directions: "Go.",
                transitions: [(when: Crafted(item: "methane_pouch", quantity: 3),
                    to: Objective("second"))]),
            (id: "second", title: "Second", directions: "Go.",
                transitions: [(when: Crafted(item: "methane_pouch", quantity: 2), to: Complete)]),
        ],
    )"#,
    );
    let id = quest.id;
    let item = ItemKind::MethanePouch;
    let mut journal = fixture_journal(vec![quest]);
    let reward = journal.completion_reward(id).expect("fixture reward");
    let initial_revision = journal.revision();

    journal.record_craft(item, 1);
    assert_eq!(journal.current_objective(id), Some("first"));
    assert_eq!(journal.progress[&id].crafted, 1);
    assert_eq!(journal.revision(), initial_revision.wrapping_add(1));
    assert_eq!(journal.take_completion_xp(), 0);

    let mut restored = restore_test_journal_from(
        journal.catalog.clone(),
        WorldLayout::Campaign,
        &journal.snapshot(),
    )
    .expect("partial craft restores");
    assert_eq!(restored.current_objective(id), Some("first"));
    assert_eq!(restored.progress[&id].crafted, 1);
    let revision = restored.revision();

    restored.record_craft(item, 1);
    assert_eq!(restored.progress[&id].crafted, 2);
    assert_eq!(restored.revision(), revision.wrapping_add(1));

    restored.record_craft(item, 10);
    assert_eq!(restored.current_objective(id), Some("second"));
    assert_eq!(restored.progress[&id].completed, [0]);
    assert_eq!(
        restored.progress[&id].crafted, 0,
        "a surplus batch does not spill into the next objective"
    );
    assert_eq!(restored.take_completion_xp(), 0);
    assert!(restored.pending_transitions().is_empty());

    let revision = restored.revision();
    restored.record_craft(item, 1);
    assert_eq!(restored.current_objective(id), Some("second"));
    assert_eq!(restored.progress[&id].crafted, 1);
    assert_eq!(restored.revision(), revision.wrapping_add(1));
    restored.record_craft(item, 1);
    assert!(restored.is_complete(id));
    assert_eq!(restored.take_completion_xp(), reward);
}
