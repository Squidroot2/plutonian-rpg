use crate::{
    menu_ui::{PANEL, interaction_modal},
    text_style,
};
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    combat::{Dead, LootedCorpseFade},
    content::Items,
    interaction::{CorpseLoot, INTERACT_HEIGHT, INTERACT_RANGE, LootTarget},
    inventory::Inventory,
    player::Player,
    player::PlayerWrite,
    quest::QuestJournal,
};

pub struct LootUiPlugin;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum LootAction {
    Take(usize),
    Close,
}

#[derive(Component)]
struct LootRow(usize);
#[derive(Component)]
struct LootContents;
#[derive(Component)]
struct LootNotice;

impl Plugin for LootUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Looting), open)
            .add_systems(
                OnExit(GameState::Looting),
                |mut target: ResMut<LootTarget>| {
                    target.0 = None;
                },
            );
    }
}

fn open(
    items: Res<Items>,
    target: Res<LootTarget>,
    players: Query<(&Player, &Transform)>,
    corpses: Query<(&CorpseLoot, &Name, &Transform), With<Dead>>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let corpse = target.0.and_then(|entity| corpses.get(entity).ok());
    let Some((name, stacks)) = corpse.and_then(|(loot, name, transform)| {
        let (player, position) = players.single().ok()?;
        let origin = position.translation + Vec3::Y * INTERACT_HEIGHT;
        if player.area != loot.area
            || origin.distance(transform.translation) >= INTERACT_RANGE
            || loot.is_empty()
        {
            return None;
        }
        Some((name, loot.stacks.clone()))
    }) else {
        next.set(GameState::Playing);
        return;
    };

    commands
        .spawn(interaction_modal(GameState::Looting))
        .with_children(|screen| {
            screen
                .spawn((
                    Node {
                        width: percent(92),
                        max_width: px(400),
                        padding: UiRect::all(px(18)),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(12),
                        ..default()
                    },
                    BackgroundColor(PANEL),
                ))
                .with_children(|panel| {
                    panel.spawn((Text::new(name.as_str()), text_style(24.0), Pickable::IGNORE));
                    for (index, stack) in stacks.into_iter().enumerate() {
                        panel
                            .spawn((
                                LootRow(index),
                                Node {
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    column_gap: px(12),
                                    ..default()
                                },
                            ))
                            .with_children(|row| {
                                row.spawn((
                                    Text::new(format!(
                                        "{} x{}",
                                        items[stack.item].name(),
                                        stack.quantity
                                    )),
                                    text_style(18.0),
                                    Pickable::IGNORE,
                                ));
                                row.spawn((
                                    LootAction::Take(index),
                                    Node {
                                        padding: UiRect::axes(px(14), px(8)),
                                        justify_content: JustifyContent::Center,
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgb(0.05, 0.13, 0.17)),
                                ))
                                .observe(click)
                                .with_children(|button| {
                                    button.spawn((
                                        Text::new("Take"),
                                        text_style(16.0),
                                        Pickable::IGNORE,
                                    ));
                                });
                            });
                    }
                    panel.spawn((
                        LootContents,
                        Text::default(),
                        text_style(18.0),
                        Pickable::IGNORE,
                    ));
                    panel.spawn((
                        LootNotice,
                        Text::default(),
                        text_style(14.0),
                        Pickable::IGNORE,
                    ));
                    panel
                        .spawn((
                            LootAction::Close,
                            Node {
                                padding: UiRect::axes(px(14), px(8)),
                                justify_content: JustifyContent::Center,
                                align_self: AlignSelf::FlexStart,
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.05, 0.13, 0.17)),
                        ))
                        .observe(click)
                        .with_children(|button| {
                            button.spawn((Text::new("Close"), text_style(16.0), Pickable::IGNORE));
                        });
                });
        });
}

