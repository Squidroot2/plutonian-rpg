pub use plutonian_content::{
    AUDITOR_MEETING, CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
    DefeatRequirement, DefeatWindow, FIND_YOUR_FOOTING, FactCatalog, FactId, INN_DEBRIEF,
    INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE,
    LAST_LIGHT, OLD_RELAY, Objective, QuestAction, QuestCatalog, QuestDefinition, QuestEvent,
    QuestId, QuestPredicate, RELIGHT_BEACON, REST_BEFORE_THE_RELAY,
    REST_BEFORE_THE_RELAY_OBJECTIVE, SPOKE_TO_AUDITOR, TALKED_TO_NEMI, WORM_NEST,
};
#[cfg(any(test, feature = "test-support"))]
pub use plutonian_content::{
    GREET_THE_CARAVAN, LEARN_TO_COOK, SECOND_LIGHT, TOVANS_CRAFTING, TOVANS_MYCELIUM,
    WAYSTONE_REPAIR,
};

use crate::{
    GameState,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health},
    content::composition::register_modular,
    content::{ContentId, ItemKind, LocationId, NpcId, Npcs, Placements},
    crafting::Crafted,
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    inventory::PowerLearned,
    powers::PowerCast,
    save::RunSave,
    world::{SessionEntity, WorldLayout},
};
use bevy::prelude::*;
use plutonian_content::{Condition, Destination, Transition};
use std::collections::{BTreeMap, BTreeSet};

pub struct QuestPlugin;

/// Whether newly started quests join the tracked list automatically.
/// Loading reads it before a fresh journal is created; toggling it in
/// play reaches the live journal through the settings UI.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct AutoTrackNewQuests(pub bool);

#[cfg(any(test, feature = "test-support"))]
pub const MYCELIUM_GOAL: u32 = 5;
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

