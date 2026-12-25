use super::{
    BAR_TRACK_COLOR, HUD_SLOT_BG_ALPHA, HUD_TEXT_BACKING, STATUS_BAR_STACK_HEIGHT_PX,
    bottom_hud_side_spacer, bottom_hud_track_spacer, hud_slot_glyph, hud_slot_node,
    spawn_bottom_hud_row, text_style,
};
use bevy::prelude::*;
use plutonian_game::player_menu::PlayerMenu;
use plutonian_game::{
    GameState,
    attributes::AttributeRanks,
    combat::{CombatSystems, Dead},
    content::Items,
    dialogue::Dialogue,
    equipment::{Equipment, Handedness},
    interaction::InteractionSystems,
    inventory::{Inventory, ItemKind},
    player::Player,
    ranged::{Aiming, RangedCycle, RangedPhase},
    save::BedSaveSet,
    weapon::{Hand, WeaponStance},
};

/// Fixed horizontal space reserved to the right of the pool bars for a future
/// right-hand consumable slot so the ranged weapon icons keep their position.
const RIGHT_SLOT_RESERVE_PX: f32 = 124.0;
/// Square side length for one-handed ranged icons, matching the 3 pool bars.
const ICON_SIZE_PX: f32 = STATUS_BAR_STACK_HEIGHT_PX;
/// Horizontal padding between the two one-handed squares when dual wielding.
const DUAL_WIELD_GAP_PX: f32 = 6.0;
/// Width of the two-handed icon: exact same total footprint as two one-handed
/// squares plus the gap between them.
const TWO_HAND_WIDTH_PX: f32 = ICON_SIZE_PX * 2.0 + DUAL_WIELD_GAP_PX;
const HOLSTERED_ALPHA: f32 = 0.48;
/// Gap between the ranged icons and the pouch readout beside them.
const AMMO_TEXT_GAP_PX: f32 = 8.0;
const AMMO_TEXT_SIZE_PX: f32 = 16.0;
const LOADED_BORDER: Color = Color::srgb(0.36, 0.78, 0.88);
const EMPTY_BORDER: Color = Color::srgb(0.42, 0.30, 0.32);
const RELOADING_BORDER: Color = Color::srgb(0.86, 0.62, 0.28);
const CROSSHAIR_EMPTY_COLOR: Color = Color::srgb(1.0, 0.42, 0.42);
const CROSSHAIR_SIZE_PX: f32 = 8.0;
const CROSSHAIR_STATUS_GAP_PX: f32 = 12.0;
const CROSSHAIR_STATUS_SIZE_PX: f32 = 16.0;
const CROSSHAIR_STATUS_HORIZONTAL_PADDING_PX: f32 = 10.0;
const CROSSHAIR_STATUS_VERTICAL_PADDING_PX: f32 = 2.0;
const CROSSHAIR_STATUS_RADIUS_PX: f32 = 3.0;
const RELOAD_FILL_COLOR: Color = Color::srgba(0.95, 0.65, 0.22, 0.30);
const RELOAD_EDGE_COLOR: Color = Color::srgba(1.0, 0.84, 0.46, 0.78);

#[derive(Component)]
pub(crate) struct CrosshairMarker;

#[derive(Component)]
pub(crate) struct CrosshairStatusText;

pub(crate) struct RangedHudPlugin;

impl Plugin for RangedHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            (refresh, (sync_crosshair, refresh_crosshair_status).chain())
                .after(InteractionSystems)
                .after(CombatSystems::Resolve)
                .after(BedSaveSet),
        );
    }
}

/// Visual chamber state of a single equipped ranged weapon slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RangedSlotState {
    Loaded,
    Empty,
    /// Reload in progress with normalized completion in `0.0..=1.0`.
    Reloading {
        progress: f32,
    },
}

impl RangedSlotState {
    fn border_color(self) -> Color {
        match self {
            Self::Loaded => LOADED_BORDER,
            Self::Empty => EMPTY_BORDER,
            Self::Reloading { .. } => RELOADING_BORDER,
        }
    }
}

