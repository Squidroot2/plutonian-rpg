use crate::{
    GameState,
    attributes::AttributeUpdates,
    content::Items,
    controls::{Binding, Control, Keybinds},
    experience::ExperienceUpdates,
    player_menu::{MenuTab, PlayerMenu},
    ui::{inventory_ui, map_ui, powers_ui, quest_ui, text_style},
};
use bevy::{
    input::mouse::AccumulatedMouseScroll,
    prelude::*,
    ui::{FocusPolicy, RelativeCursorPosition, UiGlobalTransform},
};
use strum::VariantArray;

pub(crate) struct PlayerMenuPlugin;

/// Only movement over a control transfers keyboard focus. PickingInteraction
/// also changes when layout, scrolling or a new panel moves under a still mouse.
/// Each menu consumes each move once, including while a modal blocks input.
/// Bevy can retain messages across multiple frames between fixed updates.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct MenuPointer<'w, 's> {
    moves: Option<MessageReader<'w, 's, PointerMove>>,
}

impl MenuPointer<'_, '_> {
    pub(crate) fn target<T>(&mut self, mut lookup: impl FnMut(Entity) -> Option<T>) -> Option<T> {
        self.moves
            .as_mut()?
            .read()
            .filter_map(|event| lookup(event.entity))
            .last()
    }
}

#[cfg(test)]
pub(crate) fn pointer_move(entity: Entity) -> PointerMove {
    let click = crate::interaction::pointer_click(entity);
    PointerMove {
        entity,
        pointer: click.pointer,
        hit: click.hit,
        delta: Vec2::X,
    }
}

#[cfg(test)]
pub(crate) fn move_pointer(app: &mut App, entity: Entity) {
    app.add_message::<PointerMove>();
    app.world_mut().write_message(pointer_move(entity));
}

#[derive(Component)]
pub(crate) struct PlayerMenuScreen;

#[derive(Component)]
struct Page(MenuTab);

#[derive(Component)]
struct ScrollPane(MenuTab);

pub(crate) const PANEL: Color = Color::srgb(0.025, 0.055, 0.075);
pub(crate) const PANE: Color = Color::srgb(0.018, 0.038, 0.052);
pub(crate) const BUTTON: Color = Color::srgb(0.055, 0.105, 0.14);
pub(crate) const SELECTED: Color = Color::srgb(0.11, 0.26, 0.31);
pub(crate) const IDLE: Color = Color::srgb(0.04, 0.08, 0.13);
pub(crate) const DISABLED: Color = Color::srgb(0.065, 0.075, 0.08);
pub(crate) const MENU_SELECTED_BORDER: Color = Color::srgb(0.86, 0.94, 1.0);
pub(crate) const MENU_IDLE_BORDER: Color = Color::srgba(0.50, 0.65, 0.78, 0.48);

/// Tall enough to show every attribute on the Character tab without
/// scrolling, window height permitting.
const PLAYER_MENU_MAX_HEIGHT_PX: f32 = 820.0;

impl Plugin for PlayerMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerMenu>()
            .init_resource::<crate::attributes::CharacterSubtab>()
            .init_resource::<crate::attributes::SkillTreeOpen>()
            .add_systems(
                PreUpdate,
                powers_ui::navigate
                    .after(crate::pause::PauseInputSystems)
                    .run_if(|menu: Res<PlayerMenu>| menu.accepts(MenuTab::Powers)),
            )
            .add_systems(
                Update,
                crate::attributes::navigate_character
                    .after(crate::ui::orbit_ui::navigate_orbit_views)
                    .run_if(|menu: Res<PlayerMenu>| menu.accepts(MenuTab::Character)),
            )
            .add_systems(
                Update,
                (
                    setup.run_if(resource_exists::<Items>.and_then(run_once)),
                    visibility,
                    scroll,
                    (
                        powers_ui::refresh
                            .after(AttributeUpdates)
                            .after(crate::statuses::StatusSystems::Apply)
                            .run_if(|menu: Res<PlayerMenu>| menu.is_on(MenuTab::Powers)),
                        map_ui::refresh
                            .after(ExperienceUpdates)
                            .run_if(|menu: Res<PlayerMenu>| menu.is_on(MenuTab::Map)),
                    ),
                )
                    .chain(),
            )
            .add_systems(Last, close)
            .add_systems(
                OnExit(GameState::Playing),
                |mut menu: ResMut<PlayerMenu>| menu.hide(),
            );
    }
}

pub(crate) fn column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(8),
        ..default()
    }
}

pub(crate) fn scroll_pane(tab: MenuTab, width: Val) -> impl Bundle {
    (ScrollPane(tab), scrollable_pane(width))
}

