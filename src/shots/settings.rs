//! Desktop capture of every Settings page at normal and compact panel sizes (#1006).
//!
//! Runs from the title screen, so no game world is loaded.
//! Every shot opens Settings with the title button, walks to its page through the
//! menu's own buttons, and backs out again, so no shot depends on the one before it
//! beyond the Keybinds scroll position (see [`SHOTS`]).

use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, fail};
use crate::{
    interaction::pointer_click,
    smoke::compact_capture::{CompactCapture, CompactSize},
    ui::{
        menu_ui::MENU_SELECTED_BORDER,
        settings::{Action, Section, SettingsMenu, SettingsPanel},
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Categories,
    Display,
    Gameplay,
    Sound,
    Controls,
    Keybinds,
    KeybindsLastRow,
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
const SHOTS: [Shot; 14] = [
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
];

/// Progress through [`SHOTS`]; the first field is always the shot index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    Open(usize),
    /// Wait for the page `depth` buttons into the route, then activate the next button.
    Walk {
        shot: usize,
        depth: usize,
        frames_left: u8,
    },
    Settle(usize, CompactCapture),
    WaitCapture(usize, Entity),
    Close {
        shot: usize,
        frames_left: u8,
    },
}

#[derive(SystemParam)]
pub(super) struct Drive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    out: Res<'w, OutputDir>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    settings: Res<'w, SettingsMenu>,
    title_buttons: Query<'w, 's, (Entity, &'static MenuAction)>,
    panel: Single<'w, 's, (&'static mut Node, &'static ComputedNode), With<SettingsPanel>>,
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

pub(super) fn drive(mut drive: Drive) {
    let ShotStep::Settings(step) = *drive.step else {
        return;
    };
    drive.keys.reset_all();
    let next = match step {
        Step::Open(shot) => Ok(open(&mut drive, shot)),
        Step::Walk {
            shot,
            depth,
            frames_left,
        } => walk(&mut drive, shot, depth, frames_left),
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
        Ok(next) => *drive.step = ShotStep::Settings(next),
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
    if view == View::KeybindsLastRow {
        // A page opens on its first row, and moving up from there wraps to the last.
        drive.keys.press(KeyCode::ArrowUp);
    }
    Ok(Step::Settle(
        shot,
        CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES),
    ))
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
    activate(drive, Action::Back)
        .ok_or_else(|| format!("{}: no Back button is shown", SHOTS[shot].name()))?;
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

/// `Back` ends the Keybinds list, so it must be highlighted and scrolled inside the pane.
fn last_row_is_focused_in_view(drive: &Drive) -> bool {
    let vertical_span = |layout: &ComputedNode, transform: &UiGlobalTransform| {
        let half_height = layout.size().y * 0.5;
        (
            transform.translation.y - half_height,
            transform.translation.y + half_height,
        )
    };
    let Some((_, pane, pane_transform, _)) = drive
        .sections
        .iter()
        .find(|(section, ..)| **section == Section::Keybinds)
    else {
        return false;
    };
    let (pane_top, pane_bottom) = vertical_span(pane, pane_transform);
    drive
        .buttons
        .iter()
        .filter(|(_, action, layout, ..)| **action == Action::Back && !layout.is_empty())
        .any(|(_, _, layout, transform, border)| {
            let (top, bottom) = vertical_span(layout, transform);
            *border == BorderColor::all(MENU_SELECTED_BORDER)
                && top >= pane_top - ROW_TOLERANCE_PX
                && bottom <= pane_bottom + ROW_TOLERANCE_PX
        })
}
