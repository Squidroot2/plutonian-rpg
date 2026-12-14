use avian3d::prelude::SpatialQuery;
use bevy::{
    ecs::schedule::ApplyDeferred, input::mouse::AccumulatedMouseScroll,
    picking::hover::PickingInteraction, prelude::*, ui::RelativeCursorPosition,
};

use crate::{
    GameState,
    attributes::PriceMultiplier,
    combat::Dead,
    content::Items,
    controls::{Control, Keybinds},
    dialogue::Speaker,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::{Inventory, ItemKind},
    player::Player,
    trading::{
        ActiveMerchant, BuyFromMerchant, Merchant, Scrip, SellToMerchant, TradeError, item_prices,
    },
    ui::{
        menu_ui::{
            BUTTON, DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED, binding_label,
            binding_labels, button, interaction_modal, menu_direction, scroll_hovered,
            scrollable_pane, set_display, wide_panel,
        },
        text_style,
    },
    world::Area,
};

pub(crate) struct TradeUiPlugin;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TradeSide {
    #[default]
    Merchant,
    Player,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TradeControl {
    Row(TradeSide, ItemKind),
    DecreaseQty,
    IncreaseQty,
    Confirm,
    Close,
}

#[derive(Resource, Debug)]
pub(crate) struct TradeUiState {
    active_side: TradeSide,
    selected: Option<(TradeSide, ItemKind)>,
    quantity: u32,
    focus: TradeControl,
    last_hovered: Option<TradeControl>,
    feedback: String,
}

impl Default for TradeUiState {
    fn default() -> Self {
        Self {
            active_side: TradeSide::Merchant,
            selected: None,
            quantity: 1,
            focus: TradeControl::Close,
            last_hovered: None,
            feedback: String::new(),
        }
    }
}

impl TradeUiState {
    #[cfg(test)]
    pub(crate) fn selected(&self) -> Option<(TradeSide, ItemKind)> {
        self.selected
    }

    #[cfg(test)]
    pub(crate) fn quantity(&self) -> u32 {
        self.quantity
    }

    #[cfg(test)]
    pub(crate) fn focus(&self) -> TradeControl {
        self.focus
    }

    #[cfg(test)]
    pub(crate) fn feedback(&self) -> &str {
        &self.feedback
    }

    fn select(&mut self, side: TradeSide, item: ItemKind) {
        self.active_side = side;
        self.selected = Some((side, item));
        self.quantity = 1;
        self.feedback.clear();
    }
}

#[derive(Component)]
struct TradePane;

#[derive(Component)]
struct TradeRow(TradeSide, ItemKind);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum TradeText {
    Header,
    PlayerScrip,
    MerchantPurse,
    Summary,
    Quantity,
    ConfirmLabel,
    Status,
    Empty(TradeSide),
    RowLabel(TradeSide, ItemKind),
    RowQty(TradeSide, ItemKind),
    RowPrice(TradeSide, ItemKind),
}

impl Plugin for TradeUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TradeUiState>()
            .add_systems(OnEnter(GameState::Trading), (reset_state, open).chain())
            .add_systems(
                OnExit(GameState::Trading),
                |mut active: ResMut<ActiveMerchant>| {
                    active.0 = None;
                },
            )
            .add_systems(
                Update,
                (
                    reconcile_selection,
                    navigate,
                    ApplyDeferred,
                    select_hovered,
                    reconcile_selection,
                    refresh_views,
                    refresh_styles,
                    scroll,
                )
                    .chain()
                    .run_if(in_state(GameState::Trading)),
            );
    }
}

fn reset_state(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<&Merchant, Without<Dead>>,
    players: Query<&Inventory, (With<Player>, Without<Dead>)>,
    mut ui: ResMut<TradeUiState>,
) {
    *ui = TradeUiState::default();
    let (Ok(merchant), Ok(bag)) = (
        active
            .0
            .ok_or(())
            .and_then(|entity| merchants.get(entity).map_err(|_| ())),
        players.single(),
    ) else {
        return;
    };
    if let Some((side, item)) = first_available_item(&items, merchant, bag, TradeSide::Merchant)
        .or_else(|| first_available_item(&items, merchant, bag, TradeSide::Player))
    {
        ui.select(side, item);
        ui.focus = TradeControl::Row(side, item);
    }
}

fn open(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    bindings: Res<Keybinds>,
    players: Query<(Entity, &Player, &Transform), Without<Dead>>,
    merchants: Query<(&Merchant, &Name, &Transform, Option<&Speaker>), Without<Dead>>,
    spatial: SpatialQuery,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    let Some(merchant_name) = active.0.and_then(|entity| {
        let (player_entity, player, player_transform) = players.single().ok()?;
        let (_, name, transform, speaker) = merchants.get(entity).ok()?;
        let origin = player_transform.translation + Vec3::Y * INTERACT_HEIGHT;
        let target = speaker.map_or(
            transform.translation + Vec3::Y * INTERACT_HEIGHT,
            |speaker| speaker.point(transform),
        );
        let delta = target - origin;
        let distance = delta.length();
        (player.area == Area::Surface
            && distance < INTERACT_RANGE
            && unobstructed(&spatial, origin, delta, distance, player_entity, entity))
        .then_some(name.as_str())
    }) else {
        next.set(GameState::Playing);
        return;
    };

    commands
        .spawn(interaction_modal(GameState::Trading))
        .with_children(|screen| {
            screen.spawn(wide_panel()).with_children(|panel| {
                spawn_header(panel, merchant_name);
                panel
                    .spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        flex_grow: 1.0,
                        min_height: px(0),
                        ..default()
                    })
                    .with_children(|lists| {
                        spawn_pane(&items, lists, TradeSide::Merchant, "Merchant stock", "Buy");
                        spawn_pane(&items, lists, TradeSide::Player, "Your backpack", "Sell");
                    });
                spawn_trade_bar(panel, &bindings);
            });
        });
}

