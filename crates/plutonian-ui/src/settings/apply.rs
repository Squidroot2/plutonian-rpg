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
    window::{MonitorSelection, OnMonitor, PrimaryWindow, WindowMode, WindowPosition},
};
use plutonian_game::quest::{AutoTrackNewQuests, QuestJournal};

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
pub(super) struct PendingResize {
    target: UVec2,
    remaining_secs: f32,
}

/// Size the window while it is windowed, whenever the target changes
/// or windowed mode is entered.
/// Between those it leaves the window alone, so the player can drag its edges.
/// A window that is not resizable keeps the fixed size it was created with.
pub(super) fn apply_window_size(
    preference: Res<WindowSizePreference>,
    time: Res<Time<Real>>,
    mut windows: Query<(&mut Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Monitors,
    mut pending: Local<Option<PendingResize>>,
) {
    let Ok((mut window, on_monitor)) = windows.single_mut() else {
        return;
    };
    if window.mode != WindowMode::Windowed || !window.resizable {
        *pending = None;
        return;
    }
    let target = effective_size(preference.0, monitors.bounds(&window, on_monitor));
    if pending
        .as_ref()
        .is_none_or(|resize| resize.target != target)
    {
        *pending = Some(PendingResize {
            target,
            remaining_secs: RESIZE_SETTLE_SECS,
        });
    }
    let Some(resize) = pending.as_mut() else {
        return;
    };
    if resize.remaining_secs <= 0.0 {
        return;
    }
    resize.remaining_secs -= time.delta_secs();
    let size = resize.target.as_vec2();
    if window.resolution.size().abs_diff_eq(size, 1.0) {
        return;
    }
    window.resolution.set(size.x, size.y);
    // A window that grows where it stands can extend past the screen.
    window.position = WindowPosition::Centered(MonitorSelection::Current);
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