/// System set that drains pending [`QuestTransition`] entries from
/// [`QuestJournal`] into Bevy messages during `GameState::Playing`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuestTransitionSystems;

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
    fn advance(&mut self, quest: &QuestDefinition, transition: &Transition) -> u32 {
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

    fn credit(&mut self, objective: usize) {
        if !self.completed.contains(&objective) {
            self.completed.push(objective);
        }
    }

    fn fail(&mut self, reason: &str) {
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
    catalog: QuestCatalog,
    layout: WorldLayout,
    progress: BTreeMap<QuestId, QuestProgress>,
    occurred: BTreeSet<QuestAction>,
    remembered: BTreeSet<QuestEvent>,
    facts: BTreeSet<FactId>,
    /// Unique items whose single copy gameplay has transferred to
    /// the player exactly once (see `initial_holder` in the item
    /// catalog). Issuance is distinct from currently holding the
    /// item: checkpoints carry both, and restoring brings back
    /// exactly the issued set and the player's inventory together.
    issued_unique_items: BTreeSet<ItemKind>,
    dead_npcs: BTreeSet<NpcId>,
    /// Discovered Locations mirrored from the location discovery
    /// owner (`DiscoveredLocations`). Runtime-only on purpose:
    /// checkpoints carry the discovered set beside the journal, and
    /// restoring re-derives this mirror from it (see
    /// [`Self::sync_discovered_locations`]) instead of saving a
    /// second copy.
    discovered_locations: BTreeSet<LocationId>,
    /// Whether the outpost guards currently stand hostile, mirrored from
    /// the outpost's alarm in [`Hostility`]. Runtime-only on purpose:
    /// checkpoints carry the flag in the saved world state beside the
    /// journal, and restoring re-derives this mirror from it (see
    /// [`Self::sync_guard_hostility`]) instead of saving a second copy.
    guard_hostile: bool,
    pending_completion_xp: u64,
    /// Transient status transitions queued for [`emit_quest_transitions`],
    /// never serialized. Initial `SessionStart` and load-time reconciliations
    /// clear this queue so players only see transitions triggered in play.
    pending_transitions: Vec<QuestTransition>,
    /// Earned defeat credit per authored requirement: (quest, objective)
    /// to the distinct placements credited toward its `Defeated`
    /// condition. Sparse: an entry exists only while it holds credit.
    /// Encounter records own whether the placement currently lives;
    /// this journal owns what the player has earned.
    defeat_credit: BTreeMap<QuestId, BTreeMap<String, BTreeSet<ContentId>>>,
    /// Tracked quest IDs in tracking order, oldest first.
    /// Each entry was active when tracked; terminal quests are removed
    /// as actions settle. Bed checkpoints persist this list, and
    /// restoring a checkpoint brings back exactly these choices.
    tracked: Vec<QuestId>,
    /// Whether newly started quests join `tracked` automatically.
    /// A runtime preference only; changing it never rewrites
    /// the current tracked list.
    auto_track: bool,
    /// Transient runtime counter, never serialized.
    /// Bumped by the mutators only when journal progress actually changes,
    /// so UI gates can compare it against a `Local` copy
    /// instead of Bevy change ticks.
    revision: u64,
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
    progress: BTreeMap<String, SavedQuest>,
    occurred: BTreeSet<QuestAction>,
    remembered: BTreeSet<QuestEvent<String>>,
    facts: BTreeSet<String>,
    /// Item IDs whose single copy has been issued to the player.
    pub(crate) issued_unique_items: BTreeSet<String>,
    /// Tracked quest IDs in tracking order, oldest first.
    /// An empty list means nothing was tracked at the checkpoint;
    /// restoring it must not auto-track any active quest.
    pub tracked: Vec<String>,
}

/// Defeat credit by quest, objective ID and placement.
type DefeatCredit = BTreeMap<QuestId, BTreeMap<String, BTreeSet<ContentId>>>;

/// A saved journal decoded against the catalogs, before any reconstruction.
struct ResolvedJournal {
    progress: BTreeMap<QuestId, QuestProgress>,
    remembered: BTreeSet<QuestEvent>,
    facts: BTreeSet<FactId>,
    issued_unique_items: BTreeSet<ItemKind>,
    tracked: Vec<QuestId>,
    defeat_credit: DefeatCredit,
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

    fn resolve(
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
struct SavedQuest {
    outcome: SavedOutcome,
    completed: Vec<String>,
    crafted: u32,
}

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
enum SavedOutcome {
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
    fn validate_saved_tracked(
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
    fn eligible_defeat_requirements(&self, placement: ContentId) -> Vec<(QuestId, String)> {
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
    fn reset_fresh_defeat(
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

    fn condition_holds(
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

    /// Evaluate an authored read-only predicate against live quest state
    /// and remembered history.
    pub fn holds(&self, predicate: &QuestPredicate) -> bool {
        match predicate {
            QuestPredicate::QuestActive(id) => self.status(*id) == Some(QuestStatus::Active),
            QuestPredicate::QuestCompleted(id) => self.is_complete(*id),
            QuestPredicate::QuestFailed(id) => self.status(*id) == Some(QuestStatus::Failed),
            QuestPredicate::QuestUnstarted(id) => self.status(*id).is_none(),
            QuestPredicate::Occurred(action) => self.has_occurred(*action),
            QuestPredicate::Remembered(event) => self.remembers(*event),
            QuestPredicate::HasFact(fact) => self.has_fact(*fact),
            QuestPredicate::NpcDead(npc) => self.is_npc_dead(*npc),
            QuestPredicate::LocationDiscovered(location) => self.is_location_discovered(*location),
            QuestPredicate::Defeated { quest, objective } => {
                self.defeat_satisfied(*quest, objective)
            }
            QuestPredicate::Not(predicate) => !self.holds(predicate),
            QuestPredicate::Any(predicates) => predicates.iter().any(|entry| self.holds(entry)),
            QuestPredicate::All(predicates) => predicates.iter().all(|entry| self.holds(entry)),
        }
    }

    pub fn expects(&self, action: QuestAction) -> bool {
        self.expects_condition(Condition::Action(action))
    }

    pub fn expects_event(&self, event: QuestEvent) -> bool {
        self.expects_condition(Condition::Event(event))
    }

    fn expects_condition(&self, condition: Condition) -> bool {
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

    fn could_start(&self, id: QuestId, triggers: impl Fn(&Condition) -> bool) -> bool {
        !self.progress.contains_key(&id)
            && self.catalog.iter().any(|quest| {
                quest.id == id
                    && (!quest.outpost_only || self.layout == WorldLayout::Campaign)
                    && self.meets_start_prerequisites(quest)
                    && quest.starts_when.iter().any(&triggers)
            })
    }

    fn meets_start_prerequisites(&self, quest: &QuestDefinition) -> bool {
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

    fn bump_revision(&mut self) {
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
    fn add_tracked(&mut self, id: QuestId) -> bool {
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
    fn sync_tracking(&mut self, started_before: &BTreeSet<QuestId>) -> bool {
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
    fn fail_active_declared_quests(&mut self) -> bool {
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

    fn apply_trigger(&mut self, condition: Condition, mut changed: bool) {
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

    fn record_craft(&mut self, item: ItemKind, quantity: u32) {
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

    fn persistent(&self, condition: &Condition) -> bool {
        condition
            .with_predicate(|predicate| self.holds(predicate))
            .unwrap_or(false)
    }

    // Resolve persistent conditions against a snapshot each pass so a catalog's
    // file order does not change which edge wins.
    // Returns whether any quest started, was credited, advanced, or
    // changed tracking. Tracking settles after progression, so transient
    // starts that resolve within this call are never tracked.
    fn settle(&mut self, trigger: Option<Condition>) -> bool {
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

/// Credit a craft without the crafting systems.
#[cfg(any(test, feature = "test-support"))]
pub fn record_test_craft(journal: &mut QuestJournal, item: ItemKind, quantity: u32) {
    journal.record_craft(item, quantity);
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_facts() -> FactCatalog {
    crate::content::composition::shipped()
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_journal() -> QuestJournal {
    let catalog = crate::content::composition::shipped::<QuestCatalog>();
    QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true)
}

#[cfg(any(test, feature = "test-support"))]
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

#[cfg(any(test, feature = "test-support"))]
pub fn restore_test_journal(saved: &SavedJournal) -> QuestJournal {
    restore_test_journal_from(test_journal().catalog, WorldLayout::Campaign, saved)
        .expect("the fixture uses stable shipped quest and objective IDs")
}

#[cfg(any(test, feature = "test-support"))]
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
    )
}

#[derive(Component)]
pub struct Beacon;
#[derive(Component)]
struct BeaconLens;
/// System set for recording [`QuestActionOnPlayerHit`] on confirmed player hits.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PlayerHitQuestActionSystems;

/// Records the configured [`QuestAction`] when the player lands a confirmed hit on this actor.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestActionOnPlayerHit(pub QuestAction);

pub use plutonian_content::HitQuestAction;

/// Map a closed catalog hit-action identity to its runtime quest action.
pub(crate) const fn hit_quest_action(action: HitQuestAction) -> QuestAction {
    match action {
        HitQuestAction::AttackedNemi => QuestAction::AttackedNemi,
    }
}

#[derive(Event)]
pub struct SpawnBeaconLens(pub Vec3);
impl Plugin for QuestPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<FactCatalog>(app);
        register_modular::<QuestCatalog>(app)
            .init_resource::<QuestJournal>()
            .add_message::<ConfirmedHit>()
            .add_message::<QuestTransition>()
            .add_observer(spawn_lens)
            .add_observer(credit_crafted_output)
            .add_observer(record_power_learned)
            .add_observer(record_power_cast)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                (
                    sync_dead_npcs,
                    sync_defeat_history,
                    clear_restore_transitions,
                    effects,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    (
                        react_to_npc_deaths,
                        react_to_player_hits.in_set(PlayerHitQuestActionSystems),
                        record_defeats,
                    )
                        .in_set(CombatSystems::React)
                        .run_if(in_state(GameState::Playing)),
                    // The shared alarm is the trigger, so this runs after
                    // the React phase that raises it and before bed
                    // checkpoints capture the journal: a save taken later
                    // the same night cannot carry a drill the alarm has
                    // already ended. NPC deaths settle inside React first,
                    // so a drill Orren's own death ended keeps the death reason.
                    react_to_guard_hostility
                        .after(CombatSystems::React)
                        .before(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                    effects
                        .run_if(in_state(GameState::Playing))
                        .after(crate::interaction::InteractionSystems),
                    emit_quest_transitions
                        .in_set(QuestTransitionSystems)
                        .after(crate::interaction::InteractionSystems)
                        .after(CombatSystems::React)
                        .after(react_to_guard_hostility)
                        .after(crate::experience::ExperienceUpdates)
                        .after(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                ),
            );
    }
}

fn clear_restore_transitions(mut journal: ResMut<QuestJournal>) {
    if !journal.pending_transitions().is_empty() {
        journal
            .bypass_change_detection()
            .clear_pending_transitions();
    }
}

fn emit_quest_transitions(
    mut journal: ResMut<QuestJournal>,
    mut writer: MessageWriter<QuestTransition>,
) {
    if journal.pending_transitions().is_empty() {
        return;
    }
    for transition in journal.bypass_change_detection().take_transitions() {
        writer.write(transition);
    }
}

fn credit_crafted_output(event: On<Crafted>, mut journal: ResMut<QuestJournal>) {
    journal.record_craft(event.item, event.quantity);
}

fn record_power_learned(event: On<PowerLearned>, mut journal: ResMut<QuestJournal>) {
    journal.record_learned_power(event.power);
}

fn record_power_cast(event: On<PowerCast>, mut journal: ResMut<QuestJournal>) {
    journal.record_cast_power(event.power);
}

/// Credit each confirmed defeat of a placed encounter to every authored
/// defeat requirement naming its placement. Restored corpses never emit
/// `ActorDefeated`, so area reconstruction and reloads cannot re-credit.
pub(crate) fn record_defeats(
    mut defeats: MessageReader<ActorDefeated>,
    encounters: Query<&crate::save::EncounterId>,
    mut journal: ResMut<QuestJournal>,
) {
    for ActorDefeated(entity) in defeats.read() {
        if let Ok(crate::save::EncounterId::Added(id)) = encounters.get(*entity)
            && journal.can_earn_defeat_credit(*id)
        {
            journal.record_defeat(*id);
        }
    }
}

/// At session start, reconcile `Always`-window defeat requirements with
/// the persistent encounter facts: the corpses restored into the resident
/// Area, the records kept for absent Areas, and the checkpoint's own
/// encounter records.
fn sync_defeat_history(
    encounters: Query<(&crate::save::EncounterId, Has<Dead>)>,
    records: Res<crate::save::LiveAreaRecords>,
    run: Option<Res<RunSave>>,
    mut journal: ResMut<QuestJournal>,
) {
    let mut defeated = records.defeated_encounters();
    for (id, dead) in &encounters {
        if dead && let crate::save::EncounterId::Added(content) = id {
            defeated.insert(*content);
        }
    }
    if let Some(checkpoint) = run.as_deref().and_then(RunSave::checkpoint) {
        defeated.extend(checkpoint.dead_added_encounters());
    }
    journal.sync_defeat_history(&defeated);
}

pub(crate) fn react_to_player_hits(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(), With<crate::player::Player>>,
    targets: Query<&QuestActionOnPlayerHit>,
    mut journal: ResMut<QuestJournal>,
) {
    for hit in hits.read() {
        if !players.contains(hit.source) {
            continue;
        }
        if let Ok(&QuestActionOnPlayerHit(action)) = targets.get(hit.target) {
            journal.record(action);
        }
    }
}

fn sync_dead_npcs(
    mut journal: ResMut<QuestJournal>,
    npcs: Query<(&NpcId, &Health, Has<Dead>)>,
    placements: Option<Res<Placements>>,
    run: Option<Res<RunSave>>,
) {
    let world_dead: Vec<NpcId> = npcs
        .iter()
        .filter(|(_, health, dead)| *dead || health.is_empty())
        .map(|(&id, _, _)| id)
        .collect();
    let checkpoint = run.as_deref().and_then(RunSave::checkpoint);
    // Guards save as encounters, not checkpoint NPC records, so their
    // deaths are recovered through the authored posts. `all_dead_npcs`
    // is the checkpoint's one saved-death list, shared with load-time
    // seeding, whatever order actor restoration runs in beside this sync.
    // Without placements only the NPC records can be read.
    let saved_dead: Vec<NpcId> = match (checkpoint, placements.as_deref()) {
        (Some(snapshot), Some(placements)) => snapshot.all_dead_npcs(placements),
        (Some(snapshot), None) => snapshot.dead_npcs().collect(),
        _ => Vec::new(),
    };
    journal.sync_dead_npcs(world_dead.into_iter().chain(saved_dead));
    if let Some(checkpoint) = checkpoint {
        journal.sync_guard_hostility(checkpoint.guards_hostile());
    }
}

/// Mirror the shared guard alarm into the journal after the React phase
/// settles, failing Orren's active drill before bed checkpoints
/// capture the journal. NPC deaths are recorded inside React first,
/// so a drill Orren's own death ended keeps the death reason over the
/// alarm's. The journal's own flag is the comparison, so a journal
/// restored from a checkpoint re-syncs on its first frame
/// even though this system has already seen the alarm state.
fn react_to_guard_hostility(hostility: Option<Res<Hostility>>, mut journal: ResMut<QuestJournal>) {
    // Apps without the hostility plugin carry no alarm to mirror.
    if let Some(hostility) = hostility.as_deref()
        && journal.guard_hostile() != hostility.is_hostile(OUTPOST_GROUP)
    {
        journal.sync_guard_hostility(hostility.is_hostile(OUTPOST_GROUP));
    }
}

fn react_to_npc_deaths(
    mut defeats: MessageReader<ActorDefeated>,
    npcs: Query<&NpcId>,
    catalog: Res<Npcs>,
    mut journal: ResMut<QuestJournal>,
    dialogue_catalog: Option<Res<DialogueCatalog>>,
    mut dialogue: Option<ResMut<Dialogue>>,
) {
    let mut doom = false;
    for &ActorDefeated(entity) in defeats.read() {
        if let Ok(&npc) = npcs.get(entity)
            && journal.record_npc_death(npc, catalog.name(npc))
        {
            doom = true;
        }
    }
    if doom && let (Some(catalog), Some(dialogue)) = (dialogue_catalog, dialogue.as_deref_mut()) {
        dialogue.show_notice(&catalog, NoticeId::QuestMainThreadBroken);
    }
}

fn spawn_lens(
    event: On<SpawnBeaconLens>,
    mut commands: Commands,
    quest: Res<QuestJournal>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        SessionEntity,
        BeaconLens,
        Beacon,
        Mesh3d(meshes.add(Sphere::new(0.65))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.04, 0.1, 0.13),
            emissive: beacon_emissive(quest.beacon_powered()),
            ..default()
        })),
        Transform::from_translation(event.0),
    ));
}
pub(crate) fn beacon_intensity(powered: bool) -> f32 {
    if powered { 450_000.0 } else { 0.0 }
}

fn beacon_emissive(powered: bool) -> LinearRgba {
    if powered {
        LinearRgba::rgb(3.0, 15.0, 20.0)
    } else {
        LinearRgba::BLACK
    }
}

fn effects(
    quest: Res<QuestJournal>,
    mut beacons: Query<&mut PointLight, With<Beacon>>,
    lens: Query<&MeshMaterial3d<StandardMaterial>, With<BeaconLens>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut seen_revision: Local<Option<u64>>,
) {
    if *seen_revision == Some(quest.revision()) {
        return;
    }
    let powered = quest.beacon_powered();
    for mut light in &mut beacons {
        light.intensity = beacon_intensity(powered);
    }
    for handle in &lens {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.emissive = beacon_emissive(powered);
        }
    }
    *seen_revision = Some(quest.revision());
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_content::{
        ModularCatalog, SourcePath,
        test_support::{defeat_fixture_quest, graph_objective, graph_quest, graph_transition},
    };

    #[test]
    fn a_completed_relay_exit_opens_the_cave_quest_once_for_friendly_players() {
        let mut journal = test_journal();
        journal.record(QuestAction::ReturnedThroughRelayHatch);
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        journal.record(QuestAction::EnteredRelay);
        journal.offer_cavern_report();
        assert_eq!(journal.status(OLD_RELAY), Some(QuestStatus::Active));
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);

        journal.record(QuestAction::OpenedArchiveGate);
        journal.record(QuestAction::ReadSurveyLog);
        journal.take_completion_xp();
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);
        journal.offer_cavern_report();
        assert!(journal.expects_fact(FactId::new("reported_archive_hushcap")));
        journal.record_fact(FactId::new("reported_archive_hushcap"));
        journal.offer_cavern_report();
        assert!(!journal.expects_fact(FactId::new("reported_archive_hushcap")));
        assert_eq!(journal.progress[&CONTAIN_THE_HUSHCAPS].completed, [0]);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn the_relay_warning_replaces_nemis_briefing_on_the_solo_route() {
        for attacked_before_return in [true, false] {
            let mut journal = test_relay_journal();
            if attacked_before_return {
                journal.record(QuestAction::AttackedNemi);
            }
            journal.offer_cavern_report();
            if !attacked_before_return {
                journal.record(QuestAction::AttackedNemi);
            }
            assert_eq!(
                journal.status(CONTAIN_THE_HUSHCAPS),
                Some(QuestStatus::Active)
            );
            assert!(!journal.expects_fact(FactId::new("reported_archive_hushcap")));
            assert_eq!(journal.progress[&CONTAIN_THE_HUSHCAPS].completed, [0]);
        }
    }

    #[test]
    fn qualifying_defeats_can_open_the_gate_before_the_report_is_delivered() {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        defeat_cavern_hushcaps(&mut journal);
        assert!(
            journal.defeat_satisfied(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        );
        assert!(journal.expects_fact(FactId::new("reported_archive_hushcap")));
        assert!(!journal.is_complete(CONTAIN_THE_HUSHCAPS));
        journal.record_fact(FactId::new("reported_archive_hushcap"));
        // The early defeats carry through to the return objective;
        // completion XP is paid at the report, not at the fifth defeat.
        assert_eq!(
            journal.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record_fact(FactId::new("reported_cavern_hushcaps"));
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(CONTAIN_THE_HUSHCAPS)
                .expect("contain reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record_fact(FactId::new("reported_cavern_hushcaps"));
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn iseras_death_hides_an_untaken_walk_and_fails_an_active_one_without_doom() {
        let mut untaken = test_journal();
        untaken.record(QuestAction::CaravanArrived);
        assert!(untaken.can_start_on_fact(SECOND_LIGHT, FactId::new("accepted_isera_walk")));
        assert!(!untaken.record_npc_death(NpcId::Isera, "Isera"));
        assert!(!untaken.can_start_on_fact(SECOND_LIGHT, FactId::new("accepted_isera_walk")));
        assert_eq!(untaken.status(SECOND_LIGHT), None);

        let mut active = test_journal();
        active.record(QuestAction::CaravanArrived);
        active.record_fact(FactId::new("accepted_isera_walk"));
        assert_eq!(active.status(SECOND_LIGHT), Some(QuestStatus::Active));
        assert!(!active.record_npc_death(NpcId::Isera, "Isera"));
        assert_eq!(active.status(SECOND_LIGHT), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);
    }

    #[test]
    fn overlook_discovery_starts_the_auditor_meeting_with_or_without_the_walk() {
        let mut without_walk = test_journal();
        assert_eq!(without_walk.status(AUDITOR_MEETING), None);
        without_walk.sync_discovered_locations([ContentId::new("overlook")]);
        assert_eq!(
            without_walk.status(AUDITOR_MEETING),
            Some(QuestStatus::Active)
        );
        assert!(without_walk.expects_fact(crate::quest::SPOKE_TO_AUDITOR));
        assert_eq!(without_walk.status(SECOND_LIGHT), None);

        let mut with_walk = test_journal();
        with_walk.record(QuestAction::CaravanArrived);
        with_walk.record_fact(FactId::new("accepted_isera_walk"));
        with_walk.sync_discovered_locations([ContentId::new("overlook")]);
        assert_eq!(with_walk.status(AUDITOR_MEETING), Some(QuestStatus::Active));
        assert!(with_walk.expects_fact(crate::quest::SPOKE_TO_AUDITOR));
        assert_eq!(with_walk.status(SECOND_LIGHT), Some(QuestStatus::Active));
    }

    #[test]
    fn the_meeting_starts_the_inn_debrief_at_finding_the_inn() {
        let mut journal = test_journal();
        journal.sync_discovered_locations([ContentId::new("overlook")]);
        assert_eq!(journal.status(INN_DEBRIEF), None);
        journal.record_fact(crate::quest::SPOKE_TO_AUDITOR);
        assert_eq!(journal.status(INN_DEBRIEF), Some(QuestStatus::Active));
        assert!(!journal.expects_fact(FactId::new("debriefed_auditor")));
        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert!(
            !journal.expects_fact(FactId::new("debriefed_auditor")),
            "finding the inn alone does not open the debrief before the day boundary"
        );
        journal.record(QuestAction::AuditorAtInn);
        assert!(journal.expects_fact(FactId::new("debriefed_auditor")));
    }

    #[test]
    fn an_inn_found_before_the_meeting_settles_the_first_debrief_objective_on_start() {
        let mut journal = test_journal();
        journal.sync_discovered_locations([ContentId::new("inn")]);
        journal.sync_discovered_locations([ContentId::new("overlook")]);
        journal.record_fact(crate::quest::SPOKE_TO_AUDITOR);
        assert_eq!(journal.status(INN_DEBRIEF), Some(QuestStatus::Active));
        assert!(
            !journal.expects_fact(FactId::new("debriefed_auditor")),
            "the debrief still waits for the auditor to stand at the inn"
        );
        journal.record(QuestAction::AuditorAtInn);
        assert!(journal.expects_fact(FactId::new("debriefed_auditor")));
        let debrief = journal
            .entries()
            .find(|(quest, _)| quest.id == INN_DEBRIEF)
            .expect("started debrief")
            .1;
        assert_eq!(debrief.completed, [0, 1]);
    }

    #[test]
    fn auditors_death_hides_unstarted_quests_and_fails_active_ones_without_doom() {
        let mut untaken = test_journal();
        assert!(!untaken.record_npc_death(NpcId::Auditor, "Auditor"));
        untaken.sync_discovered_locations([ContentId::new("overlook")]);
        assert_eq!(untaken.status(AUDITOR_MEETING), None);
        untaken.record_fact(crate::quest::SPOKE_TO_AUDITOR);
        assert_eq!(untaken.status(INN_DEBRIEF), None);

        let mut meeting = test_journal();
        meeting.sync_discovered_locations([ContentId::new("overlook")]);
        assert_eq!(meeting.status(AUDITOR_MEETING), Some(QuestStatus::Active));
        let mut debrief = meeting.clone();
        assert!(!meeting.record_npc_death(NpcId::Auditor, "Auditor"));
        assert_eq!(meeting.status(AUDITOR_MEETING), Some(QuestStatus::Failed));
        assert_eq!(meeting.take_completion_xp(), 0);

        // The completed meeting and its unclaimed XP survive the death.
        debrief.record_fact(crate::quest::SPOKE_TO_AUDITOR);
        assert_eq!(debrief.status(INN_DEBRIEF), Some(QuestStatus::Active));
        assert!(!debrief.record_npc_death(NpcId::Auditor, "Auditor"));
        assert_eq!(debrief.status(INN_DEBRIEF), Some(QuestStatus::Failed));
        assert!(debrief.is_complete(AUDITOR_MEETING));
        assert_eq!(
            debrief.take_completion_xp(),
            debrief
                .completion_reward(AUDITOR_MEETING)
                .expect("auditor meeting reward")
        );
    }

    #[test]
    fn pre_quest_discovery_settles_the_walk_objective_on_acceptance() {
        let mut journal = test_journal();
        journal.sync_discovered_locations([ContentId::new("overlook")]);
        journal.record(QuestAction::CaravanArrived);
        assert_eq!(journal.status(SECOND_LIGHT), None);

        journal.record_fact(FactId::new("accepted_isera_walk"));
        assert!(journal.expects_fact(FactId::new("reported_isera_walk")));
        let walk = journal
            .entries()
            .find(|(quest, _)| quest.id == SECOND_LIGHT)
            .expect("accepted walk")
            .1;
        assert_eq!(walk.completed, [0]);

        journal.record_fact(FactId::new("reported_isera_walk"));
        assert!(journal.is_complete(SECOND_LIGHT));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(SECOND_LIGHT)
                .expect("walk reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record_fact(FactId::new("reported_isera_walk"));
        assert_eq!(journal.take_completion_xp(), 0);
    }

    fn defeat_cavern_hushcaps(journal: &mut QuestJournal) {
        let requirement = journal
            .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
            .expect("cavern defeat requirement");
        let threshold = usize::try_from(requirement.threshold).expect("threshold fits usize");
        for id in requirement.placements.iter().take(threshold) {
            journal.record_defeat(*id);
        }
    }

    fn journal_at_cavern_return() -> QuestJournal {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record_fact(FactId::new("reported_archive_hushcap"));
        defeat_cavern_hushcaps(&mut journal);
        assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
        assert_eq!(journal.take_completion_xp(), 0);
        journal
    }

    fn journal_greeting_caravan() -> QuestJournal {
        let mut journal = journal_at_cavern_return();
        journal.record_fact(FactId::new("reported_cavern_hushcaps"));
        journal.record_fact(FactId::new("accepted_greet_caravan"));
        assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
        journal.take_completion_xp();
        journal
    }

    fn greet_progress(journal: &QuestJournal) -> &QuestProgress {
        journal
            .entries()
            .find(|(quest, _)| quest.id == GREET_THE_CARAVAN)
            .expect("started greeting quest")
            .1
    }

    #[test]
    fn authored_greeting_and_fact_keep_fresh_events_distinct_from_history() {
        let quest: QuestDefinition = ron::from_str(
            r#"(
            id: "greet_ilo",
            title: "A Roadside Greeting",
            summary: "Greet Ilo after accepting.",
            completion: "Done.",
            completion_xp: 10,
            starts_when: [Action(CaravanArrived)],
            first_objective: "greet",
            objectives: [
                (id: "greet", title: "Greet Ilo", directions: "Speak with the keeper.",
                    transitions: [(when: Event(Greeted("ilo")), to: Objective("listen"))]),
                (id: "listen", title: "Hear the story", directions: "Listen to the keeper.",
                    transitions: [(when: Predicate(All([HasFact("heard_ilo_story"),
                        Any([Remembered(Greeted("ilo")), Not(QuestActive("last_light"))])])),
                        to: Complete)]),
            ],
        )"#,
        )
        .expect("fixture quest parses");
        let id = quest.id;
        let mut facts: FactCatalog = crate::content::composition::shipped();
        facts.append(
            ron::from_str(
                r#"[
            (id: "heard_ilo_story", description: "Ilo told the player his story."),
        ]"#,
            )
            .expect("fixture fact parses"),
        );
        facts.validate_assembled().expect("fixture facts validate");
        let npcs = crate::content::test_npcs();
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest);
        catalog.validate().expect("fixture quest validates");
        catalog
            .validate_references(
                &npcs,
                &facts,
                crate::content::test_items(),
                crate::content::test_placements(),
                crate::content::test_locations(),
                crate::content::test_powers(),
            )
            .expect("fixture references resolve");

        let mut journal =
            QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
        let greeting = QuestEvent::Greeted(NpcId::Ilo);
        let fact = FactId::new("heard_ilo_story");
        let states = [
            QuestPredicate::QuestUnstarted(id),
            QuestPredicate::QuestActive(id),
            QuestPredicate::QuestCompleted(id),
            QuestPredicate::QuestFailed(id),
        ];
        let assert_state = |journal: &QuestJournal, expected| {
            for (index, predicate) in states.iter().enumerate() {
                assert_eq!(journal.holds(predicate), index == expected);
            }
        };
        assert_state(&journal, 0);
        let remembered = QuestPredicate::Remembered(greeting);
        assert!(!journal.holds(&remembered));
        assert!(journal.holds(&QuestPredicate::QuestActive(LAST_LIGHT)));
        for invalid in [
            "All([Not(HasItem(item: \"battery\", count: 1))])",
            "Any([Event(Greeted(\"ilo\"))])",
            "Not(Expects(CaravanArrived))",
        ] {
            assert!(
                ron::from_str::<QuestPredicate>(invalid).is_err(),
                "{invalid}"
            );
        }
        let invalid = QuestPredicate::Not(Box::new(QuestPredicate::Any(vec![
            QuestPredicate::HasFact(FactId::new("unknown_fact")),
        ])));
        assert!(
            invalid
                .validate(&catalog, &npcs, &facts, crate::content::test_locations())
                .is_err()
        );
        journal.record_event(greeting);
        journal.record_fact(fact);
        assert!(journal.holds(&remembered) && journal.has_fact(fact));
        journal.record(QuestAction::CaravanArrived);
        let saved = journal.snapshot();
        let mut journal = QuestJournal::from_snapshot(
            catalog.clone(),
            WorldLayout::Campaign,
            &saved,
            &npcs,
            &facts,
        )
        .expect("authored history restores");
        assert!(journal.holds(&remembered));
        assert!(journal.has_fact(fact));
        assert_state(&journal, 1);
        let mut failed = journal.clone();
        failed
            .progress
            .get_mut(&id)
            .expect("active quest")
            .fail("fixture");
        assert_state(&failed, 3);
        assert_eq!(journal.current_objective(id), Some("greet"));
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record_event(greeting);
        assert_state(&journal, 2);
        assert_eq!(
            journal.take_completion_xp(),
            journal.completion_reward(id).expect("fixture reward")
        );
        journal.take_transitions();
        let revision = journal.revision();
        journal.record_fact(fact);
        assert_eq!(journal.revision(), revision);
        assert_eq!(journal.take_completion_xp(), 0);
        assert!(journal.pending_transitions().is_empty());

        for (fact_key, npc_key, expected) in [
            ("unknown_fact", "ilo", "Unknown fact unknown_fact"),
            ("heard_ilo_story", "unknown_npc", "unknown NPC unknown_npc"),
        ] {
            let mut invalid = saved.clone();
            invalid.facts = BTreeSet::from([fact_key.to_owned()]);
            invalid.remembered = BTreeSet::from([QuestEvent::Greeted(npc_key.to_owned())]);
            let error = QuestJournal::from_snapshot(
                catalog.clone(),
                WorldLayout::Campaign,
                &invalid,
                &npcs,
                &facts,
            )
            .err()
            .expect("invalid history must reject the save");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn greeting_the_caravan_credits_members_in_any_order() {
        let mut journal = journal_greeting_caravan();
        journal.record_event(QuestEvent::Greeted(NpcId::Orla));
        assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
        assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
        assert!(greet_progress(&journal).completed.contains(&3));
        journal.record_event(QuestEvent::Greeted(NpcId::Vey));
        journal.record_event(QuestEvent::Greeted(NpcId::Tovan));
        assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
        journal.record_event(QuestEvent::Greeted(NpcId::Isera));
        assert!(journal.is_complete(GREET_THE_CARAVAN));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(GREET_THE_CARAVAN)
                .expect("greeting reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record_event(QuestEvent::Greeted(NpcId::Isera));
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn a_greeting_recorded_before_acceptance_is_credited_when_the_quest_starts() {
        let mut journal = journal_at_cavern_return();
        journal.record_event(QuestEvent::Greeted(NpcId::Tovan));
        journal.record_fact(FactId::new("reported_cavern_hushcaps"));
        journal.record_fact(FactId::new("accepted_greet_caravan"));
        assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Isera)));
        assert!(greet_progress(&journal).completed.contains(&2));
        journal.record_event(QuestEvent::Greeted(NpcId::Isera));
        journal.record_event(QuestEvent::Greeted(NpcId::Vey));
        assert!(journal.expects_event(QuestEvent::Greeted(NpcId::Orla)));
        journal.record_event(QuestEvent::Greeted(NpcId::Orla));
        assert!(journal.is_complete(GREET_THE_CARAVAN));
    }

    #[test]
    fn the_solo_route_completes_contain_without_reporting_or_greeting() {
        for attacked_before_report in [true, false] {
            let mut journal = test_relay_journal();
            journal.offer_cavern_report();
            if attacked_before_report {
                journal.record(QuestAction::AttackedNemi);
            } else {
                journal.record_fact(FactId::new("reported_archive_hushcap"));
                journal.record(QuestAction::AttackedNemi);
            }
            defeat_cavern_hushcaps(&mut journal);
            assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
            let reward: u64 = u64::from(
                journal
                    .catalog
                    .completion_xp(CONTAIN_THE_HUSHCAPS)
                    .expect("contain reward"),
            );
            assert_eq!(journal.take_completion_xp(), reward);
            assert_eq!(journal.status(GREET_THE_CARAVAN), None);
            assert!(!journal.has_fact(FactId::new("accepted_greet_caravan")));
        }
    }

    #[test]
    fn contain_snapshots_restore_at_defeat_and_return_without_starting_greeting() {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record_fact(FactId::new("reported_archive_hushcap"));
        let at_defeat = journal.snapshot();
        let mut restored =
            restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &at_defeat)
                .expect("active-at-defeat snapshot restores");
        assert_eq!(
            restored.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(!restored.expects_fact(FactId::new("reported_cavern_hushcaps")));
        defeat_cavern_hushcaps(&mut restored);
        assert!(restored.expects_fact(FactId::new("reported_cavern_hushcaps")));

        let at_return = restored.snapshot();
        let mut restored =
            restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &at_return)
                .expect("active-at-return snapshot restores");
        assert_eq!(restored.take_completion_xp(), 0);
        restored.record_fact(FactId::new("reported_cavern_hushcaps"));
        assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(restored.status(GREET_THE_CARAVAN), None);

        // A completed snapshot (the pre-change save shape) never starts
        // greeting the caravan retroactively.
        let completed = restored.snapshot();
        let mut restored =
            restore_test_journal_from(journal.catalog, WorldLayout::Campaign, &completed)
                .expect("completed snapshot restores");
        assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(restored.status(GREET_THE_CARAVAN), None);
        restored.record_fact(FactId::new("reported_cavern_hushcaps"));
        assert_eq!(restored.take_completion_xp(), 0);
    }

    fn inn_storeroom(journal: &QuestJournal) -> ContentId {
        journal
            .defeat_requirement(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
            .expect("inn storeroom defeat requirement")
            .placements[0]
    }

    fn inn_cellar(journal: &QuestJournal) -> Vec<ContentId> {
        journal
            .defeat_requirement(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE)
            .expect("inn cellar defeat requirement")
            .placements
    }

    fn inn_defeats(journal: &QuestJournal) -> usize {
        journal.defeat_count(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
            + journal.defeat_count(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE)
    }

    fn inn_progress(journal: &QuestJournal) -> &QuestProgress {
        &journal.progress[&INN_INFESTATION]
    }

    #[test]
    fn inn_infestation_counts_an_early_storeroom_kill_then_any_order_cellar_kills() {
        let mut journal = test_journal();
        let storeroom = inn_storeroom(&journal);
        let cellar = inn_cellar(&journal);

        // An early storeroom kill counts before the offer is taken;
        // unrelated and duplicate defeats never do.
        journal.record_defeat(storeroom);
        journal.record_defeat(ContentId::new("relay_roach"));
        journal.record_defeat(storeroom);
        assert_eq!(inn_defeats(&journal), 1);
        assert!(journal.defeat_satisfied(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE));
        assert_eq!(journal.status(INN_INFESTATION), None);

        // Acceptance settles straight past the already-cleared storeroom.
        journal.record_fact(FactId::new("asked_about_infestation"));
        journal.record_fact(FactId::new("accepted_inn_infestation"));
        assert_eq!(journal.status(INN_INFESTATION), Some(QuestStatus::Active));
        assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(1));
        assert_eq!(inn_progress(&journal).completed, [0]);
        assert!(!journal.expects_fact(FactId::new("reported_inn_infestation")));
        assert_eq!(journal.take_completion_xp(), 0);

        // Cellar defeats count in any order; one short is not a clear,
        // and no defeat pays completion XP before the hand-in.
        for id in cellar.iter().rev().skip(1) {
            journal.record_defeat(*id);
        }
        journal.record_defeat(cellar[0]);
        journal.record_defeat(cellar[0]);
        assert_eq!(
            inn_defeats(&journal),
            1 + cellar.len() - 1,
            "duplicates and the one surviving roach leave the count short"
        );
        assert!(!journal.defeat_satisfied(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE));
        assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(1));
        assert_eq!(journal.take_completion_xp(), 0);

        // The last cellar defeat prompts the return; only the report
        // completes the quest and pays the catalog XP, exactly once.
        journal.record_defeat(*cellar.last().expect("cellar roster"));
        assert!(journal.defeat_satisfied(INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE));
        assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(2));
        assert!(journal.expects_fact(FactId::new("reported_inn_infestation")));
        assert_eq!(journal.take_completion_xp(), 0);

        journal.record_fact(FactId::new("reported_inn_infestation"));
        assert!(journal.is_complete(INN_INFESTATION));
        let reward = journal
            .completion_reward(INN_INFESTATION)
            .expect("inn infestation reward");
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record_fact(FactId::new("reported_inn_infestation"));
        assert_eq!(
            journal.take_completion_xp(),
            0,
            "repeated reports pay nothing"
        );
    }

    #[test]
    fn inn_infestation_death_after_the_last_kill_fails_the_unreported_quest() {
        let mut journal = test_journal();
        let storeroom = inn_storeroom(&journal);
        let cellar = inn_cellar(&journal);
        journal.record_fact(FactId::new("accepted_inn_infestation"));
        for id in cellar.into_iter().chain([storeroom]) {
            journal.record_defeat(id);
        }
        assert!(journal.expects_fact(FactId::new("reported_inn_infestation")));
        assert!(!journal.record_npc_death(NpcId::Innkeeper, "Innkeeper"));
        journal.record_fact(FactId::new("reported_inn_infestation"));
        assert_eq!(journal.status(INN_INFESTATION), Some(QuestStatus::Failed));
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn inn_infestation_credit_persists_in_snapshots_and_reconciles_from_encounter_facts() {
        let mut journal = test_journal();
        let storeroom = inn_storeroom(&journal);
        let cellar = inn_cellar(&journal);
        journal.record_fact(FactId::new("accepted_inn_infestation"));
        journal.record_defeat(storeroom);
        journal.record_defeat(cellar[0]);

        // The journal owns the earned credit, so it survives the snapshot.
        let mut restored = restore_test_journal(&journal.snapshot());
        assert_eq!(inn_defeats(&restored), 2);
        assert_eq!(inn_progress(&restored).outcome, QuestOutcome::Active(1));
        for id in cellar.iter().skip(1) {
            restored.record_defeat(*id);
        }
        assert!(restored.expects_fact(FactId::new("reported_inn_infestation")));
        restored.record_fact(FactId::new("reported_inn_infestation"));
        assert!(restored.is_complete(INN_INFESTATION));

        let mut restored = restore_test_journal(&restored.snapshot());
        assert!(restored.is_complete(INN_INFESTATION));
        assert_eq!(restored.take_completion_xp(), 0);

        // A journal restored without the credit reconciles `Always`
        // requirements from the surviving encounter records.
        let mut bare = test_journal();
        bare.record_fact(FactId::new("accepted_inn_infestation"));
        let mut reconciled = restore_test_journal(&bare.snapshot());
        assert_eq!(inn_defeats(&reconciled), 0);
        let defeated: BTreeSet<ContentId> = [storeroom, cellar[0]].into_iter().collect();
        reconciled.sync_defeat_history(&defeated);
        assert_eq!(inn_defeats(&reconciled), 2);
        assert_eq!(inn_progress(&reconciled).outcome, QuestOutcome::Active(1));
        // Reconciling again changes nothing.
        reconciled.sync_defeat_history(&defeated);
        assert_eq!(inn_defeats(&reconciled), 2);
    }

    fn fixture_journal(quests: Vec<QuestDefinition>) -> QuestJournal {
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().extend(quests);
        catalog.validate().expect("fixture catalog validates");
        QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true)
    }

    #[test]
    fn a_defeat_count_accepts_fewer_targets_and_omitting_it_requires_all() {
        let hunt = |id: &str, count: &str| {
            defeat_fixture_quest(
                id,
                "SessionStart",
                &format!(
                    r#"(id: "prep", title: "Prep", directions: "Go.",
                        transitions: [(when: Defeated(placements: ["place_a", "place_b"],
                            {count} window: Always), to: Complete)])"#
                ),
            )
        };
        let mut journal =
            fixture_journal(vec![hunt("any_one", "count: 1,"), hunt("every_one", "")]);
        journal.record_defeat(ContentId::new("place_a"));
        assert!(journal.is_complete(QuestId::new("any_one")));
        assert!(!journal.is_complete(QuestId::new("every_one")));
        journal.record_defeat(ContentId::new("place_b"));
        assert!(journal.is_complete(QuestId::new("every_one")));
    }

    /// A quest waiting on a death predicate settles at the death
    /// itself, even when the dead NPC is nobody's dependency and no
    /// dependent quest fails to trigger the settle.
    #[test]
    fn a_death_predicate_settles_at_the_death_without_a_dependent_failure() {
        let quest = defeat_fixture_quest(
            "after_death",
            "SessionStart",
            r#"(id: "prep", title: "Aftermath", directions: "Wait.",
                transitions: [(when: Predicate(NpcDead("orla")), to: Complete)])"#,
        );
        let id = quest.id;

        let mut journal = fixture_journal(vec![quest.clone()]);
        assert_eq!(journal.status(id), Some(QuestStatus::Active));
        journal.record_npc_death(NpcId::Orla, "Orla");
        assert!(
            journal.is_complete(id),
            "the death advances the waiting quest at once"
        );
        assert_eq!(journal.take_completion_xp(), 10);

        let mut journal = fixture_journal(vec![quest]);
        journal.sync_dead_npcs([NpcId::Orla]);
        assert!(
            journal.is_complete(id),
            "a synced death settles like a recorded one"
        );
    }

    /// A discovery made before a quest existed settles that quest
    /// when the discovered set is synced on load, exactly once:
    /// later syncs of the same discovery neither restart it nor
    /// repay its completion XP.
    #[test]
    fn earlier_discoveries_settle_on_sync_without_repaying_xp() {
        let quest = defeat_fixture_quest(
            "after_discovery",
            r#"LocationDiscovered("inn")"#,
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: LocationDiscovered("inn"), to: Complete)])"#,
        );
        let id = quest.id;

        // The discovery predates the quest: a journal without the
        // quest mirrors it, then a restored journal carrying the
        // quest settles from the same discovery on sync.
        let mut discovered_first = test_journal();
        discovered_first.sync_discovered_locations([ContentId::new("inn")]);
        let saved = discovered_first.snapshot();
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest.clone());
        catalog.validate().expect("fixture catalog validates");
        let mut journal = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
            .expect("snapshot restores into the extended catalog");
        assert_eq!(journal.status(id), None);
        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert!(journal.is_complete(id));
        assert_eq!(journal.take_completion_xp(), 10);

        // Syncing the same discovery again after another restore
        // does not restart the quest or repay it.
        let mut journal =
            restore_test_journal_from(catalog, WorldLayout::Campaign, &journal.snapshot())
                .expect("completed snapshot restores");
        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert!(journal.is_complete(id));
        assert_eq!(journal.take_completion_xp(), 0);
    }

    /// Eating advances only the objective waiting on that exact
    /// item, only while it is current: eating early, eating another
    /// item, and reloading neither advance nor replay it.
    #[test]
    fn eating_only_advances_its_objective_freshly_and_once() {
        let quest = defeat_fixture_quest(
            "eat_fixture",
            "SessionStart",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Action(EnteredRelay), to: Objective("eat"))]),
               (id: "eat", title: "Eat", directions: "Go.",
                transitions: [(when: Ate("braised_worm"), to: Objective("report"))]),
               (id: "report", title: "Report", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)])"#,
        );
        let id = quest.id;
        let mut journal = fixture_journal(vec![quest]);
        assert_eq!(journal.current_objective(id), Some("prep"));

        journal.record_consumption(ItemKind::BraisedWorm);
        assert_eq!(
            journal.current_objective(id),
            Some("prep"),
            "eating before the objective does not advance it"
        );

        journal.record(QuestAction::EnteredRelay);
        assert_eq!(journal.current_objective(id), Some("eat"));
        let mut journal = restore_test_journal_from(
            journal.catalog.clone(),
            WorldLayout::Campaign,
            &journal.snapshot(),
        )
        .expect("eat-objective snapshot restores");
        assert_eq!(
            journal.current_objective(id),
            Some("eat"),
            "restoring does not replay an earlier meal"
        );

        journal.record_consumption(ItemKind::Tuber);
        assert_eq!(journal.current_objective(id), Some("eat"));
        journal.record_consumption(ItemKind::BraisedWorm);
        assert_eq!(journal.current_objective(id), Some("report"));
        journal.record_consumption(ItemKind::BraisedWorm);
        assert_eq!(
            journal.current_objective(id),
            Some("report"),
            "a second meal does not advance past the report step"
        );

        journal.record(QuestAction::RanToBeacon);
        assert!(journal.is_complete(id));
        assert_eq!(journal.take_completion_xp(), 10);
        journal.record_consumption(ItemKind::BraisedWorm);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn defeat_windows_gate_credit_by_when_the_kill_happens() {
        // One row per window, each with a fresh journal: `Always` counts
        // before the quest starts, `FromQuestStart` only while it runs,
        // and `CurrentObjective` only while its objective is current.
        let cases: [(&str, &str, bool); 3] = [
            (
                "always",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Defeated(placements: ["place_a"], window: Always), to: Complete)])"#,
                true,
            ),
            (
                "from_start",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Action(EnteredRelay), to: Objective("hunt"))]),
                   (id: "hunt", title: "Hunt", directions: "Go.",
                    transitions: [(when: Defeated(placements: ["place_a"], count: 1, window: FromQuestStart), to: Complete, credit_early: true)])"#,
                false,
            ),
            (
                "fresh",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Action(EnteredRelay), to: Objective("hunt"))]),
                   (id: "hunt", title: "Hunt", directions: "Go.",
                    transitions: [(when: Defeated(placements: ["place_a"], count: 1, window: CurrentObjective), to: Complete)])"#,
                false,
            ),
        ];
        for (window_name, objectives, credited_before_start) in cases {
            let id = QuestId::new(window_name);
            let quest = defeat_fixture_quest(window_name, "Action(RecoveredCore)", objectives);
            let mut journal = fixture_journal(vec![quest]);
            let place_a = ContentId::new("place_a");

            journal.record_defeat(place_a);
            assert_eq!(
                journal.defeat_satisfied(id, "prep"),
                credited_before_start && window_name == "always",
                "{window_name}: only the Always window credits the prep objective itself"
            );
            journal.record(QuestAction::RecoveredCore);
            if window_name == "always" {
                assert!(
                    journal.is_complete(id),
                    "always: the pre-start defeat settles on acceptance"
                );
                continue;
            }
            assert_eq!(
                journal.defeat_count(id, "hunt"),
                0,
                "{window_name}: the pre-start defeat never counts"
            );
            // A kill during the earlier objective counts for
            // FromQuestStart (credited early) but not for a fresh hunt.
            journal.record_defeat(place_a);
            if window_name == "from_start" {
                assert!(journal.defeat_satisfied(id, "hunt"));
            } else {
                assert_eq!(journal.defeat_count(id, "hunt"), 0);
            }
            journal.record(QuestAction::EnteredRelay);
            if window_name == "from_start" {
                assert!(journal.is_complete(id), "from_start: early credit settles");
            } else {
                assert_eq!(journal.status(id), Some(QuestStatus::Active));
                journal.record_defeat(place_a);
                journal.record_defeat(place_a);
                assert!(
                    journal.is_complete(id),
                    "fresh: a current-objective defeat counts once"
                );
            }
        }
    }

    #[test]
    fn fresh_defeat_credit_resets_when_its_objective_is_reentered() {
        let objectives = r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: Action(EnteredRelay), to: Objective("hunt"))]),
               (id: "hunt", title: "Hunt", directions: "Go.",
                transitions: [
                    (when: Defeated(placements: ["place_a", "place_b"], window: CurrentObjective), to: Complete),
                    (when: Action(ReadSurveyLog), to: Objective("prep")),
                ])"#;
        let quest = defeat_fixture_quest("fresh_reset", "SessionStart", objectives);
        let id = quest.id;
        let mut journal = fixture_journal(vec![quest]);

        journal.record(QuestAction::EnteredRelay);
        journal.record_defeat(ContentId::new("place_a"));
        assert_eq!(journal.defeat_count(id, "hunt"), 1);
        journal.record(QuestAction::ReadSurveyLog);
        journal.record(QuestAction::EnteredRelay);
        assert_eq!(
            journal.defeat_count(id, "hunt"),
            0,
            "re-entering the objective starts the fresh count over"
        );
        journal.record_defeat(ContentId::new("place_b"));
        assert!(!journal.is_complete(id));
        journal.record_defeat(ContentId::new("place_a"));
        assert!(journal.is_complete(id));
    }

    #[test]
    fn two_quests_credit_one_defeat_independently() {
        let mut journal = fixture_journal(vec![
            defeat_fixture_quest(
                "first_hunt",
                "Action(RecoveredCore)",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Defeated(placements: ["place_a"], window: Always), to: Complete)])"#,
            ),
            defeat_fixture_quest(
                "second_hunt",
                "Action(EnteredRelay)",
                r#"(id: "prep", title: "Prep", directions: "Go.",
                    transitions: [(when: Defeated(placements: ["place_a"], window: Always), to: Complete)])"#,
            ),
        ]);
        let first = QuestId::new("first_hunt");
        let second = QuestId::new("second_hunt");
        let place_a = ContentId::new("place_a");

        journal.record_defeat(place_a);
        journal.record_defeat(place_a);
        assert_eq!(journal.defeat_count(first, "prep"), 1);
        assert_eq!(journal.defeat_count(second, "prep"), 1);

        journal.record(QuestAction::RecoveredCore);
        assert!(journal.is_complete(first));
        assert_eq!(journal.status(second), None);
        assert!(journal.defeat_satisfied(second, "prep"));

        journal.record(QuestAction::EnteredRelay);
        assert!(journal.is_complete(second));
    }

    #[test]
    fn restore_reconciles_always_history_without_crediting_cavern_history() {
        let mut journal = test_journal();
        let storeroom = inn_storeroom(&journal);
        let cavern = journal
            .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
            .expect("cavern defeat requirement")
            .placements;
        let defeated: BTreeSet<ContentId> = cavern.iter().copied().chain([storeroom]).collect();
        journal.sync_defeat_history(&defeated);
        assert_eq!(
            journal.defeat_count(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE),
            1,
            "eligible inn history reconciles on restore"
        );
        assert_eq!(
            journal.defeat_count(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
            0,
            "pre-acceptance cavern deaths never credit retroactively"
        );
    }

    #[test]
    fn saved_defeat_credit_rejects_unknown_placements() {
        let journal = test_journal();
        let mut saved = journal.snapshot();
        saved
            .defeat_credit
            .entry("contain_the_hushcaps".to_owned())
            .or_default()
            .entry("defeat_hushcaps".to_owned())
            .or_default()
            .insert("nowhere_hushcap".to_owned());
        let error =
            restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .map(|_| ())
                .expect_err("saved credit for an unnamed placement must be rejected");
        assert!(error.contains("nowhere_hushcap"), "{error}");
    }

    const FOOTING_STEPS: [QuestAction; 6] = [
        QuestAction::RanToBeacon,
        QuestAction::SprintedToDummy,
        QuestAction::DodgedBesideDummy,
        QuestAction::ReachedTrainingGround,
        QuestAction::JumpedNarrowFissure,
        QuestAction::SprintJumpedWideFissure,
    ];

    fn journal_accepting_footing() -> QuestJournal {
        let mut journal = test_journal();
        journal.record_fact(FactId::new("accepted_find_your_footing"));
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert_eq!(journal.take_completion_xp(), 0);
        journal
    }

    /// Record the first `steps` exercises in order, draining any XP
    /// so callers assert on the returned total.
    fn advance_footing(journal: &mut QuestJournal, steps: usize) -> u64 {
        let mut total = 0;
        for action in FOOTING_STEPS[..steps].iter().copied() {
            journal.record(action);
            total += journal.take_completion_xp();
        }
        total
    }

    fn footing_progress(journal: &QuestJournal) -> &QuestProgress {
        &journal.progress[&FIND_YOUR_FOOTING]
    }

    #[test]
    fn footing_drill_pays_once_at_the_report_after_the_ordered_exercises() {
        let reward = test_journal()
            .completion_reward(FIND_YOUR_FOOTING)
            .expect("footing reward");
        let mut journal = test_journal();

        // Nothing counts before Orren's offer is explicitly accepted,
        // and recording exercises early earns no retroactive credit:
        // each objective wants a fresh action while it is current.
        for action in FOOTING_STEPS {
            journal.record(action);
        }
        assert_eq!(journal.status(FIND_YOUR_FOOTING), None);
        assert_eq!(journal.take_completion_xp(), 0);
        assert!(
            journal.can_start_on_fact(FIND_YOUR_FOOTING, FactId::new("accepted_find_your_footing")),
            "explicit acceptance is the only start"
        );

        journal.record_fact(FactId::new("accepted_find_your_footing"));
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.is_tracked(FIND_YOUR_FOOTING));
        assert!(journal.expects(QuestAction::RanToBeacon));

        // Out-of-order and duplicate actions never skip a step, and
        // no exercise pays before the report.
        journal.record(QuestAction::SprintJumpedWideFissure);
        assert!(journal.expects(QuestAction::RanToBeacon));
        for (index, action) in FOOTING_STEPS[..].iter().copied().enumerate() {
            journal.record(action);
            journal.record(action);
            assert_eq!(
                footing_progress(&journal).completed.len(),
                index + 2,
                "step {action:?} credits exactly its own objective after speak_to_orren"
            );
            assert_eq!(journal.take_completion_xp(), 0);
        }

        // Only the valid report at the final objective pays, once.
        assert!(journal.expects_fact(FactId::new("reported_find_your_footing")));
        journal.record_fact(FactId::new("reported_find_your_footing"));
        assert!(journal.is_complete(FIND_YOUR_FOOTING));
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record_fact(FactId::new("reported_find_your_footing"));
        journal.record_fact(FactId::new("accepted_find_your_footing"));
        assert_eq!(
            journal.take_completion_xp(),
            0,
            "repeated reports and re-acceptance pay nothing"
        );
    }

    /// A second quest opts in through data alone: the declaration
    /// blocks starts while the alarm stands, clearing restores
    /// eligibility (even for a start recorded while blocked),
    /// raising it fails only declared active quests with the
    /// authored reason, completed quests stand, and quests
    /// without the declaration are unaffected throughout,
    /// including across restore and rollback.
    #[test]
    fn guard_hostility_declaration_drives_start_blocking_and_active_failure() {
        let declared: QuestDefinition = ron::from_str(
            r#"(
            id: "hostile_fixture", title: "Fixture", summary: "s", completion: "c",
            completion_xp: 10,
            guard_hostility: Some("The guards turned hostile."),
            starts_when: [HasFact("accepted_hostile_fixture")],
            first_objective: "step",
            objectives: [(id: "step", title: "Step", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)])],
        )"#,
        )
        .expect("fixture quest parses");
        let plain: QuestDefinition = ron::from_str(
            r#"(
            id: "plain_fixture", title: "Fixture", summary: "s", completion: "c",
            completion_xp: 10,
            starts_when: [HasFact("accepted_plain_fixture")],
            first_objective: "step",
            objectives: [(id: "step", title: "Step", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)])],
        )"#,
        )
        .expect("fixture quest parses");
        let declared_id = declared.id;
        let plain_id = plain.id;
        let accepted_declared = FactId::new("accepted_hostile_fixture");
        let accepted_plain = FactId::new("accepted_plain_fixture");

        // Blocked acceptance while hostile; a quest without the
        // declaration starts anyway. Clearing the alarm restores
        // eligibility even though the start fact was recorded
        // while blocked.
        let mut journal = fixture_journal(vec![declared.clone(), plain.clone()]);
        journal.sync_guard_hostility(true);
        assert!(
            !journal.can_start_on_fact(declared_id, accepted_declared),
            "hostility blocks the declared quest's offer"
        );
        assert!(journal.can_start_on_fact(plain_id, accepted_plain));
        journal.record_fact(accepted_plain);
        assert_eq!(
            journal.status(plain_id),
            Some(QuestStatus::Active),
            "undeclared quests are unaffected by hostility"
        );
        journal.record_fact(accepted_declared);
        assert_eq!(journal.status(declared_id), None, "the start is blocked");
        journal.sync_guard_hostility(false);
        assert_eq!(
            journal.status(declared_id),
            Some(QuestStatus::Active),
            "clearing restores eligibility without a new acceptance"
        );

        // Hostility while active fails only the declared quest,
        // with its authored reason; repeating the alarm is a no-op.
        journal.sync_guard_hostility(true);
        assert_eq!(
            journal.status(declared_id),
            Some(QuestStatus::Failed),
            "the declared active quest fails"
        );
        let authored_reason = declared
            .guard_hostility
            .as_deref()
            .expect("the fixture declares its reason");
        assert!(
            matches!(&journal.progress[&declared_id].outcome, QuestOutcome::Failed(r) if r.as_str() == authored_reason),
            "the authored reason is recorded"
        );
        assert_eq!(
            journal.status(plain_id),
            Some(QuestStatus::Active),
            "the undeclared active quest is untouched"
        );
        journal.sync_guard_hostility(false);
        assert_eq!(
            journal.status(declared_id),
            Some(QuestStatus::Failed),
            "clearing never resurrects a failed quest"
        );

        // Hostility after completion leaves the completed quest.
        let mut journal = fixture_journal(vec![declared.clone()]);
        journal.record_fact(accepted_declared);
        journal.record(QuestAction::RanToBeacon);
        assert!(journal.is_complete(declared_id));
        assert_eq!(journal.take_completion_xp(), 10);
        journal.sync_guard_hostility(true);
        assert!(journal.is_complete(declared_id));

        // Restore both ways: a friendly checkpoint taken before the
        // failure rolls back to the active drill, and seeding the
        // hostile mirror from a checkpoint fails it again.
        let mut journal = fixture_journal(vec![declared]);
        journal.record_fact(accepted_declared);
        let friendly = journal.snapshot();
        journal.sync_guard_hostility(true);
        assert_eq!(journal.status(declared_id), Some(QuestStatus::Failed));
        let catalog = journal.catalog.clone();
        let fixture_facts: FactCatalog = ron::from_str(
            r#"[(id: "accepted_hostile_fixture", description: "x"), (id: "accepted_plain_fixture", description: "x")]"#,
        )
        .expect("fixture facts parse");
        let restore = |saved: &SavedJournal| {
            QuestJournal::from_snapshot(
                catalog.clone(),
                WorldLayout::Campaign,
                saved,
                &crate::content::test_npcs(),
                &fixture_facts,
            )
            .expect("fixture checkpoint restores")
        };
        let mut rolled_back = restore(&friendly);
        assert_eq!(rolled_back.status(declared_id), Some(QuestStatus::Active));
        assert!(!rolled_back.guard_hostile());
        rolled_back.sync_guard_hostility(true);
        assert_eq!(
            rolled_back.status(declared_id),
            Some(QuestStatus::Failed),
            "a hostile checkpoint fails the declared quest on seeding"
        );
        let friendly_again = restore(&friendly);
        assert_eq!(
            friendly_again.status(declared_id),
            Some(QuestStatus::Active)
        );
        assert!(!friendly_again.guard_hostile());
    }

    /// Seeding checkpoint hostility and deaths settles only once both
    /// are recorded: the hostility failure of the declared quest must
    /// not settle-start a dependent quest whose dependency is already
    /// dead in the same checkpoint.
    #[test]
    fn seeding_hostility_and_deaths_together_never_starts_a_dead_dependent() {
        let declared: QuestDefinition = ron::from_str(
            r#"(
            id: "hostile_seed_fixture", title: "Fixture", summary: "s", completion: "c",
            completion_xp: 10,
            guard_hostility: Some("The guards turned hostile."),
            starts_when: [HasFact("accepted_hostile_seed")],
            first_objective: "step",
            objectives: [(id: "step", title: "Step", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)])],
        )"#,
        )
        .expect("fixture quest parses");
        let dependent: QuestDefinition = ron::from_str(
            r#"(
            id: "dead_dependent_fixture", title: "Fixture", summary: "s", completion: "c",
            completion_xp: 10,
            depends_on: ["orla"],
            starts_when: [HasFact("accepted_hostile_seed")],
            first_objective: "step",
            objectives: [(id: "step", title: "Step", directions: "Go.",
                transitions: [(when: Action(RanToBeacon), to: Complete)])],
        )"#,
        )
        .expect("fixture quest parses");
        let declared_id = declared.id;
        let dependent_id = dependent.id;

        // A save taken while the declared quest was active, before the
        // dependent quest existed in the catalog: its start fact is
        // recorded but it has not started.
        let mut staged = fixture_journal(vec![declared.clone()]);
        staged.record_fact(FactId::new("accepted_hostile_seed"));
        assert_eq!(staged.status(declared_id), Some(QuestStatus::Active));
        let saved = staged.snapshot();
        let fixture_facts: FactCatalog =
            ron::from_str(r#"[(id: "accepted_hostile_seed", description: "x")]"#)
                .expect("fixture facts parse");
        let catalog = fixture_journal(vec![declared.clone(), dependent.clone()]).catalog;
        let restore = || {
            QuestJournal::from_snapshot(
                catalog.clone(),
                WorldLayout::Campaign,
                &saved,
                &crate::content::test_npcs(),
                &fixture_facts,
            )
            .expect("fixture checkpoint restores")
        };

        // Hostile checkpoint, Orla dead: the declared quest fails and
        // the single settle must not start the dependent quest.
        let mut seeded = restore();
        seeded.seed_hostility_and_dead_npcs(true, [NpcId::Orla]);
        assert_eq!(seeded.status(declared_id), Some(QuestStatus::Failed));
        assert_eq!(
            seeded.status(dependent_id),
            None,
            "the dead dependency blocks the dependent start in the same settle"
        );

        // Sensitivity control: without the death seeded, the same
        // settle does start the dependent quest.
        let mut unseeded = restore();
        unseeded.seed_hostility_and_dead_npcs(true, std::iter::empty());
        assert_eq!(unseeded.status(declared_id), Some(QuestStatus::Failed));
        assert_eq!(
            unseeded.status(dependent_id),
            Some(QuestStatus::Active),
            "the start fact alone would have started it"
        );
    }

    #[test]
    fn footing_snapshots_restore_mid_drill_completion_and_hostile_failure_together() {
        let reward = test_journal()
            .completion_reward(FIND_YOUR_FOOTING)
            .expect("footing reward");
        let mut journal = journal_accepting_footing();
        assert_eq!(advance_footing(&mut journal, 3), 0);
        assert!(journal.is_tracked(FIND_YOUR_FOOTING));
        let mid_drill = journal.snapshot();
        assert!(
            mid_drill
                .tracked
                .iter()
                .any(|id| id == FIND_YOUR_FOOTING.key()),
            "tracking rides in the checkpoint beside the steps"
        );

        let mut restored = restore_test_journal(&mid_drill);
        assert_eq!(
            restored.status(FIND_YOUR_FOOTING),
            Some(QuestStatus::Active)
        );
        assert_eq!(footing_progress(&restored).completed, [0, 1, 2, 3]);
        assert!(restored.expects(QuestAction::ReachedTrainingGround));
        assert!(restored.is_tracked(FIND_YOUR_FOOTING));
        assert_eq!(restored.take_completion_xp(), 0);

        // Drive the restored drill to its report from its restored
        // step and pay exactly once.
        let mut restored = restore_test_journal(&mid_drill);
        for action in FOOTING_STEPS[3..].iter().copied() {
            restored.record(action);
            assert_eq!(restored.take_completion_xp(), 0);
        }
        restored.record_fact(FactId::new("reported_find_your_footing"));
        assert!(restored.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(restored.take_completion_xp(), reward);
        restored.record_fact(FactId::new("reported_find_your_footing"));
        assert_eq!(restored.take_completion_xp(), 0);

        let completed = restore_test_journal(&restored.snapshot());
        assert!(completed.is_complete(FIND_YOUR_FOOTING));
        assert!(!completed.is_tracked(FIND_YOUR_FOOTING));

        journal.sync_guard_hostility(true);
        // A checkpoint saved after the failure restores the failure,
        // and re-syncing its hostility cannot reopen the drill.
        let failed = restore_test_journal(&journal.snapshot());
        assert_eq!(failed.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        let mut failed = failed;
        failed.sync_guard_hostility(true);
        failed.record_fact(FactId::new("reported_find_your_footing"));
        assert_eq!(failed.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert_eq!(failed.take_completion_xp(), 0);
    }

    #[test]
    fn the_guard_alarm_reaction_fails_the_drill_and_a_restored_journal_resyncs() {
        let mut journal = journal_accepting_footing();
        assert_eq!(advance_footing(&mut journal, 1), 0);
        let friendly = journal.snapshot();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(GameState::Playing)
            .add_message::<ActorDefeated>()
            .insert_resource(Hostility::default())
            .insert_resource(journal)
            .add_systems(
                Update,
                react_to_guard_hostility.run_if(in_state(GameState::Playing)),
            );
        app.world_mut()
            .resource_mut::<Hostility>()
            .raise(OUTPOST_GROUP);
        app.update();
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));

        // Rollback replaces the journal with the friendly checkpoint's
        // own and clears the alarm: the restored drill is active again
        // and the reaction re-derives its state from the pair.
        let restored = restore_test_journal(&friendly);
        app.world_mut().insert_resource(Hostility::default());
        app.world_mut().insert_resource(restored);
        app.update();
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::SprintedToDummy));
        assert!(journal.is_tracked(FIND_YOUR_FOOTING));
    }

    #[test]
    fn quest_snapshot_survives_catalog_reordering_and_rejects_missing_objectives() {
        let mut journal = test_journal();
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        let mut saved = journal.snapshot();
        let mut catalog = journal.catalog;
        catalog.quests_mut().reverse();
        for quest in catalog.quests_mut() {
            quest.objectives.reverse();
        }
        let mut restored =
            restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("quest IDs and objective IDs are independent of order");
        assert!(restored.expects_fact(FactId::new("returned_beacon_core")));
        restored.record_fact(FactId::new("returned_beacon_core"));
        assert!(restored.beacon_powered());

        saved
            .progress
            .get_mut(LAST_LIGHT.key())
            .expect("Last Light saved")
            .outcome = SavedOutcome::Active("removed_objective".into());
        assert!(restore_test_journal_from(catalog, WorldLayout::Campaign, &saved).is_err());
    }

    #[test]
    fn only_new_completions_award_xp_after_partial_progress_failure_or_loading() {
        let mut journal = test_journal();
        journal.record_fact(FactId::new("returned_beacon_core"));
        journal.record(QuestAction::RecoveredCore);
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record(QuestAction::AttackedNemi);
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
        assert_eq!(journal.take_completion_xp(), 0);

        let active_checkpoint = journal.snapshot();
        journal.record(QuestAction::InstalledCore);
        journal.record(QuestAction::InstalledCore);
        assert_eq!(journal.take_completion_xp(), 70);
        assert_eq!(journal.take_completion_xp(), 0);

        let completed_checkpoint = journal.snapshot();
        let mut restored = restore_test_journal_from(
            journal.catalog.clone(),
            WorldLayout::Campaign,
            &completed_checkpoint,
        )
        .expect("completed quest checkpoint");
        assert!(restored.is_complete(RELIGHT_BEACON));
        restored.record(QuestAction::InstalledCore);
        assert_eq!(restored.take_completion_xp(), 0);

        let mut restored =
            restore_test_journal_from(journal.catalog, WorldLayout::Campaign, &active_checkpoint)
                .expect("active quest checkpoint");
        assert_eq!(restored.take_completion_xp(), 0);
        restored.record(QuestAction::InstalledCore);
        assert_eq!(restored.take_completion_xp(), 70);
    }

    #[test]
    fn a_completion_that_settles_a_dependent_quest_awards_both_rewards() {
        let mut catalog = test_journal().catalog;
        let relay = catalog
            .quests_mut()
            .iter_mut()
            .find(|quest| quest.id == OLD_RELAY)
            .expect("Old Relay");
        let transition = &mut relay.objectives[0].transitions[0];
        transition.to = Destination::Complete;
        transition.credit = false;
        catalog
            .validate()
            .expect("completion based on a quest dependency is valid");
        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(journal.is_complete(OLD_RELAY));
        assert_eq!(journal.take_completion_xp(), 190);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn early_core_recovery_credits_the_objective_without_skipping_the_meeting() {
        let mut journal = test_journal();
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::RecoveredCore);
        assert!(journal.expects_fact(crate::quest::TALKED_TO_NEMI));
        assert!(!journal.expects_fact(FactId::new("returned_beacon_core")));
        assert!(!journal.beacon_powered());
        assert_eq!(journal.progress[&LAST_LIGHT].completed, [1]);

        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        assert!(journal.expects_fact(FactId::new("returned_beacon_core")));
        assert!(!journal.beacon_powered());
        assert_eq!(journal.progress[&LAST_LIGHT].completed, [1, 0]);

        journal.record_fact(FactId::new("returned_beacon_core"));
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.beacon_powered());
        assert_eq!(journal.progress[&LAST_LIGHT].completed, [1, 0, 2]);
    }

    #[test]
    fn early_hatch_discovery_runs_alongside_last_light_and_keeps_relay_steps_in_order() {
        let mut journal = test_journal();
        journal.record(QuestAction::InspectedSealedHatch);
        journal.record(QuestAction::InspectedSealedHatch);
        journal.record(QuestAction::EnteredRelay);
        assert_eq!(
            journal
                .entries()
                .map(|(_, progress)| progress.completed.len())
                .collect::<Vec<_>>(),
            [0, 0]
        );
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        assert_eq!(
            journal
                .entries()
                .map(|(_, progress)| progress.completed.len())
                .collect::<Vec<_>>(),
            [1, 0]
        );
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::RecoveredCore);
        assert!(!journal.is_complete(LAST_LIGHT));
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(journal.expects(QuestAction::EnteredRelay));
        journal.record(QuestAction::EnteredRelay);
        journal.record(QuestAction::ReadSurveyLog);
        assert!(!journal.is_complete(OLD_RELAY));
        journal.record(QuestAction::OpenedArchiveGate);
        journal.record(QuestAction::ReadSurveyLog);
        journal.record(QuestAction::ReadSurveyLog);
        assert!(journal.is_complete(OLD_RELAY));
        assert_eq!(journal.entries().count(), 3);
    }

    /// A journal where the player slept before either beacon route,
    /// then restored the beacon by that route.
    fn beacon_route_journal(solo_route: bool) -> QuestJournal {
        let mut journal = test_journal();
        journal.record(QuestAction::RestedAtBed);
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            None,
            "sleeping before the beacon cannot pre-complete the rest quest"
        );
        if solo_route {
            for action in [
                QuestAction::AttackedNemi,
                QuestAction::RecoveredCore,
                QuestAction::InstalledCore,
            ] {
                journal.record(action);
            }
        } else {
            journal.record_fact(crate::quest::TALKED_TO_NEMI);
            journal.record(QuestAction::RecoveredCore);
            journal.record_fact(FactId::new("returned_beacon_core"));
        }
        journal
    }

    #[test]
    fn rest_quest_starts_once_beside_the_relay_from_either_beacon_route() {
        let expected_xp = u64::from(
            test_journal()
                .catalog
                .completion_xp(REST_BEFORE_THE_RELAY)
                .expect("rest quest XP"),
        );
        for solo_route in [false, true] {
            let mut journal = beacon_route_journal(solo_route);
            assert!(journal.beacon_powered());
            assert_eq!(
                journal.status(REST_BEFORE_THE_RELAY),
                Some(QuestStatus::Active),
                "the rest quest must open alongside the Relay objective"
            );
            assert_eq!(
                journal
                    .entries()
                    .filter(|(quest, _)| quest.id == REST_BEFORE_THE_RELAY)
                    .count(),
                1,
                "the rest quest starts exactly once"
            );
            assert!(
                journal.expects(QuestAction::EnteredRelay),
                "the powered hatch stays usable at once, before any rest"
            );
            journal.take_completion_xp();
            // Re-recording the beacon finale must not restart the
            // rest quest or pay its reward a second time.
            if solo_route {
                journal.record(QuestAction::InstalledCore);
            } else {
                journal.record_fact(FactId::new("returned_beacon_core"));
            }
            assert_eq!(
                journal.status(REST_BEFORE_THE_RELAY),
                Some(QuestStatus::Active)
            );
            assert_eq!(journal.take_completion_xp(), 0);
            journal.record(QuestAction::RestedAtBed);
            assert!(journal.is_complete(REST_BEFORE_THE_RELAY));
            assert_eq!(journal.take_completion_xp(), expected_xp);
            journal.record(QuestAction::RestedAtBed);
            assert_eq!(journal.take_completion_xp(), 0);
        }
    }

    #[test]
    fn attack_before_conversation_opens_the_solo_route_and_keeps_relay_waiting() {
        let mut journal = test_journal();
        journal.record(QuestAction::InspectedSealedHatch);
        journal.record(QuestAction::AttackedNemi);
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
        assert_eq!(journal.status(RELIGHT_BEACON), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::RecoveredCore));
        assert!(!journal.expects(QuestAction::EnteredRelay));
        assert!(!journal.beacon_powered());

        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::InstalledCore);
        assert!(journal.beacon_powered());
        assert!(journal.expects(QuestAction::EnteredRelay));
        assert!(journal.is_complete(RELIGHT_BEACON));
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
    }

    #[test]
    fn attack_with_a_core_skips_solo_recovery_and_keeps_actual_objective_history() {
        let mut journal = test_journal();
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::AttackedNemi);
        journal.record(QuestAction::AttackedNemi);
        let last_light = journal.progress.get(&LAST_LIGHT).expect("started quest");
        assert_eq!(last_light.completed, [0, 1]);
        assert!(
            matches!(&last_light.outcome, QuestOutcome::Failed(reason) if reason.contains("attacked Nemi"))
        );
        assert!(journal.expects(QuestAction::InstalledCore));
        assert!(!journal.expects_fact(FactId::new("returned_beacon_core")));
        journal.record(QuestAction::InstalledCore);
        assert_eq!(
            journal
                .progress
                .get(&RELIGHT_BEACON)
                .expect("solo quest")
                .completed,
            [1]
        );
        assert!(journal.expects(QuestAction::EnteredRelay));
    }

    #[test]
    fn attack_after_early_recovery_opens_the_solo_route_at_installation() {
        let mut journal = test_journal();
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::AttackedNemi);

        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Failed));
        assert_eq!(journal.progress[&LAST_LIGHT].completed, [1]);
        assert!(journal.progress[&RELIGHT_BEACON].completed.is_empty());
        assert!(journal.expects(QuestAction::InstalledCore));
        assert!(!journal.beacon_powered());

        journal.record(QuestAction::InstalledCore);
        assert!(journal.is_complete(RELIGHT_BEACON));
        assert!(journal.expects(QuestAction::EnteredRelay));
    }

    #[test]
    fn attack_after_turn_in_preserves_the_completed_quest_and_power() {
        let mut journal = test_journal();
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        journal.record(QuestAction::AttackedNemi);
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(journal.beacon_powered());
        assert!(journal.expects(QuestAction::EnteredRelay));
        assert_eq!(journal.status(RELIGHT_BEACON), None);
    }

    #[test]
    fn objective_edges_can_branch_to_different_outcomes() {
        let mut catalog = test_journal().catalog;
        let transition = Transition {
            when: Condition::Action(QuestAction::InspectedSealedHatch),
            to: Destination::Fail("Example outcome".into()),
            credit: false,
            credit_early: false,
        };
        catalog.quests_mut()[0].objectives[0]
            .transitions
            .push(transition);
        catalog.validate().expect("valid branch");
        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        journal.record(QuestAction::InspectedSealedHatch);
        let progress = journal.progress.get(&LAST_LIGHT).expect("started quest");
        assert_eq!(
            progress.outcome,
            QuestOutcome::Failed("Example outcome".into())
        );
        assert!(progress.completed.is_empty());
    }

    fn quest_in(journal: &QuestJournal, id: QuestId) -> &QuestDefinition {
        journal
            .catalog
            .iter()
            .find(|quest| quest.id == id)
            .expect("fixture quest")
    }

    fn credited_objective_ids(journal: &QuestJournal, id: QuestId) -> Vec<&str> {
        let objectives = &quest_in(journal, id).objectives;
        let mut credited: Vec<&str> = journal.progress[&id]
            .completed
            .iter()
            .map(|&index| objectives[index].id.as_str())
            .collect();
        credited.sort_unstable();
        credited
    }

    fn active_objective_id(journal: &QuestJournal, id: QuestId) -> &str {
        match &journal.progress[&id].outcome {
            QuestOutcome::Active(index) => quest_in(journal, id).objectives[*index].id.as_str(),
            outcome => panic!("fixture quest should be active, got {outcome:?}"),
        }
    }

    #[test]
    fn early_credit_fixture_validates_and_settle_credits_before_activation() {
        let id = QuestId::new("graph_early_credit");
        let recover = graph_objective(
            "recover",
            vec![
                graph_transition(
                    Condition::Action(QuestAction::RecoveredCore),
                    Destination::Objective("finish".into()),
                ),
                Transition {
                    when: Condition::Occurred(QuestAction::RecoveredCore),
                    to: Destination::Objective("finish".into()),
                    credit: true,
                    credit_early: true,
                },
            ],
        );
        let mut quest = graph_quest(
            "step",
            vec![
                graph_objective(
                    "step",
                    vec![graph_transition(
                        Condition::HasFact(TALKED_TO_NEMI),
                        Destination::Objective("recover".into()),
                    )],
                ),
                recover,
                graph_objective(
                    "finish",
                    vec![graph_transition(
                        Condition::HasFact(FactId::new("returned_beacon_core")),
                        Destination::Complete,
                    )],
                ),
            ],
        );
        quest.id = id;
        // Structural analysis agrees with gameplay: settling credits the
        // future objective before activation, then advances through it.
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest);
        catalog.validate().expect("fixture catalog validates");
        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        journal.record(QuestAction::RecoveredCore);
        assert_eq!(journal.status(id), Some(QuestStatus::Active));
        assert_eq!(active_objective_id(&journal, id), "step");
        assert_eq!(
            credited_objective_ids(&journal, id),
            ["recover"],
            "recover credited before activation"
        );
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        assert_eq!(
            active_objective_id(&journal, id),
            "finish",
            "settling advances through the credited objective"
        );
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.is_complete(id));
    }

    fn quest_with_dependency(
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

    #[test]
    fn a_quest_with_partial_craft_credit_stays_loadable_after_tovan_dies() {
        let mut catalog = test_journal().catalog;
        let id = QuestId::new("partial_craft");
        let mut quest = quest_with_dependency(id, vec![Condition::SessionStart], false);
        quest.objectives[0].transitions[0].when = Condition::Crafted {
            item: ItemKind::MethanePouch,
            quantity: 2,
        };
        catalog.quests_mut().push(quest);
        catalog.validate().expect("valid crafting quest");

        let mut journal =
            QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
        journal.record_craft(ItemKind::MethanePouch, 1);
        assert_eq!(journal.status(id), Some(QuestStatus::Active));
        assert_eq!(journal.progress[&id].crafted, 1);

        assert!(!journal.record_npc_death(NpcId::Tovan, "Tovan"));
        assert_eq!(journal.status(id), Some(QuestStatus::Failed));
        assert_eq!(journal.take_completion_xp(), 0);

        let encoded = bitcode::encode(&journal.snapshot());
        let snapshot = bitcode::decode(&encoded).expect("saved quest journal decodes");
        let restored = restore_test_journal_from(catalog, WorldLayout::Campaign, &snapshot)
            .expect("a failed quest's former craft credit must not invalidate the save");
        assert_eq!(restored.status(id), Some(QuestStatus::Failed));
        assert_eq!(restored.progress[&id].crafted, 0);
    }

    #[test]
    fn critical_active_quest_fails_and_triggers_doom_when_depended_npc_dies() {
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest_with_dependency(
            QuestId::new("tovan_critical"),
            vec![Condition::SessionStart],
            true,
        ));
        catalog.validate().expect("valid critical quest");

        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        assert_eq!(
            journal.status(QuestId::new("tovan_critical")),
            Some(QuestStatus::Active)
        );

        let doom = journal.record_npc_death(NpcId::Tovan, "Tovan");
        assert!(doom);
        assert_eq!(
            journal.status(QuestId::new("tovan_critical")),
            Some(QuestStatus::Failed)
        );
    }

    #[test]
    fn critical_untaken_quest_triggers_doom_without_journal_entry_when_depended_npc_dies() {
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest_with_dependency(
            QuestId::new("tovan_critical"),
            vec![Condition::HasFact(TALKED_TO_NEMI)],
            true,
        ));
        catalog.validate().expect("valid critical quest");

        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        assert_eq!(journal.status(QuestId::new("tovan_critical")), None);

        let doom = journal.record_npc_death(NpcId::Tovan, "Tovan");
        assert!(doom);
        assert_eq!(journal.status(QuestId::new("tovan_critical")), None);

        // Even if the trigger action happens afterwards, the quest is never offered.
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        assert_eq!(journal.status(QuestId::new("tovan_critical")), None);
    }

    #[test]
    fn shared_death_path_fails_quest_and_shows_doom_notice() {
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().push(quest_with_dependency(
            QuestId::new("tovan_critical"),
            vec![Condition::SessionStart],
            true,
        ));
        let journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        let dialogue_catalog = crate::dialogue::test_catalog();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(GameState::Playing)
            .add_message::<ActorDefeated>()
            .insert_resource(journal)
            .insert_resource(crate::content::test_npcs())
            .insert_resource(dialogue_catalog.clone())
            .init_resource::<Dialogue>()
            .add_systems(
                Update,
                react_to_npc_deaths.run_if(in_state(GameState::Playing)),
            );

        let tovan = app.world_mut().spawn(NpcId::Tovan).id();
        app.world_mut().write_message(ActorDefeated(tovan));
        app.update();

        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(
            journal.status(QuestId::new("tovan_critical")),
            Some(QuestStatus::Failed)
        );
        let dialogue = app.world().resource::<Dialogue>();
        assert_eq!(
            dialogue.text(),
            Some(dialogue_catalog.notice_text(NoticeId::QuestMainThreadBroken))
        );
    }

    #[test]
    fn worm_nest_quest_activates_without_relay_or_beacon_and_awards_xp_once() {
        let mut arena = QuestJournal::new_with_auto_track(
            test_journal().catalog,
            WorldLayout::SmokeArena,
            true,
        );
        arena.sync_discovered_locations([ContentId::new("worm_nest")]);
        arena.record(QuestAction::EnteredWormNest);
        arena.record(QuestAction::SightedBroodmother);
        arena.record(QuestAction::DefeatedBroodmother);
        assert_eq!(arena.status(WORM_NEST), None);
        assert_eq!(arena.take_completion_xp(), 0);

        let mut journal = test_journal();
        assert_eq!(journal.status(WORM_NEST), None);
        // Out-of-order sighting before entry does not activate or skip Enter.
        journal.sync_discovered_locations([ContentId::new("worm_nest")]);
        assert_eq!(journal.status(WORM_NEST), Some(QuestStatus::Active));
        assert_eq!(
            journal.progress[&WORM_NEST].outcome,
            QuestOutcome::Active(0)
        );
        assert_eq!(journal.take_completion_xp(), 0);

        journal.record(QuestAction::DefeatedBroodmother);
        assert_eq!(
            journal.progress[&WORM_NEST].outcome,
            QuestOutcome::Active(0)
        );
        assert!(journal.progress[&WORM_NEST].completed.is_empty());

        let mut fresh = test_journal();
        fresh.sync_discovered_locations([ContentId::new("worm_nest")]);
        assert_eq!(fresh.progress[&WORM_NEST].outcome, QuestOutcome::Active(0));

        fresh.record(QuestAction::EnteredWormNest);
        assert_eq!(fresh.progress[&WORM_NEST].outcome, QuestOutcome::Active(1));
        assert_eq!(fresh.progress[&WORM_NEST].completed, [0]);

        fresh.record(QuestAction::SightedBroodmother);
        assert_eq!(fresh.progress[&WORM_NEST].outcome, QuestOutcome::Active(2));
        assert_eq!(fresh.progress[&WORM_NEST].completed, [0, 1]);
        assert_eq!(fresh.take_completion_xp(), 0);

        let expected_xp = u64::from(
            fresh
                .catalog
                .completion_xp(WORM_NEST)
                .expect("worm_nest XP"),
        );
        fresh.record(QuestAction::DefeatedBroodmother);
        assert_eq!(fresh.status(WORM_NEST), Some(QuestStatus::Completed));
        assert_eq!(fresh.progress[&WORM_NEST].completed, [0, 1, 2]);
        assert_eq!(fresh.take_completion_xp(), expected_xp);

        fresh.record(QuestAction::DefeatedBroodmother);
        assert_eq!(fresh.take_completion_xp(), 0);
    }

    #[test]
    fn beacon_effects_track_the_journal_revision() {
        let mut app = App::new();
        app.add_message::<ActorDefeated>();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            QuestPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_asset::<StandardMaterial>()
        .insert_resource(crate::content::test_npcs())
        .insert_resource(test_journal());
        let beacon = app
            .world_mut()
            .spawn((
                Beacon,
                PointLight {
                    intensity: 0.0,
                    ..default()
                },
            ))
            .id();
        app.update();

        // Drift introduced without a journal change is left alone.
        app.world_mut()
            .get_mut::<PointLight>(beacon)
            .expect("beacon light")
            .intensity = 999.0;
        app.update();
        assert_eq!(
            app.world()
                .get::<PointLight>(beacon)
                .expect("beacon light")
                .intensity,
            999.0,
            "an unchanged revision must not rerun the beacon effects"
        );

        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record_fact(TALKED_TO_NEMI);
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(QuestAction::RecoveredCore);
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record_fact(FactId::new("returned_beacon_core"));
        app.update();
        assert!(app.world().resource::<QuestJournal>().beacon_powered());
        assert_eq!(
            app.world()
                .get::<PointLight>(beacon)
                .expect("beacon light")
                .intensity,
            beacon_intensity(true),
            "a revision bump must rerun the beacon effects"
        );
    }

    #[test]
    fn revision_bumps_on_record_and_npc_death_only_when_progress_changes() {
        let mut journal = test_journal();
        let initial = journal.revision();

        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        // A duplicate record changes neither the occurred set nor any quest.
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        // Draining completion XP is transient and never bumps.
        journal.take_completion_xp();
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        journal.record_npc_death(NpcId::Orla, "Orla");
        assert_eq!(journal.revision(), initial.wrapping_add(2));
        journal.record_npc_death(NpcId::Orla, "Orla");
        assert_eq!(
            journal.revision(),
            initial.wrapping_add(2),
            "a repeated death changes nothing"
        );
    }

    #[test]
    fn revision_bumps_on_craft_progress_and_on_new_dead_npc_insertions_only() {
        let mut catalog = test_journal().catalog;
        let id = QuestId::new("partial_craft");
        let mut quest = quest_with_dependency(id, vec![Condition::SessionStart], false);
        quest.objectives[0].transitions[0].when = Condition::Crafted {
            item: ItemKind::MethanePouch,
            quantity: 2,
        };
        catalog.quests_mut().push(quest);
        catalog.validate().expect("valid crafting quest");
        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        let initial = journal.revision();

        journal.record_craft(ItemKind::Mycelium, 1);
        assert_eq!(
            journal.revision(),
            initial,
            "crafting an untracked item changes no progress"
        );

        journal.record_craft(ItemKind::MethanePouch, 1);
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        journal.sync_dead_npcs([NpcId::Orla]);
        assert_eq!(journal.revision(), initial.wrapping_add(2));

        journal.sync_dead_npcs([NpcId::Orla]);
        assert_eq!(
            journal.revision(),
            initial.wrapping_add(2),
            "a sync pass with no new insertion must not bump"
        );

        journal.record_craft(ItemKind::MethanePouch, 1);
        assert_eq!(journal.revision(), initial.wrapping_add(3));
        assert_eq!(journal.status(id), Some(QuestStatus::Completed));

        journal.record_craft(ItemKind::MethanePouch, 1);
        assert_eq!(
            journal.revision(),
            initial.wrapping_add(3),
            "crafting after completion changes no progress"
        );

        let restored = restore_test_journal_from(
            journal.catalog.clone(),
            WorldLayout::Campaign,
            &journal.snapshot(),
        )
        .expect("snapshot restores");
        assert_eq!(
            restored.revision(),
            QuestJournal::new_with_auto_track(journal.catalog, WorldLayout::Campaign, true)
                .revision(),
            "snapshot restore starts at the initial revision"
        );
    }

    /// A two-objective quest for tracking tests: `advance_on` moves
    /// step to finish, `complete_on` completes from finish.
    fn tracking_quest(
        id: QuestId,
        starts_when: Vec<Condition>,
        advance_on: QuestAction,
        complete_on: QuestAction,
    ) -> QuestDefinition {
        QuestDefinition {
            source: SourcePath::default(),
            id,
            title: "Tracking Quest".into(),
            summary: "Summary".into(),
            completion: "Done".into(),
            completion_xp: 10,
            outpost_only: false,
            requires_beacon: false,
            depends_on: Vec::new(),
            critical: false,
            guard_hostility: None,
            starts_when,
            first_objective: "step".into(),
            interrupts: Vec::new(),
            objectives: vec![
                Objective {
                    id: "step".into(),
                    title: "Step".into(),
                    directions: "Directions".into(),
                    carry_goal: None,
                    transitions: vec![Transition {
                        when: Condition::Action(advance_on),
                        to: Destination::Objective("finish".into()),
                        credit: true,
                        credit_early: false,
                    }],
                },
                Objective {
                    id: "finish".into(),
                    title: "Finish".into(),
                    directions: "Directions".into(),
                    carry_goal: None,
                    transitions: vec![Transition {
                        when: Condition::Action(complete_on),
                        to: Destination::Complete,
                        credit: true,
                        credit_early: false,
                    }],
                },
            ],
        }
    }

    /// A quest whose first objective settles as soon as it starts,
    /// so it resolves within the same action that started it.
    fn immediately_resolving_quest(id: QuestId, to: Destination) -> QuestDefinition {
        QuestDefinition {
            source: SourcePath::default(),
            id,
            title: "Transient Quest".into(),
            summary: "Summary".into(),
            completion: "Done".into(),
            completion_xp: 10,
            outpost_only: false,
            requires_beacon: false,
            depends_on: Vec::new(),
            critical: false,
            guard_hostility: None,
            starts_when: vec![Condition::LocationDiscovered(ContentId::new("inn"))],
            first_objective: "step".into(),
            interrupts: Vec::new(),
            objectives: vec![Objective {
                id: "step".into(),
                title: "Step".into(),
                directions: "Directions".into(),
                carry_goal: None,
                transitions: vec![Transition {
                    when: Condition::LocationDiscovered(ContentId::new("inn")),
                    to,
                    credit: true,
                    credit_early: false,
                }],
            }],
        }
    }

    #[test]
    fn a_one_drain_chain_settles_the_same_way_in_any_definition_order() {
        let chain = [
            defeat_fixture_quest(
                "chain_opener",
                r#"Predicate(HasFact("chain_opened"))"#,
                r#"(id: "prep", title: "Open", directions: "Go.",
                    transitions: [(when: Predicate(HasFact("chain_opened")), to: Complete)])"#,
            ),
            // Both of the first objective's edges hold at once.
            defeat_fixture_quest(
                "chain_follower",
                r#"Predicate(QuestCompleted("chain_opener"))"#,
                r#"(id: "prep", title: "Choose", directions: "Go.", transitions: [
                        (when: Predicate(HasFact("chain_opened")), to: Objective("wait")),
                        (when: Predicate(QuestCompleted("chain_opener")), to: Fail("Later edge")),
                    ]),
                   (id: "wait", title: "Wait", directions: "Go.",
                    transitions: [(when: Action(RanToBeacon), to: Objective("recall"))]),
                   (id: "recall", title: "Recall", directions: "Go.",
                    transitions: [(when: Predicate(HasFact("chain_opened")), to: Complete,
                        credit_early: true)])"#,
            ),
            defeat_fixture_quest(
                "chain_sibling",
                r#"Predicate(QuestCompleted("chain_opener"))"#,
                r#"(id: "prep", title: "Stay", directions: "Go.",
                    transitions: [(when: Action(RanToBeacon), to: Complete)])"#,
            ),
        ];
        let [opener, follower, sibling] = [0, 1, 2].map(|index: usize| chain[index].id);
        let fact = FactId::new("chain_opened");
        let mut facts: FactCatalog = crate::content::composition::shipped();
        facts.append(
            ron::from_str(r#"[(id: "chain_opened", description: "The chain opened.")]"#)
                .expect("fixture fact parses"),
        );
        facts.validate_assembled().expect("fixture facts validate");

        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut journal = fixture_journal(order.map(|index| chain[index].clone()).to_vec());
            journal
                .record_declared_fact(&facts, fact)
                .expect("declared fact");

            assert_eq!(journal.status(opener), Some(QuestStatus::Completed));
            assert_eq!(journal.status(follower), Some(QuestStatus::Active));
            assert_eq!(journal.status(sibling), Some(QuestStatus::Active));
            assert_eq!(journal.current_objective(follower), Some("wait"));
            assert_eq!(
                credited_objective_ids(&journal, follower),
                ["prep", "recall"],
                "{order:?}"
            );
            assert_eq!(journal.take_completion_xp(), 10);

            // Starts from one pass are announced and tracked in definition order.
            let survivors: Vec<QuestId> = order
                .iter()
                .map(|&index| chain[index].id)
                .filter(|&id| id != opener)
                .collect();
            let transitions: Vec<_> = journal
                .take_transitions()
                .into_iter()
                .map(|transition| (transition.quest_id, transition.kind))
                .collect();
            let mut expected = vec![(opener, QuestTransitionKind::Completed)];
            expected.extend(
                survivors
                    .iter()
                    .map(|&id| (id, QuestTransitionKind::Started)),
            );
            assert_eq!(transitions, expected, "{order:?}");
            let mut tracked = vec![LAST_LIGHT];
            tracked.extend(survivors);
            assert_eq!(journal.tracked_quests(), tracked, "{order:?}");

            let mut restored = QuestJournal::from_snapshot(
                journal.catalog.clone(),
                WorldLayout::Campaign,
                &journal.snapshot(),
                &crate::content::test_npcs(),
                &facts,
            )
            .expect("settled chain restores");
            assert!(restored.pending_transitions().is_empty());
            assert_eq!(restored.take_completion_xp(), 0);
            let revision = restored.revision();
            restored
                .record_declared_fact(&facts, fact)
                .expect("declared fact");
            assert_eq!(restored.revision(), revision);
            assert_eq!(restored.take_completion_xp(), 0);
            assert!(restored.pending_transitions().is_empty());
        }
    }

    fn journal_with_tracking_quests(extra: Vec<QuestDefinition>, auto_track: bool) -> QuestJournal {
        let mut catalog = test_journal().catalog;
        catalog.quests_mut().extend(extra);
        catalog.validate().expect("valid tracking test catalog");
        QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, auto_track)
    }

    fn tracked_ids(journal: &QuestJournal) -> Vec<&str> {
        journal.tracked_quests().iter().map(|id| id.key()).collect()
    }

    #[test]
    fn simultaneous_starts_track_in_catalog_order_and_evict_the_oldest() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::CaravanArrived,
                    QuestAction::LitRoadWaystones,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::DefeatedBroodmother,
                ),
                tracking_quest(
                    QuestId::new("tracking_gamma"),
                    vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                    QuestAction::RanToBeacon,
                    QuestAction::EnteredWormNest,
                ),
                tracking_quest(
                    QuestId::new("tracking_delta"),
                    vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                    QuestAction::SightedBroodmother,
                    QuestAction::JumpedNarrowFissure,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
        );

        let revision = journal.revision();
        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert_eq!(
            journal.status(QuestId::new("tracking_gamma")),
            Some(QuestStatus::Active)
        );
        assert_eq!(
            journal.status(QuestId::new("tracking_delta")),
            Some(QuestStatus::Active)
        );
        // Gamma joined before delta (catalog order), evicting the
        // last light and then alpha as each fourth addition landed.
        assert_eq!(
            tracked_ids(&journal),
            ["tracking_beta", "tracking_gamma", "tracking_delta"]
        );
        assert_eq!(
            journal.revision(),
            revision.wrapping_add(1),
            "one action bumps the revision once, however much tracking changed"
        );
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn tracking_a_fourth_quest_manually_evicts_the_oldest_tracked_quest() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::CaravanArrived,
                    QuestAction::LitRoadWaystones,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::DefeatedBroodmother,
                ),
                tracking_quest(
                    QuestId::new("tracking_gamma"),
                    vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                    QuestAction::RanToBeacon,
                    QuestAction::EnteredWormNest,
                ),
            ],
            false,
        );
        assert!(journal.track_quest(LAST_LIGHT));
        assert!(journal.track_quest(QuestId::new("tracking_alpha")));
        assert!(journal.track_quest(QuestId::new("tracking_beta")));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
        );

        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert_eq!(
            journal.status(QuestId::new("tracking_gamma")),
            Some(QuestStatus::Active)
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"],
            "auto-tracking off leaves the new quest untracked"
        );

        assert!(journal.track_quest(QuestId::new("tracking_gamma")));
        assert_eq!(
            tracked_ids(&journal),
            ["tracking_alpha", "tracking_beta", "tracking_gamma"],
            "the manually checked oldest quest is evicted for a fourth"
        );
        assert!(!journal.is_tracked(LAST_LIGHT));
    }

    #[test]
    fn unchecking_and_rechecking_makes_a_quest_the_newest_tracked() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::CaravanArrived,
                    QuestAction::LitRoadWaystones,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::DefeatedBroodmother,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
        );

        let revision = journal.revision();
        assert!(journal.untrack_quest(QuestId::new("tracking_alpha")));
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key(), "tracking_beta"]);
        assert_eq!(journal.revision(), revision.wrapping_add(1));

        assert!(journal.track_quest(QuestId::new("tracking_alpha")));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_beta", "tracking_alpha"],
            "rechecking makes the quest newest"
        );
        assert_eq!(journal.revision(), revision.wrapping_add(2));

        // Checking an already tracked quest does not reorder it newest.
        assert!(!journal.track_quest(LAST_LIGHT));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_beta", "tracking_alpha"]
        );
        assert_eq!(journal.revision(), revision.wrapping_add(2));
    }

    #[test]
    fn duplicate_and_invalid_tracking_requests_change_nothing() {
        let mut journal = test_journal();
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
        let revision = journal.revision();

        assert!(!journal.track_quest(LAST_LIGHT), "duplicate check");
        assert!(
            !journal.track_quest(QuestId::new("missing_quest")),
            "unknown quest"
        );
        assert!(!journal.track_quest(OLD_RELAY), "unstarted quest");
        assert!(!journal.untrack_quest(OLD_RELAY), "not tracked");
        assert!(
            !journal.untrack_quest(QuestId::new("missing_quest")),
            "unknown uncheck"
        );
        assert!(!journal.toggle_tracked(QuestId::new("missing_quest")));
        assert!(!journal.toggle_tracked(OLD_RELAY), "unstarted toggle");
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
        assert_eq!(journal.revision(), revision);

        assert!(journal.toggle_tracked(LAST_LIGHT), "toggle unchecks");
        assert!(tracked_ids(&journal).is_empty());
        assert_eq!(journal.revision(), revision.wrapping_add(1));
        assert!(journal.toggle_tracked(LAST_LIGHT), "toggle rechecks");
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
        assert_eq!(journal.revision(), revision.wrapping_add(2));

        // A completed quest can no longer be tracked.
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(!journal.is_tracked(LAST_LIGHT));
        let revision = journal.revision();
        assert!(!journal.track_quest(LAST_LIGHT));
        assert!(!journal.toggle_tracked(LAST_LIGHT));
        assert_eq!(journal.revision(), revision);
    }

    #[test]
    fn auto_tracking_preference_only_affects_future_activations() {
        // With auto-tracking off before session start, session-start quests
        // activate untracked.
        let pre_session = journal_with_tracking_quests(
            vec![tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::CaravanArrived,
                QuestAction::LitRoadWaystones,
            )],
            false,
        );
        assert!(!pre_session.auto_track_enabled());
        assert_eq!(pre_session.status(LAST_LIGHT), Some(QuestStatus::Active));
        assert_eq!(
            pre_session.status(QuestId::new("tracking_alpha")),
            Some(QuestStatus::Active)
        );
        assert!(tracked_ids(&pre_session).is_empty());

        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_gamma"),
                    vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                    QuestAction::RanToBeacon,
                    QuestAction::EnteredWormNest,
                ),
                tracking_quest(
                    QuestId::new("tracking_delta"),
                    vec![Condition::HasFact(FactId::new("asked_about_waystones"))],
                    QuestAction::SightedBroodmother,
                    QuestAction::JumpedNarrowFissure,
                ),
            ],
            true,
        );
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);

        let revision = journal.revision();
        journal.set_auto_track_enabled(false);
        assert!(!journal.auto_track_enabled());
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key()]);
        assert_eq!(
            journal.revision(),
            revision,
            "the preference alone must not notify revision consumers"
        );

        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert_eq!(
            journal.status(QuestId::new("tracking_gamma")),
            Some(QuestStatus::Active)
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key()],
            "activations while off are not tracked"
        );

        journal.set_auto_track_enabled(true);
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key()],
            "turning it back on does not retroactively track gamma"
        );

        journal.record_fact(FactId::new("asked_about_waystones"));
        assert_eq!(
            journal.status(QuestId::new("tracking_delta")),
            Some(QuestStatus::Active)
        );
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT.key(), "tracking_delta"]);
        assert!(!journal.is_tracked(QuestId::new("tracking_gamma")));
    }

    #[test]
    fn objective_advancement_never_reorders_or_tracks_a_quest() {
        let mut tracked = journal_with_tracking_quests(
            vec![tracking_quest(
                QuestId::new("tracking_alpha"),
                vec![Condition::SessionStart],
                QuestAction::LitRoadWaystones,
                QuestAction::DefeatedBroodmother,
            )],
            true,
        );
        assert_eq!(tracked_ids(&tracked), [LAST_LIGHT.key(), "tracking_alpha"]);
        tracked.record_fact(crate::quest::TALKED_TO_NEMI);
        assert!(
            matches!(
                tracked.progress[&LAST_LIGHT].outcome,
                QuestOutcome::Active(1)
            ),
            "the last light objective advanced"
        );
        assert_eq!(tracked_ids(&tracked), [LAST_LIGHT.key(), "tracking_alpha"]);
        tracked.record(QuestAction::LitRoadWaystones);
        assert!(
            matches!(
                tracked.progress[&QuestId::new("tracking_alpha")].outcome,
                QuestOutcome::Active(1)
            ),
            "alpha's objective advanced"
        );
        assert_eq!(
            tracked_ids(&tracked),
            [LAST_LIGHT.key(), "tracking_alpha"],
            "objective changes keep tracking order"
        );

        let mut untracked = journal_with_tracking_quests(
            vec![tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                QuestAction::RanToBeacon,
                QuestAction::EnteredWormNest,
            )],
            false,
        );
        untracked.sync_discovered_locations([ContentId::new("inn")]);
        untracked.record(QuestAction::RanToBeacon);
        assert!(
            matches!(
                untracked.progress[&QuestId::new("tracking_gamma")].outcome,
                QuestOutcome::Active(1)
            ),
            "gamma's objective advanced while untracked"
        );
        assert!(untracked.expects(QuestAction::EnteredWormNest));
        assert!(
            tracked_ids(&untracked).is_empty(),
            "advancing an untracked quest never checks it"
        );
    }

    #[test]
    fn completion_removes_a_tracked_quest_without_backfilling() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::LitRoadWaystones,
                    QuestAction::DefeatedBroodmother,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::JumpedNarrowFissure,
                ),
                tracking_quest(
                    QuestId::new("tracking_gamma"),
                    vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                    QuestAction::RanToBeacon,
                    QuestAction::EnteredWormNest,
                ),
            ],
            false,
        );
        assert!(journal.track_quest(LAST_LIGHT));
        assert!(journal.track_quest(QuestId::new("tracking_alpha")));
        assert!(journal.track_quest(QuestId::new("tracking_beta")));
        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert_eq!(
            journal.status(QuestId::new("tracking_gamma")),
            Some(QuestStatus::Active)
        );
        assert!(!journal.is_tracked(QuestId::new("tracking_gamma")));
        journal.take_completion_xp();

        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(!journal.is_tracked(LAST_LIGHT));
        assert_eq!(
            tracked_ids(&journal),
            ["tracking_alpha", "tracking_beta"],
            "the freed slot stays empty instead of backfilling gamma"
        );
        assert!(!journal.is_tracked(QuestId::new("tracking_gamma")));
        let reward = u64::from(
            journal
                .catalog
                .completion_xp(LAST_LIGHT)
                .expect("last light reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
    }

    #[test]
    fn completion_frees_its_slot_before_new_starts_are_tracked() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::CaravanArrived,
                    QuestAction::LitRoadWaystones,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::DefeatedBroodmother,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
        );

        // Returning the core completes the last light and, in the same
        // settle, starts Old Relay and Rest Before the Relay.
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert!(journal.is_complete(LAST_LIGHT));
        assert_eq!(
            journal.status(OLD_RELAY),
            Some(QuestStatus::Active),
            "old relay started in the same settle"
        );
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active),
            "rest started in the same settle"
        );
        assert_eq!(
            tracked_ids(&journal),
            [
                "tracking_beta",
                OLD_RELAY.key(),
                REST_BEFORE_THE_RELAY.key()
            ],
            "the completed quest's slot frees before additions, so only \
             the second addition evicts, and catalog order puts old relay first"
        );
    }

    #[test]
    fn quests_resolving_on_start_are_never_tracked_and_evict_nobody() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::CaravanArrived,
                    QuestAction::LitRoadWaystones,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::DefeatedBroodmother,
                ),
                immediately_resolving_quest(
                    QuestId::new("transient_complete"),
                    Destination::Complete,
                ),
                immediately_resolving_quest(
                    QuestId::new("transient_failure"),
                    Destination::Fail("Resolved at once".into()),
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"]
        );

        journal.sync_discovered_locations([ContentId::new("inn")]);
        assert_eq!(
            journal.status(QuestId::new("transient_complete")),
            Some(QuestStatus::Completed)
        );
        assert_eq!(
            journal.status(QuestId::new("transient_failure")),
            Some(QuestStatus::Failed)
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT.key(), "tracking_alpha", "tracking_beta"],
            "transient starts never enter tracking or evict a survivor"
        );
        let reward = u64::from(
            journal
                .catalog
                .completion_xp(QuestId::new("transient_complete"))
                .expect("transient reward"),
        );
        assert_eq!(
            journal.take_completion_xp(),
            reward,
            "immediate completion still pays its catalog XP once"
        );
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn restoring_a_snapshot_that_offers_the_cavern_report_keeps_the_saved_tracking() {
        let mut journal = test_journal();
        // Return through the hatch before the beacon route can start
        // the cavern quest, then finish Old Relay without ever being
        // offered the report in the live run.
        journal.record(QuestAction::ReturnedThroughRelayHatch);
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
        assert!(journal.beacon_powered());
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);

        let saved_tracked = tracked_ids(&journal);
        let saved = journal.snapshot();
        let restored =
            restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("pre-hushcaps snapshot restores");
        assert_eq!(
            restored.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active),
            "the restore-time offer still starts the cavern quest"
        );
        assert_eq!(
            tracked_ids(&restored),
            saved_tracked,
            "restoring keeps the checkpoint's tracked choices"
        );
        assert!(
            !restored.is_tracked(CONTAIN_THE_HUSHCAPS),
            "starting during restore must not auto-track the quest"
        );
    }

    #[test]
    fn a_manually_unchecked_quest_stays_unchecked_when_restored_with_auto_tracking_on() {
        let mut journal = journal_with_tracking_quests(
            vec![tracking_quest(
                QuestId::new("tracking_gamma"),
                vec![Condition::LocationDiscovered(ContentId::new("inn"))],
                QuestAction::RanToBeacon,
                QuestAction::EnteredWormNest,
            )],
            true,
        );
        assert!(journal.untrack_quest(LAST_LIGHT));
        assert!(tracked_ids(&journal).is_empty());
        let saved = journal.snapshot();
        assert!(
            saved.tracked.is_empty(),
            "an empty tracked list is saved as an empty list"
        );

        let mut restored =
            restore_test_journal_from(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("checkpoint restores");
        assert!(
            tracked_ids(&restored).is_empty(),
            "restore does not recheck a manually unchecked active quest"
        );
        assert!(
            restored.auto_track_enabled(),
            "the preference is runtime state; the save does not carry it"
        );

        restored.sync_discovered_locations([ContentId::new("inn")]);
        assert_eq!(
            tracked_ids(&restored),
            ["tracking_gamma"],
            "auto-tracking follows future activations only"
        );
        assert!(!restored.is_tracked(LAST_LIGHT));
    }

    #[test]
    fn restoring_rejects_malformed_saved_tracked_lists() {
        let journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    QuestId::new("tracking_alpha"),
                    vec![Condition::SessionStart],
                    QuestAction::CaravanArrived,
                    QuestAction::LitRoadWaystones,
                ),
                tracking_quest(
                    QuestId::new("tracking_beta"),
                    vec![Condition::SessionStart],
                    QuestAction::InspectedSealedHatch,
                    QuestAction::DefeatedBroodmother,
                ),
                tracking_quest(
                    QuestId::new("tracking_gamma"),
                    vec![Condition::SessionStart],
                    QuestAction::SightedBroodmother,
                    QuestAction::JumpedNarrowFissure,
                ),
            ],
            true,
        );
        let catalog = journal.catalog.clone();
        let mut saved = journal.snapshot();

        saved.tracked = vec![LAST_LIGHT.key().to_owned(), LAST_LIGHT.key().to_owned()];
        let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("a duplicate tracked ID is rejected");
        assert!(error.contains("Duplicate tracked quest"), "{error}");

        saved.tracked = vec!["missing_quest".to_owned()];
        let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("an unknown tracked ID is rejected");
        assert!(error.contains("Unknown tracked quest"), "{error}");

        saved.tracked = vec![OLD_RELAY.key().to_owned()];
        let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("an unstarted tracked quest is rejected");
        assert!(error.contains("is not active"), "{error}");

        saved.tracked = vec![
            LAST_LIGHT.key().to_owned(),
            "tracking_alpha".to_owned(),
            "tracking_beta".to_owned(),
            "tracking_gamma".to_owned(),
        ];
        let error = restore_test_journal_from(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("more tracked IDs than the cap is rejected");
        assert!(error.contains("exceed the limit"), "{error}");

        let mut completed = test_journal();
        completed.record_fact(crate::quest::TALKED_TO_NEMI);
        completed.record(QuestAction::RecoveredCore);
        completed.record_fact(FactId::new("returned_beacon_core"));
        assert!(completed.is_complete(LAST_LIGHT));
        let mut saved = completed.snapshot();
        saved.tracked = vec![LAST_LIGHT.key().to_owned()];
        let error = restore_test_journal_from(completed.catalog, WorldLayout::Campaign, &saved)
            .err()
            .expect("a completed tracked quest is rejected");
        assert!(error.contains("is not active"), "{error}");
    }

    #[test]
    fn declaration_order_does_not_change_lookup_tracking_or_dependencies() {
        let mut journal = test_journal();
        journal.record_fact(FactId::new("accepted_greet_caravan"));
        journal.record_fact(FactId::new("accepted_waystone_repair"));
        let saved = journal.snapshot();
        assert!(saved.tracked.len() > 1, "the fixture tracks several quests");

        let mut catalog = journal.catalog.clone();
        catalog.quests_mut().reverse();
        let mut reordered = restore_test_journal_from(catalog, WorldLayout::Campaign, &saved)
            .expect("saved keys resolve in any order");
        assert_eq!(reordered.tracked_quests(), journal.tracked_quests());
        for (quest, _) in journal.entries() {
            assert_eq!(reordered.status(quest.id), journal.status(quest.id));
            assert_eq!(
                reordered.current_objective(quest.id),
                journal.current_objective(quest.id)
            );
        }

        journal.record_npc_death(NpcId::Ilo, "Ilo");
        reordered.record_npc_death(NpcId::Ilo, "Ilo");
        assert_eq!(reordered.status(WAYSTONE_REPAIR), Some(QuestStatus::Failed));
        for (quest, _) in journal.entries() {
            assert_eq!(reordered.status(quest.id), journal.status(quest.id));
        }
    }

    #[test]
    fn quest_transitions_fire_once_per_status_change_and_stay_silent_on_restore() {
        let title_of = |journal: &QuestJournal, id: QuestId| -> String {
            journal
                .catalog
                .get(id)
                .expect("shipped quest exists")
                .title
                .clone()
        };
        let entry =
            |journal: &QuestJournal, id: QuestId, kind: QuestTransitionKind| QuestTransition {
                quest_id: id,
                title: title_of(journal, id),
                kind,
            };

        // SessionStart quests must not emit transitions on a fresh journal.
        let mut journal = test_journal();
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Active));
        assert!(journal.pending_transitions().is_empty());

        // Objective progress without a status change emits nothing.
        let rev_before = journal.revision();
        journal.record_fact(TALKED_TO_NEMI);
        assert!(journal.revision() > rev_before);
        assert!(journal.pending_transitions().is_empty());

        // Starting a quest queues Started with the catalog title; draining never bumps revision.
        journal.record_fact(FactId::new("accepted_find_your_footing"));
        let expected_start = vec![entry(
            &journal,
            FIND_YOUR_FOOTING,
            QuestTransitionKind::Started,
        )];
        let rev_before_take = journal.revision();
        assert_eq!(journal.take_transitions(), expected_start);
        assert_eq!(journal.revision(), rev_before_take);
        assert!(journal.pending_transitions().is_empty());

        // Completing a quest with chained starts preserves the causal order.
        journal.record(QuestAction::RecoveredCore);
        assert!(journal.pending_transitions().is_empty());
        journal.record_fact(FactId::new("returned_beacon_core"));
        assert_eq!(
            journal.take_transitions(),
            vec![
                entry(&journal, LAST_LIGHT, QuestTransitionKind::Completed),
                entry(&journal, OLD_RELAY, QuestTransitionKind::Started),
                entry(
                    &journal,
                    REST_BEFORE_THE_RELAY,
                    QuestTransitionKind::Started,
                ),
            ]
        );

        // Starting and completing in one outcome collapses to Completed.
        let mut collapsed = test_journal();
        collapsed.record(QuestAction::LitRoadWaystones);
        collapsed.record_fact(FactId::new("accepted_waystone_repair"));
        assert_eq!(collapsed.status(WAYSTONE_REPAIR), Some(QuestStatus::Active));
        assert_eq!(
            collapsed.take_transitions(),
            vec![entry(
                &collapsed,
                WAYSTONE_REPAIR,
                QuestTransitionKind::Started
            )]
        );
        // Simulate one dialogue outcome recording both facts before draining.
        let mut same_outcome = test_journal();
        same_outcome.record(QuestAction::LitRoadWaystones);
        same_outcome
            .facts
            .insert(FactId::new("accepted_waystone_repair"));
        same_outcome
            .facts
            .insert(FactId::new("reported_waystone_repair"));
        same_outcome.settle(None);
        assert_eq!(
            same_outcome.take_transitions(),
            vec![entry(
                &same_outcome,
                WAYSTONE_REPAIR,
                QuestTransitionKind::Completed,
            )]
        );

        // Guard hostility fails an active declared quest once.
        journal.sync_guard_hostility(true);
        assert_eq!(
            journal.take_transitions(),
            vec![entry(
                &journal,
                FIND_YOUR_FOOTING,
                QuestTransitionKind::Failed,
            )]
        );
        journal.sync_guard_hostility(true);
        assert!(journal.pending_transitions().is_empty());

        // NPC death fails dependent active quests once.
        journal.record_fact(FactId::new("accepted_orla_cooking"));
        let _ = journal.take_transitions();
        journal.record_npc_death(NpcId::Orla, "Orla");
        assert_eq!(
            journal.take_transitions(),
            vec![entry(&journal, LEARN_TO_COOK, QuestTransitionKind::Failed)]
        );
        journal.record_npc_death(NpcId::Orla, "Orla");
        assert!(journal.pending_transitions().is_empty());

        // Interrupt fails an active quest and queues any quest it starts.
        let mut interrupted = test_journal();
        interrupted.record(QuestAction::AttackedNemi);
        assert_eq!(
            interrupted.take_transitions(),
            vec![
                entry(&interrupted, LAST_LIGHT, QuestTransitionKind::Failed),
                entry(&interrupted, RELIGHT_BEACON, QuestTransitionKind::Started),
            ]
        );

        // Restoring from a snapshot stays silent even when restore reconciles progress.
        let mut saved_source = test_journal();
        saved_source.record_fact(TALKED_TO_NEMI);
        saved_source.record(QuestAction::RecoveredCore);
        saved_source.record_fact(FactId::new("returned_beacon_core"));
        saved_source.record(QuestAction::EnteredRelay);
        saved_source.record(QuestAction::OpenedArchiveGate);
        saved_source.record(QuestAction::ReadSurveyLog);
        saved_source.record(QuestAction::ReturnedThroughRelayHatch);
        let saved = saved_source.snapshot();
        let restored = restore_test_journal(&saved);
        assert!(restored.pending_transitions().is_empty());
    }
}
