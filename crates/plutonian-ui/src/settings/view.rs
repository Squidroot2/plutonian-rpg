//! Presents Settings state on the spawned widgets.
//!
//! Systems here mutate widgets only.
//! Slider rows are presented by `slider`.
use super::{
    session::SettingsMenu,
    settings::{
        Action, ActionLabel, AntiAliasingNotice, CaptureNotice, CapturePrompt, FpsPosition,
        Section, SelectionTarget, SettingsPanel, SettingsSelection, SettingsTitle,
        SilentMusicNotice, SsaoNotice, TutorialsEnabled, VsyncEnabled, WindowSizePreference,
        ssao_supported,
    },
    slider::{Slider, SliderTrack},
    window_size::{Monitors, effective_size, next_size},
};
use crate::menu_ui::{self, set_display};
use bevy::{
    pbr::ScreenSpaceAmbientOcclusion,
    picking::hover::PickingInteraction,
    prelude::*,
    window::{OnMonitor, PrimaryWindow, WindowMode},
};
use plutonian_game::{
    audio_mix::{AudioCategory, CategorizedPlayback},
    camera::{
        AntiAliasingPreference, BloomPreference, FollowCamera, SsaoPreference, SsaoSupport,
        resolve_anti_aliasing,
    },
    controls::{KeybindSlot, Keybinds},
    quest::AutoTrackNewQuests,
    world::DirectionalShadowPreference,
};

const INACTIVE_LABEL: Color = Color::srgb(0.42, 0.48, 0.54);

/// The window state `refresh_labels` reads.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct LabelWindow<'w, 's> {
    windows: Query<'w, 's, (Ref<'static, Window>, Option<&'static OnMonitor>), With<PrimaryWindow>>,
    monitors: Monitors<'w, 's>,
    size: Res<'w, WindowSizePreference>,
}

/// The rendering preferences `refresh_labels` reads, grouped so the
/// label system stays within Bevy's parameter limit.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct LabelRenderingPreferences<'w> {
    anti_aliasing: Res<'w, AntiAliasingPreference>,
    bloom: Res<'w, BloomPreference>,
    directional_shadows: Res<'w, DirectionalShadowPreference>,
    ssao: Res<'w, SsaoPreference>,
    ssao_support: Option<Res<'w, SsaoSupport>>,
}

