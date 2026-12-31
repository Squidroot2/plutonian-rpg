use super::*;
use crate::{
    Condition, Destination, Interrupt, NpcId, TALKED_TO_NEMI, assemble, compose_from_root,
    parse_module,
    test_support::{
        defeat_fixture_quest, graph_objective, graph_quest, graph_transition, read_shipped,
        shipped_data_root, test_items, test_npcs, test_placements, test_powers,
    },
};

fn shipped_quests() -> QuestCatalog {
    compose_from_root(&shipped_data_root()).expect("shipped quests compose")
}

/// Check `catalog` against the shipped definitions it borrows IDs from.
fn check_references(catalog: &QuestCatalog) -> Result<(), String> {
    catalog.validate_references(
        &test_npcs(),
        &compose_from_root(&shipped_data_root()).expect("shipped facts compose"),
        test_items(),
        test_placements(),
        &read_shipped(),
        test_powers(),
    )
}

#[test]
fn catalog_validates_shipped_definitions_and_rejects_invalid_ones() {
    let shipped = shipped_quests();
    shipped.validate().expect("valid shipped catalog");

    let mut catalog = shipped.clone();
    catalog.0[1]
        .starts_when
        .push(Condition::Predicate(QuestPredicate::QuestCompleted(
            QuestId::new("missing"),
        )));
    let error = catalog.validate().expect_err("unknown ID");
    for needle in [catalog.0[1].id.key(), "starts_when", "missing"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    let mut catalog = shipped.clone();
    catalog.0[0].objectives[0].transitions[0].to = Destination::Objective("missing".into());
    let error = catalog.validate().expect_err("unknown transition target");
    for needle in [catalog.0[0].id.key(), "unknown objective: missing"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }

    let mut catalog = shipped.clone();
    catalog.0[0].completion_xp = 0;
    assert!(
        catalog
            .validate()
            .expect_err("quests must have a positive XP reward")
            .contains("completion_xp")
    );

    let mut catalog = shipped.clone();
    catalog.0.push(catalog.0[0].clone());
    assert!(
        catalog
            .validate()
            .expect_err("duplicate ID")
            .contains(catalog.0[0].id.key())
    );
    catalog.0.pop();
    catalog.0[0].objectives.clear();
    assert!(
        catalog
            .validate()
            .expect_err("empty objectives")
            .contains("objectives")
    );

    let mut catalog = shipped;
    catalog.0[0].depends_on.push(NpcId::new("nonexistent_npc"));
    let error =
        check_references(&catalog).expect_err("unknown NPC dependency must fail validation");
    for needle in [catalog.0[0].id.key(), "depends_on", "nonexistent_npc"] {
        assert!(error.contains(needle), "{needle}: {error}");
    }
}

#[test]
fn location_and_food_references_fail_validation_by_name() {
    let cases: Vec<(&str, QuestDefinition, &[&str])> = vec![
        (
            "unknown location",
            defeat_fixture_quest(
                "bad_location",
                r#"Predicate(LocationDiscovered("nowhere"))"#,
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Action(RanToBeacon), to: Complete)])"#,
            ),
            &["bad_location", "nowhere"],
        ),
        (
            "unknown item",
            defeat_fixture_quest(
                "bad_item",
                "SessionStart",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Ate("missing_item"), to: Complete)])"#,
            ),
            &["bad_item", "missing_item"],
        ),
        (
            "inedible item",
            defeat_fixture_quest(
                "inedible_item",
                "SessionStart",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Ate("battery"), to: Complete)])"#,
            ),
            &["inedible_item", "battery", "cannot be eaten"],
        ),
    ];
    for (label, quest, needles) in cases {
        let id = quest.id;
        let mut catalog = shipped_quests();
        catalog.0.push(quest);
        catalog.validate().expect("fixture catalog shape validates");
        let error = check_references(&catalog)
            .expect_err("a dangling location or food reference must fail validation");
        assert_eq!(catalog.0.last().expect("fixture quest").id, id);
        for needle in needles {
            assert!(
                error.contains(needle),
                "{label}: expected {needle:?} in: {error}"
            );
        }
    }
}

