use std::collections::BTreeMap;

use avian3d::prelude::SpatialQuery;
use bevy::{
    ecs::schedule::ApplyDeferred, input::mouse::AccumulatedMouseScroll,
    picking::hover::PickingInteraction, prelude::*, ui::RelativeCursorPosition,
};

use crate::{
    GameState,
    content::Items,
    controls::{Control, Keybinds},
    interaction::{ActiveChest, ActiveRack, INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::{Inventory, InventoryKey, ItemKind},
    player::Player,
    player::{PlayerRead, PlayerWrite},
    storage::{ChestId, ChestStorage, RACK_NAME, WeaponRack, WeaponRackStorage},
    ui::menu_ui::{
        BUTTON, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED, binding_label, binding_labels,
        button, interaction_modal, menu_direction, scroll_hovered, scroll_row_into_view,
        scrollable_pane, set_display, wide_panel,
    },
    ui::{format_weight_kg, inventory_ui::chamber_label, text_style},
    world::Area,
};

pub(crate) struct StorageUiPlugin;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StorageSide {
    Backpack,
    #[default]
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

/// Request moving `amount` of one row between the backpack and the
/// destination container. Pointer clicks and keyboard activation both
/// send it; `apply_storage_transfer` is the only writer of the
/// backpack and container inventories.
#[derive(Event)]
pub(crate) struct StorageTransfer {
    pub(crate) row: StorageRow,
    pub(crate) amount: TransferAmount,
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

/// Keyboard and pointer focus over the two storage lists.
///
/// `selected_index` is the selected row's index in its side's list,
/// remembered so that losing the selected row (a transfer that moves
/// its last unit) lands on the row that takes its place instead of
/// jumping back to the start of the list.
#[derive(Resource, Default)]
pub(crate) struct StorageUiState {
    active_side: StorageSide,
    selected: Option<StorageRow>,
    selected_index: usize,
    // Track hover changes so a stationary pointer does not override
    // keyboard selection, mirroring the other menus.
    last_hovered: Option<StorageRow>,
}

impl StorageUiState {
    #[cfg(test)]
    pub(crate) fn selected(&self) -> Option<StorageRow> {
        self.selected
    }

    fn select(&mut self, row: StorageRow, index: usize) {
        self.active_side = row.side();
        self.selected = Some(row);
        self.selected_index = index;
    }

    fn move_vertical(
        &mut self,
        chest_rows: &[StorageRow],
        backpack_rows: &[StorageRow],
        direction: isize,
    ) {
        let rows = rows_for(self.active_side, chest_rows, backpack_rows);
        if rows.is_empty() {
            return;
        }
        let current = rows
            .iter()
            .position(|&row| Some(row) == self.selected)
            .unwrap_or_else(|| self.selected_index.min(rows.len() - 1));
        let index = wrapped_index(current, rows.len(), direction);
        self.select(rows[index], index);
    }

    fn switch_side(
        &mut self,
        target: StorageSide,
        chest_rows: &[StorageRow],
        backpack_rows: &[StorageRow],
    ) {
        if target == self.active_side {
            return;
        }
        let rows = rows_for(target, chest_rows, backpack_rows);
        if let Some(&row) = rows.first() {
            self.select(row, 0);
        }
    }

    /// The selection these rows imply, as `(active side, row, index)`.
    /// Computed through a shared borrow so callers can compare before
    /// writing: a no-op mutable write would mark `StorageUiState`
    /// changed every frame and defeat the guard in
    /// `scroll_selected_into_view`.
    fn desired_selection(
        &self,
        chest_rows: &[StorageRow],
        backpack_rows: &[StorageRow],
    ) -> (StorageSide, Option<StorageRow>, usize) {
        if let Some(row) = self.selected {
            let rows = rows_for(row.side(), chest_rows, backpack_rows);
            if let Some(index) = rows.iter().position(|&current| current == row) {
                return (row.side(), Some(row), index);
            }
            if !rows.is_empty() {
                let index = self.selected_index.min(rows.len() - 1);
                return (row.side(), Some(rows[index]), index);
            }
            if let Some(&next) = rows_for(other_side(row.side()), chest_rows, backpack_rows).first()
            {
                return (next.side(), Some(next), 0);
            }
            return (row.side(), None, self.selected_index);
        }
        if let Some(&row) = rows_for(self.active_side, chest_rows, backpack_rows)
            .first()
            .or_else(|| rows_for(other_side(self.active_side), chest_rows, backpack_rows).first())
        {
            return (row.side(), Some(row), 0);
        }
        (self.active_side, None, self.selected_index)
    }

    fn reconcile_selection(&mut self, chest_rows: &[StorageRow], backpack_rows: &[StorageRow]) {
        let desired = self.desired_selection(chest_rows, backpack_rows);
        self.active_side = desired.0;
        self.selected = desired.1;
        self.selected_index = desired.2;
    }
}

/// The reconciled selection when it differs from the current one.
/// Systems write it back only on `Some`, so an idle frame leaves
/// `StorageUiState` unchanged.
fn reconciled_selection(
    ui: &StorageUiState,
    chest_rows: &[StorageRow],
    backpack_rows: &[StorageRow],
) -> Option<(StorageSide, Option<StorageRow>, usize)> {
    let desired = ui.desired_selection(chest_rows, backpack_rows);
    (desired != (ui.active_side, ui.selected, ui.selected_index)).then_some(desired)
}

fn other_side(side: StorageSide) -> StorageSide {
    match side {
        StorageSide::Backpack => StorageSide::Chest,
        StorageSide::Chest => StorageSide::Backpack,
    }
}

fn rows_for<'a>(
    side: StorageSide,
    chest_rows: &'a [StorageRow],
    backpack_rows: &'a [StorageRow],
) -> &'a [StorageRow] {
    match side {
        StorageSide::Backpack => backpack_rows,
        StorageSide::Chest => chest_rows,
    }
}

fn wrapped_index(index: usize, len: usize, direction: isize) -> usize {
    let index = isize::try_from(index).expect("storage row index fits in isize");
    let len = isize::try_from(len).expect("storage row count fits in isize");
    usize::try_from((index + direction).rem_euclid(len)).expect("remainder is non-negative")
}

#[derive(Component)]
struct StoragePane(StorageSide);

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
        app.init_resource::<StorageUiState>()
            .add_observer(apply_storage_transfer)
            .add_systems(OnEnter(GameState::Storage), (reset_selection, open).chain())
            .add_systems(
                OnExit(GameState::Storage),
                |mut chest: ResMut<ActiveChest>, mut rack: ResMut<ActiveRack>| {
                    chest.0 = None;
                    rack.0 = None;
                },
            )
            .add_systems(
                Update,
                (
                    refresh,
                    ApplyDeferred,
                    reconcile_selection,
                    navigate,
                    select_hovered,
                    reconcile_selection,
                    scroll_selected_into_view,
                    style_buttons,
                    scroll,
                )
                    .chain()
                    .run_if(in_state(GameState::Storage)),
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

fn current_destination(
    active: &Res<ActiveChest>,
    active_rack: &Res<ActiveRack>,
    chests: &Query<&ChestId>,
    racks: &Query<(), With<WeaponRack>>,
) -> Option<Destination> {
    active
        .0
        .and_then(|entity| chests.get(entity).ok().copied().map(Destination::Chest))
        .or_else(|| {
            active_rack
                .0
                .and_then(|entity| racks.get(entity).ok().map(|()| Destination::Rack))
        })
}

/// The one side-to-entries mapping shared by `refresh` (which needs
/// the quantity/stack/loaded details) and the selection systems
/// (which only need the row identities).
fn side_entries(
    side: StorageSide,
    destination: Destination,
    storage: &ChestStorage,
    rack_storage: &WeaponRackStorage,
    backpack: &Inventory,
) -> Vec<RowEntry> {
    match (side, destination) {
        (StorageSide::Backpack, _) => inventory_rows(backpack, side),
        (StorageSide::Chest, Destination::Chest(chest)) => inventory_rows(storage.get(chest), side),
        (StorageSide::Chest, Destination::Rack) => rack_rows(rack_storage),
    }
}

fn side_rows(
    side: StorageSide,
    destination: Destination,
    storage: &ChestStorage,
    rack_storage: &WeaponRackStorage,
    backpack: &Inventory,
) -> Vec<StorageRow> {
    side_entries(side, destination, storage, rack_storage, backpack)
        .into_iter()
        .map(|entry| entry.row)
        .collect()
}

fn reset_selection(
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    storage: Res<ChestStorage>,
    rack_storage: Res<WeaponRackStorage>,
    backpack: PlayerRead<Inventory>,
    mut ui: ResMut<StorageUiState>,
) {
    *ui = StorageUiState::default();
    let Some(destination) = current_destination(&active, &active_rack, &chests, &racks) else {
        return;
    };
    let chest_rows = side_rows(
        StorageSide::Chest,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    let backpack_rows = side_rows(
        StorageSide::Backpack,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    // Opening a container focuses its first item, falling back to the
    // backpack when the container holds nothing to take.
    ui.reconcile_selection(&chest_rows, &backpack_rows);
}

fn open(
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    bindings: Res<Keybinds>,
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
                let up = binding_label(&bindings, Control::MenuUp);
                let down = binding_label(&bindings, Control::MenuDown);
                let left = binding_label(&bindings, Control::MenuLeft);
                let right = binding_label(&bindings, Control::MenuRight);
                let action = binding_labels(&bindings, Control::MenuAction);
                panel.spawn((
                    Text::new(format!(
                        "[{up} / {down}] Move   [{left} / {right}] Switch pane   [{action}] Transfer   [Esc] Close"
                    )),
                    text_style(14.0),
                    Pickable::IGNORE,
                ));
            });
        });
}

