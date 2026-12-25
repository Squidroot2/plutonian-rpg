use super::{
    commands, hud,
    skills::{self, SkillOverrides},
};
use bevy::{asset::io::file::FileAssetReader, input::keyboard::KeyboardInput, prelude::*};
use bevy_console::{
    ConsoleCommandEntered, ConsoleConfiguration, ConsoleOpen, ConsolePlugin, ConsoleSet,
};
use plutonian_game::player_menu::PlayerMenu;
use plutonian_game::{
    GameState,
    content::{Items, Skills, catalog_relative_path, read_ron},
    dialogue::Dialogue,
    player::MovementTuning,
};

use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

pub struct DeveloperConsole;

/// The `PreUpdate` step that reads the raw keys opening and closing the
/// console, so smoke drivers can deliver theirs first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub struct ConsoleToggle;

impl Plugin for DeveloperConsole {
    fn build(&self, app: &mut App) {
        app.insert_resource(configuration())
            .add_plugins(ConsolePlugin)
            .add_systems(
                EguiPrimaryContextPass,
                retain_focus.after(ConsoleSet::ConsoleUI),
            );
        register_systems(app);
    }
}

/// Enter releases egui's single-line editor, including when accepting a
/// completion. Keep typing and history navigation available without a click.
fn retain_focus(
    mut contexts: EguiContexts,
    open: Res<ConsoleOpen>,
    mut editor: Local<Option<egui::Id>>,
) {
    if !open.open {
        *editor = None;
        return;
    }
    if let Ok(ctx) = contexts.ctx_mut() {
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                *editor = Some(id);
            } else if let Some(id) = *editor {
                memory.request_focus(id);
            }
        });
    }
}

pub fn register_systems(app: &mut App) {
    app.init_resource::<hud::Watches>()
        .init_resource::<SkillOverrides>()
        .add_observer(commands::execute)
        .add_observer(skills::execute)
        .add_systems(OnEnter(GameState::Title), reset)
        .add_systems(OnEnter(GameState::Loading), reset)
        .add_systems(OnEnter(GameState::Playing), hud::spawn)
        .add_systems(
            PostUpdate,
            hud::display.run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            PreUpdate,
            toggle
                .in_set(ConsoleToggle)
                .after(bevy::input::InputSystems)
                .before(plutonian_game::pause::PauseInputSystems),
        )
        .add_systems(Update, dispatch.run_if(in_state(GameState::Console)));
}

pub fn configuration() -> ConsoleConfiguration {
    let mut config = ConsoleConfiguration {
        keys: Vec::new(),
        background_color: egui::Color32::from_black_alpha(210),
        title_name: "Paused  |  help for commands  |  Esc to resume".into(),
        ..default()
    };

    commands::register(&mut config);
    // bevy_console indexes suggestions once at Startup, before Boot finishes.
    // This snapshot is only for suggestions. Execution uses the validated resource.
    let (_, data) = plutonian_game::paths::desktop_roots();
    let root = FileAssetReader::get_base_path().join(data);
    match read_ron::<Items>(root.join(catalog_relative_path::<Items>())) {
        Ok(items) => {
            config
                .arg_completions
                .extend(items.ids().map(|id| vec!["give".into(), id.to_string()]));
        }
        Err(error) => warn!("Console item suggestions unavailable: {error}"),
    }
    match read_ron::<Skills>(root.join(catalog_relative_path::<Skills>())) {
        Ok(catalog) => {
            config.arg_completions.extend(
                catalog
                    .ids()
                    .map(|id| vec!["skill.set".into(), id.to_string()]),
            );
        }
        Err(error) => warn!("Console perk suggestions unavailable: {error}"),
    }
    config
}

/// Let the crate see the opening keystroke so it focuses the text field.
/// Ignore repeat events and reserve the close keystroke before gameplay resumes.
fn toggle(
    mut keyboard: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut config: ResMut<ConsoleConfiguration>,
    mut open: ResMut<ConsoleOpen>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
) {
    if !config.keys.is_empty() {
        config.keys.clear();
    }
    let mut toggle = false;
    let mut escape = false;
    for key in keyboard
        .read()
        .filter(|key| key.state.is_pressed() && !key.repeat)
    {
        toggle |= key.key_code == KeyCode::Backquote;
        escape |= key.key_code == KeyCode::Escape;
    }
    match state.get() {
        GameState::Playing
            if toggle
                && !menu.is_open()
                && !dialogue.is_open()
                && matches!(*next, NextState::Unchanged) =>
        {
            config.keys.push(KeyCode::Backquote);
            next.set(GameState::Console);
        }
        GameState::Console => {
            if toggle || escape {
                open.open = false;
                next.set(GameState::Playing);
            }
        }
        _ => return,
    }
    // egui consumes the raw messages independently of Bevy's button state.
    keys.reset_all();
    mouse.reset_all();
}

fn reset(
    mut tuning: ResMut<MovementTuning>,
    mut watches: ResMut<hud::Watches>,
    mut overrides: ResMut<SkillOverrides>,
) {
    tuning.reset();
    *overrides = default();
    *watches = default();
}

fn dispatch(mut input: MessageReader<ConsoleCommandEntered>, mut commands: Commands) {
    for command in input.read() {
        commands.trigger(command.clone());
    }
}
