//! Quest definitions, their objective graphs and cross-catalog references.
//! The journal that progresses them lives in gameplay.

use crate::{
    ContentId, FactCatalog, FactId, ItemKind, Items, LocationId, Locations, ModularCatalog, NpcId,
    Npcs, Placements, Powers, QuestAction, QuestEvent, QuestPredicate, SourcePath,
    facts::validate_milestone_facts,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

crate::catalog_id!(
    /// A quest's identity. Membership comes from the quest catalog;
    /// the constants below are only the quests Rust mechanics single out.
    QuestId
);

pub const LAST_LIGHT: QuestId = QuestId::new("last_light");
pub const OLD_RELAY: QuestId = QuestId::new("old_relay");
pub const RELIGHT_BEACON: QuestId = QuestId::new("relight_beacon");
pub const CONTAIN_THE_HUSHCAPS: QuestId = QuestId::new("contain_the_hushcaps");
/// The *Contain the Hushcaps* objective whose authored defeat requirement
/// opens the southwest crossing gate.
pub const CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE: &str = "defeat_hushcaps";
#[cfg(any(test, feature = "test-support"))]
pub const TOVANS_MYCELIUM: QuestId = QuestId::new("tovans_mycelium");
#[cfg(any(test, feature = "test-support"))]
pub const TOVANS_CRAFTING: QuestId = QuestId::new("tovans_crafting");
#[cfg(any(test, feature = "test-support"))]
pub const LEARN_TO_COOK: QuestId = QuestId::new("learn_to_cook");
pub const WORM_NEST: QuestId = QuestId::new("worm_nest");
#[cfg(any(test, feature = "test-support"))]
pub const SECOND_LIGHT: QuestId = QuestId::new("second_light");
pub const REST_BEFORE_THE_RELAY: QuestId = QuestId::new("rest_before_the_relay");
pub const REST_BEFORE_THE_RELAY_OBJECTIVE: &str = "sleep_at_cot";
pub const AUDITOR_MEETING: QuestId = QuestId::new("auditor_meeting");
pub const INN_DEBRIEF: QuestId = QuestId::new("inn_debrief");
#[cfg(any(test, feature = "test-support"))]
pub const GREET_THE_CARAVAN: QuestId = QuestId::new("greet_the_caravan");
pub const INN_INFESTATION: QuestId = QuestId::new("inn_infestation");
/// The inn hunt's first objective: defeat the storeroom roach placement.
pub const INN_INFESTATION_STOREROOM_OBJECTIVE: &str = "clear_storeroom";
/// The inn hunt's second objective: defeat every cellar roach placement.
pub const INN_INFESTATION_CELLAR_OBJECTIVE: &str = "clear_cellar";
pub const FIND_YOUR_FOOTING: QuestId = QuestId::new("find_your_footing");
#[cfg(any(test, feature = "test-support"))]
pub const WAYSTONE_REPAIR: QuestId = QuestId::new("waystone_repair");

/// When a confirmed defeat of a named encounter placement qualifies
/// for an authored [`Condition::Defeated`] requirement.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum DefeatWindow {
    /// Defeats count whenever they happen, even before the quest starts.
    /// A restored session reconciles these from the surviving encounter
    /// records, so clearing a place early still counts after a reload.
    Always,
    /// Defeats count once the quest has started, in any of its objectives,
    /// but defeats before the quest starts never count.
    FromQuestStart,
    /// Defeats count only while the objective is the current one.
    /// Entering the objective starts the count over.
    CurrentObjective,
}

