use std::collections::BTreeMap;

use avian3d::prelude::SpatialQuery;
use bevy::{
    ecs::schedule::ApplyDeferred, input::mouse::AccumulatedMouseScroll,
    picking::hover::PickingInteraction, prelude::*, ui::RelativeCursorPosition,
};

use crate::{
    inventory_ui::chamber_label,
    menu_ui::{
        BUTTON, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED, binding_label, button,
        interaction_modal, menu_direction, scroll_hovered, scroll_row_into_view, scrollable_pane,
        set_display, wide_panel,
    },
    text_style,
};
pub use plutonian_game::storage::TransferAmount;
use plutonian_game::{
    GameState,
    content::Items,
    controls::{Control, Keybinds, binding_labels},
    interaction::{ActiveChest, ActiveRack, INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::format_weight_kg,
    inventory::{Inventory, InventoryKey, ItemKind},
    player::{Player, PlayerRead},
    storage::{
        ChestId, ChestMove, ChestStorage, RackMove, StorageDestination, StorageError,
        StorageTransfer, StorageTransferResolved, WeaponRack, WeaponRackStorage,
        resolve_active_destination,
    },
    world::AreaId,
};

pub struct StorageUiPlugin;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum StorageSide {
    Backpack,
    #[default]
    Chest,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageAction {
    Transfer(StorageRow, TransferAmount),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StorageRow {
    Entry(StorageSide, ItemKind, InventoryKey),
    Rack(usize, ItemKind),
}

impl StorageRow {
    pub fn item(self) -> ItemKind {
        match self {
            Self::Entry(_, item, _) | Self::Rack(_, item) => item,
        }
    }

    pub fn side(self) -> StorageSide {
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
    destination: Option<StorageDestination>,
    active_side: StorageSide,
    selected: Option<StorageRow>,
    selected_index: usize,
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

#[derive(Component, Clone, Copy)]
struct StorageNotice(StorageDestination);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
struct StorageOffer {
    destination: StorageDestination,
    loaded: bool,
}

impl Plugin for StorageUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StorageUiState>()
            .add_observer(show_storage_transfer_result)
            .add_systems(OnEnter(GameState::Storage), (reset_selection, open).chain())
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

/// The one side-to-entries mapping shared by `refresh` (which needs
/// the quantity/stack/loaded details) and the selection systems
/// (which only need the row identities).
fn side_entries(
    side: StorageSide,
    destination: StorageDestination,
    storage: &ChestStorage,
    rack_storage: &WeaponRackStorage,
    backpack: &Inventory,
) -> Vec<RowEntry> {
    match (side, destination) {
        (StorageSide::Backpack, _) => inventory_rows(backpack, side),
        (StorageSide::Chest, StorageDestination::Chest { id, .. }) => {
            inventory_rows(storage.get(id), side)
        }
        (StorageSide::Chest, StorageDestination::Rack { .. }) => rack_rows(rack_storage),
    }
}

fn side_rows(
    side: StorageSide,
    destination: StorageDestination,
    storage: &ChestStorage,
    rack_storage: &WeaponRackStorage,
    backpack: &Inventory,
) -> Vec<StorageRow> {
    side_entries(side, destination, storage, rack_storage, backpack)
        .into_iter()
        .map(|entry| entry.row)
        .collect()
}

fn bound_destination(
    expected: Option<StorageDestination>,
    active: &Res<ActiveChest>,
    active_rack: &Res<ActiveRack>,
    chests: &Query<&ChestId>,
    racks: &Query<(), With<WeaponRack>>,
) -> Option<StorageDestination> {
    let actual = resolve_active_destination(active.0, active_rack.0, chests, racks)?;
    (expected == Some(actual)).then_some(actual)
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
    let Some(destination) = resolve_active_destination(active.0, active_rack.0, &chests, &racks)
    else {
        return;
    };
    ui.destination = Some(destination);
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
    chest_markers: Query<&ChestId>,
    racks: Query<&Transform, With<WeaponRack>>,
    rack_markers: Query<(), With<WeaponRack>>,
    spatial: SpatialQuery,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let in_reach = |entity: Entity, position: &Transform| {
        let (player_entity, player, transform) = players.single().ok()?;
        let origin = transform.translation + Vec3::Y * INTERACT_HEIGHT;
        let delta = position.translation - origin;
        let distance = delta.length();
        (player.area == AreaId::NivalisBasin
            && distance < INTERACT_RANGE
            && unobstructed(&spatial, origin, delta, distance, player_entity, entity))
        .then_some(())
    };
    let destination =
        resolve_active_destination(active.0, active_rack.0, &chest_markers, &rack_markers).filter(
            |destination| match *destination {
                StorageDestination::Chest { entity, .. } => chests
                    .get(entity)
                    .is_ok_and(|(_, position)| in_reach(entity, position).is_some()),
                StorageDestination::Rack { entity } => racks
                    .get(entity)
                    .is_ok_and(|position| in_reach(entity, position).is_some()),
            },
        );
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
                        action_button(header, StorageAction::Close, "Close [Esc]", None);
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
                    StorageNotice(destination),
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
    entry: &RowEntry,
    destination: StorageDestination,
    text: Text,
) -> (Entity, Entity) {
    let row = entry.row;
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
                        Some(StorageOffer {
                            destination,
                            loaded: entry.loaded,
                        }),
                    );
                    if entry.stack {
                        action_button(
                            actions,
                            StorageAction::Transfer(row, TransferAmount::Stack),
                            all,
                            Some(StorageOffer {
                                destination,
                                loaded: entry.loaded,
                            }),
                        );
                    }
                });
        })
        .id();
    (entity, label)
}

