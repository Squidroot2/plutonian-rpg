//! Atomic transfers of rewards from a corpse to the player.

use crate::{
    GameState,
    combat::{Dead, LootedCorpseFade},
    combat_audio::ItemPickedUp,
    content::Items,
    interaction::{CorpseLoot, INTERACT_HEIGHT, INTERACT_RANGE, LootTarget},
    inventory::{Inventory, Pickup, UniqueTransferError, transfer_unique_item_from_corpse_stacks},
    player::{Player, PlayerWrite},
    quest::QuestJournal,
    trading::Scrip,
};
use bevy::prelude::*;

/// Request to transfer one displayed reward from `corpse` to the player.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakeCorpseLoot {
    pub corpse: Entity,
    pub selection: LootSelection,
}

/// Outcome of handling a [`TakeCorpseLoot`] request, preserving the attempted selection.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorpseLootResolved {
    pub corpse: Entity,
    pub selection: LootSelection,
    pub result: Result<LootTaken, LootError>,
}

pub(super) fn register(app: &mut App) {
    app.add_observer(apply_take_corpse_loot)
        .add_systems(OnEnter(GameState::Looting), validate_loot_target)
        .add_systems(OnExit(GameState::Looting), clear_loot_target);
}

fn corpse_loot_in_reach(
    player: &Player,
    player_transform: &Transform,
    loot: &CorpseLoot,
    corpse_transform: &Transform,
) -> bool {
    let origin = player_transform.translation + Vec3::Y * INTERACT_HEIGHT;
    player.area == loot.area && origin.distance(corpse_transform.translation) < INTERACT_RANGE
}

fn validate_loot_target(
    target: Res<LootTarget>,
    players: Query<(&Player, &Transform)>,
    corpses: Query<(&CorpseLoot, &Transform), With<Dead>>,
    mut next: ResMut<NextState<GameState>>,
) {
    let valid = target
        .0
        .and_then(|entity| corpses.get(entity).ok())
        .zip(players.single().ok())
        .is_some_and(|((loot, corpse_transform), (player, player_transform))| {
            corpse_loot_in_reach(player, player_transform, loot, corpse_transform)
                && !loot.is_empty()
        });
    if !valid {
        next.set(GameState::Playing);
    }
}

fn clear_loot_target(mut target: ResMut<LootTarget>) {
    target.0 = None;
}

fn apply_take_corpse_loot(
    event: On<TakeCorpseLoot>,
    items: Res<Items>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    target: Res<LootTarget>,
    players: Query<(&Player, &Transform)>,
    mut corpses: Query<(&mut CorpseLoot, &Transform), With<Dead>>,
    mut journal: Option<ResMut<QuestJournal>>,
    (mut inventory, mut scrip): (PlayerWrite<Inventory>, PlayerWrite<Scrip>),
    mut commands: Commands,
) {
    if *state.get() != GameState::Looting || !matches!(*next, NextState::Unchanged) {
        return;
    }
    if target.0 != Some(event.corpse) {
        return;
    }
    let Some(((mut loot, corpse_transform), (player, player_transform))) = corpses
        .get_mut(event.corpse)
        .ok()
        .zip(players.single().ok())
    else {
        next.set(GameState::Playing);
        return;
    };
    if !corpse_loot_in_reach(player, player_transform, &loot, corpse_transform) {
        next.set(GameState::Playing);
        return;
    }

    let result = take_corpse_loot(
        event.selection,
        &items,
        &mut loot,
        &mut inventory,
        &mut scrip,
        journal.as_deref_mut(),
    );
    if let Ok(taken) = result {
        commands.trigger(ItemPickedUp);
        if taken.emptied {
            commands.entity(event.corpse).insert(LootedCorpseFade(0.0));
        }
    }
    commands.trigger(CorpseLootResolved {
        corpse: event.corpse,
        selection: event.selection,
        result,
    });
}

/// A snapshot of a reward row shown for one corpse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LootSelection {
    Stack {
        index: usize,
        expected: Pickup,
        stack_count: usize,
    },
    Scrip {
        expected: u64,
    },
}

