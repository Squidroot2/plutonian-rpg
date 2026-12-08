use std::collections::BTreeMap;

use avian3d::prelude::SpatialQuery;
use bevy::{input::mouse::AccumulatedMouseScroll, prelude::*, ui::RelativeCursorPosition};

use crate::{
    GameState,
    content::Items,
    dungeon::Area,
    interaction::{ActiveChest, ActiveRack, INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::{Inventory, InventoryKey, ItemKind},
    player::Player,
    player::{PlayerRead, PlayerWrite},
    storage::{ChestId, ChestStorage, RACK_NAME, WeaponRack, WeaponRackStorage},
    ui::menu_ui::{
        button, interaction_modal, scroll_hovered, scrollable_pane, set_display, wide_panel,
    },
    ui::{format_weight_kg, inventory_ui::chamber_label, text_style},
};

pub(crate) struct StorageUiPlugin;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StorageSide {
    Backpack,
    Chest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransferAmount {
    One,
    Stack,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StorageAction {
    Transfer(StorageRow, TransferAmount),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StorageRow {
    Entry(StorageSide, ItemKind, InventoryKey),
    Rack(usize, ItemKind),
}

impl StorageRow {
    pub(crate) fn item(self) -> ItemKind {
        match self {
            Self::Entry(_, item, _) | Self::Rack(_, item) => item,
        }
    }

    pub(crate) fn side(self) -> StorageSide {
        match self {
            Self::Entry(side, ..) => side,
            Self::Rack(..) => StorageSide::Chest,
        }
    }
}

#[derive(Component)]
struct StoragePane;

#[derive(Component)]
struct StorageList {
    side: StorageSide,
    rows: Vec<(StorageRow, Entity, Entity)>,
}

#[derive(Component)]
struct EmptyPane(StorageSide);

#[derive(Component)]
struct StorageLabel;

#[derive(Component)]
struct StorageNotice;

impl Plugin for StorageUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Storage), open)
            .add_systems(
                OnExit(GameState::Storage),
                |mut chest: ResMut<ActiveChest>, mut rack: ResMut<ActiveRack>| {
                    chest.0 = None;
                    rack.0 = None;
                },
            )
            .add_systems(
                Update,
                (refresh, scroll).run_if(in_state(GameState::Storage)),
            );
    }
}

/// Which container the storage screen is transferring with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Chest(ChestId),
    Rack,
}

impl Destination {
    fn title(self) -> &'static str {
        match self {
            Self::Chest(chest) => chest.name(),
            Self::Rack => RACK_NAME,
        }
    }
}

fn open(
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    players: Query<(Entity, &Player, &Transform)>,
    chests: Query<(&ChestId, &Transform)>,
    racks: Query<&Transform, With<WeaponRack>>,
    spatial: SpatialQuery,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let in_reach = |entity: Entity, position: &Transform| {
        let (player_entity, player, transform) = players.single().ok()?;
        let origin = transform.translation + Vec3::Y * INTERACT_HEIGHT;
        let delta = position.translation - origin;
        let distance = delta.length();
        (player.area == Area::Surface
            && distance < INTERACT_RANGE
            && unobstructed(&spatial, origin, delta, distance, player_entity, entity))
        .then_some(())
    };
    let destination = active
        .0
        .and_then(|entity| {
            let (id, position) = chests.get(entity).ok()?;
            in_reach(entity, position).map(|()| Destination::Chest(*id))
        })
        .or_else(|| {
            active_rack.0.and_then(|entity| {
                in_reach(entity, racks.get(entity).ok()?).map(|()| Destination::Rack)
            })
        });
    let Some(destination) = destination else {
        next.set(GameState::Playing);
        return;
    };
    commands
        .spawn(interaction_modal(GameState::Storage))
        .with_children(|screen| {
            screen.spawn(wide_panel()).with_children(|panel| {
                panel
                    .spawn(Node {
                        justify_content: JustifyContent::FlexEnd,
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|header| {
                        action_button(header, StorageAction::Close, "Close [Esc]");
                    });
                panel
                    .spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        flex_grow: 1.0,
                        min_height: px(0),
                        ..default()
                    })
                    .with_children(|lists| {
                        spawn_pane(lists, StorageSide::Backpack, "Backpack");
                        spawn_pane(lists, StorageSide::Chest, destination.title());
                    });
                panel.spawn((
                    StorageNotice,
                    Text::default(),
                    text_style(14.0),
                    Pickable::IGNORE,
                ));
            });
        });
}

