use crate::{
    content::Npcs,
    quest::{
        FactCatalog, FactId, QuestAction, QuestCatalog, QuestEvent, QuestId, QuestJournal,
        QuestStatus,
    },
};
use serde::Deserialize;

/// Read-only rules over quest state and remembered history.
/// World rules can use these without a speaker, inventory, or live trigger.
#[derive(Clone, Deserialize, PartialEq, Eq)]
pub enum QuestPredicate {
    QuestActive(QuestId),
    #[serde(alias = "QuestComplete")]
    QuestCompleted(QuestId),
    QuestFailed(QuestId),
    QuestUnstarted(QuestId),
    Occurred(QuestAction),
    Remembered(QuestEvent),
    HasFact(FactId),
    Not(Box<Self>),
    Any(Vec<Self>),
    All(Vec<Self>),
}

impl QuestPredicate {
    pub fn holds(&self, journal: &QuestJournal) -> bool {
        match self {
            Self::QuestActive(id) => journal.status(*id) == Some(QuestStatus::Active),
            Self::QuestCompleted(id) => journal.is_complete(*id),
            Self::QuestFailed(id) => journal.status(*id) == Some(QuestStatus::Failed),
            Self::QuestUnstarted(id) => journal.status(*id).is_none(),
            Self::Occurred(action) => journal.has_occurred(*action),
            Self::Remembered(event) => journal.remembers(*event),
            Self::HasFact(fact) => journal.has_fact(*fact),
            Self::Not(predicate) => !predicate.holds(journal),
            Self::Any(predicates) => predicates.iter().any(|predicate| predicate.holds(journal)),
            Self::All(predicates) => predicates.iter().all(|predicate| predicate.holds(journal)),
        }
    }

    pub(super) fn is_history_leaf(&self) -> bool {
        matches!(
            self,
            Self::Occurred(_) | Self::Remembered(_) | Self::HasFact(_)
        )
    }

    /// Validate an authored world predicate before evaluating it.
    pub fn validate(
        &self,
        quests: &QuestCatalog,
        npcs: &Npcs,
        facts: &FactCatalog,
    ) -> Result<(), String> {
        self.validate_quests(&|id| quests.contains(id))?;
        self.validate_history(npcs, facts)
    }

    pub(super) fn validate_quests(
        &self,
        valid_quest: &impl Fn(QuestId) -> bool,
    ) -> Result<(), String> {
        self.check_leaves(&|leaf| match leaf {
            Self::QuestActive(id)
            | Self::QuestCompleted(id)
            | Self::QuestFailed(id)
            | Self::QuestUnstarted(id)
                if !valid_quest(*id) =>
            {
                Err(format!("has an invalid quest reference: {id}"))
            }
            _ => Ok(()),
        })
    }

    pub(super) fn validate_history(&self, npcs: &Npcs, facts: &FactCatalog) -> Result<(), String> {
        self.check_leaves(&|leaf| match leaf {
            Self::Remembered(event) => event.validate(npcs),
            Self::HasFact(fact) => facts.require(*fact),
            _ => Ok(()),
        })
    }

    fn check_leaves(&self, check: &impl Fn(&Self) -> Result<(), String>) -> Result<(), String> {
        match self {
            Self::Not(predicate) => predicate.check_leaves(check),
            Self::Any(predicates) | Self::All(predicates) => {
                if predicates.is_empty() {
                    return Err("has an empty Any or All".into());
                }
                predicates
                    .iter()
                    .try_for_each(|predicate| predicate.check_leaves(check))
            }
            leaf => check(leaf),
        }
    }
}
