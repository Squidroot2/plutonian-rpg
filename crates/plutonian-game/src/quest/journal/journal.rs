//! Journal state, settlement, tracking and saves.

use crate::quest::{
    CONTAIN_THE_HUSHCAPS, DefeatRequirement, DefeatWindow, FactCatalog, FactId, LAST_LIGHT,
    OLD_RELAY, QuestAction, QuestCatalog, QuestDefinition, QuestEvent, QuestId, RELIGHT_BEACON,
    predicate,
};
#[cfg(any(test, feature = "test-support"))]
use crate::quest::{
    INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE,
};
use crate::{
    content::{ContentId, ItemKind, LocationId, NpcId, Npcs},
    world::WorldLayout,
};
use bevy::prelude::*;
use plutonian_content::{Condition, Destination, Transition};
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

fn outcome_transition_kind(outcome: &QuestOutcome) -> Option<QuestTransitionKind> {
    match outcome {
        QuestOutcome::Active(_) => None,
        QuestOutcome::Completed => Some(QuestTransitionKind::Completed),
        QuestOutcome::Failed(_) => Some(QuestTransitionKind::Failed),
    }
}

/// Queue a transition for `quest`. If the same quest already has a pending
/// entry (for example, starting and immediately completing within one outcome),
/// update its kind in place so players see only the settled status.
fn queue_transition(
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

    /// Apply a transition from an active objective and return any completion XP.
    pub(super) fn advance(&mut self, quest: &QuestDefinition, transition: &Transition) -> u32 {
        if let QuestOutcome::Active(current) = self.outcome
            && transition.credit
            && !matches!(transition.to, Destination::Fail(_))
        {
            self.credit(current);
        }
        self.crafted = 0;
        self.outcome = match &transition.to {
            Destination::Objective(id) => QuestOutcome::Active(
                quest
                    .objective_index(id)
                    .expect("validated transition target"),
            ),
            Destination::Complete => QuestOutcome::Completed,
            Destination::Fail(reason) => QuestOutcome::Failed(reason.clone()),
        };
        if matches!(self.outcome, QuestOutcome::Completed) {
            quest.completion_xp
        } else {
            0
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

fn saved_event(event: QuestEvent) -> QuestEvent<String> {
    match event {
        QuestEvent::Greeted(npc) => QuestEvent::Greeted(npc.key().to_owned()),
    }
}

fn resolve_event(saved: &QuestEvent<String>, npcs: &Npcs) -> Result<QuestEvent, String> {
    let event = match saved {
        QuestEvent::Greeted(key) => QuestEvent::Greeted(
            NpcId::parse(key).map_err(|error| format!("Greeted NPC {key:?}: {error}"))?,
        ),
    };
    event.validate(npcs)?;
    Ok(event)
}

/// Starting revision for a fresh or restored journal.
/// Tuning detail: consumers compare against a `Local<Option<u64>>` copy,
/// so any starting value behaves (the first comparison always refreshes).
const INITIAL_REVISION: u64 = 0;

/// Most quests that can be tracked at once.
/// Tracking another quest evicts the earliest tracked one.
pub const MAX_TRACKED_QUESTS: usize = 3;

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
    /// Earned defeat credit per authored requirement: (quest, objective)
    /// to the distinct placements credited toward its `Defeated`
    /// condition. Sparse: an entry exists only while it holds credit.
    /// Encounter records own whether the placement currently lives;
    /// this journal owns what the player has earned.
    pub(super) defeat_credit: BTreeMap<QuestId, BTreeMap<String, BTreeSet<ContentId>>>,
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

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct SavedJournal {
    /// Earned defeat credit by quest key, objective ID, and placement key.
    /// Sparse: quests and objectives without credit are absent.
    pub(crate) defeat_credit: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    pub(super) progress: BTreeMap<String, SavedQuest>,
    pub(super) occurred: BTreeSet<QuestAction>,
    pub(super) remembered: BTreeSet<QuestEvent<String>>,
    pub(super) facts: BTreeSet<String>,
    /// Item IDs whose single copy has been issued to the player.
    pub(crate) issued_unique_items: BTreeSet<String>,
    /// Tracked quest IDs in tracking order, oldest first.
    /// An empty list means nothing was tracked at the checkpoint;
    /// restoring it must not auto-track any active quest.
    pub tracked: Vec<String>,
}

/// Defeat credit by quest, objective ID and placement.
pub(super) type DefeatCredit = BTreeMap<QuestId, BTreeMap<String, BTreeSet<ContentId>>>;

/// A saved journal decoded against the catalogs, before any reconstruction.
pub(super) struct ResolvedJournal {
    pub(super) progress: BTreeMap<QuestId, QuestProgress>,
    pub(super) remembered: BTreeSet<QuestEvent>,
    pub(super) facts: BTreeSet<FactId>,
    pub(super) issued_unique_items: BTreeSet<ItemKind>,
    pub(super) tracked: Vec<QuestId>,
    pub(super) defeat_credit: DefeatCredit,
}

impl SavedJournal {
    /// Reject any reference the catalogs cannot resolve,
    /// without building a journal, settling quests or queuing rewards.
    pub(crate) fn check_references(
        &self,
        catalog: &QuestCatalog,
        npcs: &Npcs,
        facts: &FactCatalog,
    ) -> Result<(), String> {
        self.resolve(catalog, npcs, facts).map(|_| ())
    }

    pub(super) fn resolve(
        &self,
        catalog: &QuestCatalog,
        npcs: &Npcs,
        facts: &FactCatalog,
    ) -> Result<ResolvedJournal, String> {
        let remembered = self
            .remembered
            .iter()
            .map(|event| resolve_event(event, npcs))
            .collect::<Result<_, _>>()
            .map_err(|error| format!("Saved quest event: {error}"))?;
        let known_facts = self
            .facts
            .iter()
            .map(|key| {
                let id = FactId::parse(key).map_err(|error| format!("Fact {key:?}: {error}"))?;
                facts.require(id)?;
                Ok::<_, String>(id)
            })
            .collect::<Result<_, _>>()
            .map_err(|error| format!("Saved quest fact: {error}"))?;
        let issued_unique_items = self
            .issued_unique_items
            .iter()
            .map(|key| {
                ItemKind::parse(key).map_err(|error| format!("Saved issued unique item: {error}"))
            })
            .collect::<Result<_, _>>()?;
        let mut progress = BTreeMap::new();
        for (id, saved) in &self.progress {
            let quest = catalog
                .iter()
                .find(|quest| quest.id.key() == id)
                .ok_or_else(|| format!("Unknown saved quest {id}"))?;
            let objective = |name: &str| {
                quest
                    .objective_index(name)
                    .ok_or_else(|| format!("Unknown saved objective {name} in {id}"))
            };
            let outcome = match &saved.outcome {
                SavedOutcome::Active(name) => QuestOutcome::Active(objective(name)?),
                SavedOutcome::Completed => QuestOutcome::Completed,
                SavedOutcome::Failed(reason) => QuestOutcome::Failed(reason.clone()),
            };
            let completed = saved
                .completed
                .iter()
                .map(|name| objective(name))
                .collect::<Result<_, _>>()?;
            if saved.crafted > 0
                && !matches!(outcome, QuestOutcome::Active(index) if quest.objectives[index].craft_goal().is_some())
            {
                return Err(format!(
                    "Quest {id} has craft progress without an active craft goal"
                ));
            }
            progress.insert(
                quest.id,
                QuestProgress {
                    outcome,
                    completed,
                    crafted: saved.crafted,
                },
            );
        }
        let tracked = QuestJournal::validate_saved_tracked(catalog, &progress, &self.tracked)?;
        let mut defeat_credit: DefeatCredit = BTreeMap::new();
        for (quest_key, objectives) in &self.defeat_credit {
            let quest = catalog
                .iter()
                .find(|quest| quest.id.key() == quest_key)
                .ok_or_else(|| format!("Unknown saved quest {quest_key}"))?;
            for (objective_name, credited) in objectives {
                let requirement = catalog
                    .defeat_requirement(quest.id, objective_name)
                    .ok_or_else(|| {
                        format!(
                            "Saved defeat credit for {quest_key} objective {objective_name} \
                                 without a defeat requirement"
                        )
                    })?;
                let mut placements = BTreeSet::new();
                for key in credited {
                    let id = ContentId::parse(key)
                        .map_err(|error| format!("Saved defeat credit: {error}"))?;
                    if !requirement.placements.contains(&id) {
                        return Err(format!(
                            "Saved defeat credit {id} is not a placement of quest {quest_key} \
                             objective {objective_name}"
                        ));
                    }
                    placements.insert(id);
                }
                if !placements.is_empty() {
                    defeat_credit
                        .entry(quest.id)
                        .or_default()
                        .insert(objective_name.clone(), placements);
                }
            }
        }
        Ok(ResolvedJournal {
            progress,
            remembered,
            facts: known_facts,
            issued_unique_items,
            tracked,
            defeat_credit,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn insert_fact_key(&mut self, key: &str) {
        self.facts.insert(key.to_owned());
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn insert_objective_key(&mut self, quest: QuestId, objective: &str) {
        self.progress.insert(
            quest.key().to_owned(),
            SavedQuest {
                outcome: SavedOutcome::Active(objective.to_owned()),
                completed: Vec::new(),
                crafted: 0,
            },
        );
    }
}

impl SavedJournal {
    pub fn has_occurred(&self, action: QuestAction) -> bool {
        self.occurred.contains(&action)
    }

    /// Whether this fact is recorded in the saved journal.
    pub fn has_fact(&self, fact: FactId) -> bool {
        self.facts.contains(fact.key())
    }

    /// Whether this item's single copy has been issued to the player.
    pub(crate) fn has_issued_unique_item(&self, item: ItemKind) -> bool {
        self.issued_unique_items.contains(item.as_str())
    }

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

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(super) struct SavedQuest {
    pub(super) outcome: SavedOutcome,
    pub(super) completed: Vec<String>,
    pub(super) crafted: u32,
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(super) enum SavedOutcome {
    Active(String),
    Completed,
    Failed(String),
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
        journal.settle(Some(Condition::SessionStart));
        journal.clear_pending_transitions();
        journal
    }

    pub fn snapshot(&self) -> SavedJournal {
        SavedJournal {
            defeat_credit: self
                .defeat_credit
                .iter()
                .flat_map(|(quest, objectives)| {
                    objectives
                        .iter()
                        .filter(|(_, credited)| !credited.is_empty())
                        .map(move |(objective, credited)| (quest, objective, credited))
                })
                .fold(
                    BTreeMap::<String, BTreeMap<String, BTreeSet<String>>>::new(),
                    |mut saved, (quest, objective, credited)| {
                        saved.entry(quest.key().to_owned()).or_default().insert(
                            objective.clone(),
                            credited.iter().map(|id| id.as_str().to_owned()).collect(),
                        );
                        saved
                    },
                ),
            progress: self
                .entries()
                .map(|(quest, progress)| {
                    let objective = |index: usize| quest.objectives[index].id.clone();
                    let outcome = match &progress.outcome {
                        QuestOutcome::Active(index) => SavedOutcome::Active(objective(*index)),
                        QuestOutcome::Completed => SavedOutcome::Completed,
                        QuestOutcome::Failed(reason) => SavedOutcome::Failed(reason.clone()),
                    };
                    let completed = progress.completed.iter().copied().map(objective).collect();
                    (
                        quest.id.key().to_owned(),
                        SavedQuest {
                            outcome,
                            completed,
                            crafted: progress.crafted,
                        },
                    )
                })
                .collect(),
            occurred: self.occurred.clone(),
            remembered: self
                .remembered
                .iter()
                .map(|&event| saved_event(event))
                .collect(),
            facts: self
                .facts
                .iter()
                .map(|fact| fact.key().to_owned())
                .collect(),
            issued_unique_items: self
                .issued_unique_items
                .iter()
                .map(|item| item.as_str().to_owned())
                .collect(),
            tracked: self.tracked.iter().map(|id| id.key().to_owned()).collect(),
        }
    }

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

    pub fn from_snapshot(
        catalog: QuestCatalog,
        layout: WorldLayout,
        snapshot: &SavedJournal,
        npcs: &Npcs,
        facts: &FactCatalog,
    ) -> Result<Self, String> {
        let ResolvedJournal {
            progress,
            remembered,
            facts: known_facts,
            issued_unique_items,
            tracked,
            defeat_credit,
        } = snapshot.resolve(&catalog, npcs, facts)?;
        let mut journal = Self {
            catalog,
            layout,
            progress,
            occurred: snapshot.occurred.clone(),
            remembered,
            facts: known_facts,
            issued_unique_items,
            dead_npcs: BTreeSet::new(),
            pending_completion_xp: 0,
            defeat_credit,
            tracked,
            // The restore-time record below settles with auto-tracking
            // off, so a quest it starts is not tracked and cannot evict
            // a restored choice. Settling still drops saved entries the
            // record itself terminalizes.
            auto_track: false,
            ..default()
        };
        if journal.has_occurred(QuestAction::ReturnedThroughRelayHatch) {
            journal.offer_cavern_report();
        }
        // The auto-tracking preference is runtime state, not save data:
        // a restored journal starts from the default until the player's
        // current setting is applied by the caller.
        journal.auto_track = true;
        // The single INITIAL_REVISION assignment, after the restore-time
        // record above may have bumped it: loading refreshes journal-driven
        // UI through state changes, so a restored journal starts initial.
        journal.revision = INITIAL_REVISION;
        journal.clear_pending_transitions();
        Ok(journal)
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

    /// Record a confirmed defeat of the placed encounter `placement`
    /// against every authored defeat requirement naming it. Each
    /// requirement earns its own credit, so two quests can credit the
    /// same defeat independently, while a renewed placement defeated
    /// again still counts once per requirement and an identical enemy
    /// at another placement never counts. The requirement's window
    /// decides whether the defeat qualifies now: `Always` counts even
    /// before its quest starts, `FromQuestStart` counts only once the
    /// quest is active, and `CurrentObjective` counts only while its
    /// objective is current. Terminal quests earn no further credit.
    pub fn record_defeat(&mut self, placement: ContentId) {
        let mut changed = false;
        for (quest, objective) in self.eligible_defeat_requirements(placement) {
            if self
                .defeat_credit
                .entry(quest)
                .or_default()
                .entry(objective)
                .or_default()
                .insert(placement)
            {
                changed = true;
            }
        }
        if changed {
            self.settle(None);
            self.bump_revision();
        }
    }

    /// The requirements a defeat of `placement` qualifies for right now,
    /// by window and quest state. Terminal quests qualify for nothing.
    pub(super) fn eligible_defeat_requirements(
        &self,
        placement: ContentId,
    ) -> Vec<(QuestId, String)> {
        let mut eligible = Vec::new();
        for quest in self.catalog.iter() {
            if quest.outpost_only && self.layout != WorldLayout::Campaign {
                continue;
            }
            let (active, current) = match self
                .progress
                .get(&quest.id)
                .map(|progress| &progress.outcome)
            {
                Some(QuestOutcome::Active(index)) => (true, Some(*index)),
                Some(QuestOutcome::Completed | QuestOutcome::Failed(_)) => continue,
                None => (false, None),
            };
            for (index, objective) in quest.objectives.iter().enumerate() {
                let Some((placements, _, window)) = objective.defeat_requirement_ref() else {
                    continue;
                };
                if !placements.contains(&placement) {
                    continue;
                }
                let qualifies = match window {
                    DefeatWindow::Always => true,
                    DefeatWindow::FromQuestStart => active,
                    DefeatWindow::CurrentObjective => current == Some(index),
                };
                if qualifies {
                    eligible.push((quest.id, objective.id.clone()));
                }
            }
        }
        eligible
    }

    /// The defeat progress of one objective: distinct credited
    /// placements and the authored threshold, for journal counters.
    pub fn defeat_progress(&self, quest: QuestId, objective: &str) -> Option<(usize, u32)> {
        let (placements, threshold, _) = self.catalog.defeat_requirement_ref(quest, objective)?;
        let credited = self
            .defeat_credit
            .get(&quest)
            .and_then(|objectives| objectives.get(objective));
        let count = credited.map_or(0, |credited| {
            placements
                .iter()
                .filter(|placement| credited.contains(placement))
                .count()
        });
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

    /// Whether a defeat of this placement would earn new credit now.
    /// Callers check before crediting so unchanged frames never take
    /// mutable journal access.
    pub(crate) fn can_earn_defeat_credit(&self, placement: ContentId) -> bool {
        self.eligible_defeat_requirements(placement)
            .iter()
            .any(|(quest, objective)| {
                !self
                    .defeat_credit
                    .get(quest)
                    .and_then(|objectives| objectives.get(objective.as_str()))
                    .is_some_and(|credited| credited.contains(&placement))
            })
    }

    /// Reconcile `Always`-window requirements with the persistent
    /// encounter facts of a restored session: the resident corpses, the
    /// absent-Area records, and the checkpoint's encounter records.
    /// Eligibility is per requirement, so history a settled journal
    /// already credits is untouched and `FromQuestStart` requirements
    /// never gain retroactive credit from records alone.
    pub(crate) fn sync_defeat_history(&mut self, defeated: &BTreeSet<ContentId>) {
        let mut changed = false;
        for quest in self.catalog.iter() {
            if quest.outpost_only && self.layout != WorldLayout::Campaign {
                continue;
            }
            if matches!(
                self.progress
                    .get(&quest.id)
                    .map(|progress| &progress.outcome),
                Some(QuestOutcome::Completed | QuestOutcome::Failed(_))
            ) {
                continue;
            }
            for objective in &quest.objectives {
                let Some((placements, _, window)) = objective.defeat_requirement_ref() else {
                    continue;
                };
                if window != DefeatWindow::Always {
                    continue;
                }
                for placement in placements {
                    if defeated.contains(placement)
                        && self
                            .defeat_credit
                            .entry(quest.id)
                            .or_default()
                            .entry(objective.id.clone())
                            .or_default()
                            .insert(*placement)
                    {
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.settle(None);
            self.bump_revision();
        }
    }

    /// A `CurrentObjective` requirement starts over when its objective
    /// is entered; other windows keep the credit they earned.
    pub(super) fn reset_fresh_defeat(
        credit: &mut BTreeMap<QuestId, BTreeMap<String, BTreeSet<ContentId>>>,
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

    pub(super) fn condition_holds(
        &self,
        quest: &QuestDefinition,
        objective_index: usize,
        condition: &Condition,
    ) -> bool {
        match condition {
            Condition::Defeated { .. } => {
                self.defeat_satisfied(quest.id, &quest.objectives[objective_index].id)
            }
            _ => self.persistent(condition),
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

    /// Drain XP from new completions. Checkpoints store the resulting player XP.
    pub fn take_completion_xp(&mut self) -> u64 {
        std::mem::take(&mut self.pending_completion_xp)
    }

    /// XP queued by new completions that the experience system has not awarded yet.
    pub fn pending_completion_xp(&self) -> u64 {
        self.pending_completion_xp
    }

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

    /// Record an NPC death and fail any active quests that depend on them.
    /// Returns `true` when a critical quest's thread was broken and the doom notice should fire.
    pub(crate) fn record_npc_death(&mut self, npc: NpcId, name: &str) -> bool {
        if !self.dead_npcs.insert(npc) {
            return false;
        }
        let reason = format!("{name} died.");
        let mut doom = false;
        for quest in self.catalog.iter() {
            if !quest.depends_on_npc(npc) {
                continue;
            }
            match self.progress.get_mut(&quest.id) {
                Some(progress) if matches!(progress.outcome, QuestOutcome::Active(_)) => {
                    progress.fail(&reason);
                    queue_transition(
                        &mut self.pending_transitions,
                        quest,
                        QuestTransitionKind::Failed,
                    );
                    if quest.critical {
                        doom = true;
                    }
                }
                None => {
                    if quest.critical {
                        doom = true;
                    }
                }
                Some(_) => {}
            }
        }
        // Settle even when no dependent quest failed: a quest waiting
        // on a death predicate advances at the death, not at the next
        // unrelated trigger.
        self.settle(None);
        // The new dead NPC can hide unstarted quests even when none failed.
        self.bump_revision();
        doom
    }

    /// Whether the mirrored guard-hostility flag currently stands.
    pub fn guard_hostile(&self) -> bool {
        self.guard_hostile
    }

    /// Mirror the shared guard alarm into the journal.
    ///
    /// Raising the alarm fails every active quest that declares a
    /// guard-hostility policy at once, with its authored reason
    /// recorded in the journal, removes it from tracking, and pays
    /// no completion XP; completed quests and quests without the
    /// declaration are untouched, and no doom notice fires. The
    /// same call restores the flag from a checkpoint's saved world
    /// state, so a hostile checkpoint keeps declared quests
    /// unofferable and a friendly checkpoint restored in its place
    /// starts from a friendly journal. Clearing the flag restores
    /// start eligibility for untaken quests but never resurrects a
    /// failed one: rollback replaces the whole journal with the
    /// checkpoint's own.
    pub fn sync_guard_hostility(&mut self, hostile: bool) {
        if self.guard_hostile == hostile {
            return;
        }
        self.guard_hostile = hostile;
        let mut failed = false;
        if hostile {
            failed = self.fail_active_declared_quests();
        }
        if failed {
            self.settle(None);
        }
        if !hostile {
            // Clearing the alarm restores start eligibility at once:
            // settle so any quest whose start was recorded while
            // hostile (or that simply becomes eligible now) starts
            // without waiting for an unrelated trigger. Failed
            // quests stay failed; settle never resurrects them.
            self.settle(None);
        }
        self.bump_revision();
    }

    /// Fail every active quest declaring a guard-hostility policy with
    /// its authored reason. Returns whether any quest failed.
    /// `catalog` and `progress` are separate fields, so the declared
    /// reasons borrow straight from the catalog while progress entries
    /// are failed in place.
    pub(super) fn fail_active_declared_quests(&mut self) -> bool {
        let mut failed = false;
        for quest in self.catalog.iter() {
            let Some(reason) = quest.guard_hostility.as_deref() else {
                continue;
            };
            if let Some(progress) = self.progress.get_mut(&quest.id)
                && matches!(progress.outcome, QuestOutcome::Active(_))
            {
                progress.fail(reason);
                queue_transition(
                    &mut self.pending_transitions,
                    quest,
                    QuestTransitionKind::Failed,
                );
                failed = true;
            }
        }
        failed
    }

    /// Seed a restored journal's checkpoint hostility and deaths
    /// together, settling only once both are recorded.
    ///
    /// Seeding either alone settles: hostility first could start a
    /// quest whose dependency is already dead in the checkpoint, and
    /// deaths first could start a hostility-declaring quest from its
    /// saved acceptance fact only for the restored alarm to fail it.
    /// With both recorded before the single settle, neither hazard
    /// exists, and a hostile checkpoint still fails any declared
    /// quest the save holds active.
    pub(crate) fn seed_hostility_and_dead_npcs(
        &mut self,
        hostile: bool,
        dead: impl IntoIterator<Item = NpcId>,
    ) {
        self.guard_hostile = hostile;
        let mut changed = false;
        for npc in dead {
            changed |= self.dead_npcs.insert(npc);
        }
        if hostile {
            changed |= self.fail_active_declared_quests();
        }
        if changed {
            self.settle(None);
            self.bump_revision();
        }
    }

    /// Record NPCs that are already dead when restoring a saved session without firing doom notices.
    pub(crate) fn sync_dead_npcs(&mut self, dead: impl IntoIterator<Item = NpcId>) {
        let mut changed = false;
        for npc in dead {
            changed |= self.dead_npcs.insert(npc);
        }
        if changed {
            // As in `record_npc_death`, a newly recorded death settles
            // quests waiting on a death predicate at once.
            self.settle(None);
            self.bump_revision();
        }
    }

    /// Mirror the discovery owner's discovered Locations into the
    /// journal. Newly mirrored discoveries settle at once, so
    /// earlier discoveries advance quests on load — including
    /// quests introduced after the discovery — exactly once, with
    /// no repeated completion XP or notices for settled progress.
    /// Non-Campaign layouts record no discoveries, as before.
    pub fn sync_discovered_locations(&mut self, discovered: impl IntoIterator<Item = LocationId>) {
        if self.layout != WorldLayout::Campaign {
            return;
        }
        let mut changed = false;
        for location in discovered {
            changed |= self.discovered_locations.insert(location);
        }
        if changed {
            self.settle(None);
            self.bump_revision();
        }
    }

    pub fn record(&mut self, action: QuestAction) {
        let new_history = self.occurred.insert(action);
        self.apply_trigger(Condition::Action(action), new_history);
    }

    /// Record a confirmed event, even if its subject is already remembered.
    pub fn record_event(&mut self, event: QuestEvent) {
        let new_history = self.remembered.insert(event);
        self.apply_trigger(Condition::Event(event), new_history);
    }

    /// Remember a fact from outside the crate, refusing one `facts` does not
    /// declare: a journal holding it could be saved but never loaded.
    pub fn record_declared_fact(
        &mut self,
        facts: &FactCatalog,
        fact: FactId,
    ) -> Result<(), String> {
        facts.require(fact)?;
        self.record_fact(fact);
        Ok(())
    }

    /// Remember a declared fact. Quests waiting on it settle at once.
    pub(crate) fn record_fact(&mut self, fact: FactId) {
        if self.facts.insert(fact) {
            self.settle(None);
            self.bump_revision();
        }
    }

    /// Record a fresh consumption of an edible item. The food owner
    /// calls this only after eating succeeds; nothing is remembered,
    /// so eating before an objective, a refused attempt, and
    /// reloading never advance a quest waiting on `Ate`.
    pub(crate) fn record_consumption(&mut self, item: ItemKind) {
        self.apply_trigger(Condition::Ate(item), false);
    }

    /// Record studying a manual for `power`. Nothing is remembered;
    /// early credit when a Power is already known uses a dialogue fact.
    pub(crate) fn record_learned_power(&mut self, power: ContentId) {
        self.apply_trigger(Condition::LearnedPower(power), false);
    }

    /// Record a completed player cast of `power`. Nothing is remembered,
    /// so casting before the practice objective does not pre-credit it.
    pub(crate) fn record_cast_power(&mut self, power: ContentId) {
        self.apply_trigger(Condition::CastPower(power), false);
    }

    pub(super) fn apply_trigger(&mut self, condition: Condition, mut changed: bool) {
        let mut entered = Vec::new();
        for quest in self.catalog.iter() {
            let Some(progress) = self.progress.get_mut(&quest.id) else {
                continue;
            };
            let QuestOutcome::Active(index) = progress.outcome else {
                continue;
            };
            if let Condition::Action(action) = condition
                && let Some(interrupt) = quest
                    .interrupts
                    .iter()
                    .find(|interrupt| interrupt.on == action)
            {
                progress.fail(&interrupt.reason);
                queue_transition(
                    &mut self.pending_transitions,
                    quest,
                    QuestTransitionKind::Failed,
                );
                changed = true;
            } else if let Some(transition) = quest.objectives[index]
                .transitions
                .iter()
                .find(|transition| transition.when == condition)
            {
                self.pending_completion_xp += u64::from(progress.advance(quest, transition));
                if let Some(kind) = outcome_transition_kind(&progress.outcome) {
                    queue_transition(&mut self.pending_transitions, quest, kind);
                }
                if let QuestOutcome::Active(entered_index) = progress.outcome {
                    entered.push((quest.id, entered_index));
                }
                changed = true;
            }
        }
        for (id, objective_index) in entered {
            if let Some(quest) = self.catalog.get(id) {
                Self::reset_fresh_defeat(&mut self.defeat_credit, quest, objective_index);
            }
        }
        changed |= self.settle(Some(condition));
        if changed {
            self.bump_revision();
        }
    }

    /// Credit crafted output toward active craft objectives.
    pub(in crate::quest) fn record_craft(&mut self, item: ItemKind, quantity: u32) {
        let mut advanced = false;
        let mut changed = false;
        let mut entered = Vec::new();
        for quest in self.catalog.iter() {
            let Some(progress) = self.progress.get_mut(&quest.id) else {
                continue;
            };
            let QuestOutcome::Active(index) = progress.outcome else {
                continue;
            };
            let Some((goal_item, goal_quantity, transition)) =
                quest.objectives[index].craft_transition()
            else {
                continue;
            };
            if goal_item == item {
                let crafted_before = progress.crafted;
                progress.crafted = progress.crafted.saturating_add(quantity);
                changed |= progress.crafted != crafted_before;
                if progress.crafted >= goal_quantity {
                    self.pending_completion_xp += u64::from(progress.advance(quest, transition));
                    if let Some(kind) = outcome_transition_kind(&progress.outcome) {
                        queue_transition(&mut self.pending_transitions, quest, kind);
                    }
                    if let QuestOutcome::Active(entered_index) = progress.outcome {
                        entered.push((quest.id, entered_index));
                    }
                    advanced = true;
                    changed = true;
                }
            }
        }
        for (id, objective_index) in entered {
            if let Some(quest) = self.catalog.get(id) {
                Self::reset_fresh_defeat(&mut self.defeat_credit, quest, objective_index);
            }
        }
        if advanced {
            changed |= self.settle(None);
        }
        if changed {
            self.bump_revision();
        }
    }

    pub(super) fn persistent(&self, condition: &Condition) -> bool {
        condition
            .with_predicate(|predicate| predicate::holds(predicate, self))
            .unwrap_or(false)
    }

    // Resolve persistent conditions against a snapshot each pass so a catalog's
    // file order does not change which edge wins.
    // Returns whether any quest started, was credited, advanced, or
    // changed tracking. Tracking settles after progression, so transient
    // starts that resolve within this call are never tracked.
    pub(super) fn settle(&mut self, trigger: Option<Condition>) -> bool {
        let started_before: BTreeSet<QuestId> = self.progress.keys().copied().collect();
        let mut changed = false;
        loop {
            let mut starts = Vec::new();
            let mut credits = Vec::new();
            let mut advances = Vec::new();
            for quest in self.catalog.iter() {
                if quest.outpost_only && self.layout != WorldLayout::Campaign {
                    continue;
                }
                match self.progress.get(&quest.id) {
                    None if self.meets_start_prerequisites(quest)
                        && quest.starts_when.iter().any(|rule| {
                            Some(rule) == trigger.as_ref() || self.persistent(rule)
                        }) =>
                    {
                        starts.push(quest)
                    }
                    Some(progress) => {
                        let QuestOutcome::Active(index) = progress.outcome else {
                            continue;
                        };
                        for (objective_index, objective) in quest.objectives.iter().enumerate() {
                            if !progress.completed.contains(&objective_index)
                                && objective.transitions.iter().any(|transition| {
                                    transition.credit_early
                                        && self.condition_holds(
                                            quest,
                                            objective_index,
                                            &transition.when,
                                        )
                                })
                            {
                                credits.push((quest.id, objective_index));
                            }
                        }
                        if let Some(transition) = quest.objectives[index]
                            .transitions
                            .iter()
                            .find(|transition| self.condition_holds(quest, index, &transition.when))
                        {
                            advances.push((quest, transition));
                        }
                    }
                    _ => {}
                }
            }
            for (id, objective) in credits {
                self.progress
                    .get_mut(&id)
                    .expect("active quest")
                    .credit(objective);
                changed = true;
            }
            if starts.is_empty() && advances.is_empty() {
                break;
            }
            let mut entered = Vec::new();
            for quest in starts {
                changed = true;
                let first = quest
                    .objective_index(&quest.first_objective)
                    .expect("validated first objective");
                entered.push((quest, first));
                self.progress.insert(
                    quest.id,
                    QuestProgress {
                        outcome: QuestOutcome::Active(first),
                        completed: Vec::new(),
                        crafted: 0,
                    },
                );
                queue_transition(
                    &mut self.pending_transitions,
                    quest,
                    QuestTransitionKind::Started,
                );
            }
            for (quest, transition) in advances {
                changed = true;
                let earned = {
                    let progress = self.progress.get_mut(&quest.id).expect("active quest");
                    let earned = progress.advance(quest, transition);
                    if let Some(kind) = outcome_transition_kind(&progress.outcome) {
                        queue_transition(&mut self.pending_transitions, quest, kind);
                    }
                    if let QuestOutcome::Active(entered_index) = progress.outcome {
                        entered.push((quest, entered_index));
                    }
                    earned
                };
                self.pending_completion_xp += u64::from(earned);
            }
            for (quest, objective_index) in entered {
                Self::reset_fresh_defeat(&mut self.defeat_credit, quest, objective_index);
            }
        }
        changed |= self.sync_tracking(&started_before);
        changed
    }
}
