use super::*;

fn inn_storeroom(journal: &QuestJournal) -> ContentId {
    journal
        .defeat_requirement(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
        .expect("inn storeroom defeat requirement")
        .placements[0]
}

fn inn_cellar(journal: &QuestJournal) -> Vec<ContentId> {
    journal
        .defeat_requirement(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE)
        .expect("inn cellar defeat requirement")
        .placements
}

fn inn_defeats(journal: &QuestJournal) -> usize {
    journal.defeat_count(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
        + journal.defeat_count(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE)
}

fn inn_progress(journal: &QuestJournal) -> &QuestProgress {
    &journal.progress[&INN_INFESTATION]
}

#[test]
fn inn_infestation_counts_an_early_storeroom_kill_then_any_order_cellar_kills() {
    let mut journal = test_journal();
    let storeroom = inn_storeroom(&journal);
    let cellar = inn_cellar(&journal);

    // An early storeroom kill counts before the offer is taken;
    // unrelated and duplicate defeats never do.
    journal.record_defeat(storeroom);
    journal.record_defeat(ContentId::new("relay_roach"));
    journal.record_defeat(storeroom);
    assert_eq!(inn_defeats(&journal), 1);
    assert!(journal.defeat_satisfied(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE));
    assert_eq!(journal.status(INN_INFESTATION), None);

    // Acceptance settles straight past the already-cleared storeroom.
    journal.record_fact(FactId::new("asked_about_infestation"));
    journal.record_fact(FactId::new("accepted_inn_infestation"));
    assert_eq!(journal.status(INN_INFESTATION), Some(QuestStatus::Active));
    assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(1));
    assert_eq!(inn_progress(&journal).completed, [0]);
    assert!(!journal.expects_fact(FactId::new("reported_inn_infestation")));
    assert_eq!(journal.take_completion_xp(), 0);

    // Cellar defeats count in any order; one short is not a clear,
    // and no defeat pays completion XP before the hand-in.
    for id in cellar.iter().rev().skip(1) {
        journal.record_defeat(*id);
    }
    journal.record_defeat(cellar[0]);
    journal.record_defeat(cellar[0]);
    assert_eq!(
        inn_defeats(&journal),
        1 + cellar.len() - 1,
        "duplicates and the one surviving roach leave the count short"
    );
    assert!(!journal.defeat_satisfied(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE));
    assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(1));
    assert_eq!(journal.take_completion_xp(), 0);

    // The last cellar defeat prompts the return; only the report
    // completes the quest and pays the catalog XP, exactly once.
    journal.record_defeat(*cellar.last().expect("cellar roster"));
    assert!(journal.defeat_satisfied(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE));
    assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(2));
    assert!(journal.expects_fact(FactId::new("reported_inn_infestation")));
    assert_eq!(journal.take_completion_xp(), 0);

    journal.record_fact(FactId::new("reported_inn_infestation"));
    assert!(journal.is_complete(INN_INFESTATION));
    let reward = journal
        .completion_reward(INN_INFESTATION)
        .expect("inn infestation reward");
    assert_eq!(journal.take_completion_xp(), reward);
    journal.record_fact(FactId::new("reported_inn_infestation"));
    assert_eq!(
        journal.take_completion_xp(),
        0,
        "repeated reports pay nothing"
    );
}

