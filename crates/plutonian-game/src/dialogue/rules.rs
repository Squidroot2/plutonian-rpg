//! The vocabulary the `data/dialogue/` catalog authors gameplay topics with:
//! conditions that decide what is offered, and outcomes that apply effects and reply.
//!
//! A new quest conversation should need only RON.
//! Add a condition or an effect here when a conversation needs a rule
//! that other conversations could reuse.

use super::{DialogueContextMut, DialogueContextRef};
use crate::{
    content::{
        BackgroundId, ContentId, Items, LocationId, Locations, Npcs, Powers, Recipes, ShopId,
        Shops, Skills,
    },
    inventory::{Inventory, ItemKind},
    order::OrderRank,
    quest::{FactCatalog, FactId, QuestAction, QuestCatalog, QuestEvent, QuestId, QuestPredicate},
    trading::item_prices,
};
use bevy::prelude::DetectChangesMut;
use serde::Deserialize;
use std::collections::BTreeSet;

/// A fact about the live game. Authored lists of conditions hold when every entry does.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Condition {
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
    Not(Box<Condition>),
    Any(Vec<Condition>),
    All(Vec<Condition>),
}

/// A change an outcome makes. Effects apply in authored order.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Effect {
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
pub(super) struct Outcome {
    /// Names this outcome in validation errors and tests; unique within its topic.
    pub(super) id: String,
    #[serde(default)]
    when: Vec<Condition>,
    #[serde(default)]
    effects: Vec<Effect>,
    pub(super) text: String,
}

/// The catalogs that dialogue rules refer to by ID.
#[derive(Clone, Copy)]
pub(crate) struct DialogueReferences<'a> {
    pub(crate) npcs: &'a Npcs,
    pub(crate) shops: &'a Shops,
    pub(crate) items: &'a Items,
    pub(crate) recipes: &'a Recipes,
    pub(crate) skills: &'a Skills,
    pub(crate) powers: &'a Powers,
    pub(crate) quests: &'a QuestCatalog,
    pub(crate) facts: &'a FactCatalog,
    pub(crate) locations: &'a Locations,
    pub(crate) placements: &'a crate::content::Placements,
}

pub(super) fn all_hold(conditions: &[Condition], context: &DialogueContextRef<'_>) -> bool {
    conditions.iter().all(|condition| condition.holds(context))
}

/// Pick the first outcome whose conditions hold, then apply its effects.
/// Every condition is read before any effect, so an effect never changes the choice.
/// Returns `None` when the selected outcome's effects cannot all apply: no other
/// outcome is tried, no reply is owed, and every gameplay owner is left untouched,
/// so the caller can refresh its choices instead of presenting a success.
pub(super) fn resolve<'a>(
    outcomes: &'a [Outcome],
    context: &mut DialogueContextMut<'_>,
) -> Option<&'a Outcome> {
    let outcome = {
        let context = context.as_read_only();
        outcomes
            .iter()
            .find(|outcome| all_hold(&outcome.when, &context))
            .expect("dialogue loading requires a final unconditional outcome")
    };
    apply_effects(&outcome.effects, context).then_some(outcome)
}

/// Apply an ordered effect list as a whole, or not at all.
///
/// Every fallible operation is first checked against a projected inventory
/// that accounts for earlier transfers in the list, including remaining
/// capacity. Only when every operation can succeed are the effects committed,
/// once and in authored order, through their gameplay owners. A failed check
/// therefore leaves inventory, scrip, recipes, shop flags, journal and queued
/// XP untouched. The other effects (journal, recipe, shop, rank) cannot fail.
pub(super) fn apply_effects(effects: &[Effect], context: &mut DialogueContextMut<'_>) -> bool {
    let mut projected = (*context.inventory).clone();
    if !effects
        .iter()
        .all(|effect| effect.can_apply(&mut projected, context))
    {
        return false;
    }
    for effect in effects {
        effect.apply(context);
    }
    true
}

