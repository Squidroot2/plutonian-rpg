//! Lifecycle notifications: what changed, and the ordered queue
//! that coalesces them until the next drain. Never saved.

use super::journal::{QuestJournal, QuestOutcome};
use crate::quest::{QuestDefinition, QuestId};
use bevy::prelude::*;

/// Which lifecycle change produced a [`QuestTransition`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestTransitionKind {
    Started,
    Completed,
    Failed,
}

/// A structured quest status change emitted by [`QuestJournal`] with the
/// quest's authoritative catalog title.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct QuestTransition {
    pub quest_id: QuestId,
    pub title: String,
    pub kind: QuestTransitionKind,
}

pub(super) fn outcome_transition_kind(outcome: &QuestOutcome) -> Option<QuestTransitionKind> {
    match outcome {
        QuestOutcome::Active(_) => None,
        QuestOutcome::Completed => Some(QuestTransitionKind::Completed),
        QuestOutcome::Failed(_) => Some(QuestTransitionKind::Failed),
    }
}

/// Queue a transition for `quest`. If the same quest already has a pending
/// entry (for example, starting and immediately completing within one outcome),
/// update its kind in place so players see only the settled status.
pub(super) fn queue_transition(
    pending: &mut Vec<QuestTransition>,
    quest: &QuestDefinition,
    kind: QuestTransitionKind,
) {
    if let Some(existing) = pending.iter_mut().find(|entry| entry.quest_id == quest.id) {
        existing.kind = kind;
    } else {
        pending.push(QuestTransition {
            quest_id: quest.id,
            title: quest.title.clone(),
            kind,
        });
    }
}

impl QuestJournal {
    /// Drain pending quest transitions. Never bumps the journal revision.
    pub fn take_transitions(&mut self) -> Vec<QuestTransition> {
        std::mem::take(&mut self.pending_transitions)
    }

    /// Transitions queued by status changes that have not been emitted yet.
    pub fn pending_transitions(&self) -> &[QuestTransition] {
        &self.pending_transitions
    }

    pub(crate) fn clear_pending_transitions(&mut self) {
        self.pending_transitions.clear();
    }
}
