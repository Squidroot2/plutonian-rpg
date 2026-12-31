//! Reusable native Bevy UI widget for rendering and navigating the Orbit skill
//! graph alongside its detail panel (#796).
//!
//! Callers supply read-only or draft [`OrbitViewData`] and retain ownership of
//! purchases, spending, and persistence (#797, #798). Selecting or navigating
//! nodes never modifies ranks or spends skill points.

use super::{
    layout::{OrbitProjection, is_compact_orbit_width},
    model::{
        OrbitBranch, OrbitCategory, OrbitDetailSnapshot, OrbitDirection, OrbitEffectLine,
        OrbitLinkState, OrbitNodeState, OrbitRequirementLine, OrbitTarget, OrbitViewData,
        build_orbit_detail, classify_link_state, classify_node_state, classify_orbit_node,
        connecting_neighbours_for, skill_monogram, step_orbit_navigation,
    },
};
use crate::{
    menu_ui::{
        BUTTON, ControlHint, MENU_IDLE_BORDER, PANEL, column, format_control_hint, scroll_hovered,
        scrollable_pane,
    },
    mono_text_style, styled_text, text_style,
};
use bevy::{
    input::mouse::AccumulatedMouseScroll,
    picking::hover::PickingInteraction,
    prelude::*,
    ui::{FocusPolicy, RelativeCursorPosition},
};
use plutonian_game::{
    attributes::AttributeId,
    content::{ContentId, Skills},
    controls::{Control, Keybinds},
};
use std::collections::BTreeSet;

const CHART_BG: Color = Color::srgb(0.032, 0.056, 0.088);
const HEADER_BG: Color = Color::srgb(0.055, 0.095, 0.132);
const LEGEND_BG: Color = Color::srgb(0.028, 0.048, 0.074);
const RULE: Color = Color::srgb(0.20, 0.30, 0.38);
const RING_ENTRY: Color = Color::srgba(0.56, 0.72, 0.80, 0.22);
const RING_HYBRID: Color = Color::srgba(0.84, 0.74, 0.96, 0.24);
const LINK_INACTIVE: Color = Color::srgba(0.42, 0.54, 0.64, 0.72);
const LINK_HINT: Color = Color::srgb(0.98, 0.66, 0.44);
const LINK_PROPOSED: Color = Color::srgb(1.0, 0.82, 0.45);
const LINK_CONFIRMED: Color = Color::srgb(0.50, 0.94, 0.86);

const CENTRE_FILL: Color = Color::srgb(0.06, 0.13, 0.17);
const CENTRE_BORDER: Color = Color::srgb(0.68, 0.88, 0.92);
const LOCKED_FILL: Color = Color::srgb(0.06, 0.08, 0.11);
const LOCKED_BORDER: Color = Color::srgb(0.42, 0.48, 0.56);
const LOCKED_TEXT: Color = Color::srgb(0.66, 0.72, 0.80);
const LOCK_BADGE_BG: Color = Color::srgb(0.22, 0.12, 0.16);
const LOCK_BADGE_FG: Color = Color::srgb(1.0, 0.70, 0.62);

const AVAILABLE_FILL: Color = Color::srgb(0.05, 0.12, 0.18);
const AVAILABLE_BORDER: Color = Color::srgb(0.64, 0.90, 0.98);
const LEARNED_FILL: Color = Color::srgb(0.46, 0.92, 0.82);
const LEARNED_BORDER: Color = Color::srgb(0.76, 1.0, 0.94);
const LEARNED_TEXT: Color = Color::srgb(0.05, 0.14, 0.15);

const PROPOSED_FILL: Color = Color::srgb(0.25, 0.19, 0.10);
const PROPOSED_BORDER: Color = Color::srgb(1.0, 0.82, 0.42);
const PROPOSED_TEXT: Color = Color::srgb(1.0, 0.92, 0.72);
const PROPOSED_BADGE_BG: Color = Color::srgb(0.95, 0.74, 0.30);
const PROPOSED_BADGE_FG: Color = Color::srgb(0.16, 0.11, 0.04);

const SELECTION_RETICLE: Color = Color::srgb(1.0, 0.88, 0.56);
const HOVER_BORDER: Color = Color::srgb(0.96, 0.99, 1.0);
const TEXT_PRIMARY: Color = Color::srgb(0.86, 0.94, 0.97);
const TEXT_MUTED: Color = Color::srgb(0.60, 0.73, 0.80);
const TEXT_GOLD: Color = Color::srgb(1.0, 0.84, 0.48);
const TEXT_TEAL: Color = Color::srgb(0.56, 0.94, 0.86);
const TEXT_WARNING: Color = Color::srgb(1.0, 0.68, 0.56);
const CARD_BG: Color = Color::srgb(0.028, 0.058, 0.084);
const BLOCKER_BG: Color = Color::srgb(0.18, 0.09, 0.12);
const BLOCKER_BORDER: Color = Color::srgb(0.72, 0.38, 0.36);

const DASH_LENGTH_PX: f32 = 8.0;
const DASH_GAP_PX: f32 = 5.0;
const SIZE_CHANGE_EPSILON_PX: f32 = 0.5;
const DETAIL_SCROLL_STEP_PX: f32 = 32.0;
const NODE_FONT_MIN_PX: f32 = 9.0;
const NODE_FONT_MAX_PX: f32 = 18.0;

fn branch_color(branch: OrbitBranch) -> Color {
    match branch {
        OrbitBranch::Melee => Color::srgb(1.0, 0.71, 0.56),
        OrbitBranch::Ranged => Color::srgb(0.62, 0.80, 1.0),
        OrbitBranch::Noncombat => Color::srgb(0.52, 0.88, 0.70),
        OrbitBranch::Powers => Color::srgb(0.77, 0.68, 1.0),
    }
}

fn mono_styled_text(size: f32, color: Color) -> (TextFont, TextColor) {
    let (font, _) = mono_text_style(size);
    (font, TextColor(color))
}

fn absolute_node(top_left: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(top_left.x),
        top: px(top_left.y),
        width: px(size.x),
        height: px(size.y),
        ..default()
    }
}

/// System set for Orbit graph navigation, layout, rebuilding, hover styling,
/// and detail-pane scrolling so embedding menus can flush spawns/despawns and
/// push draft updates before Orbit refreshes on the same frame.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OrbitUiSystems;

/// Plugin registering Orbit graph navigation, responsive layout, rebuilding,
/// hover styling, and detail-pane scrolling.
pub struct OrbitUiPlugin;

impl Plugin for OrbitUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                navigate_orbit_views,
                update_orbit_layout,
                sync_orbit_views,
                style_hovered_nodes,
                scroll_orbit_details,
            )
                .chain()
                .in_set(OrbitUiSystems)
                .run_if(resource_exists::<Skills>),
        );
    }
}

/// Stateful view component mounted on an Orbit view root entity.
///
/// Updates to `data` or `selected` bump `revision`; idle frames leave the
/// graph canvas untouched so node picking identity remains stable.
#[derive(Component, Clone, Debug)]
pub struct OrbitView {
    data: OrbitViewData,
    selected: OrbitTarget,
    accepts_input: bool,
    handles_keyboard: bool,
    revision: u64,
}

impl OrbitView {
    pub fn new(data: OrbitViewData) -> Self {
        Self {
            data,
            selected: OrbitTarget::Centre,
            accepts_input: true,
            handles_keyboard: true,
            revision: 1,
        }
    }

    pub(crate) fn with_input(mut self, accepts_input: bool, handles_keyboard: bool) -> Self {
        self.set_input(accepts_input, handles_keyboard);
        self
    }

    /// Toggle input routing after spawn, without despawning the view and
    /// losing its selection or scroll state. Embedding menus flip this as
    /// their page becomes active or inactive (#797, #798); the keyboard and
    /// pointer handlers read the flags on every input.
    pub(crate) fn set_input(&mut self, accepts_input: bool, handles_keyboard: bool) {
        if self.accepts_input != accepts_input || self.handles_keyboard != handles_keyboard {
            self.accepts_input = accepts_input;
            self.handles_keyboard = handles_keyboard;
        }
    }

    pub fn data(&self) -> &OrbitViewData {
        &self.data
    }

    /// Current `(accepts_input, handles_keyboard)` routing flags, so an
    /// embedding menu can skip a redundant [`Self::set_input`] write.
    pub(crate) fn input(&self) -> (bool, bool) {
        (self.accepts_input, self.handles_keyboard)
    }

