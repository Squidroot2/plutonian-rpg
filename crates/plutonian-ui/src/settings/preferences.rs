use super::settings::{
    FULLSCREEN_MODE, FpsPosition, TutorialsEnabled, VsyncEnabled, WindowSizePreference,
    ssao_supported,
};
use super::window_size::{Monitors, next_size};
use bevy::window::{OnMonitor, PrimaryWindow};
use bevy::{
    ecs::system::SystemParam, pbr::ScreenSpaceAmbientOcclusion, prelude::*, window::WindowMode,
};
use plutonian_game::{
    camera::{
        AntiAliasingPreference, BloomPreference, FollowCamera, SsaoPreference, SsaoSupport,
        resolve_anti_aliasing,
    },
    config::ConfigFile,
    quest::AutoTrackNewQuests,
    world::DirectionalShadowPreference,
};

/// The discrete preference edits accepted by Settings activation.
#[derive(Clone, Copy)]
pub(super) enum PreferenceAction {
    ToggleDisplay,
    CycleWindowSize,
    ToggleVsync,
    CycleAntiAliasing,
    CycleBloom,
    CycleDirectionalShadows,
    ToggleSsao,
    CycleFps,
    ToggleAutoTrack,
    ToggleTutorials,
}

/// Resources and capabilities used only when a discrete preference is edited.
#[derive(SystemParam)]
pub(super) struct PreferenceEdits<'w, 's> {
    config: Res<'w, ConfigFile>,
    fps: ResMut<'w, FpsPosition>,
    windows: Query<'w, 's, (&'static mut Window, Option<&'static OnMonitor>), With<PrimaryWindow>>,
    monitors: Monitors<'w, 's>,
    window_size: ResMut<'w, WindowSizePreference>,
    vsync: ResMut<'w, VsyncEnabled>,
    anti_aliasing: ResMut<'w, AntiAliasingPreference>,
    bloom: ResMut<'w, BloomPreference>,
    directional_shadows: ResMut<'w, DirectionalShadowPreference>,
    ssao: ResMut<'w, SsaoPreference>,
    ssao_support: Option<Res<'w, SsaoSupport>>,
    ssao_cameras: Query<'w, 's, Has<ScreenSpaceAmbientOcclusion>, With<FollowCamera>>,
    auto_track: ResMut<'w, AutoTrackNewQuests>,
    tutorials: ResMut<'w, TutorialsEnabled>,
}

impl PreferenceEdits<'_, '_> {
    pub(super) fn config(&self) -> &ConfigFile {
        &self.config
    }

    pub(super) fn apply(&mut self, action: PreferenceAction) {
        match action {
            PreferenceAction::ToggleDisplay => {
                if let Ok((mut window, _)) = self.windows.single_mut() {
                    window.mode = if window.mode == WindowMode::Windowed {
                        FULLSCREEN_MODE
                    } else {
                        WindowMode::Windowed
                    };
                }
            }
            PreferenceAction::CycleWindowSize => {
                // The row is inactive in fullscreen.
                if let Ok((window, on_monitor)) = self.windows.single()
                    && window.mode == WindowMode::Windowed
                    && let Some(next) =
                        next_size(self.window_size.0, self.monitors.bounds(window, on_monitor))
                {
                    self.window_size.0 = next;
                    self.config.save_window_size(next);
                }
            }
            PreferenceAction::ToggleVsync => {
                self.vsync.0 = !self.vsync.0;
                self.config.save_vsync(self.vsync.0);
            }
            PreferenceAction::CycleAntiAliasing => {
                let ssao_active = self.ssao_cameras.iter().any(|has_ssao| has_ssao);
                let resolved = resolve_anti_aliasing(self.anti_aliasing.0, ssao_active);
                let next = resolved.effective.next(!ssao_active);
                self.anti_aliasing.0 = next;
                self.config.save_anti_aliasing(next);
            }
            PreferenceAction::CycleBloom => {
                let next = self.bloom.0.next();
                self.bloom.0 = next;
                self.config.save_bloom(next);
            }
            PreferenceAction::CycleDirectionalShadows => {
                let next = self.directional_shadows.0.next();
                self.directional_shadows.0 = next;
                self.config.save_directional_shadows(next);
            }
            PreferenceAction::ToggleSsao if ssao_supported(self.ssao_support.as_deref()) => {
                self.ssao.0 = !self.ssao.0;
                self.config.save_ssao(self.ssao.0);
            }
            PreferenceAction::ToggleSsao => {}
            PreferenceAction::CycleFps => {
                *self.fps = self.fps.next();
            }
            PreferenceAction::ToggleAutoTrack => {
                self.auto_track.0 = !self.auto_track.0;
                self.config.save_auto_track_new_quests(self.auto_track.0);
            }
            PreferenceAction::ToggleTutorials => {
                self.tutorials.0 = !self.tutorials.0;
                self.config.save_tutorials(self.tutorials.0);
            }
        }
    }
}
