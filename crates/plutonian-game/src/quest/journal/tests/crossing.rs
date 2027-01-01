use super::*;

#[test]
fn iseras_death_hides_an_untaken_walk_and_fails_an_active_one_without_doom() {
    let mut untaken = test_journal();
    untaken.record(QuestAction::CaravanArrived);
    assert!(untaken.can_start_on_fact(SECOND_LIGHT, FactId::new("accepted_isera_walk")));
    assert!(!untaken.record_npc_death(NpcId::Isera, "Isera"));
    assert!(!untaken.can_start_on_fact(SECOND_LIGHT, FactId::new("accepted_isera_walk")));
    assert_eq!(untaken.status(SECOND_LIGHT), None);

    let mut active = test_journal();
    active.record(QuestAction::CaravanArrived);
    active.record_fact(FactId::new("accepted_isera_walk"));
    assert_eq!(active.status(SECOND_LIGHT), Some(QuestStatus::Active));
    assert!(!active.record_npc_death(NpcId::Isera, "Isera"));
    assert_eq!(active.status(SECOND_LIGHT), Some(QuestStatus::Failed));
    assert_eq!(active.take_completion_xp(), 0);
}

#[test]
fn overlook_discovery_starts_the_auditor_meeting_with_or_without_the_walk() {
    let mut without_walk = test_journal();
    assert_eq!(without_walk.status(AUDITOR_MEETING), None);
    without_walk.sync_discovered_locations([ContentId::new("overlook")]);
    assert_eq!(
        without_walk.status(AUDITOR_MEETING),
        Some(QuestStatus::Active)
    );
    assert!(without_walk.expects_fact(crate::quest::SPOKE_TO_AUDITOR));
    assert_eq!(without_walk.status(SECOND_LIGHT), None);

    let mut with_walk = test_journal();
    with_walk.record(QuestAction::CaravanArrived);
    with_walk.record_fact(FactId::new("accepted_isera_walk"));
    with_walk.sync_discovered_locations([ContentId::new("overlook")]);
    assert_eq!(with_walk.status(AUDITOR_MEETING), Some(QuestStatus::Active));
    assert!(with_walk.expects_fact(crate::quest::SPOKE_TO_AUDITOR));
    assert_eq!(with_walk.status(SECOND_LIGHT), Some(QuestStatus::Active));
}

#[test]
fn the_meeting_starts_the_inn_debrief_at_finding_the_inn() {
    let mut journal = test_journal();
    journal.sync_discovered_locations([ContentId::new("overlook")]);
    assert_eq!(journal.status(INN_DEBRIEF), None);
    journal.record_fact(crate::quest::SPOKE_TO_AUDITOR);
    assert_eq!(journal.status(INN_DEBRIEF), Some(QuestStatus::Active));
    assert!(!journal.expects_fact(FactId::new("debriefed_auditor")));
    journal.sync_discovered_locations([ContentId::new("inn")]);
    assert!(
        !journal.expects_fact(FactId::new("debriefed_auditor")),
        "finding the inn alone does not open the debrief before the day boundary"
    );
    journal.record(QuestAction::AuditorAtInn);
    assert!(journal.expects_fact(FactId::new("debriefed_auditor")));
}

#[test]
fn an_inn_found_before_the_meeting_settles_the_first_debrief_objective_on_start() {
    let mut journal = test_journal();
    journal.sync_discovered_locations([ContentId::new("inn")]);
    journal.sync_discovered_locations([ContentId::new("overlook")]);
    journal.record_fact(crate::quest::SPOKE_TO_AUDITOR);
    assert_eq!(journal.status(INN_DEBRIEF), Some(QuestStatus::Active));
    assert!(
        !journal.expects_fact(FactId::new("debriefed_auditor")),
        "the debrief still waits for the auditor to stand at the inn"
    );
    journal.record(QuestAction::AuditorAtInn);
    assert!(journal.expects_fact(FactId::new("debriefed_auditor")));
    let debrief = journal
        .entries()
        .find(|(quest, _)| quest.id == INN_DEBRIEF)
        .expect("started debrief")
        .1;
    assert_eq!(debrief.completed, [0, 1]);
}

