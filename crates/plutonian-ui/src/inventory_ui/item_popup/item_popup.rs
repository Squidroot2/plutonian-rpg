use super::super::*;
use super::*;
use crate::{
    inventory_ui::InventoryInput,
    menu_ui::{self, BUTTON, DISABLED, SELECTED, column, set_display},
    text_style as font,
};
use bevy::{ecs::system::SystemParam, prelude::*};
use plutonian_game::{
    content::Items,
    controls::{Control, Keybinds},
    equipment::{Equipment, UnequipRequest},
    food::{EatFood, Meal},
    inventory::format_weight_kg,
    inventory::{
        EquippedConsumable, Inventory, InventoryNotice, ItemKind, ReadManual, SelectConsumable,
    },
    lantern::{LanternState, RestoreLantern},
    player::{Player, PlayerRead},
    player_menu::{MenuTab, PlayerMenu},
    powers::KnownPowers,
    ranged::{ChamberAction, ChamberTarget, HandleChamber, RangedCycle},
};
use strum::VariantArray;

#[derive(Component)]
pub(crate) struct InventoryPanel;

#[derive(Clone, Copy)]
pub(crate) struct PopupSelection {
    row: InventoryRow,
    highlighted: Option<ItemAction>,
}

impl InventoryUiState {
    pub(crate) fn open_popup(&mut self) -> bool {
        if self.drop_is_open() || self.popup_is_open() || self.warning.is_some() {
            return false;
        }
        self.popup = self.selected.map(|row| PopupSelection {
            row,
            highlighted: None,
        });
        self.popup_is_open()
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
enum ItemAction {
    Equip,
    Unequip,
    Eat,
    Read,
    Restore,
    Load,
    Unload,
    Drop,
    Close,
}

impl ItemAction {
    fn label(self) -> &'static str {
        match self {
            Self::Equip => "Equip",
            Self::Unequip => "Unequip",
            Self::Eat => "Eat",
            Self::Read => "Read",
            Self::Restore => "Restore",
            Self::Load => "Load",
            Self::Unload => "Unload",
            Self::Drop => "Drop",
            Self::Close => "Close",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Availability {
    Hidden,
    Disabled,
    Enabled,
}

impl Availability {
    fn when(condition: bool) -> Self {
        if condition {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

#[derive(SystemParam)]
struct ActionContext<'w, 's> {
    items: Res<'w, Items>,
    inventory: PlayerRead<'w, 's, Inventory>,
    equipment: PlayerRead<'w, 's, Equipment>,
    consumable: PlayerRead<'w, 's, EquippedConsumable>,
    player: Query<
        'w,
        's,
        (
            &'static RangedCycle,
            &'static Meal,
            &'static KnownPowers,
            &'static LanternState,
        ),
        With<Player>,
    >,
}

impl ActionContext<'_, '_> {
    fn row(&self, row: InventoryRow) -> Option<RowActions<'_>> {
        if !row.present(&self.inventory, &self.equipment) {
            return None;
        }
        let chamber = chamber_target(row, &self.items);
        let loaded = match row {
            InventoryRow::Equipped(_, slot) => self.equipment.is_loaded(slot),
            InventoryRow::Bag(..) => row.bag_entry(&self.inventory)?.loaded(),
        };
        let (cycle, ate, knows, lantern) = self.player.single().map_or(
            (None, false, false, LanternState::default()),
            |(cycle, meal, learned, lantern)| {
                let knows = self.items[row.item()]
                    .taught_power()
                    .is_some_and(|power| learned.knows(power));
                (Some(cycle), meal.has_eaten(), knows, *lantern)
            },
        );
        let (busy, pending) = chamber_activity(chamber, cycle);
        Some(RowActions {
            row,
            items: &self.items,
            inventory: &self.inventory,
            chamber,
            loaded,
            busy,
            pending,
            ate,
            knows,
            lantern,
            consumable: self.consumable.kind(),
        })
    }
}

fn chamber_target(row: InventoryRow, items: &Items) -> Option<ChamberTarget> {
    items[row.item()].ranged()?;
    match row {
        InventoryRow::Equipped(item, slot) => Some(ChamberTarget::Equipped(item, slot)),
        InventoryRow::Bag(item, key) => Some(ChamberTarget::Bag { item, key }),
    }
}

fn chamber_activity(target: Option<ChamberTarget>, cycle: Option<&RangedCycle>) -> (bool, bool) {
    let (Some(target), Some(cycle)) = (target, cycle) else {
        return (false, false);
    };
    let busy = cycle.chamber_busy(target);
    let pending = match target {
        ChamberTarget::Bag { .. } => cycle.handling_bag_entry(target),
        ChamberTarget::Equipped(..) => busy,
    };
    (busy, pending)
}

struct RowActions<'a> {
    row: InventoryRow,
    items: &'a Items,
    inventory: &'a Inventory,
    chamber: Option<ChamberTarget>,
    loaded: bool,
    busy: bool,
    pending: bool,
    ate: bool,
    knows: bool,
    lantern: LanternState,
    consumable: Option<ItemKind>,
}

impl RowActions<'_> {
    fn availability(&self, action: ItemAction) -> Availability {
        let item = self.row.item();
        let in_bag = !matches!(self.row, InventoryRow::Equipped(..));
        match action {
            ItemAction::Equip if in_bag && self.items[item].consumable_effect().is_some() => {
                Availability::when(self.consumable != Some(item))
            }
            ItemAction::Equip if in_bag && self.items[item].gear().is_some() => {
                Availability::Enabled
            }
            ItemAction::Unequip if !in_bag || self.consumable == Some(item) => {
                Availability::Enabled
            }
            ItemAction::Eat if in_bag && self.items[item].food_effects().is_some() => {
                Availability::when(!self.ate)
            }
            ItemAction::Read if in_bag && self.items[item].taught_power().is_some() => {
                Availability::when(!self.knows)
            }
            ItemAction::Restore
                if in_bag && item == ItemKind::IlosLantern && !self.lantern.restored =>
            {
                Availability::when(self.inventory.count(ItemKind::Battery) > 0)
            }
            ItemAction::Drop if in_bag => {
                Availability::when(self.row.available_to_drop(self.items, self.inventory) > 0)
            }
            ItemAction::Load if self.chamber.is_some() => Availability::when(
                !self.loaded && !self.busy && self.inventory.count(ItemKind::MethanePouch) != 0,
            ),
            ItemAction::Unload if self.chamber.is_some() => {
                Availability::when(self.loaded && !self.busy)
            }
            ItemAction::Close => Availability::Enabled,
            _ => Availability::Hidden,
        }
    }

    fn enabled(&self, action: ItemAction) -> bool {
        self.availability(action) == Availability::Enabled
    }

    fn highlight(&self, previous: Option<ItemAction>, direction: isize) -> ItemAction {
        let enabled = || {
            ItemAction::VARIANTS
                .iter()
                .copied()
                .filter(|&action| self.enabled(action))
        };
        // A timed action can disable the highlighted button. Keep focus
        // there so repeated Interact presses don't activate another action.
        let current = previous
            .filter(|&action| self.availability(action) != Availability::Hidden)
            .or_else(|| enabled().next())
            .expect("Close is always enabled");
        if direction == 0 {
            return current;
        }
        let index = current.index();
        if direction < 0 {
            enabled()
                .rfind(|&candidate| candidate.index() < index)
                .or_else(|| enabled().next_back())
        } else {
            enabled()
                .find(|&candidate| candidate.index() > index)
                .or_else(|| enabled().next())
        }
        .expect("Close is always enabled")
    }
}

impl ItemAction {
    fn index(self) -> usize {
        Self::VARIANTS
            .iter()
            .position(|&action| action == self)
            .expect("every action has a position")
    }
}

#[derive(Event)]
struct Activate(ItemAction);

pub(crate) fn register(app: &mut App) {
    app.add_observer(activate)
        .add_systems(
            Update,
            keyboard
                .after(edit_quantity)
                .before(reconcile_selection)
                .run_if(resource_exists::<Items>),
        )
        .add_systems(
            Update,
            (
                sync_view.run_if(popup_view_changed),
                refresh.run_if(popup_content_changed),
                preview::rotate.run_if(any_with_component::<preview::Turntable>),
            )
                .chain()
                .after(reconcile_selection)
                .run_if(resource_exists::<Items>),
        )
        .add_systems(Last, cleanup.after(dismiss_prompt));
}

fn keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    menu: Res<PlayerMenu>,
    context: ActionContext,
    mut ui: ResMut<InventoryUiState>,
    mut notice: ResMut<InventoryNotice>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::Escape) {
        return;
    }
    let menu_action = bindings.just_pressed(Control::MenuAction, &keys);
    let Some(popup) = ui.popup else {
        if ui.accepts_input(&menu, InventoryInput::Page(MenuTab::Inventory))
            && menu_action
            && ui.open_popup()
        {
            notice.0.clear();
        }
        return;
    };
    if !ui.accepts_input(&menu, InventoryInput::Popup) {
        return;
    }
    let Some(actions) = context.row(popup.row) else {
        return;
    };
    let activate_pressed = menu_action;
    let direction = if activate_pressed {
        0
    } else {
        menu_ui::menu_direction(&bindings, &keys)
    };
    let highlighted = actions.highlight(popup.highlighted, direction);
    if popup.highlighted != Some(highlighted)
        && let Some(popup) = &mut ui.popup
    {
        popup.highlighted = Some(highlighted);
    }
    if activate_pressed {
        commands.trigger(Activate(highlighted));
    }
}

fn click_action(
    click: On<PointerClick>,
    actions: Query<&ItemAction>,
    menu: Res<PlayerMenu>,
    ui: Res<InventoryUiState>,
    mut commands: Commands,
) {
    if click.button == PointerButton::Primary
        && ui.accepts_input(&menu, InventoryInput::Popup)
        && let Ok(&action) = actions.get(click.entity)
    {
        commands.trigger(Activate(action));
    }
}

fn hover(
    event: On<PointerOver>,
    buttons: Query<&ItemAction>,
    menu: Res<PlayerMenu>,
    context: ActionContext,
    mut ui: ResMut<InventoryUiState>,
) {
    if ui.accepts_input(&menu, InventoryInput::Popup)
        && let Ok(&action) = buttons.get(event.entity)
        && let Some(popup) = ui.popup
        && popup.highlighted != Some(action)
        && context
            .row(popup.row)
            .is_some_and(|actions| actions.enabled(action))
        && let Some(popup) = &mut ui.popup
    {
        popup.highlighted = Some(action);
    }
}

fn activate(
    trigger: On<Activate>,
    menu: Res<PlayerMenu>,
    context: ActionContext,
    equip: EquipFeedback,
    mut ui: ResMut<InventoryUiState>,
    mut commands: Commands,
) {
    if !ui.accepts_input(&menu, InventoryInput::Popup) {
        return;
    }
    let Some(popup) = ui.popup else {
        return;
    };
    let Some(actions) = context
        .row(popup.row)
        .filter(|actions| actions.enabled(trigger.0))
    else {
        return;
    };
    if let Some(popup) = &mut ui.popup {
        popup.highlighted = Some(trigger.0);
    }
    match trigger.0 {
        ItemAction::Equip
            if context.items[popup.row.item()]
                .consumable_effect()
                .is_some() =>
        {
            commands.trigger(SelectConsumable(Some(popup.row.item())));
        }
        ItemAction::Equip => {
            if let InventoryRow::Bag(item, key) = popup.row {
                equip.quick(&context.items, item, key, &mut ui, &mut commands);
            }
        }
        ItemAction::Unequip => match popup.row {
            InventoryRow::Equipped(_, slot) => commands.trigger(UnequipRequest(slot)),
            InventoryRow::Bag(..) => commands.trigger(SelectConsumable(None)),
        },
        ItemAction::Eat => {
            if let InventoryRow::Bag(_, key) = popup.row {
                commands.trigger(EatFood(key));
            }
        }
        ItemAction::Read => {
            if let InventoryRow::Bag(_, key) = popup.row {
                commands.trigger(ReadManual(key));
            }
        }
        ItemAction::Restore => {
            commands.trigger(RestoreLantern);
        }
        ItemAction::Drop => {
            ui.close_popup();
            ui.open_drop(&context.items, &context.inventory);
        }
        ItemAction::Load | ItemAction::Unload => {
            if let Some(target) = actions.chamber {
                let action = if trigger.0 == ItemAction::Load {
                    ChamberAction::Load
                } else {
                    ChamberAction::Unload
                };
                commands.trigger(HandleChamber { target, action });
            }
        }
        ItemAction::Close => {
            ui.close_popup();
        }
    }
}

#[derive(Component)]
struct PopupView {
    row: InventoryRow,
    scene: Option<Entity>,
}

#[derive(Component)]
enum Detail {
    Weight,
    Chamber,
    Notice,
}

fn popup_view_changed(
    ui: Res<InventoryUiState>,
    menu: Res<PlayerMenu>,
    views: Query<&PopupView>,
) -> bool {
    let desired = ui.popup.filter(|_| menu.accepts(MenuTab::Inventory));
    desired.map(|popup| popup.row) != views.single().ok().map(|view| view.row)
}

fn sync_view(
    mut commands: Commands,
    menu: Res<PlayerMenu>,
    ui: Res<InventoryUiState>,
    panels: Query<Entity, With<InventoryPanel>>,
    views: Query<(Entity, &PopupView)>,
    items: Res<Items>,
    mut preview: preview::PreviewAssets,
) {
    let popup = ui.popup.filter(|_| menu.accepts(MenuTab::Inventory));
    if let Ok((entity, view)) = views.single() {
        despawn(&mut commands, entity, view);
    }
    if let (Some(popup), Ok(panel)) = (popup, panels.single()) {
        let (image, scene) = preview.spawn(&mut commands, &items, popup.row.item());
        commands.entity(panel).with_children(|panel| {
            spawn_view(
                panel,
                &items,
                PopupView {
                    row: popup.row,
                    scene,
                },
                image,
            );
        });
    }
}

fn cleanup(
    mut commands: Commands,
    menu: Res<PlayerMenu>,
    ui: Res<InventoryUiState>,
    views: Query<(Entity, &PopupView)>,
) {
    if (!menu.accepts(MenuTab::Inventory) || ui.popup.is_none())
        && let Ok((entity, view)) = views.single()
    {
        despawn(&mut commands, entity, view);
    }
}

fn despawn(commands: &mut Commands, entity: Entity, view: &PopupView) {
    commands.entity(entity).despawn();
    if let Some(scene) = view.scene {
        commands.entity(scene).despawn();
    }
}

fn spawn_view(
    panel: &mut ChildSpawnerCommands,
    items: &Items,
    view: PopupView,
    image: Option<Handle<Image>>,
) {
    let item = &items[view.row.item()];
    panel
        .spawn((view, menu_ui::modal_overlay()))
        .insert(GlobalZIndex(49))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        width: percent(94),
                        max_width: px(500),
                        padding: UiRect::all(px(16)),
                        ..column()
                    },
                    BackgroundColor(menu_ui::PANEL),
                ))
                .with_children(|card| {
                    card.spawn((Text::new(item.name()), font(22.0), Pickable::IGNORE));
                    card.spawn(Node {
                        column_gap: px(16),
                        ..default()
                    })
                    .with_children(|body| {
                        body.spawn(Node {
                            flex_grow: 1.0,
                            min_width: px(0),
                            ..column()
                        })
                        .with_children(|details| {
                            if let Some(image) = image {
                                details.spawn((
                                    ImageNode::new(image),
                                    Node {
                                        width: px(preview::DISPLAY_SIZE_PX),
                                        height: px(preview::DISPLAY_SIZE_PX),
                                        max_width: percent(100),
                                        ..default()
                                    },
                                    Pickable::IGNORE,
                                ));
                            }
                            details.spawn((
                                Detail::Weight,
                                Text::default(),
                                font(15.0),
                                Pickable::IGNORE,
                            ));
                            if let Some(value) = value_label(item.base_value()) {
                                details.spawn((Text::new(value), font(15.0), Pickable::IGNORE));
                            }
                            details.spawn((
                                Text::new(item.description()),
                                font(15.0),
                                Pickable::IGNORE,
                            ));
                        });
                        body.spawn(Node {
                            min_width: px(114),
                            ..column()
                        })
                        .with_children(|actions| {
                            for &action in ItemAction::VARIANTS {
                                actions
                                    .spawn((action, menu_ui::button(), BorderColor::default()))
                                    .observe(click_action)
                                    .observe(hover)
                                    .with_child((
                                        Text::new(action.label()),
                                        font(16.0),
                                        Pickable::IGNORE,
                                    ));
                            }
                        });
                    });
                    card.spawn((
                        Detail::Chamber,
                        Text::default(),
                        font(15.0),
                        Pickable::IGNORE,
                    ));
                    card.spawn((
                        Detail::Notice,
                        Text::default(),
                        font(15.0),
                        Pickable::IGNORE,
                    ));
                });
        });
}

