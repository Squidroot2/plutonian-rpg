use super::*;

/// A quest waiting on a death predicate settles at the death
/// itself, even when the dead NPC is nobody's dependency and no
/// dependent quest fails to trigger the settle.
#[test]
fn a_death_predicate_settles_at_the_death_without_a_dependent_failure() {
    let quest = defeat_fixture_quest(
        "after_death",
        "SessionStart",
        r#"(id: "prep", title: "Aftermath", directions: "Wait.",
            transitions: [(when: Predicate(NpcDead("orla")), to: Complete)])"#,
    );
    let id = quest.id;

    let mut journal = fixture_journal(vec![quest.clone()]);
    assert_eq!(journal.status(id), Some(QuestStatus::Active));
    journal.record_npc_death(NpcId::Orla, "Orla");
    assert!(
        journal.is_complete(id),
        "the death advances the waiting quest at once"
    );
    assert_eq!(journal.take_completion_xp(), 10);

    let mut journal = fixture_journal(vec![quest]);
    journal.sync_dead_npcs([NpcId::Orla]);
    assert!(
        journal.is_complete(id),
        "a synced death settles like a recorded one"
    );
}

/// A discovery made before a quest existed settles that quest
/// when the discovered set is synced on load, exactly once:
/// later syncs of the same discovery neither restart it nor
/// repay its completion XP.
#[test]
fn earlier_discoveries_settle_on_sync_without_repaying_xp() {
    let quest = defeat_fixture_quest(
        "after_discovery",
        r#"Predicate(LocationDiscovered("inn"))"#,
        r#"(id: "prep", title: "Prep", directions: "Go.",
            transitions: [(when: Predicate(LocationDiscovered("inn")), to: Complete)])"#,
    );
    let id = quest.id;

    // The discovery predates the quest: a journal without the
    // quest mirrors it, then a restored journal carrying the
    // quest settles from the same discovery on sync.
    let mut discovered_first = test_journal();
    discovered_first.sync_discovered_locations([ContentId::new("inn")]);
    let saved = discovered_first.snapshot();
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().push(quest.clone());
    catalog.validate().expect("fixture catalog validates");
    let mut journal = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
        .expect("snapshot restores into the extended catalog");
    assert_eq!(journal.status(id), None);
    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert!(journal.is_complete(id));
    assert_eq!(journal.take_completion_xp(), 10);

    // Syncing the same discovery again after another restore
    // does not restart the quest or repay it.
    let mut journal =
        restore_test_journal_from(catalog, WorldLayout::Campaign, &journal.snapshot())
            .expect("completed snapshot restores");
    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert!(journal.is_complete(id));
    assert_eq!(journal.take_completion_xp(), 0);
}