fn action_button(
    parent: &mut ChildSpawnerCommands,
    action: StorageAction,
    label: &'static str,
    offer: Option<StorageOffer>,
) {
    let mut action_button = parent.spawn((action, button(), BorderColor::all(MENU_IDLE_BORDER)));
    action_button.insert(Node {
        min_height: px(34),
        padding: UiRect::axes(px(12), px(8)),
        border: UiRect::all(px(1)),
        flex_shrink: 0.0,
        ..default()
    });
    action_button.observe(click);
    action_button.with_child((Text::new(label), text_style(14.0), Pickable::IGNORE));
    if let Some(offer) = offer {
        action_button.insert(offer);
    }
}

fn click(
    event: On<PointerClick>,
    actions: Query<(&StorageAction, Option<&StorageOffer>)>,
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
    let Ok((&action, offer)) = actions.get(event.entity) else {
        return;
    };
    let Some(destination) =
        bound_destination(ui.destination, &active, &active_rack, &chests, &racks)
    else {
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
    let Some(offer) = offer else { return };
    if offer.destination != destination {
        return;
    }
    if let Some(request) = build_storage_transfer(destination, row, amount, offer.loaded) {
        commands.trigger(request);
    }
}

fn build_storage_transfer(
    destination: StorageDestination,
    row: StorageRow,
    amount: TransferAmount,
    loaded: bool,
) -> Option<StorageTransfer> {
    match (destination, row, amount) {
        (
            StorageDestination::Chest { entity, id },
            StorageRow::Entry(StorageSide::Backpack, item, key),
            amount,
        ) => Some(StorageTransfer::Chest {
            entity,
            id,
            operation: ChestMove::Deposit { key, item, amount },
        }),
        (
            StorageDestination::Chest { entity, id },
            StorageRow::Entry(StorageSide::Chest, item, key),
            amount,
        ) => Some(StorageTransfer::Chest {
            entity,
            id,
            operation: ChestMove::Withdraw { key, item, amount },
        }),
        (
            StorageDestination::Rack { entity },
            StorageRow::Entry(StorageSide::Backpack, item, key),
            TransferAmount::One,
        ) => Some(StorageTransfer::Rack {
            entity,
            operation: RackMove::Deposit { key, item },
        }),
        (
            StorageDestination::Rack { entity },
            StorageRow::Rack(slot, item),
            TransferAmount::One,
        ) => Some(StorageTransfer::Rack {
            entity,
            operation: RackMove::Withdraw { slot, item, loaded },
        }),
        _ => None,
    }
}

fn show_storage_transfer_result(
    event: On<StorageTransferResolved>,
    state: Res<State<GameState>>,
    mut notices: Query<(&StorageNotice, &mut Text)>,
) {
    if *state.get() != GameState::Storage {
        return;
    }
    for (screen, mut notice) in &mut notices {
        if screen.0 == event.request.destination() {
            **notice = transfer_notice(event.request, event.result);
        }
    }
}

fn transfer_notice(request: StorageTransfer, result: Result<(), StorageError>) -> String {
    match request {
        StorageTransfer::Chest { operation, .. } => chest_transfer_notice(operation, result),
        StorageTransfer::Rack { operation, .. } => rack_transfer_notice(operation, result),
    }
}

fn chest_transfer_notice(movement: ChestMove, result: Result<(), StorageError>) -> String {
    match result {
        Ok(()) => String::new(),
        Err(StorageError::StaleSource) => "That item is no longer here.".into(),
        Err(StorageError::InvalidStackOperation) => {
            "This item can only be moved one at a time.".into()
        }
        Err(StorageError::DestinationRejected) => {
            let destination = match movement {
                ChestMove::Deposit { .. } => "chest",
                ChestMove::Withdraw { .. } => "backpack",
            };
            format!("The {destination} cannot hold this item.")
        }
        Err(StorageError::NotWeapon | StorageError::RackFull) => {
            "The chest cannot hold this item.".into()
        }
    }
}

fn rack_transfer_notice(movement: RackMove, result: Result<(), StorageError>) -> String {
    match result {
        Ok(()) => String::new(),
        Err(StorageError::StaleSource) => match movement {
            RackMove::Deposit { .. } => "That item is no longer here.".into(),
            RackMove::Withdraw { .. } => "That rack slot no longer holds this weapon.".into(),
        },
        Err(StorageError::InvalidStackOperation) => {
            "This item can only be moved one at a time.".into()
        }
        Err(StorageError::NotWeapon) => "The weapon rack only holds weapons.".into(),
        Err(StorageError::RackFull) => "The weapon rack is full.".into(),
        Err(StorageError::DestinationRejected) => match movement {
            RackMove::Deposit { .. } => "The weapon rack cannot hold this item.".into(),
            RackMove::Withdraw { .. } => "The backpack cannot hold this item.".into(),
        },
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
    let Some(destination) =
        bound_destination(ui.destination, &active, &active_rack, &chests, &racks)
    else {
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
    let Some(destination) =
        bound_destination(ui.destination, &active, &active_rack, &chests, &racks)
    else {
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
        let loaded = side_entries(row.side(), destination, &storage, &rack_storage, &backpack)
            .into_iter()
            .find(|entry| entry.row == row)
            .map(|entry| entry.loaded);
        if let Some(loaded) = loaded
            && let Some(request) =
                build_storage_transfer(destination, row, TransferAmount::One, loaded)
        {
            commands.trigger(request);
        }
    }
}

fn select_hovered(
    mut pointer: crate::menu_ui::MenuPointer,
    mut ui: ResMut<StorageUiState>,
    buttons: Query<&StorageAction>,
    lists: Query<&StorageList>,
) {
    let target = pointer.target(|entity| buttons.get(entity).ok());
    if let Some(&StorageAction::Transfer(row, _)) = target
        && let Some(index) = lists
            .iter()
            .find(|list| list.side == row.side())
            .and_then(|list| list.rows.iter().position(|&(current, _, _)| current == row))
    {
        ui.select(row, index);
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

fn refresh(
    items: Res<Items>,
    ui: Res<StorageUiState>,
    active: Res<ActiveChest>,
    active_rack: Res<ActiveRack>,
    chests: Query<&ChestId>,
    racks: Query<(), With<WeaponRack>>,
    storage: Res<ChestStorage>,
    rack_storage: Res<WeaponRackStorage>,
    backpack: PlayerRead<Inventory>,
    mut lists: Query<(Entity, &mut StorageList)>,
    mut labels: Query<&mut Text, With<StorageLabel>>,
    mut offers: Query<(&StorageAction, &mut StorageOffer)>,
    mut empty: Query<(&EmptyPane, &mut Node)>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let Some(destination) =
        bound_destination(ui.destination, &active, &active_rack, &chests, &racks)
    else {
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
            &mut offers,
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
    destination: StorageDestination,
    items: &Items,
    labels: &mut Query<&mut Text, With<StorageLabel>>,
    offers: &mut Query<(&StorageAction, &mut StorageOffer)>,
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
            update_row_offer(entry, destination, offers);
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
                spawn_row(commands, entry, destination, text)
            };
            update_row_offer(entry, destination, offers);
            (row, entity, label)
        })
        .collect();
    let children: Vec<_> = list.rows.iter().map(|&(_, entity, _)| entity).collect();
    commands.entity(entity).replace_children(&children);
    for (removed, _) in old.into_values() {
        commands.entity(removed).despawn();
    }
}

fn update_row_offer(
    entry: &RowEntry,
    destination: StorageDestination,
    offers: &mut Query<(&StorageAction, &mut StorageOffer)>,
) {
    for (action, mut offer) in offers.iter_mut() {
        if matches!(action, StorageAction::Transfer(row, _) if *row == entry.row) {
            offer.set_if_neq(StorageOffer {
                destination,
                loaded: entry.loaded,
            });
        }
    }
}

fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut panes: Query<
        (&ComputedNode, &RelativeCursorPosition, &mut ScrollPosition),
        With<StoragePane>,
    >,
) {
    if wheel.delta.y != 0.0 {
        for (node, cursor, mut position) in &mut panes {
            scroll_hovered(wheel.delta.y, cursor, node, &mut position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(side: StorageSide, key: u32) -> StorageRow {
        StorageRow::Entry(side, ItemKind::Battery, InventoryKey(key))
    }

    #[test]
    fn storage_selection_reconciles_moves_and_falls_back() {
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

        // Horizontal movement selects the first row of the target side.
        let chest_one = [entry(StorageSide::Chest, 1)];
        let backpack_two = [
            entry(StorageSide::Backpack, 1),
            entry(StorageSide::Backpack, 2),
        ];
        let mut ui = StorageUiState::default();
        ui.reconcile_selection(&chest_one, &backpack_two);
        ui.switch_side(StorageSide::Backpack, &chest_one, &backpack_two);
        assert_eq!(ui.selected(), Some(backpack_two[0]));
        ui.switch_side(StorageSide::Backpack, &chest_one, &backpack_two);
        assert_eq!(ui.selected(), Some(backpack_two[0]));
        ui.switch_side(StorageSide::Chest, &chest_one, &backpack_two);
        assert_eq!(ui.selected(), Some(chest_one[0]));
        ui.switch_side(StorageSide::Backpack, &chest_one, &[]);
        assert_eq!(ui.selected(), Some(chest_one[0]));
        assert_eq!(ui.active_side, StorageSide::Chest);

        // Losing the selected row lands on the row taking its place.
        let first = entry(StorageSide::Chest, 1);
        let second = entry(StorageSide::Chest, 2);
        let third = entry(StorageSide::Chest, 3);
        let mut ui = StorageUiState::default();
        ui.select(second, 1);
        ui.reconcile_selection(&[first, third], &backpack);
        assert_eq!(ui.selected(), Some(third));
        assert_eq!(ui.selected_index, 1);
        ui.reconcile_selection(&[first], &backpack);
        assert_eq!(ui.selected(), Some(first));
        assert_eq!(ui.selected_index, 0);
        ui.reconcile_selection(&[], &backpack);
        assert_eq!(ui.selected(), Some(backpack[0]));
        assert_eq!(ui.active_side, StorageSide::Backpack);
        ui.reconcile_selection(&[], &[]);
        assert_eq!(ui.selected(), None);
    }

    use plutonian_game::interaction::pointer_click;
    use plutonian_game::player::PlayerWorldExt as _;
    use plutonian_game::storage::{ChestId, ChestStorage};

    fn storage_test_app() -> App {
        let mut app = plutonian_game::interaction::test_support::interaction_app_with(|app| {
            app.add_plugins(StorageUiPlugin);
        });
        plutonian_game::test_app::finish_app(&mut app, 3);
        app
    }

    #[test]
    fn each_chest_keeps_its_own_contents_and_does_not_restock_on_reopen() {
        let mut app = storage_test_app();
        let world = app.world_mut();
        let lamp = world
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)))
            .id();
        let gear = world
            .spawn((ChestId::Gear, Transform::from_xyz(0.0, 0.0, -2.0)))
            .id();
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("storage action")
                .0;
            world.trigger(plutonian_game::interaction::pointer_click(button));
            world.flush();
        };
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(app.world().resource::<ActiveChest>().0, Some(lamp));
        let item = ItemKind::Battery;
        let key = app
            .world()
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .entries_of(item)
            .next()
            .expect("lamp chest batteries")
            .key;
        let take = StorageAction::Transfer(
            StorageRow::Entry(StorageSide::Chest, item, key),
            TransferAmount::Stack,
        );
        click(&mut app, take);
        // The old button can still be clicked before the next UI refresh.
        click(&mut app, take);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            2
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Battery),
            0
        );
        click(&mut app, StorageAction::Close);
        app.update();
        assert_eq!(app.world().resource::<ActiveChest>().0, None);
        plutonian_game::interaction::test_support::press_interact(&mut app);
        let world = app.world_mut();
        assert!(
            !world
                .query::<&StorageAction>()
                .iter(world)
                .any(|action| *action == take)
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            2
        );
        click(&mut app, StorageAction::Close);
        app.update();

        app.world_mut()
            .get_mut::<Transform>(lamp)
            .expect("lamp position")
            .translation
            .z = -4.0;
        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(app.world().resource::<ActiveChest>().0, Some(gear));
        let key = app
            .world()
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("backpack batteries")
            .key;
        let store = StorageAction::Transfer(
            StorageRow::Entry(StorageSide::Backpack, item, key),
            TransferAmount::One,
        );
        click(&mut app, store);
        let storage = app.world().resource::<ChestStorage>();
        assert_eq!(storage.get(ChestId::Gear).count(ItemKind::Battery), 1);
        assert_eq!(storage.get(ChestId::Gear).count(ItemKind::FieldHelmet), 1);
        assert_eq!(storage.get(ChestId::Lamp).count(ItemKind::Battery), 0);
    }

    #[test]
    fn chest_rows_keep_identical_items_separate_and_transfer_the_chosen_pistol() {
        let mut app = storage_test_app();
        let world = app.world_mut();
        world.spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        let item = ItemKind::ScatterPistol;
        let material = ItemKind::Mycelium;
        let items = plutonian_game::content::test_items();
        let mut storage = world.resource_mut::<ChestStorage>();
        let chest = storage.get_mut(ChestId::Lamp);
        assert!(chest.deposit(item, 2, 1, items));
        assert!(chest.add(material, 2, items));
        let loaded = chest
            .entries_of(item)
            .find(|entry| entry.loaded())
            .expect("loaded pistol")
            .key;
        let empty = chest
            .entries_of(item)
            .find(|entry| !entry.loaded())
            .expect("empty pistol")
            .key;
        let stack = chest
            .entries_of(material)
            .next()
            .expect("mycelium stack")
            .key;

        let button = |world: &mut World, row, amount| {
            world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find_map(|(entity, &action)| {
                    (action == StorageAction::Transfer(row, amount)).then_some(entity)
                })
        };
        let click = |world: &mut World, entity| {
            world.trigger(pointer_click(entity));
            world.flush();
        };
        let chest_row = |item, key| StorageRow::Entry(StorageSide::Chest, item, key);
        plutonian_game::interaction::test_support::press_interact(&mut app);
        let world = app.world_mut();
        let take_loaded =
            button(world, chest_row(item, loaded), TransferAmount::One).expect("loaded chest row");
        let take_empty =
            button(world, chest_row(item, empty), TransferAmount::One).expect("empty chest row");
        assert_ne!(take_loaded, take_empty);
        assert!(button(world, chest_row(item, loaded), TransferAmount::Stack).is_none());
        assert!(button(world, chest_row(item, empty), TransferAmount::Stack).is_none());
        assert!(button(world, chest_row(material, stack), TransferAmount::Stack).is_some());

        click(world, take_empty);
        click(world, take_empty);
        app.update();
        let world = app.world_mut();
        assert_eq!(
            button(world, chest_row(item, loaded), TransferAmount::One),
            Some(take_loaded)
        );
        assert!(world.get_entity(take_empty).is_err());
        let bag = world.actor_data::<Inventory>();
        assert_eq!(bag.count(item), 1);
        let key = bag.entries_of(item).next().expect("withdrawn pistol").key;
        let store = button(
            world,
            StorageRow::Entry(StorageSide::Backpack, item, key),
            TransferAmount::One,
        )
        .expect("pistol backpack row");
        click(world, store);
        let chest = world.resource::<ChestStorage>().get(ChestId::Lamp);
        assert_eq!(chest.count(item), 2);
        assert_eq!(world.actor_data::<Inventory>().count(item), 0);
    }

    #[test]
    fn weapon_rack_buttons_transfer_through_the_storage_observer() {
        let mut app = storage_test_app();
        let world = app.world_mut();
        world.spawn((WeaponRack, Transform::from_xyz(0.0, 0.0, -1.0)));
        let item = ItemKind::FieldSpear;
        assert!(world.actor_data_mut::<Inventory>().add(
            item,
            1,
            plutonian_game::content::test_items()
        ));
        let click = |app: &mut App, action| {
            let world = app.world_mut();
            let button = world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find(|(_, current)| **current == action)
                .expect("storage action")
                .0;
            world.trigger(plutonian_game::interaction::pointer_click(button));
            world.flush();
        };
        let store = |app: &App| {
            let key = app
                .world()
                .actor_data::<Inventory>()
                .entries_of(item)
                .next()
                .expect("backpack weapon")
                .key;
            StorageAction::Transfer(
                StorageRow::Entry(StorageSide::Backpack, item, key),
                TransferAmount::One,
            )
        };

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert!(app.world().resource::<ActiveRack>().0.is_some());
        let store_action = store(&app);
        click(&mut app, store_action);
        assert_eq!(
            app.world().resource::<WeaponRackStorage>().get(0),
            Some((item, false))
        );

        app.update();
        click(
            &mut app,
            StorageAction::Transfer(StorageRow::Rack(0, item), TransferAmount::One),
        );
        assert_eq!(app.world().resource::<WeaponRackStorage>().get(0), None);
        assert_eq!(app.world().actor_data::<Inventory>().count(item), 1);
        click(&mut app, StorageAction::Close);
        app.update();
        assert_eq!(app.world().resource::<ActiveRack>().0, None);
    }

    #[test]
    fn rack_offer_keeps_its_displayed_loaded_state_until_row_refresh() {
        let mut app = storage_test_app();
        app.world_mut()
            .spawn((WeaponRack, Transform::from_xyz(0.0, 0.0, -1.0)));
        let item = ItemKind::MethaneMusket;
        assert!(
            app.world_mut()
                .resource_mut::<WeaponRackStorage>()
                .deposit(item, true)
        );
        plutonian_game::interaction::test_support::press_interact(&mut app);

        let row = StorageRow::Rack(0, item);
        let (button, loaded) = {
            let world = app.world_mut();
            world
                .query::<(Entity, &StorageAction, &StorageOffer)>()
                .iter(world)
                .find_map(|(entity, action, offer)| {
                    (*action == StorageAction::Transfer(row, TransferAmount::One))
                        .then_some((entity, offer.loaded))
                })
                .expect("racked weapon control")
        };
        assert!(loaded);

        app.world_mut().resource_mut::<WeaponRackStorage>().loaded[0] = false;
        app.world_mut().trigger(pointer_click(button));
        app.world_mut().flush();
        assert_eq!(
            app.world().resource::<WeaponRackStorage>().get(0),
            Some((item, false))
        );
        let notice = {
            let world = app.world_mut();
            world
                .query_filtered::<&Text, With<StorageNotice>>()
                .iter(world)
                .next()
                .expect("storage notice")
                .0
                .clone()
        };
        assert!(!notice.is_empty());

        app.update();
        let refreshed = app
            .world()
            .get::<StorageOffer>(button)
            .expect("reused rack control");
        assert!(!refreshed.loaded);
        let carried_before = app.world().actor_data::<Inventory>().count(item);
        app.world_mut().trigger(pointer_click(button));
        app.world_mut().flush();
        assert_eq!(app.world().resource::<WeaponRackStorage>().get(0), None);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(item),
            carried_before + 1
        );
        let notice = {
            let world = app.world_mut();
            world
                .query_filtered::<&Text, With<StorageNotice>>()
                .iter(world)
                .next()
                .expect("storage notice")
                .0
                .clone()
        };
        assert!(notice.is_empty());
    }

    #[test]
    fn storage_keyboard_navigation_moves_between_panes_and_transfers_one() {
        let mut app = storage_test_app();
        let items = plutonian_game::content::test_items();
        app.world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut chest = app.world_mut().resource_mut::<ChestStorage>();
            let lamp = chest.get_mut(ChestId::Lamp);
            *lamp = Inventory::default();
            assert!(lamp.add(ItemKind::Mycelium, 2, items));
            assert!(lamp.add(ItemKind::Scrap, 1, items));
        }
        {
            let mut bag = app.world_mut().actor_data_mut::<Inventory>();
            assert!(bag.add(ItemKind::WormMeat, 3, items));
            assert!(bag.add(ItemKind::FieldSpear, 1, items));
        }
        let rows = |inventory: &Inventory, side: StorageSide| {
            inventory
                .entries()
                .map(|entry| StorageRow::Entry(side, entry.item, entry.key))
                .collect::<Vec<_>>()
        };
        let chest_rows = |app: &App| {
            rows(
                app.world().resource::<ChestStorage>().get(ChestId::Lamp),
                StorageSide::Chest,
            )
        };
        let backpack_rows =
            |app: &App| rows(app.world().actor_data::<Inventory>(), StorageSide::Backpack);
        let selected = |app: &App| app.world().resource::<StorageUiState>().selected();

        plutonian_game::interaction::test_support::press_interact(&mut app);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Storage
        );
        let chest = chest_rows(&app);
        assert_eq!(chest.len(), 2);
        // Opening focuses the first container row.
        assert_eq!(selected(&app), Some(chest[0]));

        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyS);
        assert_eq!(selected(&app), Some(chest[1]));
        // Movement wraps at both ends of the container list.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyS);
        assert_eq!(selected(&app), Some(chest[0]));
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyW);
        assert_eq!(selected(&app), Some(chest[1]));

        // Menu Action takes one from the focused container row; its last
        // unit leaves focus on the row that took its place.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Scrap),
            0
        );
        assert_eq!(
            app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
            1
        );
        let chest = chest_rows(&app);
        assert_eq!(selected(&app), Some(chest[0]));

        // A stack row keeps focus while units remain.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::Mycelium),
            1
        );
        assert_eq!(selected(&app), Some(chest[0]));

        // Left moves to the backpack's first row, right back to the chest.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyA);
        assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyD);
        assert_eq!(selected(&app), Some(chest[0]));

        // Taking the container's last item falls back to the backpack,
        // where Menu Action stores one of the focused row back.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert!(chest_rows(&app).is_empty());
        assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
        let stored = selected(&app).expect("focused backpack row").item();
        let carried = app.world().actor_data::<Inventory>().count(stored);
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(stored),
            carried - 1
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(stored),
            1
        );
        assert_eq!(selected(&app), Some(backpack_rows(&app)[0]));
    }

    #[test]
    fn storage_hover_and_click_focus_the_row_without_overriding_keyboard_selection() {
        let mut app = storage_test_app();
        let items = plutonian_game::content::test_items();
        app.world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut chest = app.world_mut().resource_mut::<ChestStorage>();
            let lamp = chest.get_mut(ChestId::Lamp);
            *lamp = Inventory::default();
            assert!(lamp.add(ItemKind::Mycelium, 2, items));
            assert!(lamp.add(ItemKind::Scrap, 1, items));
        }
        {
            let mut bag = app.world_mut().actor_data_mut::<Inventory>();
            assert!(bag.add(ItemKind::WormMeat, 3, items));
        }
        let chest_row = |app: &App, index: usize| {
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .entries()
                .nth(index)
                .map(|entry| StorageRow::Entry(StorageSide::Chest, entry.item, entry.key))
                .expect("chest row")
        };
        let selected = |app: &App| app.world().resource::<StorageUiState>().selected();
        let button = |app: &mut App, row: StorageRow, amount: TransferAmount| {
            let world = app.world_mut();
            world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find_map(|(entity, &action)| {
                    (action == StorageAction::Transfer(row, amount)).then_some(entity)
                })
                .expect("storage button")
        };

        plutonian_game::interaction::test_support::press_interact(&mut app);
        let second = chest_row(&app, 1);
        let second_button = button(&mut app, second, TransferAmount::One);
        app.world_mut()
            .entity_mut(second_button)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        crate::menu_ui::move_pointer(&mut app, second_button);
        app.update();
        assert_eq!(selected(&app), Some(second));

        // Moving with the keyboard wraps to the first row and a stationary
        // pointer over the second row does not steal the focus back.
        plutonian_game::interaction::test_support::press_key(&mut app, KeyCode::KeyW);
        assert_eq!(selected(&app), Some(chest_row(&app, 0)));

        // Clicking a backpack row focuses it and stores one.
        let backpack_row = {
            let bag = app.world().actor_data::<Inventory>();
            let entry = bag.entries().next().expect("backpack row");
            StorageRow::Entry(StorageSide::Backpack, entry.item, entry.key)
        };
        let store_button = button(&mut app, backpack_row, TransferAmount::One);
        app.world_mut().trigger(pointer_click(store_button));
        app.update();
        assert_eq!(selected(&app), Some(backpack_row));
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            2
        );
        assert_eq!(
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .count(ItemKind::WormMeat),
            1
        );
    }

    #[test]
    fn storage_hover_does_not_steal_focus_when_the_hovered_row_leaves_the_list() {
        let mut app = storage_test_app();
        let items = plutonian_game::content::test_items();
        app.world_mut()
            .spawn((ChestId::Lamp, Transform::from_xyz(0.0, 0.0, -1.0)));
        {
            let mut chest = app.world_mut().resource_mut::<ChestStorage>();
            let lamp = chest.get_mut(ChestId::Lamp);
            *lamp = Inventory::default();
            assert!(lamp.add(ItemKind::Mycelium, 2, items));
            assert!(lamp.add(ItemKind::Scrap, 1, items));
            assert!(lamp.add(ItemKind::MethanePouch, 1, items));
        }
        let chest_row = |app: &App, index: usize| {
            app.world()
                .resource::<ChestStorage>()
                .get(ChestId::Lamp)
                .entries()
                .nth(index)
                .map(|entry| StorageRow::Entry(StorageSide::Chest, entry.item, entry.key))
                .expect("chest row")
        };
        let selected = |app: &App| app.world().resource::<StorageUiState>().selected();
        let button = |app: &mut App, row: StorageRow| {
            let world = app.world_mut();
            world
                .query::<(Entity, &StorageAction)>()
                .iter(world)
                .find_map(|(entity, &action)| {
                    (action == StorageAction::Transfer(row, TransferAmount::One)).then_some(entity)
                })
                .expect("storage button")
        };

        plutonian_game::interaction::test_support::press_interact(&mut app);
        let first = chest_row(&app, 0);
        let second = chest_row(&app, 1);
        let third = chest_row(&app, 2);
        let second_button = button(&mut app, second);
        app.world_mut()
            .entity_mut(second_button)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        crate::menu_ui::move_pointer(&mut app, second_button);
        app.update();
        assert_eq!(selected(&app), Some(second));

        // The hovered row leaves the container and the first row's button
        // is the one under the stationary pointer now. Reconciliation
        // lands focus on the row taking the second row's place, and the
        // row under the pointer must not steal it.
        let second_key = {
            let chest = app.world().resource::<ChestStorage>();
            chest
                .get(ChestId::Lamp)
                .entries_of(ItemKind::Scrap)
                .next()
                .expect("scrap row")
                .key
        };
        app.world_mut()
            .resource_mut::<ChestStorage>()
            .get_mut(ChestId::Lamp)
            .take_entry(second_key, 1)
            .expect("scrap entry");
        let first_button = button(&mut app, first);
        app.world_mut()
            .entity_mut(first_button)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        app.update();
        app.update();
        assert_eq!(selected(&app), Some(third));
    }
}
