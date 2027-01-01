//! Desktop capture of every Settings page at normal and compact panel sizes (#1006).
//!
//! Runs from the title screen, so no game world is loaded.
//! Every shot opens Settings with the title button, walks to its page through the
//! menu's own buttons, and backs out again, so no shot depends on the one before it
//! beyond the Keybinds scroll position (see [`SHOTS`]).

use super::{
    OutputDir, SETTLE_FRAMES, capture_to, fail,
    runner::{DriverSystems, track},
    startup,
};
use crate::{
    desktop_automation::{CompactCapture, CompactSize},
    interaction::pointer_click,
    ui::{
        menu_ui::MENU_SELECTED_BORDER,
        settings::{Action, KeybindsPane, Section, SettingsMenu, SettingsPanel},
        title::MenuAction,
    },
};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

/// Compact panel size for the compact captures, not a window size.
const COMPACT_SIZE: CompactSize = CompactSize::new(640.0, Some(704.0));
/// Frames a page may take to open, or the menu to close, before the run fails.
const RESPONSE_FRAMES: u8 = 60;
/// Rounding slack when checking that the focused row is inside the scrolled list.
const ROW_TOLERANCE_PX: f32 = 1.0;
/// Upward moves from the first binding to the last: `Back`, `Restore defaults`, then the row.
const MOVES_TO_LAST_ROW: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Categories,
    Display,
    Gameplay,
    Sound,
    Controls,
    Keybinds,
    KeybindsLastRow,
    ResetConfirm,
}

