//! Which active quests are tracked: manual requests, the auto-tracking
//! preference, and reconciliation after settlement.

use super::journal::{QuestJournal, QuestOutcome, QuestProgress, QuestStatus, SavedJournal};
use crate::quest::{QuestCatalog, QuestId};
use std::collections::{BTreeMap, BTreeSet};

/// Most quests that can be tracked at once.
/// Tracking another quest evicts the earliest tracked one.
pub const MAX_TRACKED_QUESTS: usize = 3;

impl SavedJournal {
    /// The tracked-list shape check that needs no quest catalog:
    /// at most `MAX_TRACKED_QUESTS` distinct IDs. Whether each ID
    /// names a known, active quest is validated when the journal
    /// is restored from the snapshot.
    pub(crate) fn tracked_is_valid(&self) -> bool {
        if self.tracked.len() > MAX_TRACKED_QUESTS {
            return false;
        }
        let mut seen = BTreeSet::new();
        self.tracked.iter().all(|id| seen.insert(id))
    }
}

impl QuestJournal {
    /// Reject a saved tracked list naming a quest that cannot be
    /// tracked in the restored run: more IDs than the tracked cap,
    /// a repeated ID, an ID absent from the catalog, or an ID whose
    /// saved progress is not active.
    pub(super) fn validate_saved_tracked(
        catalog: &QuestCatalog,
        progress: &BTreeMap<QuestId, QuestProgress>,
        tracked: &[String],
    ) -> Result<Vec<QuestId>, String> {
        if tracked.len() > MAX_TRACKED_QUESTS {
            return Err(format!(
                "Saved tracked quests exceed the limit of {MAX_TRACKED_QUESTS}"
            ));
        }
        let mut resolved = Vec::new();
        for key in tracked {
            let id = catalog
                .iter()
                .find(|quest| quest.id.key() == key)
                .ok_or_else(|| format!("Unknown tracked quest {key}"))?
                .id;
            if resolved.contains(&id) {
                return Err(format!("Duplicate tracked quest {id}"));
            }
            if !matches!(
                progress.get(&id).map(|saved| &saved.outcome),
                Some(QuestOutcome::Active(_))
            ) {
                return Err(format!("Tracked quest {id} is not active"));
            }
            resolved.push(id);
        }
        Ok(resolved)
    }

    /// Tracked quest IDs in tracking order, oldest first.
    /// Holds at most `MAX_TRACKED_QUESTS` distinct active quests;
    /// consumers wanting the newest first read it in reverse.
    pub fn tracked_quests(&self) -> &[QuestId] {
        &self.tracked
    }

    pub fn is_tracked(&self, id: QuestId) -> bool {
        self.tracked.contains(&id)
    }

    pub fn auto_track_enabled(&self) -> bool {
        self.auto_track
    }

    /// Set whether newly started quests are tracked automatically.
    /// Affects future activations only: the current tracked list is
    /// never rewritten, and the preference alone never bumps the revision.
    pub fn set_auto_track_enabled(&mut self, enabled: bool) {
        self.auto_track = enabled;
    }

    /// Track an active quest as the newest tracked quest.
    /// Tracking a fourth quest evicts the earliest tracked one,
    /// including manually tracked quests. Checking an already tracked
    /// quest, or one that is unknown, unstarted, completed, or failed,
    /// changes nothing. Returns whether the tracked list changed;
    /// only actual changes bump the revision.
    pub fn track_quest(&mut self, id: QuestId) -> bool {
        if self.is_tracked(id) || self.status(id) != Some(QuestStatus::Active) {
            return false;
        }
        let changed = self.add_tracked(id);
        if changed {
            self.bump_revision();
        }
        changed
    }

    /// Stop tracking a quest. Removing a tracked quest never backfills
    /// its slot with another quest. Returns whether the list changed.
    pub fn untrack_quest(&mut self, id: QuestId) -> bool {
        let Some(position) = self.tracked.iter().position(|&tracked| tracked == id) else {
            return false;
        };
        self.tracked.remove(position);
        self.bump_revision();
        true
    }

    /// Check an untracked active quest or uncheck a tracked one.
    /// Returns whether the tracked list changed.
    pub fn toggle_tracked(&mut self, id: QuestId) -> bool {
        if self.is_tracked(id) {
            self.untrack_quest(id)
        } else {
            self.track_quest(id)
        }
    }

    /// Append a quest as the newest tracked quest, evicting the
    /// earliest tracked quest when the list is full.
    /// Returns false without changes when already tracked.
    pub(super) fn add_tracked(&mut self, id: QuestId) -> bool {
        if self.is_tracked(id) {
            return false;
        }
        self.tracked.push(id);
        if self.tracked.len() > MAX_TRACKED_QUESTS {
            self.tracked.remove(0);
        }
        true
    }

    /// Reconcile the tracked list after an action settles.
    /// Terminal tracked quests are removed without backfilling.
    /// When auto-tracking is on, quests that started during the settle
    /// and are still active join in catalog order. Additions happen
    /// only here, after settling, so a quest that started and resolved
    /// within the same action is never tracked and cannot evict a
    /// surviving quest. Objective changes alone never reach this path
    /// with a new start, so they cannot reorder or recheck a quest.
    /// Returns whether the tracked list changed.
    pub(super) fn sync_tracking(&mut self, started_before: &BTreeSet<QuestId>) -> bool {
        let mut changed = false;
        let tracked_before = self.tracked.len();
        let tracked = std::mem::take(&mut self.tracked);
        self.tracked = tracked
            .into_iter()
            .filter(|&id| self.status(id) == Some(QuestStatus::Active))
            .collect();
        changed |= self.tracked.len() != tracked_before;
        if self.auto_track {
            let new_active: Vec<QuestId> = self
                .catalog
                .iter()
                .filter(|quest| {
                    !started_before.contains(&quest.id)
                        && self.status(quest.id) == Some(QuestStatus::Active)
                })
                .map(|quest| quest.id)
                .collect();
            for id in new_active {
                changed |= self.add_tracked(id);
            }
        }
        changed
    }
}