fn value_label(value: Option<u32>) -> Option<String> {
    value.map(|value| format!("{value} scrip"))
}

fn weight_label(unit_hg: u64, total_hg: u64, quantity: u32) -> String {
    let each = format_weight_kg(unit_hg);
    if quantity > 1 {
        format!("{each} kg each / {} kg total", format_weight_kg(total_hg))
    } else {
        format!("{each} kg each")
    }
}

fn popup_content_changed(
    ui: Res<InventoryUiState>,
    items: Option<Res<Items>>,
    notice: Res<InventoryNotice>,
    views: Query<Ref<PopupView>>,
    player: Query<
        (
            Ref<Inventory>,
            Ref<Equipment>,
            &RangedCycle,
            Ref<Meal>,
            Ref<KnownPowers>,
            Ref<EquippedConsumable>,
            Ref<LanternState>,
        ),
        With<Player>,
    >,
    mut previous_activity: Local<Option<(bool, bool)>>,
) -> bool {
    let (
        Some(popup),
        Some(items),
        Ok(view),
        Ok((inventory, equipment, cycle, meal, known, consumable, lantern)),
    ) = (ui.popup, items, views.single(), player.single())
    else {
        return false;
    };
    // The timer ticks every frame, but the popup only displays whether handling is active.
    let activity = chamber_activity(chamber_target(popup.row, &items), Some(cycle));
    let activity_changed = previous_activity.replace(activity) != Some(activity);
    view.is_added()
        || ui.is_changed()
        || items.is_changed()
        || inventory.is_changed()
        || equipment.is_changed()
        || notice.is_changed()
        || meal.is_changed()
        || known.is_changed()
        || consumable.is_changed()
        || lantern.is_changed()
        || activity_changed
}