#[test]
fn auditors_death_hides_unstarted_quests_fails_active_ones_and_breaks_the_thread() {
    let mut untaken = test_journal();
    assert!(untaken.record_npc_death(NpcId::Auditor, "Auditor"));
    untaken.sync_discovered_locations([ContentId::new("overlook")]);
    assert_eq!(untaken.status(AUDITOR_MEETING), None);
    untaken.record_fact(crate::quest::SPOKE_TO_AUDITOR);
    assert_eq!(untaken.status(INN_DEBRIEF), None);

    let mut meeting = test_journal();
    meeting.sync_discovered_locations([ContentId::new("overlook")]);
    assert_eq!(meeting.status(AUDITOR_MEETING), Some(QuestStatus::Active));
    let mut debrief = meeting.clone();
    assert!(meeting.record_npc_death(NpcId::Auditor, "Auditor"));
    assert_eq!(meeting.status(AUDITOR_MEETING), Some(QuestStatus::Failed));
    assert_eq!(meeting.take_completion_xp(), 0);

    // The completed meeting and its unclaimed XP survive the death.
    debrief.record_fact(crate::quest::SPOKE_TO_AUDITOR);
    assert_eq!(debrief.status(INN_DEBRIEF), Some(QuestStatus::Active));
    assert!(debrief.record_npc_death(NpcId::Auditor, "Auditor"));
    assert_eq!(debrief.status(INN_DEBRIEF), Some(QuestStatus::Failed));
    assert!(debrief.is_complete(AUDITOR_MEETING));
    assert_eq!(
        debrief.take_completion_xp(),
        debrief
            .completion_reward(AUDITOR_MEETING)
            .expect("auditor meeting reward")
    );
}

#[test]
fn pre_quest_discovery_settles_the_walk_objective_on_acceptance() {
    let mut journal = test_journal();
    journal.sync_discovered_locations([ContentId::new("overlook")]);
    journal.record(QuestAction::CaravanArrived);
    assert_eq!(journal.status(SECOND_LIGHT), None);

    journal.record_fact(FactId::new("accepted_isera_walk"));
    assert!(journal.expects_fact(FactId::new("reported_isera_walk")));
    let walk = journal
        .entries()
        .find(|(quest, _)| quest.id == SECOND_LIGHT)
        .expect("accepted walk")
        .1;
    assert_eq!(walk.completed, [0]);

    journal.record_fact(FactId::new("reported_isera_walk"));
    assert!(journal.is_complete(SECOND_LIGHT));
    let reward: u64 = u64::from(
        journal
            .catalog
            .completion_xp(SECOND_LIGHT)
            .expect("walk reward"),
    );
    assert_eq!(journal.take_completion_xp(), reward);
    journal.record_fact(FactId::new("reported_isera_walk"));
    assert_eq!(journal.take_completion_xp(), 0);
}

fn journal_greeting_caravan() -> QuestJournal {
    let mut journal = journal_at_cavern_return();
    journal.record_fact(FactId::new("reported_cavern_hushcaps"));
    journal.record_fact(FactId::new("accepted_greet_caravan"));
    assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
    journal.take_completion_xp();
    journal
}

fn greet_progress(journal: &QuestJournal) -> &QuestProgress {
    journal
        .entries()
        .find(|(quest, _)| quest.id == GREET_THE_CARAVAN)
        .expect("started greeting quest")
        .1
}

