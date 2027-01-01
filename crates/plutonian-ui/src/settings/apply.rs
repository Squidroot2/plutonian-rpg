//! Mirrors preferences onto live targets.
//!
//! These systems never touch the configuration file:
//! startup values and session-only overrides reach play without being saved.
use super::settings::{
    MasterVolume, TutorialsEnabled, VsyncEnabled, WindowSizePreference, vsync_present_mode,
};
use super::window_size::{Monitors, effective_size};
use crate::tutorial::TutorialTips;
use bevy::{
    audio::{GlobalVolume, Volume},
    prelude::*,
    window::{
        MonitorSelection, OnMonitor, PrimaryWindow, RawHandleWrapper, WindowMode, WindowPosition,
        WindowResizeConstraints,
    },
};
use plutonian_game::quest::{AutoTrackNewQuests, QuestJournal};
use raw_window_handle::RawDisplayHandle;

pub(super) fn apply_master_volume(volume: Res<MasterVolume>, mut global: ResMut<GlobalVolume>) {
    if volume.is_changed() {
        global.volume = Volume::Linear(volume.0);
    }
}

pub(super) fn apply_vsync(
    vsync: Res<VsyncEnabled>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if vsync.is_changed()
        && let Ok(mut window) = windows.single_mut()
    {
        window.present_mode = vsync_present_mode(vsync.0);
    }
}

/// How long a new windowed size is reasserted.
/// Leaving fullscreen is asynchronous: a size requested before it completes
/// is dropped, and the window returns with its old size.
const RESIZE_SETTLE_SECS: f32 = 0.5;

/// The size last sent to the window, and how long it is still reasserted.
struct PendingResize {
    target: UVec2,
    remaining_secs: f32,
    /// Whether the window's size limits may hold it to the target.
    limits_allowed: bool,
}

/// Tracks resizes of the primary window across frames.
#[derive(Default)]
pub(super) struct WindowSizing {
    pending: Option<PendingResize>,
    /// Whether the window has outlived the settling time of its launch size,
    /// or left windowed mode, and so is already on screen.
    shown: bool,
}

impl WindowSizing {
    fn leave_windowed(&mut self) {
        self.pending = None;
        self.shown = true;
    }

    /// Advance the settling time, restarting it when the target changes.
    /// Returns the resize still to be reasserted, or `None` once it has settled.
    fn advance(&mut self, target: UVec2, delta_secs: f32) -> Option<&PendingResize> {
        if self
            .pending
            .as_ref()
            .is_none_or(|resize| resize.target != target)
        {
            self.pending = Some(PendingResize {
                target,
                remaining_secs: RESIZE_SETTLE_SECS,
                limits_allowed: self.shown,
            });
        }
        let resize = self.pending.as_mut()?;
        if resize.remaining_secs <= 0.0 {
            self.shown = true;
            return None;
        }
        resize.remaining_secs -= delta_secs;
        Some(resize)
    }
}

