//! The vocabulary the `data/dialogue/` catalog authors gameplay topics with:
//! conditions that decide what is offered, and outcomes that apply effects and reply.
//! Gameplay evaluates and applies them.
//!
//! A new quest conversation should need only RON.
//! Add a condition or an effect here when a conversation needs a rule
//! that other conversations could reuse.

use crate::{
    BackgroundId, ContentId, DefenseGroup, FactCatalog, FactId, ItemKind, Items, LocationId,
    Locations, NpcId, Npcs, OrderRank, Placements, Powers, QuestAction, QuestCatalog, QuestEvent,
    QuestId, QuestPredicate, Recipes, ShopId, Shops, Skills, kind_limit,
};
use serde::Deserialize;
use std::collections::BTreeSet;

/// A fact about the live game. Authored lists of conditions hold when every entry does.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum DialogueCondition {
    QuestActive(QuestId),
    QuestComplete(QuestId),
    Predicate(QuestPredicate),
    /// The quest has not started, and recording `action` would start it now.
    CanStart {
        quest: QuestId,
        action: QuestAction,
    },
    /// An active quest's current objective advances on this action.
    Expects(QuestAction),
    /// The quest has not started, and recording `fact` would start it now.
    CanStartOnFact {
        quest: QuestId,
        fact: FactId,
    },
    /// An active quest's current objective advances once this fact is recorded.
    ExpectsFact(FactId),
    Occurred(QuestAction),
    Remembered(QuestEvent),
    HasFact(FactId),
    LocationDiscovered(LocationId),
    /// The named quest objective's authored defeat requirement is satisfied.
    Defeated {
        quest: QuestId,
        objective: String,
    },
    BeaconPowered,
    HasItem {
        item: ItemKind,
        count: u32,
    },
    /// The item's single copy has been issued to the player by the
    /// unique-item transfer (handover, corpse loot or console).
    UniqueItemIssued(ItemKind),
    /// The backpack can accept this many more of the item.
    CanCarry {
        item: ItemKind,
        count: u32,
    },
    /// The player has learned this Power, however they came by it.
    KnowsPower(ContentId),
    /// The player's confirmed standing in The Order is this rank or higher.
    OrderRankAtLeast(OrderRank),
    /// The profession chosen at creation, for flavor lines.
    Background(BackgroundId),
    /// The speaker is a merchant whose shop is unlocked.
    CanTrade,
    GuardsHostile,
    Not(Box<DialogueCondition>),
    Any(Vec<DialogueCondition>),
    All(Vec<DialogueCondition>),
}

/// A change an outcome makes. Effects apply in authored order.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum DialogueEffect {
    Record(QuestAction),
    Emit(QuestEvent),
    RecordFact(FactId),
    LearnRecipe(ContentId),
    TakeItem {
        item: ItemKind,
        count: u32,
    },
    /// Hand over whatever the player lacks to carry `count` of the item.
    EnsureItem {
        item: ItemKind,
        count: u32,
    },
    /// Hand over `count` copies of the item even if the player already carries some.
    GiveItem {
        item: ItemKind,
        count: u32,
    },
    /// Transfer the item's single copy from the speaker, who must
    /// currently hold it, recording its one-time issuance. Only for
    /// items whose catalog definition names an initial holder.
    TransferUniqueItem {
        item: ItemKind,
    },
    /// Take the items and pay the player's Charm-adjusted sell price for them.
    SellItem {
        item: ItemKind,
        count: u32,
    },
    UnlockShop(ShopId),
    /// Set the player's confirmed standing in The Order.
    SetOrderRank(OrderRank),
    /// Raise the permanent or renewal-scoped alarm for a registered
    /// defending group (such as provoking a story Clan camp).
    RaiseAlarm(ContentId),
}

/// One way a chosen topic can resolve.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueOutcome {
    /// Names this outcome in validation errors and tests; unique within its topic.
    pub id: String,
    #[serde(default)]
    pub when: Vec<DialogueCondition>,
    #[serde(default)]
    pub effects: Vec<DialogueEffect>,
    pub text: String,
}

/// The catalogs that dialogue rules refer to by ID.
#[derive(Clone, Copy)]
pub struct DialogueReferences<'a> {
    pub npcs: &'a Npcs,
    pub shops: &'a Shops,
    pub items: &'a Items,
    pub recipes: &'a Recipes,
    pub skills: &'a Skills,
    pub powers: &'a Powers,
    pub quests: &'a QuestCatalog,
    pub facts: &'a FactCatalog,
    pub locations: &'a Locations,
    pub placements: &'a Placements,
}

