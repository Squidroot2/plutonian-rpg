//! Game builders shared by quest tests and other crates' test support.

#[cfg(test)]
use super::{FIND_YOUR_FOOTING, QuestDefinition, QuestId, QuestStatus};
use super::{
    FactCatalog, FactId, OLD_RELAY, QuestAction, QuestCatalog, QuestJournal, SavedJournal,
};
#[cfg(test)]
use crate::content::NpcId;
use crate::{content::ItemKind, world::WorldLayout};
#[cfg(test)]
use plutonian_content::{Condition, Destination, Objective, SourcePath, Transition};

/// Credit a craft without the crafting systems.
pub fn record_test_craft(journal: &mut QuestJournal, item: ItemKind, quantity: u32) {
    journal.record_craft(item, quantity);
}

pub fn test_facts() -> FactCatalog {
    crate::content::composition::shipped()
}

pub fn test_journal() -> QuestJournal {
    let catalog = crate::content::composition::shipped::<QuestCatalog>();
    QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true)
}

pub fn test_relay_journal() -> QuestJournal {
    let mut journal = test_journal();
    journal.record_fact(crate::quest::TALKED_TO_NEMI);
    journal.record(QuestAction::RecoveredCore);
    journal.record_fact(FactId::new("returned_beacon_core"));
    for action in [
        QuestAction::EnteredRelay,
        QuestAction::OpenedArchiveGate,
        QuestAction::ReadSurveyLog,
    ] {
        journal.record(action);
    }
    assert!(journal.is_complete(OLD_RELAY));
    journal.take_completion_xp();
    journal
}

pub fn restore_test_journal(saved: &SavedJournal) -> QuestJournal {
    restore_test_journal_from(
        crate::content::composition::shipped(),
        WorldLayout::Campaign,
        saved,
    )
    .expect("the fixture uses stable shipped quest and objective IDs")
}

pub fn restore_test_journal_from(
    catalog: QuestCatalog,
    layout: WorldLayout,
    saved: &SavedJournal,
) -> Result<QuestJournal, String> {
    QuestJournal::from_snapshot(
        catalog,
        layout,
        saved,
        &crate::content::test_npcs(),
        &crate::content::composition::shipped(),
        Default::default(),
    )
}

#[cfg(test)]
pub(super) const FOOTING_STEPS: [QuestAction; 6] = [
    QuestAction::RanToBeacon,
    QuestAction::SprintedToDummy,
    QuestAction::DodgedBesideDummy,
    QuestAction::ReachedTrainingGround,
    QuestAction::JumpedNarrowFissure,
    QuestAction::SprintJumpedWideFissure,
];

#[cfg(test)]
pub(super) fn journal_accepting_footing() -> QuestJournal {
    let mut journal = test_journal();
    journal.record_fact(FactId::new("accepted_find_your_footing"));
    assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
    assert_eq!(journal.take_completion_xp(), 0);
    journal
}

#[cfg(test)]
/// Record the first `steps` exercises in order, draining any XP
/// so callers assert on the returned total.
pub(super) fn advance_footing(journal: &mut QuestJournal, steps: usize) -> u64 {
    let mut total = 0;
    for action in FOOTING_STEPS[..steps].iter().copied() {
        journal.record(action);
        total += journal.take_completion_xp();
    }
    total
}

#[cfg(test)]
pub(super) fn quest_with_dependency(
    id: QuestId,
    starts_when: Vec<Condition>,
    critical: bool,
) -> QuestDefinition {
    QuestDefinition {
        source: SourcePath::default(),
        id,
        title: "Sample Dependency Quest".into(),
        summary: "Summary".into(),
        completion: "Done".into(),
        completion_xp: 50,
        outpost_only: false,
        requires_beacon: false,
        depends_on: vec![NpcId::Tovan],
        critical,
        guard_hostility: None,
        starts_when,
        first_objective: "step".into(),
        interrupts: Vec::new(),
        objectives: vec![Objective {
            id: "step".into(),
            title: "Step".into(),
            directions: "Directions".into(),
            carry_goal: None,
            transitions: vec![Transition {
                when: Condition::Action(QuestAction::InstalledCore),
                to: Destination::Complete,
                credit: true,
                credit_early: false,
            }],
        }],
    }
}