pub(crate) fn scrollable_pane(width: Val) -> impl Bundle {
    (
        ScrollPosition::default(),
        RelativeCursorPosition::default(),
        Node {
            width,
            min_width: px(0),
            min_height: px(0),
            padding: UiRect::all(px(12)),
            overflow: Overflow::scroll_y(),
            ..column()
        },
        FocusPolicy::Pass,
        BackgroundColor(PANE),
    )
}

pub(crate) fn button() -> impl Bundle {
    (
        Node {
            min_height: px(34),
            padding: UiRect::axes(px(12), px(8)),
            flex_shrink: 0.0,
            ..default()
        },
        FocusPolicy::Pass,
        BackgroundColor(BUTTON),
    )
}

pub(crate) fn menu_direction(bindings: &Keybinds, keys: &ButtonInput<KeyCode>) -> isize {
    if bindings.just_pressed(Control::MenuUp, keys) {
        -1
    } else if bindings.just_pressed(Control::MenuDown, keys) {
        1
    } else {
        0
    }
}

/// Return the first bound label for a control (primary, else secondary),
/// or `None` when the control has no binding at all.
pub(crate) fn first_binding_label(bindings: &Keybinds, control: Control) -> Option<String> {
    bindings.bindings(control).next().map(Binding::label)
}

pub(crate) fn binding_label(bindings: &Keybinds, control: Control) -> String {
    first_binding_label(bindings, control).unwrap_or_else(|| "None".into())
}

/// A centered modal that follows the lifetime of an interaction state.
pub(crate) fn interaction_modal(state: GameState) -> impl Bundle {
    (DespawnOnExit(state), modal_overlay())
}

pub(crate) fn modal_overlay() -> impl Bundle {
    (
        GlobalZIndex(50),
        centered_overlay(),
        BackgroundColor(Color::srgba(0.005, 0.012, 0.025, 0.82)),
    )
}

fn centered_overlay() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

pub(crate) fn wide_panel() -> impl Bundle {
    panel_sized(percent(76), px(650))
}

fn panel_sized(height: Val, max_height: Val) -> impl Bundle {
    (
        Node {
            width: percent(94),
            max_width: px(940),
            height,
            max_height,
            padding: UiRect::all(px(16)),
            ..column()
        },
        BackgroundColor(PANEL),
    )
}

fn tab_label(tab: MenuTab) -> &'static str {
    match tab {
        MenuTab::Quest => "Quest",
        MenuTab::Inventory => "Inventory",
        MenuTab::Equipment => "Equipment",
        MenuTab::Character => "Character",
        MenuTab::Powers => "Powers",
        MenuTab::Map => "Map",
    }
}

fn setup(mut commands: Commands, bindings: Option<Res<Keybinds>>) {
    let default_bindings = Keybinds::default();
    let bindings = bindings.as_deref().unwrap_or(&default_bindings);
    commands
        .spawn((
            PlayerMenuScreen,
            GlobalZIndex(45),
            Visibility::Hidden,
            centered_overlay(),
            BackgroundColor(Color::srgba(0.005, 0.012, 0.025, 0.32)),
        ))
        .with_children(|screen| {
            let player_menu = panel_sized(percent(96), px(PLAYER_MENU_MAX_HEIGHT_PX));
            screen.spawn(player_menu).with_children(|panel| {
                panel
                    .spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        row_gap: px(6),
                        flex_wrap: FlexWrap::Wrap,
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|header| {
                        header
                            .spawn(Node {
                                column_gap: px(6),
                                flex_wrap: FlexWrap::Wrap,
                                ..default()
                            })
                            .with_children(|tabs| {
                                for &tab in MenuTab::VARIANTS {
                                    tabs.spawn((tab, button())).observe(select).with_child((
                                        Text::new(tab_label(tab)),
                                        text_style(17.0),
                                        Pickable::IGNORE,
                                    ));
                                }
                            });
                        header.spawn(button()).observe(close_button).with_child((
                            Text::new("Close  [Tab / Esc]"),
                            text_style(16.0),
                            Pickable::IGNORE,
                        ));
                    });
                panel
                    .spawn(Node {
                        flex_grow: 1.0,
                        min_height: px(0),
                        ..default()
                    })
                    .with_children(|body| {
                        for &tab in MenuTab::VARIANTS {
                            body.spawn((
                                Page(tab),
                                Visibility::Hidden,
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: percent(100),
                                    height: percent(100),
                                    column_gap: px(12),
                                    ..default()
                                },
                            ))
                            .with_children(|page| match tab {
                                MenuTab::Quest => quest_ui::spawn(page),
                                MenuTab::Inventory => inventory_ui::spawn(page),
                                MenuTab::Equipment => inventory_ui::spawn_equipment(page),
                                MenuTab::Character => {
                                    crate::attributes::spawn_character(page, bindings)
                                }
                                MenuTab::Powers => powers_ui::spawn(page),
                                MenuTab::Map => map_ui::spawn(page),
                            });
                        }
                    });
            });
        });
}