impl DialogueCondition {
    /// Whether this condition holding proves a fact that `proof` recognizes in a leaf.
    /// `Not` proves nothing, which only ever rejects a catalog that could have been safe.
    fn proves(&self, proof: &impl Fn(&Self) -> bool) -> bool {
        match self {
            Self::Any(conditions) => conditions.iter().all(|condition| condition.proves(proof)),
            Self::All(conditions) => conditions.iter().any(|condition| condition.proves(proof)),
            Self::Not(_) => false,
            leaf => proof(leaf),
        }
    }

    fn validate_shape(&self) -> Result<(), String> {
        match self {
            Self::Predicate(predicate) => predicate.validate_shape(),
            Self::Not(condition) => condition.validate_shape(),
            Self::Any(conditions) | Self::All(conditions) => {
                if conditions.is_empty() {
                    return Err("has an empty Any or All".into());
                }
                conditions.iter().try_for_each(Self::validate_shape)
            }
            Self::HasItem { item, count } | Self::CanCarry { item, count } => {
                validate_count(*item, *count)
            }
            Self::OrderRankAtLeast(OrderRank::None) => {
                Err("asks for at least no Order rank, which always holds".into())
            }
            _ => Ok(()),
        }
    }

    fn validate_references(&self, references: DialogueReferences<'_>) -> Result<(), String> {
        let quests = references.quests;
        match self {
            Self::Predicate(predicate) => validate_predicate(predicate, references)
                .map_err(|error| format!("field Predicate.{error}"))?,
            Self::QuestActive(quest) => {
                validate_predicate(&QuestPredicate::QuestActive(*quest), references)
                    .map_err(|_| format!("field QuestActive names unknown quest {quest}"))?;
            }
            Self::QuestComplete(quest) => {
                validate_predicate(&QuestPredicate::QuestCompleted(*quest), references)
                    .map_err(|_| format!("field QuestComplete names unknown quest {quest}"))?;
            }
            Self::CanStart { quest, action } => {
                if !quests.contains(*quest) {
                    return Err(format!("field CanStart.quest names unknown quest {quest}"));
                }
                if !quests.starts_on(*quest, *action) {
                    return Err(format!("can never hold: {action:?} does not start {quest}"));
                }
            }
            Self::Expects(action) => {
                if !quests.awaits(*action) {
                    return Err(format!("can never hold: no objective awaits {action:?}"));
                }
            }
            Self::CanStartOnFact { quest, fact } => {
                if !quests.contains(*quest) {
                    return Err(format!(
                        "field CanStartOnFact.quest names unknown quest {quest}"
                    ));
                }
                references
                    .facts
                    .require(*fact)
                    .map_err(|error| format!("field CanStartOnFact.fact: {error}"))?;
                if !quests.starts_on_fact(*quest, *fact) {
                    return Err(format!("can never hold: {fact} does not start {quest}"));
                }
            }
            Self::ExpectsFact(fact) => {
                references
                    .facts
                    .require(*fact)
                    .map_err(|error| format!("field ExpectsFact: {error}"))?;
                if !quests.awaits_fact(*fact) {
                    return Err(format!("can never hold: no objective awaits {fact}"));
                }
            }
            Self::HasItem { item, .. } | Self::CanCarry { item, .. } => {
                references.items.require(*item)?;
            }
            Self::UniqueItemIssued(item) => {
                references.items.require(*item)?;
                if !references.items[*item].is_unique_transferable() {
                    return Err(format!(
                        "field UniqueItemIssued names {item}, which has no initial holder"
                    ));
                }
            }
            Self::Not(condition) => condition.validate_references(references)?,
            Self::Any(conditions) | Self::All(conditions) => {
                for condition in conditions {
                    condition.validate_references(references)?;
                }
            }
            Self::KnowsPower(power) => {
                if references.powers.get(*power).is_err() {
                    return Err(format!("names unknown power {power}"));
                }
            }
            Self::Remembered(event) => {
                validate_predicate(&QuestPredicate::Remembered(*event), references)
                    .map_err(|error| format!("field {error}"))?;
            }
            Self::HasFact(fact) => {
                validate_predicate(&QuestPredicate::HasFact(*fact), references)
                    .map_err(|error| format!("field {error}"))?;
            }
            Self::LocationDiscovered(location) => {
                validate_predicate(&QuestPredicate::LocationDiscovered(*location), references)
                    .map_err(|error| format!("field {error}"))?;
            }
            Self::Defeated { quest, objective } => {
                validate_predicate(
                    &QuestPredicate::Defeated {
                        quest: *quest,
                        objective: objective.clone(),
                    },
                    references,
                )
                .map_err(|error| format!("field Defeated: {error}"))?;
            }
            Self::Occurred(_)
            | Self::BeaconPowered
            | Self::OrderRankAtLeast(_)
            | Self::Background(_)
            | Self::CanTrade
            | Self::GuardsHostile => {}
        }
        Ok(())
    }
}

