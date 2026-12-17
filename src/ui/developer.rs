//! Keyboard-only tools leave movement and camera control available during play.
use super::{menu_ui::PlayerMenu, mono_text_style};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, AttributeUpdates, MAX_RANK},
    combat::{Dead, Health},
    content::{ItemKind, Items},
    dialogue::Dialogue,
    inventory::Inventory,
    player::Player,
    quest::{QuestAction, QuestJournal},
};
use bevy::prelude::*;
use std::fmt::Write;
use strum::VariantArray;

pub(super) struct DeveloperPlugin;

impl Plugin for DeveloperPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(apply_edit)
            .add_systems(
                Update,
                input
                    .before(AttributeUpdates)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(PostUpdate, display.run_if(in_state(GameState::Playing)));
    }
}

#[derive(Component, Default)]
struct Panel {
    row: usize,
    item: usize,
    notice: String,
}

const GOD: usize = 0;
const ITEM: usize = AttributeId::VARIANTS.len() + 1;
const ROWS: usize = ITEM + 1;

#[derive(Event)]
enum Edit {
    ToggleGod,
    Adjust(AttributeId, i8),
    Grant(ItemKind),
}

/// Developer-only exception: MenuUp/Down and MenuAction normally share W/S/E
/// with movement and interaction. Fixed keys let testers walk with the panel
/// open. Custom gameplay bindings can still fire alongside these shortcuts.
/// Use Keybinds and binding_label for ordinary menus, never copy this pattern.
fn input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    items: Option<Res<Items>>,
    mut panels: Query<(Entity, &mut Panel)>,
) {
    let blocked = menu.is_open() || dialogue.is_open();
    let toggle = keys.just_pressed(KeyCode::Backquote);
    let Ok((entity, mut panel)) = panels.single_mut() else {
        if toggle && !blocked {
            commands.spawn((
                Panel::default(),
                DespawnOnExit(GameState::Playing),
                Text::default(),
                mono_text_style(16.),
                Node {
                    position_type: PositionType::Absolute,
                    right: px(16),
                    top: percent(15),
                    padding: UiRect::all(px(16)),
                    ..default()
                },
                GlobalZIndex(40),
                BackgroundColor(Color::srgba(0.025, 0.055, 0.085, 0.95)),
            ));
        }
        return;
    };
    if blocked || toggle {
        commands.entity(entity).despawn();
        return;
    }
    let Some(items) = items else { return };
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::ArrowUp) {
        let step = if keys.just_pressed(KeyCode::ArrowDown) {
            1
        } else {
            ROWS - 1
        };
        panel.row = (panel.row + step) % ROWS;
        panel.notice.clear();
        return;
    }
    let direction = i8::from(keys.just_pressed(KeyCode::ArrowRight))
        - i8::from(keys.just_pressed(KeyCode::ArrowLeft));
    let enter = keys.just_pressed(KeyCode::Enter);
    match panel.row {
        GOD if enter => commands.trigger(Edit::ToggleGod),
        ITEM if direction != 0 => {
            let count = items.ids().count();
            if count > 0 {
                panel.item = (panel.item + if direction > 0 { 1 } else { count - 1 }) % count;
                panel.notice.clear();
            }
        }
        ITEM if enter => {
            if let Some(id) = items.ids().nth(panel.item) {
                commands.trigger(Edit::Grant(id));
            }
        }
        row if (1..ITEM).contains(&row) && direction != 0 => {
            commands.trigger(Edit::Adjust(AttributeId::VARIANTS[row - 1], direction));
        }
        _ => {}
    }
}

fn apply_edit(
    edit: On<Edit>,
    mut player: Query<
        (&mut Health, &mut AttributeRanks, &mut Inventory),
        (With<Player>, Without<Dead>),
    >,
    items: Res<Items>,
    mut journal: Option<ResMut<QuestJournal>>,
    mut panel: Single<&mut Panel>,
) {
    let Ok((mut health, mut ranks, mut bag)) = player.single_mut() else {
        return;
    };
    match *edit.event() {
        Edit::ToggleGod => health.god_mode = !health.god_mode,
        Edit::Adjust(id, delta) => {
            let value = ranks
                .rank(id)
                .saturating_add_signed(delta)
                .clamp(1, MAX_RANK);
            if value != ranks.rank(id) {
                *ranks = ranks.clone().with_rank(id, value);
            }
        }
        Edit::Grant(id) => {
            panel.notice = if bag.add(id, 1, &items) {
                // A granted cellar key is an issued key: record it like
                // the handover and corpse-loot paths do, so checkpoint
                // custody validation stays consistent.
                if id == ItemKind::CellarKey
                    && let Some(journal) = &mut journal
                {
                    journal.record(QuestAction::ReceivedCellarKey);
                }
                format!("Added 1   In bag {}", bag.count(id))
            } else {
                "Cannot add more of this item".into()
            };
        }
    }
}