/// Eating advances only the objective waiting on that exact
/// item, only while it is current: eating early, eating another
/// item, and reloading neither advance nor replay it.
#[test]
fn eating_only_advances_its_objective_freshly_and_once() {
    let quest = defeat_fixture_quest(
        "eat_fixture",
        "SessionStart",
        r#"(id: "prep", title: "Prep", directions: "Go.",
            transitions: [(when: Action(EnteredRelay), to: Objective("eat"))]),
           (id: "eat", title: "Eat", directions: "Go.",
            transitions: [(when: Ate("braised_worm"), to: Objective("report"))]),
           (id: "report", title: "Report", directions: "Go.",
            transitions: [(when: Action(RanToBeacon), to: Complete)])"#,
    );
    let id = quest.id;
    let mut journal = fixture_journal(vec![quest]);
    assert_eq!(journal.current_objective(id), Some("prep"));

    journal.record_consumption(ItemKind::BraisedWorm);
    assert_eq!(
        journal.current_objective(id),
        Some("prep"),
        "eating before the objective does not advance it"
    );

    journal.record(QuestAction::EnteredRelay);
    assert_eq!(journal.current_objective(id), Some("eat"));
    let mut journal = restore_test_journal_from(
        journal.catalog.clone(),
        WorldLayout::Campaign,
        &journal.snapshot(),
    )
    .expect("eat-objective snapshot restores");
    assert_eq!(
        journal.current_objective(id),
        Some("eat"),
        "restoring does not replay an earlier meal"
    );

    journal.record_consumption(ItemKind::Tuber);
    assert_eq!(journal.current_objective(id), Some("eat"));
    journal.record_consumption(ItemKind::BraisedWorm);
    assert_eq!(journal.current_objective(id), Some("report"));
    journal.record_consumption(ItemKind::BraisedWorm);
    assert_eq!(
        journal.current_objective(id),
        Some("report"),
        "a second meal does not advance past the report step"
    );

    journal.record(QuestAction::RanToBeacon);
    assert!(journal.is_complete(id));
    assert_eq!(journal.take_completion_xp(), 10);
    journal.record_consumption(ItemKind::BraisedWorm);
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn a_completion_that_settles_a_dependent_quest_awards_both_rewards() {
    let mut catalog = test_journal().catalog;
    let relay = catalog
        .quests_mut()
        .iter_mut()
        .find(|quest| quest.id == OLD_RELAY)
        .expect("Old Relay");
    let transition = &mut relay.objectives[0].transitions[0];
    transition.to = Destination::Complete;
    transition.credit = false;
    catalog
        .validate()
        .expect("completion based on a quest dependency is valid");
    let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.is_complete(LAST_LIGHT));
    assert!(journal.is_complete(OLD_RELAY));
    assert_eq!(journal.take_completion_xp(), 190);
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn objective_edges_can_branch_to_different_outcomes() {
    let mut catalog = test_journal().catalog;
    let transition = Transition {
        when: Condition::Action(QuestAction::InspectedSealedHatch),
        to: Destination::Fail("Example outcome".into()),
        credit: false,
        credit_early: false,
    };
    catalog.quests_mut()[0].objectives[0]
        .transitions
        .push(transition);
    catalog.validate().expect("valid branch");
    let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
    journal.record(QuestAction::InspectedSealedHatch);
    let progress = journal.progress.get(&LAST_LIGHT).expect("started quest");
    assert_eq!(
        progress.outcome,
        QuestOutcome::Failed("Example outcome".into())
    );
    assert!(progress.completed.is_empty());
}

#[test]
fn early_credit_fixture_validates_and_settle_credits_before_activation() {
    let id = QuestId::new("graph_early_credit");
    let recover = graph_objective(
        "recover",
        vec![
            graph_transition(
                Condition::Action(QuestAction::RecoveredCore),
                Destination::Objective("finish".into()),
            ),
            Transition {
                when: Condition::Predicate(QuestPredicate::Occurred(QuestAction::RecoveredCore)),
                to: Destination::Objective("finish".into()),
                credit: true,
                credit_early: true,
            },
        ],
    );
    let mut quest = graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                    Destination::Objective("recover".into()),
                )],
            ),
            recover,
            graph_objective(
                "finish",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(FactId::new(
                        "returned_beacon_core",
                    ))),
                    Destination::Complete,
                )],
            ),
        ],
    );
    quest.id = id;
    // Structural analysis agrees with gameplay: settling credits the
    // future objective before activation, then advances through it.
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().push(quest);
    catalog.validate().expect("fixture catalog validates");
    let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
    journal.record(QuestAction::RecoveredCore);
    assert_eq!(journal.status(id), Some(QuestStatus::Active));
    assert_eq!(active_objective_id(&journal, id), "step");
    assert_eq!(
        credited_objective_ids(&journal, id),
        ["recover"],
        "recover credited before activation"
    );
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    assert_eq!(
        active_objective_id(&journal, id),
        "finish",
        "settling advances through the credited objective"
    );
    journal.record_fact(FactId::new("returned_beacon_core"));
    assert!(journal.is_complete(id));
}