fn spawn_pane(parent: &mut ChildSpawnerCommands, side: StorageSide, title: &'static str) {
    parent
        .spawn((StoragePane, scrollable_pane(percent(49))))
        .with_children(|pane| {
            pane.spawn((Text::new(title), text_style(21.0), Pickable::IGNORE));
            pane.spawn((
                EmptyPane(side),
                Text::new("Empty"),
                text_style(16.0),
                Pickable::IGNORE,
            ));
            pane.spawn((
                StorageList {
                    side,
                    rows: Vec::new(),
                },
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    ..default()
                },
            ));
        });
}

fn spawn_row(
    commands: &mut Commands,
    row: StorageRow,
    text: Text,
    stack: bool,
) -> (Entity, Entity) {
    let label = commands
        .spawn((StorageLabel, text, text_style(16.0), Pickable::IGNORE))
        .id();
    let (one, all) = match row.side() {
        StorageSide::Backpack => ("Store 1", "Store stack"),
        StorageSide::Chest => ("Take 1", "Take stack"),
    };
    let entity = commands
        .spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(8),
            row_gap: px(4),
            flex_shrink: 0.0,
            ..default()
        })
        .add_child(label)
        .with_children(|row_children| {
            row_children
                .spawn(Node {
                    column_gap: px(4),
                    ..default()
                })
                .with_children(|actions| {
                    action_button(
                        actions,
                        StorageAction::Transfer(row, TransferAmount::One),
                        one,
                    );
                    if stack {
                        action_button(
                            actions,
                            StorageAction::Transfer(row, TransferAmount::Stack),
                            all,
                        );
                    }
                });
        })
        .id();
    (entity, label)
}

fn action_button(parent: &mut ChildSpawnerCommands, action: StorageAction, label: &'static str) {
    parent.spawn((action, button())).observe(click).with_child((
        Text::new(label),
        text_style(14.0),
        Pickable::IGNORE,
    ));
}

fn click(
    event: On<PointerClick>,
    actions: Query<&StorageAction>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    items: Res<Items>,
    mut storage: ResMut<ChestStorage>,
    mut rack_storage: ResMut<WeaponRackStorage>,
    mut backpack: PlayerWrite<Inventory>,
    mut notice: Query<&mut Text, With<StorageNotice>>,
) {
    if *state.get() != GameState::Storage
        || !matches!(*next, NextState::Unchanged)
        || event.button != PointerButton::Primary
    {
        return;
    }
    let Ok(&action) = actions.get(event.entity) else {
        return;
    };
    let destination = active
        .0
        .and_then(|entity| chests.get(entity).ok().copied().map(Destination::Chest))
        .or_else(|| {
            active_rack
                .0
                .and_then(|entity| racks.get(entity).ok().map(|()| Destination::Rack))
        });
    let Some(destination) = destination else {
        next.set(GameState::Playing);
        return;
    };
    let StorageAction::Transfer(row, amount) = action else {
        next.set(GameState::Playing);
        return;
    };
    let message = match (destination, row) {
        (Destination::Chest(chest), StorageRow::Entry(side, item, key)) => transfer_chest(
            storage.get_mut(chest),
            &mut backpack,
            side,
            item,
            key,
            amount,
        ),
        (Destination::Rack, _) if amount == TransferAmount::One => {
            transfer_rack(&items, &mut rack_storage, &mut backpack, row)
        }
        _ => return,
    };
    if let Ok(mut notice) = notice.single_mut() {
        **notice = message;
    }
}

fn transfer_chest(
    chest: &mut Inventory,
    backpack: &mut Inventory,
    side: StorageSide,
    item: ItemKind,
    key: InventoryKey,
    amount: TransferAmount,
) -> String {
    let (source, destination, destination_name) = match side {
        StorageSide::Backpack => (backpack, chest, "chest"),
        StorageSide::Chest => (chest, backpack, "backpack"),
    };
    let Some(entry) = source.entry(key).filter(|entry| entry.item == item) else {
        return "That item is no longer here.".into();
    };
    let quantity = match amount {
        TransferAmount::One => 1,
        TransferAmount::Stack if entry.is_stack() => entry.quantity(),
        TransferAmount::Stack => return "This item can only be moved one at a time.".into(),
    };
    if source.transfer_entry(destination, key, quantity) {
        String::new()
    } else {
        format!("The {destination_name} cannot hold this item.")
    }
}

