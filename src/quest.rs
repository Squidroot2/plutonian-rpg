use crate::{
    GameState,
    combat::{ActorDefeated, CombatSystems, Dead, Health},
    content::{ContentId, InnInfestationRoster, ItemKind, NpcId, Placements},
    crafting::Crafted,
    dialogue::{Dialogue, DialogueCatalog, DialogueRegistry, NoticeId},
    experience::ExperienceUpdates,
    guard::OutpostSecurity,
    save::RunSave,
    world::{SessionEntity, WorldLayout},
};
use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    prelude::*,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub struct QuestPlugin;

pub(crate) const LAST_LIGHT: &str = "last_light";
pub(crate) const OLD_RELAY: &str = "old_relay";
pub(crate) const RELIGHT_BEACON: &str = "relight_beacon";
pub(crate) const CONTAIN_THE_HUSHCAPS: &str = "contain_the_hushcaps";
pub(crate) const TOVANS_MYCELIUM: &str = "tovans_mycelium";
pub(crate) const TOVANS_CRAFTING: &str = "tovans_crafting";
pub(crate) const LEARN_TO_COOK: &str = "learn_to_cook";
pub(crate) const WORM_NEST: &str = "worm_nest";
pub(crate) const SECOND_LIGHT: &str = "second_light";
pub(crate) const REST_BEFORE_THE_RELAY: &str = "rest_before_the_relay";
pub(crate) const AUDITOR_MEETING: &str = "auditor_meeting";
pub(crate) const INN_DEBRIEF: &str = "inn_debrief";
pub(crate) const GREET_THE_CARAVAN: &str = "greet_the_caravan";
pub(crate) const INN_INFESTATION: &str = "inn_infestation";
pub(crate) const FIND_YOUR_FOOTING: &str = "find_your_footing";
/// In-world reason recorded when guard hostility ends Orren's drill.
pub(crate) const FIND_YOUR_FOOTING_HOSTILE_REASON: &str =
    "The guards turned hostile, and Orren called off the drill.";
/// Encounter IDs eligible for the cavern quest.
pub(crate) const CAVERN_HUSHCAP_IDS: [ContentId; 8] = [
    ContentId::new("cave_first_west_hushcap"),
    ContentId::new("cave_first_east_hushcap"),
    ContentId::new("cave_split_west_hushcap"),
    ContentId::new("cave_split_east_hushcap"),
    ContentId::new("cave_split_far_hushcap"),
    ContentId::new("cave_gallery_west_hushcap"),
    ContentId::new("cave_gallery_east_hushcap"),
    ContentId::new("cave_gallery_far_hushcap"),
];

pub(crate) const CAVERN_HUSHCAP_GOAL: usize = 5;
pub(crate) const MYCELIUM_GOAL: u32 = 5;
// Match the notice ID in data/dialogue/catalog.dialogue.ron.
pub(crate) const MAIN_THREAD_BROKEN: NoticeId = NoticeId("quest.main_thread_broken");
pub(crate) const QUEST_NOTICES: &[NoticeId] = &[MAIN_THREAD_BROKEN];