/// Complete HUD readout for the player's equipped ranged weapons on one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RangedHudView {
    Hidden,
    TwoHanded {
        state: RangedSlotState,
        holstered: bool,
    },
    /// One or two one-handed ranged weapons placed by mouse button:
    /// `main` in the left square (LMB) and `off` in the right square (RMB).
    OneHanded {
        main: Option<RangedSlotState>,
        off: Option<RangedSlotState>,
        holstered: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RangedSlotKind {
    TwoHanded,
    OneHand(Hand),
}

#[derive(Resource)]
struct RangedIconAssets {
    one_hand_loaded: Handle<Image>,
    one_hand_empty: Handle<Image>,
    one_hand_reloading: Handle<Image>,
    two_hand_loaded: Handle<Image>,
    two_hand_empty: Handle<Image>,
    two_hand_reloading: Handle<Image>,
}

impl RangedIconAssets {
    fn load(assets: Option<&AssetServer>) -> Self {
        let load = |path: &'static str| assets.map_or_else(Handle::default, |s| s.load(path));
        Self {
            one_hand_loaded: load("ui/ranged_1h_loaded.png"),
            one_hand_empty: load("ui/ranged_1h_empty.png"),
            one_hand_reloading: load("ui/ranged_1h_reloading.png"),
            two_hand_loaded: load("ui/ranged_2h_loaded.png"),
            two_hand_empty: load("ui/ranged_2h_empty.png"),
            two_hand_reloading: load("ui/ranged_2h_reloading.png"),
        }
    }

    fn handle(&self, kind: RangedSlotKind, state: RangedSlotState) -> &Handle<Image> {
        match (kind, state) {
            (RangedSlotKind::TwoHanded, RangedSlotState::Loaded) => &self.two_hand_loaded,
            (RangedSlotKind::TwoHanded, RangedSlotState::Empty) => &self.two_hand_empty,
            (RangedSlotKind::TwoHanded, RangedSlotState::Reloading { .. }) => {
                &self.two_hand_reloading
            }
            (RangedSlotKind::OneHand(_), RangedSlotState::Loaded) => &self.one_hand_loaded,
            (RangedSlotKind::OneHand(_), RangedSlotState::Empty) => &self.one_hand_empty,
            (RangedSlotKind::OneHand(_), RangedSlotState::Reloading { .. }) => {
                &self.one_hand_reloading
            }
        }
    }
}

#[derive(Component)]
struct RangedHudContainer;

/// Bag count of methane pouches shown beside the ranged icons.
#[derive(Component)]
struct AmmoCountText;

/// Read the displayed pouch readout, or `None` while it is hidden.
#[cfg(test)]
pub(crate) fn displayed_pouch_label(world: &mut World) -> Option<String> {
    let (node, text) = world
        .query_filtered::<(&Node, &Text), With<AmmoCountText>>()
        .single(world)
        .expect("ammo count text");
    (node.display != Display::None).then(|| text.0.clone())
}

#[derive(Component)]
struct OneHandRow;

#[derive(Component)]
struct RangedSlotNode {
    kind: RangedSlotKind,
    fill: Entity,
    glyph: Entity,
}

/// Read the displayed state of one icon slot from the live UI components.
#[cfg(test)]
pub(crate) fn displayed_slot_label(
    world: &mut World,
    kind: RangedSlotKind,
) -> Option<&'static str> {
    let container_display = world
        .query_filtered::<&Node, With<RangedHudContainer>>()
        .single(world)
        .expect("ranged HUD container")
        .display;
    if container_display == Display::None {
        return None;
    }
    let (glyph, node_display, visibility) = world
        .query::<(&RangedSlotNode, &Node, &Visibility)>()
        .iter(world)
        .find(|(slot, ..)| slot.kind == kind)
        .map(|(slot, node, vis)| (slot.glyph, node.display, *vis))
        .expect("ranged HUD slot must exist");
    if node_display == Display::None || visibility == Visibility::Hidden {
        return None;
    }
    let image = &world
        .get::<ImageNode>(glyph)
        .expect("slot glyph image")
        .image;
    let icons = world.resource::<RangedIconAssets>();
    if image == icons.handle(kind, RangedSlotState::Loaded) {
        Some("Loaded")
    } else if image == icons.handle(kind, RangedSlotState::Empty) {
        Some("Empty")
    } else if image == icons.handle(kind, RangedSlotState::Reloading { progress: 0.0 }) {
        Some("Reloading")
    } else {
        panic!("unexpected image handle on ranged HUD slot {kind:?}")
    }
}

#[derive(Component)]
struct ReloadProgressFill;

#[derive(Component)]
struct SlotGlyph;

/// Resolve what the ranged HUD should display from the player's combat state.
pub(crate) fn resolve_hud_view(
    equipment: &Equipment,
    cycle: &RangedCycle,
    stance: WeaponStance,
    weapon_speed: f32,
    items: &Items,
) -> RangedHudView {
    let holstered = stance == WeaponStance::Holstered;
    if let Some(item) = equipment.get(Hand::Main.slot())
        && let Some((weapon, _)) = items[item].ranged()
        && weapon.handedness() == Handedness::TwoHanded
        && let Some(state) = slot_state(Hand::Main, equipment, cycle, stance, weapon_speed, items)
    {
        return RangedHudView::TwoHanded { state, holstered };
    }
    let main = slot_state(Hand::Main, equipment, cycle, stance, weapon_speed, items);
    let off = slot_state(Hand::Off, equipment, cycle, stance, weapon_speed, items);
    if main.is_none() && off.is_none() {
        RangedHudView::Hidden
    } else {
        RangedHudView::OneHanded {
            main,
            off,
            holstered,
        }
    }
}

fn slot_state(
    hand: Hand,
    equipment: &Equipment,
    cycle: &RangedCycle,
    stance: WeaponStance,
    weapon_speed: f32,
    items: &Items,
) -> Option<RangedSlotState> {
    let slot = hand.slot();
    let item = equipment.get(slot)?;
    let (_, details) = items[item].ranged()?;
    if equipment.is_loaded(slot) {
        return Some(RangedSlotState::Loaded);
    }
    if stance == WeaponStance::Drawn
        && let RangedPhase::Reloading {
            elapsed,
            item: reloading,
        } = cycle.phase(hand)
        && reloading == item
    {
        let duration = details.stats.reload_s / weapon_speed.max(f32::EPSILON);
        let progress = if duration > 0.0 {
            (elapsed / duration).clamp(0.0, 1.0)
        } else {
            1.0
        };
        return Some(RangedSlotState::Reloading { progress });
    }
    Some(RangedSlotState::Empty)
}