/// An authored requirement to defeat distinct named encounter placements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefeatRequirement {
    pub placements: Vec<ContentId>,
    /// Distinct placements that must be defeated; every named placement
    /// when the authored condition omits `count`.
    pub threshold: u32,
    pub window: DefeatWindow,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub enum Condition {
    SessionStart,
    Action(QuestAction),
    Occurred(QuestAction),
    Event(QuestEvent),
    Remembered(QuestEvent),
    HasFact(FactId),
    LocationDiscovered(LocationId),
    QuestCompleted(QuestId),
    QuestFailed(QuestId),
    Predicate(QuestPredicate),
    /// A fresh consumption of this edible item, recorded only after
    /// eating succeeds. Like `Crafted`, it counts only while its
    /// objective is current and is never remembered or replayed.
    Ate(ItemKind),
    /// Studying a manual for this Power succeeded while this objective
    /// was current. Never remembered; early credit uses a dialogue fact.
    LearnedPower(ContentId),
    /// The player completed casting this Power while this objective
    /// was current. Never remembered.
    CastPower(ContentId),
    Crafted {
        item: ItemKind,
        quantity: u32,
    },
    Defeated {
        placements: Vec<ContentId>,
        /// Distinct placements that must be defeated. Zero, the default,
        /// requires every named placement.
        #[serde(default)]
        count: u32,
        window: DefeatWindow,
    },
}

impl Condition {
    fn is_persistent(&self) -> bool {
        matches!(self, Self::Predicate(_) | Self::Defeated { .. })
            || self.legacy_predicate().is_some()
    }

    /// Whether this condition is settled history a quest may credit early:
    /// a remembered form, or a defeat requirement whose window lets it be
    /// satisfied before its objective becomes current.
    fn is_history_leaf(&self) -> bool {
        match self {
            Self::Defeated { window, .. } => *window != DefeatWindow::CurrentObjective,
            _ => self
                .with_predicate(QuestPredicate::is_history_leaf)
                .unwrap_or(false),
        }
    }

    pub fn with_predicate<T>(&self, use_predicate: impl FnOnce(&QuestPredicate) -> T) -> Option<T> {
        match self {
            Self::Predicate(predicate) => Some(use_predicate(predicate)),
            legacy => legacy.legacy_predicate().as_ref().map(use_predicate),
        }
    }

    /// Whether this condition is exactly `HasFact(fact)`, however it was written.
    pub fn is_fact(&self, fact: FactId) -> bool {
        self.with_predicate(|predicate| *predicate == QuestPredicate::HasFact(fact))
            .unwrap_or(false)
    }

    fn legacy_predicate(&self) -> Option<QuestPredicate> {
        Some(match *self {
            Self::Occurred(action) => QuestPredicate::Occurred(action),
            Self::Remembered(event) => QuestPredicate::Remembered(event),
            Self::HasFact(fact) => QuestPredicate::HasFact(fact),
            Self::LocationDiscovered(location) => QuestPredicate::LocationDiscovered(location),
            Self::QuestCompleted(id) => QuestPredicate::QuestCompleted(id),
            Self::QuestFailed(id) => QuestPredicate::QuestFailed(id),
            _ => return None,
        })
    }
}

#[derive(Clone, Deserialize)]
pub enum Destination {
    Objective(String),
    Complete,
    Fail(String),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub when: Condition,
    pub to: Destination,
    #[serde(default = "credit_objective")]
    pub credit: bool,
    #[serde(default)]
    pub credit_early: bool,
}

fn credit_objective() -> bool {
    true
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interrupt {
    pub on: QuestAction,
    pub reason: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub id: String,
    pub title: String,
    pub directions: String,
    /// The backpack count the journal shows while this objective is active.
    #[serde(default)]
    pub carry_goal: Option<CarryGoal>,
    pub transitions: Vec<Transition>,
}

/// Items an objective asks the player to hold.
/// It only drives the journal's counter: the transition decides what advances.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarryGoal {
    pub item: ItemKind,
    pub quantity: u32,
}

impl Objective {
    pub fn carry_goal(&self) -> Option<(ItemKind, u32)> {
        self.carry_goal.map(|goal| (goal.item, goal.quantity))
    }

    pub fn craft_goal(&self) -> Option<(ItemKind, u32)> {
        self.craft_transition()
            .map(|(item, quantity, _)| (item, quantity))
    }

    pub fn craft_transition(&self) -> Option<(ItemKind, u32, &Transition)> {
        self.transitions
            .iter()
            .find_map(|transition| match transition.when {
                Condition::Crafted { item, quantity } => Some((item, quantity, transition)),
                _ => None,
            })
    }

