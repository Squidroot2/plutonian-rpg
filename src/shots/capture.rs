//! Screenshot writing and failure reporting shared by the shot suites.

use bevy::{
    app::AppExit,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use std::{
    fmt::Display,
    path::{Path, PathBuf},
    time::Duration,
};

/// The fixed frame duration every shot run advances by.
pub(super) const FRAME_STEP: Duration = Duration::from_millis(20);
/// Frames a shot settles before it is captured.
pub(super) const SETTLE_FRAMES: u8 = 4;

#[derive(Resource)]
pub(super) struct OutputDir(pub(super) PathBuf);

pub(super) fn capture_to(commands: &mut Commands, out_dir: &Path, filename: &str) -> Entity {
    let path = out_dir.join(filename);
    commands
        .spawn(Screenshot::primary_window())
        .observe(
            move |capture: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                let result = capture
                    .image
                    .clone()
                    .try_into_dynamic()
                    .map_err(|error| error.to_string())
                    .and_then(|image| {
                        image
                            .into_rgb8()
                            .save(&path)
                            .map_err(|error| error.to_string())
                    });
                match result {
                    Ok(()) => println!("{}", path.display()),
                    Err(error) => fail(
                        &mut exit,
                        format_args!("Could not save {}: {error}", path.display()),
                    ),
                }
            },
        )
        .id()
}

pub(super) fn fail(exit: &mut MessageWriter<AppExit>, error: impl Display) {
    error!("{error}");
    eprintln!("{error}");
    exit.write(AppExit::error());
}