impl View {
    fn name(self) -> &'static str {
        match self {
            Self::Categories => "settings-categories",
            Self::Display => "settings-display",
            Self::Gameplay => "settings-gameplay",
            Self::Sound => "settings-sound",
            Self::Controls => "settings-controls",
            Self::Keybinds => "settings-keybinds",
            Self::KeybindsLastRow => "settings-keybinds-last-row",
            Self::ResetConfirm => "settings-reset-confirm",
        }
    }

    /// Buttons to activate from the category list, each with the page it opens.
    fn route(self) -> &'static [(Action, Section)] {
        match self {
            Self::Categories => &[],
            Self::Display => &[(Action::OpenDisplay, Section::Display)],
            Self::Gameplay => &[(Action::OpenGameplay, Section::Gameplay)],
            Self::Sound => &[(Action::OpenSound, Section::Sound)],
            Self::Controls => &[(Action::OpenControls, Section::Controls)],
            Self::Keybinds | Self::KeybindsLastRow => &[
                (Action::OpenControls, Section::Controls),
                (Action::Keybinds, Section::Keybinds),
            ],
            Self::ResetConfirm => &[
                (Action::OpenControls, Section::Controls),
                (Action::Keybinds, Section::Keybinds),
                (Action::ResetBindings, Section::ResetConfirm),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shot {
    view: View,
    compact: bool,
}

impl Shot {
    const fn normal(view: View) -> Self {
        Self {
            view,
            compact: false,
        }
    }

    const fn compact(view: View) -> Self {
        Self {
            view,
            compact: true,
        }
    }

    fn name(self) -> String {
        let suffix = if self.compact { "-compact" } else { "" };
        format!("{}{suffix}", self.view.name())
    }
}

/// Keybinds keeps its scroll position between visits,
/// so both shots of its top come before either shot of its last row.
const SHOTS: [Shot; 16] = [
    Shot::normal(View::Categories),
    Shot::normal(View::Display),
    Shot::normal(View::Gameplay),
    Shot::normal(View::Sound),
    Shot::normal(View::Controls),
    Shot::normal(View::Keybinds),
    Shot::compact(View::Categories),
    Shot::compact(View::Display),
    Shot::compact(View::Gameplay),
    Shot::compact(View::Sound),
    Shot::compact(View::Controls),
    Shot::compact(View::Keybinds),
    Shot::compact(View::KeybindsLastRow),
    Shot::normal(View::KeybindsLastRow),
    Shot::normal(View::ResetConfirm),
    Shot::compact(View::ResetConfirm),
];

/// Progress through [`SHOTS`]; the first field is always the shot index.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Open(usize),
    /// Wait for the page `depth` buttons into the route, then activate the next button.
    Walk {
        shot: usize,
        depth: usize,
        frames_left: u8,
    },
    /// Move the selection up, one press per frame, until it reaches the last binding.
    FocusLastRow {
        shot: usize,
        moves_left: u8,
    },
    Settle(usize, CompactCapture),
    WaitCapture(usize, Entity),
    Close {
        shot: usize,
        frames_left: u8,
    },
}

/// The Settings suite's own progress.
#[derive(Resource, Debug)]
pub(super) struct Progress(Step);

/// Drives Settings from the title screen once startup hands it over.
pub(super) fn install(app: &mut App) {
    track(app, Progress(Step::Open(0)));
    app.add_systems(
        PreUpdate,
        drive
            .in_set(DriverSystems::TitleInput)
            .after(startup::drive_title)
            .run_if(startup::title_handed_off),
    );
}

#[derive(SystemParam)]
struct Drive<'w, 's> {
    step: ResMut<'w, Progress>,
    out: Res<'w, OutputDir>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    settings: Res<'w, SettingsMenu>,
    title_buttons: Query<'w, 's, (Entity, &'static MenuAction)>,
    panel: Single<'w, 's, (&'static mut Node, &'static ComputedNode), With<SettingsPanel>>,
    keybinds_pane: Query<
        'w,
        's,
        (&'static ComputedNode, &'static UiGlobalTransform),
        (With<KeybindsPane>, Without<SettingsPanel>),
    >,
    sections: Query<
        'w,
        's,
        (
            &'static Section,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    buttons: Query<
        'w,
        's,
        (
            Entity,
            &'static Action,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static BorderColor,
        ),
    >,
    captures: Query<'w, 's, (), With<Screenshot>>,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut drive: Drive) {
    let step = drive.step.0;
    drive.keys.reset_all();
    let next = match step {
        Step::Open(shot) => Ok(open(&mut drive, shot)),
        Step::Walk {
            shot,
            depth,
            frames_left,
        } => walk(&mut drive, shot, depth, frames_left),
        Step::FocusLastRow { shot, moves_left } => Ok(focus_last_row(&mut drive, shot, moves_left)),
        Step::Settle(shot, gate) => settle(&mut drive, shot, gate),
        Step::WaitCapture(_, capture) if drive.captures.contains(capture) => Ok(step),
        Step::WaitCapture(shot, _) if shot + 1 == SHOTS.len() => {
            println!("SETTINGS CAPTURE PASS");
            drive.exit.write(AppExit::Success);
            return;
        }
        Step::WaitCapture(shot, _) => Ok(Step::Close {
            shot,
            frames_left: RESPONSE_FRAMES,
        }),
        Step::Close { shot, frames_left } => close(&mut drive, shot, frames_left),
    };
    match next {
        Ok(next) => drive.step.0 = next,
        Err(error) => fail(&mut drive.exit, error),
    }
}

/// Size the panel, then open Settings with the title screen's own button.
fn open(drive: &mut Drive, shot: usize) -> Step {
    let (node, _) = &mut *drive.panel;
    if SHOTS[shot].compact {
        CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES).resize_node(node);
    } else {
        node.width = percent(100);
        node.height = percent(100);
    }
    let (button, _) = drive
        .title_buttons
        .iter()
        .find(|(_, action)| **action == MenuAction::Settings)
        .expect("the title screen has a Settings button");
    drive.commands.trigger(pointer_click(button));
    Step::Walk {
        shot,
        depth: 0,
        frames_left: RESPONSE_FRAMES,
    }
}

fn walk(drive: &mut Drive, shot: usize, depth: usize, frames_left: u8) -> Result<Step, String> {
    let view = SHOTS[shot].view;
    let route = view.route();
    let expected = depth
        .checked_sub(1)
        .map_or(Section::Categories, |opened| route[opened].1);
    if !page_is_laid_out(drive, expected) {
        let frames_left = frames_left
            .checked_sub(1)
            .ok_or_else(|| format!("{}: the {expected:?} page did not open", SHOTS[shot].name()))?;
        return Ok(Step::Walk {
            shot,
            depth,
            frames_left,
        });
    }
    if let Some(&(action, _)) = route.get(depth) {
        activate(drive, action)
            .ok_or_else(|| format!("{}: no {action:?} button is shown", SHOTS[shot].name()))?;
        return Ok(Step::Walk {
            shot,
            depth: depth + 1,
            frames_left: RESPONSE_FRAMES,
        });
    }
    Ok(if view == View::KeybindsLastRow {
        Step::FocusLastRow {
            shot,
            moves_left: MOVES_TO_LAST_ROW,
        }
    } else {
        settle_step(shot)
    })
}

/// A page opens on its first binding, and moving up from there wraps to the footer.
fn focus_last_row(drive: &mut Drive, shot: usize, moves_left: u8) -> Step {
    let Some(moves_left) = moves_left.checked_sub(1) else {
        return settle_step(shot);
    };
    drive.keys.press(KeyCode::ArrowUp);
    Step::FocusLastRow { shot, moves_left }
}

fn settle_step(shot: usize) -> Step {
    Step::Settle(shot, CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES))
}

/// Count down the shared settle gate; only compact shots assert its size.
fn settle(drive: &mut Drive, shot: usize, mut gate: CompactCapture) -> Result<Step, String> {
    if !gate.tick_settle() {
        return Ok(Step::Settle(shot, gate));
    }
    let name = SHOTS[shot].name();
    if SHOTS[shot].compact {
        gate.assert_layout(drive.panel.1, &format!("{name}: the Settings panel"));
    }
    if SHOTS[shot].view == View::KeybindsLastRow && !last_row_is_focused_in_view(drive) {
        return Err(format!("{name}: the last row is not focused and in view"));
    }
    let capture = capture_to(&mut drive.commands, &drive.out.0, &format!("{name}.png"));
    Ok(Step::WaitCapture(shot, capture))
}

/// Back out one page per frame until the menu closes.
fn close(drive: &mut Drive, shot: usize, frames_left: u8) -> Result<Step, String> {
    if !drive.settings.is_open() {
        return Ok(Step::Open(shot + 1));
    }
    let frames_left = frames_left
        .checked_sub(1)
        .ok_or_else(|| format!("{}: Settings did not close", SHOTS[shot].name()))?;
    // The confirmation prompt has no Back button: Cancel returns to the
    // list first, and the next frames back out of it.
    if activate(drive, Action::Back).is_none() {
        activate(drive, Action::CancelResetBindings)
            .ok_or_else(|| format!("{}: no Back button is shown", SHOTS[shot].name()))?;
    }
    Ok(Step::Close { shot, frames_left })
}

/// Whether `page` is the one page on screen, judged by layout rather than menu state.
fn page_is_laid_out(drive: &Drive, page: Section) -> bool {
    let mut shown = drive
        .sections
        .iter()
        .filter(|(_, layout, _, visible)| visible.get() && !layout.is_empty())
        .map(|(section, ..)| *section);
    shown.next() == Some(page) && shown.next().is_none()
}

/// Click the laid-out button for `action`; hidden pages repeat `Back` at zero size.
fn activate(drive: &mut Drive, action: Action) -> Option<()> {
    let (button, ..) = drive
        .buttons
        .iter()
        .find(|(_, candidate, layout, ..)| **candidate == action && !layout.is_empty())?;
    drive.commands.trigger(pointer_click(button));
    Some(())
}

/// The last binding must be highlighted and scrolled inside the list,
/// with both footer buttons still inside the page below it.
fn last_row_is_focused_in_view(drive: &Drive) -> bool {
    let vertical_span = |layout: &ComputedNode, transform: &UiGlobalTransform| {
        let half_height = layout.size().y * 0.5;
        (
            transform.translation.y - half_height,
            transform.translation.y + half_height,
        )
    };
    let is_inside = |inner: (f32, f32), outer: (f32, f32)| {
        inner.0 >= outer.0 - ROW_TOLERANCE_PX && inner.1 <= outer.1 + ROW_TOLERANCE_PX
    };
    let Some((_, page, page_transform, _)) = drive
        .sections
        .iter()
        .find(|(section, ..)| **section == Section::Keybinds)
    else {
        return false;
    };
    let page = vertical_span(page, page_transform);
    let Ok((list, list_transform)) = drive.keybinds_pane.single() else {
        return false;
    };
    let list = vertical_span(list, list_transform);
    let shown = || {
        drive
            .buttons
            .iter()
            .filter(|(_, _, layout, ..)| !layout.is_empty())
    };
    let row_is_focused = shown().any(|(_, action, layout, transform, border)| {
        matches!(action, Action::Rebind(..))
            && *border == BorderColor::all(MENU_SELECTED_BORDER)
            && is_inside(vertical_span(layout, transform), list)
    });
    let footer_is_shown = [Action::ResetBindings, Action::Back]
        .into_iter()
        .all(|footer| {
            shown().any(|(_, action, layout, transform, _)| {
                *action == footer && is_inside(vertical_span(layout, transform), page)
            })
        });
    row_is_focused && footer_is_shown
}