/// Move one weapon between the backpack and the rack, refusing
/// non-weapons and deposits into a full rack without touching either side.
fn transfer_rack(
    items: &Items,
    rack: &mut WeaponRackStorage,
    backpack: &mut Inventory,
    row: StorageRow,
) -> String {
    match row {
        StorageRow::Entry(StorageSide::Backpack, item, key) => {
            let Some(entry) = backpack.entry(key).filter(|entry| entry.item == item) else {
                return "That item is no longer here.".into();
            };
            if items[item].weapon().is_none() {
                "The weapon rack only holds weapons.".into()
            } else if !rack.deposit(item, entry.loaded()) {
                "The weapon rack is full.".into()
            } else {
                backpack
                    .take_entry(key, 1)
                    .expect("the backpack entry was validated");
                String::new()
            }
        }
        StorageRow::Rack(slot, item) => {
            let Some((_, loaded)) = rack.get(slot).filter(|&(held, _)| held == item) else {
                return "That rack slot no longer holds this weapon.".into();
            };
            if !backpack.deposit(item, 1, u32::from(loaded), items) {
                return "The backpack cannot hold this item.".into();
            }
            rack.withdraw(slot).expect("the rack slot was validated");
            String::new()
        }
        StorageRow::Entry(StorageSide::Chest, ..) => "Choose a weapon on the rack.".into(),
    }
}

fn refresh(
    items: Res<Items>,
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    storage: Res<ChestStorage>,
    rack_storage: Res<WeaponRackStorage>,
    backpack: PlayerRead<Inventory>,
    mut lists: Query<(Entity, &mut StorageList)>,
    mut labels: Query<&mut Text, With<StorageLabel>>,
    mut empty: Query<(&EmptyPane, &mut Node)>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let destination = active
        .0
        .and_then(|entity| chests.get(entity).ok().copied().map(Destination::Chest))
        .or_else(|| {
            active_rack
                .0
                .and_then(|entity| racks.get(entity).ok().map(|()| Destination::Rack))
        });
    let Some(destination) = destination else {
        next.set(GameState::Playing);
        return;
    };
    let changed = active.is_changed()
        || active_rack.is_changed()
        || storage.is_changed()
        || rack_storage.is_changed()
        || backpack.is_changed();
    for (entity, mut list) in &mut lists {
        if !changed && !list.is_added() {
            continue;
        }
        let entries = match (list.side, destination) {
            (StorageSide::Backpack, _) => inventory_rows(&backpack, list.side),
            (StorageSide::Chest, Destination::Chest(chest)) => {
                inventory_rows(storage.get(chest), list.side)
            }
            (StorageSide::Chest, Destination::Rack) => rack_rows(&rack_storage),
        };
        for (&EmptyPane(side), mut node) in &mut empty {
            if side == list.side {
                set_display(&mut node, entries.is_empty());
            }
        }
        sync_rows(
            entity,
            &mut list,
            entries,
            destination,
            &items,
            &mut labels,
            &mut commands,
        );
    }
}

struct RowEntry {
    row: StorageRow,
    quantity: u32,
    stack: bool,
    loaded: bool,
}

fn inventory_rows(inventory: &Inventory, side: StorageSide) -> Vec<RowEntry> {
    inventory
        .entries()
        .map(|entry| RowEntry {
            row: StorageRow::Entry(side, entry.item, entry.key),
            quantity: entry.quantity(),
            stack: entry.is_stack(),
            loaded: entry.loaded(),
        })
        .collect()
}

fn rack_rows(rack: &WeaponRackStorage) -> Vec<RowEntry> {
    rack.slots
        .iter()
        .zip(rack.loaded)
        .enumerate()
        .filter_map(|(slot, (&item, loaded))| {
            Some(RowEntry {
                row: StorageRow::Rack(slot, item?),
                quantity: 1,
                stack: false,
                loaded,
            })
        })
        .collect()
}

fn row_label(entry: &RowEntry, items: &Items) -> Text {
    let definition = &items[entry.row.item()];
    let mut name = definition.name().to_owned();
    if let StorageRow::Rack(slot, _) = entry.row {
        name = format!("{}: {name}", slot + 1);
    }
    let chamber = if definition.ranged().is_some() {
        format!(" ({})", chamber_label(entry.loaded))
    } else {
        String::new()
    };
    let weight = format_weight_kg(definition.stack_weight_hg(entry.quantity));
    Text::new(format!("{name}{chamber} x{} / {weight} kg", entry.quantity))
}

