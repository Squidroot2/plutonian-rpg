//! The walk from the title screen to whatever a suite captures.
//!
//! The catalog picks an [`Entry`] policy; a saved start loads its checkpoint instead.
//! Reaching play is latched, so later menus and loads never restart startup.

use super::{OutputDir, capture_to, checkpoint, creation, fail, runner::DriverSystems};
use crate::{
    GameState,
    content::{BackgroundId, Backgrounds},
    ui::title::{
        TitleBackdrop,
        profession::{ProfessionIllustration, ProfessionPicker},
    },
};
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    render::view::screenshot::Screenshot,
};
use std::{path::PathBuf, time::Duration};

const TITLE_SETTLE_DELAY: Duration = Duration::from_millis(250);
const PLAYER_NAME: &str = "Plutonian";

/// How a suite gets past the title screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// Accept the neutral look and start a game.
    NewGame,
    /// Start a game as a Mystic.
    MysticNewGame,
    /// Capture the title, creation and profession screens, then start a game.
    Documentation,
    /// Capture character creation at every window shape and exit there.
    CreationOnly,
    /// Leave the ready title screen to the Settings driver.
    SettingsOnly,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Progress {
    LoadCheckpoint,
    TitleReady,
    WaitTitleCapture(Entity),
    Creation(creation::Step),
    OpenNameEntry,
    SubmitName,
    ConfirmProfession,
    WaitProfessionCapture(Entity),
    /// The ready title screen belongs to the suite's own driver.
    TitleHandedOff,
    AwaitPlaying,
    /// Play was reached; world drivers run from here on.
    Playing,
    Failed,
}

#[derive(Resource, Debug)]
pub(super) struct Startup {
    pub(super) entry: Entry,
    pub(super) progress: Progress,
}

/// Registers the selected way into the suite; `save` replaces the new-game path.
pub(super) fn install(app: &mut App, entry: Entry, save: Option<PathBuf>) {
    let progress = if let Some(save) = save {
        app.insert_resource(checkpoint::StartFromCheckpoint(save))
            .add_systems(
                PreUpdate,
                checkpoint::load_from_title.run_if(in_state(GameState::Title)),
            );
        Progress::LoadCheckpoint
    } else {
        app.add_systems(
            PreUpdate,
            (drive_title, creation::drive)
                .chain()
                .in_set(DriverSystems::TitleInput),
        );
        Progress::TitleReady
    };
    app.insert_resource(Startup { entry, progress })
        .add_systems(
            PreUpdate,
            reach_play
                .after(InputSystems)
                .before(DriverSystems::PlayingInput)
                .before(DriverSystems::AnyStateInput)
                .run_if(in_state(GameState::Playing)),
        );
}

fn reach_play(mut startup: ResMut<Startup>) {
    if startup.progress == Progress::AwaitPlaying {
        startup.progress = Progress::Playing;
    }
}

/// Whether world drivers may run.
pub(super) fn play_reached(startup: Res<Startup>) -> bool {
    startup.progress == Progress::Playing
}

/// Whether the title screen is ready and left to the suite's driver.
pub(super) fn title_handed_off(startup: Res<Startup>) -> bool {
    startup.progress == Progress::TitleHandedOff
}

#[derive(SystemParam)]
pub(super) struct TitleImages<'w, 's> {
    backdrop: Query<'w, 's, &'static ImageNode, With<TitleBackdrop>>,
    illustrations: Query<'w, 's, &'static ImageNode, With<ProfessionIllustration>>,
    assets: Res<'w, Assets<Image>>,
}

