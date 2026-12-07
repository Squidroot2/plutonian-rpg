//! Timed transfers of a pouch between the bag and one weapon's chamber.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChamberAction {
    Load,
    Unload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChamberTarget {
    Equipped(ItemKind, EquipmentSlot),
    // Bag actions still reconcile by kind and chamber count. This copy ID
    // identifies the transient UI row for the chamber-changed event.
    Bag { item: ItemKind, copy: u64 },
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
            Self::Bag { item, .. } => match action {
                ChamberAction::Load => bag.loaded_count(item) < bag.count(item),
                ChamberAction::Unload => bag.loaded_count(item) > 0,
            },
        }
    }
}

#[derive(Event)]
pub(crate) struct HandleChamber {
    pub target: ChamberTarget,
    pub action: ChamberAction,
}

#[derive(Event)]
pub(crate) struct BagChamberChanged {
    pub copy: u64,
    pub loaded: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BagHandling {
    target: ChamberTarget,
    action: ChamberAction,
    elapsed: f32,
    stack: (u32, u32),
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

    pub(crate) fn handling_bag_copy(self, target: ChamberTarget) -> bool {
        self.bag_handling
            .is_some_and(|pending| pending.target == target)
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
        ),
        (With<Player>, Without<Dead>),
    >,
    mut notice: ResMut<InventoryNotice>,
) {
    let Ok((equipment, bag, stance, dodge, mut cycle, block, cast)) = player.single_mut() else {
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
        ChamberTarget::Bag { .. } => {
            cycle.bag_handling = Some(BagHandling {
                target,
                action,
                elapsed: 0.0,
                stack: bag_stack(bag, item),
            });
        }
    }
}

fn bag_stack(bag: &Inventory, item: ItemKind) -> (u32, u32) {
    (bag.count(item), bag.loaded_count(item))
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
            stack: None,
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
    let item = handling.target.item();
    if interrupted || bag_stack(bag, item) != handling.stack {
        cycle.bag_handling = None;
        return;
    }
    handling.elapsed += delta;
    if handling.elapsed >= duration(items, item, speed) {
        commands.trigger(FinishChamber {
            target: handling.target,
            action: handling.action,
            stack: Some(handling.stack),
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
    stack: Option<(u32, u32)>,
}

fn finish(
    request: On<FinishChamber>,
    items: Res<Items>,
    mut players: Query<(&mut Equipment, &mut Inventory), (With<Player>, Without<Dead>)>,
    mut notice: ResMut<InventoryNotice>,
    mut commands: Commands,
) {
    let Ok((mut equipment, mut bag)) = players.single_mut() else {
        return;
    };
    let (target, action) = (request.target, request.action);
    if request
        .stack
        .is_some_and(|stack| stack != bag_stack(&bag, target.item()))
    {
        return;
    }
    match transfer(target, action, &mut equipment, &mut bag, &items) {
        Ok(true) => {
            if let ChamberTarget::Bag { copy, .. } = target {
                commands.trigger(BagChamberChanged {
                    copy,
                    loaded: action == ChamberAction::Load,
                });
            }
        }
        Ok(false) => (),
        Err(error) => notice.0 = error.into(),
    }
}

/// Validate the chamber first and change it only after the bag accepts the transfer.
fn transfer(
    target: ChamberTarget,
    action: ChamberAction,
    equipment: &mut Mut<Equipment>,
    bag: &mut Mut<Inventory>,
    items: &Items,
) -> Result<bool, &'static str> {
    if !target.applicable(action, equipment, bag) {
        return Ok(false);
    }
    let loaded = match action {
        ChamberAction::Load if bag.remove(ItemKind::MethanePouch, 1) => true,
        ChamberAction::Unload if bag.add(ItemKind::MethanePouch, 1, items) => false,
        ChamberAction::Load => return Err(NO_POUCHES),
        ChamberAction::Unload => return Err(BAG_FULL),
    };
    match target {
        ChamberTarget::Equipped(_, slot) => equipment.set_loaded(slot, loaded),
        ChamberTarget::Bag { item, .. } => bag.set_one_loaded(item, loaded, items),
    }
    Ok(true)
}
