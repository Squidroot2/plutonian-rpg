use super::item_popup;
#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use std::collections::BTreeMap;
use strum::VariantArray;

use crate::{
    attributes::{AttributeId, AttributeRanks, AttributeUpdates, CarryLimits, DEFAULT_RANK},
    content::Items,
    controls::{Control, Keybinds},
    equipment::{EquipRequest, Equipment, EquipmentSlot, Handedness, UnequipRequest},
    food::EatFood,
    inventory::{
        DropRequest, EquippedConsumable, Inventory, InventoryEntry, InventoryKey, InventoryNotice,
        ItemKind, ReadManual, SelectConsumable,
    },
    player::Player,
    player::PlayerRead,
    ui::menu_ui::{
        self, BUTTON, DISABLED, MenuTab, PlayerMenu, SELECTED, column, scroll_pane, set_display,
    },
    ui::{format_weight_kg, text_style as font},
};
use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    ui::UiGlobalTransform,
};

pub struct InventoryUiPlugin;

#[derive(Component)]
pub(crate) struct StrengthWarning;

#[derive(Component)]
pub(crate) struct StrengthWarningClose;

#[derive(Component)]
pub(crate) struct MarksmanshipWarning;

#[derive(Component)]
pub(crate) struct MarksmanshipWarningClose;

#[derive(Resource, Default)]
pub struct InventoryUiState {
    pub(super) selected: Option<InventoryRow>,
    pub(crate) quantity: String,
    equip_slot: Option<PickerSlot>,
    drop_open: bool,
    pub(super) popup: Option<item_popup::PopupSelection>,
    editing: bool,
    replace: bool,
}

impl InventoryUiState {
    pub(crate) fn selected_item(&self) -> Option<ItemKind> {
        self.selected.map(InventoryRow::item)
    }

    pub fn amount(&self, inventory: &Inventory) -> Option<u32> {
        let row = self.selected?;
        let available = row.available_to_drop(inventory);
        if !row.bag_entry(inventory)?.is_stack() {
            return (available > 0).then_some(1);
        }
        self.quantity
            .parse::<u32>()
            .ok()
            .filter(|n| *n > 0 && *n <= available)
    }

    pub(crate) fn cancel_drop(&mut self) -> bool {
        if !self.drop_open {
            return false;
        }
        self.drop_open = false;
        self.editing = false;
        self.replace = false;
        true
    }

    pub(crate) fn drop_is_open(&self) -> bool {
        self.drop_open
    }

    pub(crate) fn cancel_modal(&mut self) -> bool {
        self.popup.take().is_some() || self.cancel_drop()
    }

    pub(crate) fn popup_is_open(&self) -> bool {
        self.popup.is_some()
    }

    pub(super) fn open_drop(&mut self, inventory: &Inventory) {
        if !self.drop_open
            && !self.popup_is_open()
            && self
                .selected
                .is_some_and(|row| row.available_to_drop(inventory) > 0)
        {
            self.drop_open = true;
            self.quantity = "1".into();
            self.editing = self.uses_quantity_picker(inventory);
            self.replace = self.editing;
        }
    }

    fn uses_quantity_picker(&self, inventory: &Inventory) -> bool {
        self.selected
            .and_then(|row| row.bag_entry(inventory))
            .is_some_and(InventoryEntry::is_stack)
    }

    fn selected_food(&self, items: &Items, inventory: &Inventory) -> Option<InventoryKey> {
        let entry = self.selected?.bag_entry(inventory)?;
        (!self.drop_is_open()
            && !self.popup_is_open()
            && items[entry.item].food_effects().is_some())
        .then_some(entry.key)
    }