/// Size the window while it is windowed, whenever the target changes
/// or windowed mode is entered.
/// Between those it leaves the window alone, so the player can drag its edges.
/// A window that is not resizable keeps the fixed size it was created with.
///
/// On Wayland the compositor owns the window's size.
/// Hyprland reports every window as tiled, even a floating one,
/// so winit drops the requested size.
/// It does fit a floating window to the window's own size limits,
/// so on Wayland those limits hold the target while it settles.
/// A tiled window ignores them.
/// They stay open at launch:
/// compositors float a window that first appears with a fixed size.
pub(super) fn apply_window_size(
    preference: Res<WindowSizePreference>,
    time: Res<Time<Real>>,
    mut windows: Query<
        (&mut Window, Option<&OnMonitor>, Option<&RawHandleWrapper>),
        With<PrimaryWindow>,
    >,
    monitors: Monitors,
    mut sizing: Local<WindowSizing>,
) {
    let Ok((mut window, on_monitor, handle)) = windows.single_mut() else {
        return;
    };
    if !window.resizable {
        return;
    }
    if window.mode != WindowMode::Windowed {
        sizing.leave_windowed();
        set_size_limits(&mut window, None);
        return;
    }
    let target = effective_size(preference.0, monitors.bounds(&window, on_monitor));
    let resize = sizing.advance(target, time.delta_secs());
    let on_wayland = handle
        .is_some_and(|handle| matches!(handle.get_display_handle(), RawDisplayHandle::Wayland(_)));
    let held = resize.filter(|resize| on_wayland && resize.limits_allowed);
    set_size_limits(&mut window, held.map(|resize| resize.target.as_vec2()));
    let Some(resize) = resize else {
        return;
    };
    let size = resize.target.as_vec2();
    if window.resolution.size().abs_diff_eq(size, 1.0) {
        return;
    }
    window.resolution.set(size.x, size.y);
    // A window that grows where it stands can extend past the screen.
    window.position = WindowPosition::Centered(MonitorSelection::Current);
}

/// Hold the window to one size, or let it take any size.
fn set_size_limits(window: &mut Mut<Window>, held: Option<Vec2>) {
    let limits = held.map_or_else(WindowResizeConstraints::default, |size| {
        WindowResizeConstraints {
            min_width: size.x,
            min_height: size.y,
            max_width: size.x,
            max_height: size.y,
        }
    });
    if window.resize_constraints != limits {
        window.resize_constraints = limits;
    }
}

/// Mirror the preference onto the live journal. Setting it never
/// rewrites the current tracked list; only future activations read it.
/// The mutable journal access happens only when the journal's value
/// actually differs, so idle frames and unrelated settings activations
/// leave the journal's change tick untouched.
pub(super) fn apply_auto_track(
    auto_track: Res<AutoTrackNewQuests>,
    mut journal: Option<ResMut<QuestJournal>>,
) {
    if !auto_track.is_changed() {
        return;
    }
    let differs = journal
        .as_deref()
        .is_some_and(|journal| journal.auto_track_enabled() != auto_track.0);
    if differs && let Some(journal) = journal.as_deref_mut() {
        journal.set_auto_track_enabled(auto_track.0);
    }
}

/// Mirror the preference onto the live tutorial tip manager. Turning it
/// off clears active and waiting tips at once; turning it back on leaves
/// cleared history empty so only currently relevant requests appear.
/// Mutable access happens only when the manager's value actually differs,
/// so idle frames and unrelated settings activations leave `TutorialTips`
/// untouched.
pub(super) fn apply_tutorials(
    tutorials: Res<TutorialsEnabled>,
    mut tips: Option<ResMut<TutorialTips>>,
) {
    if !tutorials.is_changed() {
        return;
    }
    let differs = tips
        .as_deref()
        .is_some_and(|tips| tips.is_enabled() != tutorials.0);
    if differs && let Some(tips) = tips.as_deref_mut() {
        tips.set_enabled(tutorials.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Limits on a window that is not yet on screen make tiling compositors
    /// float it, and limits that never lift stop the player resizing it.
    #[test]
    fn size_limits_hold_only_while_a_resize_after_launch_settles() {
        let launch = UVec2::new(1280, 720);
        let chosen = UVec2::new(1600, 900);
        let holds = |sizing: &mut WindowSizing, target| {
            sizing
                .advance(target, RESIZE_SETTLE_SECS)
                .map(|resize| resize.limits_allowed)
        };

        let mut windowed = WindowSizing::default();
        assert_eq!(holds(&mut windowed, launch), Some(false));
        assert_eq!(holds(&mut windowed, launch), None);
        assert_eq!(holds(&mut windowed, chosen), Some(true));
        assert_eq!(holds(&mut windowed, chosen), None);

        let mut fullscreen = WindowSizing::default();
        fullscreen.leave_windowed();
        assert_eq!(holds(&mut fullscreen, launch), Some(true));
    }
}
