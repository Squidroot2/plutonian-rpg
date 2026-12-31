//! Earned defeat credit: which distinct placements the player has
//! defeated toward each authored requirement.
//!
//! The ledger knows placements, never actors.
//! Whether a placement currently lives, renews or is loaded belongs to
//! encounter state, whose callers report confirmed kills and recorded
//! deaths here.

use super::journal::{QuestJournal, QuestOutcome};
use crate::{
    content::ContentId,
    quest::{DefeatRequirement, DefeatWindow, QuestDefinition, QuestId},
    world::WorldLayout,
};
use std::collections::{BTreeMap, BTreeSet};

/// Sparse defeat credit by quest, objective ID and placement:
/// an entry exists only while it holds credit.
pub(super) type DefeatCredit = BTreeMap<QuestId, BTreeMap<String, BTreeSet<ContentId>>>;

/// An authored defeat requirement of a quest that can still earn credit.
#[derive(Clone, Copy)]
struct OpenRequirement<'a> {
    quest: QuestId,
    objective: &'a str,
    placements: &'a [ContentId],
    window: DefeatWindow,
    started: bool,
    current: bool,
}

impl OpenRequirement<'_> {
    /// Whether a kill confirmed now falls inside the authored window.
    fn accepts_kill(&self) -> bool {
        match self.window {
            DefeatWindow::Always => true,
            DefeatWindow::FromQuestStart => self.started,
            DefeatWindow::CurrentObjective => self.current,
        }
    }
}

/// One placement not yet credited to one requirement.
struct NewCredit {
    quest: QuestId,
    objective: String,
    placement: ContentId,
}

impl QuestJournal {
    /// Record a confirmed defeat of the placed encounter `placement`
    /// against every authored requirement naming it whose window accepts
    /// it now. Each requirement earns its own credit, so two quests can
    /// credit the same defeat, while a renewed placement defeated again
    /// still counts once per requirement and an identical enemy at
    /// another placement never counts.
    pub fn record_defeat(&mut self, placement: ContentId) {
        let earned = self.new_kill_credit(placement);
        self.earn(earned);
    }

    /// Whether a defeat of this placement would earn new credit now.
    /// Callers check before crediting so unchanged frames never take
    /// mutable journal access.
    pub(crate) fn can_earn_defeat_credit(&self, placement: ContentId) -> bool {
        !self.new_kill_credit(placement).is_empty()
    }

    /// Reconcile `Always`-window requirements with the placements a
    /// restored session knows to be dead. The other windows depend on
    /// when the kill happened, which a corpse cannot tell, so they never
    /// gain credit this way.
    pub(crate) fn sync_defeat_history(&mut self, defeated: &BTreeSet<ContentId>) {
        let earned = self
            .open_defeat_requirements()
            .filter(|requirement| requirement.window == DefeatWindow::Always)
            .flat_map(|requirement| {
                requirement
                    .placements
                    .iter()
                    .filter(|placement| defeated.contains(placement))
                    .map(move |&placement| (requirement, placement))
            })
            .filter_map(|(requirement, placement)| self.uncredited(requirement, placement))
            .collect();
        self.earn(earned);
    }

    /// The defeat progress of one objective: distinct credited
    /// placements and the authored threshold, for journal counters.
    pub fn defeat_progress(&self, quest: QuestId, objective: &str) -> Option<(usize, u32)> {
        let (placements, threshold, _) = self.catalog.defeat_requirement_ref(quest, objective)?;
        let count = placements
            .iter()
            .filter(|&&placement| self.is_credited(quest, objective, placement))
            .count();
        Some((count, threshold))
    }

    /// Whether the objective's authored defeat requirement is satisfied.
    /// Readers such as the crossing gate use this directly, so the gate
    /// opens on satisfaction rather than on the later report objective.
    pub fn defeat_satisfied(&self, quest: QuestId, objective: &str) -> bool {
        matches!(self.defeat_progress(quest, objective), Some((count, threshold)) if u32::try_from(count).is_ok_and(|count| count >= threshold))
    }

    /// The authored defeat requirement of one quest objective, when it has one.
    pub fn defeat_requirement(&self, quest: QuestId, objective: &str) -> Option<DefeatRequirement> {
        self.catalog.defeat_requirement(quest, objective)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn defeat_count(&self, quest: QuestId, objective: &str) -> usize {
        self.defeat_progress(quest, objective)
            .map_or(0, |(count, _)| count)
    }

    /// The entry reset every progression path applies: a
    /// `CurrentObjective` requirement starts over when its objective is
    /// entered, and other windows keep the credit they earned.
    pub(super) fn reset_fresh_defeat(
        credit: &mut DefeatCredit,
        quest: &QuestDefinition,
        objective_index: usize,
    ) {
        let objective = &quest.objectives[objective_index];
        if objective
            .defeat_requirement_ref()
            .is_some_and(|(_, _, window)| window == DefeatWindow::CurrentObjective)
            && let Some(objectives) = credit.get_mut(&quest.id)
        {
            objectives.remove(objective.id.as_str());
            if objectives.is_empty() {
                credit.remove(&quest.id);
            }
        }
    }

    /// Every defeat requirement of the quests in this layout that have
    /// not ended. Terminal quests earn nothing further.
    fn open_defeat_requirements(&self) -> impl Iterator<Item = OpenRequirement<'_>> {
        self.catalog
            .iter()
            .filter(|quest| !quest.outpost_only || self.layout == WorldLayout::Campaign)
            .filter_map(
                |quest| match self.progress.get(&quest.id).map(|entry| &entry.outcome) {
                    Some(&QuestOutcome::Active(index)) => Some((quest, Some(index))),
                    Some(QuestOutcome::Completed | QuestOutcome::Failed(_)) => None,
                    None => Some((quest, None)),
                },
            )
            .flat_map(|(quest, active)| {
                quest
                    .objectives
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, objective)| {
                        let (placements, _, window) = objective.defeat_requirement_ref()?;
                        Some(OpenRequirement {
                            quest: quest.id,
                            objective: &objective.id,
                            placements,
                            window,
                            started: active.is_some(),
                            current: active == Some(index),
                        })
                    })
            })
    }

    /// The one eligibility decision for a confirmed kill.
    fn new_kill_credit(&self, placement: ContentId) -> Vec<NewCredit> {
        self.open_defeat_requirements()
            .filter(|requirement| {
                requirement.placements.contains(&placement) && requirement.accepts_kill()
            })
            .filter_map(|requirement| self.uncredited(requirement, placement))
            .collect()
    }

    fn is_credited(&self, quest: QuestId, objective: &str, placement: ContentId) -> bool {
        self.defeat_credit
            .get(&quest)
            .and_then(|objectives| objectives.get(objective))
            .is_some_and(|credited| credited.contains(&placement))
    }

    fn uncredited(
        &self,
        requirement: OpenRequirement<'_>,
        placement: ContentId,
    ) -> Option<NewCredit> {
        (!self.is_credited(requirement.quest, requirement.objective, placement)).then(|| {
            NewCredit {
                quest: requirement.quest,
                objective: requirement.objective.to_owned(),
                placement,
            }
        })
    }

    /// Add every new entry, then settle once.
    /// Nothing to add changes nothing, the revision included.
    fn earn(&mut self, earned: Vec<NewCredit>) {
        if earned.is_empty() {
            return;
        }
        for credit in earned {
            self.defeat_credit
                .entry(credit.quest)
                .or_default()
                .entry(credit.objective)
                .or_default()
                .insert(credit.placement);
        }
        self.settle(None);
        self.bump_revision();
    }
}
