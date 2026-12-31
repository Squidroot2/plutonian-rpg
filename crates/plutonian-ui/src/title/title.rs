use super::{
    backdrop,
    creation::{self, CharacterCreation},
    picker, profession,
};

use crate::{
    menu_input::{HostMenu, MenuOwner, host_owner, title_owner},
    menu_ui,
    settings::SettingsMenu,
};
use bevy::{
    app::AppExit,
    asset::uuid_handle,
    ecs::system::SystemParam,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput},
    },
    picking::hover::PickingInteraction,
    prelude::*,
};
use plutonian_game::{
    GameState,
    content::Backgrounds,
    controls::{Control, Keybinds},
    loading::LoadStatus,
    save::SaveSlot,
};
use profession::ProfessionPicker;
use strum::VariantArray;

pub struct TitlePlugin {
    pub game_version: &'static str,
}

#[derive(Resource)]
struct GameVersion(&'static str);

pub(crate) const TITLE_FONT: Handle<Font> = uuid_handle!("1716292a-80cc-4215-b9ab-d067074e9e67");
// Michroma's wider glyphs must fit between the title screen's horizontal insets.
const TITLE_WORD_SIZE: FontSize = FontSize::VMin(9.5);

#[derive(Component)]
pub struct TitleBackdrop;

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TitleInput;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq, VariantArray)]
pub enum MenuAction {
    #[default]
    Start,
    Load,
    Settings,
    Quit,
}

impl MenuAction {
    fn enabled(self, slot: &SaveSlot) -> bool {
        self != Self::Load || slot.available()
    }
}

#[derive(Resource, Default)]
pub struct NameEntry {
    open: bool,
    text: String,
    error: bool,
    /// Keys already down when the prompt opened, ignored until released,
    /// so the key that confirmed the screen before it (Menu Action is E by
    /// default) neither types into nor submits the prompt, even on repeat.
    held: Vec<KeyCode>,
}

impl NameEntry {
    pub fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Show the prompt, keeping any name already typed.
    pub(crate) fn open_after(&mut self, keys: &ButtonInput<KeyCode>) {
        self.open = true;
        self.error = false;
        self.held = keys.get_pressed().copied().collect();
    }

    /// Hide the prompt, keeping the name for a return trip.
    fn close(&mut self) {
        self.open = false;
        self.error = false;
        self.held.clear();
    }
}

/// Which part of the Title screen owns input right now.
fn input_owner(
    state: GameState,
    next: &NextState<GameState>,
    settings: Option<&SettingsMenu>,
    picker: &picker::SavePicker,
    (entry, creation, profession): (&NameEntry, &CharacterCreation, &ProfessionPicker),
) -> MenuOwner {
    let host = host_owner(
        HostMenu::Title,
        state,
        !matches!(next, NextState::Unchanged),
        settings.is_some_and(SettingsMenu::is_open),
        picker.is_open(),
        false,
    );
    title_owner(
        host,
        entry.is_open(),
        creation.is_open(),
        profession.is_open(),
    )
}

/// The layers that can cover the new-game screens, for systems that read them
/// without changing them.
#[derive(SystemParam)]
pub(super) struct TitleCover<'w> {
    state: Res<'w, State<GameState>>,
    settings: Option<Res<'w, SettingsMenu>>,
    picker: Res<'w, picker::SavePicker>,
}

impl TitleCover<'_> {
    pub(super) fn owner(
        &self,
        next: &NextState<GameState>,
        flow: (&NameEntry, &CharacterCreation, &ProfessionPicker),
    ) -> MenuOwner {
        input_owner(
            *self.state.get(),
            next,
            self.settings.as_deref(),
            &self.picker,
            flow,
        )
    }
}

/// The name prompt's pointer buttons.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum NameButton {
    Back,
    Continue,
}

#[derive(Component)]
struct NamePrompt;

#[derive(Component)]
struct NameScreen;

#[derive(Component)]
struct NameError;

/// Marker for the read-only version label shown on the title screen.
#[derive(Component)]
pub struct VersionLabel;

#[derive(Resource, Default)]
pub(super) struct MenuSelection(pub(super) MenuAction);

