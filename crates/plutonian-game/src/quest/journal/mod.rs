//! The quest journal: live progress, remembered history, settlement,
//! tracking and the saved form.
//! Everything outside this subtree reads it through queries.

mod defeat;
mod journal;
#[cfg(test)]
mod tests;

pub use journal::{
    MAX_TRACKED_QUESTS, QuestJournal, QuestOutcome, QuestProgress, QuestStatus, QuestTransition,
    QuestTransitionKind, SavedJournal,
};