impl Condition {
    fn holds(&self, context: &DialogueContextRef<'_>) -> bool {
        let journal = context.journal;
        match self {
            Self::Predicate(predicate) => predicate.holds(journal),
            Self::QuestActive(quest) => QuestPredicate::QuestActive(*quest).holds(journal),
            Self::QuestComplete(quest) => QuestPredicate::QuestCompleted(*quest).holds(journal),
            Self::CanStart { quest, action } => journal.can_start(*quest, *action),
            Self::Expects(action) => journal.expects(*action),
            Self::CanStartOnFact { quest, fact } => journal.can_start_on_fact(*quest, *fact),
            Self::ExpectsFact(fact) => journal.expects_fact(*fact),
            Self::Occurred(action) => QuestPredicate::Occurred(*action).holds(journal),
            Self::Remembered(event) => QuestPredicate::Remembered(*event).holds(journal),
            Self::HasFact(fact) => QuestPredicate::HasFact(*fact).holds(journal),
            Self::LocationDiscovered(location) => {
                QuestPredicate::LocationDiscovered(*location).holds(journal)
            }
            Self::Defeated { quest, objective } => QuestPredicate::Defeated {
                quest: *quest,
                objective: objective.clone(),
            }
            .holds(journal),
            Self::BeaconPowered => journal.beacon_powered(),
            Self::HasItem { item, count } => context.inventory.count(*item) >= *count,
            Self::UniqueItemIssued(item) => journal.is_unique_item_issued(*item),
            Self::CanCarry { item, count } => {
                context.inventory.can_add(*item, *count, context.items)
            }
            Self::KnowsPower(power) => context.known_powers.knows(*power),
            Self::OrderRankAtLeast(rank) => context.order_rank >= *rank,
            Self::Background(background) => context.background == Some(*background),
            Self::CanTrade => context.can_trade,
            Self::GuardsHostile => context.guards_hostile,
            Self::Not(condition) => !condition.holds(context),
            Self::Any(conditions) => conditions.iter().any(|condition| condition.holds(context)),
            Self::All(conditions) => all_hold(conditions, context),
        }
    }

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

impl Effect {
    /// Whether this effect's item move (if any) succeeds against `inventory`,
    /// applying the move to it so later effects see earlier transfers.
    /// `EnsureItem` hands over only what bringing the total to `count` lacks,
    /// while `GiveItem` adds the full quantity on top of what is carried.
    fn inventory_move(&self, inventory: &mut Inventory, items: &Items) -> bool {
        match *self {
            Self::TakeItem { item, count } | Self::SellItem { item, count } => {
                inventory.remove(item, count)
            }
            Self::EnsureItem { item, count } => {
                let missing = count.saturating_sub(inventory.count(item));
                missing == 0 || inventory.add(item, missing, items)
            }
            Self::GiveItem { item, count } => inventory.add(item, count, items),
            // Handled against the speaker's inventory in `can_apply`
            // and `apply`; it never moves the player's projected bag
            // on its own.
            Self::TransferUniqueItem { .. } => true,
            Self::Record(_)
            | Self::Emit(_)
            | Self::RecordFact(_)
            | Self::LearnRecipe(_)
            | Self::UnlockShop(_)
            | Self::SetOrderRank(_)
            | Self::RaiseAlarm(_) => true,
        }
    }

    /// Whether this effect can apply (against the projected inventory, which
    /// this updates) once earlier effects in its list have been accounted for.
    fn can_apply(&self, projected: &mut Inventory, context: &DialogueContextMut<'_>) -> bool {
        match *self {
            Self::TransferUniqueItem { item } => {
                // Reserve the bag entry the transfer will take, so a
                // later effect in the same outcome is checked against
                // the combined capacity, not the pre-transfer bag:
                // otherwise both checks pass, the transfer commits,
                // and the later grant panics on a bag with no entries left.
                context.speaker_inventory.as_deref().is_some_and(|holder| {
                    crate::inventory::can_transfer_unique_item_from_inventory(
                        item,
                        context.items,
                        &context.journal,
                        holder,
                        projected,
                    )
                    .is_ok()
                }) && projected.add(item, 1, context.items)
            }
            Self::SellItem { item, .. } => {
                item_prices(context.items, item, context.charm).is_some()
                    && self.inventory_move(projected, context.items)
            }
            _ => self.inventory_move(projected, context.items),
        }
    }