fn validate_predicate(
    predicate: &QuestPredicate,
    references: DialogueReferences<'_>,
) -> Result<(), String> {
    predicate.validate(
        references.quests,
        references.npcs,
        references.facts,
        references.locations,
    )
}

impl DialogueEffect {
    /// The item stack this effect moves, if any.
    fn stack(&self) -> Option<(ItemKind, u32)> {
        match *self {
            Self::TransferUniqueItem { item } => Some((item, 1)),
            Self::TakeItem { item, count }
            | Self::EnsureItem { item, count }
            | Self::GiveItem { item, count }
            | Self::SellItem { item, count } => Some((item, count)),
            Self::Record(_)
            | Self::Emit(_)
            | Self::RecordFact(_)
            | Self::LearnRecipe(_)
            | Self::UnlockShop(_)
            | Self::SetOrderRank(_)
            | Self::RaiseAlarm(_) => None,
        }
    }

    /// Whether `condition` holding guarantees that this effect's stack can move.
    fn is_guarded_by(&self, condition: &DialogueCondition) -> bool {
        let Some((moved, needed)) = self.stack() else {
            return true;
        };
        condition.proves(&|leaf| match *leaf {
            DialogueCondition::HasItem { item, count } => {
                !matches!(self, Self::GiveItem { .. }) && item == moved && count >= needed
            }
            DialogueCondition::CanCarry { item, count } => {
                matches!(
                    self,
                    Self::EnsureItem { .. }
                        | Self::GiveItem { .. }
                        | Self::TransferUniqueItem { .. }
                ) && item == moved
                    && count >= needed
            }
            _ => false,
        })
    }

    fn validate_references(
        &self,
        references: DialogueReferences<'_>,
        speaker: NpcId,
    ) -> Result<(), String> {
        if let Some((item, _)) = self.stack() {
            references.items.require(item)?;
        }
        match self {
            Self::Emit(event) => event
                .validate(references.npcs)
                .map_err(|error| format!("effect Emit: {error}")),
            Self::RecordFact(fact) => references
                .facts
                .require(*fact)
                .map_err(|error| format!("effect RecordFact: {error}")),
            Self::LearnRecipe(recipe) if references.recipes.get(*recipe).is_none() => {
                Err(format!("teaches unknown recipe {recipe}"))
            }
            // A uniquely transferable item moves only through the
            // transfer effect, which keeps its single copy and
            // issuance atomic; the plain item effects could create,
            // duplicate or confiscate it outside that record.
            Self::TakeItem { item, .. }
            | Self::GiveItem { item, .. }
            | Self::EnsureItem { item, .. }
            | Self::SellItem { item, .. }
                if references.items[*item].is_unique_transferable() =>
            {
                Err(format!(
                    "effect moves uniquely transferable {item}; use TransferUniqueItem so its single copy and issuance stay atomic"
                ))
            }
            Self::SellItem { item, .. } if references.items[*item].base_value().is_none() => {
                Err(format!("sells {item}, which has no trade value"))
            }
            // The speaker must be the item's initial holder: the
            // transfer moves the copy out of the speaker's own bag,
            // so any other speaker could never perform it.
            Self::TransferUniqueItem { item }
                if references.items[*item].initial_holder() != Some(speaker) =>
            {
                Err(format!(
                    "effect TransferUniqueItem: {item} is held by {}, not by speaker {speaker}",
                    references.items[*item]
                        .initial_holder()
                        .map_or_else(|| "nobody".into(), |holder| holder.to_string())
                ))
            }
            Self::UnlockShop(shop) => references
                .shops
                .require(*shop)
                .map(drop)
                .map_err(|error| format!("effect UnlockShop: {error}")),
            Self::RaiseAlarm(group_id) => DefenseGroup::by_id(*group_id)
                .map(drop)
                .ok_or_else(|| format!("effect RaiseAlarm: unknown defense group {group_id}")),
            _ => Ok(()),
        }
    }
}