#[test]
fn inn_infestation_death_after_the_last_kill_fails_the_unreported_quest() {
    let mut journal = test_journal();
    let storeroom = inn_storeroom(&journal);
    let cellar = inn_cellar(&journal);
    journal.record_fact(FactId::new("accepted_inn_infestation"));
    for id in cellar.into_iter().chain([storeroom]) {
        journal.record_defeat(id);
    }
    assert!(journal.expects_fact(FactId::new("reported_inn_infestation")));
    assert!(!journal.record_npc_death(NpcId::Innkeeper, "Innkeeper"));
    journal.record_fact(FactId::new("reported_inn_infestation"));
    assert_eq!(journal.status(INN_INFESTATION), Some(QuestStatus::Failed));
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn inn_infestation_credit_persists_in_snapshots_and_reconciles_from_encounter_facts() {
    let mut journal = test_journal();
    let storeroom = inn_storeroom(&journal);
    let cellar = inn_cellar(&journal);
    journal.record_fact(FactId::new("accepted_inn_infestation"));
    journal.record_defeat(storeroom);
    journal.record_defeat(cellar[0]);

    // The journal owns the earned credit, so it survives the snapshot.
    let mut restored = restore_test_journal(&journal.snapshot());
    assert_eq!(inn_defeats(&restored), 2);
    assert_eq!(inn_progress(&restored).outcome, QuestOutcome::Active(1));
    for id in cellar.iter().skip(1) {
        restored.record_defeat(*id);
    }
    assert!(restored.expects_fact(FactId::new("reported_inn_infestation")));
    restored.record_fact(FactId::new("reported_inn_infestation"));
    assert!(restored.is_complete(INN_INFESTATION));

    let mut restored = restore_test_journal(&restored.snapshot());
    assert!(restored.is_complete(INN_INFESTATION));
    assert_eq!(restored.take_completion_xp(), 0);

    // A journal restored without the credit reconciles `Always`
    // requirements from the surviving encounter records.
    let mut bare = test_journal();
    bare.record_fact(FactId::new("accepted_inn_infestation"));
    let mut reconciled = restore_test_journal(&bare.snapshot());
    assert_eq!(inn_defeats(&reconciled), 0);
    let defeated: BTreeSet<ContentId> = [storeroom, cellar[0]].into_iter().collect();
    reconciled.sync_defeat_history(&defeated);
    assert_eq!(inn_defeats(&reconciled), 2);
    assert_eq!(inn_progress(&reconciled).outcome, QuestOutcome::Active(1));
    // Reconciling again changes nothing.
    reconciled.sync_defeat_history(&defeated);
    assert_eq!(inn_defeats(&reconciled), 2);
}

#[test]
fn a_defeat_count_accepts_fewer_targets_and_omitting_it_requires_all() {
    let hunt = |id: &str, count: &str| {
        defeat_fixture_quest(
            id,
            "SessionStart",
            &format!(
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Defeated(placements: ["place_a", "place_b"],
                        {count} window: Always), to: Complete)])"#
            ),
        )
    };
    let mut journal = fixture_journal(vec![hunt("any_one", "count: 1,"), hunt("every_one", "")]);
    journal.record_defeat(ContentId::new("place_a"));
    assert!(journal.is_complete(QuestId::new("any_one")));
    assert!(!journal.is_complete(QuestId::new("every_one")));
    journal.record_defeat(ContentId::new("place_b"));
    assert!(journal.is_complete(QuestId::new("every_one")));
}

#[test]
fn defeat_windows_gate_credit_by_when_the_kill_happens() {
    // One row per window, each with a fresh journal: `Always` counts
    // before the quest starts, `FromQuestStart` only while it runs,
    // and `CurrentObjective` only while its objective is current.
    let cases: [(&str, &str, bool); 3] = [
        (
            "always",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Defeated(placements: ["place_a"], window: Always), to: Complete)])"#,
            true,
        ),
        (
            "from_start",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Action(EnteredRelay), to: Objective("hunt"))]),
               (id: "hunt", title: "Hunt", directions: "Go.",
                transitions: [(when: Defeated(placements: ["place_a"], count: 1, window: FromQuestStart), to: Complete, credit_early: true)])"#,
            false,
        ),
        (
            "fresh",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Action(EnteredRelay), to: Objective("hunt"))]),
               (id: "hunt", title: "Hunt", directions: "Go.",
                transitions: [(when: Defeated(placements: ["place_a"], count: 1, window: CurrentObjective), to: Complete)])"#,
            false,
        ),
    ];
    for (window_name, objectives, credited_before_start) in cases {
        let id = QuestId::new(window_name);
        let quest = defeat_fixture_quest(window_name, "Action(RecoveredCore)", objectives);
        let mut journal = fixture_journal(vec![quest]);
        let place_a = ContentId::new("place_a");

        journal.record_defeat(place_a);
        assert_eq!(
            journal.defeat_satisfied(id, "prep"),
            credited_before_start && window_name == "always",
            "{window_name}: only the Always window credits the prep objective itself"
        );
        journal.record(QuestAction::RecoveredCore);
        if window_name == "always" {
            assert!(
                journal.is_complete(id),
                "always: the pre-start defeat settles on acceptance"
            );
            continue;
        }
        assert_eq!(
            journal.defeat_count(id, "hunt"),
            0,
            "{window_name}: the pre-start defeat never counts"
        );
        // A kill during the earlier objective counts for
        // FromQuestStart (credited early) but not for a fresh hunt.
        journal.record_defeat(place_a);
        if window_name == "from_start" {
            assert!(journal.defeat_satisfied(id, "hunt"));
        } else {
            assert_eq!(journal.defeat_count(id, "hunt"), 0);
        }
        journal.record(QuestAction::EnteredRelay);
        if window_name == "from_start" {
            assert!(journal.is_complete(id), "from_start: early credit settles");
        } else {
            assert_eq!(journal.status(id), Some(QuestStatus::Active));
            journal.record_defeat(place_a);
            journal.record_defeat(place_a);
            assert!(
                journal.is_complete(id),
                "fresh: a current-objective defeat counts once"
            );
        }
    }
}

