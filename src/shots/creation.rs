//! Desktop capture of the character creation screen (#1061).
//!
//! Runs from the title screen, so no game world is loaded. Both the
//! documentation suite and `--creation` dress the preview in one fixed
//! look and capture it at 1280x800; `--creation` also resizes the window
//! to an ultrawide and a narrow shape to check that the layout holds, then
//! exits. The documentation suite confirms the look and goes on to name
//! entry.
use super::{
    OutputDir, SETTLE_FRAMES, capture_to, fail,
    startup::{Entry, Progress, Startup},
};
use crate::{
    content::SurfaceRole,
    loading::PendingScene,
    ui::title::{
        creation::{CharacterCreation, CreationAction, CreationButton, Row},
        creation_preview::CreationVisual,
    },
};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
    window::PrimaryWindow,
};

/// Window shapes, by logical size, and the file each is captured to. The
/// first is the documentation capture, at the shots' usual size.
const SHAPES: [(Vec2, &str); 3] = [
    (Vec2::new(1280.0, 800.0), "character-creation.png"),
    (Vec2::new(1400.0, 600.0), "character-creation-ultrawide.png"),
    (Vec2::new(560.0, 800.0), "character-creation-narrow.png"),
];
/// Frames a resized window may take to report its new size.
const RESIZE_FRAMES: u8 = 60;
const SIZE_TOLERANCE_PX: f32 = 1.0;

/// One look that shows each kind of choice.
const SHOWCASE: [CreationAction; 9] = [
    CreationAction::Step(Row::Height, 1),
    CreationAction::Step(Row::Build, 1),
    CreationAction::Paint(SurfaceRole::Phosphor, 3),
    CreationAction::Paint(SurfaceRole::Eyes, 1),
    CreationAction::Paint(SurfaceRole::Nacre, 2),
    CreationAction::Paint(SurfaceRole::Cloak, 3),
    CreationAction::Step(Row::Growth, 3),
    CreationAction::Paint(SurfaceRole::Growth, 2),
    CreationAction::Step(Row::Marking, 1),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    /// Accept the neutral look, for suites that only pass through.
    Accept,
    Showcase(usize),
    /// Wait for the preview, then settle before capturing one shape.
    Settle {
        shape: usize,
        frames_left: u8,
    },
    WaitCapture {
        shape: usize,
        capture: Entity,
    },
    Resize {
        shape: usize,
        frames_left: u8,
    },
}

impl Step {
    pub(super) const START: Self = Self::Showcase(0);
}

#[derive(SystemParam)]
pub(super) struct CreationDrive<'w, 's> {
    startup: ResMut<'w, Startup>,
    out_dir: Res<'w, OutputDir>,
    creation: ResMut<'w, CharacterCreation>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    visuals: Query<'w, 's, Entity, With<CreationVisual>>,
    children: Query<'w, 's, &'static Children>,
    pending: Query<'w, 's, (), With<PendingScene>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    windows: Query<'w, 's, &'static mut Window, With<PrimaryWindow>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

impl CreationDrive<'_, '_> {
    fn preview_ready(&self) -> bool {
        self.visuals.single().is_ok_and(|visual| {
            self.children.iter_descendants(visual).next().is_some()
                && self
                    .children
                    .iter_descendants(visual)
                    .all(|part| !self.pending.contains(part))
        })
    }

    fn window_size(&self) -> Option<Vec2> {
        self.windows.single().ok().map(|window| window.size())
    }
}

pub(super) fn drive(mut drive: CreationDrive) {
    let Progress::Creation(step) = drive.startup.progress else {
        return;
    };
    let next = match step {
        Step::Accept => {
            drive.keys.release(KeyCode::Enter);
            if drive.creation.is_open() {
                drive
                    .creation
                    .request(CreationAction::Press(CreationButton::Confirm));
                drive.startup.progress = Progress::OpenNameEntry;
            }
            return;
        }
        Step::Showcase(index) => {
            drive.keys.release(KeyCode::Enter);
            if !drive.creation.is_open() {
                return;
            }
            match SHOWCASE.get(index) {
                Some(&action) => {
                    drive.creation.request(action);
                    Step::Showcase(index + 1)
                }
                None => Step::Settle {
                    shape: 0,
                    frames_left: SETTLE_FRAMES,
                },
            }
        }
        Step::Settle { shape, frames_left } => {
            if !drive.preview_ready() {
                return;
            }
            if let Some(frames_left) = frames_left.checked_sub(1) {
                Step::Settle { shape, frames_left }
            } else {
                let capture = capture_to(&mut drive.commands, &drive.out_dir.0, SHAPES[shape].1);
                Step::WaitCapture { shape, capture }
            }
        }
        Step::WaitCapture { shape, capture } => {
            if drive.captures.contains(capture) {
                return;
            }
            let next = shape + 1;
            if drive.startup.entry != Entry::CreationOnly {
                drive
                    .creation
                    .request(CreationAction::Press(CreationButton::Confirm));
                drive.startup.progress = Progress::OpenNameEntry;
                return;
            }
            let Some(&(size, _)) = SHAPES.get(next) else {
                drive.exit.write(AppExit::Success);
                return;
            };
            if let Ok(mut window) = drive.windows.single_mut() {
                window.resolution.set(size.x, size.y);
            }
            Step::Resize {
                shape: next,
                frames_left: RESIZE_FRAMES,
            }
        }
        Step::Resize { shape, frames_left } => {
            let wanted = SHAPES[shape].0;
            let reached = drive
                .window_size()
                .is_some_and(|size| (size - wanted).abs().max_element() <= SIZE_TOLERANCE_PX);
            if reached {
                Step::Settle {
                    shape,
                    frames_left: SETTLE_FRAMES,
                }
            } else if let Some(frames_left) = frames_left.checked_sub(1) {
                Step::Resize { shape, frames_left }
            } else {
                let size = drive.window_size();
                fail(
                    &mut drive.exit,
                    format_args!(
                        "The window did not resize to {wanted} for {}; it is {size:?}",
                        SHAPES[shape].1
                    ),
                );
                return;
            }
        }
    };
    drive.startup.progress = Progress::Creation(next);
}