    /// The distinct defeats this objective asks for, when it has a defeat goal.
    pub fn defeat_goal(&self) -> Option<u32> {
        self.defeat_requirement()
            .map(|requirement| requirement.threshold)
    }

    /// The authored defeat requirement, borrowed from the catalog.
    /// Validation allows at most one per objective.
    pub fn defeat_requirement_ref(&self) -> Option<(&[ContentId], u32, DefeatWindow)> {
        self.transitions.iter().find_map(|transition| {
            if let Condition::Defeated {
                placements,
                count,
                window,
            } = &transition.when
            {
                Some((
                    placements.as_slice(),
                    if *count == 0 {
                        u32::try_from(placements.len()).expect("named placements fit in u32")
                    } else {
                        *count
                    },
                    *window,
                ))
            } else {
                None
            }
        })
    }

    /// The authored defeat requirement, when this objective has one.
    pub fn defeat_requirement(&self) -> Option<DefeatRequirement> {
        self.defeat_requirement_ref()
            .map(|(placements, threshold, window)| DefeatRequirement {
                placements: placements.to_vec(),
                threshold,
                window,
            })
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestDefinition {
    pub id: QuestId,
    pub title: String,
    pub summary: String,
    pub completion: String,
    pub completion_xp: u32,
    #[serde(default)]
    pub outpost_only: bool,
    #[serde(default)]
    pub requires_beacon: bool,
    #[serde(default)]
    pub depends_on: Vec<NpcId>,
    #[serde(default)]
    pub critical: bool,
    /// Opt-in guard-hostility policy: while the shared guard alarm
    /// stands the quest cannot start, and raising the alarm fails
    /// an active quest with this authored reason. Quests without
    /// the declaration are unaffected either way.
    #[serde(default)]
    pub guard_hostility: Option<String>,
    pub starts_when: Vec<Condition>,
    pub first_objective: String,
    #[serde(default)]
    pub interrupts: Vec<Interrupt>,
    pub objectives: Vec<Objective>,
    #[serde(skip)]
    pub source: SourcePath,
}

impl QuestDefinition {
    pub fn depends_on_npc(&self, npc: NpcId) -> bool {
        self.depends_on.contains(&npc)
    }

    pub fn has_dead_dependency(&self, dead_npcs: &BTreeSet<NpcId>) -> bool {
        self.depends_on.iter().any(|npc| dead_npcs.contains(npc))
    }

    pub fn objective_index(&self, id: &str) -> Option<usize> {
        self.objectives
            .iter()
            .position(|objective| objective.id == id)
    }

    /// Every condition the definition reads, with the field that holds it.
    fn conditions(&self) -> impl Iterator<Item = (String, &Condition)> {
        self.starts_when
            .iter()
            .map(|condition| ("starts_when".to_owned(), condition))
            .chain(self.objectives.iter().flat_map(|objective| {
                objective.transitions.iter().map(|transition| {
                    (
                        format!("objectives.{}.transitions.when", objective.id),
                        &transition.when,
                    )
                })
            }))
    }

    /// An objective may carry one defeat goal over distinct named
    /// placements, with a count from one to the number of placements.
    fn validate_defeat_goals(&self, objective: &Objective) -> Result<(), String> {
        let mut defeat_goals = objective.transitions.iter().filter_map(|transition| {
            if let Condition::Defeated {
                placements, count, ..
            } = &transition.when
            {
                Some((placements, count))
            } else {
                None
            }
        });
        if let Some((placements, count)) = defeat_goals.next() {
            let named: BTreeSet<_> = placements.iter().collect();
            let impossible =
                u32::try_from(placements.len()).is_ok_and(|available| *count > available);
            if placements.is_empty()
                || named.len() != placements.len()
                || impossible
                || defeat_goals.next().is_some()
            {
                return Err(format!(
                    "Quest {} objective {} field transitions.when can have only one \
                     defeat goal, naming distinct placements with a count between \
                     1 and the number of placements",
                    self.id, objective.id
                ));
            }
        }
        Ok(())
    }

    fn validate(&self, ids: &BTreeSet<QuestId>) -> Result<(), String> {
        if self.completion_xp == 0 {
            return Err(format!("Quest {} needs positive completion_xp", self.id));
        }
        if self.starts_when.is_empty() || self.objectives.is_empty() {
            return Err(format!(
                "Quest {} needs an activation rule and objectives",
                self.id
            ));
        }
        for condition in &self.starts_when {
            let disallowed = match condition {
                Condition::Crafted { .. } => Some("Crafted"),
                Condition::Ate(_) => Some("Ate"),
                Condition::LearnedPower(_) => Some("LearnedPower"),
                Condition::CastPower(_) => Some("CastPower"),
                Condition::Defeated { .. } => Some("Defeated"),
                _ => None,
            };
            if let Some(name) = disallowed {
                return Err(format!(
                    "Quest {} uses {name} as an activation rule",
                    self.id
                ));
            }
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
            if objective.carry_goal.is_some_and(|goal| goal.quantity == 0) {
                return Err(format!(
                    "Quest {} objective {} field carry_goal needs a positive quantity",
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
            self.validate_defeat_goals(objective)?;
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
                && (!transition.when.is_history_leaf()
                    || !transition.credit
                    || matches!(transition.to, Destination::Fail(_)))
            {
                return Err(format!(
                    "Quest {} uses credit_early on a transition that does not credit a history condition",
                    self.id
                ));
            }
        }
        for (field, condition) in self.conditions() {
            if let Some(result) = condition.with_predicate(|predicate| {
                predicate.validate_quests(&|id| ids.contains(&id) && id != self.id)
            }) {
                result.map_err(|error| format!("Quest {} field {field} {error}", self.id))?;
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

        if self
            .guard_hostility
            .as_ref()
            .is_some_and(|reason| reason.trim().is_empty())
        {
            return Err(format!(
                "Quest {} field guard_hostility has a blank failure reason",
                self.id
            ));
        }
        self.validate_objective_graph()?;
        Ok(())
    }

    fn validate_objective_graph(&self) -> Result<(), String> {
        // Structural reachability over the objective graph. Conditions are
        // treated as potentially true; predicate satisfiability and external
        // event producers are out of scope for this check.
        let mut forward: Vec<Vec<usize>> = vec![Vec::new(); self.objectives.len()];
        let mut backward: Vec<Vec<usize>> = vec![Vec::new(); self.objectives.len()];
        for (index, objective) in self.objectives.iter().enumerate() {
            for transition in &objective.transitions {
                if let Destination::Objective(target) = &transition.to {
                    let target = self
                        .objective_index(target)
                        .expect("validated transition target");
                    forward[index].push(target);
                    backward[target].push(index);
                }
            }
        }
        let mut entered = BTreeSet::new();
        let mut stack = vec![
            self.objective_index(&self.first_objective)
                .expect("validated first objective"),
        ];
        while let Some(index) = stack.pop() {
            if entered.insert(index) {
                stack.extend(forward[index].iter().copied());
            }
        }
        // An objective that can be credited early needs no activation path:
        // settling marks it completed before it becomes active.
        let disconnected: BTreeSet<&str> = self
            .objectives
            .iter()
            .enumerate()
            .filter(|(index, objective)| {
                !entered.contains(index)
                    && !objective
                        .transitions
                        .iter()
                        .any(|transition| transition.credit_early)
            })
            .map(|(_, objective)| objective.id.as_str())
            .collect();
        if !disconnected.is_empty() {
            return Err(format!(
                "Quest {} has disconnected objectives with no activation or credit path: {}",
                self.id,
                disconnected.iter().copied().collect::<Vec<_>>().join(", ")
            ));
        }
        // Interrupts, a depended-on NPC's death, and a declared
        // guard-hostility policy fail the quest from any active
        // objective, so such quests always have a legal exit.
        let universally_exitable = !self.interrupts.is_empty()
            || !self.depends_on.is_empty()
            || self.guard_hostility.is_some();
        if !universally_exitable {
            let mut can_exit = BTreeSet::new();
            let mut stack: Vec<usize> = self
                .objectives
                .iter()
                .enumerate()
                .filter(|(_, objective)| {
                    objective.transitions.iter().any(|transition| {
                        matches!(transition.to, Destination::Complete | Destination::Fail(_))
                    })
                })
                .map(|(index, _)| index)
                .collect();
            while let Some(index) = stack.pop() {
                if can_exit.insert(index) {
                    stack.extend(backward[index].iter().copied());
                }
            }
            let trapped: BTreeSet<&str> = entered
                .iter()
                .filter(|index| !can_exit.contains(index))
                .map(|&index| self.objectives[index].id.as_str())
                .collect();
            if !trapped.is_empty() {
                return Err(format!(
                    "Quest {} has objectives with no possible exit to completion or failure: {}",
                    self.id,
                    trapped.iter().copied().collect::<Vec<_>>().join(", ")
                ));
            }
        }
        Ok(())
    }
}

#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct QuestCatalog(Vec<QuestDefinition>);

impl QuestCatalog {
    pub(crate) const PATH: &str = "quests/catalog.quest.ron";

    /// Check every ID that quests borrow from another catalog.
    pub fn validate_references(
        &self,
        npcs: &Npcs,
        facts: &FactCatalog,
        items: &Items,
        placements: &Placements,
        locations: &Locations,
        powers: &Powers,
    ) -> Result<(), String> {
        let encounter_ids: BTreeSet<ContentId> =
            placements.encounters().map(|entry| entry.id).collect();
        for quest in &self.0 {
            for objective in &quest.objectives {
                if let Some(requirement) = objective.defeat_requirement()
                    && let Some(placement) = requirement
                        .placements
                        .iter()
                        .find(|placement| !encounter_ids.contains(placement))
                {
                    return Err(format!(
                        "{}: Quest {} field objectives.{}.transitions.when names unknown \
                         encounter placement {placement}",
                        quest.source, quest.id, objective.id
                    ));
                }
                let goals = [
                    ("carry_goal", objective.carry_goal()),
                    ("transitions.when", objective.craft_goal()),
                ];
                for (field, goal) in goals {
                    let Some((item, _)) = goal else {
                        continue;
                    };
                    items.require(item).map_err(|error| {
                        format!(
                            "{}: Quest {} field objectives.{}.{field}: {error}",
                            quest.source, quest.id, objective.id
                        )
                    })?;
                }
            }
            if let Some(npc) = quest.depends_on.iter().find(|&&npc| !npcs.contains(npc)) {
                return Err(format!(
                    "{}: Quest {} field depends_on names unknown NPC {npc}",
                    quest.source, quest.id
                ));
            }
            for (field, condition) in quest.conditions() {
                let result = match *condition {
                    Condition::Event(event) => event.validate(npcs),
                    Condition::Ate(item) => items.require(item).and_then(|_| {
                        if items[item].food_effects().is_some() {
                            Ok(())
                        } else {
                            Err(format!("names {item}, which cannot be eaten"))
                        }
                    }),
                    Condition::LearnedPower(power) | Condition::CastPower(power) => {
                        powers.get(power).map(|_| ())
                    }
                    _ => condition
                        .with_predicate(|predicate| {
                            predicate.validate(self, npcs, facts, locations)
                        })
                        .unwrap_or(Ok(())),
                };
                result.map_err(|error| {
                    format!(
                        "{}: Quest {} field {field}: {error}",
                        quest.source, quest.id
                    )
                })?;
            }
        }
        // The dialogue-milestone facts bespoke Rust readers depend
        // on must be declared because those readers reference them
        // whether or not any authored quest condition does, so a
        // consistent rename would otherwise pass reference
        // validation while silently detaching the readers.
        validate_milestone_facts(facts)?;
        Ok(())
    }

    /// Every definition, in authored order.
    pub fn iter(&self) -> std::slice::Iter<'_, QuestDefinition> {
        self.0.iter()
    }

    /// Test fixtures edit parsed definitions rather than patching RON text.
    #[cfg(any(test, feature = "test-support"))]
    pub fn quests_mut(&mut self) -> &mut Vec<QuestDefinition> {
        &mut self.0
    }

    pub fn get(&self, id: QuestId) -> Option<&QuestDefinition> {
        self.0.iter().find(|quest| quest.id == id)
    }

    /// The authored defeat requirement of one quest objective, borrowed
    /// from the catalog so per-tick readers never clone the placement list.
    pub fn defeat_requirement_ref(
        &self,
        quest: QuestId,
        objective: &str,
    ) -> Option<(&[ContentId], u32, DefeatWindow)> {
        self.get(quest).and_then(|quest| {
            quest
                .objectives
                .iter()
                .find(|entry| entry.id == objective)
                .and_then(Objective::defeat_requirement_ref)
        })
    }

    /// The authored defeat requirement of one quest objective, when it has one.
    pub fn defeat_requirement(&self, quest: QuestId, objective: &str) -> Option<DefeatRequirement> {
        self.defeat_requirement_ref(quest, objective)
            .map(|(placements, threshold, window)| DefeatRequirement {
                placements: placements.to_vec(),
                threshold,
                window,
            })
    }

    pub fn contains(&self, id: QuestId) -> bool {
        self.get(id).is_some()
    }

    /// Whether recording `action` can activate the quest.
    pub fn starts_on(&self, id: QuestId, action: QuestAction) -> bool {
        self.0
            .iter()
            .any(|quest| quest.id == id && quest.starts_when.contains(&Condition::Action(action)))
    }

    /// Whether recording `fact` can activate the quest.
    pub fn starts_on_fact(&self, id: QuestId, fact: FactId) -> bool {
        self.get(id)
            .is_some_and(|quest| quest.starts_when.iter().any(|rule| rule.is_fact(fact)))
    }

    /// Whether any quest objective advances once `fact` is recorded.
    pub fn awaits_fact(&self, fact: FactId) -> bool {
        self.0
            .iter()
            .flat_map(|quest| &quest.objectives)
            .flat_map(|objective| &objective.transitions)
            .any(|transition| transition.when.is_fact(fact))
    }

    /// Whether any quest objective advances on `action`.
    pub fn awaits(&self, action: QuestAction) -> bool {
        self.0
            .iter()
            .flat_map(|quest| &quest.objectives)
            .flat_map(|objective| &objective.transitions)
            .any(|transition| transition.when == Condition::Action(action))
    }

    pub fn completion_xp(&self, id: QuestId) -> Option<u32> {
        self.get(id).map(|quest| quest.completion_xp)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn authored_order(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|quest| quest.id.key().to_owned())
            .collect()
    }

    /// The data-root-relative file that authored the quest.
    pub fn source_of(&self, id: QuestId) -> Option<&str> {
        self.0
            .iter()
            .find(|quest| quest.id == id)
            .map(|quest| quest.source.as_str())
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut sources = BTreeMap::new();
        for quest in &self.0 {
            if let Some(first) = sources.insert(quest.id, &quest.source) {
                return Err(format!(
                    "Duplicate quest ID {} in {first} and {}",
                    quest.id, quest.source
                ));
            }
        }
        let ids: BTreeSet<QuestId> = sources.into_keys().collect();
        for required in [
            LAST_LIGHT,
            OLD_RELAY,
            RELIGHT_BEACON,
            CONTAIN_THE_HUSHCAPS,
            WORM_NEST,
            REST_BEFORE_THE_RELAY,
            AUDITOR_MEETING,
            INN_INFESTATION,
            FIND_YOUR_FOOTING,
        ] {
            if !ids.contains(&required) {
                return Err(format!(
                    "{}: The quest catalog is missing {required}",
                    Self::PATH
                ));
            }
        }
        for quest in &self.0 {
            quest
                .validate(&ids)
                .map_err(|error| format!("{}: {error}", quest.source))?;
        }
        Ok(())
    }
}

impl ModularCatalog for QuestCatalog {
    const PATH: &'static str = Self::PATH;
    const EXTENSION: &'static str = "quest.ron";

    fn set_source(&mut self, source: &SourcePath) {
        for quest in &mut self.0 {
            quest.source = source.clone();
        }
    }

    fn append(&mut self, later: Self) {
        self.0.extend(later.0);
    }

    fn validate_assembled(&self) -> Result<(), String> {
        self.validate()
    }
}

#[cfg(test)]
#[path = "quests_tests.rs"]
mod tests;