#[test]
fn fresh_defeat_credit_resets_when_its_objective_is_reentered() {
    let objectives = r#"(id: "prep", title: "Prep", directions: "Go.",
            transitions: [(when: Action(EnteredRelay), to: Objective("hunt"))]),
           (id: "hunt", title: "Hunt", directions: "Go.",
            transitions: [
                (when: Defeated(placements: ["place_a", "place_b"], window: CurrentObjective), to: Complete),
                (when: Action(ReadSurveyLog), to: Objective("prep")),
            ])"#;
    let quest = defeat_fixture_quest("fresh_reset", "SessionStart", objectives);
    let id = quest.id;
    let mut journal = fixture_journal(vec![quest]);

    journal.record(QuestAction::EnteredRelay);
    journal.record_defeat(ContentId::new("place_a"));
    assert_eq!(journal.defeat_count(id, "hunt"), 1);
    journal.record(QuestAction::ReadSurveyLog);
    journal.record(QuestAction::EnteredRelay);
    assert_eq!(
        journal.defeat_count(id, "hunt"),
        0,
        "re-entering the objective starts the fresh count over"
    );
    journal.record_defeat(ContentId::new("place_b"));
    assert!(!journal.is_complete(id));
    journal.record_defeat(ContentId::new("place_a"));
    assert!(journal.is_complete(id));
}

#[test]
fn two_quests_credit_one_defeat_independently() {
    let mut journal = fixture_journal(vec![
        defeat_fixture_quest(
            "first_hunt",
            "Action(RecoveredCore)",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Defeated(placements: ["place_a"], window: Always), to: Complete)])"#,
        ),
        defeat_fixture_quest(
            "second_hunt",
            "Action(EnteredRelay)",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Defeated(placements: ["place_a"], window: Always), to: Complete)])"#,
        ),
    ]);
    let first = QuestId::new("first_hunt");
    let second = QuestId::new("second_hunt");
    let place_a = ContentId::new("place_a");

    journal.record_defeat(place_a);
    journal.record_defeat(place_a);
    assert_eq!(journal.defeat_count(first, "prep"), 1);
    assert_eq!(journal.defeat_count(second, "prep"), 1);

    journal.record(QuestAction::RecoveredCore);
    assert!(journal.is_complete(first));
    assert_eq!(journal.status(second), None);
    assert!(journal.defeat_satisfied(second, "prep"));

    journal.record(QuestAction::EnteredRelay);
    assert!(journal.is_complete(second));
}

#[test]
fn restore_reconciles_always_history_without_crediting_cavern_history() {
    let mut journal = test_journal();
    let storeroom = inn_storeroom(&journal);
    let cavern = journal
        .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .expect("cavern defeat requirement")
        .placements;
    let defeated: BTreeSet<ContentId> = cavern.iter().copied().chain([storeroom]).collect();
    journal.sync_defeat_history(&defeated);
    assert_eq!(
        journal.defeat_count(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE),
        1,
        "eligible inn history reconciles on restore"
    );
    assert_eq!(
        journal.defeat_count(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
        0,
        "pre-acceptance cavern deaths never credit retroactively"
    );
}

#[test]
fn saved_defeat_credit_rejects_unknown_placements() {
    let journal = test_journal();
    let mut saved = journal.snapshot();
    saved
        .defeat_credit
        .entry("contain_the_hushcaps".to_owned())
        .or_default()
        .entry("defeat_hushcaps".to_owned())
        .or_default()
        .insert("nowhere_hushcap".to_owned());
    let error = restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &saved)
        .map(|_| ())
        .expect_err("saved credit for an unnamed placement must be rejected");
    assert!(error.contains("nowhere_hushcap"), "{error}");
}