#[derive(
    Clone,
    Copy,
    Debug,
    Deserialize,
    serde::Serialize,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    bitcode::Encode,
    bitcode::Decode,
    schemars::JsonSchema,
)]
pub(crate) enum QuestAction {
    // Save files use these discriminants. Append new actions and verify their packing.
    TalkedToNemi,
    RecoveredCore,
    ReturnedCore,
    AttackedNemi,
    InstalledCore,
    InspectedSealedHatch,
    EnteredRelay,
    OpenedArchiveGate,
    ReadSurveyLog,
    ReturnedThroughRelayHatch,
    ReportedArchiveHushcap,
    DefeatedFiveCavernHushcaps,
    LegacyNemiSamples,
    CaravanArrived,
    ShowedTovanMycelium,
    AcceptedTovanCrafting,
    ReportedTovanCrafting,
    DiscoveredWormNest,
    EnteredWormNest,
    SightedBroodmother,
    DefeatedBroodmother,
    AcceptedOrlaCooking,
    AteBraisedWorm,
    ReportedOrlaCooking,
    DiscoveredOverlook,
    AcceptedIseraWalk,
    ReportedIseraWalk,
    RestedAtBed,
    SpokeToAuditor,
    DiscoveredInn,
    DebriefedAuditor,
    AuditorAtInn,
    AcceptedTovanMycelium,
    ReportedCavernHushcaps,
    AcceptedGreetCaravan,
    GreetedIsera,
    GreetedVey,
    GreetedTovan,
    GreetedOrla,
    ReceivedCellarKey,
    AskedAboutInfestation,
    AcceptedInnInfestation,
    DefeatedInnStoreroomRoach,
    ClearedInnCellarRoaches,
    ReportedInnInfestation,
    AcceptedFindYourFooting,
    RanToBeacon,
    SprintedToDummy,
    DodgedBesideDummy,
    ReachedTrainingGround,
    JumpedNarrowFissure,
    SprintJumpedWideFissure,
    ReportedFindYourFooting,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
enum Condition {
    SessionStart,
    Action(QuestAction),
    Occurred(QuestAction),
    QuestCompleted(String),
    QuestFailed(String),
    Crafted { item: ItemKind, quantity: u32 },
}

impl Condition {
    fn is_persistent(&self) -> bool {
        matches!(
            self,
            Self::Occurred(_) | Self::QuestCompleted(_) | Self::QuestFailed(_)
        )
    }
}

#[derive(Clone, Deserialize)]
enum Destination {
    Objective(String),
    Complete,
    Fail(String),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transition {
    when: Condition,
    to: Destination,
    #[serde(default = "credit_objective")]
    credit: bool,
    #[serde(default)]
    credit_early: bool,
}

fn credit_objective() -> bool {
    true
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Interrupt {
    on: QuestAction,
    reason: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Objective {
    id: String,
    pub(crate) title: String,
    pub(crate) directions: String,
    transitions: Vec<Transition>,
}

impl Objective {
    pub(crate) fn craft_goal(&self) -> Option<(ItemKind, u32)> {
        self.craft_transition()
            .map(|(item, quantity, _)| (item, quantity))
    }

    fn craft_transition(&self) -> Option<(ItemKind, u32, &Transition)> {
        self.transitions
            .iter()
            .find_map(|transition| match transition.when {
                Condition::Crafted { item, quantity } => Some((item, quantity, transition)),
                _ => None,
            })
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuestDefinition {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) summary: String,
    pub(crate) completion: String,
    pub(crate) completion_xp: u32,
    #[serde(default)]
    outpost_only: bool,
    #[serde(default)]
    requires_beacon: bool,
    #[serde(default)]
    depends_on: Vec<String>,
    #[serde(default)]
    critical: bool,
    starts_when: Vec<Condition>,
    first_objective: String,
    #[serde(default)]
    interrupts: Vec<Interrupt>,
    pub(crate) objectives: Vec<Objective>,
}

impl QuestDefinition {
    fn depends_on_npc(&self, npc: NpcId) -> bool {
        self.depends_on.iter().any(|id| id == npc.key())
    }

    fn has_dead_dependency(&self, dead_npcs: &BTreeSet<NpcId>) -> bool {
        self.depends_on
            .iter()
            .filter_map(|id| NpcId::from_key(id))
            .any(|npc| dead_npcs.contains(&npc))
    }

    fn objective_index(&self, id: &str) -> Option<usize> {
        self.objectives
            .iter()
            .position(|objective| objective.id == id)
    }

    fn validate(&self, ids: &BTreeSet<&str>) -> Result<(), String> {
        for npc in &self.depends_on {
            if NpcId::from_key(npc).is_none() {
                return Err(format!("Quest {} depends on unknown NPC: {npc}", self.id));
            }
        }
        if self.completion_xp == 0 {
            return Err(format!("Quest {} needs positive completion_xp", self.id));
        }
        if self.starts_when.is_empty() || self.objectives.is_empty() {
            return Err(format!(
                "Quest {} needs an activation rule and objectives",
                self.id
            ));
        }
        if self
            .starts_when
            .iter()
            .any(|condition| matches!(condition, Condition::Crafted { .. }))
        {
            return Err(format!(
                "Quest {} uses Crafted as an activation rule",
                self.id
            ));
        }
        let mut objectives = BTreeSet::new();
        for objective in &self.objectives {
            if objective.id.trim().is_empty() || !objectives.insert(objective.id.as_str()) {
                return Err(format!(
                    "Quest {} has a blank or duplicate objective ID: {}",
                    self.id, objective.id
                ));
            }
            if objective.transitions.is_empty() {
                return Err(format!(
                    "Quest {} objective {} needs a transition",
                    self.id, objective.id
                ));
            }
            let mut craft_goals = objective.transitions.iter().filter_map(|transition| {
                if let Condition::Crafted { quantity, .. } = transition.when {
                    Some(quantity)
                } else {
                    None
                }
            });
            if craft_goals.next().is_some_and(|quantity| quantity == 0)
                || craft_goals.next().is_some()
            {
                return Err(format!(
                    "Quest {} objective {} can have only one craft goal, with positive quantity",
                    self.id, objective.id
                ));
            }
        }
        let validate_target = |id: &str| {
            if objectives.contains(id) {
                Ok(())
            } else {
                Err(format!("Quest {} has an unknown objective: {id}", self.id))
            }
        };
        validate_target(&self.first_objective)?;
        for transition in self
            .objectives
            .iter()
            .flat_map(|objective| &objective.transitions)
        {
            if let Destination::Objective(id) = &transition.to {
                validate_target(id)?;
            }
            if transition.when == Condition::SessionStart {
                return Err(format!(
                    "Quest {} uses SessionStart as a transition",
                    self.id
                ));
            }
            if transition.credit_early
                && (!matches!(transition.when, Condition::Occurred(_))
                    || !transition.credit
                    || matches!(transition.to, Destination::Fail(_)))
            {
                return Err(format!(
                    "Quest {} uses credit_early on a transition that does not credit an Occurred condition",
                    self.id
                ));
            }
        }
        for condition in self
            .starts_when
            .iter()
            .chain(self.objectives.iter().flat_map(|objective| {
                objective
                    .transitions
                    .iter()
                    .map(|transition| &transition.when)
            }))
        {
            if let Condition::QuestCompleted(id) | Condition::QuestFailed(id) = condition
                && (!ids.contains(id.as_str()) || *id == self.id)
            {
                return Err(format!(
                    "Quest {} has an invalid quest reference: {id}",
                    self.id
                ));
            }
        }

        // Persistent transitions are evaluated repeatedly, so each must eventually
        // stop or reach an objective that requires a fresh action.
        let mut unverified: BTreeSet<_> = self
            .objectives
            .iter()
            .map(|objective| objective.id.as_str())
            .collect();
        while !unverified.is_empty() {
            let before = unverified.len();
            let ready: Vec<_> = self.objectives.iter().filter(|objective| {
                unverified.contains(objective.id.as_str()) &&
                    objective.transitions.iter().filter(|transition| transition.when.is_persistent())
                    .all(|transition| !matches!(&transition.to, Destination::Objective(id) if unverified.contains(id.as_str())))
            }).map(|objective| objective.id.as_str()).collect();
            for id in ready {
                unverified.remove(id);
            }
            if unverified.len() == before {
                return Err(format!(
                    "Quest {} has a cycle of persistent transitions",
                    self.id
                ));
            }
        }
        Ok(())
    }
}

#[derive(Asset, TypePath, Clone, Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct QuestCatalog(Vec<QuestDefinition>);

impl QuestCatalog {
    pub(crate) const PATH: &str = "quests/catalog.quest.ron";

    pub(crate) fn completion_xp(&self, id: &str) -> Option<u32> {
        self.0
            .iter()
            .find(|quest| quest.id == id)
            .map(|quest| quest.completion_xp)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for quest in &self.0 {
            if quest.id.trim().is_empty() || !ids.insert(quest.id.as_str()) {
                return Err(format!("Missing or duplicate quest ID: {:?}", quest.id));
            }
        }
        for required in [
            LAST_LIGHT,
            OLD_RELAY,
            RELIGHT_BEACON,
            CONTAIN_THE_HUSHCAPS,
            TOVANS_MYCELIUM,
            TOVANS_CRAFTING,
            LEARN_TO_COOK,
            WORM_NEST,
            SECOND_LIGHT,
            REST_BEFORE_THE_RELAY,
            AUDITOR_MEETING,
            INN_DEBRIEF,
            GREET_THE_CARAVAN,
            INN_INFESTATION,
            FIND_YOUR_FOOTING,
        ] {
            if !ids.contains(required) {
                return Err(format!("The quest catalog is missing {required}"));
            }
        }
        for quest in &self.0 {
            quest.validate(&ids)?;
        }
        Ok(())
    }
}

#[derive(Default, TypePath)]
struct QuestCatalogLoader;

impl AssetLoader for QuestCatalogLoader {
    type Asset = QuestCatalog;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<QuestCatalog, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let catalog: QuestCatalog = ron::de::from_bytes(&bytes).map_err(std::io::Error::other)?;
        catalog.validate().map_err(std::io::Error::other)?;
        Ok(catalog)
    }

    fn extensions(&self) -> &[&str] {
        &["quest.ron"]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QuestOutcome {
    Active(usize),
    Completed,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum QuestStatus {
    Active,
    Completed,
    Failed,
}

#[derive(Clone)]
pub(crate) struct QuestProgress {
    pub(crate) outcome: QuestOutcome,
    pub(crate) completed: Vec<usize>,
    pub(crate) crafted: u32,
}

impl QuestProgress {
    pub(crate) fn status(&self) -> QuestStatus {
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

/// Starting revision for a fresh or restored journal.
/// Tuning detail: consumers compare against a `Local<Option<u64>>` copy,
/// so any starting value behaves (the first comparison always refreshes).
const INITIAL_REVISION: u64 = 0;

/// Most quests that can be tracked at once.
/// Tracking another quest evicts the earliest tracked one.
pub(crate) const MAX_TRACKED_QUESTS: usize = 3;

#[derive(Resource, Clone)]
pub(crate) struct QuestJournal {
    catalog: QuestCatalog,
    layout: WorldLayout,
    progress: BTreeMap<String, QuestProgress>,
    occurred: BTreeSet<QuestAction>,
    dead_npcs: BTreeSet<NpcId>,
    /// Whether the outpost guards currently stand hostile, mirrored from
    /// the shared alarm in `OutpostSecurity`. Runtime-only on purpose:
    /// checkpoints carry the flag in the saved world state beside the
    /// journal, and restoring re-derives this mirror from it (see
    /// [`Self::sync_guard_hostility`]) instead of saving a second copy.
    guard_hostile: bool,
    pending_completion_xp: u64,
    cavern_defeats: BTreeSet<ContentId>,
    /// Inn infestation defeats credited this session, derived from the
    /// placement roster. Runtime-only on purpose: the defeats themselves
    /// persist as consequential encounter records, and a restored
    /// journal rebuilds this set from those facts (see
    /// [`Self::sync_inn_defeats`]) instead of carrying a second copy
    /// in the save.
    inn_defeats: BTreeSet<ContentId>,
    /// Tracked quest IDs in tracking order, oldest first.
    /// Each entry was active when tracked; terminal quests are removed
    /// as actions settle. Bed checkpoints persist this list, and
    /// restoring a checkpoint brings back exactly these choices.
    tracked: Vec<String>,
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
            dead_npcs: BTreeSet::new(),
            guard_hostile: false,
            pending_completion_xp: 0,
            cavern_defeats: BTreeSet::new(),
            inn_defeats: BTreeSet::new(),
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
pub(crate) struct SavedJournal {
    #[bitcode(skip)]
    #[serde(skip)]
    pub(crate) cavern_defeats: BTreeSet<ContentId>,
    progress: BTreeMap<String, SavedQuest>,
    occurred: BTreeSet<QuestAction>,
    /// Tracked quest IDs in tracking order, oldest first.
    /// An empty list means nothing was tracked at the checkpoint;
    /// restoring it must not auto-track any active quest.
    pub(crate) tracked: Vec<String>,
}

impl SavedJournal {
    pub(crate) fn has_occurred(&self, action: QuestAction) -> bool {
        self.occurred.contains(&action)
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
    pub(crate) fn new_with_auto_track(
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
        journal
    }

    pub(crate) fn snapshot(&self) -> SavedJournal {
        SavedJournal {
            cavern_defeats: self.cavern_defeats.clone(),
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
                        quest.id.clone(),
                        SavedQuest {
                            outcome,
                            completed,
                            crafted: progress.crafted,
                        },
                    )
                })
                .collect(),
            occurred: self.occurred.clone(),
            tracked: self.tracked.clone(),
        }
    }

    /// Reject a saved tracked list naming a quest that cannot be
    /// tracked in the restored run: more IDs than the tracked cap,
    /// a repeated ID, an ID absent from the catalog, or an ID whose
    /// saved progress is not active.
    fn validate_saved_tracked(
        catalog: &QuestCatalog,
        progress: &BTreeMap<String, QuestProgress>,
        tracked: &[String],
    ) -> Result<(), String> {
        if tracked.len() > MAX_TRACKED_QUESTS {
            return Err(format!(
                "Saved tracked quests exceed the limit of {MAX_TRACKED_QUESTS}"
            ));
        }
        let mut seen = BTreeSet::new();
        for id in tracked {
            if !seen.insert(id.as_str()) {
                return Err(format!("Duplicate tracked quest {id}"));
            }
            if !catalog.0.iter().any(|quest| &quest.id == id) {
                return Err(format!("Unknown tracked quest {id}"));
            }
            if !matches!(
                progress.get(id).map(|saved| &saved.outcome),
                Some(QuestOutcome::Active(_))
            ) {
                return Err(format!("Tracked quest {id} is not active"));
            }
        }
        Ok(())
    }

    pub(crate) fn from_snapshot(
        catalog: QuestCatalog,
        layout: WorldLayout,
        snapshot: &SavedJournal,
    ) -> Result<Self, String> {
        let mut progress = BTreeMap::new();
        for (id, saved) in &snapshot.progress {
            let quest = catalog
                .0
                .iter()
                .find(|quest| quest.id == *id)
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
                id.clone(),
                QuestProgress {
                    outcome,
                    completed,
                    crafted: saved.crafted,
                },
            );
        }
        Self::validate_saved_tracked(&catalog, &progress, &snapshot.tracked)?;
        let mut journal = Self {
            catalog,
            layout,
            progress,
            occurred: snapshot.occurred.clone(),
            dead_npcs: BTreeSet::new(),
            pending_completion_xp: 0,
            cavern_defeats: snapshot.cavern_defeats.clone(),
            tracked: snapshot.tracked.clone(),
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
        Ok(journal)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&QuestDefinition, &QuestProgress)> {
        self.catalog.0.iter().filter_map(|quest| {
            self.progress
                .get(&quest.id)
                .map(|progress| (quest, progress))
        })
    }

    pub(crate) fn status(&self, id: &str) -> Option<QuestStatus> {
        self.progress.get(id).map(QuestProgress::status)
    }

    /// The ID of the quest's current objective, when it is active.
    pub(crate) fn current_objective(&self, id: &str) -> Option<&str> {
        self.entries().find(|(quest, _)| quest.id == id).and_then(
            |(quest, progress)| match progress.outcome {
                QuestOutcome::Active(index) => Some(quest.objectives[index].id.as_str()),
                QuestOutcome::Completed | QuestOutcome::Failed(_) => None,
            },
        )
    }

    pub(crate) fn is_complete(&self, id: &str) -> bool {
        self.status(id) == Some(QuestStatus::Completed)
    }

    /// The authored completion reward for a quest, used by gameplay checks.
    #[cfg(any(test, feature = "smoke"))]
    pub(crate) fn completion_reward(&self, id: &str) -> Option<u64> {
        self.catalog.completion_xp(id).map(u64::from)
    }

    pub(crate) fn beacon_powered(&self) -> bool {
        self.is_complete(LAST_LIGHT) || self.is_complete(RELIGHT_BEACON)
    }

    pub(crate) fn offer_cavern_report(&mut self) {
        if self.beacon_powered()
            && self.is_complete(OLD_RELAY)
            && self.status(CONTAIN_THE_HUSHCAPS).is_none()
        {
            self.record(QuestAction::ReturnedThroughRelayHatch);
        }
    }

    pub(crate) fn credit_cavern_defeat(&mut self, id: ContentId) {
        if self.status(CONTAIN_THE_HUSHCAPS) == Some(QuestStatus::Active)
            && self.cavern_defeats.len() < CAVERN_HUSHCAP_GOAL
            && CAVERN_HUSHCAP_IDS.contains(&id)
            && self.cavern_defeats.insert(id)
            && self.cavern_defeats.len() == CAVERN_HUSHCAP_GOAL
        {
            self.record(QuestAction::DefeatedFiveCavernHushcaps);
        }
    }

    pub(crate) fn cavern_defeat_count(&self) -> usize {
        self.cavern_defeats.len()
    }

    /// Credit one inn infestation defeat against the authored roster.
    /// Unlike the cavern count, defeats count before the quest is
    /// accepted, so an early storeroom kill is remembered when the
    /// keeper's offer is taken later. Duplicates and encounters
    /// outside the roster change nothing. Completing the storeroom
    /// roach or the whole cellar roster records the matching
    /// aggregate action the quest objectives settle on.
    pub(crate) fn credit_inn_defeat(&mut self, id: ContentId, roster: &InnInfestationRoster) {
        if !roster.contains(id) || !self.inn_defeats.insert(id) {
            return;
        }
        self.record_inn_aggregates(roster);
    }

    /// Replace the credited inn defeats with the roster members among
    /// `defeated`, then record any aggregates that now hold. Session
    /// restore calls this with the persistent encounter facts (the
    /// resident corpses, the absent-Area records, and the checkpoint's
    /// encounter records) so checkpoint rollback and reload agree
    /// with the world the player actually returns to.
    pub(crate) fn sync_inn_defeats(
        &mut self,
        defeated: &BTreeSet<ContentId>,
        roster: &InnInfestationRoster,
    ) {
        self.inn_defeats = roster
            .all()
            .filter(|id| defeated.contains(id))
            .collect::<BTreeSet<_>>();
        self.record_inn_aggregates(roster);
    }

    fn record_inn_aggregates(&mut self, roster: &InnInfestationRoster) {
        if self.inn_defeats.contains(&roster.storeroom())
            && !self.has_occurred(QuestAction::DefeatedInnStoreroomRoach)
        {
            self.record(QuestAction::DefeatedInnStoreroomRoach);
        }
        if roster.cellar_cleared(&self.inn_defeats)
            && !self.has_occurred(QuestAction::ClearedInnCellarRoaches)
        {
            self.record(QuestAction::ClearedInnCellarRoaches);
        }
    }

    #[cfg(test)]
    pub(crate) fn inn_defeat_count(&self) -> usize {
        self.inn_defeats.len()
    }

    /// Whether this roster encounter's defeat is already credited.
    /// Callers check before crediting so unchanged frames never take
    /// mutable journal access.
    pub(crate) fn has_credited_inn_defeat(&self, id: ContentId) -> bool {
        self.inn_defeats.contains(&id)
    }

    pub(crate) fn expects(&self, action: QuestAction) -> bool {
        self.entries().any(|(quest, progress)| {
            matches!(progress.outcome, QuestOutcome::Active(index) if quest.objectives[index]
                .transitions.iter().any(|transition| transition.when == Condition::Action(action)))
        })
    }

    pub(crate) fn can_start(&self, id: &str, action: QuestAction) -> bool {
        !self.progress.contains_key(id)
            && self.catalog.0.iter().any(|quest| {
                quest.id == id
                    && (!quest.outpost_only || self.layout == WorldLayout::Campaign)
                    && self.meets_start_prerequisites(quest)
                    && quest.starts_when.contains(&Condition::Action(action))
            })
    }

    fn meets_start_prerequisites(&self, quest: &QuestDefinition) -> bool {
        (!quest.requires_beacon || self.beacon_powered())
            && !quest.has_dead_dependency(&self.dead_npcs)
            // Orren cannot offer his drill while the guards are hostile.
            // No other quest is gated by the alarm.
            && (quest.id != FIND_YOUR_FOOTING || !self.guard_hostile)
    }

    pub(crate) fn has_occurred(&self, action: QuestAction) -> bool {
        self.occurred.contains(&action)
    }

    /// Whether this NPC's death is recorded, from live reactions or a
    /// restored checkpoint. Gameplay gates that must never direct the
    /// player to a dead NPC read this instead of trusting quest state,
    /// which settles from the same deaths a frame later.
    pub(crate) fn is_npc_dead(&self, npc: NpcId) -> bool {
        self.dead_npcs.contains(&npc)
    }

    /// Stage a completed *Something in the Stores* hand-in for
    /// fixtures that need the inn bed open. The hunt itself is
    /// covered elsewhere; this records the four quest actions in order.
    #[cfg(any(test, feature = "smoke"))]
    pub(crate) fn complete_inn_infestation(&mut self) {
        for action in [
            QuestAction::AcceptedInnInfestation,
            QuestAction::DefeatedInnStoreroomRoach,
            QuestAction::ClearedInnCellarRoaches,
            QuestAction::ReportedInnInfestation,
        ] {
            self.record(action);
        }
        assert!(
            self.is_complete(INN_INFESTATION),
            "the staged hand-in completes the infestation quest"
        );
    }

    /// Monotonic counter bumped when journal progress changes.
    /// Consumers compare it against a `Local` copy to gate refreshes;
    /// `take_completion_xp` deliberately never bumps it.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Tracked quest IDs in tracking order, oldest first.
    /// Holds at most `MAX_TRACKED_QUESTS` distinct active quests;
    /// consumers wanting the newest first read it in reverse.
    pub(crate) fn tracked_quests(&self) -> &[String] {
        &self.tracked
    }

    pub(crate) fn is_tracked(&self, id: &str) -> bool {
        self.tracked.iter().any(|tracked| tracked.as_str() == id)
    }

    pub(crate) fn auto_track_enabled(&self) -> bool {
        self.auto_track
    }

    /// Set whether newly started quests are tracked automatically.
    /// Affects future activations only: the current tracked list is
    /// never rewritten, and the preference alone never bumps the revision.
    pub(crate) fn set_auto_track_enabled(&mut self, enabled: bool) {
        self.auto_track = enabled;
    }

    /// Track an active quest as the newest tracked quest.
    /// Tracking a fourth quest evicts the earliest tracked one,
    /// including manually tracked quests. Checking an already tracked
    /// quest, or one that is unknown, unstarted, completed, or failed,
    /// changes nothing. Returns whether the tracked list changed;
    /// only actual changes bump the revision.
    pub(crate) fn track_quest(&mut self, id: &str) -> bool {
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
    pub(crate) fn untrack_quest(&mut self, id: &str) -> bool {
        let Some(position) = self
            .tracked
            .iter()
            .position(|tracked| tracked.as_str() == id)
        else {
            return false;
        };
        self.tracked.remove(position);
        self.bump_revision();
        true
    }

    /// Check an untracked active quest or uncheck a tracked one.
    /// Returns whether the tracked list changed.
    pub(crate) fn toggle_tracked(&mut self, id: &str) -> bool {
        if self.is_tracked(id) {
            self.untrack_quest(id)
        } else {
            self.track_quest(id)
        }
    }

    /// Append a quest as the newest tracked quest, evicting the
    /// earliest tracked quest when the list is full.
    /// Returns false without changes when already tracked.
    fn add_tracked(&mut self, id: &str) -> bool {
        if self.is_tracked(id) {
            return false;
        }
        self.tracked.push(id.to_owned());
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
    fn sync_tracking(&mut self, started_before: &BTreeSet<String>) -> bool {
        let mut changed = false;
        let tracked_before = self.tracked.len();
        let tracked = std::mem::take(&mut self.tracked);
        self.tracked = tracked
            .into_iter()
            .filter(|id| self.status(id) == Some(QuestStatus::Active))
            .collect();
        changed |= self.tracked.len() != tracked_before;
        if self.auto_track {
            let new_active: Vec<String> = self
                .catalog
                .0
                .iter()
                .filter(|quest| {
                    !started_before.contains(&quest.id)
                        && self.status(&quest.id) == Some(QuestStatus::Active)
                })
                .map(|quest| quest.id.clone())
                .collect();
            for id in &new_active {
                changed |= self.add_tracked(id);
            }
        }
        changed
    }

    /// Drain XP from new completions. Checkpoints store the resulting player XP.
    pub(crate) fn take_completion_xp(&mut self) -> u64 {
        std::mem::take(&mut self.pending_completion_xp)
    }

    /// XP queued by new completions that the experience system has not awarded yet.
    pub(crate) fn pending_completion_xp(&self) -> u64 {
        self.pending_completion_xp
    }

    /// Record an NPC death and fail any active quests that depend on them.
    /// Returns `true` when a critical quest's thread was broken and the doom notice should fire.
    pub(crate) fn record_npc_death(&mut self, npc: NpcId) -> bool {
        if !self.dead_npcs.insert(npc) {
            return false;
        }
        let reason = format!("{} died.", npc.display_name());
        let mut doom = false;
        let mut changed = false;
        for quest in &self.catalog.0 {
            if !quest.depends_on_npc(npc) {
                continue;
            }
            match self.progress.get_mut(&quest.id) {
                Some(progress) if matches!(progress.outcome, QuestOutcome::Active(_)) => {
                    progress.fail(&reason);
                    changed = true;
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
        if changed {
            self.settle(None);
        }
        // The new dead NPC can hide unstarted quests even when none failed.
        self.bump_revision();
        doom
    }

    /// Whether the mirrored guard-hostility flag currently stands.
    pub(crate) fn guard_hostile(&self) -> bool {
        self.guard_hostile
    }

    /// Mirror the shared guard alarm into the journal.
    ///
    /// Raising the alarm fails an active *Find Your Footing* at once,
    /// with the failure reason recorded in the journal, removes it from
    /// tracking, and pays no completion XP; a completed drill and every
    /// other quest are untouched, and no doom notice fires. The same
    /// call restores the flag from a checkpoint's saved world state, so
    /// a hostile checkpoint keeps the drill unofferable and a friendly
    /// checkpoint restored in its place starts from a friendly journal.
    /// Clearing the flag never resurrects a failed drill: rollback
    /// replaces the whole journal with the checkpoint's own.
    pub(crate) fn sync_guard_hostility(&mut self, hostile: bool) {
        if self.guard_hostile == hostile {
            return;
        }
        self.guard_hostile = hostile;
        let mut failed = false;
        if hostile
            && let Some(progress) = self.progress.get_mut(FIND_YOUR_FOOTING)
            && matches!(progress.outcome, QuestOutcome::Active(_))
        {
            progress.fail(FIND_YOUR_FOOTING_HOSTILE_REASON);
            failed = true;
        }
        if failed {
            self.settle(None);
        }
        self.bump_revision();
    }

    /// Record NPCs that are already dead when restoring a saved session without firing doom notices.
    pub(crate) fn sync_dead_npcs(&mut self, dead: impl IntoIterator<Item = NpcId>) {
        let mut changed = false;
        for npc in dead {
            changed |= self.dead_npcs.insert(npc);
        }
        if changed {
            self.bump_revision();
        }
    }

    pub(crate) fn record(&mut self, action: QuestAction) {
        let mut changed = self.occurred.insert(action);
        let condition = Condition::Action(action);
        for quest in &self.catalog.0 {
            let Some(progress) = self.progress.get_mut(&quest.id) else {
                continue;
            };
            let QuestOutcome::Active(index) = progress.outcome else {
                continue;
            };
            if let Some(interrupt) = quest
                .interrupts
                .iter()
                .find(|interrupt| interrupt.on == action)
            {
                progress.fail(&interrupt.reason);
                changed = true;
            } else if let Some(transition) = quest.objectives[index]
                .transitions
                .iter()
                .find(|transition| transition.when == condition)
            {
                self.pending_completion_xp += u64::from(progress.advance(quest, transition));
                changed = true;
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
        for quest in &self.catalog.0 {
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
                    advanced = true;
                    changed = true;
                }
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
        match condition {
            Condition::Occurred(action) => self.has_occurred(*action),
            Condition::QuestCompleted(id) => self.is_complete(id),
            Condition::QuestFailed(id) => self.status(id) == Some(QuestStatus::Failed),
            _ => false,
        }
    }

    // Resolve persistent conditions against a snapshot each pass so a catalog's
    // file order does not change which edge wins.
    // Returns whether any quest started, was credited, advanced, or
    // changed tracking. Tracking settles after progression, so transient
    // starts that resolve within this call are never tracked.
    fn settle(&mut self, trigger: Option<Condition>) -> bool {
        let started_before: BTreeSet<String> = self.progress.keys().cloned().collect();
        let mut changed = false;
        loop {
            let mut starts = Vec::new();
            let mut credits = Vec::new();
            let mut advances = Vec::new();
            for quest in &self.catalog.0 {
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
                                    transition.credit_early && self.persistent(&transition.when)
                                })
                            {
                                credits.push((&quest.id, objective_index));
                            }
                        }
                        if let Some(transition) = quest.objectives[index]
                            .transitions
                            .iter()
                            .find(|transition| self.persistent(&transition.when))
                        {
                            advances.push((quest, transition));
                        }
                    }
                    _ => {}
                }
            }
            for (id, objective) in credits {
                self.progress
                    .get_mut(id)
                    .expect("active quest")
                    .credit(objective);
                changed = true;
            }
            if starts.is_empty() && advances.is_empty() {
                break;
            }
            for quest in starts {
                changed = true;
                self.progress.insert(
                    quest.id.clone(),
                    QuestProgress {
                        outcome: QuestOutcome::Active(
                            quest
                                .objective_index(&quest.first_objective)
                                .expect("validated first objective"),
                        ),
                        completed: Vec::new(),
                        crafted: 0,
                    },
                );
            }
            for (quest, transition) in advances {
                changed = true;
                let earned = self
                    .progress
                    .get_mut(&quest.id)
                    .expect("active quest")
                    .advance(quest, transition);
                self.pending_completion_xp += u64::from(earned);
            }
        }
        changed |= self.sync_tracking(&started_before);
        changed
    }
}

#[cfg(test)]
pub(crate) fn test_journal() -> QuestJournal {
    let catalog = ron::from_str(include_str!("../data/quests/catalog.quest.ron"))
        .expect("shipped quest catalog");
    QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true)
}

#[cfg(test)]
pub(crate) fn test_relay_journal() -> QuestJournal {
    let mut journal = test_journal();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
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

#[cfg(test)]
pub(crate) fn restore_test_journal(saved: &SavedJournal) -> QuestJournal {
    QuestJournal::from_snapshot(test_journal().catalog, WorldLayout::Campaign, saved)
        .expect("the fixture uses stable shipped quest and objective IDs")
}

#[derive(Component)]
pub struct Beacon;
#[derive(Component)]
struct BeaconLens;
#[derive(Event)]
pub struct SpawnBeaconLens(pub Vec3);
impl Plugin for QuestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DialogueRegistry>();
        app.world_mut()
            .resource_mut::<DialogueRegistry>()
            .require_notices(QUEST_NOTICES);
        app.init_asset::<QuestCatalog>()
            .init_asset_loader::<QuestCatalogLoader>()
            .init_resource::<QuestJournal>()
            .add_observer(spawn_lens)
            .add_observer(credit_crafted_output)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                (sync_dead_npcs, effects).chain(),
            )
            .add_systems(
                Update,
                (
                    react_to_npc_deaths
                        .after(CombatSystems::Resolve)
                        .before(ExperienceUpdates)
                        .run_if(in_state(GameState::Playing)),
                    // The shared alarm is the trigger, so this runs after
                    // the guard reaction that raises it and before bed
                    // checkpoints capture the journal: a save taken later
                    // the same night cannot carry a drill the alarm has
                    // already ended. NPC deaths settle first, so a drill
                    // Orren's own death ended keeps the death reason.
                    react_to_guard_hostility
                        .after(react_to_npc_deaths)
                        .after(crate::guard::react_to_player_hit)
                        .before(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                    effects
                        .run_if(in_state(GameState::Playing))
                        .after(crate::interaction::InteractionSystems),
                ),
            );
    }
}

fn credit_crafted_output(event: On<Crafted>, mut journal: ResMut<QuestJournal>) {
    journal.record_craft(event.item, event.quantity);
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
    let saved_dead = checkpoint
        .into_iter()
        .flat_map(crate::save::Snapshot::dead_npcs);
    // Guards save as encounters, not checkpoint NPC records, so the
    // saved-dead scan above cannot see a fallen Orren. Recover him from
    // the checkpoint's guard encounters through the authored posts,
    // whatever order actor restoration runs in beside this sync.
    let saved_guards: Vec<NpcId> = match (checkpoint, placements.as_deref()) {
        (Some(snapshot), Some(placements)) => snapshot.dead_guard_npcs(placements),
        _ => Vec::new(),
    };
    journal.sync_dead_npcs(world_dead.into_iter().chain(saved_dead).chain(saved_guards));
    if let Some(checkpoint) = checkpoint {
        journal.sync_guard_hostility(checkpoint.guards_hostile());
    }
}

/// Mirror the shared guard alarm into the journal on the frame it
/// changes, failing Orren's active drill before bed checkpoints
/// capture the journal. The journal's own flag is the comparison, so
/// a journal restored from a checkpoint re-syncs on its first frame
/// even though this system has already seen the alarm state.
fn react_to_guard_hostility(
    security: Option<Res<OutpostSecurity>>,
    mut journal: ResMut<QuestJournal>,
) {
    // Apps without the guard plugin carry no alarm to mirror.
    if let Some(security) = security.as_deref()
        && journal.guard_hostile() != security.hostile
    {
        journal.sync_guard_hostility(security.hostile);
    }
}

fn react_to_npc_deaths(
    mut defeats: MessageReader<ActorDefeated>,
    npcs: Query<&NpcId>,
    mut journal: ResMut<QuestJournal>,
    dialogue_catalog: Option<Res<DialogueCatalog>>,
    mut dialogue: Option<ResMut<Dialogue>>,
) {
    let mut doom = false;
    for &ActorDefeated(entity) in defeats.read() {
        if let Ok(&npc) = npcs.get(entity)
            && journal.record_npc_death(npc)
        {
            doom = true;
        }
    }
    if doom && let (Some(catalog), Some(dialogue)) = (dialogue_catalog, dialogue.as_deref_mut()) {
        dialogue.show_notice(&catalog, MAIN_THREAD_BROKEN);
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

    #[test]
    fn quest_actions_use_the_current_save_encoding() {
        use QuestAction::*;
        let current = vec![
            TalkedToNemi,
            RecoveredCore,
            ReturnedCore,
            AttackedNemi,
            InstalledCore,
            InspectedSealedHatch,
            EnteredRelay,
            OpenedArchiveGate,
            ReadSurveyLog,
            ReturnedThroughRelayHatch,
            ReportedArchiveHushcap,
            DefeatedFiveCavernHushcaps,
            LegacyNemiSamples,
            CaravanArrived,
            ShowedTovanMycelium,
            AcceptedTovanCrafting,
            ReportedTovanCrafting,
            DiscoveredWormNest,
            EnteredWormNest,
            SightedBroodmother,
            DefeatedBroodmother,
            AcceptedOrlaCooking,
            AteBraisedWorm,
            ReportedOrlaCooking,
            DiscoveredOverlook,
            AcceptedIseraWalk,
            ReportedIseraWalk,
            RestedAtBed,
            SpokeToAuditor,
            DiscoveredInn,
            DebriefedAuditor,
            AuditorAtInn,
            AcceptedTovanMycelium,
            ReportedCavernHushcaps,
            AcceptedGreetCaravan,
            GreetedIsera,
            GreetedVey,
            GreetedTovan,
            GreetedOrla,
            ReceivedCellarKey,
            AskedAboutInfestation,
            AcceptedInnInfestation,
            DefeatedInnStoreroomRoach,
            ClearedInnCellarRoaches,
            ReportedInnInfestation,
            AcceptedFindYourFooting,
            RanToBeacon,
            SprintedToDummy,
            DodgedBesideDummy,
            ReachedTrainingGround,
            JumpedNarrowFissure,
            SprintJumpedWideFissure,
            ReportedFindYourFooting,
        ];
        // With more than 16 variants, bitcode stores one byte per action.
        let encoded = [
            53, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22,
            23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44,
            45, 46, 47, 48, 49, 50, 51, 52,
        ];
        assert_eq!(bitcode::encode(&current), encoded);
        assert_eq!(
            bitcode::decode::<Vec<QuestAction>>(&encoded).expect("current actions decode"),
            current
        );
    }

    #[test]
    fn a_completed_relay_exit_opens_the_cave_quest_once_for_friendly_players() {
        let mut journal = test_journal();
        journal.record(QuestAction::ReturnedThroughRelayHatch);
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
            QuestAction::EnteredRelay,
        ] {
            journal.record(action);
        }
        journal.offer_cavern_report();
        assert_eq!(journal.status(OLD_RELAY), Some(QuestStatus::Active));
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);

        journal.record(QuestAction::OpenedArchiveGate);
        journal.record(QuestAction::ReadSurveyLog);
        journal.take_completion_xp();
        assert_eq!(journal.status(CONTAIN_THE_HUSHCAPS), None);
        journal.offer_cavern_report();
        assert!(journal.expects(QuestAction::ReportedArchiveHushcap));
        journal.record(QuestAction::ReportedArchiveHushcap);
        journal.offer_cavern_report();
        assert!(!journal.expects(QuestAction::ReportedArchiveHushcap));
        assert_eq!(journal.progress[CONTAIN_THE_HUSHCAPS].completed, [0]);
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
            assert!(!journal.expects(QuestAction::ReportedArchiveHushcap));
            assert_eq!(journal.progress[CONTAIN_THE_HUSHCAPS].completed, [0]);
        }
    }

    #[test]
    fn qualifying_defeats_can_open_the_gate_before_the_report_is_delivered() {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        for id in [
            ContentId::new("cave_first_west_hushcap"),
            ContentId::new("cave_first_east_hushcap"),
            ContentId::new("cave_split_west_hushcap"),
            ContentId::new("cave_split_east_hushcap"),
            ContentId::new("cave_split_far_hushcap"),
        ] {
            journal.credit_cavern_defeat(id);
        }
        assert!(journal.has_occurred(QuestAction::DefeatedFiveCavernHushcaps));
        assert!(journal.expects(QuestAction::ReportedArchiveHushcap));
        assert!(!journal.is_complete(CONTAIN_THE_HUSHCAPS));
        journal.record(QuestAction::ReportedArchiveHushcap);
        // The early defeats carry through to the return objective;
        // completion XP is paid at the report, not at the fifth defeat.
        assert_eq!(
            journal.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(journal.expects(QuestAction::ReportedCavernHushcaps));
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record(QuestAction::ReportedCavernHushcaps);
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(CONTAIN_THE_HUSHCAPS)
                .expect("contain reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::ReportedCavernHushcaps);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn orlas_death_hides_an_untaken_lesson_and_fails_an_active_one_without_doom() {
        let mut untaken = test_relay_journal();
        assert!(!untaken.record_npc_death(NpcId::Orla));
        assert!(!untaken.can_start(LEARN_TO_COOK, QuestAction::AcceptedOrlaCooking));
        assert_eq!(untaken.status(LEARN_TO_COOK), None);

        let mut active = test_relay_journal();
        active.record(QuestAction::AcceptedOrlaCooking);
        assert_eq!(active.status(LEARN_TO_COOK), Some(QuestStatus::Active));
        assert!(!active.record_npc_death(NpcId::Orla));
        assert_eq!(active.status(LEARN_TO_COOK), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);
    }

    #[test]
    fn iseras_death_hides_an_untaken_walk_and_fails_an_active_one_without_doom() {
        let mut untaken = test_journal();
        untaken.record(QuestAction::CaravanArrived);
        assert!(untaken.can_start(SECOND_LIGHT, QuestAction::AcceptedIseraWalk));
        assert!(!untaken.record_npc_death(NpcId::Isera));
        assert!(!untaken.can_start(SECOND_LIGHT, QuestAction::AcceptedIseraWalk));
        assert_eq!(untaken.status(SECOND_LIGHT), None);

        let mut active = test_journal();
        active.record(QuestAction::CaravanArrived);
        active.record(QuestAction::AcceptedIseraWalk);
        assert_eq!(active.status(SECOND_LIGHT), Some(QuestStatus::Active));
        assert!(!active.record_npc_death(NpcId::Isera));
        assert_eq!(active.status(SECOND_LIGHT), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);
    }

    #[test]
    fn overlook_discovery_starts_the_auditor_meeting_with_or_without_the_walk() {
        let mut without_walk = test_journal();
        assert_eq!(without_walk.status(AUDITOR_MEETING), None);
        without_walk.record(QuestAction::DiscoveredOverlook);
        assert_eq!(
            without_walk.status(AUDITOR_MEETING),
            Some(QuestStatus::Active)
        );
        assert!(without_walk.expects(QuestAction::SpokeToAuditor));
        assert_eq!(without_walk.status(SECOND_LIGHT), None);

        let mut with_walk = test_journal();
        with_walk.record(QuestAction::CaravanArrived);
        with_walk.record(QuestAction::AcceptedIseraWalk);
        with_walk.record(QuestAction::DiscoveredOverlook);
        assert_eq!(with_walk.status(AUDITOR_MEETING), Some(QuestStatus::Active));
        assert!(with_walk.expects(QuestAction::SpokeToAuditor));
        assert_eq!(with_walk.status(SECOND_LIGHT), Some(QuestStatus::Active));
    }

    #[test]
    fn speaking_to_the_auditor_completes_the_meeting_and_pays_once() {
        let mut journal = test_journal();
        journal.record(QuestAction::DiscoveredOverlook);
        journal.take_completion_xp();
        journal.record(QuestAction::SpokeToAuditor);
        assert!(journal.is_complete(AUDITOR_MEETING));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(AUDITOR_MEETING)
                .expect("auditor meeting reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::SpokeToAuditor);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn the_meeting_starts_the_inn_debrief_at_finding_the_inn() {
        let mut journal = test_journal();
        journal.record(QuestAction::DiscoveredOverlook);
        assert_eq!(journal.status(INN_DEBRIEF), None);
        journal.record(QuestAction::SpokeToAuditor);
        assert_eq!(journal.status(INN_DEBRIEF), Some(QuestStatus::Active));
        assert!(!journal.expects(QuestAction::DebriefedAuditor));
        journal.record(QuestAction::DiscoveredInn);
        assert!(
            !journal.expects(QuestAction::DebriefedAuditor),
            "finding the inn alone does not open the debrief before the day boundary"
        );
        journal.record(QuestAction::AuditorAtInn);
        assert!(journal.expects(QuestAction::DebriefedAuditor));
    }

    #[test]
    fn an_inn_found_before_the_meeting_settles_the_first_debrief_objective_on_start() {
        let mut journal = test_journal();
        journal.record(QuestAction::DiscoveredInn);
        journal.record(QuestAction::DiscoveredOverlook);
        journal.record(QuestAction::SpokeToAuditor);
        assert_eq!(journal.status(INN_DEBRIEF), Some(QuestStatus::Active));
        assert!(
            !journal.expects(QuestAction::DebriefedAuditor),
            "the debrief still waits for the auditor to stand at the inn"
        );
        journal.record(QuestAction::AuditorAtInn);
        assert!(journal.expects(QuestAction::DebriefedAuditor));
        let debrief = journal
            .entries()
            .find(|(quest, _)| quest.id == INN_DEBRIEF)
            .expect("started debrief")
            .1;
        assert_eq!(debrief.completed, [0, 1]);
    }

    #[test]
    fn debriefing_the_auditor_completes_the_inn_debrief_and_pays_once() {
        let mut journal = test_journal();
        journal.record(QuestAction::DiscoveredOverlook);
        journal.record(QuestAction::SpokeToAuditor);
        journal.record(QuestAction::DiscoveredInn);
        journal.record(QuestAction::AuditorAtInn);
        journal.take_completion_xp();
        journal.record(QuestAction::DebriefedAuditor);
        assert!(journal.is_complete(INN_DEBRIEF));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(INN_DEBRIEF)
                .expect("inn debrief reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::DebriefedAuditor);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn auditors_death_fails_an_active_debrief_and_hides_an_unstarted_one_without_doom() {
        let mut untaken = test_journal();
        assert!(!untaken.record_npc_death(NpcId::Auditor));
        untaken.record(QuestAction::DiscoveredOverlook);
        untaken.record(QuestAction::SpokeToAuditor);
        assert_eq!(untaken.status(INN_DEBRIEF), None);

        let mut active = test_journal();
        active.record(QuestAction::DiscoveredOverlook);
        active.record(QuestAction::SpokeToAuditor);
        assert_eq!(active.status(INN_DEBRIEF), Some(QuestStatus::Active));
        active.take_completion_xp();
        assert!(!active.record_npc_death(NpcId::Auditor));
        assert_eq!(active.status(INN_DEBRIEF), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);
    }

    #[test]
    fn auditors_death_hides_an_unstarted_meeting_and_fails_an_active_one_without_doom() {
        let mut untaken = test_journal();
        assert!(!untaken.record_npc_death(NpcId::Auditor));
        untaken.record(QuestAction::DiscoveredOverlook);
        assert_eq!(untaken.status(AUDITOR_MEETING), None);

        let mut active = test_journal();
        active.record(QuestAction::DiscoveredOverlook);
        assert_eq!(active.status(AUDITOR_MEETING), Some(QuestStatus::Active));
        assert!(!active.record_npc_death(NpcId::Auditor));
        assert_eq!(active.status(AUDITOR_MEETING), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);
    }

    #[test]
    fn pre_quest_discovery_settles_the_walk_objective_on_acceptance() {
        let mut journal = test_journal();
        journal.record(QuestAction::DiscoveredOverlook);
        journal.record(QuestAction::CaravanArrived);
        assert_eq!(journal.status(SECOND_LIGHT), None);

        journal.record(QuestAction::AcceptedIseraWalk);
        assert!(journal.expects(QuestAction::ReportedIseraWalk));
        let walk = journal
            .entries()
            .find(|(quest, _)| quest.id == SECOND_LIGHT)
            .expect("accepted walk")
            .1;
        assert_eq!(walk.completed, [0]);

        journal.record(QuestAction::ReportedIseraWalk);
        assert!(journal.is_complete(SECOND_LIGHT));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(SECOND_LIGHT)
                .expect("walk reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::ReportedIseraWalk);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    fn journal_at_cavern_return() -> QuestJournal {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        journal.record(QuestAction::DefeatedFiveCavernHushcaps);
        assert!(journal.expects(QuestAction::ReportedCavernHushcaps));
        assert_eq!(journal.take_completion_xp(), 0);
        journal
    }

    fn journal_greeting_caravan() -> QuestJournal {
        let mut journal = journal_at_cavern_return();
        journal.record(QuestAction::ReportedCavernHushcaps);
        journal.record(QuestAction::AcceptedGreetCaravan);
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
    fn tovans_mycelium_starts_on_the_greeting_and_fails_only_when_tovan_dies_active() {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        for id in [
            ContentId::new("cave_first_west_hushcap"),
            ContentId::new("cave_first_east_hushcap"),
            ContentId::new("cave_split_west_hushcap"),
            ContentId::new("cave_split_east_hushcap"),
            ContentId::new("cave_split_far_hushcap"),
        ] {
            journal.credit_cavern_defeat(id);
        }
        assert_eq!(
            journal.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(journal.expects(QuestAction::ReportedCavernHushcaps));
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);

        // If Tovan dies before the caravan arrives, the quest can never start.
        let mut dead_before = test_journal();
        assert!(!dead_before.record_npc_death(NpcId::Tovan));
        dead_before.record(QuestAction::CaravanArrived);
        assert!(!dead_before.can_start(TOVANS_MYCELIUM, QuestAction::AcceptedTovanMycelium));
        dead_before.record(QuestAction::AcceptedTovanMycelium);
        assert_eq!(dead_before.status(TOVANS_MYCELIUM), None);

        // The caravan arriving does not start the quest;
        // accepting Tovan's greeting does, and the quest then fails without doom if he dies.
        journal.record(QuestAction::CaravanArrived);
        assert_eq!(journal.status(TOVANS_MYCELIUM), None);
        assert!(!journal.expects(QuestAction::ShowedTovanMycelium));
        journal.record(QuestAction::AcceptedTovanMycelium);
        assert_eq!(journal.status(TOVANS_MYCELIUM), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::ShowedTovanMycelium));
        assert!(!journal.record_npc_death(NpcId::Tovan));
        assert_eq!(journal.status(TOVANS_MYCELIUM), Some(QuestStatus::Failed));
    }

    #[test]
    fn reporting_the_cavern_hushcaps_completes_contain_and_starts_greeting_the_caravan() {
        let mut journal = journal_at_cavern_return();
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(CONTAIN_THE_HUSHCAPS)
                .expect("contain reward"),
        );
        journal.record(QuestAction::ReportedCavernHushcaps);
        assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(journal.status(GREET_THE_CARAVAN), None);
        journal.record(QuestAction::AcceptedGreetCaravan);
        assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::GreetedIsera));
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::ReportedCavernHushcaps);
        journal.record(QuestAction::AcceptedGreetCaravan);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn greeting_the_caravan_credits_members_in_any_order() {
        let mut journal = journal_greeting_caravan();
        journal.record(QuestAction::GreetedOrla);
        assert_eq!(journal.status(GREET_THE_CARAVAN), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::GreetedIsera));
        assert!(greet_progress(&journal).completed.contains(&3));
        journal.record(QuestAction::GreetedVey);
        journal.record(QuestAction::GreetedTovan);
        assert!(journal.expects(QuestAction::GreetedIsera));
        journal.record(QuestAction::GreetedIsera);
        assert!(journal.is_complete(GREET_THE_CARAVAN));
        let reward: u64 = u64::from(
            journal
                .catalog
                .completion_xp(GREET_THE_CARAVAN)
                .expect("greeting reward"),
        );
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::GreetedIsera);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn a_greeting_recorded_before_acceptance_is_credited_when_the_quest_starts() {
        let mut journal = journal_at_cavern_return();
        journal.record(QuestAction::GreetedTovan);
        journal.record(QuestAction::ReportedCavernHushcaps);
        journal.record(QuestAction::AcceptedGreetCaravan);
        assert!(journal.expects(QuestAction::GreetedIsera));
        assert!(greet_progress(&journal).completed.contains(&2));
        journal.record(QuestAction::GreetedIsera);
        journal.record(QuestAction::GreetedVey);
        assert!(journal.expects(QuestAction::GreetedOrla));
        journal.record(QuestAction::GreetedOrla);
        assert!(journal.is_complete(GREET_THE_CARAVAN));
    }

    #[test]
    fn a_caravan_death_fails_greeting_the_caravan_without_doom_or_starting_it() {
        let mut untaken = journal_at_cavern_return();
        assert!(!untaken.record_npc_death(NpcId::Vey));
        untaken.record(QuestAction::ReportedCavernHushcaps);
        untaken.record(QuestAction::AcceptedGreetCaravan);
        assert_eq!(untaken.status(GREET_THE_CARAVAN), None);
        assert!(!untaken.can_start(GREET_THE_CARAVAN, QuestAction::AcceptedGreetCaravan));

        let mut active = journal_greeting_caravan();
        assert!(!active.record_npc_death(NpcId::Orla));
        assert_eq!(active.status(GREET_THE_CARAVAN), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);
    }

    #[test]
    fn the_solo_route_completes_contain_without_reporting_or_greeting() {
        for attacked_before_report in [true, false] {
            let mut journal = test_relay_journal();
            journal.offer_cavern_report();
            if attacked_before_report {
                journal.record(QuestAction::AttackedNemi);
            } else {
                journal.record(QuestAction::ReportedArchiveHushcap);
                journal.record(QuestAction::AttackedNemi);
            }
            journal.record(QuestAction::DefeatedFiveCavernHushcaps);
            assert!(journal.is_complete(CONTAIN_THE_HUSHCAPS));
            let reward: u64 = u64::from(
                journal
                    .catalog
                    .completion_xp(CONTAIN_THE_HUSHCAPS)
                    .expect("contain reward"),
            );
            assert_eq!(journal.take_completion_xp(), reward);
            assert_eq!(journal.status(GREET_THE_CARAVAN), None);
            assert!(!journal.has_occurred(QuestAction::AcceptedGreetCaravan));
        }
    }

    #[test]
    fn contain_snapshots_restore_at_defeat_and_return_without_starting_greeting() {
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record(QuestAction::ReportedArchiveHushcap);
        let at_defeat = journal.snapshot();
        let mut restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &at_defeat)
                .expect("active-at-defeat snapshot restores");
        assert_eq!(
            restored.status(CONTAIN_THE_HUSHCAPS),
            Some(QuestStatus::Active)
        );
        assert!(!restored.expects(QuestAction::ReportedCavernHushcaps));
        for id in CAVERN_HUSHCAP_IDS[..CAVERN_HUSHCAP_GOAL].iter().copied() {
            restored.credit_cavern_defeat(id);
        }
        assert!(restored.expects(QuestAction::ReportedCavernHushcaps));

        let at_return = restored.snapshot();
        let mut restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &at_return)
                .expect("active-at-return snapshot restores");
        assert_eq!(restored.take_completion_xp(), 0);
        restored.record(QuestAction::ReportedCavernHushcaps);
        assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(restored.status(GREET_THE_CARAVAN), None);

        // A completed snapshot (the pre-change save shape) never starts
        // greeting the caravan retroactively.
        let completed = restored.snapshot();
        let mut restored =
            QuestJournal::from_snapshot(journal.catalog, WorldLayout::Campaign, &completed)
                .expect("completed snapshot restores");
        assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
        assert_eq!(restored.status(GREET_THE_CARAVAN), None);
        restored.record(QuestAction::ReportedCavernHushcaps);
        assert_eq!(restored.take_completion_xp(), 0);
    }

    fn inn_roster() -> InnInfestationRoster {
        crate::content::test_placements()
            .inn_infestation_roster()
            .expect("shipped inn infestation roster")
    }

    fn inn_progress(journal: &QuestJournal) -> &QuestProgress {
        &journal.progress[INN_INFESTATION]
    }

    #[test]
    fn inn_infestation_counts_an_early_storeroom_kill_then_any_order_cellar_kills() {
        let roster = inn_roster();
        let cellar: Vec<ContentId> = roster.cellar().iter().copied().collect();
        let mut journal = test_journal();

        // An early storeroom kill counts before the offer is taken;
        // unrelated and duplicate defeats never do.
        journal.credit_inn_defeat(roster.storeroom(), &roster);
        journal.credit_inn_defeat(ContentId::new("relay_roach"), &roster);
        journal.credit_inn_defeat(roster.storeroom(), &roster);
        assert_eq!(journal.inn_defeat_count(), 1);
        assert!(journal.has_occurred(QuestAction::DefeatedInnStoreroomRoach));
        assert_eq!(journal.status(INN_INFESTATION), None);

        // Acceptance settles straight past the already-cleared storeroom.
        journal.record(QuestAction::AskedAboutInfestation);
        journal.record(QuestAction::AcceptedInnInfestation);
        assert_eq!(journal.status(INN_INFESTATION), Some(QuestStatus::Active));
        assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(1));
        assert_eq!(inn_progress(&journal).completed, [0]);
        assert!(!journal.expects(QuestAction::ReportedInnInfestation));
        assert_eq!(journal.take_completion_xp(), 0);

        // Cellar defeats count in any order; one short is not a clear,
        // and no defeat pays completion XP before the hand-in.
        for id in cellar.iter().rev().skip(1) {
            journal.credit_inn_defeat(*id, &roster);
        }
        journal.credit_inn_defeat(cellar[0], &roster);
        journal.credit_inn_defeat(cellar[0], &roster);
        assert_eq!(
            journal.inn_defeat_count(),
            1 + cellar.len() - 1,
            "duplicates and the one surviving roach leave the count short"
        );
        assert!(!journal.has_occurred(QuestAction::ClearedInnCellarRoaches));
        assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(1));
        assert_eq!(journal.take_completion_xp(), 0);

        // The last cellar defeat prompts the return; only the report
        // completes the quest and pays the catalog XP, exactly once.
        journal.credit_inn_defeat(*cellar.last().expect("cellar roster"), &roster);
        assert!(journal.has_occurred(QuestAction::ClearedInnCellarRoaches));
        assert_eq!(inn_progress(&journal).outcome, QuestOutcome::Active(2));
        assert!(journal.expects(QuestAction::ReportedInnInfestation));
        assert_eq!(journal.take_completion_xp(), 0);

        journal.record(QuestAction::ReportedInnInfestation);
        assert!(journal.is_complete(INN_INFESTATION));
        let reward = journal
            .completion_reward(INN_INFESTATION)
            .expect("inn infestation reward");
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::ReportedInnInfestation);
        assert_eq!(
            journal.take_completion_xp(),
            0,
            "repeated reports pay nothing"
        );
    }

    #[test]
    fn inn_infestation_death_hides_unstarted_fails_active_and_spares_completed() {
        let roster = inn_roster();

        let mut untaken = test_journal();
        assert!(!untaken.record_npc_death(NpcId::Innkeeper));
        assert_eq!(untaken.status(INN_INFESTATION), None);
        assert!(!untaken.can_start(INN_INFESTATION, QuestAction::AcceptedInnInfestation));

        let mut active = test_journal();
        active.record(QuestAction::AcceptedInnInfestation);
        active.credit_inn_defeat(roster.storeroom(), &roster);
        assert!(!active.record_npc_death(NpcId::Innkeeper));
        assert_eq!(active.status(INN_INFESTATION), Some(QuestStatus::Failed));
        for id in roster.cellar().iter().copied() {
            active.credit_inn_defeat(id, &roster);
        }
        active.record(QuestAction::ReportedInnInfestation);
        assert_eq!(active.status(INN_INFESTATION), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);

        let mut cleared = test_journal();
        cleared.record(QuestAction::AcceptedInnInfestation);
        for id in roster.all() {
            cleared.credit_inn_defeat(id, &roster);
        }
        assert!(cleared.expects(QuestAction::ReportedInnInfestation));
        cleared.record_npc_death(NpcId::Innkeeper);
        assert_eq!(
            cleared.status(INN_INFESTATION),
            Some(QuestStatus::Failed),
            "death after the last kill still fails the unreported quest"
        );
        assert_eq!(cleared.take_completion_xp(), 0);

        let mut completed = test_journal();
        completed.record(QuestAction::AcceptedInnInfestation);
        for id in roster.all() {
            completed.credit_inn_defeat(id, &roster);
        }
        completed.record(QuestAction::ReportedInnInfestation);
        let reward = completed
            .completion_reward(INN_INFESTATION)
            .expect("inn infestation reward");
        assert_eq!(completed.take_completion_xp(), reward);
        completed.record_npc_death(NpcId::Innkeeper);
        assert!(completed.is_complete(INN_INFESTATION));
        assert_eq!(completed.take_completion_xp(), 0);
    }

    #[test]
    fn inn_infestation_restores_by_rebuilding_defeats_from_encounter_facts() {
        let roster = inn_roster();
        let cellar: Vec<ContentId> = roster.cellar().iter().copied().collect();
        let mut journal = test_journal();
        journal.record(QuestAction::AcceptedInnInfestation);
        journal.credit_inn_defeat(roster.storeroom(), &roster);
        journal.credit_inn_defeat(cellar[0], &roster);
        let defeated: BTreeSet<ContentId> = [roster.storeroom(), cellar[0]].into_iter().collect();

        let mut restored = restore_test_journal(&journal.snapshot());
        assert_eq!(
            restored.inn_defeat_count(),
            0,
            "the credited set is runtime state, rebuilt from encounter facts"
        );
        restored.sync_inn_defeats(&defeated, &roster);
        assert_eq!(restored.inn_defeat_count(), 2);
        assert_eq!(inn_progress(&restored).outcome, QuestOutcome::Active(1));
        for id in cellar.iter().skip(1) {
            restored.credit_inn_defeat(*id, &roster);
        }
        assert!(restored.expects(QuestAction::ReportedInnInfestation));
        restored.record(QuestAction::ReportedInnInfestation);
        assert!(restored.is_complete(INN_INFESTATION));

        let mut restored = restore_test_journal(&restored.snapshot());
        assert!(restored.is_complete(INN_INFESTATION));
        assert_eq!(restored.take_completion_xp(), 0);
    }

    const FOOTING_STEPS: [QuestAction; 7] = [
        QuestAction::RanToBeacon,
        QuestAction::SprintedToDummy,
        QuestAction::DodgedBesideDummy,
        QuestAction::ReachedTrainingGround,
        QuestAction::JumpedNarrowFissure,
        QuestAction::SprintJumpedWideFissure,
        QuestAction::ReportedFindYourFooting,
    ];

    fn journal_accepting_footing() -> QuestJournal {
        let mut journal = test_journal();
        journal.record(QuestAction::AcceptedFindYourFooting);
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
        &journal.progress[FIND_YOUR_FOOTING]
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
            journal.can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting),
            "explicit acceptance is the only start"
        );