impl LootSelection {
    /// Capture a stack and the corpse's current stack count.
    pub fn stack(corpse: &CorpseLoot, index: usize) -> Option<Self> {
        let expected = *corpse.stacks.get(index)?;
        Some(Self::Stack {
            index,
            expected,
            stack_count: corpse.stacks.len(),
        })
    }
}

/// Why a corpse reward could not be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LootError {
    StaleSelection,
    InvalidReward,
    BagRejected,
    MissingJournal,
    UniqueTransfer(UniqueTransferError),
    ScripOverflow,
}

/// The post-transaction state needed by the loot screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootTaken {
    pub emptied: bool,
}

/// Move one selected reward from a corpse to the player.
///
/// Selection and reward validation happen before mutation. A refusal
/// leaves the corpse, player inventory, scrip balance, and issuance
/// journal unchanged.
fn take_corpse_loot(
    selection: LootSelection,
    items: &Items,
    corpse: &mut CorpseLoot,
    inventory: &mut Inventory,
    scrip: &mut Scrip,
    journal: Option<&mut QuestJournal>,
) -> Result<LootTaken, LootError> {
    match selection {
        LootSelection::Stack {
            index,
            expected,
            stack_count,
        } => {
            if stack_count != corpse.stacks.len()
                || corpse
                    .stacks
                    .get(index)
                    .is_none_or(|stack| *stack != expected)
            {
                return Err(LootError::StaleSelection);
            }
            if expected.quantity == 0 || items.require(expected.item).is_err() {
                return Err(LootError::InvalidReward);
            }

            if items[expected.item].is_unique_transferable() {
                if expected.quantity != 1
                    || corpse
                        .stacks
                        .iter()
                        .filter(|stack| stack.item == expected.item)
                        .count()
                        != 1
                {
                    return Err(LootError::UniqueTransfer(
                        UniqueTransferError::HolderHasNoCopy,
                    ));
                }
                let journal = journal.ok_or(LootError::MissingJournal)?;
                transfer_unique_item_from_corpse_stacks(
                    expected.item,
                    items,
                    journal,
                    &mut corpse.stacks,
                    inventory,
                )
                .map_err(LootError::UniqueTransfer)?;
            } else if inventory.add(expected.item, expected.quantity, items) {
                corpse.stacks.remove(index);
            } else {
                return Err(LootError::BagRejected);
            }
        }
        LootSelection::Scrip { expected } => {
            if expected != corpse.scrip {
                return Err(LootError::StaleSelection);
            }
            if expected == 0 {
                return Err(LootError::InvalidReward);
            }
            let updated = scrip
                .0
                .checked_add(expected)
                .ok_or(LootError::ScripOverflow)?;
            scrip.0 = updated;
            corpse.scrip = 0;
        }
    }

    Ok(LootTaken {
        emptied: corpse.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{ItemKind, test_items},
        inventory::Pickup,
        quest::test_journal,
        world::AreaId,
    };

    fn make_corpse(stacks: Vec<Pickup>, scrip: u64) -> CorpseLoot {
        CorpseLoot {
            stacks,
            scrip,
            area: AreaId::NivalisBasin,
        }
    }

    #[test]
    fn mixed_rewards_can_be_taken_in_either_order() {
        const STARTING_SCRIP: u64 = 7;
        const REWARD_SCRIP: u64 = 19;
        let items = test_items();

        for stack_first in [true, false] {
            let mut corpse = make_corpse(
                vec![Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 2,
                }],
                REWARD_SCRIP,
            );
            let mut inventory = Inventory::default();
            let mut scrip = Scrip(STARTING_SCRIP);
            let mut journal = test_journal();
            let stack_selection = LootSelection::stack(&corpse, 0).expect("the stack exists");
            let scrip_selection = LootSelection::Scrip {
                expected: corpse.scrip,
            };
            let selections = if stack_first {
                [stack_selection, scrip_selection]
            } else {
                [scrip_selection, stack_selection]
            };

            let first = take_corpse_loot(
                selections[0],
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            )
            .expect("the first mixed reward transfers");
            assert!(!first.emptied);
            assert_eq!(
                inventory.count(ItemKind::WormMeat),
                if stack_first { 2 } else { 0 }
            );
            assert_eq!(
                scrip.get(),
                STARTING_SCRIP + if stack_first { 0 } else { REWARD_SCRIP }
            );
            assert_eq!(
                corpse.stacks,
                if stack_first {
                    Vec::new()
                } else {
                    vec![Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 2,
                    }]
                }
            );
            assert_eq!(corpse.scrip, if stack_first { REWARD_SCRIP } else { 0 });

            let second = take_corpse_loot(
                selections[1],
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            )
            .expect("the second mixed reward transfers");
            assert!(second.emptied);
            assert_eq!(inventory.count(ItemKind::WormMeat), 2);
            assert_eq!(scrip.get(), STARTING_SCRIP + REWARD_SCRIP);
            assert!(corpse.stacks.is_empty());
            assert_eq!(corpse.scrip, 0);
        }
    }

    #[test]
    fn full_bag_rejection_is_atomic_and_the_same_selection_can_retry() {
        let items = test_items();
        let mut corpse = make_corpse(
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
            13,
        );
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::WormMeat, u32::MAX, items));
        let mut scrip = Scrip(5);
        let mut journal = test_journal();
        let selection = LootSelection::stack(&corpse, 0).expect("the stack exists");
        let corpse_before = (corpse.stacks.clone(), corpse.scrip);
        let inventory_before = inventory.clone();

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::BagRejected)
        );
        assert_eq!((corpse.stacks.clone(), corpse.scrip), corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(scrip, Scrip(5));
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        assert!(inventory.remove(ItemKind::WormMeat, u32::MAX));
        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: false })
        );
        assert_eq!(inventory.count(ItemKind::WormMeat), 1);
        assert_eq!(corpse.stacks, Vec::new());
        assert_eq!(corpse.scrip, 13);
        assert_eq!(scrip, Scrip(5));
    }

    #[test]
    fn scrip_ignores_a_full_bag_and_overflow_is_atomic() {
        let items = test_items();
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::WormMeat, u32::MAX, items));
        let inventory_before = inventory.clone();
        let mut scrip = Scrip(40);
        let mut journal = test_journal();
        let mut corpse = make_corpse(
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }],
            15,
        );

        assert_eq!(
            take_corpse_loot(
                LootSelection::Scrip { expected: 15 },
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: false })
        );
        assert_eq!(scrip, Scrip(55));
        assert_eq!(inventory, inventory_before);
        assert_eq!(corpse.scrip, 0);
        assert_eq!(
            corpse.stacks,
            vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 1,
            }]
        );

        let mut overflow_corpse = make_corpse(Vec::new(), 15);
        scrip = Scrip(u64::MAX - 5);
        let scrip_before = scrip;
        assert_eq!(
            take_corpse_loot(
                LootSelection::Scrip { expected: 15 },
                items,
                &mut overflow_corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::ScripOverflow)
        );
        assert_eq!(overflow_corpse.scrip, 15);
        assert!(overflow_corpse.stacks.is_empty());
        assert_eq!(scrip, scrip_before);
        assert_eq!(inventory, inventory_before);
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
    }

    #[test]
    fn stale_identical_stack_replay_cannot_take_the_next_copy() {
        let items = test_items();
        let mut corpse = make_corpse(
            vec![
                Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 1,
                },
                Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 1,
                },
            ],
            9,
        );
        let mut inventory = Inventory::default();
        let mut scrip = Scrip(4);
        let mut journal = test_journal();
        let selection = LootSelection::stack(&corpse, 0).expect("the stack exists");

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: false })
        );
        let corpse_before = (corpse.stacks.clone(), corpse.scrip);
        let inventory_before = inventory.clone();
        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::StaleSelection)
        );
        assert_eq!((corpse.stacks.clone(), corpse.scrip), corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(inventory.count(ItemKind::WormMeat), 1);
        assert_eq!(scrip, Scrip(4));
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
    }

    #[test]
    fn invalid_rewards_leave_corpse_and_player_unchanged() {
        let items = test_items();
        let unknown = ItemKind::parse("unlisted_loot").expect("the content ID parses");
        let mut inventory = Inventory::default();
        let mut scrip = Scrip(2);
        let mut journal = test_journal();

        for reward in [
            Pickup {
                item: unknown,
                quantity: 1,
            },
            Pickup {
                item: ItemKind::WormMeat,
                quantity: 0,
            },
        ] {
            let mut corpse = make_corpse(vec![reward], 8);
            let corpse_before = (corpse.stacks.clone(), corpse.scrip);
            let inventory_before = inventory.clone();
            let selection = LootSelection::stack(&corpse, 0).expect("the stack exists");
            assert_eq!(
                take_corpse_loot(
                    selection,
                    items,
                    &mut corpse,
                    &mut inventory,
                    &mut scrip,
                    Some(&mut journal),
                ),
                Err(LootError::InvalidReward)
            );
            assert_eq!((corpse.stacks.clone(), corpse.scrip), corpse_before);
            assert_eq!(inventory, inventory_before);
            assert_eq!(scrip, Scrip(2));
            assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
        }

        for (balance, expected, error) in [
            (0, 0, LootError::InvalidReward),
            (8, 7, LootError::StaleSelection),
        ] {
            let mut corpse = make_corpse(Vec::new(), balance);
            let corpse_before = corpse.scrip;
            let inventory_before = inventory.clone();
            assert_eq!(
                take_corpse_loot(
                    LootSelection::Scrip { expected },
                    items,
                    &mut corpse,
                    &mut inventory,
                    &mut scrip,
                    Some(&mut journal),
                ),
                Err(error)
            );
            assert_eq!(corpse.scrip, corpse_before);
            assert_eq!(inventory, inventory_before);
            assert_eq!(scrip, Scrip(2));
            assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
        }
    }

    #[test]
    fn unique_loot_requires_a_journal_records_issuance_and_propagates_issuance_errors() {
        let items = test_items();
        let mut corpse = make_corpse(
            vec![Pickup {
                item: ItemKind::CellarKey,
                quantity: 1,
            }],
            0,
        );
        let mut inventory = Inventory::default();
        let mut scrip = Scrip(3);
        let mut journal = test_journal();
        let inventory_before = inventory.clone();

        for stacks in [
            vec![Pickup {
                item: ItemKind::CellarKey,
                quantity: 2,
            }],
            vec![
                Pickup {
                    item: ItemKind::CellarKey,
                    quantity: 1,
                },
                Pickup {
                    item: ItemKind::CellarKey,
                    quantity: 1,
                },
            ],
        ] {
            let mut malformed_corpse = make_corpse(stacks, 0);
            let selection =
                LootSelection::stack(&malformed_corpse, 0).expect("the unique stack exists");
            let corpse_before = malformed_corpse.stacks.clone();
            assert_eq!(
                take_corpse_loot(
                    selection,
                    items,
                    &mut malformed_corpse,
                    &mut inventory,
                    &mut scrip,
                    Some(&mut journal),
                ),
                Err(LootError::UniqueTransfer(
                    UniqueTransferError::HolderHasNoCopy
                ))
            );
            assert_eq!(malformed_corpse.stacks, corpse_before);
            assert_eq!(inventory, inventory_before);
            assert_eq!(scrip, Scrip(3));
            assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));
        }

        let selection = LootSelection::stack(&corpse, 0).expect("the unique stack exists");
        let corpse_before = corpse.stacks.clone();
        let inventory_before = inventory.clone();

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                None
            ),
            Err(LootError::MissingJournal)
        );
        assert_eq!(corpse.stacks, corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(scrip, Scrip(3));
        assert!(!journal.is_unique_item_issued(ItemKind::CellarKey));

        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Ok(LootTaken { emptied: true })
        );
        assert!(corpse.stacks.is_empty());
        assert_eq!(inventory.count(ItemKind::CellarKey), 1);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));

        corpse.stacks.push(Pickup {
            item: ItemKind::CellarKey,
            quantity: 1,
        });
        let selection = LootSelection::stack(&corpse, 0).expect("the reappeared stack exists");
        let corpse_before = corpse.stacks.clone();
        let inventory_before = inventory.clone();
        let scrip_before = scrip;
        assert_eq!(
            take_corpse_loot(
                selection,
                items,
                &mut corpse,
                &mut inventory,
                &mut scrip,
                Some(&mut journal),
            ),
            Err(LootError::UniqueTransfer(
                UniqueTransferError::AlreadyIssued
            ))
        );
        assert_eq!(corpse.stacks, corpse_before);
        assert_eq!(inventory, inventory_before);
        assert_eq!(scrip, scrip_before);
        assert!(journal.is_unique_item_issued(ItemKind::CellarKey));
    }

    #[test]
    fn headless_loot_lifecycle_tracks_pickups_fade_and_target_cleanup() {
        use crate::{
            interaction::{InteractionTarget, Nearby},
            player::PlayerWorldExt as _,
        };

        #[derive(Resource, Default)]
        struct Observed {
            pickups: usize,
            resolved: Vec<CorpseLootResolved>,
        }

        let mut app = crate::interaction::test_support::interaction_app_with(|_| {});
        app.init_resource::<Observed>();
        app.add_observer(|_: On<ItemPickedUp>, mut seen: ResMut<Observed>| {
            seen.pickups += 1;
        });
        app.add_observer(
            |event: On<CorpseLootResolved>, mut seen: ResMut<Observed>| {
                seen.resolved.push(*event);
            },
        );
        crate::test_app::finish_app(&mut app, 3);

        // Empty corpse is never offered and cannot stay in Looting on entry.
        let empty = app
            .world_mut()
            .spawn((
                Dead,
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot::empty(AreaId::NivalisBasin),
            ))
            .id();
        app.update();
        assert!(app.world().resource::<Nearby>().0.is_none());
        app.world_mut().resource_mut::<LootTarget>().0 = Some(empty);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Looting);
        crate::interaction::test_support::settle(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        assert!(app.world().resource::<LootTarget>().0.is_none());
        app.world_mut().despawn(empty);

        let corpse = app
            .world_mut()
            .spawn((
                Dead,
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 2,
                    }],
                    scrip: 15,
                    area: AreaId::NivalisBasin,
                },
            ))
            .id();

        crate::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        assert_eq!(app.world().resource::<LootTarget>().0, Some(corpse));

        // Take the first stack, leave scrip behind.
        let stack_selection =
            LootSelection::stack(app.world().get::<CorpseLoot>(corpse).expect("loot"), 0)
                .expect("stack exists");
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: stack_selection,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert_eq!(app.world().resource::<Observed>().pickups, 1);
        assert_eq!(
            app.world().resource::<Observed>().resolved,
            vec![CorpseLootResolved {
                corpse,
                selection: stack_selection,
                result: Ok(LootTaken { emptied: false }),
            }]
        );
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_none());

        // Exit clears LootTarget and leaves the remaining reward lootable.
        crate::interaction::test_support::leave_modal(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        assert!(app.world().resource::<LootTarget>().0.is_none());

        crate::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((corpse, InteractionTarget::Corpse))
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );

        // Take the remaining scrip; panel stays open in Looting while corpse fades.
        let scrip_selection = LootSelection::Scrip { expected: 15 };
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: scrip_selection,
        });
        app.world_mut().flush();
        assert_eq!(app.world().actor_data::<Scrip>().get(), 15);
        assert_eq!(app.world().resource::<Observed>().pickups, 2);
        assert_eq!(
            app.world().resource::<Observed>().resolved.last().copied(),
            Some(CorpseLootResolved {
                corpse,
                selection: scrip_selection,
                result: Ok(LootTaken { emptied: true }),
            })
        );
        assert!(
            app.world()
                .get::<CorpseLoot>(corpse)
                .expect("corpse remains")
                .is_empty()
        );
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_some());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );

        // Dismiss clears LootTarget and the emptied corpse is no longer offered.
        crate::interaction::test_support::leave_modal(&mut app);
        assert!(app.world().resource::<LootTarget>().0.is_none());
        app.update();
        assert!(app.world().resource::<Nearby>().0.is_none());
    }

    #[test]
    fn take_corpse_loot_guards_target_state_staleness_and_retry() {
        use crate::player::PlayerWorldExt as _;

        #[derive(Resource, Default)]
        struct Observed {
            pickups: usize,
            resolved: Vec<CorpseLootResolved>,
        }

        let mut app = crate::interaction::test_support::interaction_app_with(|_| {});
        app.init_resource::<Observed>();
        app.add_observer(|_: On<ItemPickedUp>, mut seen: ResMut<Observed>| {
            seen.pickups += 1;
        });
        app.add_observer(
            |event: On<CorpseLootResolved>, mut seen: ResMut<Observed>| {
                seen.resolved.push(*event);
            },
        );
        crate::test_app::finish_app(&mut app, 3);

        let corpse = app
            .world_mut()
            .spawn((
                Dead,
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 1,
                    }],
                    scrip: 10,
                    area: AreaId::NivalisBasin,
                },
            ))
            .id();
        let other = app
            .world_mut()
            .spawn((
                Dead,
                Transform::from_xyz(0.0, 0.0, -1.5),
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: ItemKind::RoachMeat,
                        quantity: 1,
                    }],
                    scrip: 0,
                    area: AreaId::NivalisBasin,
                },
            ))
            .id();
        let stack_selection =
            LootSelection::stack(app.world().get::<CorpseLoot>(corpse).expect("loot"), 0)
                .expect("stack exists");
        let other_selection =
            LootSelection::stack(app.world().get::<CorpseLoot>(other).expect("loot"), 0)
                .expect("other stack exists");

        // Ignored outside Looting.
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: stack_selection,
        });
        app.world_mut().flush();
        assert_eq!(app.world().resource::<Observed>().pickups, 0);
        assert!(app.world().resource::<Observed>().resolved.is_empty());

        // Enter Looting on `corpse`.
        app.world_mut().resource_mut::<LootTarget>().0 = Some(corpse);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Looting);
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );

        // Wrong target ignored.
        app.world_mut().trigger(TakeCorpseLoot {
            corpse: other,
            selection: other_selection,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            0
        );
        assert_eq!(app.world().resource::<Observed>().pickups, 0);
        assert!(app.world().resource::<Observed>().resolved.is_empty());

        // Pending exit ignored.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: stack_selection,
        });
        app.world_mut().flush();
        assert_eq!(app.world().resource::<Observed>().pickups, 0);
        assert!(app.world().resource::<Observed>().resolved.is_empty());
        // Cancel the pending exit by staying in Looting for the next checks.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .reset();

        // Failed take emits error without pickup/fade and can be retried.
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::WormMeat,
            u32::MAX,
            test_items()
        ));
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: stack_selection,
        });
        app.world_mut().flush();
        assert_eq!(app.world().resource::<Observed>().pickups, 0);
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_none());
        assert_eq!(
            app.world().resource::<Observed>().resolved.last().copied(),
            Some(CorpseLootResolved {
                corpse,
                selection: stack_selection,
                result: Err(LootError::BagRejected),
            })
        );
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(ItemKind::WormMeat, u32::MAX)
        );
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: stack_selection,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            1
        );
        assert_eq!(app.world().resource::<Observed>().pickups, 1);
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_none());

        // Repeated stale take emits StaleSelection without extra pickup or fade.
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: stack_selection,
        });
        app.world_mut().flush();
        assert_eq!(app.world().resource::<Observed>().pickups, 1);
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_none());
        assert_eq!(
            app.world().resource::<Observed>().resolved.last().copied(),
            Some(CorpseLootResolved {
                corpse,
                selection: stack_selection,
                result: Err(LootError::StaleSelection),
            })
        );

        // Invalid active corpse (out of reach, wrong area, or missing Dead) returns to Playing.
        app.world_mut()
            .get_mut::<Transform>(corpse)
            .expect("transform")
            .translation = Vec3::new(0.0, 0.0, -INTERACT_RANGE - 1.0);
        app.world_mut().trigger(TakeCorpseLoot {
            corpse,
            selection: LootSelection::Scrip { expected: 10 },
        });
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
        assert_eq!(app.world().actor_data::<Scrip>().get(), 0);
        assert_eq!(app.world().resource::<Observed>().pickups, 1);
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_none());
    }
}