#[test]
fn defeat_requirement_validation_rejects_impossible_authoring() {
    let valid_objectives = r#"(id: "prep", title: "Prep", directions: "Go.",
        transitions: [(when: Defeated(placements: ["place_a", "place_b"], count: 1, window: Always), to: Complete)])"#;
    let cases: [(&str, String, String, &str); 6] = [
        (
            "valid",
            "Action(RecoveredCore)".to_owned(),
            valid_objectives.to_owned(),
            "",
        ),
        (
            "empty",
            "Action(RecoveredCore)".to_owned(),
            valid_objectives.replace(r#"["place_a", "place_b"], count: 1"#, "[]"),
            "transitions.when",
        ),
        (
            "duplicate",
            "Action(RecoveredCore)".to_owned(),
            valid_objectives.replace(r#"["place_a", "place_b"]"#, r#"["place_a", "place_a"]"#),
            "transitions.when",
        ),
        (
            "impossible",
            "Action(RecoveredCore)".to_owned(),
            valid_objectives.replace("count: 1", "count: 3"),
            "transitions.when",
        ),
        (
            "twice",
            "Action(RecoveredCore)".to_owned(),
            valid_objectives.replace(
                "to: Complete)]",
                r#"to: Objective("prep")),
                (when: Defeated(placements: ["place_b"], window: Always), to: Complete)]"#,
            ),
            "transitions.when",
        ),
        (
            "fresh_credit",
            "Action(RecoveredCore)".to_owned(),
            valid_objectives
                .replace("window: Always", "window: CurrentObjective")
                .replace("to: Complete)]", "to: Complete, credit_early: true)]"),
            "credit_early",
        ),
    ];
    for (name, starts_when, objectives, needle) in &cases {
        let quest = defeat_fixture_quest(name, starts_when, objectives);
        let result = quest.validate(&BTreeSet::from([quest.id]));
        if needle.is_empty() {
            result.unwrap_or_else(|error| panic!("{name} must validate: {error}"));
        } else {
            let error = result.expect_err(&format!("{name} must be rejected"));
            assert!(error.contains(quest.id.key()), "{name}: {error}");
            assert!(error.contains(needle), "{name}: {error}");
        }
    }

    let quest = defeat_fixture_quest(
        "starts_on_defeat",
        r#"Defeated(placements: ["place_a"], window: Always)"#,
        valid_objectives,
    );
    let error = quest
        .validate(&BTreeSet::from([quest.id]))
        .expect_err("a defeat requirement cannot start its own quest");
    assert!(error.contains("starts_on_defeat"), "{error}");
}