fn display(
    mut body: Local<String>,
    mut panels: Query<(&Panel, &mut Text)>,
    players: Query<(&Player, &Transform, &Health, &AttributeRanks)>,
    items: Option<Res<Items>>,
) {
    let Ok((panel, mut text)) = panels.single_mut() else {
        return;
    };
    let (Ok((player, pose, health, ranks)), Some(items)) = (players.single(), items) else {
        return;
    };
    let marker = |row| if panel.row == row { ">" } else { " " };
    let p = pose.translation;
    body.clear();
    write!(
        body,
        "DEVELOPER                 [`] Close\n\n{:?}   X / Y / Z\n({:.3}, {:.3}, {:.3})\n\n{} God mode        {}   [Enter]\n\n  BASE ATTRIBUTES\n",
        player.area,
        p.x,
        p.y,
        p.z,
        marker(GOD),
        if health.god_mode { "ON" } else { "OFF" }
    ).expect("writing to a String");
    for (index, &id) in AttributeId::VARIANTS.iter().enumerate() {
        writeln!(
            body,
            "{} {:16} {:3}",
            marker(index + 1),
            id.name(),
            ranks.rank(id)
        )
        .expect("writing to a String");
    }
    if let Some(id) = items.ids().nth(panel.item) {
        write!(
            body,
            "\n{} Item  {}/{}    [Enter] Add 1\n  {}\n  {}\n  {}\n\nUp/Down select   Left/Right change",
            marker(ITEM),
            panel.item + 1,
            items.ids().count(),
            items[id].name(),
            id,
            panel.notice
        )
        .expect("writing to a String");
    }
    if text.0 != *body {
        std::mem::swap(&mut text.0, &mut *body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, CombatSystems, Hit},
        content::test_items,
        player::CharacterProgress,
    };
    use bevy::state::app::StatesPlugin;

    fn setup() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Dialogue>()
            .init_resource::<PlayerMenu>()
            .insert_resource(test_items().clone())
            .add_plugins((CombatPlugin, DeveloperPlugin))
            .configure_sets(Update, AttributeUpdates.before(CombatSystems::Detect));
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default()))
            .id();
        tap(&mut app, KeyCode::Backquote);
        (app, player)
    }

    fn tap(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    #[test]
    fn live_coordinates_and_direct_edits_leave_progress_untouched() {
        let (mut app, player) = setup();
        let id = AttributeId::VARIANTS[0];
        let rank = |app: &App| {
            app.world()
                .entity(player)
                .get::<AttributeRanks>()
                .expect("ranks")
                .rank(id)
        };
        let start = rank(&app);
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Transform>()
            .expect("pose")
            .translation = Vec3::new(-3., 4., 5.);
        tap(&mut app, KeyCode::ArrowDown);
        let world = app.world_mut();
        assert!(
            world
                .query_filtered::<&Text, With<Panel>>()
                .single(world)
                .expect("panel")
                .contains("(-3.000, 4.000, 5.000)")
        );
        tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(rank(&app), start + 1);
        tap(&mut app, KeyCode::ArrowLeft);
        assert_eq!(rank(&app), start);
        assert_eq!(
            *app.world()
                .get::<CharacterProgress>(player)
                .expect("progress"),
            CharacterProgress::default()
        );
        tap(&mut app, KeyCode::Backquote);
        let world = app.world_mut();
        assert!(world.query::<&Panel>().iter(world).next().is_none());
    }

    #[test]
    fn edits_stop_at_saveable_rank_limits() {
        let (mut app, player) = setup();
        let id = AttributeId::Strength;
        for (limit, step) in [(1, -1), (MAX_RANK, 1)] {
            let world = app.world_mut();
            world
                .entity_mut(player)
                .insert(AttributeRanks::default().with_rank(id, limit));
            world.trigger(Edit::Adjust(id, step));
            assert_eq!(
                world.get::<AttributeRanks>(player).expect("ranks").rank(id),
                limit
            );
        }
    }

    #[test]
    fn item_picker_wraps_and_respects_unique_items() {
        let (mut app, player) = setup();
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::ArrowLeft);
        tap(&mut app, KeyCode::Enter);
        let last = test_items().ids().last().expect("catalog");
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("bag")
                .count(last),
            1
        );
        for _ in 0..2 {
            app.world_mut().trigger(Edit::Grant(ItemKind::BeaconCore));
        }
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("bag")
                .count(ItemKind::BeaconCore),
            1
        );
    }

    #[test]
    fn god_mode_allows_zero_health_and_retaliation_until_disabled() {
        let (mut app, player) = setup();
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        let enemy = world.spawn(Health::new(1.)).id();
        let hit = Hit {
            source: enemy,
            target: player,
            damage: u16::MAX,
            contact: None,
        };
        world.write_message(hit);
        world.write_message(Hit {
            source: player,
            target: enemy,
            ..hit
        });
        app.update();
        assert!(
            app.world()
                .get::<Health>(player)
                .expect("health")
                .is_empty()
        );
        assert!(app.world().get::<Dead>(player).is_none());
        assert!(app.world().get::<Dead>(enemy).is_some());
        tap(&mut app, KeyCode::Enter);
        assert!(app.world().get::<Dead>(player).is_some());
    }
}
