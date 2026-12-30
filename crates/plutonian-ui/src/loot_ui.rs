use crate::{
    menu_ui::{PANEL, interaction_modal},
    text_style,
};
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    combat::{Dead, LootedCorpseFade},
    content::Items,
    interaction::{
        CorpseLoot, INTERACT_HEIGHT, INTERACT_RANGE, LootError, LootSelection, LootTarget,
        take_corpse_loot,
    },
    inventory::Inventory,
    player::Player,
    player::PlayerWrite,
    quest::QuestJournal,
    trading::Scrip,
};

pub struct LootUiPlugin;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum LootAction {
    Take(usize),
    TakeScrip,
    Close,
}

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
    let Some((name, stacks, scrip)) = corpse.and_then(|(loot, name, transform)| {
        let (player, position) = players.single().ok()?;
        let origin = position.translation + Vec3::Y * INTERACT_HEIGHT;
        if player.area != loot.area
            || origin.distance(transform.translation) >= INTERACT_RANGE
            || loot.is_empty()
        {
            return None;
        }
        Some((name, loot.stacks.clone(), loot.scrip))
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
                        spawn_loot_row(
                            panel,
                            LootRow::Item(index),
                            format!("{} x{}", items[stack.item].name(), stack.quantity),
                            LootAction::Take(index),
                        );
                    }
                    if scrip > 0 {
                        spawn_loot_row(
                            panel,
                            LootRow::Scrip,
                            format!("{scrip} scrip"),
                            LootAction::TakeScrip,
                        );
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

fn spawn_loot_row(
    panel: &mut ChildSpawnerCommands,
    row: LootRow,
    label: String,
    action: LootAction,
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

fn finish_loot_take(
    corpse: Entity,
    emptied: bool,
    contents: &mut Query<&mut Text, (With<LootContents>, Without<LootNotice>)>,
    notices: &mut Query<&mut Text, With<LootNotice>>,
    commands: &mut Commands,
) {
    commands.trigger(plutonian_game::combat_audio::ItemPickedUp);
    if let Ok(mut notice) = notices.single_mut() {
        notice.clear();
    }
    if emptied {
        commands.entity(corpse).insert(LootedCorpseFade(0.0));
        if let Ok(mut text) = contents.single_mut() {
            **text = "Looted".into();
        }
    }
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
    (mut inventory, mut scrip): (PlayerWrite<Inventory>, PlayerWrite<Scrip>),
    (mut contents, mut notices): (
        Query<&mut Text, (With<LootContents>, Without<LootNotice>)>,
        Query<&mut Text, With<LootNotice>>,
    ),
    mut commands: Commands,
) {
    if *state.get() != GameState::Looting || !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Ok(&action) = actions.get(event.entity) else {
        return;
    };
    if action == LootAction::Close {
        next.set(GameState::Playing);
        return;
    }

    let Some((corpse, mut loot)) = target.0.and_then(|entity| corpses.get_mut(entity).ok()) else {
        next.set(GameState::Playing);
        return;
    };
    let selection = match action {
        LootAction::Take(index) => {
            let Some(selection) = LootSelection::stack(&loot, index) else {
                return;
            };
            selection
        }
        LootAction::TakeScrip => LootSelection::Scrip {
            expected: loot.scrip,
        },
        LootAction::Close => return,
    };
    let taken = match take_corpse_loot(
        selection,
        &items,
        &mut loot,
        &mut inventory,
        &mut scrip,
        journal.as_deref_mut(),
    ) {
        Ok(taken) => taken,
        Err(error) => {
            if let Ok(mut notice) = notices.single_mut() {
                **notice = loot_error_notice(error);
            }
            return;
        }
    };

    match action {
        LootAction::TakeScrip => {
            for (row_entity, row) in &rows {
                if *row == LootRow::Scrip {
                    commands.entity(row_entity).despawn();
                }
            }
        }
        LootAction::Take(index) => {
            for (row_entity, mut row) in &mut rows {
                if let LootRow::Item(i) = *row {
                    if i == index {
                        commands.entity(row_entity).despawn();
                    } else if i > index {
                        *row = LootRow::Item(i - 1);
                    }
                }
            }
            for mut other in &mut actions {
                if let LootAction::Take(i) = *other
                    && i > index
                {
                    *other = LootAction::Take(i - 1);
                }
            }
        }
        LootAction::Close => return,
    }
    finish_loot_take(
        corpse,
        taken.emptied,
        &mut contents,
        &mut notices,
        &mut commands,
    );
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
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::WormMeat,
            u32::MAX,
            plutonian_game::content::test_items()
        ));
        click(&mut app, LootAction::Take(0));
        app.world_mut().flush();
        let notice = app
            .world_mut()
            .query_filtered::<&Text, With<LootNotice>>()
            .single(app.world())
            .expect("loot notice")
            .0
            .clone();
        assert_eq!(notice, "The backpack cannot hold this stack.");
        assert!(has_action(&mut app, LootAction::Take(0)));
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

        click(&mut app, LootAction::Take(0));
        app.world_mut().flush();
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
        assert!(has_action(&mut app, LootAction::Take(0)));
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
    }

    fn loot_app() -> App {
        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(LootUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        app
    }

    fn click_action(app: &mut App, action: LootAction) {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &LootAction)>()
            .iter(world)
            .find(|(_, current)| **current == action)
            .expect("loot action")
            .0;
        world.trigger(plutonian_game::interaction::pointer_click(button));
    }

    fn has_action(app: &mut App, action: LootAction) -> bool {
        let world = app.world_mut();
        world
            .query::<&LootAction>()
            .iter(world)
            .any(|current| *current == action)
    }

    #[test]
    fn loot_screen_removes_each_reward_row_and_fades_after_the_last_take() {
        const REWARD_SCRIP: u64 = 25;
        const STARTING_SCRIP: u64 = 10;

        let mut app = loot_app();
        app.world_mut().actor_data_mut::<Scrip>().0 = STARTING_SCRIP;
        let corpse = app
            .world_mut()
            .spawn((
                Dead,
                Name::new("Mixed corpse"),
                Transform::from_xyz(0.0, 0.0, -2.0),
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 2,
                    }],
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
        assert!(has_action(&mut app, LootAction::TakeScrip));
        let scrip_amount_text = REWARD_SCRIP.to_string();
        let has_scrip_label = app
            .world_mut()
            .query::<(&LootRow, &Children)>()
            .iter(app.world())
            .filter(|(row, _)| **row == LootRow::Scrip)
            .flat_map(|(_, children)| children.iter())
            .filter_map(|child| app.world().get::<Text>(child))
            .any(|text| text.0.contains(&scrip_amount_text));
        assert!(has_scrip_label, "scrip row must display its amount");

        click_action(&mut app, LootAction::TakeScrip);
        app.world_mut().flush();
        assert!(!has_action(&mut app, LootAction::TakeScrip));
        assert!(has_action(&mut app, LootAction::Take(0)));
        assert!(
            app.world().get::<LootedCorpseFade>(corpse).is_none(),
            "corpse with a remaining reward must not fade"
        );
        assert_eq!(
            app.world().actor_data::<Scrip>().get(),
            STARTING_SCRIP + REWARD_SCRIP
        );

        click_action(&mut app, LootAction::Close);
        app.update();
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Looting
        );
        assert!(!has_action(&mut app, LootAction::TakeScrip));
        assert!(has_action(&mut app, LootAction::Take(0)));

        click_action(&mut app, LootAction::Take(0));
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert_eq!(
            app.world().actor_data::<Scrip>().get(),
            STARTING_SCRIP + REWARD_SCRIP
        );
        assert!(
            app.world()
                .get::<CorpseLoot>(corpse)
                .expect("loot")
                .is_empty()
        );
        assert!(app.world().get::<LootedCorpseFade>(corpse).is_some());

        click_action(&mut app, LootAction::Close);
        app.update();
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert!(app.world().resource::<Nearby>().0.is_none());
    }
}
