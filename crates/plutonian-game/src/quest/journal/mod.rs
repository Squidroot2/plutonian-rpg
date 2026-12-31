//! The quest journal: live progress, remembered history, settlement,
//! tracking and persistence.
//! Everything outside this subtree reads it through queries.

mod defeat;
mod journal;
mod persistence;
mod progression;
#[cfg(test)]
mod tests;
mod tracking;
mod transitions;

pub use journal::{QuestJournal, QuestOutcome, QuestProgress, QuestStatus};
pub use persistence::{RestoredWorld, SavedJournal};
pub use tracking::MAX_TRACKED_QUESTS;
pub use transitions::{QuestTransition, QuestTransitionKind};