    fn step(&mut self, inventory: &Inventory, direction: i32) {
        let Some(row) = self
            .selected
            .filter(|_| self.uses_quantity_picker(inventory))
        else {
            return;
        };
        let max = row.available_to_drop(inventory);
        if max == 0 {
            return;
        }
        let amount = self.quantity.parse::<u32>().unwrap_or(1);
        self.quantity = (i64::from(amount) + i64::from(direction))
            .clamp(1, i64::from(max))
            .to_string();
        self.editing = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum InventoryRow {
    Bag(ItemKind, InventoryKey),
    Equipped(ItemKind, EquipmentSlot),
}

impl InventoryRow {
    pub(crate) fn item(self) -> ItemKind {
        match self {
            Self::Bag(item, _) | Self::Equipped(item, _) => item,
        }
    }

    pub(super) fn bag_entry(self, inventory: &Inventory) -> Option<&InventoryEntry> {
        let Self::Bag(item, key) = self else {
            return None;
        };
        inventory.entry(key).filter(|entry| entry.item == item)
    }

    pub(super) fn present(self, inventory: &Inventory, equipment: &Equipment) -> bool {
        match self {
            Self::Bag(..) => self.bag_entry(inventory).is_some(),
            Self::Equipped(item, slot) => equipment.get(slot) == Some(item),
        }
    }

    pub(super) fn quantity(self, inventory: &Inventory) -> u32 {
        match self {
            Self::Bag(..) => self
                .bag_entry(inventory)
                .map_or(0, InventoryEntry::quantity),
            Self::Equipped(..) => 1,
        }
    }

    pub(super) fn available_to_drop(self, inventory: &Inventory) -> u32 {
        self.bag_entry(inventory)
            .filter(|entry| !entry.item.is_unique_quest_item())
            .map_or(0, InventoryEntry::quantity)
    }
}

fn can_equip_from_bag(
    items: &Items,
    item: ItemKind,
    slot: EquipmentSlot,
    equipment: &Equipment,
) -> bool {
    let reserved = slot == EquipmentSlot::OffHand && equipment.off_hand_reserved(items);
    !reserved && items[item].fits_slot(slot)
}

fn has_gear_for_slot(
    items: &Items,
    slot: EquipmentSlot,
    inventory: &Inventory,
    equipment: &Equipment,
) -> bool {
    inventory
        .entries()
        .any(|entry| can_equip_from_bag(items, entry.item, slot, equipment))
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryAction {
    Select(InventoryRow),
    ToggleSlot(EquipmentSlot),
    EquipFromSlot(EquipmentSlot, ItemKind, InventoryKey),
    CloseSlotPicker(EquipmentSlot),
    ToggleConsumablePicker,
    SelectConsumable(Option<ItemKind>),
    Minus,
    Plus,
    Quantity,
    Eat,
    Drop,
    Actions,
    ConfirmDrop,
    CancelDrop,
}

impl InventoryAction {
    fn tab(self) -> MenuTab {
        match self {
            Self::ToggleSlot(_)
            | Self::EquipFromSlot(..)
            | Self::CloseSlotPicker(_)
            | Self::ToggleConsumablePicker
            | Self::SelectConsumable(_) => MenuTab::Equipment,
            _ => MenuTab::Inventory,
        }
    }
}

#[derive(Component)]
pub(super) enum PanelText {
    ItemQuantity(InventoryRow),
    ItemWeight(InventoryRow),
    Slot(EquipmentSlot),
    SlotAction(EquipmentSlot),
    Consumable,
    ConsumableCandidate(ItemKind),
    Defense,
    Load,
    Detail,
    Amount,
    DropLabel,
    ActionsLabel,
    BagChamber(InventoryKey),
    GearCandidate(ItemKind, InventoryKey),
    DropTitle,
    Notice(MenuTab),
}

#[derive(Component)]
struct EmptyList;
#[derive(Component)]
struct DropControls;
#[derive(Component, Default)]
pub(super) struct ItemList {
    rows: Vec<(InventoryRow, Entity)>,
}
#[derive(Component)]
struct SlotPicker(PickerSlot);

#[derive(Component)]
struct SlotCandidates(PickerSlot);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickerSlot {
    Gear(EquipmentSlot),
    Consumable,
}

impl Plugin for InventoryUiPlugin {
    fn build(&self, app: &mut App) {
        item_popup::register(app);
        app.init_resource::<InventoryUiState>()
            .add_systems(
                Update,
                (
                    (sync_inventory_rows, sync_slot_candidates),
                    navigate_items,
                    edit_quantity,
                    (reconcile_selection, (refresh_controls, refresh_labels))
                        .chain()
                        .run_if(inventory_panel_changed),
                )
                    .chain()
                    .after(AttributeUpdates)
                    .run_if(resource_exists::<Items>),
            )
            .add_systems(
                Last,
                (
                    dismiss_prompt,
                    close_strength_warning,
                    close_marksmanship_warning,
                )
                    .after(menu_ui::close),
            );
    }
}

fn action_button(parent: &mut ChildSpawnerCommands, kind: InventoryAction, label: impl Bundle) {
    parent
        .spawn((kind, menu_ui::button()))
        .observe(action)
        .with_child((label, font(16.0), Pickable::IGNORE));
}

fn table_cells(row: &mut ChildSpawnerCommands, cells: [(Text, Option<PanelText>); 4]) {
    for (index, ((cell, kind), width)) in
        cells.into_iter().zip([43.0, 15.0, 21.0, 21.0]).enumerate()
    {
        let mut entity = row.spawn((
            cell,
            font(16.0),
            Pickable::IGNORE,
            Node {
                width: percent(width),
                min_width: px(0),
                ..default()
            },
        ));
        if index == 3 {
            entity.insert(TextLayout::new(Justify::Left, LineBreak::NoWrap));
        }
        if let Some(kind) = kind {
            entity.insert(kind);
        }
    }
}

fn desired_rows(items: &Items, inventory: &Inventory, equipment: &Equipment) -> Vec<InventoryRow> {
    let mut rows: Vec<_> = EquipmentSlot::VARIANTS
        .iter()
        .filter_map(|&slot| Some(InventoryRow::Equipped(equipment.get(slot)?, slot)))
        .chain(
            inventory
                .entries()
                .map(|entry| InventoryRow::Bag(entry.item, entry.key)),
        )
        .collect();
    // Within a kind, keep equipped rows first and bag rows in acquisition order.
    let order: BTreeMap<_, _> = items
        .ids()
        .enumerate()
        .map(|(index, item)| (item, index))
        .collect();
    rows.sort_by_key(|row| order.get(&row.item()).copied());
    rows
}

fn sync_inventory_rows(
    items: Res<Items>,
    menu: Res<PlayerMenu>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    mut lists: Query<(Entity, &mut ItemList)>,
    empty_label: Query<Entity, With<EmptyList>>,
    mut commands: Commands,
) {
    if !menu.is_open() {
        return;
    }
    let (Ok((list_entity, mut list)), Ok(empty_label)) = (lists.single_mut(), empty_label.single())
    else {
        return;
    };
    if !list.is_added() && !menu.is_changed() && !inventory.is_changed() && !equipment.is_changed()
    {
        return;
    }
    let desired = desired_rows(&items, &inventory, &equipment);
    if list
        .rows
        .iter()
        .map(|&(row, _)| row)
        .eq(desired.iter().copied())
    {
        return;
    }

    let mut old: BTreeMap<_, _> = list.rows.iter().copied().collect();
    list.rows = desired
        .into_iter()
        .map(|row| {
            let entity = old
                .remove(&row)
                .unwrap_or_else(|| spawn_item_row(&items, &mut commands, row));
            (row, entity)
        })
        .collect();
    let children: Vec<_> = std::iter::once(empty_label)
        .chain(list.rows.iter().map(|&(_, entity)| entity))
        .collect();
    commands.entity(list_entity).replace_children(&children);
    for entity in old.into_values() {
        commands.entity(entity).despawn();
    }
}

fn spawn_item_row(items: &Items, commands: &mut Commands, row: InventoryRow) -> Entity {
    let item = row.item();
    let status = match row {
        InventoryRow::Bag(item, _) if items[item].is_quest_item() => "Quest item".into(),
        InventoryRow::Equipped(_, EquipmentSlot::MainHand) => "Main Hand".into(),
        InventoryRow::Equipped(_, EquipmentSlot::OffHand) => "Off Hand".into(),
        InventoryRow::Equipped(_, slot) => format!("Equipped ({})", slot.name()),
        _ => String::new(),
    };
    let chamber = match row {
        InventoryRow::Bag(item, key) if items[item].ranged().is_some() => {
            Some(PanelText::BagChamber(key))
        }
        _ => None,
    };
    commands
        .spawn((InventoryAction::Select(row), menu_ui::button()))
        .observe(action)
        .with_children(|cells| {
            table_cells(
                cells,
                [
                    (Text::new(items[item].name()), None),
                    (Text::default(), Some(PanelText::ItemQuantity(row))),
                    (Text::default(), Some(PanelText::ItemWeight(row))),
                    (Text::new(status), chamber),
                ],
            );
        })
        .id()
}

pub(crate) fn spawn(page: &mut ChildSpawnerCommands) {
    page.spawn((
        item_popup::InventoryPanel,
        Node {
            width: percent(100),
            ..column()
        },
    ))
    .with_children(|panel| {
        panel
            .spawn(Node {
                padding: UiRect::horizontal(px(24)),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|row| {
                table_cells(
                    row,
                    ["Item", "Qty", "Weight", "Status"].map(|label| (Text::new(label), None)),
                )
            });
        panel
            .spawn((
                ItemList::default(),
                scroll_pane(MenuTab::Inventory, percent(100)),
            ))
            .insert(Node {
                flex_grow: 1.0,
                min_height: px(0),
                padding: UiRect::all(px(12)),
                overflow: Overflow::scroll_y(),
                ..column()
            })
            .with_children(|bag| {
                bag.spawn((EmptyList, Text::new("Your inventory is empty."), font(16.0)));
            });
        panel.spawn((
            PanelText::Detail,
            Text::default(),
            font(15.0),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
        ));
        panel
            .spawn((
                DropControls,
                Node {
                    display: Display::None,
                    flex_shrink: 0.0,
                    ..column()
                },
            ))
            .with_children(|prompt| {
                prompt.spawn((PanelText::DropTitle, Text::default(), font(17.0)));
                prompt
                    .spawn(Node {
                        column_gap: px(8),
                        row_gap: px(6),
                        flex_wrap: FlexWrap::Wrap,
                        ..default()
                    })
                    .with_children(|quantity| {
                        action_button(quantity, InventoryAction::Minus, Text::new("-"));
                        quantity
                            .spawn((InventoryAction::Quantity, menu_ui::button()))
                            .insert(Node {
                                min_width: px(96),
                                min_height: px(34),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            })
                            .observe(action)
                            .with_child((
                                PanelText::Amount,
                                Text::default(),
                                font(16.0),
                                Pickable::IGNORE,
                            ));
                        action_button(quantity, InventoryAction::Plus, Text::new("+"));
                        action_button(
                            quantity,
                            InventoryAction::ConfirmDrop,
                            Text::new("Confirm drop"),
                        );
                        action_button(quantity, InventoryAction::CancelDrop, Text::new("Cancel"));
                    });
            });
        spawn_attribute_warnings(panel);
        panel.spawn((
            PanelText::Notice(MenuTab::Inventory),
            Text::default(),
            font(14.0),
        ));
        panel
            .spawn(Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|footer| {
                footer.spawn((PanelText::Load, Text::default(), font(16.0)));
                footer
                    .spawn(Node {
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|actions| {
                        action_button(actions, InventoryAction::Eat, Text::new("Eat"));
                        action_button(
                            actions,
                            InventoryAction::Drop,
                            (PanelText::DropLabel, Text::default()),
                        );
                        action_button(
                            actions,
                            InventoryAction::Actions,
                            (PanelText::ActionsLabel, Text::default()),
                        );
                    });
            });
    });
}

/// Attribute-gated equipment warnings, one modal per attribute.
fn spawn_attribute_warnings(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            StrengthWarning,
            menu_ui::modal_overlay(),
            Visibility::Hidden,
        ))
        .insert(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: px(14),
            ..default()
        })
        .with_children(|modal| {
            modal.spawn((
                Text::new("You don't have enough Strength to use this item."),
                font(18.0),
            ));
            modal
                .spawn((StrengthWarningClose, menu_ui::button()))
                .observe(close_strength_warning_click)
                .with_child((Text::new("Close"), font(16.0), Pickable::IGNORE));
        });
    panel
        .spawn((
            MarksmanshipWarning,
            menu_ui::modal_overlay(),
            Visibility::Hidden,
        ))
        .insert(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: px(14),
            ..default()
        })
        .with_children(|modal| {
            modal.spawn((
                Text::new("You don't have enough Marksmanship to use this item."),
                font(18.0),
            ));
            modal
                .spawn((MarksmanshipWarningClose, menu_ui::button()))
                .observe(close_marksmanship_warning_click)
                .with_child((Text::new("Close"), font(16.0), Pickable::IGNORE));
        });
}

pub(crate) fn spawn_equipment(page: &mut ChildSpawnerCommands) {
    page.spawn(scroll_pane(MenuTab::Equipment, percent(100)))
        .with_children(|details| {
            details.spawn((Text::new("Equipped"), font(19.0)));
            details.spawn((PanelText::Defense, Text::default(), font(16.0)));
            for &slot in EquipmentSlot::VARIANTS {
                spawn_slot_picker(
                    details,
                    PickerSlot::Gear(slot),
                    PanelText::Slot(slot),
                    InventoryAction::ToggleSlot(slot),
                    (PanelText::SlotAction(slot), Text::default()),
                    "Choose equipment",
                    InventoryAction::CloseSlotPicker(slot),
                );
            }
            spawn_slot_picker(
                details,
                PickerSlot::Consumable,
                PanelText::Consumable,
                InventoryAction::ToggleConsumablePicker,
                Text::new("Choose"),
                "Choose consumable",
                InventoryAction::ToggleConsumablePicker,
            );
            details.spawn((
                PanelText::Notice(MenuTab::Equipment),
                Text::default(),
                font(14.0),
            ));
        });
}

fn spawn_slot_picker(
    details: &mut ChildSpawnerCommands,
    slot: PickerSlot,
    row_label: PanelText,
    toggle: InventoryAction,
    toggle_label: impl Bundle,
    prompt: &'static str,
    cancel: InventoryAction,
) {
    details
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|slot_group| {
            slot_group
                .spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn((
                        row_label,
                        Text::default(),
                        font(16.0),
                        Node {
                            min_width: px(0),
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    action_button(row, toggle, toggle_label);
                });
            slot_group
                .spawn((
                    SlotPicker(slot),
                    Node {
                        display: Display::None,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: px(6),
                        row_gap: px(6),
                        padding: UiRect::all(px(8)),
                        ..default()
                    },
                    BackgroundColor(menu_ui::BUTTON),
                ))
                .with_children(|picker| {
                    picker.spawn((Text::new(prompt), font(15.0)));
                    picker.spawn((
                        SlotCandidates(slot),
                        Node {
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: px(6),
                            row_gap: px(6),
                            ..default()
                        },
                    ));
                    action_button(picker, cancel, Text::new("Cancel"));
                });
        });
}

fn consumable_candidates(items: &Items, inventory: &Inventory) -> impl Iterator<Item = ItemKind> {
    inventory
        .entries()
        .filter_map(|entry| items[entry.item].consumable_effect().map(|_| entry.item))
}

fn can_open_consumable_picker(
    items: &Items,
    inventory: &Inventory,
    equipped: &EquippedConsumable,
) -> bool {
    equipped.kind().is_some() || consumable_candidates(items, inventory).next().is_some()
}

fn sync_slot_candidates(
    items: Res<Items>,
    menu: Res<PlayerMenu>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    consumable: PlayerRead<EquippedConsumable>,
    ui: Res<InventoryUiState>,
    lists: Query<(Entity, Ref<SlotCandidates>, Option<&Children>)>,
    buttons: Query<&InventoryAction>,
    mut commands: Commands,
) {
    if !menu.accepts(MenuTab::Equipment) {
        return;
    }
    for (entity, list, children) in &lists {
        let slot = list.0;
        if ui.equip_slot != Some(slot)
            || (!list.is_added()
                && !menu.is_changed()
                && !inventory.is_changed()
                && !equipment.is_changed()
                && !consumable.is_changed()
                && !ui.is_changed())
        {
            continue;
        }
        let desired: Vec<_> = match slot {
            PickerSlot::Gear(slot) => inventory
                .entries()
                .filter(|entry| can_equip_from_bag(&items, entry.item, slot, &equipment))
                .map(|entry| InventoryAction::EquipFromSlot(slot, entry.item, entry.key))
                .collect(),
            PickerSlot::Consumable => consumable_candidates(&items, &inventory)
                .map(|item| InventoryAction::SelectConsumable(Some(item)))
                .chain(
                    consumable
                        .kind()
                        .map(|_| InventoryAction::SelectConsumable(None)),
                )
                .collect(),
        };
        if children
            .into_iter()
            .flatten()
            .filter_map(|child| buttons.get(*child).ok())
            .copied()
            .eq(desired.iter().copied())
        {
            continue;
        }
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|list| {
                for action in desired {
                    match action {
                        InventoryAction::EquipFromSlot(_, item, key) => action_button(
                            list,
                            action,
                            (PanelText::GearCandidate(item, key), Text::default()),
                        ),
                        InventoryAction::SelectConsumable(Some(item)) => action_button(
                            list,
                            action,
                            (PanelText::ConsumableCandidate(item), Text::default()),
                        ),
                        InventoryAction::SelectConsumable(None) => {
                            action_button(list, action, Text::new("Unequip"));
                        }
                        _ => {}
                    }
                }
            });
    }
}