#[test]
fn authored_greeting_and_fact_keep_fresh_events_distinct_from_history() {
    let quest: QuestDefinition = ron::from_str(
        r#"(
        id: "greet_ilo",
        title: "A Roadside Greeting",
        summary: "Greet Ilo after accepting.",
        completion: "Done.",
        completion_xp: 10,
        starts_when: [Action(CaravanArrived)],
        first_objective: "greet",
        objectives: [
            (id: "greet", title: "Greet Ilo", directions: "Speak with the keeper.",
                transitions: [(when: Event(Greeted("ilo")), to: Objective("listen"))]),
            (id: "listen", title: "Hear the story", directions: "Listen to the keeper.",
                transitions: [(when: Predicate(All([HasFact("heard_ilo_story"),
                    Any([Remembered(Greeted("ilo")), Not(QuestActive("last_light"))])])),
                    to: Complete)]),
        ],
    )"#,
    )
    .expect("fixture quest parses");
    let id = quest.id;
    let mut facts: FactCatalog = crate::content::composition::shipped();
    facts.append(
        ron::from_str(
            r#"[
        (id: "heard_ilo_story", description: "Ilo told the player his story."),
    ]"#,
        )
        .expect("fixture fact parses"),
    );
    facts.validate_assembled().expect("fixture facts validate");
    let npcs = crate::content::test_npcs();
    let mut catalog = test_journal().catalog;
    catalog.quests_mut().push(quest);
    catalog.validate().expect("fixture quest validates");
    catalog
        .validate_references(
            &npcs,
            &facts,
            crate::content::test_items(),
            crate::content::test_placements(),
            crate::content::test_locations(),
            crate::content::test_powers(),
        )
        .expect("fixture references resolve");

    let mut journal =
        QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
    let greeting = QuestEvent::Greeted(NpcId::Ilo);
    let fact = FactId::new("heard_ilo_story");
    let states = [
        QuestPredicate::QuestUnstarted(id),
        QuestPredicate::QuestActive(id),
        QuestPredicate::QuestCompleted(id),
        QuestPredicate::QuestFailed(id),
    ];
    let assert_state = |journal: &QuestJournal, expected| {
        for (index, predicate) in states.iter().enumerate() {
            assert_eq!(holds(predicate, journal), index == expected);
        }
    };
    assert_state(&journal, 0);
    let remembered = QuestPredicate::Remembered(greeting);
    assert!(!holds(&remembered, &journal));
    assert!(holds(&QuestPredicate::QuestActive(LAST_LIGHT), &journal));
    for invalid in [
        "All([Not(HasItem(item: \"battery\", count: 1))])",
        "Any([Event(Greeted(\"ilo\"))])",
        "Not(Expects(CaravanArrived))",
    ] {
        assert!(
            ron::from_str::<QuestPredicate>(invalid).is_err(),
            "{invalid}"
        );
    }
    let invalid = QuestPredicate::Not(Box::new(QuestPredicate::Any(vec![
        QuestPredicate::HasFact(FactId::new("unknown_fact")),
    ])));
    assert!(
        invalid
            .validate(&catalog, &npcs, &facts, crate::content::test_locations())
            .is_err()
    );
    journal.record_event(greeting);
    journal.record_fact(fact);
    assert!(holds(&remembered, &journal) && journal.has_fact(fact));
    journal.record(QuestAction::CaravanArrived);
    let saved = journal.snapshot();
    let mut journal = QuestJournal::from_snapshot(
        catalog.clone(),
        WorldLayout::Campaign,
        &saved,
        &npcs,
        &facts,
        Default::default(),
    )
    .expect("authored history restores");
    assert!(holds(&remembered, &journal));
    assert!(journal.has_fact(fact));
    assert_state(&journal, 1);
    let mut failed = journal.clone();
    failed
        .progress
        .get_mut(&id)
        .expect("active quest")
        .fail("fixture");
    assert_state(&failed, 3);
    assert_eq!(journal.current_objective(id), Some("greet"));
    assert_eq!(journal.take_completion_xp(), 0);
    journal.record_event(greeting);
    assert_state(&journal, 2);
    assert_eq!(
        journal.take_completion_xp(),
        journal.completion_reward(id).expect("fixture reward")
    );
    journal.take_transitions();
    let revision = journal.revision();
    journal.record_fact(fact);
    assert_eq!(journal.revision(), revision);
    assert_eq!(journal.take_completion_xp(), 0);
    assert!(journal.pending_transitions().is_empty());

    for (fact_key, npc_key, expected) in [
        ("unknown_fact", "ilo", "Unknown fact unknown_fact"),
        ("heard_ilo_story", "unknown_npc", "unknown NPC unknown_npc"),
    ] {
        let mut invalid = saved.clone();
        invalid.facts = BTreeSet::from([fact_key.to_owned()]);
        invalid.remembered = BTreeSet::from([QuestEvent::Greeted(npc_key.to_owned())]);
        let error = QuestJournal::from_snapshot(
            catalog.clone(),
            WorldLayout::Campaign,
            &invalid,
            &npcs,
            &facts,
            Default::default(),
        )
        .err()
        .expect("invalid history must reject the save");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn greeting_the_caravan_credits_members_in_any_order() {
    let mut journal = journal_greeting_caravan();
    journal.record_event(QuestEvent::Greeted(NpcId::Orla));
    assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
    assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
    assert!(greet_progress(&journal).completed.contains(&3));
    journal.record_event(QuestEvent::Greeted(NpcId::Vey));
    journal.record_event(QuestEvent::Greeted(NpcId::Tovan));
    assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
    journal.record_event(QuestEvent::Greeted(NpcId::Isera));
    assert!(journal.is_complete(GREET_THE_CARAVAN));
    let reward: u64 = u64::from(
        journal
            .catalog
            .completion_xp(GREET_THE_CARAVAN)
            .expect("greeting reward"),
    );
    assert_eq!(journal.take_completion_xp(), reward);
    journal.record_event(QuestEvent::Greeted(NpcId::Isera));
    assert_eq!(journal.take_completion_xp(), 0);
}

#[test]
fn a_greeting_recorded_before_acceptance_is_credited_when_the_quest_starts() {
    let mut journal = journal_at_cavern_return();
    journal.record_event(QuestEvent::Greeted(NpcId::Tovan));
    journal.record_fact(FactId::new("reported_cavern_hushcaps"));
    journal.record_fact(FactId::new("accepted_greet_caravan"));
    assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
    assert!(greet_progress(&journal).completed.contains(&2));
    journal.record_event(QuestEvent::Greeted(NpcId::Isera));
    journal.record_event(QuestEvent::Greeted(NpcId::Vey));
    assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Orla)));
    journal.record_event(QuestEvent::Greeted(NpcId::Orla));
    assert!(journal.is_complete(GREET_THE_CARAVAN));
}