impl Plugin for TitlePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<KeyboardInput>()
            .insert_resource(GameVersion(self.game_version))
            .add_plugins(backdrop::TitleBackdropAmbiencePlugin)
            .add_plugins(picker::SavePickerPlugin)
            .add_plugins(profession::ProfessionPlugin)
            .add_plugins(creation::CreationPlugin)
            .init_resource::<MenuSelection>()
            .init_resource::<NameEntry>()
            .init_resource::<plutonian_game::player::NewPlayerName>()
            .init_resource::<plutonian_game::player::NewBackground>()
            .init_resource::<plutonian_game::player::NewAppearance>()
            .init_resource::<LoadStatus>()
            .add_systems(OnEnter(GameState::Loading), show_loading_screen)
            .add_systems(
                Update,
                update_loading_label.run_if(in_state(GameState::Loading)),
            )
            .add_systems(OnEnter(GameState::Title), setup)
            .add_systems(
                PreUpdate,
                navigate
                    .after(InputSystems)
                    .in_set(TitleInput)
                    .run_if(in_state(GameState::Title)),
            )
            .add_systems(
                Update,
                (style_buttons, style_name_buttons, refresh_name_prompt)
                    .run_if(in_state(GameState::Title)),
            );
    }
}

fn screen_layout() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(vw(8)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(Color::srgb(0.03, 0.06, 0.11)),
    )
}

#[derive(Component)]
struct LoadingLabel;

fn show_loading_screen(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut materials: ResMut<Assets<backdrop::TitleAmbienceMaterial>>,
) {
    commands
        .spawn((
            DespawnOnExit(GameState::Loading),
            GlobalZIndex(120),
            screen_layout(),
        ))
        .with_children(|screen| {
            spawn_backdrop(screen, &assets, &mut materials);
            screen
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: vh(2),
                    ..default()
                })
                .with_children(|content| {
                    content.spawn((
                        Text::new("LOADING"),
                        TextFont::from_font_size(FontSize::VMin(6.0)).with_font(TITLE_FONT),
                        TextColor(Color::srgb(0.89, 0.95, 1.0)),
                    ));
                    content.spawn((
                        LoadingLabel,
                        Text::default(),
                        TextFont::from_font_size(FontSize::VMin(2.8)),
                        TextColor(Color::srgb(0.66, 0.83, 0.95)),
                    ));
                });
        });
}

fn update_loading_label(status: Res<LoadStatus>, mut labels: Query<&mut Text, With<LoadingLabel>>) {
    let message = if status.spawning {
        "Preparing the world..."
    } else {
        "Loading assets..."
    };
    for mut label in &mut labels {
        if label.0 != message {
            label.0 = message.into();
        }
    }
}

fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    game_version: Res<GameVersion>,
    mut materials: ResMut<Assets<backdrop::TitleAmbienceMaterial>>,
    mut slot: ResMut<SaveSlot>,
    mut picker: ResMut<picker::SavePicker>,
    mut selection: ResMut<MenuSelection>,
    mut entry: ResMut<NameEntry>,
    mut creation: ResMut<CharacterCreation>,
) {
    *entry = NameEntry::default();
    *creation = CharacterCreation::default();
    *picker = picker::SavePicker::default();
    slot.refresh();
    *selection = MenuSelection::default();
    commands
        .spawn((DespawnOnExit(GameState::Title), screen_layout()))
        .with_children(|screen| {
            spawn_backdrop(screen, &assets, &mut materials);
            screen
                .spawn(Node {
                    width: percent(100),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexStart,
                    ..default()
                })
                .with_children(|content| {
                    content.spawn((
                        Text::new("THE"),
                        TextFont::from_font_size(FontSize::VMin(4.6)).with_font(TITLE_FONT),
                        TextColor(Color::srgb(0.66, 0.83, 0.95)),
                    ));
                    content.spawn((
                        Text::new("PLUTONIAN"),
                        TextFont::from_font_size(TITLE_WORD_SIZE).with_font(TITLE_FONT),
                        TextColor(Color::srgb(0.89, 0.95, 1.0)),
                    ));
                    content
                        .spawn(Node {
                            width: px(274),
                            max_width: percent(100),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(12),
                            margin: UiRect::top(vh(5)),
                            ..default()
                        })
                        .with_children(|buttons| {
                            for (action, label, color) in [
                                (
                                    MenuAction::Start,
                                    "Start Game",
                                    Color::srgb(0.10, 0.06, 0.03),
                                ),
                                (MenuAction::Load, "Load Game", Color::srgb(0.81, 0.90, 0.96)),
                                (
                                    MenuAction::Settings,
                                    "Settings",
                                    Color::srgb(0.81, 0.90, 0.96),
                                ),
                                (MenuAction::Quit, "Quit", Color::srgb(0.81, 0.90, 0.96)),
                            ] {
                                let enabled = action.enabled(&slot);
                                buttons
                                    .spawn((
                                        action,
                                        if enabled {
                                            Pickable::default()
                                        } else {
                                            Pickable::IGNORE
                                        },
                                        Node {
                                            width: percent(100),
                                            min_height: px(50),
                                            align_items: AlignItems::Center,
                                            padding: UiRect::horizontal(px(20)),
                                            border: UiRect::all(px(1)),
                                            border_radius: BorderRadius::all(px(3)),
                                            ..default()
                                        },
                                        BackgroundColor::default(),
                                        BorderColor::default(),
                                    ))
                                    .observe(click)
                                    .with_children(|button| {
                                        button.spawn((
                                            Text::new(label),
                                            TextFont {
                                                font_size: 19.0.into(),
                                                ..default()
                                            },
                                            TextColor(if enabled {
                                                color
                                            } else {
                                                Color::srgb(0.45, 0.52, 0.57)
                                            }),
                                            Pickable::IGNORE,
                                        ));
                                    });
                            }
                            if let Some(error) = slot.error() {
                                buttons.spawn((
                                    Text::new(error),
                                    TextFont {
                                        font_size: 15.0.into(),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.97, 0.67, 0.50)),
                                    Pickable::IGNORE,
                                ));
                            }
                        });
                });
            spawn_version_label(screen, game_version.0);
        });
    spawn_name_screen(&mut commands);
    commands.queue(|_: &mut World| info!("Plutonian title screen ready"));
}

