//! Journal state and reads.

use super::defeat::DefeatCredit;
use super::progression::FreshInput;
use super::transitions::QuestTransition;
use crate::quest::{
    CONTAIN_THE_HUSHCAPS, FactId, LAST_LIGHT, OLD_RELAY, QuestAction, QuestCatalog,
    QuestDefinition, QuestEvent, QuestId, RELIGHT_BEACON,
};
#[cfg(any(test, feature = "test-support"))]
use crate::quest::{
    INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE,
};
use crate::{
    content::{ItemKind, LocationId, NpcId},
    world::WorldLayout,
};
use bevy::prelude::*;
use plutonian_content::Condition;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestOutcome {
    Active(usize),
    Completed,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum QuestStatus {
    Active,
    Completed,
    Failed,
}

#[derive(Clone)]
pub struct QuestProgress {
    pub outcome: QuestOutcome,
    pub completed: Vec<usize>,
    pub crafted: u32,
}

impl QuestProgress {
    pub fn status(&self) -> QuestStatus {
        match self.outcome {
            QuestOutcome::Active(_) => QuestStatus::Active,
            QuestOutcome::Completed => QuestStatus::Completed,
            QuestOutcome::Failed(_) => QuestStatus::Failed,
        }
    }

    pub(super) fn credit(&mut self, objective: usize) {
        if !self.completed.contains(&objective) {
            self.completed.push(objective);
        }
    }

    pub(super) fn fail(&mut self, reason: &str) {
        self.crafted = 0;
        self.outcome = QuestOutcome::Failed(reason.into());
    }
}

/// Starting revision for a fresh or restored journal.
/// Tuning detail: consumers compare against a `Local<Option<u64>>` copy,
/// so any starting value behaves (the first comparison always refreshes).
pub(super) const INITIAL_REVISION: u64 = 0;

#[derive(Resource, Clone)]
pub struct QuestJournal {
    pub(super) catalog: QuestCatalog,
    pub(super) layout: WorldLayout,
    pub(super) progress: BTreeMap<QuestId, QuestProgress>,
    pub(super) occurred: BTreeSet<QuestAction>,
    pub(super) remembered: BTreeSet<QuestEvent>,
    pub(super) facts: BTreeSet<FactId>,
    /// Unique items whose single copy gameplay has transferred to
    /// the player exactly once (see `initial_holder` in the item
    /// catalog). Issuance is distinct from currently holding the
    /// item: checkpoints carry both, and restoring brings back
    /// exactly the issued set and the player's inventory together.
    pub(super) issued_unique_items: BTreeSet<ItemKind>,
    pub(super) dead_npcs: BTreeSet<NpcId>,
    /// Discovered Locations mirrored from the location discovery
    /// owner (`DiscoveredLocations`). Runtime-only on purpose:
    /// checkpoints carry the discovered set beside the journal, and
    /// restoring re-derives this mirror from it (see
    /// [`Self::sync_discovered_locations`]) instead of saving a
    /// second copy.
    pub(super) discovered_locations: BTreeSet<LocationId>,
    /// Whether the outpost guards currently stand hostile, mirrored from
    /// the outpost's alarm in [`Hostility`]. Runtime-only on purpose:
    /// checkpoints carry the flag in the saved world state beside the
    /// journal, and restoring re-derives this mirror from it (see
    /// [`Self::sync_guard_hostility`]) instead of saving a second copy.
    pub(super) guard_hostile: bool,
    pub(super) pending_completion_xp: u64,
    /// Transient status transitions queued for [`emit_quest_transitions`],
    /// never serialized. Initial `SessionStart` and load-time reconciliations
    /// clear this queue so players only see transitions triggered in play.
    pub(super) pending_transitions: Vec<QuestTransition>,
    /// Earned defeat credit, mutated through [`super::defeat`].
    /// Encounter records own whether a placement currently lives;
    /// this journal owns what the player has earned.
    pub(super) defeat_credit: DefeatCredit,
    /// Tracked quest IDs in tracking order, oldest first.
    /// Each entry was active when tracked; terminal quests are removed
    /// as actions settle. Bed checkpoints persist this list, and
    /// restoring a checkpoint brings back exactly these choices.
    pub(super) tracked: Vec<QuestId>,
    /// Whether newly started quests join `tracked` automatically.
    /// A runtime preference only; changing it never rewrites
    /// the current tracked list.
    pub(super) auto_track: bool,
    /// Transient runtime counter, never serialized.
    /// Bumped by the mutators only when journal progress actually changes,
    /// so UI gates can compare it against a `Local` copy
    /// instead of Bevy change ticks.
    pub(super) revision: u64,
}

impl Default for QuestJournal {
    fn default() -> Self {
        Self {
            catalog: QuestCatalog::default(),
            layout: WorldLayout::default(),
            progress: BTreeMap::new(),
            occurred: BTreeSet::new(),
            remembered: BTreeSet::new(),
            facts: BTreeSet::new(),
            issued_unique_items: BTreeSet::new(),
            dead_npcs: BTreeSet::new(),
            discovered_locations: BTreeSet::new(),
            guard_hostile: false,
            pending_completion_xp: 0,
            pending_transitions: Vec::new(),
            defeat_credit: BTreeMap::new(),
            tracked: Vec::new(),
            auto_track: true,
            revision: INITIAL_REVISION,
        }
    }
}

impl QuestJournal {
    /// Create a fresh journal, honoring the auto-tracking preference
    /// before SessionStart quests settle into the tracked list.
    pub fn new_with_auto_track(
        catalog: QuestCatalog,
        layout: WorldLayout,
        auto_track: bool,
    ) -> Self {
        let mut journal = Self {
            catalog,
            layout,
            auto_track,
            revision: INITIAL_REVISION,
            ..default()
        };
        journal.settle(Some(FreshInput::SessionStart));
        journal.clear_pending_transitions();
        journal
    }

    pub fn entries(&self) -> impl Iterator<Item = (&QuestDefinition, &QuestProgress)> {
        self.catalog.iter().filter_map(|quest| {
            self.progress
                .get(&quest.id)
                .map(|progress| (quest, progress))
        })
    }

    pub fn status(&self, id: QuestId) -> Option<QuestStatus> {
        self.progress.get(&id).map(QuestProgress::status)
    }

    /// The ID of the quest's current objective, when it is active.
    pub fn current_objective(&self, id: QuestId) -> Option<&str> {
        self.entries().find(|(quest, _)| quest.id == id).and_then(
            |(quest, progress)| match progress.outcome {
                QuestOutcome::Active(index) => Some(quest.objectives[index].id.as_str()),
                QuestOutcome::Completed | QuestOutcome::Failed(_) => None,
            },
        )
    }

    pub fn is_complete(&self, id: QuestId) -> bool {
        self.status(id) == Some(QuestStatus::Completed)
    }

    /// The authored completion reward for a quest, used by gameplay checks.
    pub fn completion_reward(&self, id: QuestId) -> Option<u64> {
        self.catalog.completion_xp(id).map(u64::from)
    }

    pub fn beacon_powered(&self) -> bool {
        self.is_complete(LAST_LIGHT) || self.is_complete(RELIGHT_BEACON)
    }

    pub fn offer_cavern_report(&mut self) {
        if self.beacon_powered()
            && self.is_complete(OLD_RELAY)
            && self.status(CONTAIN_THE_HUSHCAPS).is_none()
        {
            self.record(QuestAction::ReturnedThroughRelayHatch);
        }
    }

    pub fn expects(&self, action: QuestAction) -> bool {
        self.expects_condition(Condition::Action(action))
    }

    pub fn expects_event(&self, event: QuestEvent) -> bool {
        self.expects_condition(Condition::Event(event))
    }

    pub(super) fn expects_condition(&self, condition: Condition) -> bool {
        self.entries().any(|(quest, progress)| {
            matches!(progress.outcome, QuestOutcome::Active(index) if quest.objectives[index]
                .transitions.iter().any(|transition| transition.when == condition))
        })
    }

    /// Whether some active quest's current objective advances once `fact` is recorded.
    pub fn expects_fact(&self, fact: FactId) -> bool {
        self.entries().any(|(quest, progress)| {
            matches!(progress.outcome, QuestOutcome::Active(index) if quest.objectives[index]
                .transitions.iter().any(|transition| transition.when.is_fact(fact)))
        })
    }

    pub fn can_start(&self, id: QuestId, action: QuestAction) -> bool {
        self.could_start(id, |rule| *rule == Condition::Action(action))
    }

    /// Whether the quest has not started and recording `fact` would start it now.
    pub fn can_start_on_fact(&self, id: QuestId, fact: FactId) -> bool {
        self.could_start(id, |rule| rule.is_fact(fact))
    }

    pub(super) fn could_start(&self, id: QuestId, triggers: impl Fn(&Condition) -> bool) -> bool {
        !self.progress.contains_key(&id)
            && self.catalog.iter().any(|quest| {
                quest.id == id
                    && (!quest.outpost_only || self.layout == WorldLayout::Campaign)
                    && self.meets_start_prerequisites(quest)
                    && quest.starts_when.iter().any(&triggers)
            })
    }

    pub(super) fn meets_start_prerequisites(&self, quest: &QuestDefinition) -> bool {
        (!quest.requires_beacon || self.beacon_powered())
            && !quest.has_dead_dependency(&self.dead_npcs)
            // A quest declaring guard hostility cannot start while
            // the alarm stands; clearing it restores eligibility.
            && (quest.guard_hostility.is_none() || !self.guard_hostile)
    }

    pub fn has_occurred(&self, action: QuestAction) -> bool {
        self.occurred.contains(&action)
    }

    pub fn remembers(&self, event: QuestEvent) -> bool {
        self.remembered.contains(&event)
    }

    pub fn has_fact(&self, fact: FactId) -> bool {
        self.facts.contains(&fact)
    }

    /// Whether this unique item's single copy has been issued to
    /// the player by the transfer operation. Distinct from the
    /// player currently holding it: issuance is the one-time
    /// handover record, holding is where the copy sits now.
    pub fn is_unique_item_issued(&self, item: ItemKind) -> bool {
        self.issued_unique_items.contains(&item)
    }

    /// Record that this unique item's single copy has now been
    /// issued to the player. Callers are the transfer operation,
    /// which has already moved the copy; recording again changes
    /// nothing. Crate-private so production callers outside
    /// gameplay stay on the checked transfer path.
    pub(crate) fn record_unique_item_issued(&mut self, item: ItemKind) {
        if self.issued_unique_items.insert(item) {
            self.bump_revision();
        }
    }

    /// Test-support staging only: record issuance for a fixture
    /// that has already placed the copy by hand.
    #[cfg(any(test, feature = "test-support"))]
    pub fn stage_unique_item_issued(&mut self, item: ItemKind) {
        self.record_unique_item_issued(item);
    }

    /// Whether this NPC's death is recorded, from live reactions or a
    /// restored checkpoint. Gameplay gates that must never direct the
    /// player to a dead NPC read this instead of trusting quest state,
    /// which settles from the same deaths a frame later.
    pub fn is_npc_dead(&self, npc: NpcId) -> bool {
        self.dead_npcs.contains(&npc)
    }

    /// Whether this Location's discovery is mirrored into the
    /// journal, from live discovery or a restored checkpoint.
    pub fn is_location_discovered(&self, location: LocationId) -> bool {
        self.discovered_locations.contains(&location)
    }

    /// Stage a completed *Something in the Stores* hand-in for
    /// fixtures that need the inn bed open. The hunt itself is
    /// covered elsewhere; this accepts, defeats every named placement,
    /// and reports, in order.
    #[cfg(any(test, feature = "test-support"))]
    pub fn complete_inn_infestation(&mut self) {
        self.record_fact(FactId::new("asked_about_infestation"));
        self.record_fact(FactId::new("accepted_inn_infestation"));
        for objective in [
            INN_INFESTATION_STOREROOM_OBJECTIVE,
            INN_INFESTATION_CELLAR_OBJECTIVE,
        ] {
            let placements = self
                .catalog
                .defeat_requirement(INN_INFESTATION, objective)
                .expect("inn defeat requirement")
                .placements;
            for placement in placements {
                self.record_defeat(placement);
            }
        }
        self.record_fact(FactId::new("reported_inn_infestation"));
        assert!(
            self.is_complete(INN_INFESTATION),
            "the staged hand-in completes the infestation quest"
        );
    }

    /// Monotonic counter bumped when journal progress changes.
    /// Consumers compare it against a `Local` copy to gate refreshes;
    /// `take_completion_xp` deliberately never bumps it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Drain XP from new completions. Checkpoints store the resulting player XP.
    pub fn take_completion_xp(&mut self) -> u64 {
        std::mem::take(&mut self.pending_completion_xp)
    }

    /// XP queued by new completions that the experience system has not awarded yet.
    pub fn pending_completion_xp(&self) -> u64 {
        self.pending_completion_xp
    }

    /// Whether the mirrored guard-hostility flag currently stands.
    pub fn guard_hostile(&self) -> bool {
        self.guard_hostile
    }
}