    pub fn selected(&self) -> OrbitTarget {
        self.selected
    }

    #[cfg(test)]
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Replace the displayed snapshot when it differs, preserving the
    /// current selection and input routing.
    pub(crate) fn set_data(&mut self, data: OrbitViewData) {
        if self.data != data {
            self.data = data;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Change the inspected node without modifying ranks or spending points.
    pub(crate) fn select(&mut self, target: OrbitTarget) {
        if self.selected != target {
            self.selected = target;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(crate) fn navigate_direction(
        &mut self,
        catalog: &Skills,
        direction: OrbitDirection,
    ) -> bool {
        let next = step_orbit_navigation(catalog, self.selected, direction);
        if next != self.selected {
            self.select(next);
            true
        } else {
            false
        }
    }
}

#[derive(Component, Default)]
struct OrbitRenderedCache {
    last_revision: u64,
    last_canvas_size: Vec2,
    last_compact: Option<bool>,
    last_selected: Option<OrbitTarget>,
}

/// Marker on the root container returned by [`spawn_orbit_view`].
#[derive(Component)]
pub(crate) struct OrbitViewRoot;

/// Marker on the body container that switches between side-by-side and stacked.
#[derive(Component)]
pub struct OrbitBody {
    pub view: Entity,
}

/// Marker on the graph pane holding the canvas and legend.
#[derive(Component)]
pub(crate) struct OrbitGraphPane {
    pub(crate) view: Entity,
}

/// Marker on the scaled graph canvas holding links, rings, branch labels, and nodes.
#[derive(Component)]
pub struct OrbitGraphCanvas {
    pub view: Entity,
}

/// Marker on the scrollable detail pane.
#[derive(Component)]
pub struct OrbitDetailPane {
    pub view: Entity,
}

/// Marker on the dynamic content container inside [`OrbitDetailPane`].
#[derive(Component)]
pub(crate) struct OrbitDetailContent {
    pub(crate) view: Entity,
}

/// Interactive hit-target button for the free centre or one skill node.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrbitNodeButton {
    pub view: Entity,
    pub target: OrbitTarget,
}

/// Visual state tag on each skill's [`OrbitNodeButton`] for test assertions.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrbitNodeVisualState(pub OrbitNodeState);

/// Highlight ring placed around direct neighbours of a selected disconnected node.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OrbitConnectingHighlight(pub(crate) ContentId);

/// Inner visual shape whose border brightens on hover without rebuilding the canvas.
#[derive(Component)]
struct OrbitNodeFrame {
    button: Entity,
    base_border: Color,
}

/// Marker on each ordered branch header label inside the canvas.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrbitBranchLabel(pub OrbitBranch);

/// Stable markers on key text nodes inside the Orbit view header and detail pane.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbitDetailField {
    ModeBanner,
    SelectedCallout,
    Category,
    Title,
    StateBadge,
    RankHeadline,
    Description,
    Blockers,
    Connection,
    OwnerNote,
}

/// Marker on explicit drawback lines in the detail pane.
#[derive(Component)]
pub struct OrbitDrawbackLine;

/// Marker on each rank pip drawn beneath a graph node.
#[derive(Component)]
pub struct OrbitRankPip;

/// Marker on permanent attribute requirement rows in the detail pane.
#[derive(Component)]
pub(crate) struct OrbitRequirementRow {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "read by requirement assertions in tests and downstream Character/sleep UIs (#797, #798)"
        )
    )]
    pub(crate) attribute: AttributeId,
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "read by requirement assertions in tests and downstream Character/sleep UIs (#797, #798)"
        )
    )]
    pub(crate) met: bool,
}

#[derive(Component)]
struct OrbitFieldOwner {
    view: Entity,
    field: OrbitDetailField,
}