#[test]
fn defeat_references_reject_unknown_placements() {
    let mut catalog = shipped_quests();
    let contain = catalog
        .0
        .iter_mut()
        .find(|quest| quest.id == CONTAIN_THE_HUSHCAPS)
        .expect("shipped contain quest");
    for transition in contain
        .objectives
        .iter_mut()
        .find(|objective| objective.id == CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .expect("defeat objective")
        .transitions
        .iter_mut()
    {
        if let Condition::Defeated { placements, .. } = &mut transition.when {
            placements[0] = ContentId::new("nowhere_hushcap");
        }
    }
    let error =
        check_references(&catalog).expect_err("an unknown named placement must fail validation");
    for needle in [
        "contain_the_hushcaps",
        "defeat_hushcaps",
        "transitions.when",
        "nowhere_hushcap",
    ] {
        assert!(error.contains(needle), "expected {needle:?} in: {error}");
    }
}

#[test]
fn predicate_defeat_references_require_a_defeat_objective() {
    for objective in ["typo_objective", "report_hushcaps"] {
        let mut catalog = shipped_quests();
        let quest = catalog
            .0
            .iter_mut()
            .find(|quest| quest.id == LAST_LIGHT)
            .expect("shipped first quest");
        quest.objectives[0].transitions[0].when = Condition::Predicate(QuestPredicate::Defeated {
            quest: CONTAIN_THE_HUSHCAPS,
            objective: objective.to_owned(),
        });
        let error = check_references(&catalog)
            .expect_err("a Defeated predicate must name a defeat objective");
        for needle in [
            "last_light",
            "objectives.meet_nemi.transitions.when",
            "contain_the_hushcaps",
            objective,
            "without a defeat requirement",
        ] {
            assert!(error.contains(needle), "expected {needle:?} in: {error}");
        }
    }
}

#[test]
fn early_credit_is_limited_to_crediting_history_leaves() {
    let edge = |when: &str, extra: &str| format!("(when: {when}, to: Complete{extra})");
    let early = ", credit_early: true";
    let defeat = |window: &str| format!(r#"Defeated(placements: ["place_a"], window: {window})"#);
    let mut cases = vec![
        (edge("Predicate(Occurred(RecoveredCore))", early), true),
        (
            edge(r#"Predicate(Remembered(Greeted("ilo")))"#, early),
            true,
        ),
        (edge(r#"Predicate(HasFact("met_ilo"))"#, early), true),
        (edge(r#"Predicate(LocationDiscovered("inn"))"#, early), true),
        (edge(&defeat("Always"), early), true),
        (edge(&defeat("FromQuestStart"), early), true),
        (edge(&defeat("CurrentObjective"), early), false),
        (
            edge(r#"Predicate(All([HasFact("met_ilo")]))"#, early),
            false,
        ),
        (
            edge(r#"Predicate(Any([HasFact("met_ilo")]))"#, early),
            false,
        ),
        (edge(r#"Predicate(Not(HasFact("met_ilo")))"#, early), false),
        (edge(r#"Predicate(QuestCompleted("other"))"#, early), false),
        (edge("Action(RecoveredCore)", early), false),
    ];
    let fact = r#"Predicate(HasFact("met_ilo"))"#;
    cases.push((edge(fact, ", credit_early: true, credit: false"), false));
    cases.push((
        format!(r#"(when: {fact}, to: Fail("Lost"), credit_early: true)"#),
        false,
    ));
    for (transition, legal) in cases {
        let quest = defeat_fixture_quest(
            "early",
            "SessionStart",
            &format!(
                r#"(id: "prep", title: "Prep", directions: "Go.", transitions: [{transition}])"#
            ),
        );
        let result = quest.validate(&BTreeSet::from([quest.id, QuestId::new("other")]));
        if legal {
            result.unwrap_or_else(|error| panic!("{transition}: {error}"));
        } else {
            let error = result.expect_err(&transition);
            assert!(error.contains("credit_early"), "{transition}: {error}");
        }
    }
}

#[test]
fn history_checks_must_be_written_as_predicates() {
    for check in [
        "Occurred(RecoveredCore)",
        r#"Remembered(Greeted("nemi"))"#,
        r#"HasFact("talked_to_nemi")"#,
        r#"LocationDiscovered("inn")"#,
        r#"QuestCompleted("last_light")"#,
        r#"QuestFailed("last_light")"#,
    ] {
        let direct = format!("(when: {check}, to: Complete)");
        ron::from_str::<crate::Transition>(&direct)
            .err()
            .unwrap_or_else(|| panic!("{check} must be rejected"));
        let explicit = format!("Predicate({check})");
        let catalog = assemble(vec![
            shipped_quests(),
            module("quests/explicit.quest.ron", "explicit", &explicit),
        ])
        .expect("the explicit form assembles");
        check_references(&catalog).unwrap_or_else(|error| panic!("{explicit}: {error}"));
    }
}

#[test]
fn predicate_mistakes_fail_at_their_source_and_field() {
    for (when, needle) in [
        (r#"Predicate(QuestCompleted("subject"))"#, "QuestCompleted"),
        (r#"LearnedPower("missing_power")"#, "missing_power"),
        (r#"CastPower("missing_power")"#, "missing_power"),
    ] {
        let result = assemble(vec![
            shipped_quests(),
            module("quests/bad.quest.ron", "subject", when),
        ])
        .and_then(|catalog| check_references(&catalog));
        let error = result.expect_err(when);
        for needle in [
            "quests/bad.quest.ron",
            "subject",
            "objectives.wait.transitions.when",
            needle,
        ] {
            assert!(error.contains(needle), "{when}: {needle}: {error}");
        }
    }
}

/// A quest whose objectives only loop, with no terminal transition.
fn graph_loop_quest() -> QuestDefinition {
    graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                    Destination::Objective("loop".into()),
                )],
            ),
            graph_objective(
                "loop",
                vec![graph_transition(
                    Condition::Action(QuestAction::RecoveredCore),
                    Destination::Objective("loop".into()),
                )],
            ),
        ],
    )
}

fn graph_error(quest: &QuestDefinition) -> String {
    quest
        .validate(&BTreeSet::from([quest.id]))
        .expect_err("structurally invalid quest")
}

#[test]
fn disconnected_objectives_and_entered_traps_are_rejected_structurally() {
    // An isolated objective has no activation or credit path.
    let quest = graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                    Destination::Complete,
                )],
            ),
            graph_objective(
                "orphan",
                vec![graph_transition(
                    Condition::Action(QuestAction::RecoveredCore),
                    Destination::Complete,
                )],
            ),
        ],
    );
    let error = graph_error(&quest);
    assert!(error.contains("graph_fixture"), "{error}");
    assert!(error.contains("orphan"), "{error}");
    assert!(error.contains("disconnected"), "{error}");
    assert!(error.contains("no activation or credit"), "{error}");
    assert!(!error.contains("no possible exit"), "{error}");

    // A disconnected pair is named together, still as missing entry.
    let quest = graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                    Destination::Complete,
                )],
            ),
            graph_objective(
                "pair_a",
                vec![graph_transition(
                    Condition::Action(QuestAction::RecoveredCore),
                    Destination::Objective("pair_b".into()),
                )],
            ),
            graph_objective(
                "pair_b",
                vec![graph_transition(
                    Condition::Action(QuestAction::InstalledCore),
                    Destination::Objective("pair_a".into()),
                )],
            ),
        ],
    );
    let error = graph_error(&quest);
    assert!(
        error.contains("pair_a") && error.contains("pair_b"),
        "{error}"
    );
    assert!(error.contains("disconnected"), "{error}");
    assert!(!error.contains("no possible exit"), "{error}");

    // An entered fresh-action loop with no terminal or interrupt exit is
    // a trap: the diagnostic says missing exit, not missing entry.
    let quest = graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                    Destination::Objective("loop_a".into()),
                )],
            ),
            graph_objective(
                "loop_a",
                vec![graph_transition(
                    Condition::Action(QuestAction::RecoveredCore),
                    Destination::Objective("loop_b".into()),
                )],
            ),
            graph_objective(
                "loop_b",
                vec![graph_transition(
                    Condition::Action(QuestAction::InstalledCore),
                    Destination::Objective("loop_a".into()),
                )],
            ),
        ],
    );
    let error = graph_error(&quest);
    assert!(
        error.contains("loop_a") && error.contains("loop_b"),
        "{error}"
    );
    assert!(error.contains("no possible exit"), "{error}");
    assert!(!error.contains("disconnected"), "{error}");
}