        journal.record(QuestAction::AcceptedFindYourFooting);
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.is_tracked(FIND_YOUR_FOOTING));
        assert!(journal.expects(QuestAction::RanToBeacon));

        // Out-of-order and duplicate actions never skip a step, and
        // no exercise pays before the report.
        journal.record(QuestAction::SprintJumpedWideFissure);
        journal.record(QuestAction::ReportedFindYourFooting);
        assert!(journal.expects(QuestAction::RanToBeacon));
        for (index, action) in FOOTING_STEPS[..FOOTING_STEPS.len() - 1]
            .iter()
            .copied()
            .enumerate()
        {
            journal.record(action);
            journal.record(action);
            assert_eq!(
                footing_progress(&journal).completed.len(),
                index + 1,
                "step {action:?} credits exactly its own objective"
            );
            assert_eq!(journal.take_completion_xp(), 0);
        }

        // Only the valid report at the final objective pays, once.
        assert!(journal.expects(QuestAction::ReportedFindYourFooting));
        journal.record(QuestAction::ReportedFindYourFooting);
        assert!(journal.is_complete(FIND_YOUR_FOOTING));
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));
        assert_eq!(journal.take_completion_xp(), reward);
        journal.record(QuestAction::ReportedFindYourFooting);
        journal.record(QuestAction::AcceptedFindYourFooting);
        assert_eq!(
            journal.take_completion_xp(),
            0,
            "repeated reports and re-acceptance pay nothing"
        );
    }

    #[test]
    fn orrens_death_hides_untaken_footing_fails_active_and_spares_completed() {
        let mut untaken = test_journal();
        assert!(!untaken.record_npc_death(NpcId::Orren));
        assert!(!untaken.can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting));
        untaken.record(QuestAction::AcceptedFindYourFooting);
        assert_eq!(untaken.status(FIND_YOUR_FOOTING), None);
        // No main quest is gated or failed by Orren's death.
        assert_eq!(untaken.status(LAST_LIGHT), Some(QuestStatus::Active));
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            untaken.record(action);
        }
        assert!(untaken.beacon_powered());

        let mut active = journal_accepting_footing();
        assert_eq!(advance_footing(&mut active, 2), 0);
        assert!(!active.record_npc_death(NpcId::Orren));
        assert_eq!(active.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert!(
            matches!(&footing_progress(&active).outcome, QuestOutcome::Failed(r) if r.contains("Orren died"))
        );
        assert!(!active.is_tracked(FIND_YOUR_FOOTING));
        for action in FOOTING_STEPS {
            active.record(action);
        }
        assert_eq!(active.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert_eq!(active.take_completion_xp(), 0);

        let reward = active
            .completion_reward(FIND_YOUR_FOOTING)
            .expect("footing reward");
        let mut completed = journal_accepting_footing();
        assert_eq!(advance_footing(&mut completed, FOOTING_STEPS.len()), reward);
        assert!(!completed.record_npc_death(NpcId::Orren));
        assert!(completed.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(completed.take_completion_xp(), 0);
    }

    #[test]
    fn guard_hostility_fails_the_active_drill_immediately_without_xp_or_tracking() {
        for steps_done in [0, 3, FOOTING_STEPS.len() - 1] {
            let mut journal = journal_accepting_footing();
            assert_eq!(advance_footing(&mut journal, steps_done), 0);
            assert!(journal.is_tracked(FIND_YOUR_FOOTING));

            journal.sync_guard_hostility(true);

            assert!(journal.guard_hostile());
            assert_eq!(
                journal.status(FIND_YOUR_FOOTING),
                Some(QuestStatus::Failed),
                "hostility at step {steps_done} fails the drill"
            );
            assert!(
                matches!(&footing_progress(&journal).outcome, QuestOutcome::Failed(r) if r == FIND_YOUR_FOOTING_HOSTILE_REASON),
                "the failure reason is recorded in the journal"
            );
            assert!(!journal.is_tracked(FIND_YOUR_FOOTING));
            assert_eq!(journal.take_completion_xp(), 0);
            assert_eq!(
                journal.status(LAST_LIGHT),
                Some(QuestStatus::Active),
                "hostility fails no other quest"
            );

            // Later exercises and the report are rejected outright.
            for action in FOOTING_STEPS {
                journal.record(action);
            }
            assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
            assert_eq!(journal.take_completion_xp(), 0);

            // A repeated alarm changes nothing further.
            let revision = journal.revision();
            journal.sync_guard_hostility(true);
            assert_eq!(journal.revision(), revision);
        }
    }

    #[test]
    fn guard_hostility_before_acceptance_blocks_the_offer_and_preserves_completion() {
        let mut untaken = test_journal();
        untaken.sync_guard_hostility(true);
        assert!(untaken.guard_hostile());
        assert_eq!(untaken.status(FIND_YOUR_FOOTING), None);
        assert!(!untaken.can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting));
        untaken.record(QuestAction::AcceptedFindYourFooting);
        assert_eq!(untaken.status(FIND_YOUR_FOOTING), None);
        assert_eq!(untaken.take_completion_xp(), 0);

        let reward = untaken
            .completion_reward(FIND_YOUR_FOOTING)
            .expect("footing reward");
        let mut completed = journal_accepting_footing();
        assert_eq!(advance_footing(&mut completed, FOOTING_STEPS.len()), reward);
        completed.sync_guard_hostility(true);
        assert!(
            completed.is_complete(FIND_YOUR_FOOTING),
            "a completed drill and its earned reward stand"
        );
        completed.record(QuestAction::ReportedFindYourFooting);
        assert_eq!(completed.take_completion_xp(), 0);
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
            mid_drill.tracked.iter().any(|id| id == FIND_YOUR_FOOTING),
            "tracking rides in the checkpoint beside the steps"
        );

        let mut restored = restore_test_journal(&mid_drill);
        assert_eq!(
            restored.status(FIND_YOUR_FOOTING),
            Some(QuestStatus::Active)
        );
        assert_eq!(footing_progress(&restored).completed, [0, 1, 2]);
        assert!(restored.expects(QuestAction::ReachedTrainingGround));
        assert!(restored.is_tracked(FIND_YOUR_FOOTING));
        assert_eq!(restored.take_completion_xp(), 0);

        // Drive the restored drill to its report from its restored
        // step and pay exactly once.
        let mut restored = restore_test_journal(&mid_drill);
        for action in FOOTING_STEPS[3..].iter().copied() {
            restored.record(action);
            if action != QuestAction::ReportedFindYourFooting {
                assert_eq!(restored.take_completion_xp(), 0);
            }
        }
        assert!(restored.is_complete(FIND_YOUR_FOOTING));
        assert_eq!(restored.take_completion_xp(), reward);
        restored.record(QuestAction::ReportedFindYourFooting);
        assert_eq!(restored.take_completion_xp(), 0);

        let completed = restore_test_journal(&restored.snapshot());
        assert!(completed.is_complete(FIND_YOUR_FOOTING));
        assert!(!completed.is_tracked(FIND_YOUR_FOOTING));

        // Death rollback to the mid-drill checkpoint restores its own
        // steps and tracking, discarding the live failure entirely.
        journal.sync_guard_hostility(true);
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        let rolled_back = restore_test_journal(&mid_drill);
        assert!(!rolled_back.guard_hostile());
        assert_eq!(
            rolled_back.status(FIND_YOUR_FOOTING),
            Some(QuestStatus::Active)
        );
        assert_eq!(footing_progress(&rolled_back).completed, [0, 1, 2]);
        assert!(rolled_back.is_tracked(FIND_YOUR_FOOTING));

        // A checkpoint saved after the failure restores the failure,
        // and re-syncing its hostility cannot reopen the drill.
        let failed = restore_test_journal(&journal.snapshot());
        assert_eq!(failed.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        let mut failed = failed;
        failed.sync_guard_hostility(true);
        failed.record(QuestAction::ReportedFindYourFooting);
        assert_eq!(failed.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert_eq!(failed.take_completion_xp(), 0);

        // A hostile checkpoint whose journal somehow still stands
        // active fails on the restore-time sync, before any report.
        let mut hostile_active = restore_test_journal(&mid_drill);
        hostile_active.sync_guard_hostility(true);
        assert_eq!(
            hostile_active.status(FIND_YOUR_FOOTING),
            Some(QuestStatus::Failed)
        );
        assert!(!hostile_active.is_tracked(FIND_YOUR_FOOTING));
    }

    #[test]
    fn footing_text_names_each_place_without_controls_or_tracking() {
        let journal = test_journal();
        let quest = journal
            .catalog
            .0
            .iter()
            .find(|quest| quest.id == FIND_YOUR_FOOTING)
            .expect("footing quest in the shipped catalog");
        assert_eq!(quest.depends_on, ["orren"]);
        assert!(!quest.critical, "the drill is non-critical");
        assert_eq!(quest.objectives.len(), FOOTING_STEPS.len());

        let objective = |id: &str| {
            quest
                .objectives
                .iter()
                .find(|objective| objective.id == id)
                .unwrap_or_else(|| panic!("footing objective {id}"))
        };
        let has = |text: &str, needle: &str| text.to_lowercase().contains(needle);
        // Titles alone must say where to go, because the tracked HUD
        // shows only quest and objective titles.
        assert!(has(&objective("run_to_beacon").title, "beacon"));
        assert!(has(
            &objective("sprint_to_dummy").title,
            "southeast of the beacon"
        ));
        assert!(has(
            &objective("reach_training_ground").title,
            "behind the barracks"
        ));
        assert!(has(&objective("jump_narrow_end").title, "narrow end"));
        assert!(has(&objective("sprint_jump_wide_end").title, "wide end"));
        assert!(has(&objective("report_to_orren").title, "orren"));
        // Directions stand alone with popups off and nothing tracked.
        for objective in &quest.objectives {
            assert!(!objective.directions.trim().is_empty());
        }
        assert!(has(
            &objective("dodge_beside_dummy").directions,
            "southeast of the beacon"
        ));
        assert!(has(
            &objective("sprint_jump_wide_end").directions,
            "far bank"
        ));
        assert!(has(&objective("report_to_orren").directions, "orren"));

        // No control instructions ride in the journal: bindings belong
        // to the transient tutorial popups, never to quest text.
        let texts: Vec<&String> = std::iter::once(&quest.summary)
            .chain(std::iter::once(&quest.completion))
            .chain(quest.objectives.iter().flat_map(|objective| {
                std::iter::once(&objective.title).chain(std::iter::once(&objective.directions))
            }))
            .collect();
        for text in texts {
            for control in ["Interact", "Press ", "KeyCode"] {
                assert!(
                    !text.contains(control),
                    "journal text names no controls: {text}"
                );
            }
            let lowered = text.to_lowercase();
            for control in ["toggle", "binding", "press"] {
                assert!(
                    !lowered.contains(control),
                    "journal text carries no control instruction: {text}"
                );
            }
        }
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
            .insert_resource(OutpostSecurity::default())
            .insert_resource(journal)
            .add_systems(
                Update,
                react_to_guard_hostility.run_if(in_state(GameState::Playing)),
            );
        app.world_mut().resource_mut::<OutpostSecurity>().hostile = true;
        app.update();
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));

        // Rollback replaces the journal with the friendly checkpoint's
        // own and clears the alarm: the restored drill is active again
        // and the reaction re-derives its state from the pair.
        let restored = restore_test_journal(&friendly);
        app.world_mut().insert_resource(OutpostSecurity::default());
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
        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::RecoveredCore);
        let mut saved = journal.snapshot();
        let mut catalog = journal.catalog;
        catalog.0.reverse();
        for quest in &mut catalog.0 {
            quest.objectives.reverse();
        }
        let mut restored =
            QuestJournal::from_snapshot(catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("quest IDs and objective IDs are independent of order");
        assert!(restored.expects(QuestAction::ReturnedCore));
        restored.record(QuestAction::ReturnedCore);
        assert!(restored.beacon_powered());

        saved
            .progress
            .get_mut(LAST_LIGHT)
            .expect("Last Light saved")
            .outcome = SavedOutcome::Active("removed_objective".into());
        assert!(QuestJournal::from_snapshot(catalog, WorldLayout::Campaign, &saved).is_err());
    }

    #[test]
    fn catalog_validates_the_shipped_definitions_and_rejects_bad_references() {
        let mut catalog = test_journal().catalog;
        catalog.validate().expect("valid shipped catalog");
        catalog.0[1]
            .starts_when
            .push(Condition::QuestCompleted("missing".into()));
        assert!(
            catalog
                .validate()
                .expect_err("unknown ID")
                .contains("missing")
        );
    }

    #[test]
    fn quest_catalog_rejects_zero_completion_xp() {
        let mut catalog = test_journal().catalog;
        catalog.0[0].completion_xp = 0;
        assert!(
            catalog
                .validate()
                .expect_err("quests must have a positive XP reward")
                .contains("completion_xp")
        );
    }

    #[test]
    fn only_new_completions_award_xp_after_partial_progress_failure_or_loading() {
        let mut journal = test_journal();
        journal.record(QuestAction::ReturnedCore);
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
        let mut restored = QuestJournal::from_snapshot(
            journal.catalog.clone(),
            WorldLayout::Campaign,
            &completed_checkpoint,
        )
        .expect("completed quest checkpoint");
        assert!(restored.is_complete(RELIGHT_BEACON));
        restored.record(QuestAction::InstalledCore);
        assert_eq!(restored.take_completion_xp(), 0);

        let mut restored =
            QuestJournal::from_snapshot(journal.catalog, WorldLayout::Campaign, &active_checkpoint)
                .expect("active quest checkpoint");
        assert_eq!(restored.take_completion_xp(), 0);
        restored.record(QuestAction::InstalledCore);
        assert_eq!(restored.take_completion_xp(), 70);
    }

    #[test]
    fn a_completion_that_settles_a_dependent_quest_awards_both_rewards() {
        let mut catalog = test_journal().catalog;
        let relay = catalog
            .0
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
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(journal.is_complete(OLD_RELAY));
        assert_eq!(journal.take_completion_xp(), 190);
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn catalog_rejects_duplicate_ids_and_empty_objectives() {
        let mut catalog = test_journal().catalog;
        catalog.0.push(catalog.0[0].clone());
        assert!(
            catalog
                .validate()
                .expect_err("duplicate ID")
                .contains("duplicate")
        );
        catalog.0.pop();
        catalog.0[0].objectives.clear();
        assert!(
            catalog
                .validate()
                .expect_err("empty objectives")
                .contains("objectives")
        );
    }

    #[test]
    fn early_core_recovery_credits_the_objective_without_skipping_the_meeting() {
        let mut journal = test_journal();
        journal.record(QuestAction::ReturnedCore);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::RecoveredCore);
        assert!(journal.expects(QuestAction::TalkedToNemi));
        assert!(!journal.expects(QuestAction::ReturnedCore));
        assert!(!journal.beacon_powered());
        assert_eq!(journal.progress[LAST_LIGHT].completed, [1]);

        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::TalkedToNemi);
        assert!(journal.expects(QuestAction::ReturnedCore));
        assert!(!journal.beacon_powered());
        assert_eq!(journal.progress[LAST_LIGHT].completed, [1, 0]);

        journal.record(QuestAction::ReturnedCore);
        journal.record(QuestAction::ReturnedCore);
        assert!(journal.beacon_powered());
        assert_eq!(journal.progress[LAST_LIGHT].completed, [1, 0, 2]);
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
        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::TalkedToNemi);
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
        journal.record(QuestAction::ReturnedCore);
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

    #[test]
    fn beacon_completion_introduces_an_undiscovered_relay() {
        let mut journal = test_journal();
        assert_eq!(journal.entries().count(), 1);
        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::ReturnedCore);
        assert_eq!(journal.entries().count(), 3);
        assert!(journal.expects(QuestAction::EnteredRelay));
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
    }

    #[test]
    fn resting_before_the_beacon_does_not_complete_the_rest_quest_once_it_opens() {
        let expected_xp = u64::from(
            test_journal()
                .catalog
                .completion_xp(REST_BEFORE_THE_RELAY)
                .expect("rest quest XP"),
        );

        let mut journal = test_journal();
        journal.record(QuestAction::RestedAtBed);
        assert_eq!(journal.status(REST_BEFORE_THE_RELAY), None);
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
        journal.take_completion_xp();
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
        assert!(journal.expects(QuestAction::EnteredRelay));
        journal.record(QuestAction::RestedAtBed);
        assert!(journal.is_complete(REST_BEFORE_THE_RELAY));
        assert_eq!(journal.take_completion_xp(), expected_xp);
        journal.record(QuestAction::RestedAtBed);
        assert_eq!(journal.take_completion_xp(), 0);

        let mut solo = test_journal();
        solo.record(QuestAction::AttackedNemi);
        solo.record(QuestAction::RecoveredCore);
        solo.record(QuestAction::InstalledCore);
        solo.take_completion_xp();
        assert_eq!(
            solo.status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
        solo.record(QuestAction::RestedAtBed);
        assert!(solo.is_complete(REST_BEFORE_THE_RELAY));
        assert_eq!(solo.take_completion_xp(), expected_xp);

        let mut arena = QuestJournal::new_with_auto_track(
            test_journal().catalog,
            WorldLayout::SmokeArena,
            true,
        );
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            arena.record(action);
        }
        assert_eq!(arena.status(REST_BEFORE_THE_RELAY), None);
    }

    /// A journal where the player slept before either beacon route,
    /// then restored the beacon by that route.
    fn beacon_route_journal(auto_track: bool, solo_route: bool) -> QuestJournal {
        let mut journal = QuestJournal::new_with_auto_track(
            test_journal().catalog,
            WorldLayout::Campaign,
            auto_track,
        );
        journal.record(QuestAction::RestedAtBed);
        assert_eq!(
            journal.status(REST_BEFORE_THE_RELAY),
            None,
            "sleeping before the beacon cannot pre-complete the rest quest"
        );
        let route = if solo_route {
            [
                QuestAction::AttackedNemi,
                QuestAction::RecoveredCore,
                QuestAction::InstalledCore,
            ]
        } else {
            [
                QuestAction::TalkedToNemi,
                QuestAction::RecoveredCore,
                QuestAction::ReturnedCore,
            ]
        };
        for action in route {
            journal.record(action);
        }
        journal
    }

    #[test]
    fn rest_quest_starts_once_beside_the_relay_from_either_beacon_route_with_or_without_auto_tracking()
     {
        let expected_xp = u64::from(
            test_journal()
                .catalog
                .completion_xp(REST_BEFORE_THE_RELAY)
                .expect("rest quest XP"),
        );
        for auto_track in [true, false] {
            for solo_route in [false, true] {
                let mut journal = beacon_route_journal(auto_track, solo_route);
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
                assert_eq!(journal.is_tracked(REST_BEFORE_THE_RELAY), auto_track);
                assert_eq!(journal.is_tracked(OLD_RELAY), auto_track);
                journal.take_completion_xp();
                // Re-recording the beacon finale must not restart the
                // rest quest or pay its reward a second time.
                journal.record(if solo_route {
                    QuestAction::InstalledCore
                } else {
                    QuestAction::ReturnedCore
                });
                assert_eq!(
                    journal.status(REST_BEFORE_THE_RELAY),
                    Some(QuestStatus::Active)
                );
                assert_eq!(journal.take_completion_xp(), 0);
                journal.record(QuestAction::RestedAtBed);
                assert!(journal.is_complete(REST_BEFORE_THE_RELAY));
                assert!(!journal.is_tracked(REST_BEFORE_THE_RELAY));
                assert_eq!(journal.take_completion_xp(), expected_xp);
                journal.record(QuestAction::RestedAtBed);
                assert_eq!(journal.take_completion_xp(), 0);
            }
        }
    }

    #[test]
    fn rest_quest_text_identifies_the_starting_tent_cot_without_key_names() {
        let journal = test_journal();
        let quest = journal
            .catalog
            .0
            .iter()
            .find(|quest| quest.id == REST_BEFORE_THE_RELAY)
            .expect("rest quest in the shipped catalog");
        let objective = quest
            .objectives
            .iter()
            .find(|objective| objective.id == "sleep_at_cot")
            .expect("rest objective in the shipped catalog");
        let names_the_cot = |text: &str| {
            let text = text.to_lowercase();
            text.contains("cot") && text.contains("starting tent")
        };
        // The tracked HUD shows only the quest and objective titles, so
        // the objective title alone must say where to sleep.
        assert!(names_the_cot(&objective.title));
        assert!(names_the_cot(&quest.summary));
        assert!(names_the_cot(&objective.directions));
        // The directions stand alone without tracking or tutorial popups:
        // they say why to rest and how the checkpoint choice differs,
        // without assuming which choice the player will make.
        assert!(objective.directions.to_lowercase().contains("heal"));
        for text in [&objective.directions, &quest.completion] {
            assert!(text.contains("Sleep and Save"));
            assert!(text.to_lowercase().contains("checkpoint"));
            assert!(text.contains("plain Sleep"));
        }
        for text in [
            &quest.summary,
            &objective.title,
            &objective.directions,
            &quest.completion,
        ] {
            for key_name in ["Interact", "Press ", "KeyCode"] {
                assert!(
                    !text.contains(key_name),
                    "journal text names no controls: {text}"
                );
            }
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
        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::AttackedNemi);
        journal.record(QuestAction::AttackedNemi);
        let last_light = journal.progress.get(LAST_LIGHT).expect("started quest");
        assert_eq!(last_light.completed, [0, 1]);
        assert!(
            matches!(&last_light.outcome, QuestOutcome::Failed(reason) if reason.contains("attacked Nemi"))
        );
        assert!(journal.expects(QuestAction::InstalledCore));
        assert!(!journal.expects(QuestAction::ReturnedCore));
        journal.record(QuestAction::InstalledCore);
        assert_eq!(
            journal
                .progress
                .get(RELIGHT_BEACON)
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
        assert_eq!(journal.progress[LAST_LIGHT].completed, [1]);
        assert!(journal.progress[RELIGHT_BEACON].completed.is_empty());
        assert!(journal.expects(QuestAction::InstalledCore));
        assert!(!journal.beacon_powered());

        journal.record(QuestAction::InstalledCore);
        assert!(journal.is_complete(RELIGHT_BEACON));
        assert!(journal.expects(QuestAction::EnteredRelay));
    }

    #[test]
    fn attack_after_turn_in_preserves_the_completed_quest_and_power() {
        let mut journal = test_journal();
        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::ReturnedCore);
        journal.record(QuestAction::AttackedNemi);
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(journal.beacon_powered());
        assert!(journal.expects(QuestAction::EnteredRelay));
        assert_eq!(journal.status(RELIGHT_BEACON), None);
    }

    #[test]
    fn objective_edges_can_branch_to_different_outcomes_and_validate_targets() {
        let mut catalog = test_journal().catalog;
        let transition = Transition {
            when: Condition::Action(QuestAction::InspectedSealedHatch),
            to: Destination::Objective("missing".into()),
            credit: false,
            credit_early: false,
        };
        catalog.0[0].objectives[0].transitions.push(transition);
        assert!(
            catalog
                .validate()
                .expect_err("missing objective")
                .contains("missing")
        );
        catalog.0[0].objectives[0].transitions[1].to = Destination::Fail("Example outcome".into());
        catalog.validate().expect("valid branch");
        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        journal.record(QuestAction::InspectedSealedHatch);
        let progress = journal.progress.get(LAST_LIGHT).expect("started quest");
        assert_eq!(
            progress.outcome,
            QuestOutcome::Failed("Example outcome".into())
        );
        assert!(progress.completed.is_empty());
    }

    #[test]
    fn early_credit_requires_a_crediting_occurred_transition() {
        let mut catalog = test_journal().catalog;
        catalog.0[0].objectives[1].transitions[0].credit_early = true;
        assert!(
            catalog
                .validate()
                .expect_err("early credit requires an occurred transition")
                .contains("credit_early")
        );

        catalog.0[0].objectives[1].transitions[0].credit_early = false;
        catalog.0[0].objectives[1].transitions[1].credit = false;
        assert!(
            catalog
                .validate()
                .expect_err("early credit requires a transition that grants credit")
                .contains("credit_early")
        );

        catalog.0[0].objectives[1].transitions[1].credit = true;
        catalog.0[0].objectives[1].transitions[1].to = Destination::Fail("Example outcome".into());
        assert!(
            catalog
                .validate()
                .expect_err("a failure transition cannot grant early credit")
                .contains("credit_early")
        );
    }

    fn quest_with_dependency(
        id: &str,
        starts_when: Vec<Condition>,
        critical: bool,
    ) -> QuestDefinition {
        QuestDefinition {
            id: id.into(),
            title: "Sample Dependency Quest".into(),
            summary: "Summary".into(),
            completion: "Done".into(),
            completion_xp: 50,
            outpost_only: false,
            requires_beacon: false,
            depends_on: vec![NpcId::Tovan.key().into()],
            critical,
            starts_when,
            first_objective: "step".into(),
            interrupts: Vec::new(),
            objectives: vec![Objective {
                id: "step".into(),
                title: "Step".into(),
                directions: "Directions".into(),
                transitions: vec![Transition {
                    when: Condition::Action(QuestAction::ShowedTovanMycelium),
                    to: Destination::Complete,
                    credit: true,
                    credit_early: false,
                }],
            }],
        }
    }

    #[test]
    fn catalog_rejects_unknown_npc_dependency() {
        let mut catalog = test_journal().catalog;
        catalog.0[0].depends_on.push("nonexistent_npc".into());
        let error = catalog
            .validate()
            .expect_err("unknown NPC dependency must fail validation");
        assert!(error.contains("nonexistent_npc"));
    }

    #[test]
    fn ordinary_active_quest_fails_without_doom_when_depended_npc_dies() {
        let mut catalog = test_journal().catalog;
        catalog.0.push(quest_with_dependency(
            "tovan_ordinary",
            vec![Condition::SessionStart],
            false,
        ));
        catalog.validate().expect("valid quest with dependency");

        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        assert_eq!(journal.status("tovan_ordinary"), Some(QuestStatus::Active));

        let doom = journal.record_npc_death(NpcId::Tovan);
        assert!(!doom);
        assert_eq!(journal.status("tovan_ordinary"), Some(QuestStatus::Failed));
        assert!(matches!(
            &journal
                .progress
                .get("tovan_ordinary")
                .expect("failed entry")
                .outcome,
            QuestOutcome::Failed(reason) if reason.contains("Tovan")
        ));
    }

    #[test]
    fn a_quest_with_partial_craft_credit_stays_loadable_after_tovan_dies() {
        let mut catalog = test_journal().catalog;
        let id = "partial_craft";
        let mut quest = quest_with_dependency(id, vec![Condition::SessionStart], false);
        quest.objectives[0].transitions[0].when = Condition::Crafted {
            item: ItemKind::MethanePouch,
            quantity: 2,
        };
        catalog.0.push(quest);
        catalog.validate().expect("valid crafting quest");

        let mut journal =
            QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
        journal.record_craft(ItemKind::MethanePouch, 1);
        assert_eq!(journal.status(id), Some(QuestStatus::Active));
        assert_eq!(journal.progress[id].crafted, 1);

        assert!(!journal.record_npc_death(NpcId::Tovan));
        assert_eq!(journal.status(id), Some(QuestStatus::Failed));
        assert_eq!(journal.take_completion_xp(), 0);

        let encoded = bitcode::encode(&journal.snapshot());
        let snapshot = bitcode::decode(&encoded).expect("saved quest journal decodes");
        let restored = QuestJournal::from_snapshot(catalog, WorldLayout::Campaign, &snapshot)
            .expect("a failed quest's former craft credit must not invalidate the save");
        assert_eq!(restored.status(id), Some(QuestStatus::Failed));
        assert_eq!(restored.progress[id].crafted, 0);
    }

    #[test]
    fn ordinary_untaken_quest_is_never_offered_when_depended_npc_is_dead() {
        let mut catalog = test_journal().catalog;
        catalog.0.push(quest_with_dependency(
            "tovan_ordinary",
            vec![Condition::Action(QuestAction::TalkedToNemi)],
            false,
        ));
        catalog.validate().expect("valid quest with dependency");

        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        assert_eq!(journal.status("tovan_ordinary"), None);

        let doom = journal.record_npc_death(NpcId::Tovan);
        assert!(!doom);
        assert_eq!(journal.status("tovan_ordinary"), None);

        journal.record(QuestAction::TalkedToNemi);
        assert_eq!(journal.status("tovan_ordinary"), None);
    }

    #[test]
    fn critical_active_quest_fails_and_triggers_doom_when_depended_npc_dies() {
        let mut catalog = test_journal().catalog;
        catalog.0.push(quest_with_dependency(
            "tovan_critical",
            vec![Condition::SessionStart],
            true,
        ));
        catalog.validate().expect("valid critical quest");

        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        assert_eq!(journal.status("tovan_critical"), Some(QuestStatus::Active));

        let doom = journal.record_npc_death(NpcId::Tovan);
        assert!(doom);
        assert_eq!(journal.status("tovan_critical"), Some(QuestStatus::Failed));
    }

    #[test]
    fn critical_untaken_quest_triggers_doom_without_journal_entry_when_depended_npc_dies() {
        let mut catalog = test_journal().catalog;
        catalog.0.push(quest_with_dependency(
            "tovan_critical",
            vec![Condition::Action(QuestAction::TalkedToNemi)],
            true,
        ));
        catalog.validate().expect("valid critical quest");

        let mut journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        assert_eq!(journal.status("tovan_critical"), None);

        let doom = journal.record_npc_death(NpcId::Tovan);
        assert!(doom);
        assert_eq!(journal.status("tovan_critical"), None);

        // Even if the trigger action happens afterwards, the quest is never offered.
        journal.record(QuestAction::TalkedToNemi);
        assert_eq!(journal.status("tovan_critical"), None);
    }

    #[test]
    fn quests_without_dependencies_behave_unchanged_when_npcs_die() {
        let mut journal = test_journal();
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Active));

        let doom = journal.record_npc_death(NpcId::Nemi);
        assert!(!doom);
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Active));

        journal.record(QuestAction::TalkedToNemi);
        journal.record(QuestAction::RecoveredCore);
        journal.record(QuestAction::ReturnedCore);
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Completed));
    }

    #[test]
    fn shared_death_path_fails_quest_and_shows_doom_notice() {
        let mut catalog = test_journal().catalog;
        catalog.0.push(quest_with_dependency(
            "tovan_critical",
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
        assert_eq!(journal.status("tovan_critical"), Some(QuestStatus::Failed));
        let dialogue = app.world().resource::<Dialogue>();
        assert_eq!(
            dialogue.text(),
            Some(dialogue_catalog.notice_text(MAIN_THREAD_BROKEN))
        );
    }

    #[test]
    fn worm_nest_quest_activates_without_relay_or_beacon_and_awards_xp_once() {
        let mut arena = QuestJournal::new_with_auto_track(
            test_journal().catalog,
            WorldLayout::SmokeArena,
            true,
        );
        arena.record(QuestAction::DiscoveredWormNest);
        arena.record(QuestAction::EnteredWormNest);
        arena.record(QuestAction::SightedBroodmother);
        arena.record(QuestAction::DefeatedBroodmother);
        assert_eq!(arena.status(WORM_NEST), None);
        assert_eq!(arena.take_completion_xp(), 0);

        let mut journal = test_journal();
        assert_eq!(journal.status(WORM_NEST), None);
        // Out-of-order sighting before entry does not activate or skip Enter.
        journal.record(QuestAction::DiscoveredWormNest);
        assert_eq!(journal.status(WORM_NEST), Some(QuestStatus::Active));
        assert_eq!(journal.progress[WORM_NEST].outcome, QuestOutcome::Active(0));
        assert_eq!(journal.take_completion_xp(), 0);

        journal.record(QuestAction::DefeatedBroodmother);
        assert_eq!(journal.progress[WORM_NEST].outcome, QuestOutcome::Active(0));
        assert!(journal.progress[WORM_NEST].completed.is_empty());

        let mut fresh = test_journal();
        fresh.record(QuestAction::DiscoveredWormNest);
        assert_eq!(fresh.progress[WORM_NEST].outcome, QuestOutcome::Active(0));

        fresh.record(QuestAction::EnteredWormNest);
        assert_eq!(fresh.progress[WORM_NEST].outcome, QuestOutcome::Active(1));
        assert_eq!(fresh.progress[WORM_NEST].completed, [0]);

        fresh.record(QuestAction::SightedBroodmother);
        assert_eq!(fresh.progress[WORM_NEST].outcome, QuestOutcome::Active(2));
        assert_eq!(fresh.progress[WORM_NEST].completed, [0, 1]);
        assert_eq!(fresh.take_completion_xp(), 0);

        let expected_xp = u64::from(
            fresh
                .catalog
                .completion_xp(WORM_NEST)
                .expect("worm_nest XP"),
        );
        fresh.record(QuestAction::DefeatedBroodmother);
        assert_eq!(fresh.status(WORM_NEST), Some(QuestStatus::Completed));
        assert_eq!(fresh.progress[WORM_NEST].completed, [0, 1, 2]);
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

        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .bypass_change_detection()
                .record(action);
        }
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

        journal.record(QuestAction::TalkedToNemi);
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        // A duplicate record changes neither the occurred set nor any quest.
        journal.record(QuestAction::TalkedToNemi);
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        // Draining completion XP is transient and never bumps.
        journal.take_completion_xp();
        assert_eq!(journal.revision(), initial.wrapping_add(1));

        journal.record_npc_death(NpcId::Orla);
        assert_eq!(journal.revision(), initial.wrapping_add(2));
        journal.record_npc_death(NpcId::Orla);
        assert_eq!(
            journal.revision(),
            initial.wrapping_add(2),
            "a repeated death changes nothing"
        );
    }

    #[test]
    fn revision_bumps_on_craft_progress_and_on_new_dead_npc_insertions_only() {
        let mut catalog = test_journal().catalog;
        let id = "partial_craft";
        let mut quest = quest_with_dependency(id, vec![Condition::SessionStart], false);
        quest.objectives[0].transitions[0].when = Condition::Crafted {
            item: ItemKind::MethanePouch,
            quantity: 2,
        };
        catalog.0.push(quest);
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

        let restored = QuestJournal::from_snapshot(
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
        id: &str,
        starts_when: Vec<Condition>,
        advance_on: QuestAction,
        complete_on: QuestAction,
    ) -> QuestDefinition {
        QuestDefinition {
            id: id.into(),
            title: "Tracking Quest".into(),
            summary: "Summary".into(),
            completion: "Done".into(),
            completion_xp: 10,
            outpost_only: false,
            requires_beacon: false,
            depends_on: Vec::new(),
            critical: false,
            starts_when,
            first_objective: "step".into(),
            interrupts: Vec::new(),
            objectives: vec![
                Objective {
                    id: "step".into(),
                    title: "Step".into(),
                    directions: "Directions".into(),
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
    fn immediately_resolving_quest(id: &str, to: Destination) -> QuestDefinition {
        QuestDefinition {
            id: id.into(),
            title: "Transient Quest".into(),
            summary: "Summary".into(),
            completion: "Done".into(),
            completion_xp: 10,
            outpost_only: false,
            requires_beacon: false,
            depends_on: Vec::new(),
            critical: false,
            starts_when: vec![Condition::Action(QuestAction::DiscoveredInn)],
            first_objective: "step".into(),
            interrupts: Vec::new(),
            objectives: vec![Objective {
                id: "step".into(),
                title: "Step".into(),
                directions: "Directions".into(),
                transitions: vec![Transition {
                    when: Condition::Occurred(QuestAction::DiscoveredInn),
                    to,
                    credit: true,
                    credit_early: false,
                }],
            }],
        }
    }

    fn journal_with_tracking_quests(extra: Vec<QuestDefinition>, auto_track: bool) -> QuestJournal {
        let mut catalog = test_journal().catalog;
        catalog.0.extend(extra);
        catalog.validate().expect("valid tracking test catalog");
        QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, auto_track)
    }

    fn tracked_ids(journal: &QuestJournal) -> Vec<&str> {
        journal
            .tracked_quests()
            .iter()
            .map(|id| id.as_str())
            .collect()
    }

    #[test]
    fn fresh_journal_tracks_session_start_quests_in_catalog_order() {
        let plain = test_journal();
        assert!(plain.auto_track_enabled());
        assert_eq!(tracked_ids(&plain), [LAST_LIGHT]);

        let journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
            ],
            true,
        );
        assert_eq!(journal.status("tracking_alpha"), Some(QuestStatus::Active));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );
    }

    #[test]
    fn auto_tracking_off_before_session_start_leaves_quests_untracked() {
        let journal = journal_with_tracking_quests(
            vec![tracking_quest(
                "tracking_alpha",
                vec![Condition::SessionStart],
                QuestAction::LegacyNemiSamples,
                QuestAction::AteBraisedWorm,
            )],
            false,
        );
        assert!(!journal.auto_track_enabled());
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Active));
        assert_eq!(journal.status("tracking_alpha"), Some(QuestStatus::Active));
        assert!(tracked_ids(&journal).is_empty());

        let mut journal = journal;
        assert!(journal.track_quest(LAST_LIGHT));
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);
    }

    #[test]
    fn simultaneous_starts_track_in_catalog_order_and_evict_the_oldest() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedVey,
                    QuestAction::GreetedTovan,
                ),
                tracking_quest(
                    "tracking_delta",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedOrla,
                    QuestAction::ReportedIseraWalk,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        let revision = journal.revision();
        journal.record(QuestAction::DiscoveredInn);
        assert_eq!(journal.status("tracking_gamma"), Some(QuestStatus::Active));
        assert_eq!(journal.status("tracking_delta"), Some(QuestStatus::Active));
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
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedVey,
                    QuestAction::GreetedTovan,
                ),
            ],
            false,
        );
        assert!(journal.track_quest(LAST_LIGHT));
        assert!(journal.track_quest("tracking_alpha"));
        assert!(journal.track_quest("tracking_beta"));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        journal.record(QuestAction::DiscoveredInn);
        assert_eq!(journal.status("tracking_gamma"), Some(QuestStatus::Active));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"],
            "auto-tracking off leaves the new quest untracked"
        );

        assert!(journal.track_quest("tracking_gamma"));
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
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        let revision = journal.revision();
        assert!(journal.untrack_quest("tracking_alpha"));
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT, "tracking_beta"]);
        assert_eq!(journal.revision(), revision.wrapping_add(1));

        assert!(journal.track_quest("tracking_alpha"));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_beta", "tracking_alpha"],
            "rechecking makes the quest newest"
        );
        assert_eq!(journal.revision(), revision.wrapping_add(2));

        // Checking an already tracked quest does not reorder it newest.
        assert!(!journal.track_quest(LAST_LIGHT));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_beta", "tracking_alpha"]
        );
        assert_eq!(journal.revision(), revision.wrapping_add(2));
    }

    #[test]
    fn duplicate_and_invalid_tracking_requests_change_nothing() {
        let mut journal = test_journal();
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);
        let revision = journal.revision();

        assert!(!journal.track_quest(LAST_LIGHT), "duplicate check");
        assert!(!journal.track_quest("missing_quest"), "unknown quest");
        assert!(!journal.track_quest(OLD_RELAY), "unstarted quest");
        assert!(!journal.untrack_quest(OLD_RELAY), "not tracked");
        assert!(!journal.untrack_quest("missing_quest"), "unknown uncheck");
        assert!(!journal.toggle_tracked("missing_quest"));
        assert!(!journal.toggle_tracked(OLD_RELAY), "unstarted toggle");
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);
        assert_eq!(journal.revision(), revision);

        assert!(journal.toggle_tracked(LAST_LIGHT), "toggle unchecks");
        assert!(tracked_ids(&journal).is_empty());
        assert_eq!(journal.revision(), revision.wrapping_add(1));
        assert!(journal.toggle_tracked(LAST_LIGHT), "toggle rechecks");
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);
        assert_eq!(journal.revision(), revision.wrapping_add(2));

        // A completed quest can no longer be tracked.
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(!journal.is_tracked(LAST_LIGHT));
        let revision = journal.revision();
        assert!(!journal.track_quest(LAST_LIGHT));
        assert!(!journal.toggle_tracked(LAST_LIGHT));
        assert_eq!(journal.revision(), revision);
    }

    #[test]
    fn auto_tracking_preference_only_affects_future_activations() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedVey,
                    QuestAction::GreetedTovan,
                ),
                tracking_quest(
                    "tracking_delta",
                    vec![Condition::Action(QuestAction::LegacyNemiSamples)],
                    QuestAction::GreetedOrla,
                    QuestAction::ReportedIseraWalk,
                ),
            ],
            true,
        );
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);

        let revision = journal.revision();
        journal.set_auto_track_enabled(false);
        assert!(!journal.auto_track_enabled());
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);
        assert_eq!(
            journal.revision(),
            revision,
            "the preference alone must not notify revision consumers"
        );

        journal.record(QuestAction::DiscoveredInn);
        assert_eq!(journal.status("tracking_gamma"), Some(QuestStatus::Active));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT],
            "activations while off are not tracked"
        );

        journal.set_auto_track_enabled(true);
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT],
            "turning it back on does not retroactively track gamma"
        );

        journal.record(QuestAction::LegacyNemiSamples);
        assert_eq!(journal.status("tracking_delta"), Some(QuestStatus::Active));
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT, "tracking_delta"]);
        assert!(!journal.is_tracked("tracking_gamma"));
    }

    #[test]
    fn objective_advancement_never_reorders_or_tracks_a_quest() {
        let mut tracked = journal_with_tracking_quests(
            vec![tracking_quest(
                "tracking_alpha",
                vec![Condition::SessionStart],
                QuestAction::AteBraisedWorm,
                QuestAction::DebriefedAuditor,
            )],
            true,
        );
        assert_eq!(tracked_ids(&tracked), [LAST_LIGHT, "tracking_alpha"]);
        tracked.record(QuestAction::TalkedToNemi);
        assert!(
            matches!(
                tracked.progress[LAST_LIGHT].outcome,
                QuestOutcome::Active(1)
            ),
            "the last light objective advanced"
        );
        assert_eq!(tracked_ids(&tracked), [LAST_LIGHT, "tracking_alpha"]);
        tracked.record(QuestAction::AteBraisedWorm);
        assert!(
            matches!(
                tracked.progress["tracking_alpha"].outcome,
                QuestOutcome::Active(1)
            ),
            "alpha's objective advanced"
        );
        assert_eq!(
            tracked_ids(&tracked),
            [LAST_LIGHT, "tracking_alpha"],
            "objective changes keep tracking order"
        );

        let mut untracked = journal_with_tracking_quests(
            vec![tracking_quest(
                "tracking_gamma",
                vec![Condition::Action(QuestAction::DiscoveredInn)],
                QuestAction::GreetedVey,
                QuestAction::GreetedTovan,
            )],
            false,
        );
        untracked.record(QuestAction::DiscoveredInn);
        untracked.record(QuestAction::GreetedVey);
        assert!(
            matches!(
                untracked.progress["tracking_gamma"].outcome,
                QuestOutcome::Active(1)
            ),
            "gamma's objective advanced while untracked"
        );
        assert!(untracked.expects(QuestAction::GreetedTovan));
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
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::AteBraisedWorm,
                    QuestAction::DebriefedAuditor,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::ReportedIseraWalk,
                ),
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedVey,
                    QuestAction::GreetedTovan,
                ),
            ],
            false,
        );
        assert!(journal.track_quest(LAST_LIGHT));
        assert!(journal.track_quest("tracking_alpha"));
        assert!(journal.track_quest("tracking_beta"));
        journal.record(QuestAction::DiscoveredInn);
        assert_eq!(journal.status("tracking_gamma"), Some(QuestStatus::Active));
        assert!(!journal.is_tracked("tracking_gamma"));
        journal.take_completion_xp();

        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
        assert!(journal.is_complete(LAST_LIGHT));
        assert!(!journal.is_tracked(LAST_LIGHT));
        assert_eq!(
            tracked_ids(&journal),
            ["tracking_alpha", "tracking_beta"],
            "the freed slot stays empty instead of backfilling gamma"
        );
        assert!(!journal.is_tracked("tracking_gamma"));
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
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        // Returning the core completes the last light and, in the same
        // settle, starts Old Relay and Rest Before the Relay.
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            journal.record(action);
        }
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
            ["tracking_beta", OLD_RELAY, REST_BEFORE_THE_RELAY],
            "the completed quest's slot frees before additions, so only \
             the second addition evicts, and catalog order puts old relay first"
        );
    }

    #[test]
    fn npc_death_removes_a_tracked_quest_without_backfilling() {
        let mut journal = journal_with_tracking_quests(
            vec![
                quest_with_dependency("tovan_tracked", vec![Condition::SessionStart], false),
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedVey,
                    QuestAction::GreetedTovan,
                ),
            ],
            false,
        );
        assert!(journal.track_quest(LAST_LIGHT));
        assert!(journal.track_quest("tovan_tracked"));
        journal.record(QuestAction::DiscoveredInn);
        assert_eq!(journal.status("tracking_gamma"), Some(QuestStatus::Active));

        assert!(!journal.record_npc_death(NpcId::Tovan));
        assert_eq!(journal.status("tovan_tracked"), Some(QuestStatus::Failed));
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT],
            "the failed quest leaves tracking and gamma is not backfilled"
        );
        assert!(!journal.is_tracked("tracking_gamma"));
        assert_eq!(journal.take_completion_xp(), 0);
    }

    #[test]
    fn quests_resolving_on_start_are_never_tracked_and_evict_nobody() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
                immediately_resolving_quest("transient_complete", Destination::Complete),
                immediately_resolving_quest(
                    "transient_failure",
                    Destination::Fail("Resolved at once".into()),
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        journal.record(QuestAction::DiscoveredInn);
        assert_eq!(
            journal.status("transient_complete"),
            Some(QuestStatus::Completed)
        );
        assert_eq!(
            journal.status("transient_failure"),
            Some(QuestStatus::Failed)
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"],
            "transient starts never enter tracking or evict a survivor"
        );
        let reward = u64::from(
            journal
                .catalog
                .completion_xp("transient_complete")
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
    fn tracking_manipulation_leaves_progression_and_xp_unchanged() {
        let catalog = test_journal().catalog;
        let mut manipulated =
            QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
        let mut plain = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        let progress_of = |journal: &QuestJournal| {
            journal
                .entries()
                .map(|(quest, progress)| {
                    (
                        quest.id.clone(),
                        progress.outcome.clone(),
                        progress.completed.clone(),
                        progress.crafted,
                    )
                })
                .collect::<Vec<_>>()
        };
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
            QuestAction::EnteredRelay,
            QuestAction::OpenedArchiveGate,
            QuestAction::ReadSurveyLog,
            QuestAction::RestedAtBed,
        ] {
            manipulated.record(action);
            plain.record(action);
            // Interleave every flavour of tracking manipulation.
            manipulated.track_quest(LAST_LIGHT);
            manipulated.track_quest(OLD_RELAY);
            manipulated.untrack_quest(LAST_LIGHT);
            manipulated.toggle_tracked(OLD_RELAY);
            manipulated.toggle_tracked("missing_quest");
            manipulated.set_auto_track_enabled(false);
            manipulated.set_auto_track_enabled(true);
            assert_eq!(
                progress_of(&manipulated),
                progress_of(&plain),
                "tracking must not change progression at {action:?}"
            );
            assert_eq!(
                manipulated.take_completion_xp(),
                plain.take_completion_xp(),
                "tracking must not change XP at {action:?}"
            );
        }
        assert!(manipulated.is_complete(LAST_LIGHT));
        assert!(manipulated.is_complete(OLD_RELAY));
        assert!(manipulated.is_complete(REST_BEFORE_THE_RELAY));
    }

    #[test]
    fn restoring_a_snapshot_restores_the_saved_tracked_quests() {
        let journal = test_journal();
        assert_eq!(tracked_ids(&journal), [LAST_LIGHT]);
        let saved = journal.snapshot();
        assert_eq!(
            saved.tracked,
            [LAST_LIGHT.to_owned()],
            "the snapshot carries the tracked choices in tracking order"
        );
        let restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("snapshot restores");
        assert_eq!(restored.status(LAST_LIGHT), Some(QuestStatus::Active));
        assert_eq!(
            tracked_ids(&restored),
            [LAST_LIGHT],
            "restoring brings back exactly the checkpoint's tracked choices"
        );
        assert!(
            restored.auto_track_enabled(),
            "restored journals keep the default-on preference"
        );
    }

    #[test]
    fn restoring_a_snapshot_that_offers_the_cavern_report_keeps_the_saved_tracking() {
        let mut journal = test_journal();
        // Return through the hatch before the beacon route can start
        // the cavern quest, then finish Old Relay without ever being
        // offered the report in the live run.
        journal.record(QuestAction::ReturnedThroughRelayHatch);
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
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
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &saved)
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
    fn changing_tracked_quests_after_a_checkpoint_does_not_change_the_restore() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
            ],
            true,
        );
        assert_eq!(
            tracked_ids(&journal),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"],
            "the checkpoint starts with a full tracked list"
        );
        let saved = journal.snapshot();

        assert!(journal.untrack_quest("tracking_alpha"));
        assert!(journal.untrack_quest(LAST_LIGHT));
        assert!(journal.track_quest(LAST_LIGHT));
        assert_eq!(tracked_ids(&journal), ["tracking_beta", LAST_LIGHT]);

        let restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("checkpoint restores");
        assert_eq!(
            tracked_ids(&restored),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"],
            "restore brings back the checkpoint choices in their saved order"
        );
    }

    #[test]
    fn the_oldest_restored_tracked_quest_is_evicted_on_the_next_addition() {
        let journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::Action(QuestAction::DiscoveredInn)],
                    QuestAction::GreetedVey,
                    QuestAction::GreetedTovan,
                ),
            ],
            true,
        );
        let saved = journal.snapshot();
        let mut restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("checkpoint restores");
        assert_eq!(
            tracked_ids(&restored),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        restored.record(QuestAction::DiscoveredInn);
        assert_eq!(restored.status("tracking_gamma"), Some(QuestStatus::Active));
        assert_eq!(
            tracked_ids(&restored),
            ["tracking_alpha", "tracking_beta", "tracking_gamma"],
            "tracking a fourth quest evicts the restored oldest choice first"
        );
    }

    #[test]
    fn a_manually_unchecked_quest_stays_unchecked_when_restored_with_auto_tracking_on() {
        let mut journal = journal_with_tracking_quests(
            vec![tracking_quest(
                "tracking_gamma",
                vec![Condition::Action(QuestAction::DiscoveredInn)],
                QuestAction::GreetedVey,
                QuestAction::GreetedTovan,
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
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &saved)
                .expect("checkpoint restores");
        assert!(
            tracked_ids(&restored).is_empty(),
            "restore does not recheck a manually unchecked active quest"
        );
        assert!(
            restored.auto_track_enabled(),
            "the preference is runtime state; the save does not carry it"
        );

        restored.record(QuestAction::DiscoveredInn);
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
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
                tracking_quest(
                    "tracking_gamma",
                    vec![Condition::SessionStart],
                    QuestAction::GreetedOrla,
                    QuestAction::ReportedIseraWalk,
                ),
            ],
            true,
        );
        let catalog = journal.catalog.clone();
        let mut saved = journal.snapshot();

        saved.tracked = vec![LAST_LIGHT.to_owned(), LAST_LIGHT.to_owned()];
        let error = QuestJournal::from_snapshot(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("a duplicate tracked ID is rejected");
        assert!(error.contains("Duplicate tracked quest"), "{error}");

        saved.tracked = vec!["missing_quest".to_owned()];
        let error = QuestJournal::from_snapshot(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("an unknown tracked ID is rejected");
        assert!(error.contains("Unknown tracked quest"), "{error}");

        saved.tracked = vec![OLD_RELAY.to_owned()];
        let error = QuestJournal::from_snapshot(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("an unstarted tracked quest is rejected");
        assert!(error.contains("is not active"), "{error}");

        saved.tracked = vec![
            LAST_LIGHT.to_owned(),
            "tracking_alpha".to_owned(),
            "tracking_beta".to_owned(),
            "tracking_gamma".to_owned(),
        ];
        let error = QuestJournal::from_snapshot(catalog.clone(), WorldLayout::Campaign, &saved)
            .err()
            .expect("more tracked IDs than the cap is rejected");
        assert!(error.contains("exceed the limit"), "{error}");

        let mut completed = test_journal();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
        ] {
            completed.record(action);
        }
        assert!(completed.is_complete(LAST_LIGHT));
        let mut saved = completed.snapshot();
        saved.tracked = vec![LAST_LIGHT.to_owned()];
        let error = QuestJournal::from_snapshot(completed.catalog, WorldLayout::Campaign, &saved)
            .err()
            .expect("a completed tracked quest is rejected");
        assert!(error.contains("is not active"), "{error}");
    }

    #[test]
    fn saved_tracked_quests_round_trip_through_the_save_codec() {
        let mut journal = journal_with_tracking_quests(
            vec![
                tracking_quest(
                    "tracking_alpha",
                    vec![Condition::SessionStart],
                    QuestAction::LegacyNemiSamples,
                    QuestAction::AteBraisedWorm,
                ),
                tracking_quest(
                    "tracking_beta",
                    vec![Condition::SessionStart],
                    QuestAction::SpokeToAuditor,
                    QuestAction::DebriefedAuditor,
                ),
            ],
            true,
        );
        let full = journal.snapshot();
        let decoded: SavedJournal =
            bitcode::decode(&bitcode::encode(&full)).expect("a full tracked list decodes");
        assert_eq!(decoded.tracked, full.tracked);
        let restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &decoded)
                .expect("the decoded checkpoint restores");
        assert_eq!(
            tracked_ids(&restored),
            [LAST_LIGHT, "tracking_alpha", "tracking_beta"]
        );

        for id in [LAST_LIGHT, "tracking_alpha", "tracking_beta"] {
            assert!(journal.untrack_quest(id));
        }
        let empty = journal.snapshot();
        let decoded: SavedJournal =
            bitcode::decode(&bitcode::encode(&empty)).expect("an empty tracked list decodes");
        assert!(decoded.tracked.is_empty());
        let restored =
            QuestJournal::from_snapshot(journal.catalog.clone(), WorldLayout::Campaign, &decoded)
                .expect("the decoded empty checkpoint restores");
        assert!(tracked_ids(&restored).is_empty());
    }
}
