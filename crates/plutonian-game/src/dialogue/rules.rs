//! Live evaluation and atomic application of the authored dialogue vocabulary.
//! The vocabulary and its static checks live in `plutonian-content`.

use super::{DialogueContextMut, DialogueContextRef};
use crate::{
    content::Items,
    inventory::Inventory,
    quest::{QuestPredicate, predicate},
    trading::item_prices,
};
use bevy::prelude::DetectChangesMut;
use plutonian_content::{DefenseGroup, DialogueCondition, DialogueEffect, DialogueOutcome};

pub(super) fn all_hold(conditions: &[DialogueCondition], context: &DialogueContextRef<'_>) -> bool {
    conditions.iter().all(|condition| holds(condition, context))
}

/// Pick the first outcome whose conditions hold, then apply its effects.
/// Every condition is read before any effect, so an effect never changes the choice.
/// Returns `None` when the selected outcome's effects cannot all apply: no other
/// outcome is tried, no reply is owed, and every gameplay owner is left untouched,
/// so the caller can refresh its choices instead of presenting a success.
pub(super) fn resolve<'a>(
    outcomes: &'a [DialogueOutcome],
    context: &mut DialogueContextMut<'_>,
) -> Option<&'a DialogueOutcome> {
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
pub(super) fn apply_effects(
    effects: &[DialogueEffect],
    context: &mut DialogueContextMut<'_>,
) -> bool {
    let mut projected = (*context.inventory).clone();
    if !effects
        .iter()
        .all(|effect| can_apply(effect, &mut projected, context))
    {
        return false;
    }
    for effect in effects {
        apply(effect, context);
    }
    true
}

fn holds(condition: &DialogueCondition, context: &DialogueContextRef<'_>) -> bool {
    let journal = context.journal;
    match condition {
        DialogueCondition::Predicate(rule) => predicate::holds(rule, journal),
        DialogueCondition::QuestActive(quest) => {
            predicate::holds(&QuestPredicate::QuestActive(*quest), journal)
        }
        DialogueCondition::QuestComplete(quest) => {
            predicate::holds(&QuestPredicate::QuestCompleted(*quest), journal)
        }
        DialogueCondition::CanStart { quest, action } => journal.can_start(*quest, *action),
        DialogueCondition::Expects(action) => journal.expects(*action),
        DialogueCondition::CanStartOnFact { quest, fact } => {
            journal.can_start_on_fact(*quest, *fact)
        }
        DialogueCondition::ExpectsFact(fact) => journal.expects_fact(*fact),
        DialogueCondition::Occurred(action) => {
            predicate::holds(&QuestPredicate::Occurred(*action), journal)
        }
        DialogueCondition::Remembered(event) => {
            predicate::holds(&QuestPredicate::Remembered(*event), journal)
        }
        DialogueCondition::HasFact(fact) => {
            predicate::holds(&QuestPredicate::HasFact(*fact), journal)
        }
        DialogueCondition::LocationDiscovered(location) => {
            predicate::holds(&QuestPredicate::LocationDiscovered(*location), journal)
        }
        DialogueCondition::Defeated { quest, objective } => predicate::holds(
            &QuestPredicate::Defeated {
                quest: *quest,
                objective: objective.clone(),
            },
            journal,
        ),
        DialogueCondition::BeaconPowered => journal.beacon_powered(),
        DialogueCondition::HasItem { item, count } => context.inventory.count(*item) >= *count,
        DialogueCondition::UniqueItemIssued(item) => journal.is_unique_item_issued(*item),
        DialogueCondition::CanCarry { item, count } => {
            context.inventory.can_add(*item, *count, context.items)
        }
        DialogueCondition::KnowsPower(power) => context.known_powers.knows(*power),
        DialogueCondition::OrderRankAtLeast(rank) => context.order_rank >= *rank,
        DialogueCondition::Background(background) => context.background == Some(*background),
        DialogueCondition::CanTrade => context.can_trade,
        DialogueCondition::GuardsHostile => context.guards_hostile,
        DialogueCondition::Not(condition) => !holds(condition, context),
        DialogueCondition::Any(conditions) => {
            conditions.iter().any(|condition| holds(condition, context))
        }
        DialogueCondition::All(conditions) => all_hold(conditions, context),
    }
}

