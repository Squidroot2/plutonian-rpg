//! Mirrors preferences onto live targets.
//!
//! These systems never touch the configuration file:
//! startup values and session-only overrides reach play without being saved.
use super::settings::{MasterVolume, TutorialsEnabled, VsyncEnabled, vsync_present_mode};
use crate::tutorial::TutorialTips;
use bevy::{
    audio::{GlobalVolume, Volume},
    prelude::*,
    window::PrimaryWindow,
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