fn click(
    event: On<PointerClick>,
    items: Res<Items>,
    mut actions: Query<&mut LootAction>,
    mut rows: Query<(Entity, &mut LootRow)>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    target: Res<LootTarget>,
    mut corpses: Query<(Entity, &mut CorpseLoot), With<Dead>>,
    mut journal: Option<ResMut<QuestJournal>>,
    mut inventory: PlayerWrite<Inventory>,
    mut contents: Query<&mut Text, (With<LootContents>, Without<LootNotice>)>,
    mut notices: Query<&mut Text, With<LootNotice>>,
    mut commands: Commands,
) {
    if *state.get() != GameState::Looting || !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Ok(&action) = actions.get(event.entity) else {
        return;
    };
    match action {
        LootAction::Close => next.set(GameState::Playing),
        LootAction::Take(index) => {
            let Some((corpse, mut loot)) = target.0.and_then(|entity| corpses.get_mut(entity).ok())
            else {
                next.set(GameState::Playing);
                return;
            };
            let Some(&stack) = loot.stacks.get(index) else {
                return;
            };
            // A uniquely transferable item's stack moves through the
            // gameplay transfer instead: the same issuance and
            // ownership checks as the handover, removing the stack
            // only on success. Ordinary stacks move directly.
            let transferred = if items
                .require(stack.item)
                .is_ok_and(|()| items[stack.item].is_unique_transferable())
            {
                match &mut journal {
                    Some(journal) => {
                        plutonian_game::inventory::transfer_unique_item_from_corpse_stacks(
                            stack.item,
                            &items,
                            journal,
                            &mut loot.stacks,
                            &mut inventory,
                        )
                    }
                    // Without a journal there is no issuance
                    // record to transfer against; leave the
                    // stack where it lies.
                    None => {
                        if let Ok(mut notice) = notices.single_mut() {
                            **notice = "That item cannot be taken right now.".into();
                        }
                        return;
                    }
                }
            } else if inventory.add(stack.item, stack.quantity, &items) {
                loot.stacks.remove(index);
                Ok(())
            } else {
                Err(plutonian_game::inventory::UniqueTransferError::BagCannotHold)
            };
            if let Err(error) = transferred {
                if let Ok(mut notice) = notices.single_mut() {
                    **notice = match error {
                        plutonian_game::inventory::UniqueTransferError::BagCannotHold => {
                            "The backpack cannot hold this stack.".into()
                        }
                        plutonian_game::inventory::UniqueTransferError::AlreadyIssued => {
                            "That item has already been issued.".into()
                        }
                        error => format!("That item cannot be taken: {error}."),
                    };
                }
                return;
            }
            for (row_entity, mut row) in &mut rows {
                if row.0 == index {
                    commands.entity(row_entity).despawn();
                } else if row.0 > index {
                    row.0 -= 1;
                }
            }
            for mut other in &mut actions {
                if let LootAction::Take(i) = *other
                    && i > index
                {
                    *other = LootAction::Take(i - 1);
                }
            }
            commands.trigger(plutonian_game::combat_audio::ItemPickedUp);
            if let Ok(mut notice) = notices.single_mut() {
                notice.clear();
            }
            if loot.is_empty() {
                commands.entity(corpse).insert(LootedCorpseFade(0.0));
                if let Ok(mut text) = contents.single_mut() {
                    **text = "Looted".into();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::combat::Dead;
    use plutonian_game::content::ItemKind;
    use plutonian_game::interaction::{CorpseLoot, InteractionTarget, Nearby};
    use plutonian_game::inventory::Pickup;
    use plutonian_game::player::PlayerWorldExt as _;
    use plutonian_game::world::AreaId;

    #[test]
    fn loot_panel_transfers_stacks_and_fades_only_after_the_last_stack() {
        use crate::loot_ui::LootAction;
        use plutonian_game::{combat::LootedCorpseFade, interaction::pointer_click};

        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(LootUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &LootAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("loot action")
                .0;
            world.trigger(pointer_click(button));
        };

        let empty_corpse = app
            .world_mut()
            .spawn((
                Dead,
                Name::new("Empty corpse"),
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot::empty(AreaId::NivalisBasin),
            ))
            .id();
        app.update();
        assert!(
            app.world().resource::<Nearby>().0.is_none(),
            "zero-stack corpse must not offer an interaction prompt"
        );
        app.world_mut().despawn(empty_corpse);

        let corpse = app
            .world_mut()
            .spawn((
                Dead,
                Name::new("Multi-stack corpse"),
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot {
                    stacks: vec![
                        Pickup {
                            item: ItemKind::WormMeat,
                            quantity: 2,
                        },
                        Pickup {
                            item: ItemKind::RoachMeat,
                            quantity: 1,
                        },
                    ],
                    scrip: 0,
                    area: AreaId::NivalisBasin,
                },
            ))
            .id();

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        click(&mut app, LootAction::Close);
        app.update();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            0
        );

        // A full stack must leave the loot available for a later attempt.
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::WormMeat,
            u32::MAX,
            plutonian_game::content::test_items()
        ));
        click(&mut app, LootAction::Take(0));
        assert!(
            !app.world()
                .get::<CorpseLoot>(corpse)
                .expect("loot")
                .is_empty()
        );
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(ItemKind::WormMeat, u32::MAX)
        );

        // Taking the first stack leaves the corpse lootable and not fading.
        click(&mut app, LootAction::Take(0));
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert!(
            app.world().get::<LootedCorpseFade>(corpse).is_none(),
            "corpse with remaining loot must not start fading"
        );
        click(&mut app, LootAction::Close);
        app.update();

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((corpse, InteractionTarget::Corpse)),
            "closing with remaining loot must leave the corpse lootable"
        );
        click(&mut app, LootAction::Take(0));
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            1
        );
        assert!(
            app.world()
                .get::<CorpseLoot>(corpse)
                .expect("corpse remains")
                .is_empty()
        );
        assert!(
            app.world().get::<LootedCorpseFade>(corpse).is_some(),
            "taking the last stack must start the fade"
        );
        click(&mut app, LootAction::Close);
        app.update();
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert!(app.world().resource::<Nearby>().0.is_none());
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            1
        );
    }
}
