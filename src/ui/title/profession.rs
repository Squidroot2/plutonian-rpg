use super::NameEntry;
use crate::{
    GameState,
    content::{BackgroundId, Backgrounds},
    controls::Keybinds,
    player::NewBackground,
    save::{RunSave, SaveSlot},
    ui::menu_ui,
};
use bevy::{
    input::{ButtonInput, keyboard::KeyCode},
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
}

impl ProfessionPicker {
    pub(super) fn open(&mut self) {
        self.open = true;
        self.selected = 0;
        self.pending = None;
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
enum ProfessionAction {
    Select(usize),
    Confirm(usize),
    Back,
}

#[derive(Component)]
struct ProfessionScreen;

pub(super) struct ProfessionPlugin;

impl Plugin for ProfessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProfessionPicker>().add_systems(
            Update,
            (process, render).chain().run_if(in_state(GameState::Title)),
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
        } else if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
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

fn render(
    mut commands: Commands,
    picker: Res<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    screens: Query<Entity, With<ProfessionScreen>>,
) {
    if !picker.is_changed() {
        return;
    }
    for entity in &screens {
        commands.entity(entity).despawn();
    }
    if !picker.open {
        return;
    }
    let Some(catalog) = backgrounds.as_deref() else {
        return;
    };
    let selected = picker
        .selected
        .min(catalog.ordered().count().saturating_sub(1));
    let ids: Vec<BackgroundId> = catalog.ordered().collect();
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
                            if current {
                                ProfessionAction::Confirm(index)
                            } else {
                                ProfessionAction::Select(index)
                            },
                            Node {
                                width: percent(100),
                                padding: UiRect::all(px(10)),
                                ..default()
                            },
                            BackgroundColor(if current {
                                Color::srgb(0.11, 0.26, 0.31)
                            } else {
                                Color::srgb(0.04, 0.08, 0.13)
                            }),
                        ))
                        .observe(click)
                        .with_children(|row| {
                            row.spawn((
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
                Text::new(catalog.description(selected_id).to_owned()),
                TextFont {
                    font_size: 17.0.into(),
                    ..default()
                },
                TextColor(Color::srgb(0.81, 0.90, 0.96)),
            ));
            screen.spawn((
                Text::new("Enter confirms · Up/Down choose · Esc goes back"),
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
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.04, 0.08, 0.13)),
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
        };
        picker.open();
        assert!(picker.is_open());
        assert_eq!(picker.selected, 0);
        assert!(picker.pending.is_none());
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
