//! Synthetic quest definitions shared by structural and journal tests.

use crate::{Condition, Destination, Objective, QuestDefinition, QuestId, SourcePath, Transition};

/// A crediting transition without early credit.
pub fn graph_transition(when: Condition, to: Destination) -> Transition {
    Transition {
        when,
        to,
        credit: true,
        credit_early: false,
    }
}

/// An objective with placeholder text.
pub fn graph_objective(id: &str, transitions: Vec<Transition>) -> Objective {
    Objective {
        id: id.into(),
        title: "Step".into(),
        directions: "Directions".into(),
        carry_goal: None,
        transitions,
    }
}

/// A minimal quest around the given objectives, started with the session.
pub fn graph_quest(first: &str, objectives: Vec<Objective>) -> QuestDefinition {
    QuestDefinition {
        source: SourcePath::default(),
        id: QuestId::new("graph_fixture"),
        title: "Graph Fixture".into(),
        summary: "Summary".into(),
        completion: "Done".into(),
        completion_xp: 10,
        outpost_only: false,
        requires_beacon: false,
        depends_on: Vec::new(),
        critical: false,
        guard_hostility: None,
        starts_when: vec![Condition::SessionStart],
        first_objective: first.into(),
        interrupts: Vec::new(),
        objectives,
    }
}

/// A parsed quest around authored activation rules and objectives.
pub fn defeat_fixture_quest(id: &str, starts_when: &str, objectives: &str) -> QuestDefinition {
    ron::from_str(&format!(
        r#"(
        id: "{id}",
        title: "Fixture hunt",
        summary: "Defeat the named placements.",
        completion: "Done.",
        completion_xp: 10,
        starts_when: [{starts_when}],
        first_objective: "prep",
        objectives: [{objectives}],
    )"#
    ))
    .expect("fixture quest parses")
}