pub(super) fn refresh_panel(
    settings: Res<SettingsMenu>,
    mut panel: Query<&mut Visibility, With<SettingsPanel>>,
    mut title: Query<
        &mut Text,
        (
            With<SettingsTitle>,
            Without<CapturePrompt>,
            Without<CaptureNotice>,
        ),
    >,
    mut sections: Query<(&Section, &mut Node)>,
    mut prompt: Query<
        &mut Text,
        (
            With<CapturePrompt>,
            Without<SettingsTitle>,
            Without<CaptureNotice>,
        ),
    >,
    mut notice: Query<
        &mut Text,
        (
            With<CaptureNotice>,
            Without<SettingsTitle>,
            Without<CapturePrompt>,
        ),
    >,
) {
    if !settings.is_changed() {
        return;
    }
    if let Ok(mut visibility) = panel.single_mut() {
        visibility.set_if_neq(if settings.is_open() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let visible = settings.visible_section();
    if let Ok(mut text) = title.single_mut() {
        if let Some(visible) = visible {
            text.set_if_neq(Text::new(visible.title()));
        }
    }
    for (section, mut node) in &mut sections {
        set_display(&mut node, Some(*section) == visible);
    }
    if let Some((control, _)) = settings.rebind_capture()
        && let Ok(mut text) = prompt.single_mut()
    {
        let input = if control.accepts_mouse() {
            "a key or mouse button"
        } else {
            "a key"
        };
        text.set_if_neq(Text::new(format!("Press {input} for {}.", control.label())));
    }
    if let Ok(mut text) = notice.single_mut() {
        text.set_if_neq(Text::new(settings.capture_notice().unwrap_or_default()));
    }
}

pub(super) fn refresh_labels(
    settings: Res<SettingsMenu>,
    bindings: Res<Keybinds>,
    fps: Res<FpsPosition>,
    vsync: Res<VsyncEnabled>,
    rendering: LabelRenderingPreferences,
    ssao_cameras: Query<Has<ScreenSpaceAmbientOcclusion>, With<FollowCamera>>,
    auto_track: Res<AutoTrackNewQuests>,
    tutorials: Res<TutorialsEnabled>,
    display: LabelWindow,
    mut labels: Query<
        (&ActionLabel, &mut Text, &mut TextColor),
        (Without<AntiAliasingNotice>, Without<SsaoNotice>),
    >,
    mut aa_notice: Query<(&mut Node, &mut Text), (With<AntiAliasingNotice>, Without<SsaoNotice>)>,
    mut ssao_notice: Query<(&mut Node, &mut Text), (With<SsaoNotice>, Without<AntiAliasingNotice>)>,
    mut last_ssao_active: Local<Option<bool>>,
) {
    let window = display.windows.single().ok();
    let windowed = window
        .as_ref()
        .is_some_and(|(window, _)| window.mode == WindowMode::Windowed);
    let ssao_active = ssao_cameras.iter().any(|has_ssao| has_ssao);
    let ssao_changed = *last_ssao_active != Some(ssao_active);
    let supported = ssao_supported(rendering.ssao_support.as_deref());
    let support_changed = rendering
        .ssao_support
        .as_ref()
        .is_some_and(|support| support.is_changed());
    if settings.is_open()
        && (settings.is_changed()
            || bindings.is_changed()
            || fps.is_changed()
            || vsync.is_changed()
            || rendering.anti_aliasing.is_changed()
            || rendering.bloom.is_changed()
            || rendering.directional_shadows.is_changed()
            || ssao_changed
            || rendering.ssao.is_changed()
            || support_changed
            || auto_track.is_changed()
            || tutorials.is_changed()
            || display.size.is_changed()
            || window
                .as_ref()
                .is_some_and(|(window, _)| window.is_changed()))
    {
        *last_ssao_active = Some(ssao_active);
        let resolved = resolve_anti_aliasing(rendering.anti_aliasing.0, ssao_active);
        for (label, mut text, mut color) in &mut labels {
            let title = match label.0 {
                Action::OpenDisplay => "Display".into(),
                Action::OpenGameplay => "Gameplay".into(),
                Action::OpenSound => "Sound".into(),
                Action::OpenControls => "Controls".into(),
                Action::ToggleDisplay if windowed => "Display mode: Windowed".into(),
                Action::ToggleDisplay => "Display mode: Fullscreen".into(),
                Action::CycleWindowSize => {
                    let (title, choosable) = match window.as_ref() {
                        Some((window, on_monitor)) if windowed => {
                            let bounds = display.monitors.bounds(window, *on_monitor);
                            let size = effective_size(display.size.0, bounds);
                            (
                                format!("Window size: {}×{}", size.x, size.y),
                                next_size(display.size.0, bounds).is_some(),
                            )
                        }
                        _ => ("Window size: Desktop resolution (fullscreen)".into(), false),
                    };
                    color.set_if_neq(if choosable {
                        crate::text_style(16.0).1
                    } else {
                        TextColor(INACTIVE_LABEL)
                    });
                    title
                }
                Action::ToggleVsync => {
                    format!("VSync: {}", if vsync.0 { "On" } else { "Off" })
                }
                Action::CycleAntiAliasing if resolved.ssao_fallback => {
                    format!(
                        "Anti-aliasing: {} (SSAO fallback)",
                        resolved.effective.label()
                    )
                }
                Action::CycleAntiAliasing => {
                    format!("Anti-aliasing: {}", resolved.effective.label())
                }
                Action::CycleBloom => format!("Bloom: {}", rendering.bloom.0.label()),
                Action::CycleDirectionalShadows => format!(
                    "Directional shadows: {}",
                    rendering.directional_shadows.0.label()
                ),
                Action::ToggleSsao => {
                    let state = if !supported {
                        "Unavailable"
                    } else if rendering.ssao.0 {
                        "On"
                    } else {
                        "Off"
                    };
                    format!("Screen-space ambient occlusion (SSAO): {state}")
                }
                Action::CycleFps => format!("FPS counter: {}", fps.label()),
                Action::ToggleAutoTrack => format!(
                    "Auto-track new quests: {}",
                    if auto_track.0 { "On" } else { "Off" }
                ),
                Action::ToggleTutorials => {
                    format!("Tutorials: {}", if tutorials.0 { "On" } else { "Off" })
                }
                Action::Keybinds => "Keybinds".into(),
                Action::Rebind(control, KeybindSlot::Primary) => bindings
                    .get(control)
                    .map(|binding| binding.label())
                    .unwrap_or_else(|| "None".into()),
                Action::Rebind(control, KeybindSlot::Secondary) => bindings
                    .get_secondary(control)
                    .map(|binding| binding.label())
                    .unwrap_or_else(|| "None".into()),
                Action::ResetBindings | Action::ConfirmResetBindings => "Restore defaults".into(),
                Action::CancelResetBindings => "Cancel".into(),
                Action::Back => "Back (Esc)".into(),
            };
            text.set_if_neq(Text::new(title));
        }
        for (mut node, mut text) in &mut aa_notice {
            set_display(&mut node, resolved.ssao_fallback);
            if resolved.ssao_fallback {
                text.set_if_neq(Text::new(
                    "MSAA 4× is unavailable while SSAO is active; using SMAA until SSAO turns off or you select another mode.",
                ));
            }
        }
        for (mut node, mut text) in &mut ssao_notice {
            set_display(&mut node, !supported);
            if !supported {
                text.set_if_neq(Text::new(
                    "SSAO is unavailable on this GPU, so it stays off. It needs storage-texture support this device does not provide.",
                ));
            }
        }
    }
}

pub(super) fn refresh_button_colors(
    mut buttons: Query<
        (&PickingInteraction, &mut BackgroundColor),
        (With<Action>, Changed<PickingInteraction>),
    >,
) {
    for (interaction, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(match interaction {
            PickingInteraction::None => Color::srgb(0.05, 0.13, 0.17),
            PickingInteraction::Hovered => Color::srgb(0.09, 0.22, 0.28),
            PickingInteraction::Pressed => Color::srgb(0.13, 0.30, 0.38),
        }));
    }
}

/// Show the saved-for-later explanation only while no Music sound exists.
/// Idle while Settings is closed, so play pays nothing for it.
pub(super) fn refresh_music_notice(
    settings: Res<SettingsMenu>,
    sounds: Query<&CategorizedPlayback>,
    mut notices: Query<&mut Node, With<SilentMusicNotice>>,
) {
    if !settings.is_open() {
        return;
    }
    let silent = !sounds
        .iter()
        .any(|sound| sound.category == AudioCategory::Music);
    for mut node in &mut notices {
        set_display(&mut node, silent);
    }
}

pub(super) fn style_selected_target(
    selection: Res<SettingsSelection>,
    mut actions: Query<(&Action, &mut BorderColor), Without<SliderTrack>>,
    mut tracks: Query<(&Slider, &mut BorderColor), With<SliderTrack>>,
) {
    for (action, mut border) in &mut actions {
        border.set_if_neq(BorderColor::all(
            if selection.0 == SelectionTarget::Action(*action) {
                menu_ui::MENU_SELECTED_BORDER
            } else {
                menu_ui::MENU_IDLE_BORDER
            },
        ));
    }
    for (&slider, mut border) in &mut tracks {
        border.set_if_neq(BorderColor::all(
            if selection.0 == SelectionTarget::Slider(slider) {
                menu_ui::MENU_SELECTED_BORDER
            } else {
                menu_ui::MENU_IDLE_BORDER
            },
        ));
    }
}
