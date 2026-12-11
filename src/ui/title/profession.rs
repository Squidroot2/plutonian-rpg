use super::NameEntry;
use crate::{
    GameState,
    content::{BackgroundId, Backgrounds},
    controls::{Control, Keybinds},
    player::NewBackground,
    save::{RunSave, SaveSlot},
    ui::menu_ui,
};
use bevy::{
    input::{ButtonInput, keyboard::KeyCode},
    picking::hover::PickingInteraction,
    prelude::*,
};

/// Character creation's second question, asked on the same black screen after
/// the name: "What was your profession?" The highlighted background's
/// description shows below the list; Escape returns to the name prompt.
#[derive(Resource, Default)]
pub(crate) struct ProfessionPicker {
    pub(super) open: bool,
    selected: usize,
    pending: Option<ProfessionAction>,
    /// Row the pointer last moved onto. A resting pointer keeps reporting
    /// the same row, so keyboard selection wins until the pointer moves.
    last_hovered: Option<usize>,
}

impl ProfessionPicker {
    pub(super) fn open(&mut self) {
        self.open = true;
        self.selected = 0;
        self.pending = None;
        self.last_hovered = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// The highlighted profession row, as an index into the catalog order.
    #[cfg(feature = "smoke")]
    pub(crate) fn selected(&self) -> usize {
        self.selected
    }
}

#[derive(Clone, Copy, Component)]
pub(crate) enum ProfessionAction {
    Select(usize),
    Confirm(usize),
    Back,
}

/// Label text on a profession row, updated in place when the highlight moves.
#[derive(Component)]
struct ProfessionRowLabel(usize);

/// Description text under the profession list, updated in place.
#[derive(Component)]
struct ProfessionDescription;

#[derive(Component)]
struct ProfessionScreen;

pub(super) struct ProfessionPlugin;

impl Plugin for ProfessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProfessionPicker>().add_systems(
            Update,
            (
                process,
                render,
                select_hovered,
                style_profession,
                refresh_profession,
            )
                .chain()
                .run_if(in_state(GameState::Title)),
        );
    }
}

/// Keyboard input for the profession question. Runs inside the title
/// navigation system so scripted and desktop input share one timing path.
pub(super) fn handle_keys(
    bindings: &Keybinds,
    keys: &ButtonInput<KeyCode>,
    picker: &mut ProfessionPicker,
    count: usize,
) {
    if count == 0 {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        picker.pending = Some(ProfessionAction::Back);
    } else {
        let direction = menu_ui::menu_direction(bindings, keys);
        if direction != 0 {
            use az::CheckedAs as _;
            let count = count
                .checked_as::<isize>()
                .expect("background counts fit in an isize");
            let selected = isize::try_from(picker.selected)
                .expect("the highlighted background fits in an isize")
                + direction;
            picker.pending = Some(ProfessionAction::Select(
                usize::try_from(selected.clamp(0, count - 1))
                    .expect("the clamped selection is non-negative"),
            ));
        } else if bindings.just_pressed(Control::MenuAction, keys) {
            picker.pending = Some(ProfessionAction::Confirm(picker.selected));
        }
    }
}

fn process(
    mut picker: ResMut<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    mut entry: ResMut<NameEntry>,
    mut background: ResMut<NewBackground>,
    mut run: ResMut<RunSave>,
    mut slot: ResMut<SaveSlot>,
    mut next: ResMut<NextState<GameState>>,
) {
    // Check before taking so an idle picker never marks the resource changed.
    if picker.pending.is_none() {
        return;
    }
    let Some(action) = picker.pending.take() else {
        return;
    };
    let count = backgrounds
        .as_deref()
        .map(|catalog| catalog.ordered().count())
        .unwrap_or(0);
    match action {
        ProfessionAction::Select(index) => {
            picker.selected = index.min(count.saturating_sub(1));
        }
        ProfessionAction::Confirm(index) => {
            let Some(id) = backgrounds
                .as_deref()
                .and_then(|catalog| catalog.ordered().nth(index))
            else {
                return;
            };
            background.0 = Some(id);
            run.start_fresh();
            slot.start_fresh();
            picker.open = false;
            next.set(GameState::Loading);
        }
        ProfessionAction::Back => {
            picker.open = false;
            entry.reopen();
        }
    }
}

