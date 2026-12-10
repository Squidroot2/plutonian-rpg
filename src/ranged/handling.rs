//! Timed transfers of a pouch between the bag and one weapon's chamber.

use super::*;
use crate::{
    combat::Dead,
    consumables::DrinkCycle,
    content::Items,
    equipment::{Equipment, EquipmentSlot},
    inventory::{Inventory, InventoryKey, InventoryNotice, ItemKind},
    player::{Dodge, Player},
    ui::menu_ui::PlayerMenu,
    weapon::{Hand, WeaponStance},
};
use bevy::prelude::*;
use strum::VariantArray;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChamberAction {
    Load,
    Unload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChamberTarget {
    Equipped(ItemKind, EquipmentSlot),
    Bag { item: ItemKind, key: InventoryKey },
}

impl ChamberTarget {
    fn item(self) -> ItemKind {
        match self {
            Self::Equipped(item, _) | Self::Bag { item, .. } => item,
        }
    }

    fn applicable(self, action: ChamberAction, equipment: &Equipment, bag: &Inventory) -> bool {
        match self {
            Self::Equipped(item, slot) => {
                equipment.get(slot) == Some(item)
                    && equipment.is_loaded(slot) == (action == ChamberAction::Unload)
            }
            Self::Bag { item, key } => bag_chamber_matches(bag, item, key, action),
        }
    }
}

#[derive(Event)]
pub(crate) struct HandleChamber {
    pub target: ChamberTarget,
    pub action: ChamberAction,
}

fn bag_chamber_matches(
    bag: &Inventory,
    item: ItemKind,
    key: InventoryKey,
    action: ChamberAction,
) -> bool {
    bag.entry(key).is_some_and(|entry| {
        entry.item == item
            && !entry.is_stack()
            && entry.loaded() == (action == ChamberAction::Unload)
    })
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BagHandling {
    item: ItemKind,
    key: InventoryKey,
    action: ChamberAction,
    elapsed: f32,
}

impl BagHandling {
    fn target(self) -> ChamberTarget {
        ChamberTarget::Bag {
            item: self.item,
            key: self.key,
        }
    }
}

impl RangedCycle {
    pub(crate) fn chamber_busy(self, target: ChamberTarget) -> bool {
        match target {
            ChamberTarget::Equipped(_, slot) => Hand::VARIANTS
                .iter()
                .any(|&hand| hand.slot() == slot && self.phase(hand) != RangedPhase::Idle),
            ChamberTarget::Bag { .. } => self.bag_handling.is_some(),
        }
    }

    pub(crate) fn handling_bag_entry(self, target: ChamberTarget) -> bool {
        self.bag_handling
            .is_some_and(|pending| pending.target() == target)
    }
}

pub(super) fn register(app: &mut App) {
    app.add_observer(start).add_observer(finish);
}

fn start(
    request: On<HandleChamber>,
    items: Res<Items>,
    mut player: Query<
        (
            &Equipment,
            &Inventory,
            &WeaponStance,
            &Dodge,
            &mut RangedCycle,
            Option<&crate::blocking::BlockStance>,
            Option<&crate::powers::CastCycle>,
            Option<&DrinkCycle>,
        ),
        (With<Player>, Without<Dead>),
    >,
    mut notice: ResMut<InventoryNotice>,
) {
    let Ok((equipment, bag, stance, dodge, mut cycle, block, cast, drink)) = player.single_mut()
    else {
        return;
    };
    let (target, action) = (request.target, request.action);
    let item = target.item();
    if items[item].ranged().is_none()
        || cycle.chamber_busy(target)
        || !target.applicable(action, equipment, bag)
    {
        return;
    }
    if dodge.active()
        || block.is_some_and(|block| block.prevents_action())
        || cast.is_some_and(|cast| cast.is_casting())
        || drink.is_some_and(DrinkCycle::is_drinking)
    {
        notice.0 = "Finish your current action before handling ammunition.".into();
        return;
    }
    if action == ChamberAction::Load && bag.count(ItemKind::MethanePouch) == 0 {
        notice.0 = NO_POUCHES.into();
        return;
    }
    notice.0.clear();
    match target {
        ChamberTarget::Equipped(_, slot) => {
            let Some(&hand) = Hand::VARIANTS.iter().find(|hand| hand.slot() == slot) else {
                return;
            };
            cycle.phases[usize::from(hand)] =
                if action == ChamberAction::Load && *stance == WeaponStance::Drawn {
                    RangedPhase::Reloading { elapsed: 0.0, item }
                } else {
                    RangedPhase::Handling {
                        elapsed: 0.0,
                        item,
                        action,
                        stance: *stance,
                    }
                };
        }
        ChamberTarget::Bag { item, key } => {
            cycle.bag_handling = Some(BagHandling {
                item,
                key,
                action,
                elapsed: 0.0,
            });
        }
    }
}

fn duration(items: &Items, item: ItemKind, speed: f32) -> f32 {
    items[item]
        .ranged()
        .expect("only a ranged weapon can start a chamber action")
        .1
        .stats
        .reload_s
        / speed
}

pub(super) fn advance_hand(
    items: &Items,
    equipment: &Equipment,
    cycle: &mut RangedCycle,
    commands: &mut Commands,
    hand: Hand,
    phase: RangedPhase,
    current_stance: WeaponStance,
    interrupted: bool,
    speed: f32,
    delta: f32,
) {
    let (elapsed, item, action, stance) = match phase {
        RangedPhase::Reloading { elapsed, item } => {
            (elapsed, item, ChamberAction::Load, WeaponStance::Drawn)
        }
        RangedPhase::Handling {
            elapsed,
            item,
            action,
            stance,
        } => (elapsed, item, action, stance),
        _ => return,
    };
    let slot = hand.slot();
    if interrupted || current_stance != stance || equipment.get(slot) != Some(item) {
        cycle.cancel_hand(hand);
        return;
    }
    let elapsed = elapsed + delta;
    if elapsed >= duration(items, item, speed) {
        commands.trigger(FinishChamber {
            target: ChamberTarget::Equipped(item, slot),
            action,
        });
        cycle.cancel_hand(hand);
    } else {
        cycle.phases[usize::from(hand)] = match phase {
            RangedPhase::Reloading { .. } => RangedPhase::Reloading { elapsed, item },
            _ => RangedPhase::Handling {
                elapsed,
                item,
                action,
                stance,
            },
        };
    }
}

pub(super) fn advance_bag(
    items: &Items,
    bag: &Inventory,
    cycle: &mut RangedCycle,
    commands: &mut Commands,
    interrupted: bool,
    speed: f32,
    delta: f32,
) {
    let Some(handling) = &mut cycle.bag_handling else {
        return;
    };
    if interrupted || !bag_chamber_matches(bag, handling.item, handling.key, handling.action) {
        cycle.bag_handling = None;
        return;
    }
    handling.elapsed += delta;
    if handling.elapsed >= duration(items, handling.item, speed) {
        commands.trigger(FinishChamber {
            target: handling.target(),
            action: handling.action,
        });
        cycle.bag_handling = None;
    }
}

const NO_POUCHES: &str = "No methane pouches left. Find more to reload.";
const BAG_FULL: &str = "The bag cannot accept another methane pouch.";

#[derive(Event)]
struct FinishChamber {
    target: ChamberTarget,
    action: ChamberAction,
}

fn finish(
    request: On<FinishChamber>,
    items: Res<Items>,
    menu: Option<Res<PlayerMenu>>,
    mut players: Query<(&mut Equipment, &mut Inventory), (With<Player>, Without<Dead>)>,
    mut notice: ResMut<InventoryNotice>,
) {
    let Ok((mut equipment, mut bag)) = players.single_mut() else {
        return;
    };
    // A transfer can complete in play (a reload finishing after the menu
    // closed), where no menu surface would ever show the message.
    if let Err(error) = transfer(
        request.target,
        request.action,
        &mut equipment,
        &mut bag,
        &items,
    ) && menu.is_some_and(|menu| menu.is_open())
    {
        notice.0 = error.into();
    }
}

/// Validate the chamber first and change it only after the bag accepts the transfer.
fn transfer(
    target: ChamberTarget,
    action: ChamberAction,
    equipment: &mut Mut<Equipment>,
    bag: &mut Mut<Inventory>,
    items: &Items,
) -> Result<(), &'static str> {
    if !target.applicable(action, equipment, bag) {
        return Ok(());
    }
    let loaded = match action {
        ChamberAction::Load if bag.remove(ItemKind::MethanePouch, 1) => true,
        ChamberAction::Unload if bag.add(ItemKind::MethanePouch, 1, items) => false,
        ChamberAction::Load => return Err(NO_POUCHES),
        ChamberAction::Unload => return Err(BAG_FULL),
    };
    match target {
        ChamberTarget::Equipped(_, slot) => equipment.set_loaded(slot, loaded),
        ChamberTarget::Bag { key, .. } => bag.set_loaded(key, loaded, items),
    }
    Ok(())
}