#[test]
fn a_one_drain_chain_settles_the_same_way_in_any_definition_order() {
    let chain = [
        defeat_fixture_quest(
            "chain_opener",
            r#"Predicate(HasFact("chain_opened"))"#,
            r#"(id: "prep", title: "Open", directions: "Go.",
                transitions: [(when: Predicate(HasFact("chain_opened")), to: Complete)])"#,
        ),
        // Both of the first objective's edges hold at once.
        defeat_fixture_quest(
            "chain_follower",
            r#"Predicate(QuestCompleted("chain_opener"))"#,
            r#"(id: "prep", title: "Choose", directions: "Go.", transitions: [
                    (when: Predicate(HasFact("chain_opened")), to: Objective("wait")),
                    (when: Predicate(QuestCompleted("chain_opener")), to: Fail("Later edge")),
                ]),
               (id: "wait", title: "Wait", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Objective("recall"))]),
               (id: "recall", title: "Recall", directions: "Go.",
                transitions: [(when: Predicate(HasFact("chain_opened")), to: Complete,
                    credit_early: true)])"#,
        ),
        defeat_fixture_quest(
            "chain_sibling",
            r#"Predicate(QuestCompleted("chain_opener"))"#,
            r#"(id: "prep", title: "Stay", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)])"#,
        ),
    ];
    let [opener, follower, sibling] = [0, 1, 2].map(|index: usize| chain[index].id);
    let fact = FactId::new("chain_opened");
    let mut facts: FactCatalog = crate::content::composition::shipped();
    facts.append(
        ron::from_str(r#"[(id: "chain_opened", description: "The chain opened.")]"#)
            .expect("fixture fact parses"),
    );
    facts.validate_assembled().expect("fixture facts validate");

    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut journal = fixture_journal(order.map(|index| chain[index].clone()).to_vec());
        journal
            .record_declared_fact(&facts, fact)
            .expect("declared fact");

        assert_eq!(journal.status(opener), Some(QuestStatus::Completed));
        assert_eq!(journal.status(follower), Some(QuestStatus::Active));
        assert_eq!(journal.status(sibling), Some(QuestStatus::Active));
        assert_eq!(journal.current_objective(follower), Some("wait"));
        assert_eq!(
            credited_objective_ids(&journal, follower),
            ["prep", "recall"],
            "{order:?}"
        );
        assert_eq!(journal.take_completion_xp(), 10);

        // Starts from one pass are announced and tracked in definition order.
        let survivors: Vec<QuestId> = order
            .iter()
            .map(|&index| chain[index].id)
            .filter(|&id| id != opener)
            .collect();
        let transitions: Vec<_> = journal
            .take_transitions()
            .into_iter()
            .map(|transition| (transition.quest_id, transition.kind))
            .collect();
        let mut expected = vec![(opener, QuestTransitionKind::Completed)];
        expected.extend(
            survivors
                .iter()
                .map(|&id| (id, QuestTransitionKind::Started)),
        );
        assert_eq!(transitions, expected, "{order:?}");
        let mut tracked = vec![LAST_LIGHT];
        tracked.extend(survivors);
        assert_eq!(journal.tracked_quests(), tracked, "{order:?}");

        let mut restored = QuestJournal::from_snapshot(
            journal.catalog.clone(),
            WorldLayout::Campaign,
            &journal.snapshot(),
            &crate::content::test_npcs(),
            &facts,
            Default::default(),
        )
        .expect("settled chain restores");
        assert!(restored.pending_transitions().is_empty());
        assert_eq!(restored.take_completion_xp(), 0);
        let revision = restored.revision();
        restored
            .record_declared_fact(&facts, fact)
            .expect("declared fact");
        assert_eq!(restored.revision(), revision);
        assert_eq!(restored.take_completion_xp(), 0);
        assert!(restored.pending_transitions().is_empty());
    }
}

#[test]
fn only_a_direct_fact_predicate_counts_as_a_fact_trigger() {
    let fact = FactId::new("fact_trigger");
    for (check, direct) in [
        (r#"HasFact("fact_trigger")"#, true),
        (r#"All([HasFact("fact_trigger")])"#, false),
        (r#"Any([HasFact("fact_trigger")])"#, false),
    ] {
        let quest = defeat_fixture_quest(
            "trigger_fixture",
            &format!("Predicate({check})"),
            &format!(
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Predicate({check}), to: Complete)])"#
            ),
        );
        let id = quest.id;
        // The catalog answers are what dialogue validation reads.
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest.clone());
        assert_eq!(catalog.starts_on_fact(id, fact), direct, "{check}");
        assert_eq!(catalog.awaits_fact(fact), direct, "{check}");

        let mut journal = fixture_journal(vec![quest.clone()]);
        assert_eq!(journal.can_start_on_fact(id, fact), direct, "{check}");

        // Waiting on the fact: the same quest, started some other way.
        let mut waiting = quest;
        waiting.starts_when = vec![Condition::SessionStart];
        journal = fixture_journal(vec![waiting]);
        assert_eq!(journal.status(id), Some(QuestStatus::Active));
        assert_eq!(journal.expects_fact(fact), direct, "{check}");
    }
}