fn close_strength_warning_click(
    click: On<PointerClick>,
    buttons: Query<(), With<StrengthWarningClose>>,
    menu: Res<PlayerMenu>,
    mut warnings: Query<&mut Visibility, With<StrengthWarning>>,
) {
    if click.button == PointerButton::Primary
        && menu.is_open()
        && buttons.contains(click.entity)
        && let Ok(mut visibility) = warnings.single_mut()
    {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

fn close_strength_warning(
    keys: Res<ButtonInput<KeyCode>>,
    menu: Res<PlayerMenu>,
    mut warnings: Query<&mut Visibility, With<StrengthWarning>>,
) {
    if (!menu.is_on(MenuTab::Inventory) || keys.just_pressed(KeyCode::Escape))
        && let Ok(mut visibility) = warnings.single_mut()
    {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

fn close_marksmanship_warning_click(
    click: On<PointerClick>,
    buttons: Query<(), With<MarksmanshipWarningClose>>,
    menu: Res<PlayerMenu>,
    mut warnings: Query<&mut Visibility, With<MarksmanshipWarning>>,
) {
    if click.button == PointerButton::Primary
        && menu.is_open()
        && buttons.contains(click.entity)
        && let Ok(mut visibility) = warnings.single_mut()
    {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

fn close_marksmanship_warning(
    keys: Res<ButtonInput<KeyCode>>,
    menu: Res<PlayerMenu>,
    mut warnings: Query<&mut Visibility, With<MarksmanshipWarning>>,
) {
    if (!menu.is_on(MenuTab::Inventory) || keys.just_pressed(KeyCode::Escape))
        && let Ok(mut visibility) = warnings.single_mut()
    {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

pub(super) fn dismiss_prompt(
    menu: Res<PlayerMenu>,
    mut ui: ResMut<InventoryUiState>,
    mut notice: ResMut<InventoryNotice>,
) {
    if !menu.is_on(MenuTab::Inventory) && (ui.drop_is_open() || ui.popup_is_open()) {
        ui.cancel_modal();
    }
    if !menu.is_open() && !notice.0.is_empty() {
        notice.0.clear();
    }
}

fn action(
    click: On<PointerClick>,
    items: Res<Items>,
    actions: Query<&InventoryAction>,
    menu: Res<PlayerMenu>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    consumable: PlayerRead<EquippedConsumable>,
    mut ui: ResMut<InventoryUiState>,
    mut notice: ResMut<InventoryNotice>,
    mut equip: EquipFeedback,
    mut commands: Commands,
) {
    let Ok(&action) = actions.get(click.entity) else {
        return;
    };
    if !menu.accepts(action.tab())
        || click.button != PointerButton::Primary
        || (action.tab() == MenuTab::Inventory && ui.popup_is_open())
    {
        return;
    }
    match action {
        InventoryAction::Select(row) => {
            let item = row.item();
            if !row.present(&inventory, &equipment) {
                return;
            }
            ui.selected = Some(row);
            ui.cancel_drop();
            notice.0.clear();
            if click.count == 2 {
                match row {
                    InventoryRow::Bag(_, key) if items[item].gear().is_some() => {
                        equip.quick(&items, item, key, &mut commands);
                    }
                    InventoryRow::Equipped(_, slot) => {
                        commands.trigger(UnequipRequest(slot));
                    }
                    InventoryRow::Bag(_, key) if items[item].taught_power().is_some() => {
                        commands.trigger(ReadManual(key));
                    }
                    InventoryRow::Bag(..) => (),
                }
            }
        }
        InventoryAction::ToggleSlot(slot) if equipment.get(slot).is_some() => {
            commands.trigger(UnequipRequest(slot));
        }
        InventoryAction::ToggleSlot(slot) => {
            if has_gear_for_slot(&items, slot, &inventory, &equipment) {
                let picker = PickerSlot::Gear(slot);
                ui.equip_slot = (ui.equip_slot != Some(picker)).then_some(picker);
            }
        }
        InventoryAction::EquipFromSlot(slot, item, key)
            if InventoryRow::Bag(item, key).present(&inventory, &equipment)
                && can_equip_from_bag(&items, item, slot, &equipment)
                && equip.meets_requirements(&items, item) =>
        {
            commands.trigger(EquipRequest {
                key,
                slot: Some(slot),
            });
            ui.equip_slot = None;
        }
        InventoryAction::CloseSlotPicker(slot) if ui.equip_slot == Some(PickerSlot::Gear(slot)) => {
            ui.equip_slot = None;
        }
        InventoryAction::ToggleConsumablePicker
            if can_open_consumable_picker(&items, &inventory, &consumable) =>
        {
            let picker = PickerSlot::Consumable;
            ui.equip_slot = (ui.equip_slot != Some(picker)).then_some(picker);
        }
        InventoryAction::SelectConsumable(kind)
            if ui.equip_slot == Some(PickerSlot::Consumable) =>
        {
            commands.trigger(SelectConsumable(kind));
            ui.equip_slot = None;
        }
        InventoryAction::Eat => {
            if let Some(key) = ui.selected_food(&items, &inventory) {
                commands.trigger(EatFood(key));
            }
        }
        InventoryAction::Drop => ui.open_drop(&inventory),
        InventoryAction::Actions if !equip.warning_is_open() => {
            if ui.open_popup() {
                notice.0.clear();
            }
        }
        InventoryAction::CancelDrop => {
            ui.cancel_drop();
        }
        InventoryAction::ConfirmDrop => {
            confirm_drop(&mut ui, &inventory, &mut commands);
        }
        InventoryAction::Minus if ui.drop_is_open() => ui.step(&inventory, -1),
        InventoryAction::Plus if ui.drop_is_open() => ui.step(&inventory, 1),
        InventoryAction::Quantity if ui.drop_is_open() && ui.uses_quantity_picker(&inventory) => {
            ui.editing = true;
            ui.replace = true;
        }
        _ => (),
    }
}

#[derive(SystemParam)]
pub(super) struct EquipFeedback<'w, 's> {
    ranks: Query<'w, 's, &'static AttributeRanks, With<Player>>,
    strength: Query<
        'w,
        's,
        &'static mut Visibility,
        (With<StrengthWarning>, Without<MarksmanshipWarning>),
    >,
    marksmanship: Query<
        'w,
        's,
        &'static mut Visibility,
        (With<MarksmanshipWarning>, Without<StrengthWarning>),
    >,
}

impl EquipFeedback<'_, '_> {
    fn ranks(&self) -> (u8, u8) {
        self.ranks
            .single()
            .map_or((DEFAULT_RANK, DEFAULT_RANK), |ranks| {
                (
                    ranks.rank(AttributeId::Strength),
                    ranks.rank(AttributeId::Marksmanship),
                )
            })
    }

    pub(super) fn warning_is_open(&self) -> bool {
        self.strength
            .iter()
            .chain(self.marksmanship.iter())
            .any(|&visibility| visibility != Visibility::Hidden)
    }

    fn meets_requirements(&self, items: &Items, item: ItemKind) -> bool {
        let (strength, marksmanship) = self.ranks();
        items[item].meets_requirements(strength, marksmanship)
    }

    pub(super) fn quick(
        &mut self,
        items: &Items,
        item: ItemKind,
        key: InventoryKey,
        commands: &mut Commands,
    ) {
        let (strength, marksmanship) = self.ranks();
        if !items[item].meets_requirements(strength, marksmanship) {
            let warning = if items[item]
                .ranged_minimum()
                .is_some_and(|minimum| marksmanship < minimum)
            {
                self.marksmanship.single_mut()
            } else {
                self.strength.single_mut()
            };
            if let Ok(mut visibility) = warning {
                visibility.set_if_neq(Visibility::Inherited);
            }
        } else {
            commands.trigger(EquipRequest { key, slot: None });
        }
    }
}

fn confirm_drop(ui: &mut InventoryUiState, inventory: &Inventory, commands: &mut Commands) {
    if ui.drop_is_open()
        && let (Some(InventoryRow::Bag(_, key)), Some(quantity)) =
            (ui.selected, ui.amount(inventory))
    {
        ui.cancel_drop();
        commands.trigger(DropRequest { key, quantity });
    }
}

fn navigate_items(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    menu: Res<PlayerMenu>,
    mut ui: ResMut<InventoryUiState>,
    mut notice: ResMut<InventoryNotice>,
    mut lists: Query<(
        &ItemList,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
    )>,
    rows: Query<(&ComputedNode, &UiGlobalTransform)>,
) {
    if !menu.accepts(MenuTab::Inventory)
        || ui.drop_is_open()
        || ui.popup_is_open()
        || keys.just_pressed(KeyCode::Escape)
        || bindings.just_pressed(Control::MenuAction, &keys)
        || bindings.just_pressed(Control::Drop, &keys)
    {
        return;
    }
    let up = bindings.just_pressed(Control::MenuUp, &keys);
    let down = bindings.just_pressed(Control::MenuDown, &keys);
    if up == down {
        return;
    }

    let Ok((items, list, list_transform, mut scroll)) = lists.single_mut() else {
        return;
    };
    let Some(index) = items
        .rows
        .iter()
        .position(|&(row, _)| Some(row) == ui.selected)
    else {
        return;
    };
    let next = if down {
        Some(index + 1)
    } else {
        index.checked_sub(1)
    };
    let Some(&(key, entity)) = next.and_then(|index| items.rows.get(index)) else {
        return;
    };
    ui.selected = Some(key);
    notice.0.clear();

    if let Ok((row, row_transform)) = rows.get(entity) {
        super::super::menu_ui::scroll_row_into_view(
            list,
            list_transform,
            &mut scroll,
            row,
            row_transform,
        );
    }
}

/// A Menu Action press confirms the drop,
/// unless the same press would insert a digit into the quantity
/// while it is being edited.
fn menu_action_confirms_drop(bindings: &Keybinds, event: &KeyboardInput, editing: bool) -> bool {
    let inserts_digit = editing
        && event
            .text
            .as_deref()
            .is_some_and(|text| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()));
    !event.repeat
        && bindings.keyboard_binding_matches(Control::MenuAction, event.key_code)
        && !inserts_digit
}

pub(super) fn edit_quantity(
    mut events: MessageReader<KeyboardInput>,
    mut ui: ResMut<InventoryUiState>,
    inventory: PlayerRead<Inventory>,
    menu: Res<PlayerMenu>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    mut commands: Commands,
) {
    if !menu.accepts(MenuTab::Inventory)
        || ui.popup_is_open()
        || keys.just_pressed(KeyCode::Escape)
        || (!ui.drop_is_open() && bindings.just_pressed(Control::MenuAction, &keys))
    {
        events.clear();
        return;
    }
    if bindings.just_pressed(Control::Drop, &keys) {
        ui.open_drop(&inventory);
        events.clear();
        return;
    }
    if ui.drop_is_open() && ui.uses_quantity_picker(&inventory) {
        if bindings.just_pressed(Control::MenuLeft, &keys) {
            ui.step(&inventory, -1);
        }
        if bindings.just_pressed(Control::MenuRight, &keys) {
            ui.step(&inventory, 1);
        }
    }
    for event in events.read() {
        if event.state != ButtonState::Pressed || !ui.drop_is_open() {
            continue;
        }
        let confirms = menu_action_confirms_drop(&bindings, event, ui.editing);
        match &event.logical_key {
            Key::ArrowUp => ui.step(&inventory, 1),
            Key::ArrowDown => ui.step(&inventory, -1),
            Key::Backspace if ui.editing => {
                if ui.replace {
                    ui.quantity.clear();
                } else {
                    ui.quantity.pop();
                }
                ui.replace = false;
            }
            Key::Delete if ui.editing => {
                ui.quantity.clear();
                ui.replace = false;
            }
            _ if confirms => {
                confirm_drop(&mut ui, &inventory, &mut commands);
            }
            _ if ui.editing => {
                if let Some(text) = &event.text
                    && text.chars().all(|c| c.is_ascii_digit())
                {
                    if ui.replace {
                        ui.quantity.clear();
                    }
                    ui.replace = false;
                    if ui.quantity.len() + text.len() <= 10 {
                        ui.quantity.push_str(text);
                    }
                }
            }
            _ => (),
        }
    }
}

/// Refresh the views when their shared inputs change or the menu is opened.
fn inventory_panel_changed(
    attributes: Query<
        (),
        (
            With<Player>,
            Or<(Changed<AttributeRanks>, Changed<CarryLimits>)>,
        ),
    >,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    consumable: PlayerRead<EquippedConsumable>,
    ui: Res<InventoryUiState>,
    notice: Res<InventoryNotice>,
    bindings: Res<Keybinds>,
    menu: Res<PlayerMenu>,
) -> bool {
    menu.is_open()
        && (menu.is_changed()
            || !attributes.is_empty()
            || inventory.is_changed()
            || equipment.is_changed()
            || consumable.is_changed()
            || ui.is_changed()
            || notice.is_changed()
            || bindings.is_changed())
}

pub(super) fn reconcile_selection(
    items: Res<Items>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    consumable: PlayerRead<EquippedConsumable>,
    lists: Query<&ItemList>,
    mut ui: ResMut<InventoryUiState>,
) {
    if let Ok(list) = lists.single()
        && !list.rows.iter().any(|&(row, _)| Some(row) == ui.selected)
    {
        let item = ui.selected_item();
        let rows = || list.rows.iter().map(|&(row, _)| row);
        let selected = rows()
            .find(|row| matches!(row, InventoryRow::Bag(kind, _) if Some(*kind) == item))
            .or_else(|| rows().find(|row| Some(row.item()) == item))
            .or_else(|| rows().next());
        if ui.selected != selected {
            ui.popup = None;
            ui.selected = selected;
        }
        if ui.drop_is_open() {
            ui.cancel_drop();
        }
    }
    if ui.equip_slot.is_some_and(|picker| match picker {
        PickerSlot::Gear(slot) => {
            equipment.get(slot).is_some()
                || !has_gear_for_slot(&items, slot, &inventory, &equipment)
        }
        PickerSlot::Consumable => !can_open_consumable_picker(&items, &inventory, &consumable),
    }) {
        ui.equip_slot = None;
    }
    if ui.drop_is_open() && !selection_is_droppable(&ui, &inventory) {
        ui.cancel_drop();
    }
}

fn selection_is_droppable(ui: &InventoryUiState, inventory: &Inventory) -> bool {
    ui.selected
        .is_some_and(|row| row.available_to_drop(inventory) > 0)
}

fn refresh_controls(
    items: Res<Items>,
    ranks: Query<&AttributeRanks, With<Player>>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    consumable: PlayerRead<EquippedConsumable>,
    ui: Res<InventoryUiState>,
    mut nodes: ParamSet<(
        Query<&mut Node, With<DropControls>>,
        Query<(&InventoryAction, &mut Node, &mut BackgroundColor)>,
        Query<&mut Node, With<EmptyList>>,
        Query<(&SlotPicker, &mut Node)>,
    )>,
) {
    let (strength, marksmanship) = ranks
        .single()
        .map_or((DEFAULT_RANK, DEFAULT_RANK), |ranks| {
            (
                ranks.rank(AttributeId::Strength),
                ranks.rank(AttributeId::Marksmanship),
            )
        });
    let droppable = !ui.popup_is_open() && selection_is_droppable(&ui, &inventory);
    let edible = ui.selected_food(&items, &inventory).is_some();
    for mut node in &mut nodes.p0() {
        set_display(&mut node, ui.drop_is_open());
    }
    for (action, mut node, mut color) in &mut nodes.p1() {
        let (shown, selected, disabled) = match *action {
            InventoryAction::Select(row) => (true, Some(row) == ui.selected, false),
            InventoryAction::ToggleSlot(slot) => (
                slot != EquipmentSlot::OffHand || !equipment.off_hand_reserved(&items),
                false,
                equipment.get(slot).is_none()
                    && !has_gear_for_slot(&items, slot, &inventory, &equipment),
            ),
            InventoryAction::EquipFromSlot(slot, item, key) => (
                inventory.entry(key).is_some()
                    && can_equip_from_bag(&items, item, slot, &equipment),
                false,
                !items[item].meets_requirements(strength, marksmanship),
            ),
            InventoryAction::ToggleConsumablePicker => (
                true,
                false,
                !can_open_consumable_picker(&items, &inventory, &consumable),
            ),
            InventoryAction::SelectConsumable(Some(item)) => (
                inventory.count(item) > 0,
                consumable.kind() == Some(item),
                false,
            ),
            InventoryAction::SelectConsumable(None) => (consumable.kind().is_some(), false, false),
            InventoryAction::Eat => (edible, false, false),
            InventoryAction::Drop => (true, false, !droppable),
            InventoryAction::Actions => (
                true,
                false,
                ui.selected.is_none() || ui.drop_is_open() || ui.popup_is_open(),
            ),
            InventoryAction::ConfirmDrop => (true, false, ui.amount(&inventory).is_none()),
            InventoryAction::Quantity => (ui.uses_quantity_picker(&inventory), ui.editing, false),
            InventoryAction::Minus | InventoryAction::Plus => {
                (ui.uses_quantity_picker(&inventory), false, false)
            }
            _ => (true, false, false),
        };
        set_display(&mut node, shown);
        color.set_if_neq(BackgroundColor(if disabled {
            DISABLED
        } else if selected {
            SELECTED
        } else {
            BUTTON
        }));
    }
    for mut node in &mut nodes.p2() {
        set_display(&mut node, ui.selected.is_none());
    }
    for (picker, mut node) in &mut nodes.p3() {
        set_display(&mut node, ui.equip_slot == Some(picker.0));
    }
}

/// Inputs to `refresh_labels`, read against its last run so a
/// change made while the gated system was skipped still counts
/// when it next runs.
#[derive(Clone, Copy, Default)]
struct LabelChanges {
    items: bool,
    inventory: bool,
    equipment: bool,
    consumable: bool,
    carry_limits: bool,
    ui: bool,
    notice: bool,
    bindings: bool,
    menu: bool,
}

impl LabelChanges {
    /// Whether `kind` must be reformatted: a freshly added label
    /// always initializes, otherwise only its listed inputs count.
    /// `Items` counts wherever the formatter reads the catalog.
    fn needs_refresh(self, kind: &PanelText, added: bool) -> bool {
        added
            || match kind {
                PanelText::ItemQuantity(_) | PanelText::BagChamber(_) => self.inventory,
                PanelText::ItemWeight(_)
                | PanelText::GearCandidate(..)
                | PanelText::ConsumableCandidate(_) => self.inventory || self.items,
                PanelText::Slot(_) | PanelText::Defense => self.equipment || self.items,
                PanelText::SlotAction(_) => self.equipment,
                PanelText::Consumable => self.consumable || self.inventory || self.items,
                PanelText::Load => {
                    self.inventory || self.equipment || self.carry_limits || self.items
                }
                PanelText::Detail => self.ui || self.items,
                PanelText::Amount => self.ui,
                PanelText::DropLabel | PanelText::ActionsLabel => self.bindings,
                PanelText::DropTitle => self.ui || self.inventory || self.items,
                PanelText::Notice(_) => self.notice || self.menu || self.ui || self.inventory,
            }
    }
}

fn refresh_labels(
    items: Res<Items>,
    limits: Query<Ref<CarryLimits>, With<Player>>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    consumable: PlayerRead<EquippedConsumable>,
    ui: Res<InventoryUiState>,
    notice: Res<InventoryNotice>,
    bindings: Res<Keybinds>,
    menu: Res<PlayerMenu>,
    mut texts: Query<(Ref<PanelText>, &mut Text)>,
) {
    let limits = limits.single();
    let changed = LabelChanges {
        items: items.is_changed(),
        inventory: inventory.is_changed(),
        equipment: equipment.is_changed(),
        consumable: consumable.is_changed(),
        carry_limits: limits.as_ref().is_ok_and(Ref::is_changed),
        ui: ui.is_changed(),
        notice: notice.is_changed(),
        bindings: bindings.is_changed(),
        menu: menu.is_changed(),
    };
    let limits = limits.map(|limits| *limits).unwrap_or_default();
    for (kind, mut text) in &mut texts {
        if !changed.needs_refresh(&kind, kind.is_added() || text.is_added()) {
            continue;
        }
        let label = match *kind {
            PanelText::ItemQuantity(row) => row.quantity(&inventory).to_string(),
            PanelText::ItemWeight(row) => {
                let weight_hg = items[row.item()].stack_weight_hg(row.quantity(&inventory));
                format!("{} kg", format_weight_kg(weight_hg))
            }
            PanelText::Slot(slot) => slot_label(&items, slot, &equipment),
            PanelText::SlotAction(slot) => {
                if equipment.get(slot).is_some() {
                    "Unequip".into()
                } else {
                    "Equip".into()
                }
            }
            PanelText::Consumable => consumable.kind().map_or_else(
                || "Consumable: None".into(),
                |item| format!("Consumable: {}", consumable_label(&items, &inventory, item)),
            ),
            PanelText::ConsumableCandidate(item) => consumable_label(&items, &inventory, item),
            PanelText::Defense => format!("Defense {}", equipment.total_defense(&items, false)),
            PanelText::Load => load_label(&inventory, &equipment, &items, limits),
            PanelText::Detail => ui
                .selected_item()
                .map_or_else(String::new, |item| item_detail(&items, item)),
            PanelText::Amount => format!("{}{}", ui.quantity, if ui.editing { "_" } else { "" }),
            PanelText::DropLabel => format!(
                "Drop [{}]",
                menu_ui::binding_label(&bindings, Control::Drop)
            ),
            PanelText::ActionsLabel => format!(
                "Actions [{}]",
                menu_ui::binding_labels(&bindings, Control::MenuAction)
            ),
            PanelText::BagChamber(key) => inventory
                .entry(key)
                .map_or_else(String::new, |entry| chamber_label(entry.loaded()).into()),
            PanelText::GearCandidate(item, key) => {
                gear_candidate_label(&items, item, inventory.entry(key))
            }
            PanelText::DropTitle => match ui.selected {
                Some(row) if ui.uses_quantity_picker(&inventory) => format!(
                    "Quantity to drop for {} (up to {})",
                    items[row.item()].name(),
                    row.available_to_drop(&inventory)
                ),
                Some(InventoryRow::Bag(item, _)) => format!("Drop one {}?", items[item].name()),
                _ => String::new(),
            },
            PanelText::Notice(tab) if menu.is_on(tab) => {
                if ui.drop_is_open() && ui.amount(&inventory).is_none() {
                    "Enter a quantity from 1 to the available count.".into()
                } else {
                    notice.0.clone()
                }
            }
            PanelText::Notice(_) => String::new(),
        };
        text.set_if_neq(Text::new(label));
    }
}

fn load_label(
    inventory: &Inventory,
    equipment: &Equipment,
    items: &Items,
    limits: CarryLimits,
) -> String {
    let weight_hg = inventory.carried_weight_hg(equipment, items);
    let load_status = if !limits.allows_movement(weight_hg) {
        " / Cannot move"
    } else if !limits.within_capacity(weight_hg) {
        " / Walking only"
    } else {
        ""
    };
    format!(
        "Load {}/{} kg{load_status}",
        format_weight_kg(weight_hg),
        format_weight_kg(limits.capacity_hg)
    )
}

fn consumable_label(items: &Items, inventory: &Inventory, item: ItemKind) -> String {
    format!("{} ×{}", items[item].name(), inventory.count(item))
}

pub(crate) fn chamber_label(loaded: bool) -> &'static str {
    if loaded { "Loaded" } else { "Empty" }
}

fn gear_candidate_label(items: &Items, item: ItemKind, entry: Option<&InventoryEntry>) -> String {
    let definition = &items[item];
    let name = definition.name();
    if let Some(minimum) = definition.ranged_minimum() {
        let chamber = chamber_label(entry.is_some_and(InventoryEntry::loaded));
        format!("{name} ({chamber}) / Marksmanship {minimum}")
    } else {
        let strength = definition
            .gear()
            .expect("picker items are gear")
            .minimum_strength;
        format!("{name} / Strength {strength}")
    }
}

fn item_detail(items: &Items, item: ItemKind) -> String {
    let weight = format_weight_kg(items[item].weight_hg());
    let description = items[item].description();
    if let Some(effects) = items[item].food_effects() {
        return format!(
            "{weight} kg each / {} until sleep / {description}",
            effects.describe()
        );
    }
    if items[item].taught_power().is_some() {
        return format!("{weight} kg each / Double-click to read / {description}");
    }
    if let Some((weapon, details)) = items[item].ranged() {
        let stats = details.stats;
        let hands = match weapon.handedness() {
            Handedness::OneHanded => "One-handed",
            Handedness::TwoHanded => "Two-handed",
        };
        return format!(
            "{weight} kg each / {hands} / Damage {} / Pellets {} / Reload {:.1} s / Range {:.0} m / Marksmanship {} / {description}",
            stats.damage,
            stats.pellets,
            stats.reload_s,
            stats.travel_m,
            details.minimum_marksmanship
        );
    }
    if let Some((weapon, stats)) = items[item].attack() {
        let minimum = items[item]
            .gear()
            .expect("weapons have an equipment definition")
            .minimum_strength;
        let hands = match weapon.handedness() {
            Handedness::OneHanded => "One-handed",
            Handedness::TwoHanded => "Two-handed",
        };
        return format!(
            "{weight} kg each / {hands} / Damage {} / Reach {:.1} m / Strength {minimum} / {description}",
            stats.damage, stats.reach_m
        );
    }
    match items[item].gear() {
        Some(gear) => format!(
            "{weight} kg each / Defense {} / Strength {} / {description}",
            gear.defense, gear.minimum_strength
        ),
        None => format!("{weight} kg each / {description}"),
    }
}

fn slot_label(items: &Items, slot: EquipmentSlot, equipment: &Equipment) -> String {
    if slot == EquipmentSlot::OffHand && equipment.off_hand_reserved(items) {
        return "Off hand: Used by main-hand weapon".into();
    }
    equipment.get(slot).map_or_else(
        || format!("{}: Empty", slot.name()),
        |item| {
            let gear = items[item]
                .gear()
                .expect("only gear can occupy equipment slots");
            if items[item].weapon().is_some() {
                format!("{}: {}", slot.name(), items[item].name())
            } else {
                format!(
                    "{}: {} (+{})",
                    slot.name(),
                    items[item].name(),
                    gear.defense
                )
            }
        },
    )
}

#[cfg(test)]
pub(super) fn bag_row(bag: &Inventory, item: ItemKind) -> InventoryRow {
    let key = bag
        .entries_of(item)
        .next()
        .expect("item in fixture bag")
        .key;
    InventoryRow::Bag(item, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_items;

    #[test]
    fn inventory_labels_show_exact_kilograms_for_fractional_gear() {
        let item = ItemKind::parse("relay_pike").expect("fixture item ID");
        let items = crate::content::tests::variant_items();
        let mut bag = Inventory::default();
        assert!(bag.add(item, 2, &items));
        let row = bag_row(&bag, item);

        let mut app = App::new();
        app.insert_resource(items)
            .insert_resource(InventoryUiState {
                selected: Some(row),
                ..default()
            })
            .init_resource::<InventoryNotice>()
            .init_resource::<Keybinds>()
            .init_resource::<PlayerMenu>()
            .add_systems(Update, refresh_labels);
        let world = app.world_mut();
        world.spawn((Player::default(), bag));
        let weight = world
            .spawn((PanelText::ItemWeight(row), Text::default()))
            .id();
        let detail = world.spawn((PanelText::Detail, Text::default())).id();
        let load = world.spawn((PanelText::Load, Text::default())).id();
        app.update();

        let world = app.world();
        assert_eq!(world.get::<Text>(weight).expect("weight label").0, "5.1 kg");
        assert!(
            world
                .get::<Text>(detail)
                .expect("detail label")
                .0
                .starts_with("5.1 kg each /")
        );
        let capacity_hg = CarryLimits::default().capacity_hg;
        let capacity_kg = capacity_hg / crate::inventory::HECTOGRAMS_PER_KILOGRAM;
        assert_eq!(
            world.get::<Text>(load).expect("load label").0,
            format!("Load 10.2/{capacity_kg} kg")
        );
    }

    #[test]
    fn double_click_reads_a_manual_from_inventory() {
        use crate::{GameState, interaction::pointer_click, inventory::InventoryPlugin};
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .insert_resource(crate::content::test_powers().clone())
            .add_plugins((MinimalPlugins, StatesPlugin, InventoryPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<InventoryUiState>();
        let world = app.world_mut();
        world.spawn(Player::default());
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        world.insert_resource(menu);
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::HealManual, 1, test_items())
        );
        let row = bag_row(world.actor_data::<Inventory>(), ItemKind::HealManual);
        let row = world
            .spawn(InventoryAction::Select(row))
            .observe(action)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(row, window, camera)
        });
        world.flush();
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::HealManual),
            0
        );
        assert!(
            world
                .actor_data::<crate::powers::KnownPowers>()
                .knows(crate::content::ContentId::new("heal"))
        );
    }

    #[test]
    fn inventory_double_click_equips_available_gear_and_swaps_the_worn_item() {
        use crate::{GameState, equipment::EquipmentPlugin, interaction::pointer_click};
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.insert_resource(test_items().clone());
        app.add_plugins((MinimalPlugins, StatesPlugin, EquipmentPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<InventoryNotice>()
            .init_resource::<InventoryUiState>();
        let world = app.world_mut();
        world.spawn((
            Player::default(),
            AttributeRanks::default().with_rank(AttributeId::Strength, 10),
        ));
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        world.insert_resource(menu);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldArmor, 1, test_items()));
        assert!(bag.add(ItemKind::ReinforcedArmor, 1, test_items()));
        assert!(bag.add(ItemKind::Battery, 1, test_items()));
        assert_eq!(
            world.actor_data_mut::<Equipment>().equip(
                &mut bag,
                ItemKind::FieldArmor,
                10,
                5,
                test_items()
            ),
            Ok(true)
        );
        let armor = bag_row(&bag, ItemKind::ReinforcedArmor);
        let battery = bag_row(&bag, ItemKind::Battery);
        world.set_player_data(bag);

        let armor = world
            .spawn(InventoryAction::Select(armor))
            .observe(action)
            .id();
        let battery = world
            .spawn(InventoryAction::Select(battery))
            .observe(action)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.trigger(pointer_click(armor, window, camera));
        assert_eq!(
            world.resource::<InventoryUiState>().selected_item(),
            Some(ItemKind::ReinforcedArmor)
        );
        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(battery, window, camera)
        });
        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::Body),
            Some(ItemKind::FieldArmor)
        );
        assert!(world.resource::<InventoryNotice>().0.is_empty());

        for _ in 0..2 {
            world.trigger(PointerClick {
                count: 2,
                ..pointer_click(armor, window, camera)
            });
            world.flush();
        }
        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::Body),
            Some(ItemKind::ReinforcedArmor)
        );
        assert_eq!(
            world
                .actor_data::<Inventory>()
                .count(ItemKind::ReinforcedArmor),
            0
        );
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::FieldArmor),
            1
        );
    }

    #[test]
    fn double_clicking_strength_gated_gear_shows_notice_without_equipping() {
        use crate::{GameState, equipment::EquipmentPlugin, interaction::pointer_click};
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.insert_resource(test_items().clone());
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            EquipmentPlugin,
            InventoryUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<InventoryNotice>()
        .init_resource::<InventoryUiState>();
        let world = app.world_mut();
        world.spawn((
            Player::default(),
            AttributeRanks::default().with_rank(AttributeId::Strength, 5),
        ));
        let warning = world.spawn((StrengthWarning, Visibility::Hidden)).id();
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        world.insert_resource(menu);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::ReinforcedArmor, 1, test_items()));
        let armor = bag_row(&bag, ItemKind::ReinforcedArmor);
        world.set_player_data(bag);
        let armor = world
            .spawn(InventoryAction::Select(armor))
            .observe(action)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();

        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(armor, window, camera)
        });
        world.flush();

        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::Body),
            None
        );
        assert_eq!(
            world
                .actor_data::<Inventory>()
                .count(ItemKind::ReinforcedArmor),
            1
        );
        assert_eq!(
            world.get::<Visibility>(warning),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn double_clicking_marksmanship_gated_musket_shows_notice_without_equipping() {
        use crate::{GameState, equipment::EquipmentPlugin, interaction::pointer_click};
        use bevy::state::app::StatesPlugin;

        const HUNTER_MUSKET: &str = r#"
    (
        id: "hunter_musket",
        name: "Hunter musket",
        description: "A veteran's musket with a stiffer trigger.",
        weight_hg: 40,
        pickup_model: "models/methane_musket.glb",
        pickup_size_m: (0.22, 0.38, 1.46),
        kind: Weapon(profile: Musket, worn_model: "models/methane_musket_worn.glb",
            melee: None,
            ranged: Some((minimum_marksmanship: 10, stats: (damage: 30, pellets: 1, reload_s: 2.5, speed_mps: 60.0, travel_m: 45.0, hip_spread_deg: 4.0, aimed_spread_deg: 0.0)))),
    ),
"#;
        let file = include_str!("../../../data/items/catalog.item.ron")
            .trim_end()
            .strip_suffix(']')
            .expect("fixture list ends at its closing bracket");
        let items: crate::content::Items =
            ron::from_str(&format!("{file}{HUNTER_MUSKET}]")).expect("variant musket parses");
        items.validate().expect("variant musket validates");

        let musket = ItemKind::parse("hunter_musket").expect("variant musket ID");
        let mut bag = Inventory::default();
        assert!(bag.add(musket, 1, &items));
        let gun = bag_row(&bag, musket);

        let mut app = App::new();
        app.insert_resource(items);
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            EquipmentPlugin,
            InventoryUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<InventoryNotice>()
        .init_resource::<InventoryUiState>();
        let world = app.world_mut();
        world.spawn((
            Player::default(),
            AttributeRanks::default().with_rank(AttributeId::Marksmanship, 5),
        ));
        let warning = world.spawn((MarksmanshipWarning, Visibility::Hidden)).id();
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        world.insert_resource(menu);
        world.set_player_data(bag);
        let gun = world
            .spawn(InventoryAction::Select(gun))
            .observe(action)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();

        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(gun, window, camera)
        });
        world.flush();

        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::MainHand),
            None
        );
        assert_eq!(world.actor_data::<Inventory>().count(musket), 1);
        assert_eq!(
            world.get::<Visibility>(warning),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn each_shortsword_row_can_be_selected_equipped_and_unequipped_separately() {
        use crate::{GameState, equipment::EquipmentPlugin, interaction::pointer_click};
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.insert_resource(test_items().clone());
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            EquipmentPlugin,
            InventoryUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<InventoryNotice>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Keybinds>()
        .add_message::<KeyboardInput>();
        let sword = ItemKind::Shortsword;
        let mut bag = Inventory::default();
        assert!(bag.add(sword, 2, test_items()));
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        let world = app.world_mut();
        world.spawn(Player::default());
        world.set_player_data(bag);
        world.insert_resource(menu);
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.commands().spawn_empty().with_children(spawn);
        world.flush();
        app.update();

        let world = app.world_mut();
        let mut lists = world.query::<&ItemList>();
        let [(first_key, first), (second_key, second)] =
            lists.single(world).expect("inventory list").rows.as_slice()
        else {
            panic!("two swords must have two rows");
        };
        let (first_key, first, second_key, second) = (*first_key, *first, *second_key, *second);
        assert_ne!(first_key, second_key);
        assert_eq!(
            world.resource::<InventoryUiState>().selected,
            Some(first_key)
        );
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyS);
        app.update();

        let world = app.world_mut();
        assert_eq!(
            world.resource::<InventoryUiState>().selected,
            Some(second_key)
        );
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(second, window, camera)
        });
        world.flush();
        app.update();

        let world = app.world_mut();
        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::MainHand),
            Some(sword)
        );
        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::OffHand),
            None
        );
        assert_eq!(world.actor_data::<Inventory>().count(sword), 1);
        let rows = &lists.single(world).expect("inventory list").rows;
        assert_eq!(
            rows[0].0,
            InventoryRow::Equipped(sword, EquipmentSlot::MainHand)
        );
        assert_eq!(rows[1], (first_key, first));
        assert_eq!(
            world.resource::<InventoryUiState>().selected,
            Some(first_key)
        );
        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(first, window, camera)
        });
        world.flush();
        app.update();

        let world = app.world();
        let equipment = world.actor_data::<Equipment>();
        assert_eq!(equipment.get(EquipmentSlot::MainHand), Some(sword));
        assert_eq!(equipment.get(EquipmentSlot::OffHand), Some(sword));
        assert_eq!(world.actor_data::<Inventory>().count(sword), 0);
        assert!(
            lists
                .single(world)
                .expect("inventory list")
                .rows
                .iter()
                .map(|&(row, _)| row)
                .eq([
                    InventoryRow::Equipped(sword, EquipmentSlot::MainHand),
                    InventoryRow::Equipped(sword, EquipmentSlot::OffHand),
                ])
        );

        let main_hand = lists
            .single(world)
            .expect("inventory list")
            .rows
            .iter()
            .find_map(|&(row, entity)| {
                (row == InventoryRow::Equipped(sword, EquipmentSlot::MainHand)).then_some(entity)
            })
            .expect("main-hand row");
        let world = app.world_mut();
        world.trigger(PointerClick {
            count: 2,
            ..pointer_click(main_hand, window, camera)
        });
        world.flush();
        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::MainHand),
            None
        );
        assert_eq!(
            world.actor_data::<Equipment>().get(EquipmentSlot::OffHand),
            Some(sword)
        );
        assert_eq!(world.actor_data::<Inventory>().count(sword), 1);
    }

    #[test]
    fn equipment_picker_equips_the_selected_pistol_and_keeps_its_chamber_on_unequip() {
        use crate::{GameState, equipment::EquipmentPlugin, interaction::pointer_click};
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.insert_resource(test_items().clone());
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            EquipmentPlugin,
            InventoryUiPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<InventoryNotice>()
        .init_resource::<Keybinds>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<KeyboardInput>();
        let world = app.world_mut();
        world.spawn((
            Player::default(),
            AttributeRanks::default().with_rank(AttributeId::Strength, 10),
        ));
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Equipment);
        world.insert_resource(menu);
        let mut bag = Inventory::default();
        let item = ItemKind::ScatterPistol;
        let slot = EquipmentSlot::MainHand;
        assert!(bag.deposit(item, 2, 1, test_items()));
        assert!(bag.add(ItemKind::FieldArmor, 1, test_items()));
        let loaded = bag
            .entries_of(item)
            .find(|entry| entry.loaded())
            .expect("loaded pistol")
            .key;
        let empty = bag
            .entries_of(item)
            .find(|entry| !entry.loaded())
            .expect("empty pistol")
            .key;
        world.set_player_data(bag);

        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world
            .commands()
            .spawn_empty()
            .with_children(spawn_equipment);
        world.flush();
        app.update();

        let world = app.world_mut();
        let mut actions = world.query::<(Entity, &InventoryAction)>();
        let open_picker = actions
            .iter(world)
            .find_map(|(entity, &action)| {
                (action == InventoryAction::ToggleSlot(slot)).then_some(entity)
            })
            .expect("main-hand picker button");
        world.trigger(pointer_click(open_picker, window, camera));
        world.flush();
        app.update();
        let world = app.world_mut();
        assert_eq!(
            world.resource::<InventoryUiState>().equip_slot,
            Some(PickerSlot::Gear(slot))
        );

        let candidates: Vec<_> = actions
            .iter(world)
            .filter_map(|(entity, &action)| {
                if let InventoryAction::EquipFromSlot(candidate, kind, key) = action {
                    assert_eq!((candidate, kind), (slot, item));
                    Some((key, entity))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(candidates.len(), 2);
        let empty_button = candidates
            .iter()
            .find(|(key, _)| *key == empty)
            .expect("empty pistol candidate")
            .1;
        world.trigger(pointer_click(empty_button, window, camera));
        world.flush();
        assert_eq!(world.actor_data::<Equipment>().get(slot), Some(item));
        assert!(!world.actor_data::<Equipment>().is_loaded(slot));
        assert!(world.actor_data::<Inventory>().entry(empty).is_none());
        assert!(
            world
                .actor_data::<Inventory>()
                .entry(loaded)
                .expect("untouched pistol")
                .loaded()
        );
        assert_eq!(world.resource::<InventoryUiState>().equip_slot, None);
        world.trigger(pointer_click(open_picker, window, camera));
        world.flush();
        let bag = world.actor_data::<Inventory>();
        assert_eq!(bag.count(item), 2);
        assert_eq!(bag.loaded_count(item), 1);
        assert!(bag.entry(loaded).expect("same loaded pistol").loaded());
        assert!(
            bag.entry(empty).is_none(),
            "unequipping creates a new bag key"
        );
    }

    #[test]
    fn drop_prompt_limits_gear_to_one_and_validates_stack_quantities() {
        let mut inventory = Inventory::default();
        assert!(inventory.add(ItemKind::FieldArmor, 2, test_items()));
        assert!(inventory.add(ItemKind::Battery, 2, test_items()));
        assert!(inventory.add(ItemKind::BeaconCore, 1, test_items()));
        let mut ui = InventoryUiState {
            selected: Some(bag_row(&inventory, ItemKind::FieldArmor)),
            ..default()
        };
        ui.open_drop(&inventory);
        assert!(ui.drop_is_open());
        assert!(!ui.uses_quantity_picker(&inventory));
        assert!(!ui.editing);
        ui.step(&inventory, 1);
        assert_eq!(ui.amount(&inventory), Some(1));
        assert!(ui.cancel_drop());

        ui.selected = Some(bag_row(&inventory, ItemKind::Battery));
        ui.open_drop(&inventory);
        assert!(ui.uses_quantity_picker(&inventory));
        for text in ["", "0", "3", "-1", "1.5", "4294967296"] {
            ui.quantity = text.into();
            assert_eq!(ui.amount(&inventory), None);
        }
        ui.quantity = "1".into();
        ui.step(&inventory, 1);
        assert_eq!(ui.amount(&inventory), Some(2));
        assert!(ui.cancel_drop());

        for row in [
            InventoryRow::Equipped(ItemKind::FieldArmor, EquipmentSlot::Body),
            bag_row(&inventory, ItemKind::BeaconCore),
        ] {
            ui.selected = Some(row);
            ui.open_drop(&inventory);
            assert!(!ui.drop_is_open());
            assert_eq!(ui.amount(&inventory), None);
        }
    }

    #[test]
    fn menu_action_key_confirms_the_drop_unless_it_would_type_a_quantity_digit() {
        use crate::controls::{Binding, KeybindSlot};

        fn key_event(key_code: KeyCode, text: Option<&str>) -> KeyboardInput {
            KeyboardInput {
                key_code,
                logical_key: Key::Character(text.unwrap_or_default().into()),
                state: ButtonState::Pressed,
                text: text.map(Into::into),
                repeat: false,
                window: Entity::PLACEHOLDER,
            }
        }

        let bindings = Keybinds::default();
        // The default secondary confirms the drop while editing.
        assert!(menu_action_confirms_drop(
            &bindings,
            &key_event(KeyCode::Enter, None),
            true
        ));
        // A letter is not a quantity digit, so the primary confirms too.
        assert!(menu_action_confirms_drop(
            &bindings,
            &key_event(KeyCode::KeyE, Some("e")),
            true
        ));

        let mut bindings = Keybinds::default();
        bindings
            .assign(
                Control::MenuAction,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::Digit2),
            )
            .expect("Digit2 is available in the Menu category");
        // A bound digit types into the quantity while editing...
        assert!(!menu_action_confirms_drop(
            &bindings,
            &key_event(KeyCode::Digit2, Some("2")),
            true
        ));
        // ...but confirms when the quantity is not being edited.
        assert!(menu_action_confirms_drop(
            &bindings,
            &key_event(KeyCode::Digit2, Some("2")),
            false
        ));
        let mut repeated = key_event(KeyCode::Enter, None);
        repeated.repeat = true;
        assert!(!menu_action_confirms_drop(&bindings, &repeated, true));
    }

    #[test]
    fn label_refresh_decision_matches_each_labels_inputs() {
        let row = InventoryRow::Equipped(ItemKind::FieldArmor, EquipmentSlot::Body);
        let labels = [
            PanelText::ItemQuantity(row),
            PanelText::ItemWeight(row),
            PanelText::BagChamber(InventoryKey(1)),
            PanelText::GearCandidate(ItemKind::FieldArmor, InventoryKey(1)),
            PanelText::ConsumableCandidate(ItemKind::Battery),
            PanelText::Slot(EquipmentSlot::Body),
            PanelText::SlotAction(EquipmentSlot::Body),
            PanelText::Defense,
            PanelText::Consumable,
            PanelText::Load,
            PanelText::Detail,
            PanelText::Amount,
            PanelText::DropLabel,
            PanelText::ActionsLabel,
            PanelText::DropTitle,
            PanelText::Notice(MenuTab::Inventory),
        ];
        let assert_refreshes = |changes: LabelChanges, expected: fn(&PanelText) -> bool| {
            for (index, label) in labels.iter().enumerate() {
                assert_eq!(
                    changes.needs_refresh(label, false),
                    expected(label),
                    "label at index {index}"
                );
            }
        };

        // Moving the selection alone refreshes only the labels that
        // read the selection or quantity, plus the notice that can
        // describe an invalid drop quantity.
        assert_refreshes(
            LabelChanges {
                ui: true,
                ..default()
            },
            |label| {
                matches!(
                    label,
                    PanelText::Detail
                        | PanelText::Amount
                        | PanelText::DropTitle
                        | PanelText::Notice(_)
                )
            },
        );
        assert_refreshes(
            LabelChanges {
                inventory: true,
                ..default()
            },
            |label| {
                matches!(
                    label,
                    PanelText::ItemQuantity(_)
                        | PanelText::ItemWeight(_)
                        | PanelText::BagChamber(_)
                        | PanelText::GearCandidate(..)
                        | PanelText::ConsumableCandidate(_)
                        | PanelText::Consumable
                        | PanelText::Load
                        | PanelText::DropTitle
                        | PanelText::Notice(_)
                )
            },
        );
        assert_refreshes(
            LabelChanges {
                equipment: true,
                ..default()
            },
            |label| {
                matches!(
                    label,
                    PanelText::Slot(_)
                        | PanelText::SlotAction(_)
                        | PanelText::Defense
                        | PanelText::Load
                )
            },
        );
        assert_refreshes(
            LabelChanges {
                consumable: true,
                ..default()
            },
            |label| matches!(label, PanelText::Consumable),
        );
        assert_refreshes(
            LabelChanges {
                carry_limits: true,
                ..default()
            },
            |label| matches!(label, PanelText::Load),
        );
        assert_refreshes(
            LabelChanges {
                bindings: true,
                ..default()
            },
            |label| matches!(label, PanelText::DropLabel | PanelText::ActionsLabel),
        );
        assert_refreshes(
            LabelChanges {
                menu: true,
                ..default()
            },
            |label| matches!(label, PanelText::Notice(_)),
        );
        assert_refreshes(
            LabelChanges {
                notice: true,
                ..default()
            },
            |label| matches!(label, PanelText::Notice(_)),
        );
        // The catalog counts wherever a formatter reads it, and
        // nowhere else.
        assert_refreshes(
            LabelChanges {
                items: true,
                ..default()
            },
            |label| {
                matches!(
                    label,
                    PanelText::ItemWeight(_)
                        | PanelText::GearCandidate(..)
                        | PanelText::ConsumableCandidate(_)
                        | PanelText::Slot(_)
                        | PanelText::Defense
                        | PanelText::Consumable
                        | PanelText::Load
                        | PanelText::Detail
                        | PanelText::DropTitle
                )
            },
        );
        assert_refreshes(default(), |_| false);
        for label in &labels {
            assert!(
                LabelChanges::default().needs_refresh(label, true),
                "a newly added label always initializes"
            );
        }
    }

    #[test]
    fn selection_only_refresh_updates_detail_without_reformatting_other_labels() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldArmor, 1, test_items()));
        assert!(bag.add(ItemKind::Battery, 2, test_items()));
        let armor = bag_row(&bag, ItemKind::FieldArmor);
        let battery = bag_row(&bag, ItemKind::Battery);

        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .insert_resource(InventoryUiState {
                selected: Some(armor),
                ..default()
            })
            .init_resource::<InventoryNotice>()
            .init_resource::<Keybinds>()
            .init_resource::<PlayerMenu>()
            .add_systems(Update, refresh_labels);
        let world = app.world_mut();
        world.spawn((Player::default(), bag));
        let detail = world.spawn((PanelText::Detail, Text::default())).id();
        let load = world.spawn((PanelText::Load, Text::default())).id();
        let quantity = world
            .spawn((PanelText::ItemQuantity(armor), Text::default()))
            .id();
        app.update();

        let world = app.world();
        let armor_detail = world.get::<Text>(detail).expect("detail label").0.clone();
        let load_text = world.get::<Text>(load).expect("load label").0.clone();
        let quantity_text = world
            .get::<Text>(quantity)
            .expect("quantity label")
            .0
            .clone();
        assert!(!armor_detail.is_empty());
        assert!(!load_text.is_empty());
        assert!(!quantity_text.is_empty());

        // Sentinels: a reformatted label would overwrite these,
        // so surviving sentinels prove the format was skipped.
        for entity in [detail, load, quantity] {
            *app.world_mut().get_mut::<Text>(entity).expect("label") = Text::new("stale");
        }
        app.world_mut().resource_mut::<InventoryUiState>().selected = Some(battery);
        app.update();

        let world = app.world();
        let updated_detail = world.get::<Text>(detail).expect("detail label").0.clone();
        assert_ne!(updated_detail, "stale", "Detail must reformat on selection");
        assert_ne!(
            updated_detail, armor_detail,
            "Detail must describe the newly selected item"
        );
        assert_eq!(
            world.get::<Text>(load).expect("load label").0,
            "stale",
            "selection alone must not reformat Load"
        );
        assert_eq!(
            world.get::<Text>(quantity).expect("quantity label").0,
            "stale",
            "selection alone must not reformat row quantities"
        );

        // A label created after the last run initializes on its
        // first refresh even though no input changed since.
        let fresh_load = app
            .world_mut()
            .spawn((PanelText::Load, Text::default()))
            .id();
        let fresh_quantity = app
            .world_mut()
            .spawn((PanelText::ItemQuantity(armor), Text::default()))
            .id();
        app.update();

        let world = app.world();
        assert_eq!(
            world.get::<Text>(fresh_load).expect("fresh load label").0,
            load_text
        );
        assert_eq!(
            world
                .get::<Text>(fresh_quantity)
                .expect("fresh quantity label")
                .0,
            quantity_text
        );
        assert_eq!(
            world.get::<Text>(load).expect("load label").0,
            "stale",
            "existing labels stay skipped without an input change"
        );
    }

    #[test]
    fn reopening_after_a_change_while_closed_refreshes_stale_labels() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Battery, 2, test_items()));
        let battery = bag_row(&bag, ItemKind::Battery);

        let mut app = App::new();
        app.insert_resource(test_items().clone())
            .insert_resource(InventoryUiState {
                selected: Some(battery),
                ..default()
            })
            .init_resource::<InventoryNotice>()
            .init_resource::<Keybinds>()
            .add_systems(
                Update,
                (
                    refresh_labels.run_if(inventory_panel_changed),
                    crate::ui::menu_ui::close,
                ),
            );
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        let world = app.world_mut();
        world.insert_resource(menu);
        world.spawn((Player::default(), bag));
        let load = world.spawn((PanelText::Load, Text::default())).id();
        let quantity = world
            .spawn((PanelText::ItemQuantity(battery), Text::default()))
            .id();
        app.update();

        let world = app.world();
        let stale_load = world.get::<Text>(load).expect("load label").0.clone();
        let stale_quantity = world
            .get::<Text>(quantity)
            .expect("quantity label")
            .0
            .clone();
        assert!(!stale_load.is_empty());
        assert!(!stale_quantity.is_empty());

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .shortcuts(false, false, false, false, false, false, false, true);
        app.update();
        assert!(!app.world().resource::<PlayerMenu>().is_open());

        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::Battery,
            1,
            test_items()
        ));
        app.update();
        assert_eq!(
            app.world().get::<Text>(quantity).expect("quantity label").0,
            stale_quantity,
            "the gate must keep labels stale while the menu is closed"
        );

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.update();

        let world = app.world();
        assert_eq!(
            world.get::<Text>(quantity).expect("quantity label").0,
            "3",
            "reopening must show the change made while closed"
        );
        assert_ne!(
            world.get::<Text>(load).expect("load label").0,
            stale_load,
            "reopening must recompute the load"
        );
    }
}