fn spawn_pane(parent: &mut ChildSpawnerCommands, side: StorageSide, title: &'static str) {
    parent
        .spawn((StoragePane(side), scrollable_pane(percent(49))))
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
    parent
        .spawn((action, button(), BorderColor::all(MENU_IDLE_BORDER)))
        .insert(Node {
            min_height: px(34),
            padding: UiRect::axes(px(12), px(8)),
            border: UiRect::all(px(1)),
            flex_shrink: 0.0,
            ..default()
        })
        .observe(click)
        .with_child((Text::new(label), text_style(14.0), Pickable::IGNORE));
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
    storage: Res<ChestStorage>,
    rack_storage: Res<WeaponRackStorage>,
    backpack: PlayerRead<Inventory>,
    mut ui: ResMut<StorageUiState>,
    mut commands: Commands,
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
    let Some(destination) = current_destination(&active, &active_rack, &chests, &racks) else {
        next.set(GameState::Playing);
        return;
    };
    let StorageAction::Transfer(row, amount) = action else {
        next.set(GameState::Playing);
        return;
    };
    // Clicking a row's button focuses that row, like the other menus:
    // the next keyboard activation continues from the clicked item.
    let chest_rows = side_rows(
        StorageSide::Chest,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    let backpack_rows = side_rows(
        StorageSide::Backpack,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    let index = rows_for(row.side(), &chest_rows, &backpack_rows)
        .iter()
        .position(|&current| current == row)
        .unwrap_or(0);
    ui.select(row, index);
    commands.trigger(StorageTransfer { row, amount });
}

fn apply_storage_transfer(
    event: On<StorageTransfer>,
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
    if *state.get() != GameState::Storage || !matches!(*next, NextState::Unchanged) {
        return;
    }
    let Some(destination) = current_destination(&active, &active_rack, &chests, &racks) else {
        next.set(GameState::Playing);
        return;
    };
    let Some(message) = apply_transfer(
        destination,
        event.row,
        event.amount,
        &items,
        &mut storage,
        &mut rack_storage,
        &mut backpack,
    ) else {
        return;
    };
    if let Ok(mut notice) = notice.single_mut() {
        **notice = message;
    }
}

/// Move one row between the backpack and the destination container,
/// returning the notice to show. `None` is a transfer the destination
/// cannot perform at all (a whole stack onto the weapon rack).
fn apply_transfer(
    destination: Destination,
    row: StorageRow,
    amount: TransferAmount,
    items: &Items,
    storage: &mut ChestStorage,
    rack_storage: &mut WeaponRackStorage,
    backpack: &mut Inventory,
) -> Option<String> {
    match (destination, row) {
        (Destination::Chest(chest), StorageRow::Entry(side, item, key)) => Some(transfer_chest(
            storage.get_mut(chest),
            backpack,
            side,
            item,
            key,
            amount,
        )),
        (Destination::Rack, _) if amount == TransferAmount::One => {
            Some(transfer_rack(items, rack_storage, backpack, row))
        }
        _ => None,
    }
}

fn reconcile_selection(
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    storage: Res<ChestStorage>,
    rack_storage: Res<WeaponRackStorage>,
    backpack: PlayerRead<Inventory>,
    mut ui: ResMut<StorageUiState>,
    mut next: ResMut<NextState<GameState>>,
) {
    let Some(destination) = current_destination(&active, &active_rack, &chests, &racks) else {
        next.set(GameState::Playing);
        return;
    };
    // Rebuilding both row lists only matters when an input that can
    // change the selection changed; an idle panel stays untouched.
    let inputs_changed = active.is_changed()
        || active_rack.is_changed()
        || storage.is_changed()
        || rack_storage.is_changed()
        || backpack.is_changed()
        || ui.is_changed();
    if !inputs_changed {
        return;
    }
    let chest_rows = side_rows(
        StorageSide::Chest,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    let backpack_rows = side_rows(
        StorageSide::Backpack,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    if let Some((side, row, index)) = reconciled_selection(&ui, &chest_rows, &backpack_rows) {
        ui.active_side = side;
        ui.selected = row;
        ui.selected_index = index;
    }
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    storage: Res<ChestStorage>,
    rack_storage: Res<WeaponRackStorage>,
    backpack: PlayerRead<Inventory>,
    mut ui: ResMut<StorageUiState>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    if !matches!(*next, NextState::Unchanged) {
        return;
    }
    let direction = menu_direction(&bindings, &keys);
    let left = bindings.just_pressed(Control::MenuLeft, &keys);
    let right = bindings.just_pressed(Control::MenuRight, &keys);
    let action = bindings.just_pressed(Control::MenuAction, &keys);
    if direction == 0 && !left && !right && !action {
        return;
    }
    let Some(destination) = current_destination(&active, &active_rack, &chests, &racks) else {
        next.set(GameState::Playing);
        return;
    };
    let chest_rows = side_rows(
        StorageSide::Chest,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    let backpack_rows = side_rows(
        StorageSide::Backpack,
        destination,
        &storage,
        &rack_storage,
        &backpack,
    );
    if let Some((side, row, index)) = reconciled_selection(&ui, &chest_rows, &backpack_rows) {
        ui.active_side = side;
        ui.selected = row;
        ui.selected_index = index;
    }
    if direction != 0 {
        ui.move_vertical(&chest_rows, &backpack_rows, direction);
    } else if left {
        ui.switch_side(StorageSide::Backpack, &chest_rows, &backpack_rows);
    } else if right {
        ui.switch_side(StorageSide::Chest, &chest_rows, &backpack_rows);
    }
    // Menu Action is the focused row's one-at-a-time transfer button:
    // Take 1 from the container, Store 1 from the backpack.
    if action && let Some(row) = ui.selected {
        commands.trigger(StorageTransfer {
            row,
            amount: TransferAmount::One,
        });
    }
}

fn select_hovered(
    mut ui: ResMut<StorageUiState>,
    buttons: Query<(&StorageAction, Option<&PickingInteraction>)>,
    lists: Query<&StorageList>,
) {
    let hovered = buttons.iter().find_map(|(action, interaction)| {
        let hovered = matches!(
            interaction,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        );
        match (hovered, action) {
            (true, StorageAction::Transfer(row, _)) => Some(*row),
            _ => None,
        }
    });
    if hovered != ui.last_hovered {
        // A transfer can despawn the hovered row and slide a sibling
        // under the stationary pointer. That sibling is not a pointer
        // move, so re-baseline to it without stealing keyboard focus.
        let previous_gone = ui.last_hovered.is_some_and(|previous| {
            lists
                .iter()
                .find(|list| list.side == previous.side())
                .is_none_or(|list| !list.rows.iter().any(|&(row, _, _)| row == previous))
        });
        if !previous_gone && let Some(row) = hovered {
            let index = lists
                .iter()
                .find(|list| list.side == row.side())
                .and_then(|list| list.rows.iter().position(|&(current, _, _)| current == row))
                .unwrap_or(0);
            ui.select(row, index);
        }
        ui.last_hovered = hovered;
    }
}

fn style_buttons(
    ui: Res<StorageUiState>,
    mut buttons: Query<(
        &StorageAction,
        Option<&PickingInteraction>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    for (action, interaction, mut background, mut border) in &mut buttons {
        let focused = matches!(
            action,
            StorageAction::Transfer(row, TransferAmount::One) if ui.selected == Some(*row)
        );
        let hovered = matches!(
            interaction,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        );
        border.set_if_neq(BorderColor::all(if focused {
            MENU_SELECTED_BORDER
        } else {
            MENU_IDLE_BORDER
        }));
        background.set_if_neq(BackgroundColor(if hovered { SELECTED } else { BUTTON }));
    }
}

fn scroll_selected_into_view(
    ui: Res<StorageUiState>,
    lists: Query<&StorageList>,
    rows: Query<(&ComputedNode, &UiGlobalTransform)>,
    mut panes: Query<(
        &StoragePane,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
    )>,
) {
    if !ui.is_changed() {
        return;
    }
    let Some(selected) = ui.selected else {
        return;
    };
    let Some(entity) = lists
        .iter()
        .find(|list| list.side == ui.active_side)
        .and_then(|list| {
            list.rows
                .iter()
                .find(|&&(row, _, _)| row == selected)
                .map(|&(_, entity, _)| entity)
        })
    else {
        return;
    };
    let Ok((row_node, row_transform)) = rows.get(entity) else {
        return;
    };
    for (pane, node, transform, mut position) in &mut panes {
        if pane.0 == ui.active_side {
            scroll_row_into_view(node, transform, &mut position, row_node, row_transform);
        }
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
    let Some(destination) = current_destination(&active, &active_rack, &chests, &racks) else {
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
        let entries = side_entries(list.side, destination, &storage, &rack_storage, &backpack);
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

    fn entry(side: StorageSide, key: u32) -> StorageRow {
        StorageRow::Entry(side, ItemKind::Battery, InventoryKey(key))
    }

    #[test]
    fn opening_selection_prefers_the_first_container_row_then_the_backpack() {
        let chest = [entry(StorageSide::Chest, 1), entry(StorageSide::Chest, 2)];
        let backpack = [entry(StorageSide::Backpack, 1)];
        let mut ui = StorageUiState::default();
        ui.reconcile_selection(&chest, &backpack);
        assert_eq!(ui.selected(), Some(chest[0]));
        assert_eq!(ui.active_side, StorageSide::Chest);

        let mut ui = StorageUiState::default();
        ui.reconcile_selection(&[], &backpack);
        assert_eq!(ui.selected(), Some(backpack[0]));
        assert_eq!(ui.active_side, StorageSide::Backpack);

        let mut ui = StorageUiState::default();
        ui.reconcile_selection(&[], &[]);
        assert_eq!(ui.selected(), None);
    }

    #[test]
    fn vertical_movement_wraps_within_the_active_side() {
        let chest = [entry(StorageSide::Chest, 1), entry(StorageSide::Chest, 2)];
        let backpack = [entry(StorageSide::Backpack, 1)];
        let mut ui = StorageUiState::default();
        ui.reconcile_selection(&chest, &backpack);
        ui.move_vertical(&chest, &backpack, 1);
        assert_eq!(ui.selected(), Some(chest[1]));
        ui.move_vertical(&chest, &backpack, 1);
        assert_eq!(ui.selected(), Some(chest[0]));
        ui.move_vertical(&chest, &backpack, -1);
        assert_eq!(ui.selected(), Some(chest[1]));
        assert_eq!(ui.active_side, StorageSide::Chest);
    }

    #[test]
    fn horizontal_movement_selects_the_first_row_of_the_target_side() {
        let chest = [entry(StorageSide::Chest, 1)];
        let backpack = [
            entry(StorageSide::Backpack, 1),
            entry(StorageSide::Backpack, 2),
        ];
        let mut ui = StorageUiState::default();
        ui.reconcile_selection(&chest, &backpack);
        ui.switch_side(StorageSide::Backpack, &chest, &backpack);
        assert_eq!(ui.selected(), Some(backpack[0]));
        // Already on the backpack: switching there again stays put.
        ui.switch_side(StorageSide::Backpack, &chest, &backpack);
        assert_eq!(ui.selected(), Some(backpack[0]));
        ui.switch_side(StorageSide::Chest, &chest, &backpack);
        assert_eq!(ui.selected(), Some(chest[0]));
        // An empty target side has nothing to focus, so focus stays.
        ui.switch_side(StorageSide::Backpack, &chest, &[]);
        assert_eq!(ui.selected(), Some(chest[0]));
        assert_eq!(ui.active_side, StorageSide::Chest);
    }

    #[test]
    fn losing_the_selected_row_lands_on_the_row_taking_its_place() {
        let first = entry(StorageSide::Chest, 1);
        let second = entry(StorageSide::Chest, 2);
        let third = entry(StorageSide::Chest, 3);
        let backpack = [entry(StorageSide::Backpack, 1)];
        let mut ui = StorageUiState::default();
        ui.select(second, 1);
        ui.reconcile_selection(&[first, third], &backpack);
        assert_eq!(ui.selected(), Some(third));
        assert_eq!(ui.selected_index, 1);

        ui.reconcile_selection(&[first], &backpack);
        assert_eq!(ui.selected(), Some(first));
        assert_eq!(ui.selected_index, 0);

        // The container emptied: focus falls back to the backpack.
        ui.reconcile_selection(&[], &backpack);
        assert_eq!(ui.selected(), Some(backpack[0]));
        assert_eq!(ui.active_side, StorageSide::Backpack);

        ui.reconcile_selection(&[], &[]);
        assert_eq!(ui.selected(), None);
    }

    #[test]
    fn reconciled_selection_is_none_when_the_focus_already_matches_the_rows() {
        let chest = [entry(StorageSide::Chest, 1), entry(StorageSide::Chest, 2)];
        let backpack = [entry(StorageSide::Backpack, 1)];
        let mut ui = StorageUiState::default();
        ui.select(chest[1], 1);
        // No write is owed, so systems leave the resource unchanged and
        // the scroll guard in `scroll_selected_into_view` stays live.
        assert_eq!(reconciled_selection(&ui, &chest, &backpack), None);
        assert_eq!(
            reconciled_selection(&ui, &chest[..1], &backpack),
            Some((StorageSide::Chest, Some(chest[0]), 0))
        );
    }
}