fn validate_count(item: ItemKind, count: u32) -> Result<(), String> {
    let limit = kind_limit(item);
    if !(1..=limit).contains(&count) {
        return Err(format!("needs a count of {item} in 1..={limit}"));
    }
    Ok(())
}

pub fn validate_conditions(conditions: &[DialogueCondition]) -> Result<(), String> {
    conditions
        .iter()
        .try_for_each(DialogueCondition::validate_shape)
}

pub fn validate_condition_references(
    conditions: &[DialogueCondition],
    references: DialogueReferences<'_>,
) -> Result<(), String> {
    conditions
        .iter()
        .try_for_each(|condition| condition.validate_references(references))
}

/// Check everything about a topic's outcomes that needs no other catalog.
/// `offered_when` is the topic's own conditions, which still hold when it is chosen.
pub fn validate_outcomes(
    outcomes: &[DialogueOutcome],
    offered_when: &[DialogueCondition],
) -> Result<(), String> {
    let Some((last, earlier)) = outcomes.split_last() else {
        return Err("needs at least one outcome".into());
    };
    if !last.when.is_empty() {
        return Err(format!(
            "needs an unconditional final outcome, but {} has conditions",
            last.id
        ));
    }
    if let Some(blocking) = earlier.iter().find(|outcome| outcome.when.is_empty()) {
        return Err(format!(
            "has unreachable outcomes after unconditional {}",
            blocking.id
        ));
    }
    let mut ids = BTreeSet::new();
    for outcome in outcomes {
        if outcome.id.trim().is_empty() || !ids.insert(outcome.id.as_str()) {
            return Err(format!(
                "has a blank or duplicate outcome ID {:?}",
                outcome.id
            ));
        }
        outcome
            .validate(offered_when)
            .map_err(|error| format!("outcome {} {error}", outcome.id))?;
    }
    Ok(())
}

pub fn validate_outcome_references(
    outcomes: &[DialogueOutcome],
    references: DialogueReferences<'_>,
    speaker: NpcId,
) -> Result<(), String> {
    for outcome in outcomes {
        validate_condition_references(&outcome.when, references)
            .and_then(|()| {
                outcome
                    .effects
                    .iter()
                    .try_for_each(|effect| effect.validate_references(references, speaker))
            })
            .map_err(|error| format!("outcome {} {error}", outcome.id))?;
    }
    Ok(())
}

const HARDCODED_QUEST_BANNERS: [&str; 3] =
    ["QUEST STARTED /", "QUEST COMPLETE /", "QUEST FAILED /"];
const HARDCODED_RECIPE_BANNER: &str = "RECIPE LEARNED /";

/// Reject hand-authored quest or recipe status banner suffixes so banners come
/// solely from structured transitions.
pub fn reject_hardcoded_quest_banner(text: &str) -> Result<(), String> {
    let upper = text.to_ascii_uppercase();
    if let Some(marker) = HARDCODED_QUEST_BANNERS
        .iter()
        .find(|&&marker| upper.contains(marker))
    {
        return Err(format!(
            "hardcodes quest banner {marker:?}; quest status banners are generated from QuestJournal transitions"
        ));
    }
    if upper.contains(HARDCODED_RECIPE_BANNER) {
        return Err(format!(
            "hardcodes recipe banner {HARDCODED_RECIPE_BANNER:?}; recipe banners are generated from recipe unlock transitions"
        ));
    }
    Ok(())
}

impl DialogueOutcome {
    fn validate(&self, offered_when: &[DialogueCondition]) -> Result<(), String> {
        if self.text.trim().is_empty() {
            return Err("has blank text".into());
        }
        reject_hardcoded_quest_banner(&self.text)?;
        validate_conditions(&self.when)?;
        let mut moved = BTreeSet::new();
        for effect in &self.effects {
            let Some((item, count)) = effect.stack() else {
                continue;
            };
            validate_count(item, count)?;
            // One guard cannot prove two moves of the same item.
            if !moved.insert(item) {
                return Err(format!("moves {item} more than once"));
            }
            if !offered_when
                .iter()
                .chain(&self.when)
                .any(|condition| effect.is_guarded_by(condition))
            {
                return Err(format!(
                    "moves {count} {item} without a HasItem or CanCarry condition that allows it"
                ));
            }
        }
        Ok(())
    }
}