fn select(click: On<PointerClick>, tabs: Query<&MenuTab>, mut menu: ResMut<PlayerMenu>) {
    if menu.is_open()
        && !menu.is_closing()
        && click.button == PointerButton::Primary
        && let Ok(&tab) = tabs.get(click.entity)
    {
        menu.show(tab);
    }
}

fn close_button(click: On<PointerClick>, mut menu: ResMut<PlayerMenu>) {
    if menu.is_open() && click.button == PointerButton::Primary {
        menu.request_close();
    }
}

pub(crate) fn close(mut menu: ResMut<PlayerMenu>) {
    if menu.is_closing() {
        menu.hide();
    }
}

fn visibility(
    menu: Res<PlayerMenu>,
    mut screen: Query<&mut Visibility, With<PlayerMenuScreen>>,
    mut pages: Query<(&Page, &mut Visibility), Without<PlayerMenuScreen>>,
    mut tabs: Query<(&MenuTab, &mut BackgroundColor)>,
) {
    if !menu.is_changed() {
        return;
    }
    for mut visibility in &mut screen {
        visibility.set_if_neq(visible(menu.is_open()));
    }
    for (page, mut visibility) in &mut pages {
        visibility.set_if_neq(visible(menu.is_on(page.0)));
    }
    for (tab, mut background) in &mut tabs {
        background.set_if_neq(BackgroundColor(if menu.is_on(*tab) {
            SELECTED
        } else {
            BUTTON
        }));
    }
}

pub(crate) fn set_display(node: &mut Mut<Node>, shown: bool) {
    let display = if shown { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

fn visible(show: bool) -> Visibility {
    if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn scroll(
    menu: Res<PlayerMenu>,
    wheel: Res<AccumulatedMouseScroll>,
    inventory: Option<Res<inventory_ui::InventoryUiState>>,
    skill_tree: Option<Res<crate::attributes::SkillTreeOpen>>,
    mut panes: Query<(&ScrollPane, &RelativeCursorPosition, &mut ScrollPosition)>,
) {
    if wheel.delta.y != 0.0 {
        for (pane, cursor, mut position) in &mut panes {
            if menu.accepts(pane.0)
                && !(pane.0 == MenuTab::Inventory
                    && inventory.as_ref().is_some_and(|ui| ui.popup_is_open()))
                // The full-screen skill tree covers the pane it opened from.
                && !(pane.0 == MenuTab::Character
                    && skill_tree.as_ref().is_some_and(|tree| tree.0))
            {
                scroll_hovered(wheel.delta.y, cursor, &mut position);
            }
        }
    }
}

pub(crate) fn scroll_hovered(
    delta: f32,
    cursor: &RelativeCursorPosition,
    position: &mut ScrollPosition,
) {
    if cursor.cursor_over() {
        position.0.y = (position.0.y - delta * 32.0).max(0.0);
    }
}

/// Bring a keyboard-selected row into its scroll pane's visible bounds.
pub(crate) fn scroll_row_into_view(
    list: &ComputedNode,
    list_transform: &UiGlobalTransform,
    position: &mut ScrollPosition,
    row: &ComputedNode,
    row_transform: &UiGlobalTransform,
) {
    let offset = row_transform.translation.y - list_transform.translation.y;
    let top_overflow = offset - row.size().y * 0.5 + list.size().y * 0.5;
    let bottom_overflow = offset + row.size().y * 0.5 - list.size().y * 0.5;
    let adjustment = if top_overflow < 0.0 {
        top_overflow
    } else {
        bottom_overflow.max(0.0)
    };
    if adjustment != 0.0 {
        position.0.y =
            ((list.scroll_position.y + adjustment) * list.inverse_scale_factor()).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_builds_once_when_the_item_catalog_becomes_available() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            PlayerMenuPlugin,
        ))
        .init_state::<GameState>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>();
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&PlayerMenuScreen>()
                .iter(app.world())
                .count(),
            0
        );
        app.insert_resource(crate::content::test_items().clone());
        app.update();
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&PlayerMenuScreen>()
                .iter(app.world())
                .count(),
            1
        );
    }
}
