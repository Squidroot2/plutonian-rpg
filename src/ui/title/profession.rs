use super::NameEntry;
use crate::{
    GameState,
    content::{BackgroundId, Backgrounds, Items, Powers},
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

const COLUMNS: u16 = 4;
const SCENE_ASPECT_RATIO: f32 = 10.0 / 7.0;

/// The profession question follows name entry. Escape returns to the populated prompt.
#[derive(Resource, Default)]
pub(crate) struct ProfessionPicker {
    pub(super) open: bool,
    selected: usize,
    pending: Option<ProfessionAction>,
    /// Card the pointer last moved onto. A resting pointer keeps reporting
    /// the same card, so keyboard selection wins until the pointer moves.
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

    /// The highlighted profession card, as an index into the catalog order.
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

#[derive(Component)]
struct SelectionMarker(usize);

#[derive(Component)]
struct ProfessionLoadout;

#[derive(Component)]
struct ProfessionDescription;

#[derive(Component)]
struct ProfessionScreen;

#[derive(Component)]
pub(crate) struct ProfessionIllustration;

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
                refresh_profession.run_if(|picker: Res<ProfessionPicker>| picker.is_open()),
            )
                .chain()
                .run_if(in_state(GameState::Title)),
        );
    }
}

/// Keyboard input for the profession question. Runs inside the title
/// navigation system so scripted and desktop input share one timing path.
/// Keep the ResMut wrapper until an action needs queuing, so idle frames
/// leave the picker's change tick alone.
pub(super) fn handle_keys(
    bindings: &Keybinds,
    keys: &ButtonInput<KeyCode>,
    mut picker: ResMut<ProfessionPicker>,
    count: usize,
) {
    if count == 0 {
        return;
    }
    let index = picker.selected;
    let columns = usize::from(COLUMNS);
    let pressed = |control| bindings.just_pressed(control, keys);
    let action = if keys.just_pressed(KeyCode::Escape) {
        ProfessionAction::Back
    } else if pressed(Control::MenuUp) && index >= columns {
        ProfessionAction::Select(index - columns)
    } else if pressed(Control::MenuDown) && index + columns < count {
        ProfessionAction::Select(index + columns)
    } else if pressed(Control::MenuLeft) && !index.is_multiple_of(columns) {
        ProfessionAction::Select(index - 1)
    } else if pressed(Control::MenuRight)
        && index + 1 < count
        && !(index + 1).is_multiple_of(columns)
    {
        ProfessionAction::Select(index + 1)
    } else if pressed(Control::MenuAction) {
        ProfessionAction::Confirm(index)
    } else {
        return;
    };
    picker.pending = Some(action);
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

/// Spawn once per visit so the hit targets stay put as the selection changes.
fn render(
    mut commands: Commands,
    bindings: Res<Keybinds>,
    picker: Res<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    assets: Res<AssetServer>,
    screens: Query<Entity, With<ProfessionScreen>>,
) {
    if !picker.open {
        for entity in &screens {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Some(catalog) = backgrounds.as_deref() else {
        return;
    };
    if !screens.is_empty() {
        return;
    }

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
                row_gap: vmin(1.7),
                ..default()
            },
            BackgroundColor(Color::srgb(0.02, 0.04, 0.065)),
        ))
        .with_children(|screen| {
            screen.spawn((
                Text::new("What was your profession?"),
                TextFont::from_font_size(FontSize::VMin(4.2)),
                TextColor(Color::WHITE),
            ));
            screen
                .spawn(Node {
                    display: Display::Grid,
                    width: vh(140),
                    max_width: percent(92),
                    grid_template_columns: vec![RepeatedGridTrack::flex(COLUMNS, 1.0)],
                    column_gap: vmin(1.6),
                    row_gap: vmin(1.6),
                    ..default()
                })
                .with_children(|grid| {
                    for (index, id) in catalog.ordered().enumerate() {
                        spawn_card(grid, index, catalog.name(id), assets.load(scene_path(id)));
                    }
                });

            // Reserve two lines for the story, even when the entire memory fits on one.
            screen.spawn((
                ProfessionDescription,
                Node {
                    width: vh(115),
                    max_width: percent(92),
                    height: vmin(6),
                    ..default()
                },
                Text::default(),
                TextLayout::justify(Justify::Center),
                TextFont::from_font_size(FontSize::VMin(2.3)),
                TextColor(Color::srgb(0.87, 0.92, 0.96)),
            ));
            screen.spawn((
                ProfessionLoadout,
                Text::default(),
                TextLayout::justify(Justify::Center),
                TextFont::from_font_size(FontSize::VMin(2.2)),
                TextColor(Color::srgb(0.63, 0.86, 0.96)),
            ));
            screen.spawn((
                Node {
                    max_width: percent(92),
                    ..default()
                },
                Text::new(controls_hint(&bindings)),
                TextLayout::justify(Justify::Center),
                TextFont::from_font_size(FontSize::VMin(1.9)),
                TextColor(Color::srgb(0.64, 0.73, 0.8)),
            ));
            screen
                .spawn((
                    ProfessionAction::Back,
                    Node {
                        padding: UiRect::axes(vmin(2.5), vmin(0.8)),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(menu_ui::IDLE),
                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                ))
                .observe(click)
                .with_child((
                    Text::new("Back"),
                    TextFont::from_font_size(FontSize::VMin(2.1)),
                    TextColor(Color::WHITE),
                    Pickable::IGNORE,
                ));
        });
}

fn scene_path(id: BackgroundId) -> String {
    format!("ui/professions/{}.png", id.key())
}

fn spawn_card(grid: &mut ChildSpawnerCommands, index: usize, name: &str, scene: Handle<Image>) {
    grid.spawn((
        ProfessionAction::Confirm(index),
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(4)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(menu_ui::IDLE),
        BorderColor::all(menu_ui::MENU_IDLE_BORDER),
    ))
    .observe(click)
    .with_children(|card| {
        card.spawn((
            ProfessionIllustration,
            ImageNode::new(scene).with_mode(NodeImageMode::Stretch),
            Node {
                width: percent(100),
                // Reserve the artwork's space before the texture arrives.
                aspect_ratio: Some(SCENE_ASPECT_RATIO),
                ..default()
            },
            Pickable::IGNORE,
        ));
        card.spawn((
            Text::new(name),
            TextFont::from_font_size(FontSize::VMin(2.65)),
            TextColor(Color::WHITE),
            Node {
                margin: UiRect::vertical(vmin(0.9)),
                ..default()
            },
            Pickable::IGNORE,
        ));
        card.spawn((
            SelectionMarker(index),
            Node {
                position_type: PositionType::Absolute,
                left: vmin(2),
                bottom: vmin(2),
                width: vmin(1),
                height: vmin(1),
                ..default()
            },
            UiTransform::from_rotation(Rot2::degrees(45.0)),
            BackgroundColor(menu_ui::MENU_SELECTED_BORDER),
            Pickable::IGNORE,
        ));
    });
}

fn controls_hint(bindings: &Keybinds) -> String {
    let label = |control| menu_ui::binding_labels(bindings, control);
    format!(
        "Hover or move with {} · {} · {} · {}     Click or {} to choose     Esc to go back",
        label(Control::MenuLeft),
        label(Control::MenuRight),
        label(Control::MenuUp),
        label(Control::MenuDown),
        label(Control::MenuAction),
    )
}

/// Hover selects, matching the pause, settings, and trade menus.
/// A pointer resting on a card keeps reporting it, so the selection only
/// changes when the pointer moves onto a different card. Keyboard selection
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

/// Restyle the existing cards after selection or hover changes.
/// The Back button highlights while the pointer rests on it.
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

fn refresh_profession(
    picker: Res<ProfessionPicker>,
    catalog: Res<Backgrounds>,
    items: Res<Items>,
    powers: Res<Powers>,
    mut markers: Query<(&SelectionMarker, &mut Visibility)>,
    mut description: Single<&mut Text, With<ProfessionDescription>>,
    mut loadout: Single<&mut Text, (With<ProfessionLoadout>, Without<ProfessionDescription>)>,
) {
    if !picker.is_changed() {
        return;
    }
    let Some(id) = catalog.ordered().nth(picker.selected) else {
        return;
    };
    for (marker, mut visibility) in &mut markers {
        visibility.set_if_neq(if marker.0 == picker.selected {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    description.set_if_neq(Text::new(catalog.description(id)));
    let gear = catalog.gear(id).map(|(_, item)| items[item].name());
    let spells = catalog.power_ids(id).iter().map(|&power| {
        powers
            .get(power)
            .expect("validated background Power")
            .name
            .as_str()
    });
    loadout.set_if_neq(Text::new(
        gear.chain(spells).collect::<Vec<_>>().join(" · "),
    ));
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
    use crate::{
        content::{test_backgrounds, test_items, test_powers},
        controls::{Binding, KeybindSlot},
        ui::{settings::SettingsMenu, title::TitlePlugin},
    };
    use bevy::{
        input::{
            ButtonState,
            keyboard::{Key, KeyboardInput},
        },
        state::app::StatesPlugin,
    };

    fn picker_app() -> App {
        picker_with_bindings(Keybinds::default())
    }

    fn picker_with_bindings(bindings: Keybinds) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<SettingsMenu>()
            .insert_resource(bindings)
            .init_resource::<RunSave>()
            .insert_resource(SaveSlot::open(None))
            .insert_resource(test_backgrounds())
            .insert_resource(test_items().clone())
            .insert_resource(test_powers().clone())
            .add_plugins(TitlePlugin);
        app.update();
        press(&mut app, KeyCode::Enter);
        let window = app.world_mut().spawn_empty().id();
        for (key_code, logical_key, text) in [
            (
                KeyCode::KeyR,
                Key::Character("Rowan".into()),
                Some("Rowan".into()),
            ),
            (KeyCode::Enter, Key::Enter, None),
        ] {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key,
                text,
                window,
                repeat: false,
                state: ButtonState::Pressed,
            });
            app.update();
        }
        assert!(app.world().resource::<ProfessionPicker>().is_open());
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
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

    fn assert_choice(app: &mut App, index: usize) {
        let catalog = app.world().resource::<Backgrounds>().clone();
        let id = catalog.ordered().nth(index).expect("highlighted card");
        assert_eq!(app.world().resource::<ProfessionPicker>().selected, index);
        assert_eq!(description_text(app), catalog.description(id));
        for (i, background) in catalog.ordered().enumerate() {
            assert_eq!(row_label(app, i), catalog.name(background));
        }
        let world = app.world_mut();
        let selected = world
            .query::<(&SelectionMarker, &Visibility)>()
            .iter(world)
            .filter(|(_, visibility)| **visibility == Visibility::Inherited)
            .map(|(marker, _)| marker.0)
            .collect::<Vec<_>>();
        assert_eq!(selected, [index]);
        let line = world
            .query_filtered::<&Text, With<ProfessionLoadout>>()
            .single(world)
            .expect("one loadout line");
        let state = catalog.starting_state(
            id,
            test_items(),
            test_powers(),
            crate::content::test_recipes(),
        );
        let mut expected = Vec::new();
        for (slot, _) in catalog.gear(id) {
            let item = state
                .equipment
                .get(slot)
                .expect("starting slot is equipped");
            expected.push(test_items()[item].name());
        }
        for power in catalog.power_ids(id) {
            assert!(state.powers.known.contains(power));
            expected.push(
                test_powers()
                    .get(*power)
                    .expect("starting power")
                    .name
                    .as_str(),
            );
        }
        assert_eq!(line.0, expected.join(" · "));
    }

    #[test]
    fn idle_frames_leave_the_picker_unchanged_before_and_after_navigation() {
        let mut app = picker_app();
        let changed = |app: &App| {
            app.world()
                .resource_ref::<ProfessionPicker>()
                .last_changed()
        };
        let opened = changed(&app);
        app.update();
        assert_eq!(changed(&app), opened);

        press(&mut app, KeyCode::ArrowDown);
        let moved = changed(&app);
        assert_ne!(moved, opened);
        assert_choice(&mut app, usize::from(COLUMNS));

        // Down at the bottom edge produces no action.
        press(&mut app, KeyCode::ArrowDown);
        app.update();
        assert_eq!(changed(&app), moved);
    }

    #[test]
    fn rebound_grid_navigation_preserves_columns_and_confirms_the_highlighted_background() {
        use KeyCode::{KeyJ, KeyK, KeyN, KeyO, KeyY};
        let mut bindings = Keybinds::default();
        for (control, key) in [
            (Control::MenuUp, KeyO),
            (Control::MenuDown, KeyK),
            (Control::MenuLeft, KeyJ),
            (Control::MenuRight, KeyY),
            (Control::MenuAction, KeyN),
        ] {
            bindings
                .assign(control, KeybindSlot::Primary, Binding::Key(key))
                .expect("unused menu key");
        }
        let mut app = picker_with_bindings(bindings);
        let world = app.world_mut();
        let hint = controls_hint(&bindings);
        assert!(
            world
                .query::<&Text>()
                .iter(world)
                .any(|text| text.0 == hint)
        );
        for key in [KeyO, KeyK, KeyJ, KeyY, KeyN] {
            assert!(hint.contains(&Binding::Key(key).label()));
        }
        assert_choice(&mut app, 0);
        for (key, index) in [
            (KeyO, 0),
            (KeyJ, 0),
            (KeyK, 4),
            (KeyJ, 4),
            (KeyY, 5),
            (KeyK, 5),
            (KeyO, 1),
            (KeyY, 2),
            (KeyY, 3),
            (KeyY, 3),
            (KeyK, 7),
            (KeyY, 7),
            (KeyJ, 6),
            (KeyJ, 5),
        ] {
            press(&mut app, key);
            assert_choice(&mut app, index);
        }
        press(&mut app, KeyN);
        assert_eq!(
            app.world().resource::<NewBackground>().0,
            Some(background_at(5))
        );
        assert!(matches!(
            *app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Loading)
        ));
    }

    #[test]
    fn every_card_pairs_its_caption_with_the_corresponding_scene() {
        let mut app = picker_app();
        for (index, id) in test_backgrounds().ordered().enumerate() {
            let card = confirm_row(&mut app, index);
            let world = app.world();
            let image = world
                .get::<Children>(card)
                .expect("card contents")
                .iter()
                .find_map(|child| world.get::<ImageNode>(child))
                .expect("scene");
            let path = image.image.path().expect("scene loaded by path").path();
            assert_eq!(path.file_stem().and_then(|s| s.to_str()), Some(id.key()));
            assert!(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets")
                    .join(path)
                    .is_file()
            );
        }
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
        press(&mut app, KeyCode::Enter);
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
            .expect("every profession card confirms in one click")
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
        let card = confirm_row(app, index);
        let world = app.world();
        world
            .get::<Children>(card)
            .expect("card contents")
            .iter()
            .find_map(|child| world.get::<Text>(child))
            .expect("profession caption")
            .0
            .clone()
    }

    fn row_border(app: &mut App, index: usize) -> BorderColor {
        let world = app.world_mut();
        world
            .query::<(&ProfessionAction, &BorderColor)>()
            .iter(world)
            .find_map(|(action, border)| {
                matches!(action, ProfessionAction::Confirm(row) if *row == index).then_some(*border)
            })
            .expect("every profession card has a border")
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

    fn action_entities(app: &mut App) -> Vec<Entity> {
        // Hover changes archetypes, so compare each card by its catalog index.
        let count = app.world().resource::<Backgrounds>().ordered().count();
        (0..count).map(|index| confirm_row(app, index)).collect()
    }

    fn background_at(index: usize) -> BackgroundId {
        test_backgrounds()
            .ordered()
            .nth(index)
            .expect("shipped catalog")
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
        let before = action_entities(&mut app);
        assert!(
            !before.is_empty(),
            "the picker spawns one card per background"
        );
        let hovered = confirm_row(&mut app, 1);
        app.world_mut()
            .entity_mut(hovered)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(action_entities(&mut app), before);
        assert_eq!(
            row_border(&mut app, 1),
            BorderColor::all(menu_ui::MENU_SELECTED_BORDER)
        );
        assert_eq!(
            row_border(&mut app, 0),
            BorderColor::all(menu_ui::MENU_IDLE_BORDER)
        );
        assert_choice(&mut app, 1);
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

        press(&mut app, KeyCode::KeyS);
        assert_eq!(
            app.world().resource::<ProfessionPicker>().selected,
            5,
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
        press(&mut app, KeyCode::KeyS);
        assert_choice(&mut app, 5);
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

    fn assert_name_prompt(app: &mut App) {
        // The title may refresh the prompt before the picker processes Back.
        app.update();
        let world = app.world_mut();
        assert!(
            world
                .query::<&Text>()
                .iter(world)
                .any(|text| text.0 == "Rowan_")
        );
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
        assert_name_prompt(&mut app);
    }

    #[test]
    fn going_back_reopens_name_entry() {
        let mut app = picker_app();
        press(&mut app, KeyCode::Escape);
        let world = app.world();
        assert!(!world.resource::<ProfessionPicker>().is_open());
        assert!(world.resource::<NameEntry>().is_open());
        assert!(world.resource::<NewBackground>().0.is_none());
        assert_name_prompt(&mut app);
    }
}
