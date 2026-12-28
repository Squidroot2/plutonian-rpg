use crate::{
    content::{LocationId, Locations, NpcId, Npcs},
    quest::{
        FactCatalog, FactId, QuestAction, QuestCatalog, QuestEvent, QuestId, QuestJournal,
        QuestStatus,
    },
};
use serde::Deserialize;

/// Read-only rules over quest state and remembered history.
/// World rules can use these without a speaker, inventory, or live trigger.
#[derive(Clone, Deserialize, PartialEq, Eq)]
pub enum QuestPredicate {
    QuestActive(QuestId),
    #[serde(alias = "QuestComplete")]
    QuestCompleted(QuestId),
    QuestFailed(QuestId),
    QuestUnstarted(QuestId),
    Occurred(QuestAction),
    Remembered(QuestEvent),
    HasFact(FactId),
    /// The NPC's death is recorded, from live reactions or a restored
    /// checkpoint. A completed quest dependency stays completed, so
    /// gates that must not direct the player to a dead NPC pair this
    /// with the quest's own progress instead of reading death alone.
    NpcDead(NpcId),
    /// The player has discovered this catalog Location. Durable
    /// discovery is owned by the location discovery system and
    /// mirrored into the journal, so the predicate holds however
    /// long ago the discovery happened, including before the quest
    /// reading it existed.
    LocationDiscovered(LocationId),
    /// The named quest objective's authored defeat requirement is satisfied.
    Defeated {
        quest: QuestId,
        objective: String,
    },
    Not(Box<Self>),
    Any(Vec<Self>),
    All(Vec<Self>),
}

impl QuestPredicate {
    pub fn holds(&self, journal: &QuestJournal) -> bool {
        match self {
            Self::QuestActive(id) => journal.status(*id) == Some(QuestStatus::Active),
            Self::QuestCompleted(id) => journal.is_complete(*id),
            Self::QuestFailed(id) => journal.status(*id) == Some(QuestStatus::Failed),
            Self::QuestUnstarted(id) => journal.status(*id).is_none(),
            Self::Occurred(action) => journal.has_occurred(*action),
            Self::Remembered(event) => journal.remembers(*event),
            Self::HasFact(fact) => journal.has_fact(*fact),
            Self::NpcDead(npc) => journal.is_npc_dead(*npc),
            Self::LocationDiscovered(location) => journal.is_location_discovered(*location),
            Self::Defeated { quest, objective } => journal.defeat_satisfied(*quest, objective),
            Self::Not(predicate) => !predicate.holds(journal),
            Self::Any(predicates) => predicates.iter().any(|predicate| predicate.holds(journal)),
            Self::All(predicates) => predicates.iter().all(|predicate| predicate.holds(journal)),
        }
    }

    pub(super) fn is_history_leaf(&self) -> bool {
        matches!(
            self,
            Self::Occurred(_)
                | Self::Remembered(_)
                | Self::HasFact(_)
                | Self::LocationDiscovered(_)
        )
    }

    /// Validate an authored world predicate before evaluating it.
    pub fn validate(
        &self,
        quests: &QuestCatalog,
        npcs: &Npcs,
        facts: &FactCatalog,
        locations: &Locations,
    ) -> Result<(), String> {
        self.validate_quests(&|id| quests.contains(id))?;
        self.check_leaves(&|leaf| {
            if let Self::Defeated { quest, objective } = leaf
                && quests.defeat_requirement(*quest, objective).is_none()
            {
                return Err(format!(
                    "Defeated names quest {quest} objective {objective} without a defeat requirement"
                ));
            }
            Ok(())
        })?;
        self.validate_history(npcs, facts, locations)
    }

    pub(super) fn validate_shape(&self) -> Result<(), String> {
        self.check_leaves(&|_| Ok(()))
    }

    pub(super) fn validate_quests(
        &self,
        valid_quest: &impl Fn(QuestId) -> bool,
    ) -> Result<(), String> {
        self.check_leaves(&|leaf| {
            let (field, id) = match leaf {
                Self::QuestActive(id) => ("QuestActive", id),
                Self::QuestCompleted(id) => ("QuestCompleted", id),
                Self::QuestFailed(id) => ("QuestFailed", id),
                Self::QuestUnstarted(id) => ("QuestUnstarted", id),
                Self::Defeated { quest, .. } => ("Defeated", quest),
                _ => return Ok(()),
            };
            if !valid_quest(*id) {
                return Err(format!("{field} has an invalid quest reference: {id}"));
            }
            Ok(())
        })
    }

    pub(super) fn validate_history(
        &self,
        npcs: &Npcs,
        facts: &FactCatalog,
        locations: &Locations,
    ) -> Result<(), String> {
        self.check_leaves(&|leaf| match leaf {
            Self::Remembered(event) => event
                .validate(npcs)
                .map_err(|error| format!("Remembered: {error}")),
            Self::HasFact(fact) => facts
                .require(*fact)
                .map_err(|error| format!("HasFact: {error}")),
            Self::NpcDead(npc) if !npcs.contains(*npc) => {
                Err(format!("NpcDead names unknown NPC {npc}"))
            }
            Self::LocationDiscovered(location) if !locations.contains(*location) => Err(format!(
                "LocationDiscovered names unknown Location {location}"
            )),
            _ => Ok(()),
        })
    }

    fn check_leaves(&self, check: &impl Fn(&Self) -> Result<(), String>) -> Result<(), String> {
        match self {
            Self::Not(predicate) => predicate
                .check_leaves(check)
                .map_err(|error| format!("Not.{error}")),
            Self::Any(predicates) | Self::All(predicates) => {
                if predicates.is_empty() {
                    return Err("has an empty Any or All".into());
                }
                predicates
                    .iter()
                    .enumerate()
                    .try_for_each(|(index, predicate)| {
                        let group = if matches!(self, Self::Any(_)) {
                            "Any"
                        } else {
                            "All"
                        };
                        predicate
                            .check_leaves(check)
                            .map_err(|error| format!("{group}[{index}].{error}"))
                    })
            }
            leaf => check(leaf),
        }
    }
}
