//! Builds the screenshot app and installs the selected suite's driver.

use super::{
    FRAME_STEP, OutputDir, arbitrary,
    catalog::Descriptor,
    checkpoint,
    cli::{self, ShotOptions},
    fail,
    startup::{self, Startup},
};
use crate::{
    CombatAudio, GameState, add_desktop_rendering, add_game_plugins,
    desktop_automation::{DesktopInputPlugin, directional_shadows_env_override},
    loading::LoadStatus,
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
    fmt::Debug,
    fs,
    path::Path,
    time::{Duration, Instant},
};

const SHOT_WIDTH: u32 = 1280;
const SHOT_HEIGHT: u32 = 800;
const WALL_TIMEOUT: Duration = Duration::from_mins(5);

/// Where a suite's driver runs. Installers add their systems to one of these.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum DriverSystems {
    /// `PreUpdate` input while Playing, ahead of player and pause input.
    /// Like the next two sets, it waits until startup hands off and play is reached.
    PlayingInput,
    /// `PreUpdate` input ahead of pause input.
    /// Once play is reached, it keeps running outside Playing.
    AnyStateInput,
    /// `PostUpdate` while Playing, for captures of what the frame produced.
    PlayingCapture,
    /// `PreUpdate` input on the title screen.
    TitleInput,
}

/// The selected suite descriptor, carried for watchdog diagnostics.
#[derive(Resource, Debug, Clone, Copy)]
struct SelectedSuite(&'static Descriptor);

/// Marks that the selected suite's installer called [`track`].
/// `run` asserts it before starting, so a suite that forgets to track
/// its step fails at startup instead of hanging without a watchdog.
#[derive(Resource)]
struct Tracked;

/// Installs `initial` as the selected driver's step resource and watches
/// it in `Update` until the wall-clock timeout or a load failure.
pub(super) fn track<S: Resource + Debug>(app: &mut App, initial: S) {
    app.insert_resource(initial);
    track_existing::<S>(app);
}

/// Watches an already-installed step resource without replacing it.
pub(super) fn track_existing<S: Resource + Debug>(app: &mut App) {
    assert!(
        !app.world().contains_resource::<Tracked>(),
        "a screenshot run must register exactly one watchdog"
    );
    app.insert_resource(Tracked)
        .add_systems(Update, watchdog::<S>);
}

fn watchdog<S: Resource + Debug>(
    run: Res<SmokeRun>,
    state: Res<State<GameState>>,
    status: Res<LoadStatus>,
    startup: Res<Startup>,
    step: Res<S>,
    suite: Option<Res<SelectedSuite>>,
    mut exit: MessageWriter<AppExit>,
) {
    if *state.get() == GameState::Failed {
        fail(
            &mut exit,
            format_args!("Shot harness asset loading failed: {:?}", status.error),
        );
        return;
    }
    if run.0.elapsed() >= WALL_TIMEOUT {
        fail(
            &mut exit,
            format_args!(
                "Shot harness timed out after {:?} in suite {} in state {:?} with startup {:?}, at step {:?}",
                WALL_TIMEOUT,
                suite
                    .as_deref()
                    .map_or("unknown", |selected| selected.0.label()),
                state.get(),
                *startup,
                *step,
            ),
        );
    }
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
    let fixture = launch.fixture.map(|fixture| fixture());
    let _checkpoint = stage_checkpoint(&app, fixture.as_deref().or(save.as_deref()))?;
    app.add_plugins(DesktopInputPlugin)
        .insert_resource(OutputDir(out_dir))
        .insert_resource(arbitrary::ArbitraryViews(views))
        .insert_resource(SelectedSuite(suite))
        .insert_resource(SmokeRun(Instant::now()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME_STEP));
    configure_driver_sets(&mut app);
    startup::install(&mut app, launch.entry, save);
    (suite.install)(&mut app);
    assert!(
        app.world().contains_resource::<Tracked>(),
        "the selected suite's installer must track its step with runner::track"
    );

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
                .run_if(in_state(GameState::Playing))
                .run_if(startup::play_reached),
            DriverSystems::AnyStateInput
                .after(InputSystems)
                .before(crate::pause::PauseInputSystems)
                .run_if(startup::play_reached),
            DriverSystems::TitleInput
                .after(InputSystems)
                .before(TitleInput)
                .run_if(in_state(GameState::Title)),
        ),
    )
    .configure_sets(
        PostUpdate,
        DriverSystems::PlayingCapture
            .run_if(in_state(GameState::Playing))
            .run_if(startup::play_reached),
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

/// Stages the fixture a run loads: a suite's own, or the `--save` one.
/// Loading it belongs to startup or the suite's driver.
fn stage_checkpoint(
    app: &App,
    fixture: Option<&Path>,
) -> Result<Option<checkpoint::CheckpointFile>, String> {
    fixture
        .map(|fixture| checkpoint::stage(app.world().resource::<SaveSlot>(), fixture))
        .transpose()
}
