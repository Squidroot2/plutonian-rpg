use crate::{
    GameState,
    combat::{Dead, LootedCorpseFade},
    content::{ItemKind, Items},
    interaction::{CorpseLoot, INTERACT_HEIGHT, INTERACT_RANGE, LootTarget},
    inventory::Inventory,
    player::Player,
    player::PlayerWrite,
    quest::{QuestAction, QuestJournal},
    ui::menu_ui::{PANEL, interaction_modal},
    ui::text_style,
};
use bevy::prelude::*;

pub(crate) struct LootUiPlugin;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LootAction {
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
            if !inventory.add(stack.item, stack.quantity, &items) {
                if let Ok(mut notice) = notices.single_mut() {
                    **notice = "The backpack cannot hold this stack.".into();
                }
                return;
            }
            loot.stacks.remove(index);
            // Taking the keeper's cellar key from the corpse is the
            // second issuance path; record it in the same journal fact
            // the handover uses so no second key can ever be issued.
            if stack.item == ItemKind::CellarKey
                && let Some(journal) = &mut journal
            {
                journal.record(QuestAction::ReceivedCellarKey);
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
            commands.trigger(crate::combat_audio::ItemPickedUp);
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