fn spawn_version_label(screen: &mut ChildSpawnerCommands, game_version: &str) {
    screen.spawn((
        VersionLabel,
        Text::new(format!(
            "Version {} · Save format {}",
            game_version,
            plutonian_game::save::SAVE_FORMAT_VERSION
        )),
        TextFont {
            font_size: 14.0.into(),
            ..default()
        },
        TextColor(Color::srgb(0.58, 0.68, 0.76)),
        Node {
            position_type: PositionType::Absolute,
            left: vw(8),
            bottom: vh(4),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn spawn_name_screen(commands: &mut Commands) {
    commands
        .spawn((
            NameScreen,
            DespawnOnExit(GameState::Title),
            GlobalZIndex(1),
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(24),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .with_children(|screen| {
            screen.spawn((
                Text::new("What is your name?"),
                TextFont {
                    font_size: 32.0.into(),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
            screen.spawn((
                NamePrompt,
                Text::new("_"),
                TextFont {
                    font_size: 26.0.into(),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
            screen.spawn((
                NameError,
                Text::default(),
                TextFont {
                    font_size: 16.0.into(),
                    ..default()
                },
                TextColor(Color::srgb(0.97, 0.67, 0.50)),
            ));
            screen
                .spawn(Node {
                    column_gap: px(16),
                    ..default()
                })
                .with_children(|buttons| {
                    for (button, label) in [
                        (NameButton::Back, "Back"),
                        (NameButton::Continue, "Continue"),
                    ] {
                        buttons
                            .spawn((
                                button,
                                Node {
                                    padding: UiRect::axes(px(22), px(8)),
                                    border: UiRect::all(px(1)),
                                    border_radius: BorderRadius::all(px(3)),
                                    ..default()
                                },
                                BackgroundColor(menu_ui::IDLE),
                                BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                            ))
                            .observe(name_click)
                            .with_child((
                                Text::new(label),
                                TextFont {
                                    font_size: 18.0.into(),
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                                Pickable::IGNORE,
                            ));
                    }
                });
        });
}

/// Accept the typed name and ask the profession, or flag it as invalid.
fn submit_name(
    entry: &mut NameEntry,
    name: &mut plutonian_game::player::NewPlayerName,
    profession: &mut ProfessionPicker,
) {
    let trimmed = entry.text.trim();
    if plutonian_game::player::PlayerName::valid(trimmed) {
        name.0 = trimmed.to_owned();
        entry.close();
        profession.open();
    } else {
        entry.error = true;
    }
}

fn name_click(
    event: On<PointerClick>,
    buttons: Query<&NameButton>,
    mut entry: ResMut<NameEntry>,
    mut name: ResMut<plutonian_game::player::NewPlayerName>,
    mut profession: ResMut<ProfessionPicker>,
    mut creation: ResMut<CharacterCreation>,
    cover: TitleCover,
    next: Res<NextState<GameState>>,
) {
    if event.button != PointerButton::Primary
        || cover.owner(&next, (&entry, &creation, &profession)) != MenuOwner::NameEntry
    {
        return;
    }
    match buttons.get(event.entity) {
        Ok(NameButton::Back) => {
            entry.close();
            creation.reopen();
        }
        Ok(NameButton::Continue) => submit_name(&mut entry, &mut name, &mut profession),
        Err(_) => {}
    }
}

fn style_name_buttons(
    mut buttons: Query<(&PickingInteraction, &mut BorderColor), With<NameButton>>,
) {
    for (interaction, mut border) in &mut buttons {
        let hovered = matches!(
            interaction,
            PickingInteraction::Hovered | PickingInteraction::Pressed
        );
        border.set_if_neq(BorderColor::all(if hovered {
            menu_ui::MENU_SELECTED_BORDER
        } else {
            menu_ui::MENU_IDLE_BORDER
        }));
    }
}

fn spawn_backdrop(
    screen: &mut ChildSpawnerCommands,
    assets: &AssetServer,
    materials: &mut Assets<backdrop::TitleAmbienceMaterial>,
) {
    screen.spawn((
        TitleBackdrop,
        ImageNode::new(assets.load("ui/title.png")).with_mode(NodeImageMode::Stretch),
        backdrop::backdrop_layout(),
        Pickable::IGNORE,
    ));
    backdrop::spawn_ambience(screen, materials);
    screen.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundGradient::from(LinearGradient::new(
            LinearGradient::TO_RIGHT,
            vec![
                ColorStop::percent(Color::srgba(0.02, 0.04, 0.08, 0.98), 0),
                ColorStop::percent(Color::srgba(0.02, 0.04, 0.08, 0.87), 35),
                ColorStop::percent(Color::srgba(0.02, 0.04, 0.08, 0.15), 70),
                ColorStop::percent(Color::srgba(0.02, 0.04, 0.08, 0.0), 100),
            ],
        )),
        Pickable::IGNORE,
    ));
}

fn navigate(
    bindings: Res<Keybinds>,
    keys: Res<ButtonInput<KeyCode>>,
    mut selection: ResMut<MenuSelection>,
    mut settings: ResMut<SettingsMenu>,
    state: Res<State<GameState>>,
    next: Res<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
    mut slot: ResMut<SaveSlot>,
    mut entry: ResMut<NameEntry>,
    mut name: ResMut<plutonian_game::player::NewPlayerName>,
    mut input: MessageReader<KeyboardInput>,
    mut picker: ResMut<picker::SavePicker>,
    mut profession: ResMut<ProfessionPicker>,
    mut creation: ResMut<CharacterCreation>,
    backgrounds: Option<Res<Backgrounds>>,
) {
    let owner = input_owner(
        *state.get(),
        &next,
        Some(&settings),
        &picker,
        (&entry, &creation, &profession),
    );
    // Only name entry reads typed text; drain it so nothing replays later.
    if owner != MenuOwner::NameEntry {
        input.clear();
    }
    match owner {
        MenuOwner::NameEntry => edit_name(
            &keys,
            &mut input,
            &mut entry,
            &mut name,
            &mut profession,
            &mut creation,
        ),
        MenuOwner::Creation => creation::handle_keys(&bindings, &keys, creation),
        MenuOwner::Profession => {
            let count = backgrounds
                .as_deref()
                .map(|catalog| catalog.ordered().count())
                .unwrap_or(0);
            profession::handle_keys(&bindings, &keys, profession, count);
        }
        MenuOwner::Title => {
            let direction = if bindings.just_pressed(Control::MenuUp, &keys) {
                -1
            } else if bindings.just_pressed(Control::MenuDown, &keys)
                || keys.just_pressed(KeyCode::Tab)
            {
                1
            } else {
                0
            };
            if direction != 0 {
                selection.0 = next_action(selection.0, direction, &slot);
            }
            if bindings.just_pressed(Control::MenuAction, &keys) {
                activate(
                    selection.0,
                    &mut slot,
                    &mut settings,
                    &mut exit,
                    (&mut entry, &mut creation),
                    &mut picker,
                );
            }
        }
        MenuOwner::Blocked
        | MenuOwner::World
        | MenuOwner::Dialogue
        | MenuOwner::PlayerPage(_)
        | MenuOwner::PlayerOverlay(_)
        | MenuOwner::PauseMenu
        | MenuOwner::PauseConfirm
        | MenuOwner::SavePicker
        | MenuOwner::Settings => {}
    }
}

/// Apply this frame's typing to the name prompt.
/// Takes `ResMut` so an idle prompt is not marked changed.
fn edit_name(
    keys: &ButtonInput<KeyCode>,
    input: &mut MessageReader<KeyboardInput>,
    entry: &mut ResMut<NameEntry>,
    name: &mut plutonian_game::player::NewPlayerName,
    profession: &mut ProfessionPicker,
    creation: &mut CharacterCreation,
) {
    if entry.held.iter().any(|&key| !keys.pressed(key)) {
        entry.held.retain(|&key| keys.pressed(key));
    }
    for event in input.read() {
        if event.state != ButtonState::Pressed || entry.held.contains(&event.key_code) {
            continue;
        }
        match &event.logical_key {
            Key::Escape => {
                entry.close();
                creation.reopen();
                break;
            }
            Key::Backspace => {
                entry.text.pop();
                entry.error = false;
            }
            // Enter confirms the name unconditionally:
            // this screen is text entry with no keybind consumers,
            // and Menu Action's default primary (E) must remain typable.
            Key::Enter if !event.repeat => {
                submit_name(entry, name, profession);
                break;
            }
            Key::Character(_) | Key::Space => {
                if let Some(text) = &event.text {
                    let valid = text.chars().all(|c| c.is_alphanumeric() || c == ' ');
                    if valid
                        && entry.text.chars().count() + text.chars().count()
                            <= plutonian_game::player::MAX_PLAYER_NAME_CHARS
                    {
                        entry.text.push_str(text);
                        entry.error = false;
                    } else {
                        entry.error = true;
                    }
                }
            }
            _ => {}
        }
    }
}

fn next_action(current: MenuAction, direction: isize, slot: &SaveSlot) -> MenuAction {
    let actions = MenuAction::VARIANTS;
    let index = actions
        .iter()
        .position(|&action| action == current)
        .expect("menu action is listed");
    let index = isize::try_from(index).expect("menu action count fits in isize");
    let len = isize::try_from(actions.len()).expect("menu action count fits in isize");
    (1..=len)
        .map(|step| {
            let index = (index + direction * step).rem_euclid(len);
            actions[usize::try_from(index).expect("remainder is non-negative")]
        })
        .find(|&action| action.enabled(slot))
        .expect("there is at least one enabled menu action")
}

fn click(
    event: On<PointerClick>,
    actions: Query<&MenuAction>,
    state: Res<State<GameState>>,
    mut settings: ResMut<SettingsMenu>,
    next: Res<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
    mut slot: ResMut<SaveSlot>,
    mut entry: ResMut<NameEntry>,
    mut picker: ResMut<picker::SavePicker>,
    profession: Res<ProfessionPicker>,
    mut creation: ResMut<CharacterCreation>,
) {
    if event.button == PointerButton::Primary
        && input_owner(
            *state.get(),
            &next,
            Some(&settings),
            &picker,
            (&entry, &creation, &profession),
        ) == MenuOwner::Title
        && let Ok(&action) = actions.get(event.entity)
    {
        activate(
            action,
            &mut slot,
            &mut settings,
            &mut exit,
            (&mut entry, &mut creation),
            &mut picker,
        );
    }
}

fn activate(
    action: MenuAction,
    slot: &mut SaveSlot,
    settings: &mut SettingsMenu,
    exit: &mut MessageWriter<AppExit>,
    (entry, creation): (&mut NameEntry, &mut CharacterCreation),
    picker: &mut picker::SavePicker,
) {
    match action {
        // A new game starts from the neutral look and an empty name.
        MenuAction::Start => {
            *entry = NameEntry::default();
            creation.start();
        }
        // List again so a save changed on disk can be picked after a refusal.
        MenuAction::Load if slot.available() => {
            slot.refresh();
            if slot.available() {
                picker.open();
            }
        }
        MenuAction::Load => {}
        MenuAction::Settings => settings.open(),
        MenuAction::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

fn style_buttons(
    selection: Res<MenuSelection>,
    slot: Res<SaveSlot>,
    mut buttons: Query<(
        &MenuAction,
        Option<&PickingInteraction>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    for (action, hover, mut background, mut border) in &mut buttons {
        if !action.enabled(&slot) {
            background.set_if_neq(BackgroundColor(Color::srgba(0.05, 0.08, 0.12, 0.9)));
            border.set_if_neq(BorderColor::all(Color::NONE));
            continue;
        }
        let pointer_over = matches!(
            hover,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        );
        let fill = match (action, pointer_over) {
            (MenuAction::Start, true) => Color::srgb(1.0, 0.78, 0.50),
            (MenuAction::Start, false) => Color::srgb(0.94, 0.65, 0.37),
            (_, true) => Color::srgba(0.18, 0.30, 0.43, 0.95),
            (_, false) => Color::srgba(0.07, 0.12, 0.19, 0.9),
        };
        let outline = if *action == selection.0 || pointer_over {
            menu_ui::MENU_SELECTED_BORDER
        } else {
            menu_ui::MENU_IDLE_BORDER
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(outline));
    }
}

fn refresh_name_prompt(
    entry: Res<NameEntry>,
    mut screens: Query<&mut Node, With<NameScreen>>,
    mut prompts: Query<&mut Text, (With<NamePrompt>, Without<NameError>)>,
    mut errors: Query<&mut Text, (With<NameError>, Without<NamePrompt>)>,
) {
    if !entry.is_changed() {
        return;
    }
    for mut screen in &mut screens {
        screen.display = if entry.open {
            Display::Flex
        } else {
            Display::None
        };
    }
    for mut text in &mut prompts {
        **text = format!("{}_", entry.text);
    }
    for mut text in &mut errors {
        **text = if entry.error {
            format!(
                "Use 1–{} letters, numbers, or spaces.",
                plutonian_game::player::MAX_PLAYER_NAME_CHARS
            )
        } else {
            String::new()
        };
    }
}

#[cfg(test)]
const TEST_GAME_VERSION: &str = "9.8.7";

#[cfg(test)]
pub(super) fn title_test_app(step: std::time::Duration) -> App {
    use crate::settings::SettingsMenu;
    use bevy::{asset::AssetPlugin, state::app::StatesPlugin, time::TimeUpdateStrategy};
    use plutonian_game::{
        controls::Keybinds,
        save::{RunSave, SaveSlot},
    };

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::input::InputPlugin,
        StatesPlugin,
    ))
    .init_asset::<Image>()
    .insert_resource(TimeUpdateStrategy::ManualDuration(step))
    .init_state::<GameState>()
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<Keybinds>()
    .init_resource::<SettingsMenu>()
    .init_resource::<RunSave>()
    .insert_resource(SaveSlot::open(None))
    .add_plugins(TitlePlugin {
        game_version: TEST_GAME_VERSION,
    });
    app
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version_labels(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut query = world.query_filtered::<&Text, With<VersionLabel>>();
        query
            .iter(world)
            .map(|text| text.as_str().to_owned())
            .collect()
    }

    fn assert_one_current_version_label(app: &mut App) {
        let labels = version_labels(app);
        assert_eq!(labels.len(), 1, "exactly one version label: {labels:?}");
        let label = &labels[0];
        assert!(
            label.contains(TEST_GAME_VERSION),
            "label shows the supplied game version: {label}"
        );
        assert!(
            label.contains(&plutonian_game::save::SAVE_FORMAT_VERSION.to_string()),
            "label shows the save format version: {label}"
        );
    }

    #[test]
    fn title_shows_current_versions_once_on_first_entry_and_on_reentry() {
        let mut app = title_test_app(std::time::Duration::from_millis(20));
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        assert_one_current_version_label(&mut app);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert!(
            version_labels(&mut app).is_empty(),
            "leaving the title screen despawns the version label"
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        assert_one_current_version_label(&mut app);
    }
}