/// Spawn the screen once when the question opens and despawn it on close.
/// Selection and hover changes restyle the existing rows instead of
/// rebuilding the screen, so hovering stays stable under the pointer.
fn render(
    mut commands: Commands,
    bindings: Res<Keybinds>,
    picker: Res<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    screens: Query<Entity, With<ProfessionScreen>>,
) {
    if picker.open {
        if !screens.is_empty() {
            return;
        }
    } else {
        for entity in &screens {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Some(catalog) = backgrounds.as_deref() else {
        return;
    };
    let ids: Vec<BackgroundId> = catalog.ordered().collect();
    if ids.is_empty() {
        return;
    }
    let selected = picker.selected.min(ids.len() - 1);
    commands
        .spawn((
            ProfessionScreen,
            DespawnOnExit(GameState::Title),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(16),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .with_children(|screen| {
            screen.spawn((
                Text::new("What was your profession?"),
                TextFont {
                    font_size: 32.0.into(),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
            screen
                .spawn(Node {
                    width: px(560),
                    max_width: percent(90),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    ..default()
                })
                .with_children(|list| {
                    for (index, id) in ids.iter().copied().enumerate() {
                        let current = index == selected;
                        list.spawn((
                            ProfessionAction::Confirm(index),
                            Node {
                                width: percent(100),
                                padding: UiRect::all(px(10)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(3)),
                                ..default()
                            },
                            BackgroundColor(if current {
                                menu_ui::SELECTED
                            } else {
                                menu_ui::IDLE
                            }),
                            BorderColor::all(if current {
                                menu_ui::MENU_SELECTED_BORDER
                            } else {
                                menu_ui::MENU_IDLE_BORDER
                            }),
                        ))
                        .observe(click)
                        .with_children(|row| {
                            row.spawn((
                                ProfessionRowLabel(index),
                                Text::new(format!(
                                    "{} {} — {}",
                                    if current { "›" } else { " " },
                                    catalog.name(id),
                                    catalog.theme(id),
                                )),
                                TextFont {
                                    font_size: 20.0.into(),
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                                Pickable::IGNORE,
                            ));
                        });
                    }
                });
            let selected_id = ids[selected];
            screen.spawn((
                ProfessionDescription,
                Text::new(catalog.description(selected_id).to_owned()),
                TextFont {
                    font_size: 17.0.into(),
                    ..default()
                },
                TextColor(Color::srgb(0.81, 0.90, 0.96)),
            ));
            screen.spawn((
                Text::new(format!(
                    "Click or {} confirms · Up/Down or hover chooses · Esc goes back",
                    menu_ui::binding_labels(&bindings, Control::MenuAction)
                )),
                TextFont {
                    font_size: 15.0.into(),
                    ..default()
                },
                TextColor(Color::srgb(0.55, 0.65, 0.72)),
            ));
            screen
                .spawn((
                    ProfessionAction::Back,
                    Node {
                        padding: UiRect::axes(px(16), px(8)),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(menu_ui::IDLE),
                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                ))
                .observe(click)
                .with_children(|button| {
                    button.spawn((
                        Text::new("Back"),
                        TextFont {
                            font_size: 16.0.into(),
                            ..default()
                        },
                        TextColor(Color::WHITE),
                        Pickable::IGNORE,
                    ));
                });
        });
}

/// Hover selects, matching the pause, settings, and trade menus.
/// A pointer resting on a row keeps reporting it, so the selection only
/// changes when the pointer moves onto a different row. Keyboard selection
/// made while the pointer rests therefore stands until the pointer moves.
fn select_hovered(
    mut picker: ResMut<ProfessionPicker>,
    rows: Query<(&ProfessionAction, Option<&PickingInteraction>)>,
) {
    if !picker.open {
        if picker.last_hovered.is_some() {
            picker.last_hovered = None;
        }
        return;
    }
    let hovered = rows.iter().find_map(|(action, interaction)| match action {
        ProfessionAction::Confirm(index)
            if matches!(
                interaction,
                Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
            ) =>
        {
            Some(*index)
        }
        ProfessionAction::Confirm(_) | ProfessionAction::Select(_) | ProfessionAction::Back => None,
    });
    if hovered != picker.last_hovered {
        if let Some(index) = hovered {
            picker.selected = index;
        }
        picker.last_hovered = hovered;
    }
}

/// Restyle the existing rows after selection or hover changes.
/// The selected row keeps the shared menu border and its `›` marker;
/// the Back button highlights while the pointer rests on it.
fn style_profession(
    picker: Res<ProfessionPicker>,
    mut rows: Query<(
        &ProfessionAction,
        Option<&PickingInteraction>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    for (action, interaction, mut background, mut border) in &mut rows {
        match action {
            ProfessionAction::Confirm(index) => {
                let selected = picker.open && *index == picker.selected;
                background.set_if_neq(BackgroundColor(if selected {
                    menu_ui::SELECTED
                } else {
                    menu_ui::IDLE
                }));
                border.set_if_neq(BorderColor::all(if selected {
                    menu_ui::MENU_SELECTED_BORDER
                } else {
                    menu_ui::MENU_IDLE_BORDER
                }));
            }
            ProfessionAction::Back => {
                let hovered = matches!(
                    interaction,
                    Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
                );
                border.set_if_neq(BorderColor::all(if hovered {
                    menu_ui::MENU_SELECTED_BORDER
                } else {
                    menu_ui::MENU_IDLE_BORDER
                }));
            }
            ProfessionAction::Select(_) => {}
        }
    }
}

/// Refresh row labels and the description in place when the highlight moves.
/// Only the picker writes the selection, so later frames have nothing to do.
fn refresh_profession(
    picker: Res<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    mut texts: Query<
        (
            Option<&ProfessionRowLabel>,
            Option<&ProfessionDescription>,
            &mut Text,
        ),
        Or<(With<ProfessionRowLabel>, With<ProfessionDescription>)>,
    >,
) {
    if !picker.open || !picker.is_changed() {
        return;
    }
    let Some(catalog) = backgrounds.as_deref() else {
        return;
    };
    let ids: Vec<BackgroundId> = catalog.ordered().collect();
    if ids.is_empty() {
        return;
    }
    let selected = picker.selected.min(ids.len() - 1);
    let selected_id = ids[selected];
    for (label, description, mut text) in &mut texts {
        if let Some(label) = label {
            let Some(id) = ids.get(label.0) else {
                continue;
            };
            let next = format!(
                "{} {} — {}",
                if label.0 == selected { "›" } else { " " },
                catalog.name(*id),
                catalog.theme(*id),
            );
            if text.0 != next {
                text.0 = next;
            }
        } else if description.is_some() {
            let next = catalog.description(selected_id).to_owned();
            if text.0 != next {
                text.0 = next;
            }
        }
    }
}

fn click(
    event: On<PointerClick>,
    actions: Query<&ProfessionAction>,
    mut picker: ResMut<ProfessionPicker>,
) {
    if event.button == PointerButton::Primary
        && let Ok(action) = actions.get(event.entity)
    {
        picker.pending = Some(*action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_backgrounds;
    use bevy::state::app::StatesPlugin;

    fn picker_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Title)
            .init_resource::<NameEntry>()
            .init_resource::<Keybinds>()
            .init_resource::<NewBackground>()
            .init_resource::<RunSave>()
            .insert_resource(SaveSlot::open(None))
            .insert_resource(test_backgrounds())
            .add_plugins(ProfessionPlugin);
        app.world_mut().resource_mut::<ProfessionPicker>().open();
        app.update();
        app
    }

    #[test]
    fn opening_the_picker_resets_selection() {
        let mut picker = ProfessionPicker {
            open: false,
            selected: 3,
            pending: Some(ProfessionAction::Back),
            last_hovered: Some(2),
        };
        picker.open();
        assert!(picker.is_open());
        assert_eq!(picker.selected, 0);
        assert!(picker.pending.is_none());
        assert!(picker.last_hovered.is_none());
    }

    #[test]
    fn keyboard_moves_and_escape_returns_to_name_entry() {
        let count = test_backgrounds().ordered().count();
        let mut picker = ProfessionPicker::default();
        picker.open();
        let bindings = Keybinds::default();
        let mut keys = ButtonInput::<KeyCode>::default();

        keys.press(KeyCode::KeyS);
        handle_keys(&bindings, &keys, &mut picker, count);
        keys.clear();
        assert!(matches!(picker.pending, Some(ProfessionAction::Select(1))));

        keys.press(KeyCode::Escape);
        handle_keys(&bindings, &keys, &mut picker, count);
        keys.clear();
        assert!(matches!(picker.pending, Some(ProfessionAction::Back)));
    }

    #[test]
    fn confirming_a_background_starts_a_fresh_run() {
        let mut app = picker_app();
        let mut screens = app
            .world_mut()
            .query_filtered::<(), With<ProfessionScreen>>();
        assert!(
            screens.iter(app.world()).count() > 0,
            "the profession question must show on the black screen"
        );
        app.world_mut().resource_mut::<ProfessionPicker>().pending =
            Some(ProfessionAction::Confirm(0));
        app.update();
        let world = app.world();
        let id = world
            .resource::<NewBackground>()
            .0
            .expect("confirming records the background");
        assert_eq!(
            id,
            test_backgrounds()
                .ordered()
                .next()
                .expect("shipped catalog")
        );
        assert!(!world.resource::<ProfessionPicker>().is_open());
        assert!(matches!(
            *world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Loading)
        ));
    }

    fn confirm_row(app: &mut App, index: usize) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &ProfessionAction)>()
            .iter(world)
            .find_map(|(entity, action)| {
                matches!(action, ProfessionAction::Confirm(row) if *row == index).then_some(entity)
            })
            .expect("every profession row confirms in one click")
    }

    fn back_button(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &ProfessionAction)>()
            .iter(world)
            .find_map(|(entity, action)| matches!(action, ProfessionAction::Back).then_some(entity))
            .expect("the profession screen has a back button")
    }

    fn row_label(app: &mut App, index: usize) -> String {
        let world = app.world_mut();
        world
            .query::<(&ProfessionRowLabel, &Text)>()
            .iter(world)
            .find_map(|(label, text)| (label.0 == index).then(|| text.0.clone()))
            .expect("every profession row has a label")
    }

    fn row_border(app: &mut App, index: usize) -> BorderColor {
        let world = app.world_mut();
        world
            .query::<(&ProfessionAction, &BorderColor)>()
            .iter(world)
            .find_map(|(action, border)| {
                matches!(action, ProfessionAction::Confirm(row) if *row == index).then_some(*border)
            })
            .expect("every profession row has a border")
    }

    fn description_text(app: &mut App) -> String {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<ProfessionDescription>>()
            .single(world)
            .expect("the profession screen shows one description")
            .0
            .clone()
    }

    fn label_entities(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<ProfessionRowLabel>>()
            .iter(world)
            .collect()
    }

    fn background_at(index: usize) -> BackgroundId {
        test_backgrounds()
            .ordered()
            .nth(index)
            .expect("shipped catalog")
    }

    fn press_menu_down(app: &mut App) {
        let count = test_backgrounds().ordered().count();
        let bindings = Keybinds::default();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyS);
        let mut picker = app.world_mut().resource_mut::<ProfessionPicker>();
        handle_keys(&bindings, &keys, &mut picker, count);
    }

    fn click_row(app: &mut App, entity: Entity) {
        let window = app.world_mut().spawn_empty().id();
        let camera = app.world_mut().spawn_empty().id();
        app.world_mut()
            .trigger(crate::interaction::pointer_click(entity, window, camera));
    }

    #[test]
    fn hover_selects_and_refreshes_without_rebuilding() {
        let mut app = picker_app();
        let before = label_entities(&mut app);
        assert!(
            !before.is_empty(),
            "the picker spawns one row per background"
        );
        let hovered = confirm_row(&mut app, 1);
        app.world_mut()
            .entity_mut(hovered)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(app.world().resource::<ProfessionPicker>().selected, 1);
        assert_eq!(
            description_text(&mut app),
            test_backgrounds().description(background_at(1))
        );
        assert_eq!(label_entities(&mut app), before);
        assert_eq!(
            row_border(&mut app, 1),
            BorderColor::all(menu_ui::MENU_SELECTED_BORDER)
        );
        assert_eq!(
            row_border(&mut app, 0),
            BorderColor::all(menu_ui::MENU_IDLE_BORDER)
        );
        assert!(row_label(&mut app, 1).starts_with("›"));
        assert!(row_label(&mut app, 0).starts_with(" "));
    }

    #[test]
    fn resting_pointer_keeps_keyboard_selection_until_it_moves() {
        let mut app = picker_app();
        let first = confirm_row(&mut app, 1);
        app.world_mut()
            .entity_mut(first)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(app.world().resource::<ProfessionPicker>().selected, 1);

        press_menu_down(&mut app);
        app.update();
        assert_eq!(
            app.world().resource::<ProfessionPicker>().selected,
            2,
            "keyboard selection stands while the pointer rests"
        );

        app.world_mut()
            .entity_mut(first)
            .insert(PickingInteraction::None);
        app.update();
        let third = confirm_row(&mut app, 3);
        app.world_mut()
            .entity_mut(third)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(app.world().resource::<ProfessionPicker>().selected, 3);
    }

    #[test]
    fn single_click_on_an_unhighlighted_row_confirms_it() {
        let mut app = picker_app();
        let first = confirm_row(&mut app, 1);
        app.world_mut()
            .entity_mut(first)
            .insert(PickingInteraction::Hovered);
        app.update();
        press_menu_down(&mut app);
        app.update();
        assert_eq!(app.world().resource::<ProfessionPicker>().selected, 2);
        app.world_mut()
            .resource_mut::<SaveSlot>()
            .reject("stale picker state must not survive a fresh run");

        let row = confirm_row(&mut app, 0);
        click_row(&mut app, row);
        app.update();

        let world = app.world();
        assert_eq!(world.resource::<NewBackground>().0, Some(background_at(0)));
        assert!(!world.resource::<ProfessionPicker>().is_open());
        assert!(world.resource::<SaveSlot>().error().is_none());
        assert!(matches!(
            *world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Loading)
        ));
    }

    #[test]
    fn clicking_the_highlighted_row_confirms_it() {
        let mut app = picker_app();
        let hovered = confirm_row(&mut app, 2);
        app.world_mut()
            .entity_mut(hovered)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(app.world().resource::<ProfessionPicker>().selected, 2);

        click_row(&mut app, hovered);
        app.update();

        let world = app.world();
        assert_eq!(world.resource::<NewBackground>().0, Some(background_at(2)));
        assert!(!world.resource::<ProfessionPicker>().is_open());
        assert!(matches!(
            *world.resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Loading)
        ));
    }

    #[test]
    fn clicking_back_returns_to_name_entry() {
        let mut app = picker_app();
        let back = back_button(&mut app);
        app.world_mut()
            .entity_mut(back)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<(&ProfessionAction, &BorderColor)>()
                .iter(app.world())
                .find_map(|(action, border)| {
                    matches!(action, ProfessionAction::Back).then_some(*border)
                })
                .expect("the back button has a border"),
            BorderColor::all(menu_ui::MENU_SELECTED_BORDER)
        );

        click_row(&mut app, back);
        app.update();
        let world = app.world();
        assert!(!world.resource::<ProfessionPicker>().is_open());
        assert!(world.resource::<NameEntry>().is_open());
        assert!(world.resource::<NewBackground>().0.is_none());
    }

    #[test]
    fn going_back_reopens_name_entry() {
        let mut app = picker_app();
        app.world_mut().resource_mut::<ProfessionPicker>().pending = Some(ProfessionAction::Back);
        app.update();
        let world = app.world();
        assert!(!world.resource::<ProfessionPicker>().is_open());
        assert!(world.resource::<NameEntry>().is_open());
        assert!(world.resource::<NewBackground>().0.is_none());
    }
}