fn setup(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    let icons = RangedIconAssets::load(assets.as_deref());
    let two_hand_default = icons.two_hand_empty.clone();
    let one_hand_default = icons.one_hand_empty.clone();
    commands.insert_resource(icons);

    let root = spawn_bottom_hud_row(&mut commands);
    // Mirror the three centered pool bars so the ranged HUD anchors at a fixed
    // offset past the reserved right-hand slot across all window widths.
    commands.spawn((ChildOf(root), bottom_hud_side_spacer(), Pickable::IGNORE));
    commands.spawn((ChildOf(root), bottom_hud_track_spacer(), Pickable::IGNORE));
    let right = commands
        .spawn((
            ChildOf(root),
            Node {
                padding: UiRect::left(px(RIGHT_SLOT_RESERVE_PX)),
                align_items: AlignItems::Center,
                ..bottom_hud_side_spacer()
            },
            Pickable::IGNORE,
        ))
        .id();
    let container = commands
        .spawn((
            ChildOf(right),
            RangedHudContainer,
            Node {
                display: Display::None,
                width: px(TWO_HAND_WIDTH_PX),
                height: px(ICON_SIZE_PX),
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(right),
        AmmoCountText,
        Node {
            display: Display::None,
            margin: UiRect::left(px(AMMO_TEXT_GAP_PX)),
            ..default()
        },
        Text::new("Pouches: 0"),
        text_style(AMMO_TEXT_SIZE_PX),
        Pickable::IGNORE,
    ));
    spawn_slot(
        &mut commands,
        container,
        RangedSlotKind::TwoHanded,
        TWO_HAND_WIDTH_PX,
        Display::None,
        two_hand_default,
    );
    let one_hand_row = commands
        .spawn((
            ChildOf(container),
            OneHandRow,
            Node {
                display: Display::None,
                width: px(TWO_HAND_WIDTH_PX),
                height: px(ICON_SIZE_PX),
                column_gap: px(DUAL_WIELD_GAP_PX),
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    // Left square = Main hand (LMB), right square = Off hand (RMB).
    for hand in [Hand::Main, Hand::Off] {
        spawn_slot(
            &mut commands,
            one_hand_row,
            RangedSlotKind::OneHand(hand),
            ICON_SIZE_PX,
            Display::Flex,
            one_hand_default.clone(),
        );
    }
}

fn spawn_slot(
    commands: &mut Commands,
    parent: Entity,
    kind: RangedSlotKind,
    width: f32,
    display: Display,
    default_image: Handle<Image>,
) {
    let slot = commands
        .spawn((
            ChildOf(parent),
            hud_slot_node(width, display),
            BackgroundColor(BAR_TRACK_COLOR.with_alpha(HUD_SLOT_BG_ALPHA)),
            BorderColor::all(EMPTY_BORDER),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .id();
    let fill = commands
        .spawn((
            ChildOf(slot),
            ReloadProgressFill,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                bottom: px(0),
                width: percent(0),
                border: UiRect::right(px(2)),
                ..default()
            },
            BackgroundColor(RELOAD_FILL_COLOR),
            BorderColor::all(RELOAD_EDGE_COLOR),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .id();
    let glyph = commands
        .spawn((ChildOf(slot), SlotGlyph, hud_slot_glyph(default_image)))
        .id();
    commands
        .entity(slot)
        .insert(RangedSlotNode { kind, fill, glyph });
}

fn spawn_crosshair(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Ranged crosshair"),
            CrosshairMarker,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|crosshair| {
            crosshair.spawn((
                Node {
                    width: px(CROSSHAIR_SIZE_PX),
                    height: px(CROSSHAIR_SIZE_PX),
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                Pickable::IGNORE,
            ));
            // Only the square participates in the crosshair's centering layout.
            crosshair
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: percent(50),
                        left: px(0),
                        right: px(0),
                        padding: UiRect::top(px(CROSSHAIR_SIZE_PX / 2.0 + CROSSHAIR_STATUS_GAP_PX)),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_child((
                    CrosshairStatusText,
                    Text::default(),
                    text_style(CROSSHAIR_STATUS_SIZE_PX),
                    Node {
                        padding: UiRect::axes(
                            px(CROSSHAIR_STATUS_HORIZONTAL_PADDING_PX),
                            px(CROSSHAIR_STATUS_VERTICAL_PADDING_PX),
                        ),
                        border_radius: BorderRadius::all(px(CROSSHAIR_STATUS_RADIUS_PX)),
                        ..default()
                    },
                    BackgroundColor(HUD_TEXT_BACKING),
                    Visibility::Hidden,
                    Pickable::IGNORE,
                ));
        });
}

fn sync_crosshair(
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    players: Query<(), (With<Player>, With<Aiming>, Without<Dead>)>,
    crosshairs: Query<Entity, With<CrosshairMarker>>,
    mut commands: Commands,
) {
    let should_show = *state.get() == GameState::Playing
        && !menu.is_open()
        && !dialogue.is_open()
        && !players.is_empty();
    if should_show {
        if crosshairs.is_empty() {
            spawn_crosshair(&mut commands);
        }
    } else {
        for crosshair in &crosshairs {
            commands.entity(crosshair).despawn();
        }
    }
}

fn refresh_crosshair_status(
    state: Res<State<GameState>>,
    items: Option<Res<Items>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    player: Query<
        (
            &Equipment,
            &RangedCycle,
            &WeaponStance,
            Option<&AttributeRanks>,
        ),
        (With<Player>, With<Aiming>, Without<Dead>),
    >,
    crosshairs: Query<(), With<CrosshairMarker>>,
    mut labels: Query<(&mut Text, &mut TextColor, &mut Visibility), With<CrosshairStatusText>>,
) {
    if labels.is_empty() {
        return;
    }
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let main = items
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing && !crosshairs.is_empty())
        .and_then(|(items, (equipment, cycle, stance, ranks))| {
            let speed = ranks.map_or(1.0, AttributeRanks::weapon_speed);
            match resolve_hud_view(equipment, cycle, *stance, speed, items) {
                RangedHudView::TwoHanded { state, .. } => Some(state),
                RangedHudView::OneHanded { main, .. } => main,
                RangedHudView::Hidden => None,
            }
        });
    let warning = match main {
        Some(RangedSlotState::Empty) => Some(("Empty!", CROSSHAIR_EMPTY_COLOR)),
        Some(RangedSlotState::Reloading { .. }) => Some(("Reloading", RELOADING_BORDER)),
        Some(RangedSlotState::Loaded) | None => None,
    };
    for (mut text, mut color, mut visibility) in &mut labels {
        if let Some((message, tint)) = warning {
            if text.0 != message {
                *text = Text::new(message);
            }
            color.set_if_neq(TextColor(tint));
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

fn refresh(
    state: Res<State<GameState>>,
    items: Option<Res<Items>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    icons: Res<RangedIconAssets>,
    player: Query<
        (
            &Equipment,
            &RangedCycle,
            &WeaponStance,
            Option<&AttributeRanks>,
            Ref<Inventory>,
        ),
        (With<Player>, Without<Dead>),
    >,
    mut ammo: Single<
        (&mut Node, &mut Text, &mut TextColor),
        (
            With<AmmoCountText>,
            Without<RangedHudContainer>,
            Without<OneHandRow>,
            Without<RangedSlotNode>,
            Without<ReloadProgressFill>,
        ),
    >,
    mut container: Single<
        &mut Node,
        (
            With<RangedHudContainer>,
            Without<OneHandRow>,
            Without<RangedSlotNode>,
            Without<ReloadProgressFill>,
        ),
    >,
    mut one_hand_row: Single<
        &mut Node,
        (
            With<OneHandRow>,
            Without<RangedHudContainer>,
            Without<RangedSlotNode>,
            Without<ReloadProgressFill>,
        ),
    >,
    mut slots: Query<
        (
            &RangedSlotNode,
            &mut Node,
            &mut Visibility,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        (
            Without<RangedHudContainer>,
            Without<OneHandRow>,
            Without<ReloadProgressFill>,
        ),
    >,
    mut fills: Query<
        (&mut Node, &mut Visibility),
        (
            With<ReloadProgressFill>,
            Without<RangedSlotNode>,
            Without<RangedHudContainer>,
            Without<OneHandRow>,
        ),
    >,
    mut glyphs: Query<&mut ImageNode, With<SlotGlyph>>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let bag_changed = player.single().is_ok_and(|(.., bag)| bag.is_changed());
    let view = items
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing)
        .map_or(
            RangedHudView::Hidden,
            |(items, (equipment, cycle, stance, ranks, _))| {
                let speed = ranks.map_or(1.0, AttributeRanks::weapon_speed);
                resolve_hud_view(equipment, cycle, *stance, speed, items)
            },
        );

    let container_display = if matches!(view, RangedHudView::Hidden) {
        Display::None
    } else {
        Display::Flex
    };
    if container.display != container_display {
        container.display = container_display;
    }

    let (ammo_node, ammo_text, ammo_color) = &mut *ammo;
    if ammo_node.display != container_display {
        ammo_node.display = container_display;
    }
    if bag_changed {
        let pouches = player
            .single()
            .map_or(0, |(.., bag)| bag.count(ItemKind::MethanePouch));
        ammo_text.set_if_neq(Text::new(format!("Pouches: {pouches}")));
    }
    let holstered = matches!(
        view,
        RangedHudView::TwoHanded {
            holstered: true,
            ..
        } | RangedHudView::OneHanded {
            holstered: true,
            ..
        }
    );
    let alpha = if holstered { HOLSTERED_ALPHA } else { 1.0 };
    ammo_color.set_if_neq(TextColor(
        text_style(AMMO_TEXT_SIZE_PX).1.0.with_alpha(alpha),
    ));

    let one_hand_display = if matches!(view, RangedHudView::OneHanded { .. }) {
        Display::Flex
    } else {
        Display::None
    };
    if one_hand_row.display != one_hand_display {
        one_hand_row.display = one_hand_display;
    }

    for (slot, mut node, mut visibility, mut bg, mut border) in &mut slots {
        let (slot_state, holstered, display) = match (slot.kind, view) {
            (RangedSlotKind::TwoHanded, RangedHudView::TwoHanded { state, holstered }) => {
                (Some(state), holstered, Display::Flex)
            }
            (RangedSlotKind::TwoHanded, _) => (None, false, Display::None),
            (
                RangedSlotKind::OneHand(Hand::Main),
                RangedHudView::OneHanded {
                    main, holstered, ..
                },
            ) => (main, holstered, Display::Flex),
            (
                RangedSlotKind::OneHand(Hand::Off),
                RangedHudView::OneHanded { off, holstered, .. },
            ) => (off, holstered, Display::Flex),
            (RangedSlotKind::OneHand(_), _) => (None, false, Display::Flex),
        };
        if node.display != display {
            node.display = display;
        }
        apply_slot_visuals(
            slot,
            slot_state,
            holstered,
            &icons,
            &mut visibility,
            &mut bg,
            &mut border,
            &mut fills,
            &mut glyphs,
        );
    }
}

fn apply_slot_visuals(
    slot: &RangedSlotNode,
    state: Option<RangedSlotState>,
    holstered: bool,
    icons: &RangedIconAssets,
    visibility: &mut Mut<Visibility>,
    bg: &mut Mut<BackgroundColor>,
    border: &mut Mut<BorderColor>,
    fills: &mut Query<
        (&mut Node, &mut Visibility),
        (
            With<ReloadProgressFill>,
            Without<RangedSlotNode>,
            Without<RangedHudContainer>,
            Without<OneHandRow>,
        ),
    >,
    glyphs: &mut Query<&mut ImageNode, With<SlotGlyph>>,
) {
    let Some(state) = state else {
        visibility.set_if_neq(Visibility::Hidden);
        if let Ok((mut fill_node, mut fill_vis)) = fills.get_mut(slot.fill) {
            fill_vis.set_if_neq(Visibility::Hidden);
            let zero = percent(0);
            if fill_node.width != zero {
                fill_node.width = zero;
            }
        }
        return;
    };

    visibility.set_if_neq(Visibility::Inherited);
    let alpha = if holstered { HOLSTERED_ALPHA } else { 1.0 };
    bg.set_if_neq(BackgroundColor(
        BAR_TRACK_COLOR.with_alpha(HUD_SLOT_BG_ALPHA * alpha),
    ));
    border.set_if_neq(BorderColor::all(state.border_color().with_alpha(alpha)));

    if let Ok(mut glyph) = glyphs.get_mut(slot.glyph) {
        let handle = icons.handle(slot.kind, state);
        if glyph.image != *handle {
            glyph.image = handle.clone();
        }
        let tint = Color::WHITE.with_alpha(alpha);
        if glyph.color != tint {
            glyph.color = tint;
        }
    }

    if let Ok((mut fill_node, mut fill_vis)) = fills.get_mut(slot.fill) {
        match state {
            RangedSlotState::Reloading { progress } if progress > 0.0 => {
                fill_vis.set_if_neq(Visibility::Inherited);
                let width = percent(progress * 100.0);
                if fill_node.width != width {
                    fill_node.width = width;
                }
            }
            _ => {
                fill_vis.set_if_neq(Visibility::Hidden);
                let zero = percent(0);
                if fill_node.width != zero {
                    fill_node.width = zero;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        attributes::AttributeId,
        content::test_items,
        equipment::EquipmentSlot,
        inventory::{Inventory, ItemKind},
        test_app::{base_app, finish_app},
    };
    use std::time::Duration;

    fn equip_loaded(equipment: &mut Equipment, slot: EquipmentSlot, item: ItemKind, loaded: bool) {
        let mut bag = Inventory::default();
        assert!(bag.deposit(
            item,
            1,
            u32::from(loaded),
            plutonian_game::content::test_items()
        ));
        let ranks = AttributeRanks::default();
        equipment
            .equip_in(
                &mut bag,
                slot,
                item,
                ranks.rank(AttributeId::Strength),
                ranks.rank(AttributeId::Marksmanship),
                test_items(),
            )
            .expect("test item equips cleanly");
    }

    fn hud_test_app() -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .add_plugins(RangedHudPlugin);
        finish_app(&mut app, 0);
        app
    }

    #[test]
    fn two_handed_weapon_occupies_combined_area_and_tracks_reload_progress() {
        let mut app = hud_test_app();
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::MethaneMusket,
            false,
        );
        let reload_s = test_items()[ItemKind::MethaneMusket]
            .ranged()
            .expect("musket is ranged")
            .1
            .stats
            .reload_s;
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                equipment,
                RangedCycle::default(),
                WeaponStance::Drawn,
                AttributeRanks::default(),
            ))
            .id();
        app.update();

        let world = app.world_mut();
        let container = world
            .query_filtered::<&Node, With<RangedHudContainer>>()
            .single(world)
            .expect("ranged HUD container");
        assert_eq!(container.display, Display::Flex);

        let (slot, node, visibility) = world
            .query::<(&RangedSlotNode, &Node, &Visibility)>()
            .iter(world)
            .find(|(slot, ..)| slot.kind == RangedSlotKind::TwoHanded)
            .expect("two-handed slot");
        assert_eq!(node.display, Display::Flex);
        assert_eq!(*visibility, Visibility::Inherited);
        let fill_entity = slot.fill;
        assert_eq!(
            displayed_slot_label(world, RangedSlotKind::TwoHanded),
            Some("Empty")
        );
        assert_eq!(
            world.get::<Visibility>(fill_entity).copied(),
            Some(Visibility::Hidden)
        );

        // Simulate half-finished reload and verify live progress width + reloading icon.
        let mut cycle = RangedCycle::default();
        cycle.set_phase_for_test(
            Hand::Main,
            RangedPhase::Reloading {
                elapsed: reload_s * 0.5,
                item: ItemKind::MethaneMusket,
            },
        );
        *app.world_mut()
            .get_mut::<RangedCycle>(player)
            .expect("player cycle") = cycle;
        app.update();

        let world = app.world_mut();
        assert_eq!(
            displayed_slot_label(world, RangedSlotKind::TwoHanded),
            Some("Reloading")
        );
        assert_eq!(
            world.get::<Visibility>(fill_entity).copied(),
            Some(Visibility::Inherited)
        );
        assert_eq!(
            world.get::<Node>(fill_entity).expect("fill node").width,
            percent(50.0)
        );
    }

    #[test]
    fn off_hand_only_pistol_stays_in_right_mouse_slot_and_dims_when_holstered() {
        let mut app = hud_test_app();
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::Shortsword,
            false,
        );
        equip_loaded(
            &mut equipment,
            EquipmentSlot::OffHand,
            ItemKind::ScatterPistol,
            true,
        );
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                equipment,
                RangedCycle::default(),
                WeaponStance::Drawn,
                AttributeRanks::default(),
            ))
            .id();
        app.update();

        let world = app.world_mut();
        let one_hand_row = world
            .query_filtered::<&Node, With<OneHandRow>>()
            .single(world)
            .expect("one-hand row");
        assert_eq!(one_hand_row.display, Display::Flex);

        let mut main_vis = None;
        let mut off_vis = None;
        for (slot, node, visibility) in world
            .query::<(&RangedSlotNode, &Node, &Visibility)>()
            .iter(world)
        {
            match slot.kind {
                RangedSlotKind::OneHand(Hand::Main) => {
                    assert_eq!(node.display, Display::Flex, "main slot preserves spacing");
                    main_vis = Some(*visibility);
                }
                RangedSlotKind::OneHand(Hand::Off) => {
                    assert_eq!(node.display, Display::Flex);
                    off_vis = Some(*visibility);
                }
                RangedSlotKind::TwoHanded => {
                    assert_eq!(node.display, Display::None);
                }
            }
        }
        assert_eq!(main_vis, Some(Visibility::Hidden));
        assert_eq!(off_vis, Some(Visibility::Inherited));
        assert_eq!(
            displayed_slot_label(world, RangedSlotKind::OneHand(Hand::Main)),
            None
        );
        assert_eq!(
            displayed_slot_label(world, RangedSlotKind::OneHand(Hand::Off)),
            Some("Loaded")
        );

        *app.world_mut()
            .get_mut::<WeaponStance>(player)
            .expect("player stance") = WeaponStance::Holstered;
        app.update();

        let world = app.world_mut();
        assert_eq!(
            displayed_slot_label(world, RangedSlotKind::OneHand(Hand::Off)),
            Some("Loaded")
        );
    }

    fn spawn_player_with_pouches(app: &mut App, equipment: Equipment, pouches: u32) -> Entity {
        let mut bag = Inventory::default();
        if pouches > 0 {
            assert!(bag.add(
                ItemKind::MethanePouch,
                pouches,
                plutonian_game::content::test_items()
            ));
        }
        app.world_mut()
            .spawn((
                Player::default(),
                equipment,
                RangedCycle::default(),
                WeaponStance::Drawn,
                AttributeRanks::default(),
                bag,
            ))
            .id()
    }

    #[test]
    fn ammo_readout_shows_bag_pouches_for_the_equipped_ranged_weapon() {
        let mut app = hud_test_app();
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::MethaneMusket,
            true,
        );
        spawn_player_with_pouches(&mut app, equipment, 3);
        app.update();
        assert_eq!(
            displayed_pouch_label(app.world_mut()).as_deref(),
            Some("Pouches: 3")
        );

        // An off-hand pistol shows the same readout.
        let mut app = hud_test_app();
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::Shortsword,
            false,
        );
        equip_loaded(
            &mut equipment,
            EquipmentSlot::OffHand,
            ItemKind::ScatterPistol,
            true,
        );
        spawn_player_with_pouches(&mut app, equipment, 2);
        app.update();
        assert_eq!(
            displayed_pouch_label(app.world_mut()).as_deref(),
            Some("Pouches: 2")
        );

        // Without a ranged weapon there is no readout.
        let mut app = hud_test_app();
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::Shortsword,
            false,
        );
        spawn_player_with_pouches(&mut app, equipment, 3);
        app.update();
        assert_eq!(displayed_pouch_label(app.world_mut()), None);
    }

    #[test]
    fn ammo_readout_follows_bag_changes_on_the_next_refresh() {
        let mut app = hud_test_app();
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::MethaneMusket,
            true,
        );
        let player = spawn_player_with_pouches(&mut app, equipment, 3);
        app.update();
        assert_eq!(
            displayed_pouch_label(app.world_mut()).as_deref(),
            Some("Pouches: 3")
        );

        assert!(
            app.world_mut()
                .get_mut::<Inventory>(player)
                .expect("player bag")
                .add(
                    ItemKind::MethanePouch,
                    7,
                    plutonian_game::content::test_items()
                )
        );
        app.update();
        assert_eq!(
            displayed_pouch_label(app.world_mut()).as_deref(),
            Some("Pouches: 10")
        );
        app.world_mut()
            .get_mut::<Inventory>(player)
            .expect("player bag")
            .remove(ItemKind::MethanePouch, 10);
        app.update();
        assert_eq!(
            displayed_pouch_label(app.world_mut()).as_deref(),
            Some("Pouches: 0")
        );
    }

    #[test]
    fn resolve_hud_view_respects_weapon_speed_for_reload_progress() {
        let mut equipment = Equipment::default();
        equip_loaded(
            &mut equipment,
            EquipmentSlot::MainHand,
            ItemKind::ScatterPistol,
            false,
        );
        let reload_s = test_items()[ItemKind::ScatterPistol]
            .ranged()
            .expect("pistol is ranged")
            .1
            .stats
            .reload_s;
        let mut cycle = RangedCycle::default();
        cycle.set_phase_for_test(
            Hand::Main,
            RangedPhase::Reloading {
                elapsed: reload_s * 0.25,
                item: ItemKind::ScatterPistol,
            },
        );
        let fast = resolve_hud_view(&equipment, &cycle, WeaponStance::Drawn, 2.0, test_items());
        assert_eq!(
            fast,
            RangedHudView::OneHanded {
                main: Some(RangedSlotState::Reloading { progress: 0.5 }),
                off: None,
                holstered: false,
            }
        );
    }

    fn crosshair_count(app: &mut App) -> usize {
        let mut query = app.world_mut().query::<&CrosshairMarker>();
        query.iter(app.world()).count()
    }

    fn crosshair_label(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<CrosshairStatusText>>()
            .single(world)
            .expect("aiming spawns a status label")
    }

    fn assert_crosshair_status(app: &App, label: Entity, expected: Option<&str>) {
        let label = app.world().entity(label);
        let visibility = *label.get::<Visibility>().expect("status visibility");
        if let Some(expected) = expected {
            assert_eq!(visibility, Visibility::Inherited);
            assert_eq!(label.get::<Text>().expect("status text").0, expected);
            let color = label.get::<TextColor>().expect("status color").0.to_srgba();
            assert!(color.red > color.green);
            if expected == "Reloading" {
                assert!(color.green > color.blue, "reloading is amber");
            } else {
                assert!(color.green == color.blue, "empty is red");
            }
        } else {
            assert_eq!(visibility, Visibility::Hidden);
        }
    }

    fn spawn_aimed_hud_player(app: &mut App, item: ItemKind, loaded: bool) -> Entity {
        let mut equipment = Equipment::default();
        equip_loaded(&mut equipment, EquipmentSlot::MainHand, item, loaded);
        app.world_mut()
            .spawn((
                Player::default(),
                Aiming,
                equipment,
                RangedCycle::default(),
                WeaponStance::Drawn,
                AttributeRanks::default(),
            ))
            .id()
    }

    #[test]
    fn aimed_crosshair_follows_aim_load_and_reload_for_musket_and_lone_pistol() {
        for item in [ItemKind::MethaneMusket, ItemKind::ScatterPistol] {
            let mut app = hud_test_app();
            let player = spawn_aimed_hud_player(&mut app, item, true);
            app.update();
            let label = crosshair_label(&mut app);
            assert_crosshair_status(&app, label, None);

            let world = app.world();
            let row = world.get::<ChildOf>(label).expect("label row").parent();
            let crosshair = world.get::<ChildOf>(row).expect("crosshair root").parent();
            assert!(world.get::<CrosshairMarker>(crosshair).is_some());
            let row_node = world.get::<Node>(row).expect("status row layout");
            assert_eq!(row_node.position_type, PositionType::Absolute);
            assert_eq!(row_node.top, percent(50));
            assert_eq!(row_node.justify_content, JustifyContent::Center);
            assert_eq!(
                world
                    .get::<BackgroundColor>(label)
                    .expect("label backing")
                    .0,
                HUD_TEXT_BACKING
            );

            app.world_mut()
                .get_mut::<Equipment>(player)
                .expect("equipment")
                .set_loaded(EquipmentSlot::MainHand, false);
            app.update();
            assert_crosshair_status(&app, label, Some("Empty!"));

            let mut cycle = RangedCycle::default();
            cycle.set_phase_for_test(Hand::Main, RangedPhase::Reloading { elapsed: 0.1, item });
            *app.world_mut()
                .get_mut::<RangedCycle>(player)
                .expect("cycle") = cycle;
            app.update();
            assert_crosshair_status(&app, label, Some("Reloading"));

            let changed_ticks = |app: &App| {
                let label = app.world().entity(label);
                (
                    label.get_ref::<Text>().expect("status text").last_changed(),
                    label
                        .get_ref::<TextColor>()
                        .expect("status color")
                        .last_changed(),
                    label
                        .get_ref::<Visibility>()
                        .expect("status visibility")
                        .last_changed(),
                )
            };
            let ticks = changed_ticks(&app);
            app.update();
            assert_eq!(changed_ticks(&app), ticks);

            app.world_mut()
                .get_mut::<Equipment>(player)
                .expect("equipment")
                .set_loaded(EquipmentSlot::MainHand, true);
            *app.world_mut()
                .get_mut::<RangedCycle>(player)
                .expect("cycle") = RangedCycle::default();
            app.update();
            assert_crosshair_status(&app, label, None);

            app.world_mut().entity_mut(player).remove::<Aiming>();
            app.update();
            assert_eq!(crosshair_count(&mut app), 0);
            assert!(app.world().get_entity(label).is_err());
        }
    }

    #[test]
    fn crosshair_despawns_when_gameplay_cannot_display_it() {
        let mut app = hud_test_app();
        let player = spawn_aimed_hud_player(&mut app, ItemKind::MethaneMusket, false);
        app.update();
        let label = crosshair_label(&mut app);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(plutonian_game::player_menu::MenuTab::Equipment);
        app.update();
        assert_eq!(crosshair_count(&mut app), 0);

        app.world_mut().insert_resource(PlayerMenu::default());
        app.update();
        let label = crosshair_label(&mut app);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Dialogue");
        app.update();
        assert_eq!(crosshair_count(&mut app), 0);

        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
        let label = crosshair_label(&mut app);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        assert_eq!(crosshair_count(&mut app), 0);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        let label = crosshair_label(&mut app);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_eq!(crosshair_count(&mut app), 0);
    }

    #[test]
    fn menu_chamber_actions_take_time_and_conserve_pouches_for_the_selected_hand() {
        use plutonian_game::{
            attributes::AttributeRanks,
            player_menu::MenuTab,
            ranged::{ChamberAction, ChamberTarget, HandleChamber, ranged_tests},
        };

        let mut app = ranged_tests::test_app_with(|app| {
            let mut menu = PlayerMenu::default();
            menu.show(MenuTab::Inventory);
            app.insert_resource(menu).add_plugins(RangedHudPlugin);
        });
        let player = ranged_tests::spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::ScatterPistol,
            0,
        );
        let mut bag = app.world().get::<Inventory>(player).expect("bag").clone();
        assert!(bag.deposit(ItemKind::ScatterPistol, 1, 1, test_items()));
        let mut equipment = app
            .world()
            .get::<Equipment>(player)
            .expect("equipment")
            .clone();
        assert_eq!(
            equipment.equip_in(
                &mut bag,
                EquipmentSlot::OffHand,
                ItemKind::ScatterPistol,
                5,
                5,
                test_items(),
            ),
            Ok(true)
        );
        app.world_mut().entity_mut(player).insert((bag, equipment));
        let target = ChamberTarget::Equipped(ItemKind::ScatterPistol, EquipmentSlot::MainHand);
        for stance in [WeaponStance::Drawn, WeaponStance::Holstered] {
            app.world_mut().entity_mut(player).insert(stance);
            for (action, loaded, remaining) in [
                (ChamberAction::Load, true, 2),
                (ChamberAction::Unload, false, 3),
            ] {
                let before = ranged_tests::pouch_count(&app, player);
                app.world_mut().trigger(HandleChamber { target, action });
                app.world_mut().trigger(HandleChamber { target, action });
                app.update();
                assert_ne!(
                    ranged_tests::phase_of(&app, player, Hand::Main),
                    RangedPhase::Idle
                );
                assert_eq!(ranged_tests::pouch_count(&app, player), before);
                assert_eq!(
                    ranged_tests::is_loaded(&app, player, EquipmentSlot::MainHand),
                    !loaded
                );
                ranged_tests::advance_until_idle(&mut app, player, Hand::Main);
                assert_eq!(ranged_tests::pouch_count(&app, player), remaining);
                assert_eq!(
                    ranged_tests::is_loaded(&app, player, EquipmentSlot::MainHand),
                    loaded
                );
                assert!(ranged_tests::is_loaded(
                    &app,
                    player,
                    EquipmentSlot::OffHand
                ));
                app.insert_resource(PlayerMenu::default());
                app.update();
                assert_eq!(
                    displayed_pouch_label(app.world_mut()),
                    Some(format!("Pouches: {remaining}"))
                );
                assert_eq!(
                    displayed_slot_label(app.world_mut(), RangedSlotKind::OneHand(Hand::Main)),
                    Some(if loaded { "Loaded" } else { "Empty" })
                );
                app.world_mut()
                    .resource_mut::<PlayerMenu>()
                    .show(MenuTab::Inventory);
            }
        }
    }

    #[test]
    fn ranged_hud_tracks_each_hand_through_fire_reload_and_unequip() {
        use plutonian_game::{
            attributes::AttributeRanks, player_menu::MenuTab, ranged::ranged_tests,
        };

        let mut app = ranged_tests::test_app_with(|app| {
            app.init_asset::<AudioSource>()
                .init_resource::<PlayerMenu>()
                .add_plugins(RangedHudPlugin);
        });
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = ranged_tests::spawn_dual_pistols(&mut app, AttributeRanks::default(), 1, 0);
        app.update();
        assert_hud_status(&mut app, Hand::Main, Some("Loaded"));
        assert_hud_status(&mut app, Hand::Off, Some("Empty"));

        ranged_tests::press_attack(&mut app);
        app.update();
        ranged_tests::clear_attack(&mut app);
        assert_hud_status(&mut app, Hand::Main, Some("Empty"));

        ranged_tests::press_aim(&mut app);
        app.update();
        ranged_tests::clear_aim(&mut app);
        assert_hud_status(&mut app, Hand::Main, Some("Empty"));
        assert_hud_status(&mut app, Hand::Off, Some("Reloading"));

        *app.world_mut()
            .get_mut::<WeaponStance>(player)
            .expect("player stance") = WeaponStance::Holstered;
        app.update();
        assert_hud_status(&mut app, Hand::Off, Some("Empty"));
        *app.world_mut()
            .get_mut::<WeaponStance>(player)
            .expect("player stance") = WeaponStance::Drawn;
        ranged_tests::press_aim(&mut app);
        app.update();
        ranged_tests::clear_aim(&mut app);
        for _ in 0..85 {
            app.update();
        }
        assert_hud_status(&mut app, Hand::Main, Some("Empty"));
        assert_hud_status(&mut app, Hand::Off, Some("Loaded"));

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        app.update();
        assert_hud_status(&mut app, Hand::Main, None);
        assert_hud_status(&mut app, Hand::Off, None);
        app.world_mut()
            .trigger(plutonian_game::equipment::UnequipRequest(
                EquipmentSlot::MainHand,
            ));
        app.insert_resource(PlayerMenu::default());
        app.update();
        assert_hud_status(&mut app, Hand::Main, None);
        assert_hud_status(&mut app, Hand::Off, Some("Loaded"));
    }

    fn assert_hud_status(app: &mut App, hand: Hand, expected: Option<&str>) {
        let state = displayed_slot_label(app.world_mut(), RangedSlotKind::OneHand(hand));
        assert_eq!(state, expected, "{hand:?} HUD state");
    }
}