fn sync_rows(
    entity: Entity,
    list: &mut StorageList,
    entries: Vec<RowEntry>,
    destination: Destination,
    items: &Items,
    labels: &mut Query<&mut Text, With<StorageLabel>>,
    commands: &mut Commands,
) {
    if entries
        .iter()
        .map(|entry| entry.row)
        .eq(list.rows.iter().map(|row| row.0))
    {
        for (entry, &(_, _, label)) in entries.iter().zip(&list.rows) {
            if let Ok(mut text) = labels.get_mut(label) {
                text.set_if_neq(row_label(entry, items));
            }
        }
        return;
    }
    let mut old: BTreeMap<_, _> = list
        .rows
        .iter()
        .map(|&(row, entity, label)| (row, (entity, label)))
        .collect();
    list.rows = entries
        .iter()
        .map(|entry| {
            let text = row_label(entry, items);
            let row = entry.row;
            let (entity, label) = if let Some((entity, label)) = old.remove(&row) {
                if let Ok(mut current) = labels.get_mut(label) {
                    current.set_if_neq(text);
                }
                (entity, label)
            } else {
                spawn_row(
                    commands,
                    row,
                    text,
                    entry.stack && destination != Destination::Rack,
                )
            };
            (row, entity, label)
        })
        .collect();
    let children: Vec<_> = list.rows.iter().map(|&(_, entity, _)| entity).collect();
    commands.entity(entity).replace_children(&children);
    for (removed, _) in old.into_values() {
        commands.entity(removed).despawn();
    }
}

fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut panes: Query<(&RelativeCursorPosition, &mut ScrollPosition), With<StoragePane>>,
) {
    if wheel.delta.y != 0.0 {
        for (cursor, mut position) in &mut panes {
            scroll_hovered(wheel.delta.y, cursor, &mut position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;

    #[test]
    fn rack_moves_the_selected_pistol_in_both_directions() {
        let mut rack = WeaponRackStorage::default();
        let mut backpack = Inventory::default();
        let item = ItemKind::ScatterPistol;
        assert!(backpack.deposit(item, 2, 1, test_items()));
        let loaded = backpack.entries_of(item).next().expect("loaded pistol").key;
        let empty = backpack.entries_of(item).last().expect("empty pistol").key;
        for key in [empty, loaded] {
            let stored = transfer_rack(
                test_items(),
                &mut rack,
                &mut backpack,
                StorageRow::Entry(StorageSide::Backpack, item, key),
            );
            assert!(stored.is_empty());
            assert!(backpack.entry(key).is_none());
        }
        assert_eq!(rack.get(0), Some((item, false)));
        assert_eq!(rack.get(1), Some((item, true)));

        let withdrawn = transfer_rack(
            test_items(),
            &mut rack,
            &mut backpack,
            StorageRow::Rack(0, item),
        );
        assert!(withdrawn.is_empty());
        assert_eq!(rack.get(0), None);
        assert_eq!(rack.get(1), Some((item, true)));
        assert_eq!(backpack.count(item), 1);
        assert_eq!(backpack.loaded_count(item), 0);
        assert!(
            transfer_rack(
                test_items(),
                &mut rack,
                &mut backpack,
                StorageRow::Rack(1, item),
            )
            .is_empty()
        );
        assert_eq!(backpack.count(item), 2);
        assert_eq!(backpack.loaded_count(item), 1);
    }

    #[test]
    fn rejected_withdrawal_keeps_the_loaded_weapon_on_the_rack() {
        let mut rack = WeaponRackStorage::default();
        assert!(rack.deposit(ItemKind::MethaneMusket, true));
        let mut backpack = Inventory {
            next_key: u32::MAX,
            ..default()
        };

        let message = transfer_rack(
            test_items(),
            &mut rack,
            &mut backpack,
            StorageRow::Rack(0, ItemKind::MethaneMusket),
        );
        assert_eq!(message, "The backpack cannot hold this item.");
        assert_eq!(rack.get(0), Some((ItemKind::MethaneMusket, true)));
        assert_eq!(backpack.count(ItemKind::MethaneMusket), 0);
        assert_eq!(backpack.loaded_count(ItemKind::MethaneMusket), 0);
    }
}