#[test]
fn branching_looping_and_universally_exitable_quests_keep_legal_exits() {
    // Failure and completion branches both count as exits.
    let quest = graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![
                    graph_transition(
                        Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                        Destination::Objective("mid".into()),
                    ),
                    graph_transition(
                        Condition::Action(QuestAction::InspectedSealedHatch),
                        Destination::Fail("Gave up".into()),
                    ),
                ],
            ),
            graph_objective(
                "mid",
                vec![
                    graph_transition(
                        Condition::Action(QuestAction::RecoveredCore),
                        Destination::Complete,
                    ),
                    graph_transition(
                        Condition::Action(QuestAction::EnteredRelay),
                        Destination::Fail("Spoiled".into()),
                    ),
                ],
            ),
        ],
    );
    quest
        .validate(&BTreeSet::from([quest.id]))
        .expect("branching failure and completion validate");

    // A fresh-event loop with an event exit is not a trap.
    let quest = graph_quest(
        "step",
        vec![
            graph_objective(
                "step",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(TALKED_TO_NEMI)),
                    Destination::Objective("loop".into()),
                )],
            ),
            graph_objective(
                "loop",
                vec![
                    graph_transition(
                        Condition::Action(QuestAction::RecoveredCore),
                        Destination::Objective("step".into()),
                    ),
                    graph_transition(
                        Condition::Event(QuestEvent::Greeted(NpcId::Nemi)),
                        Destination::Objective("finish".into()),
                    ),
                ],
            ),
            graph_objective(
                "finish",
                vec![graph_transition(
                    Condition::Action(QuestAction::InstalledCore),
                    Destination::Complete,
                )],
            ),
        ],
    );
    quest
        .validate(&BTreeSet::from([quest.id]))
        .expect("loop with a fresh-event exit validates");

    // A quest-level interrupt is an exit from every objective.
    let mut quest = graph_loop_quest();
    quest.interrupts = vec![Interrupt {
        on: QuestAction::AttackedNemi,
        reason: "Attacked Nemi".into(),
    }];
    quest
        .validate(&BTreeSet::from([quest.id]))
        .expect("an interrupt exit keeps the loop legal");

    // So is a depended-on NPC's death.
    let mut quest = graph_loop_quest();
    quest.depends_on = vec![NpcId::Tovan];
    quest
        .validate(&BTreeSet::from([quest.id]))
        .expect("a depended-on NPC's death keeps the loop legal");

    // And raised guard hostility, for quests declaring it.
    let mut quest = graph_loop_quest();
    quest.guard_hostility = Some("The guards turned hostile.".into());
    quest
        .validate(&BTreeSet::from([quest.id]))
        .expect("guard hostility keeps the declared loop legal");
}

