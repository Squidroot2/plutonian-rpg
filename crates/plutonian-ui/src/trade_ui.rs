use std::collections::BTreeMap;

use avian3d::prelude::SpatialQuery;
use bevy::{
    ecs::{change_detection::Tick, schedule::ApplyDeferred},
    input::mouse::AccumulatedMouseScroll,
    prelude::*,
    ui::{RelativeCursorPosition, UiGlobalTransform, UiSystems},
};

use crate::{
    menu_ui::{
        BUTTON, DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, PendingReveal, SELECTED,
        binding_label, button, interaction_modal, menu_direction, reveal_row, scroll_hovered,
        scroll_range_y, scrollable_pane, sync_rows as sync_row_handles, wide_panel,
    },
    text_style,
};
use plutonian_game::{
    GameState,
    attributes::PriceMultiplier,
    combat::Dead,
    content::Items,
    controls::{Control, Keybinds, binding_labels},
    dialogue::Speaker,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, unobstructed},
    inventory::{Inventory, ItemKind},
    player::Player,
    trading::{
        ActiveMerchant, BuyFromMerchant, Merchant, Scrip, SellToMerchant, TradeError, item_prices,
    },
    world::AreaId,
};

pub struct TradeUiPlugin;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TradeSide {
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
pub struct TradeUiState {
    active_side: TradeSide,
    selected: Option<(TradeSide, ItemKind)>,
    quantity: u32,
    focus: TradeControl,
    feedback: String,
}

impl Default for TradeUiState {
    fn default() -> Self {
        Self {
            active_side: TradeSide::Merchant,
            selected: None,
            quantity: 1,
            focus: TradeControl::Close,
            feedback: String::new(),
        }
    }
}

impl TradeUiState {
    #[cfg(any(test, feature = "test-support"))]
    pub fn selected(&self) -> Option<(TradeSide, ItemKind)> {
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
    pub fn feedback(&self) -> &str {
        &self.feedback
    }

    fn select(&mut self, side: TradeSide, item: ItemKind) {
        self.active_side = side;
        self.selected = Some((side, item));
        self.quantity = 1;
        self.feedback.clear();
    }
}

#[derive(Clone, Copy, Debug)]
struct TradeEntry {
    item: ItemKind,
    available: u32,
}

/// The live data the rows were built from; any difference makes them stale.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RowSource {
    merchant: Entity,
    player: Entity,
    items: Tick,
    stock: Tick,
    bag: Tick,
}

/// What each pane can currently trade, in catalog order.
#[derive(Resource, Default)]
struct TradeRows {
    merchant: Vec<TradeEntry>,
    player: Vec<TradeEntry>,
    source: Option<RowSource>,
    /// Catalog position of each item, tagged with the `Items` tick it was built from.
    ranks: Option<(Tick, BTreeMap<ItemKind, usize>)>,
}

impl TradeRows {
    fn clear(&mut self) {
        self.merchant.clear();
        self.player.clear();
        self.source = None;
    }

    fn rebuild(&mut self, source: RowSource, items: &Items, merchant: &Merchant, bag: &Inventory) {
        if self
            .ranks
            .as_ref()
            .is_none_or(|(tick, _)| *tick != source.items)
        {
            let ranks = items.ids().zip(0..).collect();
            self.ranks = Some((source.items, ranks));
        }
        let (_, ranks) = self.ranks.as_ref().expect("ranks were just built");

        let mut carried = BTreeMap::<ItemKind, u32>::new();
        for entry in bag.entries() {
            *carried.entry(entry.item).or_default() += entry.quantity();
        }
        let ordered = |rows: &mut Vec<TradeEntry>, pairs: &mut dyn Iterator<Item = _>| {
            rows.clear();
            rows.extend(
                pairs
                    .filter(|&(_, available)| available > 0)
                    .map(|(item, available)| TradeEntry { item, available }),
            );
            rows.sort_unstable_by_key(|row| ranks[&row.item]);
        };
        ordered(&mut self.merchant, &mut merchant.stock_entries());
        ordered(&mut self.player, &mut carried.into_iter());
        self.source = Some(source);
    }

    fn side(&self, side: TradeSide) -> &[TradeEntry] {
        match side {
            TradeSide::Merchant => &self.merchant,
            TradeSide::Player => &self.player,
        }
    }

    fn available(&self, side: TradeSide, item: ItemKind) -> u32 {
        self.side(side)
            .iter()
            .find(|row| row.item == item)
            .map_or(0, |row| row.available)
    }

