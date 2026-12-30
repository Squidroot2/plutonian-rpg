use crate::{
    menu_ui::{PANEL, interaction_modal},
    text_style,
};
use bevy::{picking::pointer::PointerButton, prelude::*};
use plutonian_game::{
    GameState,
    content::Items,
    interaction::{
        CorpseLoot, CorpseLootResolved, LootError, LootSelection, LootTarget, TakeCorpseLoot,
    },
};

pub struct LootUiPlugin;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum LootAction {
    Take(usize),
    TakeScrip,
    Close,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
struct BoundLootSelection {
    corpse: Entity,
    selection: LootSelection,
}

#[derive(Component, Clone, Copy)]
struct LootPanel {
    corpse: Entity,
}

#[derive(Component)]
struct LootRows;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum LootRow {
    Item(usize),
    Scrip,
}
#[derive(Component)]
struct LootContents;
#[derive(Component)]
struct LootNotice;

impl Plugin for LootUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Looting), open)
            .add_observer(on_corpse_loot_resolved);
    }
}

fn open(
    items: Res<Items>,
    target: Res<LootTarget>,
    corpses: Query<(&CorpseLoot, &Name)>,
    mut commands: Commands,
) {
    let Some((corpse, loot, name)) = target.0.and_then(|entity| {
        corpses
            .get(entity)
            .ok()
            .map(|(loot, name)| (entity, loot, name))
    }) else {
        return;
    };

    commands
        .spawn(interaction_modal(GameState::Looting))
        .with_children(|screen| {
            screen
                .spawn((
                    LootPanel { corpse },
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
                    panel
                        .spawn((
                            LootRows,
                            Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: px(12),
                                ..default()
                            },
                        ))
                        .with_children(|rows| {
                            spawn_loot_rows(rows, corpse, loot, &items);
                        });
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

fn spawn_loot_rows(
    rows: &mut ChildSpawnerCommands,
    corpse: Entity,
    loot: &CorpseLoot,
    items: &Items,
) {
    for (index, stack) in loot.stacks.iter().enumerate() {
        let Some(selection) = LootSelection::stack(loot, index) else {
            continue;
        };
        spawn_loot_row(
            rows,
            corpse,
            LootRow::Item(index),
            format!("{} x{}", items[stack.item].name(), stack.quantity),
            LootAction::Take(index),
            selection,
        );
    }
    if loot.scrip > 0 {
        spawn_loot_row(
            rows,
            corpse,
            LootRow::Scrip,
            format!("{} scrip", loot.scrip),
            LootAction::TakeScrip,
            LootSelection::Scrip {
                expected: loot.scrip,
            },
        );
    }
}

fn spawn_loot_row(
    panel: &mut ChildSpawnerCommands,
    corpse: Entity,
    row: LootRow,
    label: String,
    action: LootAction,
    selection: LootSelection,
) {
    panel
        .spawn((
            row,
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(12),
                ..default()
            },
        ))
        .with_children(|row| {
            row.spawn((Text::new(label), text_style(18.0), Pickable::IGNORE));
            row.spawn((
                action,
                BoundLootSelection { corpse, selection },
                Node {
                    padding: UiRect::axes(px(14), px(8)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(Color::srgb(0.05, 0.13, 0.17)),
            ))
            .observe(click)
            .with_children(|button| {
                button.spawn((Text::new("Take"), text_style(16.0), Pickable::IGNORE));
            });
        });
}

fn reconcile_loot_rows(
    corpse: Entity,
    loot: &CorpseLoot,
    items: &Items,
    rows_container: Entity,
    existing_rows: &Query<Entity, With<LootRow>>,
    commands: &mut Commands,
) {
    for row_entity in existing_rows {
        commands.entity(row_entity).despawn();
    }
    commands.entity(rows_container).with_children(|rows| {
        spawn_loot_rows(rows, corpse, loot, items);
    });
}

fn loot_error_notice(error: LootError) -> String {
    match error {
        LootError::StaleSelection | LootError::InvalidReward | LootError::MissingJournal => {
            "That item cannot be taken right now.".into()
        }
        LootError::BagRejected
        | LootError::UniqueTransfer(
            plutonian_game::inventory::UniqueTransferError::BagCannotHold,
        ) => "The backpack cannot hold this stack.".into(),
        LootError::UniqueTransfer(
            plutonian_game::inventory::UniqueTransferError::AlreadyIssued,
        ) => "That item has already been issued.".into(),
        LootError::UniqueTransfer(error) => format!("That item cannot be taken: {error}."),
        LootError::ScripOverflow => "You cannot hold that much scrip.".into(),
    }
}

fn on_corpse_loot_resolved(
    event: On<CorpseLootResolved>,
    items: Res<Items>,
    panels: Query<&LootPanel>,
    rows_containers: Query<Entity, With<LootRows>>,
    existing_rows: Query<Entity, With<LootRow>>,
    corpses: Query<&CorpseLoot>,
    (mut contents, mut notices): (
        Query<&mut Text, (With<LootContents>, Without<LootNotice>)>,
        Query<&mut Text, With<LootNotice>>,
    ),
    mut commands: Commands,
) {
    let Ok(panel) = panels.single() else {
        return;
    };
    if event.corpse != panel.corpse {
        return;
    }

    match event.result {
        Ok(taken) => {
            if let Ok(mut notice) = notices.single_mut() {
                notice.clear();
            }
            if let (Ok(rows_container), Ok(loot)) =
                (rows_containers.single(), corpses.get(event.corpse))
            {
                reconcile_loot_rows(
                    event.corpse,
                    loot,
                    &items,
                    rows_container,
                    &existing_rows,
                    &mut commands,
                );
            }
            if taken.emptied
                && let Ok(mut text) = contents.single_mut()
            {
                **text = "Looted".into();
            }
        }
        Err(error) => {
            if let Ok(mut notice) = notices.single_mut() {
                **notice = loot_error_notice(error);
            }
            if error == LootError::StaleSelection
                && let (Ok(rows_container), Ok(loot)) =
                    (rows_containers.single(), corpses.get(event.corpse))
            {
                reconcile_loot_rows(
                    event.corpse,
                    loot,
                    &items,
                    rows_container,
                    &existing_rows,
                    &mut commands,
                );
            }
        }
    }
}

fn click(
    event: On<PointerClick>,
    actions: Query<(&LootAction, Option<&BoundLootSelection>)>,
    state: Res<State<GameState>>,
    next: Res<NextState<GameState>>,
    mut commands: Commands,
) {
    if event.button != PointerButton::Primary
        || *state.get() != GameState::Looting
        || !matches!(*next, NextState::Unchanged)
    {
        return;
    }
    let Ok((&action, bound)) = actions.get(event.entity) else {
        return;
    };
    if action == LootAction::Close {
        // Queue in command order with TakeCorpseLoot so a same-frame Take followed by Close
        // resolves the take before exiting Looting.
        commands.queue(|world: &mut World| {
            world
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
        });
        return;
    }
    let Some(bound) = bound else {
        return;
    };
    commands.trigger(TakeCorpseLoot {
        corpse: bound.corpse,
        selection: bound.selection,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        combat::Dead,
        content::ItemKind,
        interaction::pointer_click,
        inventory::{Inventory, Pickup},
        player::PlayerWorldExt as _,
        trading::Scrip,
        world::AreaId,
    };

    fn loot_app() -> App {
        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(LootUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        app
    }

    fn click_action_with(app: &mut App, action: LootAction, button: PointerButton) {
        let world = app.world_mut();
        let entity = world
            .query::<(Entity, &LootAction)>()
            .iter(world)
            .find(|(_, current)| **current == action)
            .expect("loot action")
            .0;
        let mut click = pointer_click(entity);
        click.button = button;
        world.trigger(click);
    }

    fn click_action(app: &mut App, action: LootAction) {
        click_action_with(app, action, PointerButton::Primary);
    }

    fn has_action(app: &mut App, action: LootAction) -> bool {
        let world = app.world_mut();
        world
            .query::<&LootAction>()
            .iter(world)
            .any(|current| *current == action)
    }

    fn bound_selection(app: &mut App, action: LootAction) -> Option<LootSelection> {
        let world = app.world_mut();
        world
            .query::<(&LootAction, &BoundLootSelection)>()
            .iter(world)
            .find(|(current, _)| **current == action)
            .map(|(_, bound)| bound.selection)
    }

    fn notice_text(app: &mut App) -> String {
        app.world_mut()
            .query_filtered::<&Text, With<LootNotice>>()
            .single(app.world())
            .expect("loot notice")
            .0
            .clone()
    }

    fn contents_text(app: &mut App) -> String {
        app.world_mut()
            .query_filtered::<&Text, With<LootContents>>()
            .single(app.world())
            .expect("loot contents")
            .0
            .clone()
    }

    fn has_scrip_label(app: &mut App, amount: u64) -> bool {
        let needle = amount.to_string();
        app.world_mut()
            .query::<(&LootRow, &Children)>()
            .iter(app.world())
            .filter(|(row, _)| **row == LootRow::Scrip)
            .flat_map(|(_, children)| children.iter())
            .filter_map(|child| app.world().get::<Text>(child))
            .any(|text| text.0.contains(&needle))
    }

    fn click_and_flush(app: &mut App, action: LootAction, button: PointerButton) {
        click_action_with(app, action, button);
        app.world_mut().flush();
    }

    #[test]
    fn loot_panel_enforces_primary_click_retries_rejections_and_reconciles_shifted_rows() {
        const REWARD_SCRIP: u64 = 25;

        let mut app = loot_app();
        let corpse = app
            .world_mut()
            .spawn((
                Dead,
                Name::new("Multi-reward corpse"),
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
                    scrip: REWARD_SCRIP,
                    area: AreaId::NivalisBasin,
                },
            ))
            .id();

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        assert!(has_action(&mut app, LootAction::Take(0)));
        assert!(has_action(&mut app, LootAction::Take(1)));
        assert!(has_action(&mut app, LootAction::TakeScrip));
        assert!(
            has_scrip_label(&mut app, REWARD_SCRIP),
            "scrip row must display its amount"
        );

        // Secondary clicks are ignored on Take, TakeScrip, and Close.
        for action in [
            LootAction::Take(0),
            LootAction::TakeScrip,
            LootAction::Close,
        ] {
            click_and_flush(&mut app, action, PointerButton::Secondary);
        }
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            0
        );
        assert_eq!(app.world().actor_data::<Scrip>().get(), 0);

        // Full bag rejection displays a notice and leaves rows intact for retry.
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::WormMeat,
            u32::MAX,
            plutonian_game::content::test_items(),
        ));
        click_and_flush(&mut app, LootAction::Take(0), PointerButton::Primary);
        assert_eq!(
            notice_text(&mut app),
            "The backpack cannot hold this stack."
        );
        assert!(has_action(&mut app, LootAction::Take(0)));
        assert!(has_action(&mut app, LootAction::Take(1)));

        // Retry succeeds, clears notice, and shifts row 1 -> row 0 with updated stack_count.
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(ItemKind::WormMeat, u32::MAX)
        );
        click_and_flush(&mut app, LootAction::Take(0), PointerButton::Primary);
        assert_eq!(notice_text(&mut app), "");
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert!(has_action(&mut app, LootAction::Take(0)));
        assert!(!has_action(&mut app, LootAction::Take(1)));
        assert_eq!(
            bound_selection(&mut app, LootAction::Take(0)),
            Some(LootSelection::Stack {
                index: 0,
                expected: Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 1,
                },
                stack_count: 1,
            })
        );

        // Stale selection shows notice and reconciles from live loot.
        app.world_mut()
            .get_mut::<CorpseLoot>(corpse)
            .expect("corpse")
            .stacks[0]
            .quantity = 3;
        click_and_flush(&mut app, LootAction::Take(0), PointerButton::Primary);
        assert_eq!(
            notice_text(&mut app),
            "That item cannot be taken right now."
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            0
        );
        assert_eq!(
            bound_selection(&mut app, LootAction::Take(0)),
            Some(LootSelection::Stack {
                index: 0,
                expected: Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 3,
                },
                stack_count: 1,
            })
        );

        // Reconciled row can now be taken cleanly, followed by scrip, showing final "Looted".
        click_and_flush(&mut app, LootAction::Take(0), PointerButton::Primary);
        assert_eq!(notice_text(&mut app), "");
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            3
        );
        assert!(!has_action(&mut app, LootAction::Take(0)));
        assert!(has_action(&mut app, LootAction::TakeScrip));
        assert_eq!(contents_text(&mut app), "");

        click_and_flush(&mut app, LootAction::TakeScrip, PointerButton::Primary);
        assert_eq!(app.world().actor_data::<Scrip>().get(), REWARD_SCRIP);
        assert!(!has_action(&mut app, LootAction::TakeScrip));
        assert_eq!(contents_text(&mut app), "Looted");
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );

        click_action(&mut app, LootAction::Close);
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
    }
}