/// Spawn a reusable Orbit graph + detail view inside `parent`, returning the
/// root entity carrying [`OrbitView`].
pub fn spawn_orbit_view(
    parent: &mut ChildSpawnerCommands,
    view: OrbitView,
    bindings: &Keybinds,
) -> Entity {
    let mut root_entity = Entity::PLACEHOLDER;
    parent
        .spawn((
            OrbitViewRoot,
            view,
            OrbitRenderedCache::default(),
            Node {
                width: percent(100),
                height: percent(100),
                min_width: px(0),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|root| {
            root_entity = root.target_entity();
            spawn_mode_strip(root, root_entity);
            root.spawn((
                OrbitBody { view: root_entity },
                Node {
                    flex_grow: 1.0,
                    min_width: px(0),
                    min_height: px(0),
                    width: percent(100),
                    flex_direction: FlexDirection::Row,
                    column_gap: px(10),
                    row_gap: px(8),
                    ..default()
                },
            ))
            .with_children(|body| {
                spawn_graph_pane(body, root_entity, bindings);
                spawn_detail_pane(body, root_entity);
            });
        });
    root_entity
}

fn spawn_mode_strip(root: &mut ChildSpawnerCommands, view: Entity) {
    root.spawn((
        Node {
            width: percent(100),
            min_width: px(0),
            padding: UiRect::axes(px(10), px(5)),
            border: UiRect::all(px(1)),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(10),
            row_gap: px(2),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(HEADER_BG),
        BorderColor::all(RULE),
    ))
    .with_child((
        OrbitDetailField::ModeBanner,
        OrbitFieldOwner {
            view,
            field: OrbitDetailField::ModeBanner,
        },
        Text::default(),
        mono_styled_text(13.0, TEXT_PRIMARY),
        Pickable::IGNORE,
    ));
}

fn spawn_graph_pane(body: &mut ChildSpawnerCommands, view: Entity, bindings: &Keybinds) {
    body.spawn((
        OrbitGraphPane { view },
        Node {
            width: percent(58),
            height: percent(100),
            min_width: px(0),
            min_height: px(0),
            border: UiRect::all(px(1)),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        BackgroundColor(CHART_BG),
        BorderColor::all(RULE),
    ))
    .with_children(|pane| {
        pane.spawn((
            Node {
                width: percent(100),
                padding: UiRect::axes(px(10), px(5)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(8),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(BUTTON),
        ))
        .with_children(|header| {
            header.spawn((Text::new("SKILL GRAPH"), text_style(13.0), Pickable::IGNORE));
            header.spawn((
                OrbitDetailField::SelectedCallout,
                OrbitFieldOwner {
                    view,
                    field: OrbitDetailField::SelectedCallout,
                },
                Text::default(),
                styled_text(13.0, TEXT_GOLD),
                Pickable::IGNORE,
            ));
        });
        pane.spawn((
            OrbitGraphCanvas { view },
            Node {
                width: percent(100),
                flex_grow: 1.0,
                min_width: px(0),
                min_height: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
        ));
        spawn_legend_bar(pane);
        pane.spawn((
            Node {
                width: percent(100),
                padding: UiRect::axes(px(10), px(4)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(LEGEND_BG),
        ))
        .with_child((
            ControlHint::OrbitDirections,
            Text::new(format_control_hint(ControlHint::OrbitDirections, bindings)),
            styled_text(11.5, TEXT_MUTED),
            Pickable::IGNORE,
        ));
    });
}

fn spawn_legend_bar(pane: &mut ChildSpawnerCommands) {
    pane.spawn((
        Node {
            width: percent(100),
            padding: UiRect::axes(px(8), px(5)),
            border: UiRect::vertical(px(1)),
            flex_wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            column_gap: px(12),
            row_gap: px(4),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(LEGEND_BG),
        BorderColor::all(RULE),
    ))
    .with_children(|bar| {
        spawn_legend_item(bar, LegendSwatch::Locked, "Locked");
        spawn_legend_item(bar, LegendSwatch::Available, "Available");
        spawn_legend_item(bar, LegendSwatch::Learned, "Learned");
        spawn_legend_item(bar, LegendSwatch::Proposed, "Proposed");
        spawn_legend_item(bar, LegendSwatch::Hybrid, "Hybrid");
        spawn_legend_item(bar, LegendSwatch::Selected, "Selected");
    });
}

#[derive(Clone, Copy)]
enum LegendSwatch {
    Locked,
    Available,
    Learned,
    Proposed,
    Hybrid,
    Selected,
}

fn spawn_legend_item(bar: &mut ChildSpawnerCommands, swatch: LegendSwatch, label: &'static str) {
    bar.spawn(Node {
        align_items: AlignItems::Center,
        column_gap: px(5),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|item| {
        let holder = Node {
            width: px(14),
            height: px(14),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        };
        match swatch {
            LegendSwatch::Locked => {
                item.spawn(holder).with_children(|box_node| {
                    spawn_padlock_icon(box_node, Vec2::new(7.0, 7.0), 1.0);
                });
            }
            LegendSwatch::Available => {
                item.spawn((
                    Node {
                        width: px(12),
                        height: px(12),
                        border: UiRect::all(px(2)),
                        border_radius: BorderRadius::all(percent(50)),
                        ..default()
                    },
                    BackgroundColor(AVAILABLE_FILL),
                    BorderColor::all(AVAILABLE_BORDER),
                ));
            }
            LegendSwatch::Learned => {
                item.spawn((
                    Node {
                        width: px(12),
                        height: px(12),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(percent(50)),
                        ..default()
                    },
                    BackgroundColor(LEARNED_FILL),
                    BorderColor::all(LEARNED_BORDER),
                ));
            }
            LegendSwatch::Proposed => {
                item.spawn((
                    Node {
                        width: px(14),
                        height: px(12),
                        border: UiRect::all(px(1.5)),
                        border_radius: BorderRadius::all(px(2)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(PROPOSED_FILL),
                    BorderColor::all(PROPOSED_BORDER),
                ))
                .with_child((
                    Text::new("+"),
                    mono_styled_text(9.0, TEXT_GOLD),
                    Pickable::IGNORE,
                ));
            }
            LegendSwatch::Hybrid => {
                item.spawn(holder).with_child((
                    Node {
                        width: px(9),
                        height: px(9),
                        border: UiRect::all(px(1.5)),
                        ..default()
                    },
                    UiTransform::from_rotation(Rot2::radians(std::f32::consts::FRAC_PI_4)),
                    BackgroundColor(CHART_BG),
                    BorderColor::all(RING_HYBRID.with_alpha(0.95)),
                ));
            }
            LegendSwatch::Selected => {
                item.spawn((
                    Node {
                        width: px(12),
                        height: px(12),
                        border: UiRect::all(px(2)),
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    BorderColor::all(SELECTION_RETICLE),
                ));
            }
        }
        item.spawn((
            Text::new(label),
            styled_text(11.5, TEXT_MUTED),
            Pickable::IGNORE,
        ));
    });
}

fn spawn_detail_pane(body: &mut ChildSpawnerCommands, view: Entity) {
    body.spawn((OrbitDetailPane { view }, scrollable_pane(percent(42))))
        .insert((
            Node {
                width: percent(42),
                height: percent(100),
                min_width: px(0),
                min_height: px(0),
                padding: UiRect::all(px(12)),
                border: UiRect::all(px(1)),
                overflow: Overflow::scroll_y(),
                ..column()
            },
            BorderColor::all(RULE),
            BackgroundColor(PANEL),
        ))
        .with_child((
            OrbitDetailContent { view },
            Node {
                width: percent(100),
                min_width: px(0),
                row_gap: px(7),
                ..column()
            },
        ));
}

fn read_orbit_direction(
    bindings: &Keybinds,
    keys: &ButtonInput<KeyCode>,
) -> Option<OrbitDirection> {
    if bindings.just_pressed(Control::MenuUp, keys) {
        Some(OrbitDirection::Up)
    } else if bindings.just_pressed(Control::MenuDown, keys) {
        Some(OrbitDirection::Down)
    } else if bindings.just_pressed(Control::MenuLeft, keys) {
        Some(OrbitDirection::Left)
    } else if bindings.just_pressed(Control::MenuRight, keys) {
        Some(OrbitDirection::Right)
    } else {
        None
    }
}

pub fn navigate_orbit_views(
    catalog: Res<Skills>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    bindings: Option<Res<Keybinds>>,
    mut views: Query<&mut OrbitView>,
) {
    let (Some(keys), Some(bindings)) = (keys, bindings) else {
        return;
    };
    let Some(direction) = read_orbit_direction(&bindings, &keys) else {
        return;
    };
    for mut view in &mut views {
        if view.accepts_input && view.handles_keyboard {
            view.navigate_direction(&catalog, direction);
        }
    }
}

fn on_node_click(
    mut click: On<PointerClick>,
    buttons: Query<&OrbitNodeButton>,
    mut views: Query<&mut OrbitView>,
) {
    let Ok(button) = buttons.get(click.entity) else {
        return;
    };
    if click.button != PointerButton::Primary {
        return;
    }
    click.propagate(false);
    if let Ok(mut view) = views.get_mut(button.view)
        && view.accepts_input
    {
        view.select(button.target);
    }
}

fn update_orbit_layout(
    roots: Query<(Entity, &ComputedNode), With<OrbitViewRoot>>,
    mut bodies: Query<(&OrbitBody, &mut Node), (Without<OrbitGraphPane>, Without<OrbitDetailPane>)>,
    mut graphs: Query<(&OrbitGraphPane, &mut Node), (Without<OrbitBody>, Without<OrbitDetailPane>)>,
    mut details: Query<
        (&OrbitDetailPane, &mut Node),
        (Without<OrbitBody>, Without<OrbitGraphPane>),
    >,
) {
    for (root_entity, computed) in &roots {
        let width = computed.size().x * computed.inverse_scale_factor();
        if width <= 1.0 {
            continue;
        }
        let compact = is_compact_orbit_width(width);
        for (body, mut node) in &mut bodies {
            if body.view != root_entity {
                continue;
            }
            let target_dir = if compact {
                FlexDirection::Column
            } else {
                FlexDirection::Row
            };
            if node.flex_direction != target_dir {
                node.flex_direction = target_dir;
            }
        }
        for (pane, mut node) in &mut graphs {
            if pane.view != root_entity {
                continue;
            }
            let target_width = if compact { percent(100) } else { percent(58) };
            if node.width != target_width {
                node.width = target_width;
                node.height = if compact { Val::Auto } else { percent(100) };
                node.flex_grow = if compact { 1.15 } else { 0.0 };
                node.flex_basis = if compact { px(0) } else { Val::Auto };
            }
        }
        for (pane, mut node) in &mut details {
            if pane.view != root_entity {
                continue;
            }
            let target_width = if compact { percent(100) } else { percent(42) };
            if node.width != target_width {
                node.width = target_width;
                node.height = if compact { Val::Auto } else { percent(100) };
                node.flex_grow = if compact { 0.85 } else { 0.0 };
                node.flex_basis = if compact { px(0) } else { Val::Auto };
            }
        }
    }
}

fn sync_orbit_views(
    catalog: Res<Skills>,
    mut roots: Query<(Entity, &OrbitView, &ComputedNode, &mut OrbitRenderedCache)>,
    canvases: Query<(Entity, &OrbitGraphCanvas, &ComputedNode)>,
    details: Query<(Entity, &OrbitDetailContent)>,
    mut detail_panes: Query<(&OrbitDetailPane, &mut ScrollPosition)>,
    mut fields: Query<(&OrbitFieldOwner, &mut Text)>,
    mut commands: Commands,
) {
    for (root_entity, view, root_computed, mut cache) in &mut roots {
        let root_width = root_computed.size().x * root_computed.inverse_scale_factor();
        let compact = (root_width > 1.0).then(|| is_compact_orbit_width(root_width));
        let canvas_entry = canvases
            .iter()
            .find(|(_, canvas, _)| canvas.view == root_entity);
        let canvas_size = canvas_entry.map_or(Vec2::ZERO, |(_, _, computed)| {
            computed.size() * computed.inverse_scale_factor()
        });
        let revision_changed = view.revision != cache.last_revision;
        let selected_changed = cache.last_selected != Some(view.selected);
        let size_changed = canvas_size.cmpgt(Vec2::ONE).all()
            && (canvas_size - cache.last_canvas_size).abs().max_element() > SIZE_CHANGE_EPSILON_PX;
        let compact_changed = compact != cache.last_compact;

        if !(revision_changed || size_changed || compact_changed) {
            continue;
        }
        let snapshot = build_orbit_detail(&catalog, &view.data, view.selected);
        let connecting = connecting_neighbours_for(&catalog, &view.data, view.selected);

        for (owner, mut text) in &mut fields {
            if owner.view != root_entity {
                continue;
            }
            let value = match owner.field {
                OrbitDetailField::ModeBanner => snapshot.mode_banner.as_str(),
                OrbitDetailField::SelectedCallout => snapshot.selected_callout.as_str(),
                _ => continue,
            };
            text.set_if_neq(Text::new(value));
        }

        if let Some((canvas_entity, _, _)) = canvas_entry
            && canvas_size.cmpgt(Vec2::ONE).all()
            && let Some(projection) = OrbitProjection::compute(&catalog, canvas_size)
        {
            commands
                .entity(canvas_entity)
                .despawn_children()
                .with_children(|canvas| {
                    rebuild_orbit_canvas(
                        canvas,
                        root_entity,
                        &catalog,
                        &view.data,
                        view.selected,
                        &connecting,
                        &projection,
                    );
                });
            cache.last_canvas_size = canvas_size;
        }

        if revision_changed || compact_changed {
            for (detail_entity, detail) in &details {
                if detail.view != root_entity {
                    continue;
                }
                commands
                    .entity(detail_entity)
                    .despawn_children()
                    .with_children(|content| {
                        rebuild_orbit_detail(content, root_entity, &snapshot);
                    });
            }
        }

        if selected_changed {
            for (pane, mut scroll) in &mut detail_panes {
                if pane.view == root_entity {
                    scroll.0.y = 0.0;
                }
            }
        }

        cache.last_revision = view.revision;
        cache.last_compact = compact;
        cache.last_selected = Some(view.selected);
    }
}

fn style_hovered_nodes(
    changed_buttons: Query<
        (Entity, &OrbitNodeButton, &PickingInteraction),
        Changed<PickingInteraction>,
    >,
    changed_views: Query<(Entity, &OrbitView), Changed<OrbitView>>,
    views: Query<&OrbitView>,
    buttons: Query<(Entity, &OrbitNodeButton, &PickingInteraction)>,
    mut frames: Query<(&OrbitNodeFrame, &mut BorderColor)>,
) {
    for (button_entity, button, interaction) in &changed_buttons {
        let active = views.get(button.view).is_ok_and(|view| view.accepts_input);
        let hovered = active
            && matches!(
                interaction,
                PickingInteraction::Hovered | PickingInteraction::Pressed
            );
        for (frame, mut border) in &mut frames {
            if frame.button == button_entity {
                border.set_if_neq(BorderColor::all(if hovered {
                    HOVER_BORDER
                } else {
                    frame.base_border
                }));
            }
        }
    }

    for (view_entity, view) in &changed_views {
        for (button_entity, button, interaction) in &buttons {
            if button.view != view_entity {
                continue;
            }
            let hovered = view.accepts_input
                && matches!(
                    interaction,
                    PickingInteraction::Hovered | PickingInteraction::Pressed
                );
            for (frame, mut border) in &mut frames {
                if frame.button == button_entity {
                    border.set_if_neq(BorderColor::all(if hovered {
                        HOVER_BORDER
                    } else {
                        frame.base_border
                    }));
                }
            }
        }
    }
}

fn scroll_orbit_details(
    wheel: Res<AccumulatedMouseScroll>,
    mut panes: Query<
        (
            &OrbitDetailPane,
            &ComputedNode,
            &RelativeCursorPosition,
            &mut ScrollPosition,
        ),
        With<OrbitDetailPane>,
    >,
    views: Query<&OrbitView>,
) {
    if wheel.delta.y == 0.0 {
        return;
    }
    let scaled_delta = wheel.delta.y * (DETAIL_SCROLL_STEP_PX / 32.0);
    for (pane, node, cursor, mut position) in &mut panes {
        if views.get(pane.view).is_ok_and(|view| view.accepts_input) {
            scroll_hovered(scaled_delta, cursor, node, &mut position);
        }
    }
}

fn rebuild_orbit_canvas(
    canvas: &mut ChildSpawnerCommands,
    view: Entity,
    catalog: &Skills,
    data: &OrbitViewData,
    selected: OrbitTarget,
    connecting: &BTreeSet<ContentId>,
    projection: &OrbitProjection,
) {
    spawn_guide_rings_and_labels(canvas, projection);
    spawn_links(canvas, catalog, data, selected, connecting, projection);
    spawn_centre_node(canvas, view, selected, projection);
    for skill in &catalog.skills {
        if let Some(&pos) = projection.node_positions.get(&skill.id) {
            spawn_skill_node(
                canvas,
                view,
                catalog,
                data,
                skill.id,
                &skill.name,
                skill.max_rank(),
                pos,
                selected,
                connecting.contains(&skill.id),
                projection,
            );
        }
    }
}

fn spawn_guide_rings_and_labels(canvas: &mut ChildSpawnerCommands, projection: &OrbitProjection) {
    for (radius, color) in [
        (Some(projection.entry_ring_radius_px), RING_ENTRY),
        (projection.hybrid_ring_radius_px, RING_HYBRID),
    ] {
        if let Some(r) = radius {
            let diameter = r * 2.0;
            canvas.spawn((
                Node {
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(percent(50)),
                    ..absolute_node(projection.centre_px - Vec2::splat(r), Vec2::splat(diameter))
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(color),
                Pickable::IGNORE,
            ));
        }
    }

    for &(branch, _) in &projection.branch_labels {
        let top_left = projection.label_rect_top_left(branch);
        let label_size = projection.label_size_for(branch);
        canvas
            .spawn((
                OrbitBranchLabel(branch),
                Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..absolute_node(top_left, label_size)
                },
                Pickable::IGNORE,
            ))
            .with_child((
                Text::new(branch.label()),
                mono_styled_text(11.0, branch_color(branch)),
                TextLayout::justify(Justify::Center),
                Pickable::IGNORE,
            ));
    }
}

fn spawn_links(
    canvas: &mut ChildSpawnerCommands,
    catalog: &Skills,
    data: &OrbitViewData,
    selected: OrbitTarget,
    connecting: &BTreeSet<ContentId>,
    projection: &OrbitProjection,
) {
    for &entry in &catalog.centre_links {
        if let Some(end) = projection.position_of(OrbitTarget::Skill(entry)) {
            let state = classify_link_state(
                data,
                OrbitTarget::Centre,
                OrbitTarget::Skill(entry),
                selected,
                connecting,
            );
            spawn_link_segment(canvas, projection.centre_px, end, state);
        }
    }
    for link in &catalog.links {
        let (Some(start), Some(end)) = (
            projection.position_of(OrbitTarget::Skill(link.from)),
            projection.position_of(OrbitTarget::Skill(link.to)),
        ) else {
            continue;
        };
        let state = classify_link_state(
            data,
            OrbitTarget::Skill(link.from),
            OrbitTarget::Skill(link.to),
            selected,
            connecting,
        );
        spawn_link_segment(canvas, start, end, state);
    }
}

fn spawn_link_segment(
    canvas: &mut ChildSpawnerCommands,
    start: Vec2,
    end: Vec2,
    state: OrbitLinkState,
) {
    let delta = end - start;
    let total_len = delta.length();
    if total_len <= 1.0 {
        return;
    }
    let angle = delta.to_angle();
    let (color, thickness, dashed) = match state {
        OrbitLinkState::Confirmed => (LINK_CONFIRMED, 3.5, false),
        OrbitLinkState::Proposed => (LINK_PROPOSED, 3.0, true),
        OrbitLinkState::ConnectingHint => (LINK_HINT, 2.5, true),
        OrbitLinkState::Inactive => (LINK_INACTIVE, 1.6, false),
    };
    if !dashed {
        let size = Vec2::new(total_len, thickness);
        canvas.spawn((
            absolute_node((start + end - size) * 0.5, size),
            UiTransform::from_rotation(Rot2::radians(angle)),
            BackgroundColor(color),
            Pickable::IGNORE,
        ));
        return;
    }
    let dir = delta / total_len;
    let mut offset = 0.0f32;
    while offset < total_len {
        let seg_len = DASH_LENGTH_PX.min(total_len - offset);
        if seg_len <= 0.5 {
            break;
        }
        let mid = start + dir * (offset + seg_len * 0.5);
        let size = Vec2::new(seg_len, thickness);
        canvas.spawn((
            absolute_node(mid - size * 0.5, size),
            UiTransform::from_rotation(Rot2::radians(angle)),
            BackgroundColor(color),
            Pickable::IGNORE,
        ));
        offset += DASH_LENGTH_PX + DASH_GAP_PX;
    }
}

fn spawn_centre_node(
    canvas: &mut ChildSpawnerCommands,
    view: Entity,
    selected: OrbitTarget,
    projection: &OrbitProjection,
) {
    let d = projection.node_diameter_px;
    let pos = projection.centre_px;
    let is_selected = selected == OrbitTarget::Centre;
    let font_size = (d * 0.34).clamp(NODE_FONT_MIN_PX, NODE_FONT_MAX_PX);
    let mut button_entity = Entity::PLACEHOLDER;

    canvas
        .spawn((
            OrbitNodeButton {
                view,
                target: OrbitTarget::Centre,
            },
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..absolute_node(pos - Vec2::splat(d * 0.5), Vec2::splat(d))
            },
            FocusPolicy::Pass,
        ))
        .observe(on_node_click)
        .with_children(|button| {
            button_entity = button.target_entity();
            if is_selected {
                spawn_selection_reticle(button, d);
            }
            button.spawn((
                OrbitNodeFrame {
                    button: button_entity,
                    base_border: CENTRE_BORDER,
                },
                Node {
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::all(percent(50)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..absolute_node(Vec2::ZERO, Vec2::splat(d))
                },
                BackgroundColor(CENTRE_FILL),
                BorderColor::all(CENTRE_BORDER),
                Pickable::IGNORE,
            ));
            let diamond_side = d * 0.44;
            button.spawn((
                Node {
                    border: UiRect::all(px(1)),
                    ..absolute_node(
                        Vec2::splat((d - diamond_side) * 0.5),
                        Vec2::splat(diamond_side),
                    )
                },
                UiTransform::from_rotation(Rot2::radians(std::f32::consts::FRAC_PI_4)),
                BackgroundColor(Color::NONE),
                BorderColor::all(RING_ENTRY.with_alpha(0.65)),
                Pickable::IGNORE,
            ));
            button.spawn((
                Text::new("O"),
                mono_styled_text(font_size, TEXT_PRIMARY),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_skill_node(
    canvas: &mut ChildSpawnerCommands,
    view: Entity,
    catalog: &Skills,
    data: &OrbitViewData,
    id: ContentId,
    name: &str,
    max_rank: usize,
    pos: Vec2,
    selected: OrbitTarget,
    is_connecting_neighbour: bool,
    projection: &OrbitProjection,
) {
    let Some(definition) = catalog.get(id) else {
        return;
    };
    let category = classify_orbit_node(catalog, definition);
    let node_state = classify_node_state(catalog, data, id);
    let is_selected = selected == OrbitTarget::Skill(id);
    let d = projection.node_diameter_px;
    let font_size = (d * 0.31).clamp(NODE_FONT_MIN_PX, NODE_FONT_MAX_PX);
    let confirmed = data.confirmed_rank(id);
    let effective = data.effective_rank(id);
    let added = data.added_draft_ranks(id);
    let monogram = skill_monogram(name);

    let (fill, border, text_color, border_width) = match node_state {
        OrbitNodeState::Locked => (LOCKED_FILL, LOCKED_BORDER, LOCKED_TEXT, 1.0),
        OrbitNodeState::Available => (AVAILABLE_FILL, AVAILABLE_BORDER, TEXT_PRIMARY, 2.5),
        OrbitNodeState::Learned => (LEARNED_FILL, LEARNED_BORDER, LEARNED_TEXT, 2.0),
        OrbitNodeState::Proposed => (PROPOSED_FILL, PROPOSED_BORDER, PROPOSED_TEXT, 2.5),
    };
    let hybrid_border = match (category, node_state) {
        (OrbitCategory::Hybrid(..), OrbitNodeState::Available) => Color::srgb(0.86, 0.78, 1.0),
        _ => border,
    };

    let mut button_entity = Entity::PLACEHOLDER;
    canvas
        .spawn((
            OrbitNodeButton {
                view,
                target: OrbitTarget::Skill(id),
            },
            OrbitNodeVisualState(node_state),
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..absolute_node(pos - Vec2::splat(d * 0.5), Vec2::splat(d))
            },
            FocusPolicy::Pass,
        ))
        .observe(on_node_click)
        .with_children(|button| {
            button_entity = button.target_entity();
            if is_connecting_neighbour {
                spawn_connecting_ring(button, id, d);
            }
            if is_selected {
                spawn_selection_reticle(button, d);
            }
            spawn_node_shape(
                button,
                button_entity,
                category.is_hybrid(),
                node_state == OrbitNodeState::Proposed,
                d,
                fill,
                hybrid_border,
                border_width,
            );
            button.spawn((
                Text::new(monogram),
                mono_styled_text(font_size, text_color),
                Pickable::IGNORE,
            ));
            spawn_state_badge(button, node_state, added, d);
            spawn_rank_pips(
                button,
                confirmed,
                effective,
                max_rank,
                d,
                projection.rank_pip_offset_y(),
            );
        });
}

fn spawn_node_shape(
    button: &mut ChildSpawnerCommands,
    button_entity: Entity,
    is_hybrid: bool,
    double_ring: bool,
    d: f32,
    fill: Color,
    border: Color,
    border_width: f32,
) {
    if is_hybrid {
        let side = d * std::f32::consts::FRAC_1_SQRT_2;
        let offset = Vec2::splat((d - side) * 0.5);
        button.spawn((
            OrbitNodeFrame {
                button: button_entity,
                base_border: border,
            },
            Node {
                border: UiRect::all(px(border_width)),
                ..absolute_node(offset, Vec2::splat(side))
            },
            UiTransform::from_rotation(Rot2::radians(std::f32::consts::FRAC_PI_4)),
            BackgroundColor(fill),
            BorderColor::all(border),
            Pickable::IGNORE,
        ));
        if double_ring {
            let inner = (side - 6.0).max(4.0);
            button.spawn((
                Node {
                    border: UiRect::all(px(1)),
                    ..absolute_node(Vec2::splat((d - inner) * 0.5), Vec2::splat(inner))
                },
                UiTransform::from_rotation(Rot2::radians(std::f32::consts::FRAC_PI_4)),
                BackgroundColor(Color::NONE),
                BorderColor::all(PROPOSED_BORDER.with_alpha(0.7)),
                Pickable::IGNORE,
            ));
        }
    } else {
        button.spawn((
            OrbitNodeFrame {
                button: button_entity,
                base_border: border,
            },
            Node {
                border: UiRect::all(px(border_width)),
                border_radius: BorderRadius::all(percent(50)),
                ..absolute_node(Vec2::ZERO, Vec2::splat(d))
            },
            BackgroundColor(fill),
            BorderColor::all(border),
            Pickable::IGNORE,
        ));
        if double_ring {
            let inner = (d - 7.0).max(4.0);
            button.spawn((
                Node {
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(percent(50)),
                    ..absolute_node(Vec2::splat((d - inner) * 0.5), Vec2::splat(inner))
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(PROPOSED_BORDER.with_alpha(0.7)),
                Pickable::IGNORE,
            ));
        }
    }
}

fn spawn_selection_reticle(button: &mut ChildSpawnerCommands, d: f32) {
    let outer = d + 10.0;
    let offset = (d - outer) * 0.5;
    button.spawn((
        Node {
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(4)),
            ..absolute_node(Vec2::splat(offset), Vec2::splat(outer))
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(SELECTION_RETICLE),
        Pickable::IGNORE,
    ));
    let tick = 5.0;
    for (tx, ty) in [
        (offset - 2.0, offset - 2.0),
        (offset + outer - tick + 2.0, offset - 2.0),
        (offset - 2.0, offset + outer - tick + 2.0),
        (offset + outer - tick + 2.0, offset + outer - tick + 2.0),
    ] {
        button.spawn((
            absolute_node(Vec2::new(tx, ty), Vec2::splat(tick)),
            BackgroundColor(SELECTION_RETICLE),
            Pickable::IGNORE,
        ));
    }
}

fn spawn_connecting_ring(button: &mut ChildSpawnerCommands, id: ContentId, d: f32) {
    let outer = d + 14.0;
    let offset = (d - outer) * 0.5;
    button.spawn((
        OrbitConnectingHighlight(id),
        Node {
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(percent(50)),
            ..absolute_node(Vec2::splat(offset), Vec2::splat(outer))
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(LINK_HINT),
        Pickable::IGNORE,
    ));
}

fn spawn_state_badge(
    button: &mut ChildSpawnerCommands,
    node_state: OrbitNodeState,
    added: u8,
    d: f32,
) {
    // Badges stay inside the node box so node-extent layout checks cover them.
    let compact = d < 28.0;
    match node_state {
        OrbitNodeState::Locked => {
            let (badge_size, icon_scale) = if compact { (11.0, 0.72) } else { (13.0, 0.85) };
            let offset = Vec2::new(d - badge_size - 1.0, 1.0);
            let icon_center = Vec2::splat((badge_size - 2.0) * 0.5);
            button
                .spawn((
                    Node {
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(percent(50)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..absolute_node(offset, Vec2::splat(badge_size))
                    },
                    BackgroundColor(LOCK_BADGE_BG),
                    BorderColor::all(LOCK_BADGE_FG),
                    Pickable::IGNORE,
                ))
                .with_children(|badge| {
                    spawn_padlock_icon(badge, icon_center, icon_scale);
                });
        }
        OrbitNodeState::Proposed => {
            let label = format!("+{added}");
            let (size, font_size) = if compact {
                (Vec2::new(15.0, 11.0), 8.0)
            } else {
                (Vec2::new(18.0, 13.0), 9.0)
            };
            let offset = Vec2::new(d - size.x - 1.0, 1.0);
            button
                .spawn((
                    Node {
                        padding: UiRect::axes(px(if compact { 2.0 } else { 3.0 }), px(0)),
                        border_radius: BorderRadius::all(px(3)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..absolute_node(offset, size)
                    },
                    BackgroundColor(PROPOSED_BADGE_BG),
                    Pickable::IGNORE,
                ))
                .with_child((
                    Text::new(label),
                    mono_styled_text(font_size, PROPOSED_BADGE_FG),
                    Pickable::IGNORE,
                ));
        }
        OrbitNodeState::Available | OrbitNodeState::Learned => {}
    }
}

fn spawn_padlock_icon(parent: &mut ChildSpawnerCommands, center: Vec2, scale: f32) {
    let shackle_w = 5.0 * scale;
    let shackle_h = 4.5 * scale;
    let body_w = 7.0 * scale;
    let body_h = 5.0 * scale;
    parent.spawn((
        Node {
            border: UiRect::all(px(1.2 * scale)),
            border_radius: BorderRadius::all(percent(50)),
            ..absolute_node(
                Vec2::new(center.x - shackle_w * 0.5, center.y - 4.0 * scale),
                Vec2::new(shackle_w, shackle_h),
            )
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(LOCK_BADGE_FG),
        Pickable::IGNORE,
    ));
    parent.spawn((
        Node {
            border_radius: BorderRadius::all(px(1.0)),
            ..absolute_node(
                Vec2::new(center.x - body_w * 0.5, center.y - 0.5 * scale),
                Vec2::new(body_w, body_h),
            )
        },
        BackgroundColor(LOCK_BADGE_FG),
        Pickable::IGNORE,
    ));
}

fn spawn_rank_pips(
    button: &mut ChildSpawnerCommands,
    confirmed: u8,
    effective: u8,
    max_rank: usize,
    d: f32,
    offset_y: f32,
) {
    let pip = 5.5;
    let gap = 2.5;
    let max_u16 = u16::try_from(max_rank).expect("max rank fits in u16");
    let count_f = f32::from(max_u16);
    let total_w = count_f * pip + (count_f - 1.0).max(0.0) * gap;
    let start_x = (d - total_w) * 0.5;
    let top_y = d * 0.5 + offset_y;
    for index in 0..max_rank {
        let rank_num = u8::try_from(index + 1).expect("rank index fits in u8");
        let (fill, border) = if rank_num <= confirmed {
            (LEARNED_FILL, LEARNED_BORDER)
        } else if rank_num <= effective {
            (PROPOSED_BADGE_BG, PROPOSED_BORDER)
        } else {
            (CHART_BG, LOCKED_BORDER)
        };
        let index_f = f32::from(u16::try_from(index).expect("rank index fits in u16"));
        button.spawn((
            OrbitRankPip,
            Node {
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(percent(50)),
                ..absolute_node(
                    Vec2::new(start_x + index_f * (pip + gap), top_y),
                    Vec2::splat(pip),
                )
            },
            BackgroundColor(fill),
            BorderColor::all(border),
            Pickable::IGNORE,
        ));
    }
}

fn rebuild_orbit_detail(
    content: &mut ChildSpawnerCommands,
    view: Entity,
    snapshot: &OrbitDetailSnapshot,
) {
    spawn_detail_field(
        content,
        view,
        OrbitDetailField::Category,
        &snapshot.category_line,
        12.0,
        TEXT_GOLD,
        false,
    );
    content
        .spawn(Node {
            width: percent(100),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Baseline,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(8),
            row_gap: px(2),
            ..default()
        })
        .with_children(|top| {
            spawn_detail_field(
                top,
                view,
                OrbitDetailField::Title,
                &snapshot.title,
                19.0,
                TEXT_PRIMARY,
                false,
            );
            let badge_color = match snapshot.state {
                Some(OrbitNodeState::Locked) => TEXT_WARNING,
                Some(OrbitNodeState::Proposed) => TEXT_GOLD,
                Some(OrbitNodeState::Learned) => TEXT_TEAL,
                Some(OrbitNodeState::Available) => AVAILABLE_BORDER,
                None => TEXT_TEAL,
            };
            spawn_detail_field(
                top,
                view,
                OrbitDetailField::StateBadge,
                &snapshot.state_badge,
                12.5,
                badge_color,
                true,
            );
        });
    spawn_detail_field(
        content,
        view,
        OrbitDetailField::RankHeadline,
        &snapshot.rank_headline,
        13.5,
        TEXT_GOLD,
        true,
    );
    spawn_detail_field(
        content,
        view,
        OrbitDetailField::Description,
        &snapshot.description,
        13.5,
        TEXT_MUTED,
        false,
    );
    if !snapshot.blocker_lines.is_empty() {
        content
            .spawn((
                Node {
                    width: percent(100),
                    padding: UiRect::all(px(8)),
                    border: UiRect::all(px(1)),
                    row_gap: px(3),
                    ..column()
                },
                BackgroundColor(BLOCKER_BG),
                BorderColor::all(BLOCKER_BORDER),
            ))
            .with_children(|box_node| {
                box_node.spawn((
                    Text::new(snapshot.blocker_heading),
                    styled_text(12.0, TEXT_WARNING),
                    Pickable::IGNORE,
                ));
                spawn_detail_field(
                    box_node,
                    view,
                    OrbitDetailField::Blockers,
                    &snapshot.blocker_lines.join("\n"),
                    12.5,
                    TEXT_WARNING,
                    false,
                );
            });
    }
    spawn_effect_card(
        content,
        &snapshot.current_heading,
        &snapshot.current_description,
        &snapshot.current_effects,
    );
    if let (Some(heading), Some(description)) =
        (&snapshot.proposed_heading, &snapshot.proposed_description)
    {
        spawn_effect_card(content, heading, description, &snapshot.proposed_effects);
    }
    spawn_effect_card(
        content,
        &snapshot.next_heading,
        &snapshot.next_description,
        &snapshot.next_effects,
    );
    spawn_prerequisites_card(content, view, snapshot);
    if !snapshot.centre_entries.is_empty() {
        spawn_centre_entries_card(content, &snapshot.centre_entries);
    }
    if !snapshot.rank_ladder.is_empty() {
        spawn_rank_ladder(content, snapshot);
    }
    spawn_detail_field(
        content,
        view,
        OrbitDetailField::OwnerNote,
        snapshot.owner_note,
        11.5,
        TEXT_MUTED,
        false,
    );
}

fn spawn_detail_field(
    parent: &mut ChildSpawnerCommands,
    view: Entity,
    field: OrbitDetailField,
    value: &str,
    size: f32,
    color: Color,
    mono: bool,
) {
    let style = if mono {
        mono_styled_text(size, color)
    } else {
        styled_text(size, color)
    };
    parent.spawn((
        field,
        OrbitFieldOwner { view, field },
        Text::new(value),
        style,
        Pickable::IGNORE,
    ));
}

fn spawn_effect_card(
    content: &mut ChildSpawnerCommands,
    heading: &str,
    description: &str,
    effects: &[OrbitEffectLine],
) {
    content
        .spawn((
            Node {
                width: percent(100),
                padding: UiRect::all(px(8)),
                border: UiRect::all(px(1)),
                row_gap: px(3),
                ..column()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(MENU_IDLE_BORDER),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new(heading),
                styled_text(11.5, TEXT_MUTED),
                Pickable::IGNORE,
            ));
            card.spawn((
                Text::new(description),
                styled_text(13.0, TEXT_PRIMARY),
                Pickable::IGNORE,
            ));
            for effect in effects {
                if effect.is_drawback {
                    card.spawn((
                        OrbitDrawbackLine,
                        Text::new(&effect.text),
                        styled_text(12.5, TEXT_WARNING),
                        Pickable::IGNORE,
                    ));
                } else {
                    card.spawn((
                        Text::new(&effect.text),
                        styled_text(12.0, TEXT_TEAL),
                        Pickable::IGNORE,
                    ));
                }
            }
        });
}

fn spawn_prerequisites_card(
    content: &mut ChildSpawnerCommands,
    view: Entity,
    snapshot: &OrbitDetailSnapshot,
) {
    content
        .spawn((
            Node {
                width: percent(100),
                padding: UiRect::all(px(8)),
                border: UiRect::all(px(1)),
                row_gap: px(3),
                ..column()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(RULE),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new("Prerequisites (permanent attributes only)"),
                styled_text(11.5, TEXT_MUTED),
                Pickable::IGNORE,
            ));
            card.spawn((
                Text::new(&snapshot.skill_point_line),
                styled_text(
                    12.5,
                    if snapshot.skill_point_met {
                        TEXT_TEAL
                    } else {
                        TEXT_WARNING
                    },
                ),
                Pickable::IGNORE,
            ));
            for req in &snapshot.attribute_lines {
                spawn_requirement_row(card, req);
            }
            spawn_detail_field(
                card,
                view,
                OrbitDetailField::Connection,
                &snapshot.connection_line,
                12.5,
                if snapshot.connection_met {
                    TEXT_TEAL
                } else {
                    TEXT_WARNING
                },
                false,
            );
        });
}

fn spawn_requirement_row(parent: &mut ChildSpawnerCommands, req: &OrbitRequirementLine) {
    parent.spawn((
        OrbitRequirementRow {
            attribute: req.attribute,
            met: req.met,
        },
        Text::new(req.label()),
        styled_text(12.5, if req.met { TEXT_TEAL } else { TEXT_WARNING }),
        Pickable::IGNORE,
    ));
}

fn spawn_centre_entries_card(content: &mut ChildSpawnerCommands, entries: &[String]) {
    content
        .spawn((
            Node {
                width: percent(100),
                padding: UiRect::all(px(8)),
                border: UiRect::all(px(1)),
                row_gap: px(3),
                ..column()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(RULE),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new("Entry Perks"),
                styled_text(11.5, TEXT_MUTED),
                Pickable::IGNORE,
            ));
            for entry in entries {
                card.spawn((
                    Text::new(entry),
                    styled_text(12.5, TEXT_PRIMARY),
                    Pickable::IGNORE,
                ));
            }
        });
}

fn spawn_rank_ladder(content: &mut ChildSpawnerCommands, snapshot: &OrbitDetailSnapshot) {
    content
        .spawn((
            Node {
                width: percent(100),
                padding: UiRect::all(px(8)),
                border: UiRect::all(px(1)),
                row_gap: px(5),
                ..column()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(RULE),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new("All Ranks"),
                styled_text(11.5, TEXT_MUTED),
                Pickable::IGNORE,
            ));
            for rank in &snapshot.rank_ladder {
                card.spawn(Node {
                    width: percent(100),
                    row_gap: px(2),
                    ..column()
                })
                .with_children(|row| {
                    row.spawn((
                        Text::new(format!("Rank {}  ·  {}", rank.rank, rank.status_label)),
                        styled_text(12.0, TEXT_GOLD),
                        Pickable::IGNORE,
                    ));
                    row.spawn((
                        Text::new(&rank.description),
                        styled_text(12.0, TEXT_PRIMARY),
                        Pickable::IGNORE,
                    ));
                    for effect in &rank.effects {
                        if effect.is_drawback {
                            row.spawn((
                                Text::new(&effect.text),
                                styled_text(11.5, TEXT_WARNING),
                                Pickable::IGNORE,
                            ));
                        }
                    }
                    let req_summary = rank
                        .requirements
                        .iter()
                        .map(OrbitRequirementLine::label)
                        .collect::<Vec<_>>()
                        .join(", ");
                    row.spawn((
                        Text::new(format!("Requires: {req_summary}")),
                        styled_text(11.5, TEXT_MUTED),
                        Pickable::IGNORE,
                    ));
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        attributes::AttributeRanks,
        content::test_skills,
        controls::{Binding, KeybindSlot},
        level::Level,
        skills::SkillRanks,
    };

    fn level(value: u32) -> Level {
        Level::new(value).expect("valid test level")
    }

    fn build_test_app(data: OrbitViewData, bindings: Keybinds) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, OrbitUiPlugin))
            .insert_resource(test_skills().clone())
            .insert_resource(bindings)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<AccumulatedMouseScroll>();
        let mut view_entity = Entity::PLACEHOLDER;
        let bindings_copy = *app.world().resource::<Keybinds>();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        {
            let mut commands = Commands::new(&mut queue, app.world());
            commands
                .spawn(ComputedNode {
                    size: Vec2::new(1000.0, 600.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                })
                .with_children(|root| {
                    view_entity = spawn_orbit_view(root, OrbitView::new(data), &bindings_copy);
                });
        }
        queue.apply(app.world_mut());
        // Supply laid-out computed sizes so the headless app renders canvas & details.
        let canvas = app
            .world_mut()
            .query::<(Entity, &OrbitGraphCanvas)>()
            .single(app.world())
            .expect("one canvas")
            .0;
        app.world_mut()
            .entity_mut(view_entity)
            .insert(ComputedNode {
                size: Vec2::new(1000.0, 600.0),
                inverse_scale_factor: 1.0,
                ..default()
            });
        app.world_mut().entity_mut(canvas).insert(ComputedNode {
            size: Vec2::new(560.0, 500.0),
            inverse_scale_factor: 1.0,
            ..default()
        });
        app.update();
        (app, view_entity)
    }

    fn field_text(app: &mut App, view: Entity, wanted: OrbitDetailField) -> Option<String> {
        let mut query = app.world_mut().query::<(&OrbitFieldOwner, &Text)>();
        query
            .iter(app.world())
            .find(|(owner, _)| owner.view == view && owner.field == wanted)
            .map(|(_, text)| text.0.clone())
    }

    fn button_for(app: &mut App, view: Entity, target: OrbitTarget) -> Entity {
        let mut query = app.world_mut().query::<(Entity, &OrbitNodeButton)>();
        query
            .iter(app.world())
            .find(|(_, button)| button.view == view && button.target == target)
            .expect("button exists for target")
            .0
    }

    fn press_menu_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn selected_target(app: &App, view: Entity) -> OrbitTarget {
        app.world().get::<OrbitView>(view).expect("view").selected()
    }

    #[test]
    fn rebound_keyboard_and_pointer_switch_seamlessly_without_spending_points() {
        let catalog = test_skills();
        let footwork = ContentId::new("footwork");
        let close_quarters = ContentId::new("close_quarters");
        let battlemage = ContentId::new("battlemage");
        let skirmisher = ContentId::new("skirmisher");

        let mut bindings = Keybinds::default();
        bindings.clear_slot(Control::MenuUp, KeybindSlot::Primary);
        bindings.clear_slot(Control::MenuUp, KeybindSlot::Secondary);
        bindings
            .assign(
                Control::MenuUp,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyK),
            )
            .expect("rebind MenuUp");
        bindings.clear_slot(Control::MenuRight, KeybindSlot::Primary);
        bindings.clear_slot(Control::MenuRight, KeybindSlot::Secondary);
        bindings
            .assign(
                Control::MenuRight,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyO),
            )
            .expect("rebind MenuRight");

        let starting_attrs = AttributeRanks::default()
            .with_rank(AttributeId::Strength, 5)
            .with_rank(AttributeId::Focus, 5);
        let starting_ranks = SkillRanks::default();
        let initial_data =
            OrbitViewData::read_only(starting_ranks.clone(), starting_attrs, level(4), 2);
        let initial_points = initial_data.remaining_skill_points();

        let (mut app, view_entity) = build_test_app(initial_data, bindings);

        // Press rebound MenuUp (KeyK) -> footwork.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyK);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert_eq!(
            app.world()
                .get::<OrbitView>(view_entity)
                .expect("view")
                .selected(),
            OrbitTarget::Skill(footwork)
        );
        assert_eq!(
            field_text(&mut app, view_entity, OrbitDetailField::Title).as_deref(),
            Some(catalog.get(footwork).expect("footwork").name.as_str())
        );

        // Press rebound MenuRight (KeyO) -> close_quarters -> skirmisher (hybrid).
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyO);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert_eq!(
            app.world()
                .get::<OrbitView>(view_entity)
                .expect("view")
                .selected(),
            OrbitTarget::Skill(close_quarters)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyO);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert_eq!(
            app.world()
                .get::<OrbitView>(view_entity)
                .expect("view")
                .selected(),
            OrbitTarget::Skill(skirmisher)
        );
        assert_eq!(
            field_text(&mut app, view_entity, OrbitDetailField::Title).as_deref(),
            Some(catalog.get(skirmisher).expect("skirmisher").name.as_str())
        );

        // Click locked disconnected battlemage node via PointerClick observer.
        let battlemage_btn = button_for(&mut app, view_entity, OrbitTarget::Skill(battlemage));
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(battlemage_btn));
        app.update();
        assert_eq!(
            app.world()
                .get::<OrbitView>(view_entity)
                .expect("view")
                .selected(),
            OrbitTarget::Skill(battlemage)
        );
        let mut req_rows = app.world_mut().query::<&OrbitRequirementRow>();
        let unmet: Vec<AttributeId> = req_rows
            .iter(app.world())
            .filter(|row| !row.met)
            .map(|row| row.attribute)
            .collect();
        assert!(unmet.contains(&AttributeId::Focus) && unmet.contains(&AttributeId::Strength));

        // Verify connecting highlights rendered for battlemage's neighbours.
        let mut highlights = app.world_mut().query::<&OrbitConnectingHighlight>();
        let highlighted: BTreeSet<ContentId> = highlights.iter(app.world()).map(|h| h.0).collect();
        assert!(highlighted.contains(&ContentId::new("still_focus")));
        assert!(highlighted.contains(&ContentId::new("wide_sweep")));

        // Switch back to keyboard (MenuRight -> wide_sweep).
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyO);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert_eq!(
            app.world()
                .get::<OrbitView>(view_entity)
                .expect("view")
                .selected(),
            OrbitTarget::Skill(ContentId::new("wide_sweep"))
        );

        // Confirm zero points spent and confirmed ranks unchanged.
        let view = app.world().get::<OrbitView>(view_entity).expect("view");
        assert_eq!(view.data().confirmed_ranks, starting_ranks);
        assert_eq!(view.data().remaining_skill_points(), initial_points);
    }

    #[test]
    fn runtime_input_toggle_gates_keyboard_and_pointer_without_despawning_the_view() {
        let footwork = ContentId::new("footwork");
        let battlemage = ContentId::new("battlemage");
        let close_quarters = ContentId::new("close_quarters");
        let data = OrbitViewData::read_only(
            SkillRanks::default(),
            AttributeRanks::default(),
            level(4),
            2,
        );
        let (mut app, view_entity) = build_test_app(data, Keybinds::default());

        // Keyboard routing off at runtime: MenuUp from the centre is ignored,
        // while pointer selection (accepts_input still on) works.
        app.world_mut()
            .get_mut::<OrbitView>(view_entity)
            .expect("view")
            .set_input(true, false);
        press_menu_key(&mut app, KeyCode::KeyW);
        assert_eq!(selected_target(&app, view_entity), OrbitTarget::Centre);
        let footwork_btn = button_for(&mut app, view_entity, OrbitTarget::Skill(footwork));
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(footwork_btn));
        app.update();
        assert_eq!(
            selected_target(&app, view_entity),
            OrbitTarget::Skill(footwork)
        );

        // Input off entirely, as for a hidden or inactive embedded page:
        // pointer clicks and MenuRight are both ignored.
        app.world_mut()
            .get_mut::<OrbitView>(view_entity)
            .expect("view")
            .set_input(false, true);
        let battlemage_btn = button_for(&mut app, view_entity, OrbitTarget::Skill(battlemage));
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(battlemage_btn));
        app.update();
        assert_eq!(
            selected_target(&app, view_entity),
            OrbitTarget::Skill(footwork)
        );
        press_menu_key(&mut app, KeyCode::KeyD);
        assert_eq!(
            selected_target(&app, view_entity),
            OrbitTarget::Skill(footwork)
        );

        // Re-enabled without respawning: navigation resumes from the
        // preserved selection (MenuRight from footwork reaches close_quarters).
        app.world_mut()
            .get_mut::<OrbitView>(view_entity)
            .expect("view")
            .set_input(true, true);
        press_menu_key(&mut app, KeyCode::KeyD);
        assert_eq!(
            selected_target(&app, view_entity),
            OrbitTarget::Skill(close_quarters)
        );
    }

    #[test]
    fn detail_wheel_uses_pointer_eligibility_even_without_keyboard_focus() {
        let data = OrbitViewData::read_only(
            SkillRanks::default(),
            AttributeRanks::default(),
            level(4),
            2,
        );
        let (mut app, view_entity) = build_test_app(data, Keybinds::default());
        let pane = app
            .world_mut()
            .query::<(Entity, &OrbitDetailPane)>()
            .iter(app.world())
            .find(|(_, pane)| pane.view == view_entity)
            .map(|(entity, _)| entity)
            .expect("view detail pane exists");
        let footwork_button = button_for(
            &mut app,
            view_entity,
            OrbitTarget::Skill(ContentId::new("footwork")),
        );
        let frame = app
            .world_mut()
            .query::<(Entity, &OrbitNodeFrame)>()
            .iter(app.world())
            .find(|(_, frame)| frame.button == footwork_button)
            .map(|(entity, _)| entity)
            .expect("node frame exists");
        let base_border = app
            .world()
            .get::<BorderColor>(frame)
            .expect("border")
            .clone();
        app.world_mut()
            .entity_mut(pane)
            .insert(ComputedNode::default())
            .insert(RelativeCursorPosition {
                cursor_over: true,
                normalized: Some(Vec2::ZERO),
            })
            .insert(ScrollPosition(Vec2::ZERO));
        app.world_mut()
            .get_mut::<OrbitView>(view_entity)
            .expect("view")
            .set_input(false, false);
        app.world_mut()
            .entity_mut(footwork_button)
            .insert(PickingInteraction::Hovered);
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta
            .y = -1.0;
        app.update();
        assert_eq!(
            app.world().get::<ScrollPosition>(pane).expect("scroll").0.y,
            0.0,
            "an inactive view ignores wheel input"
        );
        assert_eq!(
            app.world().get::<BorderColor>(frame).expect("border"),
            &base_border,
            "an inactive view does not show node hover feedback"
        );

        app.world_mut()
            .get_mut::<OrbitView>(view_entity)
            .expect("view")
            .set_input(true, false);
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta
            .y = -1.0;
        app.update();
        assert!(
            app.world().get::<ScrollPosition>(pane).expect("scroll").0.y > 0.0,
            "an input eligible view scrolls even when it does not own keyboard focus"
        );
        assert_ne!(
            app.world().get::<BorderColor>(frame).expect("border"),
            &base_border,
            "an input eligible view shows node hover feedback"
        );
    }

    #[test]
    fn idle_frames_preserve_node_entities_and_view_revision() {
        // Guards picking identity stability: rebuilding on idle frames would
        // despawn and respawn OrbitNodeButton entities beneath the pointer.
        let data = OrbitViewData::read_only(
            SkillRanks::default(),
            AttributeRanks::default(),
            level(4),
            2,
        );
        let (mut app, view_entity) = build_test_app(data, Keybinds::default());

        let revision_before = app
            .world()
            .get::<OrbitView>(view_entity)
            .expect("view")
            .revision();
        let mut query = app.world_mut().query::<(Entity, &OrbitNodeButton)>();
        let buttons_before: Vec<(Entity, OrbitTarget)> = query
            .iter(app.world())
            .map(|(entity, button)| (entity, button.target))
            .collect();
        assert!(!buttons_before.is_empty());

        for _ in 0..5 {
            app.update();
        }

        let revision_after = app
            .world()
            .get::<OrbitView>(view_entity)
            .expect("view")
            .revision();
        let buttons_after: Vec<(Entity, OrbitTarget)> = query
            .iter(app.world())
            .map(|(entity, button)| (entity, button.target))
            .collect();
        assert_eq!(revision_after, revision_before);
        assert_eq!(buttons_after, buttons_before);
    }
}