fn refresh(
    ui: Res<InventoryUiState>,
    context: ActionContext,
    notice: Res<InventoryNotice>,
    mut buttons: Query<(
        &ItemAction,
        &mut Node,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut labels: Query<(&Detail, &mut Text, &mut Node), Without<ItemAction>>,
) {
    let Some(popup) = ui.popup else {
        return;
    };
    let Some(actions) = context.row(popup.row) else {
        return;
    };
    let highlighted = actions.highlight(popup.highlighted, 0);
    for (&action, mut node, mut background, mut border) in &mut buttons {
        let availability = actions.availability(action);
        set_display(&mut node, availability != Availability::Hidden);
        let width = UiRect::all(px(1));
        if node.border != width {
            node.border = width;
        }
        border.set_if_neq(BorderColor::all(if action == highlighted {
            menu_ui::MENU_SELECTED_BORDER
        } else {
            Color::NONE
        }));
        background.set_if_neq(BackgroundColor(match availability {
            Availability::Disabled => DISABLED,
            _ if action == highlighted => SELECTED,
            _ => BUTTON,
        }));
    }
    let item = &context.items[popup.row.item()];
    let quantity = popup.row.quantity(&context.inventory);
    for (detail, mut text, mut node) in &mut labels {
        let label = match detail {
            Detail::Weight => {
                weight_label(item.weight_hg(), item.stack_weight_hg(quantity), quantity)
            }
            Detail::Chamber if actions.pending => "Handling ammunition…".into(),
            Detail::Chamber if actions.chamber.is_some() => chamber_label(actions.loaded).into(),
            Detail::Chamber => String::new(),
            Detail::Notice
                if notice.0.is_empty() && actions.ate && item.food_effects().is_some() =>
            {
                "You've already eaten today.".into()
            }
            Detail::Notice if notice.0.is_empty() && actions.knows => {
                "You already know this Power.".into()
            }
            Detail::Notice => notice.0.clone(),
        };
        set_display(&mut node, !label.is_empty());
        text.set_if_neq(Text::new(label));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::{input::mouse::AccumulatedMouseScroll, state::app::StatesPlugin};
    use plutonian_game::controls::{Binding, KeybindSlot};
    use plutonian_game::equipment::EquipmentSlot;
    use plutonian_game::inventory::{DropRequest, InventoryKey};
    use plutonian_game::player::PlayerWorldExt as _;
    use plutonian_game::{GameState, content::test_items, interaction::pointer_click};
    use std::collections::BTreeMap;

    #[derive(Resource, Default)]
    struct AppliedDropRequests(Vec<(InventoryKey, u32)>);

    fn apply_test_drop(
        request: On<DropRequest>,
        mut inventories: Query<&mut Inventory, With<Player>>,
        mut applied: ResMut<AppliedDropRequests>,
    ) {
        let Ok(mut inventory) = inventories.single_mut() else {
            return;
        };
        let Some(item) = inventory.entry(request.key).map(|entry| entry.item) else {
            return;
        };
        if inventory.remove(item, request.quantity) {
            applied.0.push((request.key, request.quantity));
        }
    }

    fn app(bag: Inventory, equipment: Equipment) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            menu_ui::PlayerMenuPlugin,
            InventoryUiPlugin,
            plutonian_game::equipment::EquipmentPlugin,
        ))
        .add_observer(plutonian_game::inventory::select_consumable)
        .insert_state(GameState::Playing)
        .insert_resource(test_items().clone())
        .init_resource::<Keybinds>()
        .init_resource::<InventoryNotice>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<AccumulatedMouseScroll>()
        .add_message::<KeyboardInput>();
        app.world_mut().spawn((Player::default(), bag, equipment));
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.update();
        app.update();
        app
    }

    fn click<T: Component + PartialEq>(app: &mut App, action: T) {
        let world = app.world_mut();
        let target = world
            .query::<(Entity, &T)>()
            .iter(world)
            .find(|(_, kind)| **kind == action)
            .expect("the action button exists")
            .0;
        world.trigger(pointer_click(target));
        app.update();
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

    fn tap_text(app: &mut App, key_code: KeyCode, text: Option<&str>) {
        let logical_key = if key_code == KeyCode::Enter {
            Key::Enter
        } else {
            Key::Character(text.unwrap_or_default().into())
        };
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key_code);
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key,
            state: bevy::input::ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn popup_texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let view = world
            .query_filtered::<Entity, With<PopupView>>()
            .single(world)
            .expect("one popup");
        let mut children = world.query::<&Children>();
        children
            .query(world)
            .iter_descendants(view)
            .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
            .collect()
    }

    fn shown_actions(app: &mut App) -> Vec<(ItemAction, bool)> {
        let world = app.world_mut();
        let mut actions: Vec<_> = world
            .query::<(&ItemAction, &Node, &BackgroundColor)>()
            .iter(world)
            .filter(|(_, node, _)| node.display != Display::None)
            .map(|(&action, _, color)| (action, color.0 != DISABLED))
            .collect();
        actions.sort_by_key(|&(action, _)| action.index());
        actions
    }

    #[test]
    fn both_menus_select_and_clear_the_same_consumable_without_moving_items() {
        let potion = ItemKind::HealingPotion;
        let mut bag = Inventory::default();
        assert!(bag.add(potion, 2, test_items()));
        assert!(bag.add(ItemKind::Scrap, 1, test_items()));
        let key = bag.entries_of(potion).next().expect("potion stack").key;
        let mut app = app(bag, Equipment::default());
        let equipped = |app: &App| app.world().actor_data::<EquippedConsumable>().kind();
        let count = |app: &App| app.world().actor_data::<Inventory>().count(potion);

        click(
            &mut app,
            InventoryAction::Select(InventoryRow::Bag(potion, key)),
        );
        click(&mut app, InventoryAction::Actions);
        click(&mut app, ItemAction::Equip);
        assert_eq!(equipped(&app), Some(potion));
        assert_eq!(count(&app), 2);
        assert!(shown_actions(&mut app).contains(&(ItemAction::Equip, false)));
        click(&mut app, ItemAction::Unequip);
        assert_eq!(equipped(&app), None);
        click(&mut app, ItemAction::Close);

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        app.update();
        click(&mut app, InventoryAction::ToggleConsumablePicker);
        click(&mut app, InventoryAction::SelectConsumable(Some(potion)));
        assert_eq!(equipped(&app), Some(potion));
        assert_eq!(count(&app), 2);
        for invalid in [
            ItemKind::Scrap,
            ItemKind::parse("unheld_consumable").expect("valid ID"),
        ] {
            app.world_mut().trigger(SelectConsumable(Some(invalid)));
            assert_eq!(equipped(&app), Some(potion));
        }

        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(potion, 2)
        );
        app.update();
        assert_eq!(equipped(&app), Some(potion));
        assert_eq!(count(&app), 0);
        let world = app.world_mut();
        assert!(
            world
                .query::<(&PanelText, &Text)>()
                .iter(world)
                .any(|(kind, text)| {
                    matches!(kind, PanelText::Consumable) && text.0.ends_with("×0")
                })
        );
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(potion, 1, test_items())
        );
        app.update();
        assert_eq!(equipped(&app), Some(potion));
        assert_eq!(count(&app), 1);
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(potion, 1)
        );
        click(&mut app, InventoryAction::ToggleConsumablePicker);
        click(&mut app, InventoryAction::SelectConsumable(None));
        assert_eq!(equipped(&app), None);
        app.world_mut().trigger(SelectConsumable(Some(potion)));
        assert_eq!(equipped(&app), None);
    }

    #[test]
    fn details_and_actions_follow_the_selected_item_and_row_kind() {
        use ItemAction as A;
        use ItemKind as I;
        let mut bag = Inventory::default();
        for (item, quantity) in [
            (I::Scrap, 3),
            (I::WormMeat, 1),
            (I::HealManual, 2),
            (I::FieldSpear, 1),
            (I::ScatterPistol, 1),
            (I::BeaconCore, 1),
        ] {
            assert!(bag.add(item, quantity, test_items()));
        }
        let mut gear = Equipment::default();
        gear.slots.insert(EquipmentSlot::MainHand, I::MethaneMusket);
        gear.set_loaded(EquipmentSlot::MainHand, true);
        let mut app = app(bag, gear);
        let bag_rows: BTreeMap<_, _> = app
            .world_mut()
            .query::<&InventoryAction>()
            .iter(app.world())
            .filter_map(|action| match action {
                InventoryAction::Select(row @ InventoryRow::Bag(item, _)) => Some((*item, *row)),
                _ => None,
            })
            .collect();
        for (row, expected) in [
            (
                bag_rows[&I::Scrap],
                &[(A::Drop, true), (A::Close, true)][..],
            ),
            (
                bag_rows[&I::WormMeat],
                &[(A::Eat, true), (A::Drop, true), (A::Close, true)],
            ),
            (
                bag_rows[&I::HealManual],
                &[(A::Read, true), (A::Drop, true), (A::Close, true)],
            ),
            (
                bag_rows[&I::FieldSpear],
                &[(A::Equip, true), (A::Drop, true), (A::Close, true)],
            ),
            (
                bag_rows[&I::ScatterPistol],
                &[
                    (A::Equip, true),
                    (A::Load, false),
                    (A::Unload, false),
                    (A::Drop, true),
                    (A::Close, true),
                ],
            ),
            (
                InventoryRow::Equipped(I::MethaneMusket, EquipmentSlot::MainHand),
                &[
                    (A::Unequip, true),
                    (A::Load, false),
                    (A::Unload, true),
                    (A::Close, true),
                ],
            ),
            (
                bag_rows[&I::BeaconCore],
                &[(A::Drop, false), (A::Close, true)],
            ),
        ] {
            click(&mut app, InventoryAction::Select(row));
            click(&mut app, InventoryAction::Actions);
            assert!(popup_texts(&mut app).contains(&test_items()[row.item()].name().into()));
            assert_eq!(shown_actions(&mut app), expected);
            click(&mut app, A::Close);
            assert!(!app.world().resource::<InventoryUiState>().popup_is_open());
        }
    }

    #[test]
    fn keyboard_navigation_stays_in_the_popup_and_drop_opens_the_quantity_prompt() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::WormMeat, 5, test_items()));
        assert!(bag.add(ItemKind::Battery, 2, test_items()));
        let key = bag
            .entries_of(ItemKind::WormMeat)
            .next()
            .expect("Worm Meat stack")
            .key;
        let row = bag_row(&bag, ItemKind::WormMeat);
        let covered_row = bag_row(&bag, ItemKind::Battery);
        let mut app = app(bag, Equipment::default());
        app.insert_resource(AppliedDropRequests::default())
            .add_observer(apply_test_drop);
        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::MenuAction,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::Digit3),
            )
            .expect("Digit3 is available in the Menu category");
        click(&mut app, InventoryAction::Select(row));

        // A rebound Menu Action opens the popup, without activating its first action.
        tap_text(&mut app, KeyCode::Digit3, Some("3"));
        let ui = app.world().resource::<InventoryUiState>();
        assert_eq!(ui.selected, Some(row));
        assert!(ui.popup_is_open() && !ui.drop_is_open());

        // Covered rows and footer controls cannot change the selection or open another layer.
        click(&mut app, InventoryAction::Select(covered_row));
        click(&mut app, InventoryAction::Drop);
        let ui = app.world().resource::<InventoryUiState>();
        assert_eq!(ui.selected, Some(row));
        assert!(ui.popup_is_open() && !ui.drop_is_open());

        // Worm Meat focuses Eat first; move focus to Drop and activate it.
        tap(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world()
                .resource::<InventoryUiState>()
                .popup
                .expect("popup remains open")
                .highlighted,
            Some(ItemAction::Drop)
        );
        tap_text(&mut app, KeyCode::Digit3, Some("3"));
        let ui = app.world().resource::<InventoryUiState>();
        assert!(ui.drop_is_open() && !ui.popup_is_open());
        assert_eq!(ui.quantity, "1");
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            5
        );

        // Covered rows and footer actions are ignored while quantity owns input.
        click(&mut app, InventoryAction::Select(covered_row));
        click(&mut app, InventoryAction::Actions);
        let ui = app.world().resource::<InventoryUiState>();
        assert_eq!(ui.selected, Some(row));
        assert!(ui.drop_is_open() && !ui.popup_is_open());

        // Cancel and reopen starts a fresh edit instead of reusing typed text.
        click(&mut app, InventoryAction::Quantity);
        tap_text(&mut app, KeyCode::Digit3, Some("3"));
        assert_eq!(app.world().resource::<InventoryUiState>().quantity, "3");
        click(&mut app, InventoryAction::CancelDrop);
        click(&mut app, InventoryAction::Drop);
        let ui = app.world().resource::<InventoryUiState>();
        assert!(ui.drop_is_open() && !ui.popup_is_open());
        assert_eq!(ui.quantity, "1");

        // Menu Action's digit binding enters a quantity; Enter confirms it once.
        tap_text(&mut app, KeyCode::Digit3, Some("3"));
        assert_eq!(app.world().resource::<InventoryUiState>().quantity, "3");
        tap_text(&mut app, KeyCode::Enter, None);
        let world = app.world();
        assert_eq!(world.actor_data::<Inventory>().count(ItemKind::WormMeat), 2);
        assert_eq!(
            world.resource::<AppliedDropRequests>().0,
            vec![(key, 3)],
            "the selected stack should be dropped once with the edited quantity"
        );
        assert!(!world.resource::<InventoryUiState>().drop_is_open());
        assert!(!world.resource::<InventoryUiState>().popup_is_open());
    }

    #[test]
    fn rebound_menu_action_opens_and_activates_without_using_gameplay_interact() {
        use plutonian_game::controls::{Binding, KeybindSlot};

        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Scrap, 1, test_items()));
        let mut app = app(bag, Equipment::default());
        {
            let mut bindings = app.world_mut().resource_mut::<Keybinds>();
            bindings
                .assign(
                    Control::MenuAction,
                    KeybindSlot::Primary,
                    Binding::Key(KeyCode::KeyF),
                )
                .expect("F is available in the Menu category");
        }
        tap(&mut app, KeyCode::KeyE);
        assert!(!app.world().resource::<InventoryUiState>().popup_is_open());
        tap(&mut app, KeyCode::KeyF);
        assert!(app.world().resource::<InventoryUiState>().popup_is_open());
        tap(&mut app, KeyCode::KeyE);
        let ui = app.world().resource::<InventoryUiState>();
        assert!(ui.popup_is_open() && !ui.drop_is_open());
        tap(&mut app, KeyCode::KeyF);
        assert!(app.world().resource::<InventoryUiState>().drop_is_open());
    }

    #[test]
    fn popup_tracks_the_weapon_through_identity_chamber_and_equip_changes() {
        use plutonian_game::{ranged::RangedPhase, weapon::Hand};

        // Identity: the popup follows the chosen pistol after its neighbor leaves.
        let item = ItemKind::ScatterPistol;
        let mut bag = Inventory::default();
        assert!(bag.deposit(item, 3, 1, test_items()));
        let other = bag.entries_of(item).next().expect("loaded neighbor").key;
        let key = bag
            .entries_of(item)
            .last()
            .expect("selected empty pistol")
            .key;
        let row = InventoryRow::Bag(item, key);
        let mut app = app(bag, Equipment::default());
        click(&mut app, InventoryAction::Select(row));
        click(&mut app, InventoryAction::Actions);
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .take_entry(other, 1)
                .is_some()
        );
        for load in [true, false] {
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .set_loaded(key, load, test_items());
            app.update();
            let ui = app.world().resource::<InventoryUiState>();
            assert_eq!(ui.selected, Some(row));
            assert!(ui.popup_is_open());
            assert!(popup_texts(&mut app).contains(&if load {
                "Loaded".into()
            } else {
                "Empty".into()
            }));
        }

        // Chamber handling: the popup refreshes without an inventory write.
        let item = ItemKind::MethaneMusket;
        let mut equipment = Equipment::default();
        equipment.slots.insert(EquipmentSlot::MainHand, item);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 1, test_items()));
        let mut app = self::app(bag, equipment);
        click(
            &mut app,
            InventoryAction::Select(InventoryRow::Equipped(item, EquipmentSlot::MainHand)),
        );
        click(&mut app, InventoryAction::Actions);
        app.update();
        assert!(popup_texts(&mut app).contains(&"Empty".into()));
        for (phase, label, can_load) in [
            (
                RangedPhase::Reloading { item, elapsed: 0.0 },
                "Handling ammunition…",
                false,
            ),
            (RangedPhase::Idle, "Empty", true),
        ] {
            app.world_mut()
                .actor_data_mut::<RangedCycle>()
                .set_phase_for_test(Hand::Main, phase);
            app.update();
            assert!(popup_texts(&mut app).iter().any(|text| text == label));
            assert!(shown_actions(&mut app).contains(&(ItemAction::Load, can_load)));
        }

        // Equip: the selected empty copy equips and closes even when a
        // loaded copy remains in the bag.
        let item = ItemKind::ScatterPistol;
        let mut bag = Inventory::default();
        assert!(bag.deposit(item, 2, 1, test_items()));
        let key = bag
            .entries_of(item)
            .find(|entry| !entry.loaded())
            .expect("empty pistol")
            .key;
        let mut app = self::app(bag, Equipment::default());
        click(
            &mut app,
            InventoryAction::Select(InventoryRow::Bag(item, key)),
        );
        click(&mut app, InventoryAction::Actions);
        click(&mut app, ItemAction::Equip);
        let world = app.world();
        assert_eq!(world.actor_data::<Inventory>().loaded_count(item), 1);
        assert_eq!(world.actor_data::<Inventory>().count(item), 1);
        assert!(world.actor_data::<Inventory>().entry(key).is_none());
        let equipment = world.actor_data::<Equipment>();
        assert_eq!(equipment.get(EquipmentSlot::MainHand), Some(item));
        assert!(!equipment.is_loaded(EquipmentSlot::MainHand));
        assert!(!world.resource::<InventoryUiState>().popup_is_open());
    }

    #[test]
    fn gated_gear_from_popup_dismisses_only_the_warning_on_first_cancel() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::ReinforcedArmor, 1, test_items()));
        assert!(bag.add(ItemKind::MethaneMusket, 1, test_items()));
        let armor_row = bag_row(&bag, ItemKind::ReinforcedArmor);
        let musket_row = bag_row(&bag, ItemKind::MethaneMusket);
        let items = test_items().with_test_minimum_marksmanship(ItemKind::MethaneMusket, 5);
        let mut app = app(bag, Equipment::default());
        app.insert_resource(items.clone());
        use plutonian_game::attributes::{AttributeId, AttributeRanks};
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .expect("player exists");
        let required_strength = items[ItemKind::ReinforcedArmor]
            .gear()
            .expect("reinforced armor is gear")
            .minimum_strength;
        app.world_mut().entity_mut(player).insert(
            AttributeRanks::default()
                .with_rank(AttributeId::Strength, required_strength - 1)
                .with_rank(AttributeId::Marksmanship, 4),
        );

        for (row, expected, slot) in [
            (armor_row, EquipWarning::Strength, EquipmentSlot::Body),
            (
                musket_row,
                EquipWarning::Marksmanship,
                EquipmentSlot::MainHand,
            ),
        ] {
            let item = row.item();
            click(&mut app, InventoryAction::Select(row));
            click(&mut app, InventoryAction::Actions);
            assert_eq!(
                app.world().resource::<InventoryUiState>().active_overlay(),
                InventoryOverlay::ItemPopup
            );

            click(&mut app, ItemAction::Equip);
            let world = app.world();
            assert_eq!(world.actor_data::<Equipment>().get(slot), None);
            assert_eq!(world.actor_data::<Inventory>().count(item), 1);
            assert_eq!(
                world.resource::<InventoryUiState>().active_overlay(),
                InventoryOverlay::Warning(expected)
            );
            assert!(world.resource::<InventoryUiState>().popup_is_open());

            // The covered popup cannot close itself while the warning is active.
            click(&mut app, ItemAction::Close);
            let ui = app.world().resource::<InventoryUiState>();
            assert_eq!(ui.active_overlay(), InventoryOverlay::Warning(expected));
            assert!(ui.popup_is_open());

            // First cancel dismisses only the warning and resumes the same popup.
            assert!(
                app.world_mut()
                    .resource_mut::<InventoryUiState>()
                    .cancel_modal()
            );
            app.update();
            let ui = app.world().resource::<InventoryUiState>();
            assert_eq!(ui.active_overlay(), InventoryOverlay::ItemPopup);
            assert_eq!(ui.selected, Some(row));
            assert!(
                app.world()
                    .resource::<PlayerMenu>()
                    .is_on(MenuTab::Inventory)
            );

            // Second cancel closes the popup and leaves Inventory open.
            assert!(
                app.world_mut()
                    .resource_mut::<InventoryUiState>()
                    .cancel_modal()
            );
            app.update();
            assert_eq!(
                app.world().resource::<InventoryUiState>().active_overlay(),
                InventoryOverlay::None
            );
            assert!(
                app.world()
                    .resource::<PlayerMenu>()
                    .is_on(MenuTab::Inventory)
            );
        }
    }
}