/// A module holding one quest that runs until `when` holds.
fn module(path: &str, id: &str, when: &str) -> QuestCatalog {
    parse_module(
        path,
        format!(
            r#"[(id: "{id}", title: "t", summary: "s", completion: "c", completion_xp: 1,
                starts_when: [SessionStart], first_objective: "wait",
                objectives: [(id: "wait", title: "t", directions: "d",
                    transitions: [(when: {when}, to: Complete)])])]"#
        )
        .as_bytes(),
    )
    .expect("fixture module parses")
}

#[test]
fn references_across_modules_resolve_forward_and_reject_missing_facts() {
    for (when, expected) in [
        (r#"Predicate(QuestCompleted("later"))"#, None),
        (
            r#"Predicate(HasFact("never_declared"))"#,
            Some("never_declared"),
        ),
    ] {
        let catalog = assemble(vec![
            shipped_quests(),
            module("quests/first.quest.ron", "earlier", when),
            module("quests/second.quest.ron", "later", "Action(RanToBeacon)"),
        ])
        .expect("forward references assemble");
        match (check_references(&catalog), expected) {
            (result, None) => result.expect("a later module's quest resolves"),
            (result, Some(needle)) => {
                let error = result.expect_err("an undeclared fact must fail");
                for needle in ["quests/first.quest.ron", "earlier", needle] {
                    assert!(error.contains(needle), "{needle}: {error}");
                }
            }
        }
    }
}

#[test]
fn a_cycle_of_persistent_transitions_is_rejected() {
    let quest = graph_quest(
        "first",
        vec![
            graph_objective(
                "first",
                vec![graph_transition(
                    Condition::Predicate(QuestPredicate::HasFact(FactId::new("one"))),
                    Destination::Objective("second".into()),
                )],
            ),
            graph_objective(
                "second",
                vec![
                    graph_transition(
                        Condition::Predicate(QuestPredicate::HasFact(FactId::new("two"))),
                        Destination::Objective("first".into()),
                    ),
                    graph_transition(
                        Condition::Action(QuestAction::RecoveredCore),
                        Destination::Complete,
                    ),
                ],
            ),
        ],
    );
    let error = graph_error(&quest);
    assert!(error.contains("cycle of persistent transitions"), "{error}");
}