    fn first(&self, side: TradeSide) -> Option<(TradeSide, ItemKind)> {
        self.side(side).first().map(|row| (side, row.item))
    }
}

/// Rebuild the rows only when a source actually changed,
/// so idle frames and focus moves build nothing.
fn sync_rows(
    rows: &mut ResMut<TradeRows>,
    items: &Res<Items>,
    (merchant_entity, merchant): (Entity, &Ref<Merchant>),
    (player, bag): (Entity, &Ref<Inventory>),
) {
    let source = RowSource {
        merchant: merchant_entity,
        player,
        items: items.last_changed(),
        stock: merchant.last_changed(),
        bag: bag.last_changed(),
    };
    if rows.source != Some(source) {
        rows.rebuild(source, items, merchant, bag);
    }
}

#[derive(Component)]
struct TradePane;

/// Whether one unit of a live row can trade, for styling only.
/// Actions revalidate with `preview_trade`.
#[derive(Component)]
struct RowAvailability(bool);

/// A control of the fixed header and trade bar, as opposed to an item row.
#[derive(Component)]
struct FixedControl;

/// The focus and selection that the current styles show.
#[derive(Clone, Copy)]
struct Presented {
    focus: TradeControl,
    selected: Option<(TradeSide, ItemKind)>,
}

#[derive(Clone, Copy)]
struct TradeRowHandle {
    root: Entity,
    label: Entity,
    quantity: Entity,
    price: Entity,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct RowValueSource {
    merchant: Entity,
    player: Entity,
    items: Tick,
    stock: Tick,
    bag: Tick,
    charm: Tick,
}

/// Rows for one pane, retained in the current projection order.
#[derive(Component)]
struct TradeRowList {
    side: TradeSide,
    rows: Vec<(ItemKind, TradeRowHandle)>,
    source: Option<RowValueSource>,
}

#[derive(Component)]
struct TradePanelText;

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
            .init_resource::<TradeRows>()
            .add_systems(OnEnter(GameState::Trading), (reset_state, open).chain())
            .add_systems(
                OnExit(GameState::Trading),
                (clear_rows, clear_active_merchant).chain(),
            )
            .add_systems(
                Update,
                (
                    reconcile_selection,
                    navigate,
                    ApplyDeferred,
                    select_hovered,
                    reconcile_selection,
                    sync_row_views,
                    ApplyDeferred,
                    refresh_views,
                    refresh_styles,
                    scroll,
                )
                    .chain()
                    .run_if(in_state(GameState::Trading)),
            )
            .add_systems(
                PostUpdate,
                follow_focus
                    .after(UiSystems::Layout)
                    .run_if(in_state(GameState::Trading)),
            );
    }
}

fn clear_rows(mut rows: ResMut<TradeRows>, mut lists: Query<&mut TradeRowList>) {
    rows.clear();
    for mut list in &mut lists {
        list.rows.clear();
        list.source = None;
    }
}

fn clear_active_merchant(mut active: ResMut<ActiveMerchant>) {
    active.0 = None;
}

fn reset_state(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<Ref<Merchant>, Without<Dead>>,
    players: Query<(Entity, Ref<Inventory>), (With<Player>, Without<Dead>)>,
    mut rows: ResMut<TradeRows>,
    mut ui: ResMut<TradeUiState>,
) {
    *ui = TradeUiState::default();
    // A new session never starts from the previous merchant's rows.
    rows.clear();
    let (Some((merchant_entity, Ok(merchant))), Ok((player, bag))) = (
        active.0.map(|entity| (entity, merchants.get(entity))),
        players.single(),
    ) else {
        return;
    };
    sync_rows(
        &mut rows,
        &items,
        (merchant_entity, &merchant),
        (player, &bag),
    );
    if let Some((side, item)) = rows
        .first(TradeSide::Merchant)
        .or_else(|| rows.first(TradeSide::Player))
    {
        ui.select(side, item);
        ui.focus = TradeControl::Row(side, item);
    }
}

fn open(
    active: Res<ActiveMerchant>,
    bindings: Res<Keybinds>,
    players: Query<(Entity, &Player, &Transform), Without<Dead>>,
    merchants: Query<(&Merchant, &Name, &Transform, Option<&Speaker>), Without<Dead>>,
    spatial: SpatialQuery,
    ui: Res<TradeUiState>,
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
        (player.area == AreaId::NivalisBasin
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
                        for (side, title, price_header) in [
                            (TradeSide::Merchant, "Merchant stock", "Buy"),
                            (TradeSide::Player, "Your backpack", "Sell"),
                        ] {
                            let focused = match ui.focus {
                                TradeControl::Row(focused, item) if focused == side => Some(item),
                                _ => None,
                            };
                            spawn_pane(lists, side, title, price_header, PendingReveal(focused));
                        }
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
                        TradePanelText,
                        Text::default(),
                        text_style(16.0),
                        Pickable::IGNORE,
                    ));
                    right.spawn((
                        TradeText::MerchantPurse,
                        TradePanelText,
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
    parent: &mut ChildSpawnerCommands,
    side: TradeSide,
    title: &'static str,
    price_header: &'static str,
    reveal: PendingReveal<ItemKind>,
) {
    parent
        .spawn((TradePane, side, reveal, scrollable_pane(percent(49))))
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
                TradeRowList {
                    side,
                    rows: Vec::new(),
                    source: None,
                },
                TradeText::Empty(side),
                Text::default(),
                text_style(16.0),
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    ..default()
                },
            ));
        });
}

fn row_cells(row: &mut ChildSpawnerCommands, cells: [(Text, Option<TradeText>); 3]) -> [Entity; 3] {
    let mut entities = [Entity::PLACEHOLDER; 3];
    for (index, ((text, marker), width)) in cells.into_iter().zip([56.0, 16.0, 28.0]).enumerate() {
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
        entities[index] = entity.id();
    }
    entities
}