/// Whether this effect's item move (if any) succeeds against `inventory`,
/// applying the move to it so later effects see earlier transfers.
/// `EnsureItem` hands over only what bringing the total to `count` lacks,
/// while `GiveItem` adds the full quantity on top of what is carried.
fn inventory_move(effect: &DialogueEffect, inventory: &mut Inventory, items: &Items) -> bool {
    match *effect {
        DialogueEffect::TakeItem { item, count } | DialogueEffect::SellItem { item, count } => {
            inventory.remove(item, count)
        }
        DialogueEffect::EnsureItem { item, count } => {
            let missing = count.saturating_sub(inventory.count(item));
            missing == 0 || inventory.add(item, missing, items)
        }
        DialogueEffect::GiveItem { item, count } => inventory.add(item, count, items),
        // Handled against the speaker's inventory in `can_apply`
        // and `apply`; it never moves the player's projected bag
        // on its own.
        DialogueEffect::TransferUniqueItem { .. } => true,
        DialogueEffect::Record(_)
        | DialogueEffect::Emit(_)
        | DialogueEffect::RecordFact(_)
        | DialogueEffect::LearnRecipe(_)
        | DialogueEffect::UnlockShop(_)
        | DialogueEffect::SetOrderRank(_)
        | DialogueEffect::RaiseAlarm(_) => true,
    }
}

/// Whether this effect can apply (against the projected inventory, which
/// this updates) once earlier effects in its list have been accounted for.
fn can_apply(
    effect: &DialogueEffect,
    projected: &mut Inventory,
    context: &DialogueContextMut<'_>,
) -> bool {
    match *effect {
        DialogueEffect::TransferUniqueItem { item } => {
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
        DialogueEffect::SellItem { item, .. } => {
            item_prices(context.items, item, context.charm).is_some()
                && inventory_move(effect, projected, context.items)
        }
        _ => inventory_move(effect, projected, context.items),
    }
}

/// Commit this effect through its gameplay owner. Item moves were proven
/// by `can_apply` against the projected inventory in authored order, so a
/// failure here would mean the check and the commit diverged.
fn apply(effect: &DialogueEffect, context: &mut DialogueContextMut<'_>) {
    match *effect {
        DialogueEffect::Record(action) => context.journal.record(action),
        DialogueEffect::Emit(event) => context.journal.record_event(event),
        DialogueEffect::RecordFact(fact) => context.journal.record_fact(fact),
        DialogueEffect::LearnRecipe(recipe) => context.known_recipes.learn(recipe),
        DialogueEffect::TakeItem { .. }
        | DialogueEffect::EnsureItem { .. }
        | DialogueEffect::GiveItem { .. } => {
            assert!(
                inventory_move(effect, &mut context.inventory, context.items),
                "checked effects apply in order"
            );
        }
        DialogueEffect::TransferUniqueItem { item } => {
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
        DialogueEffect::SellItem { item, count } => {
            let payout = item_prices(context.items, item, context.charm)
                .expect("checked effects sell a tradable item")
                .sell
                .saturating_mul(u64::from(count));
            assert!(
                inventory_move(effect, &mut context.inventory, context.items),
                "checked effects apply in order"
            );
            context.scrip.0 = context.scrip.0.saturating_add(payout);
        }
        DialogueEffect::UnlockShop(shop) => context.shop_unlocks.unlock(shop),
        DialogueEffect::SetOrderRank(rank) => {
            context.order_rank.set_if_neq(rank);
        }
        DialogueEffect::RaiseAlarm(group_id) => {
            let group = DefenseGroup::by_id(group_id)
                .expect("validated dialogue alarm names a registered defense group");
            if let Some(alarms) = context.pending_alarms.as_deref_mut() {
                alarms.push(group);
            }
        }
    }
}
