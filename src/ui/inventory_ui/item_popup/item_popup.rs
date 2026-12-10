use super::super::*;
use super::*;
use crate::{
    content::Items,
    controls::{Control, Keybinds},
    equipment::{Equipment, UnequipRequest},
    food::{EatFood, Meal},
    inventory::{
        EquippedConsumable, Inventory, InventoryNotice, ItemKind, ReadManual, SelectConsumable,
    },
    player::{Player, PlayerRead},
    powers::KnownPowers,
    ranged::{ChamberAction, ChamberTarget, HandleChamber, RangedCycle},
    ui::{
        format_weight_kg,
        menu_ui::{self, BUTTON, DISABLED, MenuTab, PlayerMenu, SELECTED, column, set_display},
        text_style as font,
    },
};
use bevy::{ecs::system::SystemParam, prelude::*};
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
        if self.drop_is_open() || self.popup_is_open() {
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
    player:
        Query<'w, 's, (&'static RangedCycle, &'static Meal, &'static KnownPowers), With<Player>>,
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
        let (cycle, ate, knows) =
            self.player
                .single()
                .map_or((None, false, false), |(cycle, meal, learned)| {
                    let knows = self.items[row.item()]
                        .taught_power()
                        .is_some_and(|power| learned.knows(power));
                    (Some(cycle), meal.has_eaten(), knows)
                });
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
            ItemAction::Drop if in_bag => {
                Availability::when(self.row.available_to_drop(self.inventory) > 0)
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
    equip: EquipFeedback,
    mut ui: ResMut<InventoryUiState>,
    mut notice: ResMut<InventoryNotice>,
    mut commands: Commands,
) {
    if !menu.accepts(MenuTab::Inventory)
        || ui.drop_is_open()
        || keys.just_pressed(KeyCode::Escape)
        || equip.warning_is_open()
    {
        return;
    }
    let menu_action = bindings.just_pressed(Control::MenuAction, &keys);
    let Some(popup) = ui.popup else {
        if menu_action && ui.open_popup() {
            notice.0.clear();
        }
        return;
    };
    let Some(actions) = context.row(popup.row) else {
        return;
    };
    let activate_pressed =
        menu_action || keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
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

fn click_action(click: On<PointerClick>, actions: Query<&ItemAction>, mut commands: Commands) {
    if click.button == PointerButton::Primary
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
    equip: EquipFeedback,
    mut ui: ResMut<InventoryUiState>,
) {
    if menu.accepts(MenuTab::Inventory)
        && !equip.warning_is_open()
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
    mut equip: EquipFeedback,
    mut ui: ResMut<InventoryUiState>,
    mut commands: Commands,
) {
    if !menu.accepts(MenuTab::Inventory) || equip.warning_is_open() {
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
                equip.quick(&context.items, item, key, &mut commands);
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
        ItemAction::Drop => {
            ui.popup = None;
            ui.open_drop(&context.inventory);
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
        ItemAction::Close => ui.popup = None,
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
        ),
        With<Player>,
    >,
    mut previous_activity: Local<Option<(bool, bool)>>,
) -> bool {
    let (
        Some(popup),
        Some(items),
        Ok(view),
        Ok((inventory, equipment, cycle, meal, known, consumable)),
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
    use crate::equipment::EquipmentSlot;
    use crate::player::PlayerWorldExt as _;
    use crate::{GameState, content::test_items, interaction::pointer_click};
    use bevy::input::keyboard::KeyboardInput;
    use bevy::{input::mouse::AccumulatedMouseScroll, state::app::StatesPlugin};
    use std::collections::BTreeMap;

    fn app(bag: Inventory, equipment: Equipment) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            menu_ui::PlayerMenuPlugin,
            InventoryUiPlugin,
            crate::equipment::EquipmentPlugin,
        ))
        .add_observer(crate::inventory::select_consumable)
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
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.trigger(pointer_click(target, window, camera));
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

    fn assert_details(app: &mut App, row: InventoryRow, quantity: u32) {
        let item = &test_items()[row.item()];
        let labels = popup_texts(app);
        let each = format_weight_kg(item.weight_hg());
        let weight = if quantity > 1 {
            format!(
                "{each} kg each / {} kg total",
                format_weight_kg(item.stack_weight_hg(quantity))
            )
        } else {
            format!("{each} kg each")
        };
        assert!(labels.iter().any(|label| label == item.name()));
        assert!(labels.iter().any(|label| label == item.description()));
        assert!(labels.contains(&weight));
        assert_eq!(
            labels
                .iter()
                .find(|label| label.ends_with(" scrip"))
                .cloned(),
            item.base_value().map(|value| format!("{value} scrip"))
        );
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
        let world = app.world_mut();
        let mut actions = world.query::<&InventoryAction>();
        for (item, rows, quantity) in [(I::HealManual, 2, 1), (I::Scrap, 1, 3)] {
            let matching: Vec<_> = actions
                .iter(world)
                .filter_map(|action| match *action {
                    InventoryAction::Select(row @ InventoryRow::Bag(kind, _)) if kind == item => {
                        Some(row)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(matching.len(), rows);
            assert!(
                matching
                    .iter()
                    .all(|row| row.quantity(world.actor_data::<Inventory>()) == quantity)
            );
        }
        for (row, quantity, expected) in [
            (
                bag_rows[&I::Scrap],
                3,
                &[(A::Drop, true), (A::Close, true)][..],
            ),
            (
                bag_rows[&I::WormMeat],
                1,
                &[(A::Eat, true), (A::Drop, true), (A::Close, true)],
            ),
            (
                bag_rows[&I::HealManual],
                1,
                &[(A::Read, true), (A::Drop, true), (A::Close, true)],
            ),
            (
                bag_rows[&I::FieldSpear],
                1,
                &[(A::Equip, true), (A::Drop, true), (A::Close, true)],
            ),
            (
                bag_rows[&I::ScatterPistol],
                1,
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
                1,
                &[
                    (A::Unequip, true),
                    (A::Load, false),
                    (A::Unload, true),
                    (A::Close, true),
                ],
            ),
            (
                bag_rows[&I::BeaconCore],
                1,
                &[(A::Drop, false), (A::Close, true)],
            ),
        ] {
            click(&mut app, InventoryAction::Select(row));
            click(&mut app, InventoryAction::Actions);
            assert_details(&mut app, row, quantity);
            assert_eq!(shown_actions(&mut app), expected);
            click(&mut app, A::Close);
            assert!(!app.world().resource::<InventoryUiState>().popup_is_open());
        }
    }

    #[test]
    fn keyboard_navigation_stays_in_the_popup_and_drop_opens_the_quantity_prompt() {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Scrap, 2, test_items()));
        assert!(bag.add(ItemKind::Battery, 3, test_items()));
        let row = bag_row(&bag, ItemKind::Scrap);
        let mut app = app(bag, Equipment::default());
        click(&mut app, InventoryAction::Select(row));
        tap(&mut app, KeyCode::KeyE);
        tap(&mut app, KeyCode::KeyS);
        tap(&mut app, KeyCode::KeyQ);
        let ui = app.world().resource::<InventoryUiState>();
        assert_eq!(ui.selected, Some(row));
        assert_eq!(
            ui.popup.expect("open popup").highlighted,
            Some(ItemAction::Close)
        );
        assert!(!ui.drop_is_open());
        tap(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<InventoryUiState>().popup_is_open());
        tap(&mut app, KeyCode::KeyE);
        tap(&mut app, KeyCode::KeyE);
        let ui = app.world().resource::<InventoryUiState>();
        assert!(ui.drop_is_open() && !ui.popup_is_open());
        assert_eq!(ui.quantity, "1");
    }

    #[test]
    fn rebound_menu_action_opens_and_activates_without_using_gameplay_interact() {
        use crate::controls::{Binding, KeybindSlot};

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
        let world = app.world_mut();
        assert!(
            world
                .query::<&Text>()
                .iter(world)
                .any(|text| text.0 == "Actions [F]")
        );
        tap(&mut app, KeyCode::KeyF);
        assert!(app.world().resource::<InventoryUiState>().popup_is_open());
        tap(&mut app, KeyCode::KeyE);
        let ui = app.world().resource::<InventoryUiState>();
        assert!(ui.popup_is_open() && !ui.drop_is_open());
        tap(&mut app, KeyCode::KeyF);
        assert!(app.world().resource::<InventoryUiState>().drop_is_open());
    }

    #[test]
    fn popup_refreshes_when_chamber_handling_changes_without_an_inventory_write() {
        use crate::{ranged::RangedPhase, weapon::Hand};

        let item = ItemKind::MethaneMusket;
        let mut equipment = Equipment::default();
        equipment.slots.insert(EquipmentSlot::MainHand, item);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 1, test_items()));
        let mut app = app(bag, equipment);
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
    }

    #[test]
    fn the_popup_tracks_the_chosen_pistol_after_its_neighbor_leaves() {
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
    }

    #[test]
    fn popup_equips_the_selected_empty_copy_and_closes_even_when_a_loaded_copy_remains() {
        let item = ItemKind::ScatterPistol;
        let mut bag = Inventory::default();
        assert!(bag.deposit(item, 2, 1, test_items()));
        let key = bag
            .entries_of(item)
            .find(|entry| !entry.loaded())
            .expect("empty pistol")
            .key;
        let mut app = app(bag, Equipment::default());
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

    fn update_last_runs(app: &mut App) -> Vec<bevy::ecs::change_detection::Tick> {
        app.world_mut().schedule_scope(Update, |_, schedule| {
            schedule
                .systems()
                .expect("Update schedule is initialized")
                .map(|(_, system)| system.get_last_run())
                .collect()
        })
    }

    #[test]
    fn preview_rotate_does_not_run_when_no_popup_is_open() {
        let mut app = app(Inventory::default(), Equipment::default());
        app.update();
        let before = update_last_runs(&mut app);
        app.update();
        let without_turntable = update_last_runs(&mut app);

        app.world_mut()
            .spawn((preview::Turntable, Transform::IDENTITY));
        app.update();
        let with_turntable = update_last_runs(&mut app);

        let newly_ran: Vec<_> = before
            .iter()
            .zip(&without_turntable)
            .zip(&with_turntable)
            .filter(|((a, b), c)| a == b && b != c)
            .collect();
        assert_eq!(newly_ran.len(), 1);
    }

    #[test]
    fn preview_turntable_rotates_at_configured_rate_while_present() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = app(Inventory::default(), Equipment::default());
        let dt_secs = 0.2_f32;
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            dt_secs,
        )));
        let turntable = app
            .world_mut()
            .spawn((preview::Turntable, Transform::IDENTITY))
            .id();
        app.update();

        let transform = app
            .world()
            .get::<Transform>(turntable)
            .expect("turntable still exists");
        let expected = Quat::from_rotation_y(dt_secs * preview::ROTATION_RAD_PER_S);
        assert!(
            transform.rotation.angle_between(expected) < 1e-5,
            "expected rotation {expected:?}, got {:?}",
            transform.rotation
        );
    }
}