fn spawn_header(panel: &mut ChildSpawnerCommands, merchant_name: &str) {
    panel
        .spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: px(12),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|header| {
            header.spawn((
                TradeText::Header,
                Text::new(format!("{merchant_name} - Trade")),
                text_style(22.0),
                Pickable::IGNORE,
            ));
            header
                .spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: px(16),
                    ..default()
                })
                .with_children(|right| {
                    right.spawn((
                        TradeText::PlayerScrip,
                        Text::default(),
                        text_style(16.0),
                        Pickable::IGNORE,
                    ));
                    right.spawn((
                        TradeText::MerchantPurse,
                        Text::default(),
                        text_style(16.0),
                        Pickable::IGNORE,
                    ));
                    spawn_control_button(
                        right,
                        TradeControl::Close,
                        Text::new("Close [Esc]"),
                        15.0,
                    );
                });
        });
}

fn spawn_pane(
    items: &Items,
    parent: &mut ChildSpawnerCommands,
    side: TradeSide,
    title: &'static str,
    price_header: &'static str,
) {
    parent
        .spawn((TradePane, scrollable_pane(percent(49))))
        .with_children(|pane| {
            pane.spawn((Text::new(title), text_style(20.0), Pickable::IGNORE));
            pane.spawn(Node {
                padding: UiRect::horizontal(px(12)),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|cols| {
                row_cells(
                    cols,
                    [
                        (Text::new("Item"), None),
                        (Text::new("Qty"), None),
                        (Text::new(price_header), None),
                    ],
                );
            });
            pane.spawn((
                TradeText::Empty(side),
                Text::new(match side {
                    TradeSide::Merchant => "Out of stock.",
                    TradeSide::Player => "Your backpack is empty.",
                }),
                text_style(16.0),
                Pickable::IGNORE,
            ));
            for item in items.ids() {
                pane.spawn((
                    TradeRow(side, item),
                    TradeControl::Row(side, item),
                    button(),
                    BorderColor::all(MENU_IDLE_BORDER),
                ))
                .insert(Node {
                    display: Display::None,
                    min_height: px(34),
                    padding: UiRect::axes(px(12), px(6)),
                    border: UiRect::all(px(1)),
                    align_items: AlignItems::Center,
                    flex_shrink: 0.0,
                    ..default()
                })
                .observe(click)
                .with_children(|row| {
                    row_cells(
                        row,
                        [
                            (
                                Text::new(items[item].name()),
                                Some(TradeText::RowLabel(side, item)),
                            ),
                            (Text::default(), Some(TradeText::RowQty(side, item))),
                            (Text::default(), Some(TradeText::RowPrice(side, item))),
                        ],
                    );
                });
            }
        });
}

fn row_cells(row: &mut ChildSpawnerCommands, cells: [(Text, Option<TradeText>); 3]) {
    for ((text, marker), width) in cells.into_iter().zip([56.0, 16.0, 28.0]) {
        let mut entity = row.spawn((
            text,
            text_style(16.0),
            Pickable::IGNORE,
            Node {
                width: percent(width),
                min_width: px(0),
                ..default()
            },
        ));
        if let Some(marker) = marker {
            entity.insert(marker);
        }
    }
}

fn spawn_trade_bar(panel: &mut ChildSpawnerCommands, bindings: &Keybinds) {
    panel
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|bar| {
            bar.spawn((
                TradeText::Summary,
                Text::default(),
                text_style(16.0),
                Pickable::IGNORE,
            ));
            bar.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(8),
                row_gap: px(6),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|controls| {
                spawn_control_button(controls, TradeControl::DecreaseQty, Text::new("-"), 16.0);
                controls.spawn((
                    TradeText::Quantity,
                    Text::default(),
                    text_style(16.0),
                    Node {
                        min_width: px(72),
                        ..default()
                    },
                    Pickable::IGNORE,
                ));
                spawn_control_button(controls, TradeControl::IncreaseQty, Text::new("+"), 16.0);
                spawn_control_button(
                    controls,
                    TradeControl::Confirm,
                    (TradeText::ConfirmLabel, Text::new("Trade")),
                    16.0,
                );
            });
            bar.spawn((
                TradeText::Status,
                Text::default(),
                text_style(15.0),
                Pickable::IGNORE,
            ));
            let up = binding_label(bindings, Control::MenuUp);
            let down = binding_label(bindings, Control::MenuDown);
            let left = binding_label(bindings, Control::MenuLeft);
            let right = binding_label(bindings, Control::MenuRight);
            let action = binding_labels(bindings, Control::MenuAction);
            bar.spawn((
                Text::new(format!(
                    "[{up} / {down}] Move   [{left} / {right}] Switch pane / Qty   [{action}] Select   [Esc] Close"
                )),
                text_style(14.0),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_control_button(
    parent: &mut ChildSpawnerCommands,
    control: TradeControl,
    label: impl Bundle,
    font_size: f32,
) {
    parent
        .spawn((control, button(), BorderColor::all(MENU_IDLE_BORDER)))
        .insert(Node {
            min_height: px(34),
            padding: UiRect::axes(px(12), px(8)),
            border: UiRect::all(px(1)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.0,
            ..default()
        })
        .observe(click)
        .with_child((label, text_style(font_size), Pickable::IGNORE));
}

fn available_for(side: TradeSide, item: ItemKind, merchant: &Merchant, bag: &Inventory) -> u32 {
    match side {
        TradeSide::Merchant => merchant.stock_of(item),
        TradeSide::Player => bag.count(item),
    }
}

fn first_available_item(
    items: &Items,
    merchant: &Merchant,
    bag: &Inventory,
    side: TradeSide,
) -> Option<(TradeSide, ItemKind)> {
    items
        .ids()
        .find(|&item| available_for(side, item, merchant, bag) > 0)
        .map(|item| (side, item))
}

fn preview_trade(
    side: TradeSide,
    item: ItemKind,
    quantity: u32,
    merchant: &Merchant,
    items: &Items,
    charm: PriceMultiplier,
    bag: &Inventory,
    scrip: Scrip,
) -> Result<u64, TradeError> {
    match side {
        TradeSide::Merchant => merchant.preview_buy(item, quantity, items, charm, bag, scrip),
        TradeSide::Player => merchant.preview_sell(item, quantity, items, charm, bag, scrip),
    }
}

fn error_message(
    item: ItemKind,
    quantity: u32,
    err: TradeError,
    merchant: &Merchant,
    items: &Items,
    charm: PriceMultiplier,
    bag: &Inventory,
    scrip: Scrip,
) -> String {
    match err {
        TradeError::NotTradable => "Unavailable: this item cannot be traded.".into(),
        TradeError::ZeroQuantity => "Unavailable: select at least 1.".into(),
        TradeError::InsufficientStock => format!(
            "Unavailable: merchant only has {} in stock.",
            merchant.stock_of(item)
        ),
        TradeError::NotCarried => format!("Unavailable: you only carry {}.", bag.count(item)),
        TradeError::InsufficientScrip => {
            let needed = item_prices(items, item, charm)
                .map_or(0, |prices| prices.buy.saturating_mul(u64::from(quantity)));
            format!(
                "Unavailable: need {needed} scrip (you have {}).",
                scrip.get()
            )
        }
        TradeError::InsufficientPurse => {
            let needed = item_prices(items, item, charm)
                .map_or(0, |prices| prices.sell.saturating_mul(u64::from(quantity)));
            format!(
                "Unavailable: merchant purse has {} scrip (needs {needed}).",
                merchant.purse()
            )
        }
        TradeError::Overflow => "Unavailable: quantity exceeds transfer limit.".into(),
    }
}

fn navigable_controls<'a>(
    items: &'a Items,
    merchant: &'a Merchant,
    bag: &'a Inventory,
    ui: &'a TradeUiState,
) -> impl Iterator<Item = TradeControl> + 'a {
    let rows = items
        .ids()
        .filter(|&item| available_for(ui.active_side, item, merchant, bag) > 0)
        .map(|item| TradeControl::Row(ui.active_side, item));
    let bar = ui.selected.is_some().then_some([
        TradeControl::DecreaseQty,
        TradeControl::IncreaseQty,
        TradeControl::Confirm,
    ]);
    rows.chain(bar.into_iter().flatten())
        .chain(std::iter::once(TradeControl::Close))
}

fn reconcile_selection(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<&Merchant, Without<Dead>>,
    players: Query<&Inventory, (With<Player>, Without<Dead>)>,
    mut ui: ResMut<TradeUiState>,
    mut next: ResMut<NextState<GameState>>,
) {
    let (Ok(merchant), Ok(bag)) = (
        active
            .0
            .ok_or(())
            .and_then(|entity| merchants.get(entity).map_err(|_| ())),
        players.single(),
    ) else {
        next.set(GameState::Playing);
        return;
    };

    if let Some((side, item)) = ui.selected {
        let available = available_for(side, item, merchant, bag);
        if available > 0 {
            // Write only on a real change: a no-op mutable write would mark
            // `TradeUiState` changed every frame and defeat the guards in
            // `refresh_views` and `refresh_styles`.
            let clamped = ui.quantity.clamp(1, available);
            if ui.quantity != clamped {
                ui.quantity = clamped;
            }
        } else {
            let replacement = first_available_item(&items, merchant, bag, side)
                .or_else(|| first_available_item(&items, merchant, bag, other_side(side)));
            if let Some((next_side, next_item)) = replacement {
                ui.active_side = next_side;
                ui.selected = Some((next_side, next_item));
                ui.quantity = 1;
            } else {
                ui.selected = None;
                ui.quantity = 1;
            }
        }
    } else if let Some((side, item)) = first_available_item(&items, merchant, bag, ui.active_side)
        .or_else(|| first_available_item(&items, merchant, bag, other_side(ui.active_side)))
    {
        ui.active_side = side;
        ui.selected = Some((side, item));
        ui.quantity = 1;
    }

    if !navigable_controls(&items, merchant, bag, &ui).any(|control| control == ui.focus) {
        ui.focus = ui.selected.map_or(TradeControl::Close, |(side, item)| {
            TradeControl::Row(side, item)
        });
    }
}

fn other_side(side: TradeSide) -> TradeSide {
    match side {
        TradeSide::Merchant => TradeSide::Player,
        TradeSide::Player => TradeSide::Merchant,
    }
}

fn click(
    event: On<PointerClick>,
    controls: Query<&TradeControl>,
    state: Res<State<GameState>>,
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<&Merchant, Without<Dead>>,
    players: Query<(&Inventory, &Scrip, &PriceMultiplier), (With<Player>, Without<Dead>)>,
    mut ui: ResMut<TradeUiState>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    if *state.get() != GameState::Trading
        || !matches!(*next, NextState::Unchanged)
        || event.button != PointerButton::Primary
    {
        return;
    }
    let Ok(&control) = controls.get(event.entity) else {
        return;
    };
    let (Some(merchant_entity), Ok((bag, &scrip, &charm))) = (active.0, players.single()) else {
        next.set(GameState::Playing);
        return;
    };
    let Ok(merchant) = merchants.get(merchant_entity) else {
        next.set(GameState::Playing);
        return;
    };
    activate_control(
        control,
        (merchant_entity, merchant),
        &items,
        (bag, scrip, charm),
        &mut ui,
        &mut next,
        &mut commands,
    );
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<&Merchant, Without<Dead>>,
    players: Query<(&Inventory, &Scrip, &PriceMultiplier), (With<Player>, Without<Dead>)>,
    mut ui: ResMut<TradeUiState>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
    mut controls: Local<Vec<TradeControl>>,
) {
    if !matches!(*next, NextState::Unchanged) {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        next.set(GameState::Playing);
        return;
    }
    let (Some(merchant_entity), Ok((bag, &scrip, &charm))) = (active.0, players.single()) else {
        next.set(GameState::Playing);
        return;
    };
    let Ok(merchant) = merchants.get(merchant_entity) else {
        next.set(GameState::Playing);
        return;
    };

    let direction = menu_direction(&bindings, &keys);
    if direction != 0 {
        controls.clear();
        controls.extend(navigable_controls(&items, merchant, bag, &ui));
    }
    if direction != 0 && !controls.is_empty() {
        let index = controls
            .iter()
            .position(|&control| control == ui.focus)
            .unwrap_or(0);
        let index = isize::try_from(index).expect("trade control index fits in isize");
        let len = isize::try_from(controls.len()).expect("trade control count fits in isize");
        let next_index = (index + direction).rem_euclid(len);
        let next_control =
            controls[usize::try_from(next_index).expect("remainder is non-negative")];
        ui.focus = next_control;
        if let TradeControl::Row(side, item) = next_control
            && ui.selected != Some((side, item))
        {
            ui.select(side, item);
        }
    } else {
        let horizontal = if bindings.just_pressed(Control::MenuLeft, &keys) {
            -1
        } else if bindings.just_pressed(Control::MenuRight, &keys) {
            1
        } else {
            0
        };
        if horizontal != 0 {
            step_horizontal(horizontal, &items, merchant, bag, &mut ui);
        }
    }

    if bindings.just_pressed(Control::MenuAction, &keys) {
        activate_control(
            ui.focus,
            (merchant_entity, merchant),
            &items,
            (bag, scrip, charm),
            &mut ui,
            &mut next,
            &mut commands,
        );
    }
}

fn step_horizontal(
    direction: isize,
    items: &Items,
    merchant: &Merchant,
    bag: &Inventory,
    ui: &mut TradeUiState,
) {
    match ui.focus {
        TradeControl::Row(side, _) => {
            let target = other_side(side);
            if let Some((_, item)) = first_available_item(items, merchant, bag, target) {
                ui.select(target, item);
                ui.focus = TradeControl::Row(target, item);
            }
        }
        TradeControl::DecreaseQty | TradeControl::IncreaseQty | TradeControl::Confirm
            if ui.selected.is_some() =>
        {
            const BAR: [TradeControl; 3] = [
                TradeControl::DecreaseQty,
                TradeControl::IncreaseQty,
                TradeControl::Confirm,
            ];
            let index = BAR
                .iter()
                .position(|&control| control == ui.focus)
                .expect("focus is on the trade bar");
            let index = isize::try_from(index).expect("bar index fits in isize");
            let len = isize::try_from(BAR.len()).expect("bar length fits in isize");
            let next_index = (index + direction).rem_euclid(len);
            ui.focus = BAR[usize::try_from(next_index).expect("remainder is non-negative")];
        }
        _ => {}
    }
}

fn activate_control(
    control: TradeControl,
    (merchant_entity, merchant): (Entity, &Merchant),
    items: &Items,
    (bag, scrip, charm): (&Inventory, Scrip, PriceMultiplier),
    ui: &mut TradeUiState,
    next: &mut NextState<GameState>,
    commands: &mut Commands,
) {
    match control {
        TradeControl::Close => next.set(GameState::Playing),
        TradeControl::Row(side, item) => {
            if available_for(side, item, merchant, bag) > 0 {
                if ui.selected != Some((side, item)) {
                    ui.select(side, item);
                } else {
                    ui.active_side = side;
                    ui.feedback.clear();
                }
                ui.focus = TradeControl::Confirm;
            }
        }
        TradeControl::DecreaseQty => {
            if let Some((side, item)) = ui.selected {
                let available = available_for(side, item, merchant, bag);
                if available > 0 && ui.quantity > 1 {
                    ui.quantity -= 1;
                    ui.feedback.clear();
                } else {
                    ui.feedback = "Minimum quantity is 1.".into();
                }
            }
        }
        TradeControl::IncreaseQty => {
            if let Some((side, item)) = ui.selected {
                let available = available_for(side, item, merchant, bag);
                if ui.quantity < available {
                    ui.quantity += 1;
                    ui.feedback.clear();
                } else {
                    ui.feedback = format!("Maximum available is {available}.");
                }
            }
        }
        TradeControl::Confirm => {
            let Some((side, item)) = ui.selected else {
                ui.feedback = "Select an item to trade.".into();
                return;
            };
            match preview_trade(side, item, ui.quantity, merchant, items, charm, bag, scrip) {
                Ok(total) => {
                    let qty = ui.quantity;
                    let name = items[item].name();
                    match side {
                        TradeSide::Merchant => {
                            commands.trigger(BuyFromMerchant {
                                merchant: merchant_entity,
                                item,
                                quantity: qty,
                            });
                            ui.feedback = format!("Bought {qty} {name} for {total} scrip.");
                        }
                        TradeSide::Player => {
                            commands.trigger(SellToMerchant {
                                merchant: merchant_entity,
                                item,
                                quantity: qty,
                            });
                            ui.feedback = format!("Sold {qty} {name} for {total} scrip.");
                        }
                    }
                }
                Err(err) => {
                    ui.feedback =
                        error_message(item, ui.quantity, err, merchant, items, charm, bag, scrip);
                }
            }
        }
    }
}

fn select_hovered(
    mut ui: ResMut<TradeUiState>,
    controls: Query<(&TradeControl, Option<&PickingInteraction>)>,
) {
    let hovered = controls.iter().find_map(|(&control, interaction)| {
        matches!(
            interaction,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        )
        .then_some(control)
    });
    if hovered != ui.last_hovered {
        if let Some(control) = hovered {
            ui.focus = control;
        }
        ui.last_hovered = hovered;
    }
}

fn trade_inputs_changed(
    items: &Res<Items>,
    active: &Res<ActiveMerchant>,
    ui: &Res<TradeUiState>,
    merchant: Ref<Merchant>,
    bag: Ref<Inventory>,
    scrip: Ref<Scrip>,
    charm: Ref<PriceMultiplier>,
) -> bool {
    items.is_changed()
        || active.is_changed()
        || ui.is_changed()
        || merchant.is_changed()
        || bag.is_changed()
        || scrip.is_changed()
        || charm.is_changed()
}

fn refresh_views(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    ui: Res<TradeUiState>,
    merchants: Query<Ref<Merchant>, Without<Dead>>,
    players: Query<
        (Ref<Inventory>, Ref<Scrip>, Ref<PriceMultiplier>),
        (With<Player>, Without<Dead>),
    >,
    mut rows: Query<(&TradeRow, &mut Node)>,
    mut texts: Query<(&TradeText, &mut Text)>,
) {
    let (Some(merchant), Ok((bag, scrip, charm))) = (
        active.0.and_then(|entity| merchants.get(entity).ok()),
        players.single(),
    ) else {
        return;
    };
    // Writers of these inputs only touch them on real edits (trades,
    // selection, feedback), so a clean check means the view is already
    // current and this frame can skip every string format below.
    if !trade_inputs_changed(&items, &active, &ui, merchant, bag, scrip, charm) {
        return;
    }
    let (merchant, bag, scrip, charm) = (&*merchant, &*bag, *scrip, *charm);

    for (&TradeRow(side, item), mut node) in &mut rows {
        set_display(&mut node, available_for(side, item, merchant, bag) > 0);
    }

    for (&kind, mut text) in &mut texts {
        let next_text = match kind {
            TradeText::Header => continue,
            TradeText::PlayerScrip => format!("Your scrip: {}", scrip.get()),
            TradeText::MerchantPurse => format!("Merchant purse: {}", merchant.purse()),
            TradeText::Empty(side) => {
                let empty = items
                    .ids()
                    .all(|item| available_for(side, item, merchant, bag) == 0);
                if empty {
                    match side {
                        TradeSide::Merchant => "Out of stock.".into(),
                        TradeSide::Player => "Your backpack is empty.".into(),
                    }
                } else {
                    String::new()
                }
            }
            TradeText::RowLabel(_, item) => items[item].name().to_owned(),
            TradeText::RowQty(side, item) => {
                format!("x{}", available_for(side, item, merchant, bag))
            }
            TradeText::RowPrice(side, item) => match item_prices(&items, item, charm) {
                Some(prices) => match side {
                    TradeSide::Merchant => format!("{} scrip", prices.buy),
                    TradeSide::Player => format!("{} scrip", prices.sell),
                },
                None => "Not tradable".into(),
            },
            TradeText::Summary => selected_summary(&items, merchant, bag, charm, &ui),
            TradeText::Quantity => match ui.selected {
                Some((side, item)) => {
                    format!(
                        "{}/{}",
                        ui.quantity,
                        available_for(side, item, merchant, bag)
                    )
                }
                None => "0/0".into(),
            },
            TradeText::ConfirmLabel => match ui.selected {
                Some((TradeSide::Merchant, _)) => "Buy".into(),
                Some((TradeSide::Player, _)) => "Sell".into(),
                None => "Trade".into(),
            },
            TradeText::Status => status_text(&items, merchant, bag, scrip, charm, &ui),
        };
        text.set_if_neq(Text::new(next_text));
    }
}

fn selected_summary(
    items: &Items,
    merchant: &Merchant,
    bag: &Inventory,
    charm: PriceMultiplier,
    ui: &TradeUiState,
) -> String {
    let Some((side, item)) = ui.selected else {
        return "Nothing available to trade.".into();
    };
    let name = items[item].name();
    let Some(prices) = item_prices(items, item, charm) else {
        return format!("{name} - Not tradable");
    };
    let (verb, unit) = match side {
        TradeSide::Merchant => ("Buy", prices.buy),
        TradeSide::Player => ("Sell", prices.sell),
    };
    let available = available_for(side, item, merchant, bag);
    let total = unit.saturating_mul(u64::from(ui.quantity));
    format!(
        "{name} ({available} available) - {verb} {unit} scrip each | Total ({}): {total} scrip",
        ui.quantity
    )
}

fn status_text(
    items: &Items,
    merchant: &Merchant,
    bag: &Inventory,
    scrip: Scrip,
    charm: PriceMultiplier,
    ui: &TradeUiState,
) -> String {
    if !ui.feedback.is_empty() {
        return ui.feedback.clone();
    }
    let Some((side, item)) = ui.selected else {
        return String::new();
    };
    match preview_trade(side, item, ui.quantity, merchant, items, charm, bag, scrip) {
        Ok(_) => String::new(),
        Err(err) => error_message(item, ui.quantity, err, merchant, items, charm, bag, scrip),
    }
}

fn refresh_styles(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    ui: Res<TradeUiState>,
    merchants: Query<Ref<Merchant>, Without<Dead>>,
    players: Query<
        (Ref<Inventory>, Ref<Scrip>, Ref<PriceMultiplier>),
        (With<Player>, Without<Dead>),
    >,
    mut controls: Query<(&TradeControl, &mut BorderColor, &mut BackgroundColor)>,
) {
    let (Some(merchant), Ok((bag, scrip, charm))) = (
        active.0.and_then(|entity| merchants.get(entity).ok()),
        players.single(),
    ) else {
        return;
    };
    if !trade_inputs_changed(&items, &active, &ui, merchant, bag, scrip, charm) {
        return;
    }
    let (merchant, bag, scrip, charm) = (&*merchant, &*bag, *scrip, *charm);
    for (&control, mut border, mut background) in &mut controls {
        border.set_if_neq(BorderColor::all(if control == ui.focus {
            MENU_SELECTED_BORDER
        } else {
            MENU_IDLE_BORDER
        }));
        let color = match control {
            TradeControl::Row(side, item) => {
                let can_trade_one =
                    preview_trade(side, item, 1, merchant, &items, charm, bag, scrip).is_ok();
                if !can_trade_one {
                    DISABLED
                } else if ui.selected == Some((side, item)) {
                    SELECTED
                } else {
                    BUTTON
                }
            }
            TradeControl::DecreaseQty => {
                if ui.selected.is_some() && ui.quantity > 1 {
                    BUTTON
                } else {
                    DISABLED
                }
            }
            TradeControl::IncreaseQty => {
                let can_increase = ui.selected.is_some_and(|(side, item)| {
                    ui.quantity < available_for(side, item, merchant, bag)
                });
                if can_increase { BUTTON } else { DISABLED }
            }
            TradeControl::Confirm => {
                let can_confirm = ui.selected.is_some_and(|(side, item)| {
                    preview_trade(side, item, ui.quantity, merchant, &items, charm, bag, scrip)
                        .is_ok()
                });
                if can_confirm { BUTTON } else { DISABLED }
            }
            TradeControl::Close => BUTTON,
        };
        background.set_if_neq(BackgroundColor(color));
    }
}

fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut panes: Query<(&RelativeCursorPosition, &mut ScrollPosition), With<TradePane>>,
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
    use crate::{
        attributes::PriceMultiplier,
        content::{ContentId, test_items},
        interaction::pointer_click,
        player::PlayerWorldExt as _,
        save::RespawnClock,
        test_app::{base_app, finish_app, spawn_player, spawn_static_floor},
        trading::TradingPlugin,
    };
    use bevy::input::mouse::AccumulatedMouseScroll;
    use std::{collections::BTreeMap, time::Duration};

    fn trade_app(
        scrip: u64,
        bag_items: &[(ItemKind, u32)],
        merchant_stock: BTreeMap<ItemKind, u32>,
        merchant_purse: u64,
        charm_rank: u8,
    ) -> (App, Entity, Entity) {
        let mut app = base_app(Duration::from_secs_f32(1.0 / 60.0));
        app.init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<RespawnClock>()
            .add_plugins((TradingPlugin, TradeUiPlugin));
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app);
        {
            let mut entity = app.world_mut().entity_mut(player);
            entity.insert((Scrip(scrip), PriceMultiplier::for_rank(charm_rank)));
            let mut bag = Inventory::default();
            for &(item, qty) in bag_items {
                assert!(bag.add(item, qty, test_items()));
            }
            entity.insert(bag);
        }
        let merchant = app
            .world_mut()
            .spawn((
                Merchant::new(ContentId::new("tovan"), merchant_stock, merchant_purse),
                Name::new("Tovan"),
                Transform::from_xyz(0.0, 0.905, -2.0),
            ))
            .id();
        finish_app(&mut app, 2);
        app.world_mut().resource_mut::<ActiveMerchant>().0 = Some(merchant);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Trading);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Trading
        );
        (app, player, merchant)
    }

    fn press_key(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
    }

    fn click_control(app: &mut App, target: TradeControl) {
        let entity = {
            let world = app.world_mut();
            let mut controls = world.query::<(Entity, &TradeControl)>();
            controls
                .iter(world)
                .find(|(_, control)| **control == target)
                .map(|(entity, _)| entity)
                .expect("trade control exists")
        };
        let (window, camera) = {
            let world = app.world_mut();
            (world.spawn_empty().id(), world.spawn_empty().id())
        };
        app.world_mut()
            .trigger(pointer_click(entity, window, camera));
        app.update();
    }

    fn text_of(app: &mut App, target: TradeText) -> String {
        let world = app.world_mut();
        let mut query = world.query::<(&TradeText, &Text)>();
        query
            .iter(world)
            .find(|(kind, _)| **kind == target)
            .map(|(_, text)| text.0.clone())
            .expect("trade text exists")
    }

    fn background_of(app: &mut App, target: TradeControl) -> Color {
        let world = app.world_mut();
        let mut query = world.query::<(&TradeControl, &BackgroundColor)>();
        query
            .iter(world)
            .find(|(control, _)| **control == target)
            .map(|(_, bg)| bg.0)
            .expect("trade control background exists")
    }

    #[test]
    fn keyboard_pass_buys_quantity_and_sells_through_trading_transactions() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 5), (ItemKind::MethaneIce, 4)]);
        let (mut app, _player, merchant) =
            trade_app(500, &[(ItemKind::WormMeat, 3)], stock, 200, 10);

        // Initial selection is Scrap on Merchant pane.
        assert_eq!(
            app.world().resource::<TradeUiState>().selected(),
            Some((TradeSide::Merchant, ItemKind::Scrap))
        );
        // Enter on row selects it and moves focus to Confirm.
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Confirm
        );
        // Step left to IncreaseQty, press Enter to buy 2, step right to Confirm, press Enter.
        press_key(&mut app, KeyCode::KeyA);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::IncreaseQty
        );
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<TradeUiState>().quantity(), 2);
        press_key(&mut app, KeyCode::KeyD);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Confirm
        );
        press_key(&mut app, KeyCode::Enter);

        let charm = PriceMultiplier::for_rank(10);
        let scrap_buy = item_prices(test_items(), ItemKind::Scrap, charm)
            .expect("Scrap tradable")
            .buy;
        assert_eq!(app.world().actor_data::<Scrip>().get(), 500 - scrap_buy * 2);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
            2
        );
        let merchant_ref = app.world().get::<Merchant>(merchant).expect("merchant");
        assert_eq!(merchant_ref.stock_of(ItemKind::Scrap), 3);
        assert_eq!(merchant_ref.purse(), 200 + scrap_buy * 2);

        // Move focus back to a row (via Close wrap or Up past bar) and switch to Player pane.
        press_key(&mut app, KeyCode::KeyW);
        press_key(&mut app, KeyCode::KeyW);
        press_key(&mut app, KeyCode::KeyW);
        assert!(matches!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Row(TradeSide::Merchant, _)
        ));
        press_key(&mut app, KeyCode::KeyD);
        assert_eq!(
            app.world().resource::<TradeUiState>().selected(),
            Some((TradeSide::Player, ItemKind::Scrap))
        );
        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(
            app.world().resource::<TradeUiState>().selected(),
            Some((TradeSide::Player, ItemKind::WormMeat))
        );
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::KeyA);
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::KeyD);
        press_key(&mut app, KeyCode::Enter);

        let meat_sell = item_prices(test_items(), ItemKind::WormMeat, charm)
            .expect("WormMeat tradable")
            .sell;
        assert_eq!(
            app.world().actor_data::<Scrip>().get(),
            500 - scrap_buy * 2 + meat_sell * 2
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            1
        );
        let merchant_ref = app.world().get::<Merchant>(merchant).expect("merchant");
        assert_eq!(merchant_ref.stock_of(ItemKind::WormMeat), 2);
        assert_eq!(merchant_ref.purse(), 200 + scrap_buy * 2 - meat_sell * 2);

        press_key(&mut app, KeyCode::Escape);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
    }

    #[test]
    fn mouse_pass_buys_and_sells_end_to_end() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 4), (ItemKind::MethaneIce, 5)]);
        let (mut app, _player, merchant) =
            trade_app(400, &[(ItemKind::RoachMeat, 2)], stock, 150, 10);

        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Merchant, ItemKind::MethaneIce),
        );
        click_control(&mut app, TradeControl::IncreaseQty);
        click_control(&mut app, TradeControl::Confirm);

        let charm = PriceMultiplier::for_rank(10);
        let ice_buy = item_prices(test_items(), ItemKind::MethaneIce, charm)
            .expect("MethaneIce tradable")
            .buy;
        assert_eq!(app.world().actor_data::<Scrip>().get(), 400 - ice_buy * 2);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::MethaneIce),
            2
        );
        assert_eq!(
            app.world()
                .get::<Merchant>(merchant)
                .expect("merchant")
                .stock_of(ItemKind::MethaneIce),
            3
        );

        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Player, ItemKind::RoachMeat),
        );
        click_control(&mut app, TradeControl::Confirm);

        let roach_sell = item_prices(test_items(), ItemKind::RoachMeat, charm)
            .expect("RoachMeat tradable")
            .sell;
        assert_eq!(
            app.world().actor_data::<Scrip>().get(),
            400 - ice_buy * 2 + roach_sell
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::RoachMeat),
            1
        );
        assert_eq!(
            app.world()
                .get::<Merchant>(merchant)
                .expect("merchant")
                .stock_of(ItemKind::RoachMeat),
            1
        );

        click_control(&mut app, TradeControl::Close);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
    }

    #[test]
    fn displayed_prices_match_charm_scaled_trading_prices() {
        let stock = BTreeMap::from([(ItemKind::MethanePouch, 2), (ItemKind::Scrap, 2)]);
        let (mut app, _player, _merchant) =
            trade_app(500, &[(ItemKind::Mycelium, 2)], stock, 300, 50);

        let charm = PriceMultiplier::for_rank(50);
        let scrap = item_prices(test_items(), ItemKind::Scrap, charm).expect("Scrap");
        let pouch = item_prices(test_items(), ItemKind::MethanePouch, charm).expect("Pouch");
        let mycelium = item_prices(test_items(), ItemKind::Mycelium, charm).expect("Mycelium");

        assert_eq!(
            text_of(
                &mut app,
                TradeText::RowPrice(TradeSide::Merchant, ItemKind::Scrap)
            ),
            format!("{} scrip", scrap.buy)
        );
        assert_eq!(
            text_of(
                &mut app,
                TradeText::RowPrice(TradeSide::Merchant, ItemKind::MethanePouch)
            ),
            format!("{} scrip", pouch.buy)
        );
        assert_eq!(
            text_of(
                &mut app,
                TradeText::RowPrice(TradeSide::Player, ItemKind::Mycelium)
            ),
            format!("{} scrip", mycelium.sell)
        );
        assert!(
            text_of(&mut app, TradeText::Summary)
                .contains(&format!("Buy {} scrip each", scrap.buy))
        );
    }

    #[test]
    fn hover_sync_respects_parked_pointer_guard() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 2), (ItemKind::MethaneIce, 2)]);
        let (mut app, _player, _merchant) = trade_app(500, &[], stock, 200, 10);

        let close_entity = {
            let world = app.world_mut();
            let mut query = world.query::<(Entity, &TradeControl)>();
            query
                .iter(world)
                .find(|(_, control)| **control == TradeControl::Close)
                .map(|(entity, _)| entity)
                .expect("close button")
        };

        app.world_mut()
            .entity_mut(close_entity)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Close
        );

        // Moving with keyboard overrides focus even while Close stays hovered.
        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Row(TradeSide::Merchant, ItemKind::Scrap)
        );

        // Leaving and re-hovering re-syncs focus to Close.
        app.world_mut()
            .entity_mut(close_entity)
            .insert(PickingInteraction::None);
        app.update();
        app.world_mut()
            .entity_mut(close_entity)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Close
        );
    }

    #[test]
    fn unavailable_actions_show_legible_reason_and_disabled_styling_without_mutating() {
        let stock = BTreeMap::from([(ItemKind::MethanePouch, 2)]);
        let (mut app, _player, merchant) = trade_app(
            1,
            &[(ItemKind::Mycelium, 1), (ItemKind::Battery, 1)],
            stock,
            2,
            10,
        );

        // Insufficient player scrip for MethanePouch.
        assert_eq!(
            background_of(
                &mut app,
                TradeControl::Row(TradeSide::Merchant, ItemKind::MethanePouch)
            ),
            DISABLED
        );
        assert_eq!(background_of(&mut app, TradeControl::Confirm), DISABLED);
        assert!(text_of(&mut app, TradeText::Status).contains("Unavailable: need"));
        click_control(&mut app, TradeControl::Confirm);
        assert!(
            app.world()
                .resource::<TradeUiState>()
                .feedback()
                .contains("need")
        );
        assert_eq!(app.world().actor_data::<Scrip>().get(), 1);
        assert_eq!(
            app.world()
                .get::<Merchant>(merchant)
                .expect("merchant")
                .stock_of(ItemKind::MethanePouch),
            2
        );

        // Insufficient merchant purse for Mycelium.
        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Player, ItemKind::Mycelium),
        );
        assert_eq!(
            background_of(
                &mut app,
                TradeControl::Row(TradeSide::Player, ItemKind::Mycelium)
            ),
            DISABLED
        );
        assert_eq!(background_of(&mut app, TradeControl::Confirm), DISABLED);
        assert!(text_of(&mut app, TradeText::Status).contains("merchant purse"));
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Mycelium),
            1
        );

        // Non-tradable Battery in bag.
        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Player, ItemKind::Battery),
        );
        assert_eq!(
            text_of(
                &mut app,
                TradeText::RowPrice(TradeSide::Player, ItemKind::Battery)
            ),
            "Not tradable"
        );
        assert_eq!(
            background_of(
                &mut app,
                TradeControl::Row(TradeSide::Player, ItemKind::Battery)
            ),
            DISABLED
        );
        assert!(text_of(&mut app, TradeText::Status).contains("cannot be traded"));
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            1
        );
    }

    #[test]
    fn idle_frame_skips_refresh_and_input_change_refreshes() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 5)]);
        let (mut app, _player, _merchant) = trade_app(500, &[], stock, 200, 10);

        // Plant a sentinel in a rendered text: if refresh_views ran on an
        // idle frame it would rewrite it, so survival proves the guard
        // closed and no formatting occurred.
        {
            let world = app.world_mut();
            let mut texts = world.query::<(&TradeText, &mut Text)>();
            let (_, mut text) = texts
                .iter_mut(world)
                .find(|(kind, _)| **kind == TradeText::Summary)
                .expect("summary text exists");
            *text = Text::new("sentinel");
        }
        app.update();
        assert_eq!(text_of(&mut app, TradeText::Summary), "sentinel");

        // A real input change reopens the guard and restores the view.
        click_control(&mut app, TradeControl::IncreaseQty);
        assert_ne!(text_of(&mut app, TradeText::Summary), "sentinel");
        assert_eq!(text_of(&mut app, TradeText::Quantity), "2/5");
    }

    #[test]
    fn dead_merchant_exits_trading_to_playing() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 2)]);
        let (mut app, _player, merchant) = trade_app(100, &[], stock, 200, 10);

        app.world_mut().entity_mut(merchant).insert(Dead);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
    }
}