pub(super) fn drive_title(
    images: TitleImages,
    captures: Query<(), With<Screenshot>>,
    time: Res<Time>,
    mut startup: ResMut<Startup>,
    profession: Res<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    out_dir: Res<OutputDir>,
    mut ready_at: Local<Option<Duration>>,
    mut name_ready_at: Local<Option<Duration>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: Commands,
    windows: Query<Entity, With<Window>>,
    mut keyboard: MessageWriter<KeyboardInput>,
    mut exit: MessageWriter<AppExit>,
) {
    let entry = startup.entry;
    match startup.progress {
        Progress::TitleReady => {
            if images
                .backdrop
                .single()
                .is_ok_and(|node| images.assets.contains(&node.image))
            {
                let start = *ready_at.get_or_insert(time.elapsed());
                if time.elapsed() - start >= TITLE_SETTLE_DELAY {
                    startup.progress = match entry {
                        Entry::Documentation => {
                            let entity = capture_to(&mut commands, &out_dir.0, "title.png");
                            Progress::WaitTitleCapture(entity)
                        }
                        Entry::SettingsOnly => Progress::TitleHandedOff,
                        Entry::CreationOnly => {
                            keys.press(KeyCode::Enter);
                            Progress::Creation(creation::Step::START)
                        }
                        Entry::NewGame | Entry::MysticNewGame => {
                            keys.press(KeyCode::Enter);
                            Progress::Creation(creation::Step::Accept)
                        }
                    };
                }
            }
        }
        Progress::WaitTitleCapture(entity) => {
            if captures.get(entity).is_err() {
                keys.press(KeyCode::Enter);
                startup.progress = Progress::Creation(creation::Step::START);
            }
        }
        Progress::OpenNameEntry => {
            keys.release(KeyCode::Enter);
            let start = *name_ready_at.get_or_insert(time.elapsed());
            if time.elapsed() - start >= TITLE_SETTLE_DELAY
                && let Ok(window) = windows.single()
            {
                for state in [ButtonState::Pressed, ButtonState::Released] {
                    keyboard.write(KeyboardInput {
                        key_code: KeyCode::KeyP,
                        logical_key: Key::Character(PLAYER_NAME.into()),
                        state,
                        text: (state == ButtonState::Pressed).then(|| PLAYER_NAME.into()),
                        repeat: false,
                        window,
                    });
                }
                startup.progress = Progress::SubmitName;
            }
        }
        Progress::SubmitName => {
            if let Ok(window) = windows.single() {
                for state in [ButtonState::Pressed, ButtonState::Released] {
                    keyboard.write(KeyboardInput {
                        key_code: KeyCode::Enter,
                        logical_key: Key::Enter,
                        state,
                        text: None,
                        repeat: false,
                        window,
                    });
                }
                startup.progress = Progress::ConfirmProfession;
            }
        }
        Progress::ConfirmProfession if profession.is_open() => {
            if entry == Entry::Documentation {
                if !images.illustrations.is_empty()
                    && images
                        .illustrations
                        .iter()
                        .all(|node| images.assets.contains(&node.image))
                {
                    let entity = capture_to(&mut commands, &out_dir.0, "profession.png");
                    startup.progress = Progress::WaitProfessionCapture(entity);
                }
                return;
            }
            if entry == Entry::MysticNewGame
                && !select_mystic(&profession, backgrounds, &mut keys, &mut exit)
            {
                return;
            }
            keys.press(KeyCode::Enter);
            startup.progress = Progress::AwaitPlaying;
        }
        Progress::WaitProfessionCapture(entity) if !captures.contains(entity) => {
            keys.press(KeyCode::Enter);
            startup.progress = Progress::AwaitPlaying;
        }
        _ => {}
    }
}

fn select_mystic(
    profession: &ProfessionPicker,
    backgrounds: Option<Res<Backgrounds>>,
    keys: &mut ButtonInput<KeyCode>,
    exit: &mut MessageWriter<AppExit>,
) -> bool {
    let Some(mystic) =
        backgrounds.and_then(|catalog| catalog.ordered().position(|id| id == BackgroundId::Mystic))
    else {
        fail(
            exit,
            "Cast capture could not find Mystic in the profession picker",
        );
        return false;
    };
    keys.release(KeyCode::ArrowDown);
    if profession.selected() == mystic {
        return true;
    }
    keys.press(KeyCode::ArrowDown);
    false
}
