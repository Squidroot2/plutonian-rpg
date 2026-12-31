//! The saved form of the journal: capture, the reference and tracked-list
//! checks a checkpoint must pass, and reconstruction from it.
//! The save layer owns the file section and cross-section rules.

use super::defeat::DefeatCredit;
use super::journal::{INITIAL_REVISION, QuestJournal, QuestOutcome, QuestProgress};
use super::tracking::MAX_TRACKED_QUESTS;
use crate::{
    content::{ContentId, ItemKind, NpcId, Npcs},
    experience::DiscoveredLocations,
    quest::{FactCatalog, FactId, QuestAction, QuestCatalog, QuestEvent, QuestId},
    world::WorldLayout,
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// World state a checkpoint saves beside the journal,
/// which reconstruction needs before anything may settle.
#[derive(Clone, Copy, Default)]
pub struct RestoredWorld<'a> {
    pub guards_hostile: bool,
    pub dead_npcs: &'a [NpcId],
    pub discovered: Option<&'a DiscoveredLocations>,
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
        let tracked = resolve_tracked(catalog, &progress, &self.tracked)?;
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

/// Reject a saved tracked list naming a quest that cannot be
/// tracked in the restored run: more IDs than the tracked cap,
/// a repeated ID, an ID absent from the catalog, or an ID whose
/// saved progress is not active.
fn resolve_tracked(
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

impl QuestJournal {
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

    /// Rebuild a journal from a checkpoint without replaying its history.
    /// Settled progress pays no XP and queues no notices again.
    /// Auto-tracking stays off while reconciling, so the saved tracked list
    /// is never added to; the returned journal has the default preference,
    /// which the caller replaces with the player's for future starts.
    pub fn from_snapshot(
        catalog: QuestCatalog,
        layout: WorldLayout,
        snapshot: &SavedJournal,
        npcs: &Npcs,
        facts: &FactCatalog,
        world: RestoredWorld,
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
            defeat_credit,
            tracked,
            auto_track: false,
            ..default()
        };
        // Hostility and deaths come first: anything settled without them
        // could start a quest that either one blocks.
        journal.seed_hostility_and_dead_npcs(world.guards_hostile, world.dead_npcs.iter().copied());
        if journal.has_occurred(QuestAction::ReturnedThroughRelayHatch) {
            journal.offer_cavern_report();
        }
        // Loading refreshes journal-driven UI through state changes,
        // so the revision restarts here.
        journal.revision = INITIAL_REVISION;
        if let Some(discovered) = world.discovered {
            journal.sync_discovered_locations(discovered.0.iter().copied());
        }
        journal.auto_track = true;
        journal.clear_pending_transitions();
        Ok(journal)
    }
}
