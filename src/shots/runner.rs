//! Builds the screenshot app and installs the selected suite's driver.

use super::{
    FRAME_STEP, OutputDir, ShotStep, arbitrary, checkpoint,
    cli::{self, ShotOptions},
    creation,
    shots::{drive_title, watchdog},
};
use crate::{
    CombatAudio, GameState, add_desktop_rendering, add_game_plugins,
    desktop_automation::{DesktopInputPlugin, directional_shadows_env_override},
    save::{SavePlugin, SaveSlot},
    ui::title::TitleInput,
    world::SmokeRun,
};
use bevy::{
    app::AppExit,
    input::InputSystems,
    prelude::*,
    render::RenderPlugin,
    time::TimeUpdateStrategy,
    window::{WindowMode, WindowResizeConstraints},
    winit::WinitSettings,
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

const SHOT_WIDTH: u32 = 1280;
const SHOT_HEIGHT: u32 = 800;

/// Where a suite's driver runs. Installers add their systems to one of these.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum DriverSystems {
    /// `PreUpdate` input while Playing, ahead of player and pause input.
    PlayingInput,
    /// `PreUpdate` input ahead of pause input, which keeps running outside Playing.
    AnyStateInput,
    /// `PostUpdate` while Playing, for captures of what the frame produced.
    PlayingCapture,
    /// `PreUpdate` input on the title screen.
    TitleInput,
}

/// Capture scripted desktop screenshots for documentation and README assets.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<AppExit, String> {
    let Some(ShotOptions {
        out_dir,
        suite,
        views,
        save,
    }) = cli::parse_args(args)?
    else {
        println!("{}", cli::usage());
        return Ok(AppExit::Success);
    };
    let launch = suite.launch;
    fs::create_dir_all(&out_dir)
        .map_err(|error| format!("Could not create {}: {error}", out_dir.display()))?;
    println!("Resolution: {SHOT_WIDTH}x{SHOT_HEIGHT}");

    let uncapped = views.iter().any(|view| view.measure_frames > 0);
    let mut app = App::new();
    add_desktop_rendering(
        &mut app,
        capture_window(launch.resizable_window, uncapped),
        RenderPlugin {
            synchronous_pipeline_compilation: true,
            ..default()
        },
    );
    app.insert_state(GameState::Boot);
    add_game_plugins(
        &mut app,
        SavePlugin {
            smoke: true,
            directory: None,
        },
        crate::ui::settings::SettingsPlugin::load(true, None, false, None),
        CombatAudio::Enabled,
    );
    // Shots runs load an isolated config like smoke runs, so a saved
    // directional shadow quality never reaches them; the environment
    // variable selects the preset instead (see profiling.md).
    if let Some(quality) = directional_shadows_env_override() {
        info!(
            "SHOTS: directional shadows = {} (PLUTONIAN_DIRECTIONAL_SHADOWS)",
            quality.config_value()
        );
        app.insert_resource(crate::world::DirectionalShadowPreference(quality));
    }
    if !launch.show_fps {
        crate::ui::settings::hide_fps_for_capture(&mut app);
    }
    if launch.continuous_updates || uncapped {
        app.insert_resource(WinitSettings::continuous());
    }
    let _checkpoint = stage_checkpoint(&mut app, launch.fixture.map(|fixture| fixture()), save)?;
    app.add_plugins(DesktopInputPlugin)
        .insert_resource(OutputDir(out_dir))
        .insert_resource(arbitrary::ArbitraryViews(views))
        .insert_resource(suite.key)
        .insert_resource(SmokeRun(Instant::now()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME_STEP))
        .init_resource::<ShotStep>()
        .add_systems(Update, watchdog);
    configure_driver_sets(&mut app);
    // Every suite starts through the title and character creation.
    app.add_systems(
        PreUpdate,
        (
            drive_title.run_if(not(resource_exists::<checkpoint::StartFromCheckpoint>)),
            creation::drive,
        )
            .chain()
            .in_set(DriverSystems::TitleInput),
    );
    (suite.install)(&mut app);

    Ok(app.run())
}

fn configure_driver_sets(app: &mut App) {
    app.configure_sets(
        PreUpdate,
        (
            DriverSystems::PlayingInput
                .after(InputSystems)
                .before(crate::player::input)
                .before(crate::pause::PauseInputSystems)
                .run_if(in_state(GameState::Playing)),
            DriverSystems::AnyStateInput
                .after(InputSystems)
                .before(crate::pause::PauseInputSystems),
            DriverSystems::TitleInput
                .after(InputSystems)
                .before(TitleInput)
                .run_if(in_state(GameState::Title)),
        ),
    )
    .configure_sets(
        PostUpdate,
        DriverSystems::PlayingCapture.run_if(in_state(GameState::Playing)),
    );
}

/// The fixed-size window every suite captures.
fn capture_window(resizable_window: bool, uncapped: bool) -> Window {
    Window {
        title: "The Plutonian — Shots".into(),
        resolution: (SHOT_WIDTH, SHOT_HEIGHT).into(),
        mode: WindowMode::Windowed,
        present_mode: if uncapped {
            bevy::window::PresentMode::AutoNoVsync
        } else {
            bevy::window::PresentMode::AutoVsync
        },
        resizable: false,
        resize_constraints: if resizable_window {
            WindowResizeConstraints::default()
        } else {
            WindowResizeConstraints {
                min_width: 1280.0,
                min_height: 800.0,
                max_width: 1280.0,
                max_height: 800.0,
            }
        },
        ..default()
    }
}

/// Stages the fixture a run loads, and arranges for a `--view` run to start from it.
/// A suite's own `fixture` is only staged; its driver decides when to load it.
fn stage_checkpoint(
    app: &mut App,
    fixture: Option<PathBuf>,
    save: Option<PathBuf>,
) -> Result<Option<checkpoint::CheckpointFile>, String> {
    let staged = fixture
        .as_deref()
        .or(save.as_deref())
        .map(|fixture: &Path| checkpoint::stage(app.world().resource::<SaveSlot>(), fixture))
        .transpose()?;
    if let Some(save) = save {
        app.insert_resource(checkpoint::StartFromCheckpoint(save))
            .add_systems(
                PreUpdate,
                checkpoint::load_from_title.run_if(in_state(GameState::Title)),
            );
    }
    Ok(staged)
}