    /// Commit this effect through its gameplay owner. Item moves were proven
    /// by `can_apply` against the projected inventory in authored order, so a
    /// failure here would mean the check and the commit diverged.
    fn apply(&self, context: &mut DialogueContextMut<'_>) {
        match *self {
            Self::Record(action) => context.journal.record(action),
            Self::Emit(event) => context.journal.record_event(event),
            Self::RecordFact(fact) => context.journal.record_fact(fact),
            Self::LearnRecipe(recipe) => context.known_recipes.learn(recipe),
            Self::TakeItem { .. } | Self::EnsureItem { .. } | Self::GiveItem { .. } => {
                assert!(
                    self.inventory_move(&mut context.inventory, context.items),
                    "checked effects apply in order"
                );
            }
            Self::TransferUniqueItem { item } => {
                let holder = context
                    .speaker_inventory
                    .as_deref_mut()
                    .expect("checked effects name a holder");
                crate::inventory::transfer_unique_item_from_inventory(
                    item,
                    context.items,
                    &mut context.journal,
                    holder,
                    &mut context.inventory,
                )
                .expect("checked effects transfer in order");
            }
            Self::SellItem { item, count } => {
                let payout = item_prices(context.items, item, context.charm)
                    .expect("checked effects sell a tradable item")
                    .sell
                    .saturating_mul(u64::from(count));
                assert!(
                    self.inventory_move(&mut context.inventory, context.items),
                    "checked effects apply in order"
                );
                context.scrip.0 = context.scrip.0.saturating_add(payout);
            }
            Self::UnlockShop(shop) => context.shop_unlocks.unlock(shop),
            Self::SetOrderRank(rank) => {
                context.order_rank.set_if_neq(rank);
            }
            Self::RaiseAlarm(group_id) => {
                let group = crate::hostility::DefenseGroup::by_id(group_id)
                    .expect("validated dialogue alarm names a registered defense group");
                if let Some(alarms) = context.pending_alarms.as_deref_mut() {
                    alarms.push(group);
                }
            }
        }
    }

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
    fn is_guarded_by(&self, condition: &Condition) -> bool {
        let Some((moved, needed)) = self.stack() else {
            return true;
        };
        condition.proves(&|leaf| match *leaf {
            Condition::HasItem { item, count } => {
                !matches!(self, Self::GiveItem { .. }) && item == moved && count >= needed
            }
            Condition::CanCarry { item, count } => {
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
        speaker: crate::content::NpcId,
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
            Self::RaiseAlarm(group_id) => crate::hostility::DefenseGroup::by_id(*group_id)
                .map(drop)
                .ok_or_else(|| format!("effect RaiseAlarm: unknown defense group {group_id}")),
            _ => Ok(()),
        }
    }
}

fn validate_count(item: ItemKind, count: u32) -> Result<(), String> {
    let limit = Inventory::<ItemKind>::kind_limit(item);
    if !(1..=limit).contains(&count) {
        return Err(format!("needs a count of {item} in 1..={limit}"));
    }
    Ok(())
}

pub(super) fn validate_conditions(conditions: &[Condition]) -> Result<(), String> {
    conditions.iter().try_for_each(Condition::validate_shape)
}

pub(super) fn validate_condition_references(
    conditions: &[Condition],
    references: DialogueReferences<'_>,
) -> Result<(), String> {
    conditions
        .iter()
        .try_for_each(|condition| condition.validate_references(references))
}

/// Check everything about a topic's outcomes that needs no other catalog.
/// `offered_when` is the topic's own conditions, which still hold when it is chosen.
pub(super) fn validate_outcomes(
    outcomes: &[Outcome],
    offered_when: &[Condition],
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

pub(super) fn validate_outcome_references(
    outcomes: &[Outcome],
    references: DialogueReferences<'_>,
    speaker: crate::content::NpcId,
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
pub(super) fn reject_hardcoded_quest_banner(text: &str) -> Result<(), String> {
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

impl Outcome {
    fn validate(&self, offered_when: &[Condition]) -> Result<(), String> {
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