fn spawn_trade_row(
    commands: &mut Commands,
    items: &Items,
    charm: PriceMultiplier,
    side: TradeSide,
    entry: TradeEntry,
) -> TradeRowHandle {
    let item = entry.item;
    let price = row_price_text(items, item, side, charm);
    let mut row = commands.spawn((
        TradeControl::Row(side, item),
        button(),
        BorderColor::all(MENU_IDLE_BORDER),
        RowAvailability(false),
    ));
    row.insert(Node {
        min_height: px(34),
        padding: UiRect::axes(px(12), px(6)),
        border: UiRect::all(px(1)),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    row.observe(click);
    let root = row.id();
    let mut cells = None;
    row.with_children(|row| {
        cells = Some(row_cells(
            row,
            [
                (
                    Text::new(items[item].name()),
                    Some(TradeText::RowLabel(side, item)),
                ),
                (
                    Text::new(format!("x{}", entry.available)),
                    Some(TradeText::RowQty(side, item)),
                ),
                (Text::new(price), Some(TradeText::RowPrice(side, item))),
            ],
        ));
    });
    let [label, quantity, price] = cells.expect("row cells were just spawned");
    TradeRowHandle {
        root,
        label,
        quantity,
        price,
    }
}

fn row_price_text(
    items: &Items,
    item: ItemKind,
    side: TradeSide,
    charm: PriceMultiplier,
) -> String {
    match item_prices(items, item, charm) {
        Some(prices) => match side {
            TradeSide::Merchant => format!("{} scrip", prices.buy),
            TradeSide::Player => format!("{} scrip", prices.sell),
        },
        None => "Not tradable".into(),
    }
}

fn sync_row_views(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<Ref<Merchant>, Without<Dead>>,
    players: Query<(Entity, Ref<Inventory>, Ref<PriceMultiplier>), (With<Player>, Without<Dead>)>,
    rows: Res<TradeRows>,
    mut lists: Query<(Entity, &mut TradeRowList)>,
    mut texts: Query<&mut Text>,
    mut commands: Commands,
) {
    let (Some((merchant_entity, Ok(merchant))), Ok((player, bag, charm))) = (
        active.0.map(|entity| (entity, merchants.get(entity))),
        players.single(),
    ) else {
        return;
    };
    let source = RowValueSource {
        merchant: merchant_entity,
        player,
        items: items.last_changed(),
        stock: merchant.last_changed(),
        bag: bag.last_changed(),
        charm: charm.last_changed(),
    };
    let charm = *charm;

    for (container, mut list) in &mut lists {
        if !list.is_added() && list.source == Some(source) {
            continue;
        }
        let side = list.side;
        let entries = rows.side(side).to_vec();
        sync_row_handles(
            &mut commands,
            container,
            &mut list.rows,
            entries.iter().map(|entry| entry.item).collect(),
            [],
            |commands, item| {
                let entry = entries
                    .iter()
                    .find(|entry| entry.item == *item)
                    .copied()
                    .expect("each desired row has a projection entry");
                spawn_trade_row(commands, &items, charm, side, entry)
            },
            |handle| handle.root,
        );
        let empty_text = if entries.is_empty() {
            match side {
                TradeSide::Merchant => "Out of stock.",
                TradeSide::Player => "Your backpack is empty.",
            }
        } else {
            ""
        };
        if let Ok(mut text) = texts.get_mut(container) {
            text.set_if_neq(Text::new(empty_text));
        }
        for ((item, handle), entry) in list.rows.iter().zip(entries) {
            if let Ok(mut text) = texts.get_mut(handle.label) {
                text.set_if_neq(Text::new(items[*item].name()));
            }
            if let Ok(mut text) = texts.get_mut(handle.quantity) {
                text.set_if_neq(Text::new(format!("x{}", entry.available)));
            }
            if let Ok(mut text) = texts.get_mut(handle.price) {
                text.set_if_neq(Text::new(row_price_text(&items, *item, side, charm)));
            }
        }
        list.source = Some(source);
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
                TradePanelText,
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
                    TradePanelText,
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
                    (
                        TradeText::ConfirmLabel,
                        TradePanelText,
                        Text::new("Trade"),
                    ),
                    16.0,
                );
            });
            bar.spawn((
                TradeText::Status,
                TradePanelText,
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
        .spawn((
            control,
            FixedControl,
            button(),
            BorderColor::all(MENU_IDLE_BORDER),
        ))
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
    rows: &'a TradeRows,
    ui: &TradeUiState,
) -> impl Iterator<Item = TradeControl> + 'a {
    let side = ui.active_side;
    let bar = ui.selected.is_some().then_some([
        TradeControl::DecreaseQty,
        TradeControl::IncreaseQty,
        TradeControl::Confirm,
    ]);
    rows.side(side)
        .iter()
        .map(move |row| TradeControl::Row(side, row.item))
        .chain(bar.into_iter().flatten())
        .chain(std::iter::once(TradeControl::Close))
}

type RevealRequests<'w, 's> =
    Query<'w, 's, (&'static TradeSide, &'static mut PendingReveal<ItemKind>), With<TradePane>>;

/// Ask the pane holding a focused row to show it after the next layout.
/// Other controls sit outside the panes and move neither.
fn request_reveal(focus: TradeControl, panes: &mut RevealRequests) {
    let TradeControl::Row(side, item) = focus else {
        return;
    };
    for (&pane_side, mut reveal) in panes {
        if pane_side == side {
            reveal.0 = Some(item);
        }
    }
}

fn reconcile_selection(
    items: Res<Items>,
    active: Res<ActiveMerchant>,
    merchants: Query<Ref<Merchant>, Without<Dead>>,
    players: Query<(Entity, Ref<Inventory>), (With<Player>, Without<Dead>)>,
    mut rows: ResMut<TradeRows>,
    mut ui: ResMut<TradeUiState>,
    mut panes: RevealRequests,
    mut next: ResMut<NextState<GameState>>,
) {
    let (Some((merchant_entity, Ok(merchant))), Ok((player, bag))) = (
        active.0.map(|entity| (entity, merchants.get(entity))),
        players.single(),
    ) else {
        next.set(GameState::Playing);
        return;
    };
    sync_rows(
        &mut rows,
        &items,
        (merchant_entity, &merchant),
        (player, &bag),
    );
    let focus = ui.focus;
    repair_selection(&rows, &mut ui);
    if ui.focus != focus {
        request_reveal(ui.focus, &mut panes);
    }
}

/// Keep the selection, quantity, and focus valid for the current rows.
/// Writes only on a real change: a no-op mutable write would mark
/// `TradeUiState` changed every frame and defeat the guards in
/// `refresh_views` and `refresh_styles`.
fn repair_selection(rows: &TradeRows, ui: &mut ResMut<TradeUiState>) {
    let surviving = ui
        .selected
        .map(|(side, item)| rows.available(side, item))
        .filter(|&available| available > 0);
    if let Some(available) = surviving {
        let clamped = ui.quantity.clamp(1, available);
        if ui.quantity != clamped {
            ui.quantity = clamped;
        }
    } else {
        let side = ui.selected.map_or(ui.active_side, |(side, _)| side);
        let replacement = rows.first(side).or_else(|| rows.first(other_side(side)));
        if replacement.is_some() || ui.selected.is_some() {
            if let Some((next_side, _)) = replacement {
                ui.active_side = next_side;
            }
            ui.selected = replacement;
            ui.quantity = 1;
        }
    }

    if !navigable_controls(rows, ui).any(|control| control == ui.focus) {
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
    if let TradeControl::Row(side, item) = control
        && available_for(side, item, merchant, bag) == 0
    {
        return;
    }
    // Clicking a control selects it, like the other menus: the next
    // keyboard navigation continues from the clicked control even when
    // the pointer never moved over it. Row activation still moves focus
    // to Confirm inside activate_control.
    ui.focus = control;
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
    rows: Res<TradeRows>,
    mut ui: ResMut<TradeUiState>,
    mut panes: RevealRequests,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
    mut controls: Local<Vec<TradeControl>>,
) {
    if !matches!(*next, NextState::Unchanged) {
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

    let focus = ui.focus;
    let direction = menu_direction(&bindings, &keys);
    if direction != 0 {
        controls.clear();
        controls.extend(navigable_controls(&rows, &ui));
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
            step_horizontal(horizontal, &rows, &mut ui);
        }
    }
    if ui.focus != focus {
        request_reveal(ui.focus, &mut panes);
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

fn step_horizontal(direction: isize, rows: &TradeRows, ui: &mut TradeUiState) {
    match ui.focus {
        TradeControl::Row(side, _) => {
            let target = other_side(side);
            if let Some((_, item)) = rows.first(target) {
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
    mut pointer: crate::menu_ui::MenuPointer,
    mut ui: ResMut<TradeUiState>,
    controls: Query<&TradeControl>,
    rows: Res<TradeRows>,
) {
    // A row that left the current pane is not a target.
    let target = pointer.target(|entity| {
        let control = *controls.get(entity).ok()?;
        navigable_controls(&rows, &ui)
            .any(|live| live == control)
            .then_some(control)
    });
    if let Some(control) = target
        && ui.focus != control
    {
        ui.focus = control;
    }
}

/// Whether anything that prices or permits a trade changed.
fn trade_economy_changed(
    items: &Res<Items>,
    active: &Res<ActiveMerchant>,
    merchant: Ref<Merchant>,
    bag: Ref<Inventory>,
    scrip: Ref<Scrip>,
    charm: Ref<PriceMultiplier>,
) -> bool {
    items.is_changed()
        || active.is_changed()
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
    mut texts: Query<(&TradeText, &mut Text), With<TradePanelText>>,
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
    if !trade_economy_changed(&items, &active, merchant, bag, scrip, charm) && !ui.is_changed() {
        return;
    }
    let (merchant, bag, scrip, charm) = (&*merchant, &*bag, *scrip, *charm);

    for (&kind, mut text) in &mut texts {
        let next_text = match kind {
            TradeText::Header => continue,
            TradeText::PlayerScrip => format!("Your scrip: {}", scrip.get()),
            TradeText::MerchantPurse => format!("Merchant purse: {}", merchant.purse()),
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
            TradeText::Empty(_)
            | TradeText::RowLabel(_, _)
            | TradeText::RowQty(_, _)
            | TradeText::RowPrice(_, _) => continue,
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
    lists: Query<Ref<TradeRowList>>,
    mut row_styles: Query<
        (&mut RowAvailability, &mut BorderColor, &mut BackgroundColor),
        Without<FixedControl>,
    >,
    mut fixed_styles: Query<
        (&TradeControl, &mut BorderColor, &mut BackgroundColor),
        With<FixedControl>,
    >,
    mut presented: Local<Option<Presented>>,
) {
    let (Some(merchant), Ok((bag, scrip, charm))) = (
        active.0.and_then(|entity| merchants.get(entity).ok()),
        players.single(),
    ) else {
        return;
    };
    // A changed list may hold new rows, which have no availability yet.
    let availability_stale = trade_economy_changed(&items, &active, merchant, bag, scrip, charm)
        || lists.iter().any(|list| list.is_changed());
    if !availability_stale && !ui.is_changed() {
        return;
    }
    let (merchant, bag, scrip, charm) = (&*merchant, &*bag, *scrip, *charm);
    let current = Presented {
        focus: ui.focus,
        selected: ui.selected,
    };
    let previous = presented.replace(current).unwrap_or(current);
    let focus_moved = previous.focus != current.focus;
    let selection_moved = previous.selected != current.selected;

    for list in &lists {
        let side = list.side;
        for &(item, handle) in &list.rows {
            let control = TradeControl::Row(side, item);
            let key = Some((side, item));
            let affected = availability_stale
                || (focus_moved && (control == previous.focus || control == current.focus))
                || (selection_moved && (key == previous.selected || key == current.selected));
            if !affected {
                continue;
            }
            let Ok((mut availability, mut border, mut background)) =
                row_styles.get_mut(handle.root)
            else {
                continue;
            };
            if availability_stale {
                availability.0 =
                    preview_trade(side, item, 1, merchant, &items, charm, bag, scrip).is_ok();
            }
            border.set_if_neq(control_border(control, &ui));
            background.set_if_neq(BackgroundColor(if !availability.0 {
                DISABLED
            } else if ui.selected == key {
                SELECTED
            } else {
                BUTTON
            }));
        }
    }

    for (&control, mut border, mut background) in &mut fixed_styles {
        let enabled = match control {
            TradeControl::DecreaseQty => ui.selected.is_some() && ui.quantity > 1,
            TradeControl::IncreaseQty => ui
                .selected
                .is_some_and(|(side, item)| ui.quantity < available_for(side, item, merchant, bag)),
            TradeControl::Confirm => ui.selected.is_some_and(|(side, item)| {
                preview_trade(side, item, ui.quantity, merchant, &items, charm, bag, scrip).is_ok()
            }),
            TradeControl::Close | TradeControl::Row(..) => true,
        };
        border.set_if_neq(control_border(control, &ui));
        background.set_if_neq(BackgroundColor(if enabled { BUTTON } else { DISABLED }));
    }
}

fn control_border(control: TradeControl, ui: &TradeUiState) -> BorderColor {
    BorderColor::all(if control == ui.focus {
        MENU_SELECTED_BORDER
    } else {
        MENU_IDLE_BORDER
    })
}

/// The only wheel writer. A gesture over a pane also drops its pending reveal.
fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut panes: Query<
        (
            &ComputedNode,
            &RelativeCursorPosition,
            &mut ScrollPosition,
            &mut PendingReveal<ItemKind>,
        ),
        With<TradePane>,
    >,
) {
    if wheel.delta.y != 0.0 {
        for (node, cursor, mut position, mut reveal) in &mut panes {
            scroll_hovered(wheel.delta.y, cursor, node, &mut position);
            if cursor.cursor_over() {
                reveal.0 = None;
            }
        }
    }
}

/// Keep each pane inside its current range, then serve its pending reveal
/// from this frame's layout.
fn follow_focus(
    ui: Res<TradeUiState>,
    lists: Query<&TradeRowList>,
    mut panes: Query<
        (
            &TradeSide,
            &ComputedNode,
            &UiGlobalTransform,
            &mut ScrollPosition,
            &mut PendingReveal<ItemKind>,
        ),
        With<TradePane>,
    >,
    nodes: Query<(&ComputedNode, &UiGlobalTransform)>,
) {
    for (&side, pane, pane_transform, mut position, mut reveal) in &mut panes {
        if pane.size().y <= 0.0 {
            continue;
        }
        let clamped = position.0.y.min(scroll_range_y(pane));
        if clamped != position.0.y {
            position.0.y = clamped;
        }
        let Some(item) = reveal.0 else {
            continue;
        };
        let row = (ui.focus == TradeControl::Row(side, item))
            .then(|| {
                lists
                    .iter()
                    .filter(|list| list.side == side)
                    .flat_map(|list| &list.rows)
                    .find(|(key, _)| *key == item)
            })
            .flatten();
        let Some(&(_, handle)) = row else {
            reveal.0 = None;
            continue;
        };
        if let Ok((node, transform)) = nodes.get(handle.root)
            && reveal_row(pane, pane_transform, &mut position, node, transform)
        {
            reveal.0 = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::mouse::AccumulatedMouseScroll;
    use plutonian_game::{
        attributes::PriceMultiplier,
        content::test_items,
        interaction::pointer_click,
        player::PlayerWorldExt as _,
        save::RespawnClock,
        test_app::{base_app, finish_app, spawn_player, spawn_static_floor},
        trading::TradingPlugin,
    };
    use plutonian_game::{dialogue::Dialogue, pause::PauseInputSystems};
    use std::{collections::BTreeMap, time::Duration};

    fn trade_app(
        scrip: u64,
        bag_items: &[(ItemKind, u32)],
        merchant_stock: BTreeMap<ItemKind, u32>,
        merchant_purse: u64,
        charm_rank: u8,
    ) -> (App, Entity, Entity) {
        trade_app_with(
            |_| {},
            scrip,
            bag_items,
            merchant_stock,
            merchant_purse,
            charm_rank,
        )
    }

    fn trade_app_with(
        configure: impl FnOnce(&mut App),
        scrip: u64,
        bag_items: &[(ItemKind, u32)],
        merchant_stock: BTreeMap<ItemKind, u32>,
        merchant_purse: u64,
        charm_rank: u8,
    ) -> (App, Entity, Entity) {
        let mut app = base_app(Duration::from_secs_f32(1.0 / 60.0));
        configure(&mut app);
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
                Merchant::new(
                    plutonian_game::content::ShopId::new("tovan"),
                    merchant_stock,
                    merchant_purse,
                ),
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

    fn control_entity(app: &mut App, target: TradeControl) -> Entity {
        let world = app.world_mut();
        let mut controls = world.query::<(Entity, &TradeControl)>();
        controls
            .iter(world)
            .find(|(_, control)| **control == target)
            .map(|(entity, _)| entity)
            .expect("trade control exists")
    }

    fn click_control(app: &mut App, target: TradeControl) {
        let entity = control_entity(app, target);
        app.world_mut().trigger(pointer_click(entity));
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

    fn has_row(app: &mut App, side: TradeSide, item: ItemKind) -> bool {
        let world = app.world_mut();
        let mut controls = world.query::<&TradeControl>();
        controls
            .iter(world)
            .any(|control| *control == TradeControl::Row(side, item))
    }

    #[test]
    fn keyboard_pass_buys_quantity_and_sells_through_trading_transactions() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 5), (ItemKind::MethaneIce, 4)]);
        let (mut app, _player, _merchant) =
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
        // Sell through mouse clicks: row select resets quantity to 1,
        // one IncreaseQty click brings it to 2, Confirm sells.
        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Player, ItemKind::WormMeat),
        );
        click_control(&mut app, TradeControl::IncreaseQty);
        click_control(&mut app, TradeControl::Confirm);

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
        click_control(&mut app, TradeControl::Close);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );

        depletion_moves_items_across_panes_and_keeps_trading();
    }

    /// Second phase of the keyboard pass: run stacks and copies out on both sides.
    fn depletion_moves_items_across_panes_and_keeps_trading() {
        let sword = ItemKind::Shortsword;
        let (mut app, _player, merchant) = trade_app(
            1_000,
            &[(sword, 2), (ItemKind::Battery, 1)],
            BTreeMap::from([(ItemKind::Scrap, 1)]),
            1_000,
            10,
        );
        let changed_items = test_items().with_test_base_value(sword, 10);
        let sword_prices = item_prices(&changed_items, sword, PriceMultiplier::for_rank(10))
            .expect("Shortsword is tradable in this fixture");
        app.insert_resource(changed_items);
        app.update();
        let selected = |app: &App| app.world().resource::<TradeUiState>().selected();
        assert_eq!(
            text_of(&mut app, TradeText::RowQty(TradeSide::Player, sword)),
            "x2",
            "separate copies share one total"
        );
        assert_eq!(
            text_of(&mut app, TradeText::RowPrice(TradeSide::Player, sword)),
            format!("{} scrip", sword_prices.sell),
            "catalog changes patch retained row prices"
        );

        // Buying the last Scrap empties the merchant, so selection crosses over
        // to the untradable Battery, which explains its refusal.
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(selected(&app), Some((TradeSide::Player, ItemKind::Battery)));
        assert!(!has_row(&mut app, TradeSide::Merchant, ItemKind::Scrap));
        assert!(has_row(&mut app, TradeSide::Player, ItemKind::Scrap));
        assert_eq!(
            text_of(&mut app, TradeText::Empty(TradeSide::Merchant)),
            "Out of stock."
        );
        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Player, ItemKind::Battery),
        );
        click_control(&mut app, TradeControl::Confirm);
        assert!(text_of(&mut app, TradeText::Status).contains("cannot be traded"));

        // Selling both copies moves them to the merchant's pane.
        click_control(&mut app, TradeControl::Row(TradeSide::Player, sword));
        click_control(&mut app, TradeControl::IncreaseQty);
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(app.world().actor_data::<Inventory>().count(sword), 0);
        assert_eq!(
            app.world()
                .get::<Merchant>(merchant)
                .expect("merchant")
                .stock_of(sword),
            2
        );
        assert!(!has_row(&mut app, TradeSide::Player, sword));
        assert!(has_row(&mut app, TradeSide::Merchant, sword));
        assert_eq!(text_of(&mut app, TradeText::Empty(TradeSide::Merchant)), "");

        // Back up to a row, cross to the restocked pane, and trade again.
        for _ in 0..3 {
            press_key(&mut app, KeyCode::KeyW);
        }
        press_key(&mut app, KeyCode::KeyD);
        assert_eq!(selected(&app), Some((TradeSide::Merchant, sword)));
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().actor_data::<Inventory>().count(sword), 1);
    }

    #[test]
    fn displayed_prices_match_charm_scaled_trading_prices() {
        let stock = BTreeMap::from([(ItemKind::MethanePouch, 2), (ItemKind::Scrap, 2)]);
        let (mut app, player, _merchant) =
            trade_app(500, &[(ItemKind::Mycelium, 2)], stock, 300, 50);

        let charm = PriceMultiplier::for_rank(50);
        let scrap = item_prices(test_items(), ItemKind::Scrap, charm).expect("Scrap");

        assert_eq!(
            text_of(
                &mut app,
                TradeText::RowPrice(TradeSide::Merchant, ItemKind::Scrap)
            ),
            format!("{} scrip", scrap.buy)
        );
        assert!(
            text_of(&mut app, TradeText::Summary)
                .contains(&format!("Buy {} scrip each", scrap.buy))
        );

        let updated_charm = PriceMultiplier::for_rank(90);
        app.world_mut().entity_mut(player).insert(updated_charm);
        app.update();
        let updated_prices =
            item_prices(test_items(), ItemKind::Scrap, updated_charm).expect("Scrap is tradable");
        assert_eq!(
            text_of(
                &mut app,
                TradeText::RowPrice(TradeSide::Merchant, ItemKind::Scrap)
            ),
            format!("{} scrip", updated_prices.buy),
            "charm changes patch retained row prices"
        );
    }

    #[test]
    fn hover_sync_respects_parked_pointer_guard() {
        let stock = BTreeMap::from([(ItemKind::Scrap, 2), (ItemKind::MethaneIce, 2)]);
        let (mut app, _player, merchant) = trade_app(500, &[], stock, 200, 10);

        let close_entity = control_entity(&mut app, TradeControl::Close);

        app.world_mut().resource_mut::<TradeUiState>().focus = TradeControl::Confirm;
        app.world_mut()
            .entity_mut(close_entity)
            .insert(bevy::picking::hover::PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Confirm
        );
        crate::menu_ui::move_pointer(&mut app, close_entity);
        app.update();
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::Close
        );

        // Regression for click-without-move: clicking a control selects it
        // even when the pointer never moved over it (parked pointer, or
        // layout moved it under the pointer), so the next keyboard
        // navigation continues from the clicked control.
        click_control(&mut app, TradeControl::IncreaseQty);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::IncreaseQty
        );
        assert_eq!(app.world().resource::<TradeUiState>().quantity(), 2);
        click_control(&mut app, TradeControl::DecreaseQty);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::DecreaseQty
        );
        assert_eq!(app.world().resource::<TradeUiState>().quantity(), 1);

        // Hovering another row moves focus, not the pending purchase.
        click_control(&mut app, TradeControl::IncreaseQty);
        let pending = app.world().resource::<TradeUiState>().selected();
        let (_, pending_item) = pending.expect("a purchase is pending");
        let other_item = if pending_item == ItemKind::Scrap {
            ItemKind::MethaneIce
        } else {
            ItemKind::Scrap
        };
        let other = TradeControl::Row(TradeSide::Merchant, other_item);
        let other_entity = control_entity(&mut app, other);
        crate::menu_ui::move_pointer(&mut app, other_entity);
        app.update();
        let ui = app.world().resource::<TradeUiState>();
        assert_eq!(ui.focus(), other);
        assert_eq!(ui.selected(), pending);
        assert_eq!(ui.quantity(), 2);

        // Removing the focused item returns focus to the pending row,
        // and a late move over the removed row is ignored.
        app.world_mut().entity_mut(merchant).insert(Merchant::new(
            plutonian_game::content::ShopId::new("tovan"),
            BTreeMap::from([(pending_item, 2)]),
            200,
        ));
        app.update();
        crate::menu_ui::move_pointer(&mut app, other_entity);
        app.update();
        let ui = app.world().resource::<TradeUiState>();
        let pending_row = TradeControl::Row(TradeSide::Merchant, pending_item);
        assert_eq!(ui.focus(), pending_row);
        assert_eq!(ui.selected(), pending);
        assert_eq!(ui.quantity(), 2);

        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(
            app.world().resource::<TradeUiState>().focus(),
            TradeControl::DecreaseQty
        );
    }

    #[test]
    fn selling_funds_a_refused_purchase_and_drains_the_purse() {
        let items = test_items()
            .with_test_base_value(ItemKind::WormMeat, 20)
            .with_test_base_value(ItemKind::Scrap, 1);
        let charm = PriceMultiplier::for_rank(10);
        let price = |item| item_prices(&items, item, charm).expect("fixture item is tradable");
        let (sale, cost) = (price(ItemKind::WormMeat).sell, price(ItemKind::Scrap).buy);
        assert!(sale >= cost, "one sale must fund the purchase");
        let (mut app, _player, _merchant) = trade_app(
            0,
            &[(ItemKind::WormMeat, 2)],
            BTreeMap::from([(ItemKind::Scrap, 1)]),
            sale,
            10,
        );
        app.insert_resource(items);
        app.update();
        let scrap = TradeControl::Row(TradeSide::Merchant, ItemKind::Scrap);
        let meat = TradeControl::Row(TradeSide::Player, ItemKind::WormMeat);

        click_control(&mut app, TradeControl::Confirm);
        assert!(text_of(&mut app, TradeText::Status).contains("need"));

        click_control(&mut app, meat);
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(app.world().actor_data::<Scrip>().get(), sale);

        // The purse is now empty, so the second sale is refused.
        click_control(&mut app, meat);
        assert!(text_of(&mut app, TradeText::Status).contains("merchant purse"));
        click_control(&mut app, TradeControl::IncreaseQty);
        assert_eq!(app.world().resource::<TradeUiState>().quantity(), 1);
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(app.world().actor_data::<Scrip>().get(), sale);

        click_control(&mut app, scrap);
        assert_eq!(text_of(&mut app, TradeText::Status), "");
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(app.world().actor_data::<Scrip>().get(), sale - cost);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(ItemKind::Scrap),
            1
        );
    }

    #[test]
    fn unavailable_actions_show_reason_without_mutating() {
        let stock = BTreeMap::from([(ItemKind::MethanePouch, 2)]);
        let (mut app, _player, merchant) = trade_app(
            1,
            &[
                (ItemKind::Mycelium, 1),
                (ItemKind::Battery, 1),
                (ItemKind::WormMeat, 1),
            ],
            stock,
            2,
            10,
        );
        app.insert_resource(test_items().with_test_base_value(ItemKind::WormMeat, 1));
        app.update();

        // Insufficient player scrip for MethanePouch.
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
        assert!(text_of(&mut app, TradeText::Status).contains("cannot be traded"));
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            1
        );

        // A valid choice remains usable after the unavailable options.
        click_control(
            &mut app,
            TradeControl::Row(TradeSide::Player, ItemKind::WormMeat),
        );
        click_control(&mut app, TradeControl::Confirm);
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::WormMeat),
            0
        );
        assert_eq!(
            app.world()
                .get::<Merchant>(merchant)
                .expect("merchant")
                .stock_of(ItemKind::WormMeat),
            1
        );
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

    #[test]
    fn closing_keys_beat_a_simultaneous_confirm() {
        for exit in [KeyCode::Escape, KeyCode::Tab] {
            let stock = BTreeMap::from([(ItemKind::Scrap, 5)]);
            let (mut app, _player, _merchant) = trade_app_with(
                |app| {
                    app.init_resource::<Dialogue>()
                        .add_systems(PreUpdate, crate::ui::pause.in_set(PauseInputSystems));
                },
                500,
                &[],
                stock,
                200,
                10,
            );
            press_key(&mut app, KeyCode::Enter);
            assert_eq!(
                app.world().resource::<TradeUiState>().focus(),
                TradeControl::Confirm
            );

            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(exit);
            keys.press(KeyCode::Enter);
            app.update();

            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::Playing,
                "{exit:?}"
            );
            assert_eq!(app.world().actor_data::<Scrip>().get(), 500, "{exit:?}");
        }
    }

    fn add_ui_layout(app: &mut App) {
        app.add_plugins((
            bevy::picking::DefaultPickingPlugins,
            bevy::ui::UiPlugin,
            bevy::text::TextPlugin,
            bevy::camera::visibility::VisibilityPlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<bevy::image::Image>()
        .init_asset::<bevy::image::TextureAtlasLayout>()
        .init_resource::<bevy::input::touch::Touches>()
        .add_message::<bevy::input::touch::TouchInput>()
        .add_message::<bevy::window::WindowEvent>();
        app.world_mut().spawn((
            Window {
                resolution: bevy::window::WindowResolution::new(1280, 800),
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        app.world_mut().spawn((
            Camera3d::default(),
            Camera {
                viewport: Some(bevy::camera::Viewport {
                    physical_size: UVec2::new(1280, 800),
                    ..default()
                }),
                ..default()
            },
        ));
    }

    fn pane_entity(app: &mut App, side: TradeSide) -> Entity {
        let world = app.world_mut();
        let mut panes = world.query_filtered::<(Entity, &TradeSide), With<TradePane>>();
        panes
            .iter(world)
            .find(|(_, pane)| **pane == side)
            .map(|(entity, _)| entity)
            .expect("trade pane exists")
    }

    fn offset(app: &mut App, side: TradeSide) -> f32 {
        let pane = pane_entity(app, side);
        app.world()
            .get::<ScrollPosition>(pane)
            .expect("pane scrolls")
            .0
            .y
    }

    fn assert_focused_row_in_view(app: &mut App) {
        // One frame draws the offset written after the previous layout.
        app.update();
        let TradeControl::Row(side, item) = app.world().resource::<TradeUiState>().focus() else {
            panic!("a row has focus");
        };
        let pane = pane_entity(app, side);
        let row = control_entity(app, TradeControl::Row(side, item));
        let edges = |entity| {
            let node = app.world().get::<ComputedNode>(entity).expect("laid out");
            let center = app
                .world()
                .get::<UiGlobalTransform>(entity)
                .expect("placed")
                .translation
                .y;
            (center - node.size().y * 0.5, center + node.size().y * 0.5)
        };
        let ((pane_top, pane_bottom), (top, bottom)) = (edges(pane), edges(row));
        assert!(
            top >= pane_top - 1.0 && bottom <= pane_bottom + 1.0,
            "{side:?} {item:?} row {top}..{bottom} outside pane {pane_top}..{pane_bottom}"
        );
    }

    #[test]
    fn keyboard_focus_scrolls_only_its_own_pane_and_manual_scroll_persists() {
        let kinds: Vec<ItemKind> = test_items().ids().collect();
        let stock: BTreeMap<_, _> = kinds.iter().map(|&item| (item, 1)).collect();
        let bag = [
            (ItemKind::Scrap, 1),
            (ItemKind::WormMeat, 1),
            (ItemKind::Mycelium, 1),
            (ItemKind::Battery, 1),
            (ItemKind::MethaneIce, 1),
            (ItemKind::Shortsword, 1),
        ];
        let (mut app, _player, merchant) =
            trade_app_with(add_ui_layout, 1_000_000, &bag, stock, 1_000_000, 10);
        for side in [TradeSide::Merchant, TradeSide::Player] {
            let pane = pane_entity(&mut app, side);
            app.world_mut()
                .get_mut::<Node>(pane)
                .expect("pane node")
                .max_height = px(160);
        }
        app.update();

        let rows = app.world().resource::<TradeRows>().merchant.len();
        for _ in 1..rows {
            press_key(&mut app, KeyCode::KeyS);
            assert_focused_row_in_view(&mut app);
        }
        let merchant_offset = offset(&mut app, TradeSide::Merchant);
        assert!(merchant_offset > 0.0, "the fixture overflows its pane");

        press_key(&mut app, KeyCode::KeyD);
        for _ in 0..3 {
            press_key(&mut app, KeyCode::KeyS);
        }
        assert_focused_row_in_view(&mut app);
        assert_eq!(offset(&mut app, TradeSide::Merchant), merchant_offset);
        let player_offset = offset(&mut app, TradeSide::Player);

        // Through the bar and Close, which move neither pane.
        press_key(&mut app, KeyCode::KeyW);
        press_key(&mut app, KeyCode::KeyS);
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::KeyA);
        assert_eq!(offset(&mut app, TradeSide::Player), player_offset);
        assert_eq!(offset(&mut app, TradeSide::Merchant), merchant_offset);

        // Wrap from Close back to the first row of the active pane.
        while app.world().resource::<TradeUiState>().focus() != TradeControl::Close {
            press_key(&mut app, KeyCode::KeyS);
        }
        press_key(&mut app, KeyCode::KeyS);
        assert_focused_row_in_view(&mut app);

        // The wheel beats a reveal requested in the same frame,
        // and idle frames leave the manual position alone.
        let pane = pane_entity(&mut app, TradeSide::Player);
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(pane)
            .expect("pane tracks the pointer")
            .cursor_over = true;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyS);
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, -100.0);
        // Picking would otherwise overwrite the pointer and wheel state.
        app.world_mut().run_schedule(Update);
        app.world_mut().run_schedule(PostUpdate);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::ZERO;
        let manual = offset(&mut app, TradeSide::Player);
        app.update();
        app.update();
        assert_eq!(offset(&mut app, TradeSide::Player), manual);
        press_key(&mut app, KeyCode::KeyS);
        assert_focused_row_in_view(&mut app);

        // Removing rows leaves no offset past the new end.
        app.world_mut().entity_mut(merchant).insert(Merchant::new(
            plutonian_game::content::ShopId::new("tovan"),
            BTreeMap::from([(ItemKind::Scrap, 1)]),
            1_000_000,
        ));
        app.update();
        app.update();
        assert_eq!(offset(&mut app, TradeSide::Merchant), 0.0);

        // Keyboard activation acts on the revealed row.
        let selected = app.world().resource::<TradeUiState>().selected();
        let Some((TradeSide::Player, item)) = selected else {
            panic!("a backpack row is selected, not {selected:?}");
        };
        let carried = app.world().actor_data::<Inventory>().count(item);
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().actor_data::<Inventory>().count(item),
            carried - 1
        );
    }
}
