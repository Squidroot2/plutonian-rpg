//! Settings sliders: one row widget and one keyboard, click and drag path
//! shared by every continuous preference.

use super::{
    pages::SettingsPages,
    settings::{MasterVolume, SelectionTarget, SettingsMenu, SettingsSelection},
};
use crate::{self as ui, menu_ui};
use az::CheckedAs;
use bevy::{ecs::system::SystemParam, prelude::*};
use plutonian_game::{
    audio_mix::{EffectsVolume, MusicVolume},
    camera::MouseSensitivity,
    config::{self, ConfigFile},
};

const VOLUME_STEP: f32 = 0.05;
const STEP_ALIGNMENT_EPSILON: f32 = 0.0001;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slider {
    MasterVolume,
    MusicVolume,
    EffectsVolume,
    MouseSensitivity,
}

impl Slider {
    fn label(self) -> &'static str {
        match self {
            Self::MasterVolume => "Master volume",
            Self::MusicVolume => "Music volume",
            Self::EffectsVolume => "Effects volume",
            Self::MouseSensitivity => "Mouse sensitivity",
        }
    }

    fn range(self) -> (f32, f32) {
        match self {
            Self::MasterVolume | Self::MusicVolume | Self::EffectsVolume => (0.0, 1.0),
            Self::MouseSensitivity => {
                (config::MIN_MOUSE_SENSITIVITY, config::MAX_MOUSE_SENSITIVITY)
            }
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::MasterVolume | Self::MusicVolume | Self::EffectsVolume => VOLUME_STEP,
            Self::MouseSensitivity => config::MOUSE_SENSITIVITY_STEP,
        }
    }

    /// The next step boundary in `direction`; a value between boundaries
    /// moves to the neighbouring one first.
    fn stepped(self, value: f32, direction: isize) -> f32 {
        let (min, max) = self.range();
        let steps = value / self.step();
        let nearest = steps.round();
        let aligned = (steps - nearest).abs() < STEP_ALIGNMENT_EPSILON;
        let next = if direction > 0 {
            if aligned {
                nearest + 1.0
            } else {
                steps.floor() + 1.0
            }
        } else if aligned {
            nearest - 1.0
        } else {
            steps.ceil() - 1.0
        };
        (next * self.step()).clamp(min, max)
    }

    /// The value under a pointer `fraction` of the way along the track.
    /// Volume follows the pointer continuously; sensitivity lands on whole
    /// steps so the unchanged feel can be picked again exactly.
    fn value_at(self, fraction: f32) -> f32 {
        let (min, max) = self.range();
        let value = min + fraction * (max - min);
        match self {
            Self::MasterVolume | Self::MusicVolume | Self::EffectsVolume => value,
            Self::MouseSensitivity => ((value / self.step()).round() * self.step()).clamp(min, max),
        }
    }

    fn fraction_of(self, value: f32) -> f32 {
        let (min, max) = self.range();
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    }
}

/// The preferences behind the sliders. Writes compare first, so only the
/// edited preference is marked changed.
#[derive(SystemParam)]
pub(super) struct SliderValues<'w> {
    master_volume: ResMut<'w, MasterVolume>,
    music_volume: ResMut<'w, MusicVolume>,
    effects_volume: ResMut<'w, EffectsVolume>,
    mouse_sensitivity: ResMut<'w, MouseSensitivity>,
}

impl SliderValues<'_> {
    fn get(&self, slider: Slider) -> f32 {
        match slider {
            Slider::MasterVolume => self.master_volume.0,
            Slider::MusicVolume => self.music_volume.0,
            Slider::EffectsVolume => self.effects_volume.0,
            Slider::MouseSensitivity => self.mouse_sensitivity.0,
        }
    }

    fn set(&mut self, slider: Slider, value: f32) {
        match slider {
            Slider::MasterVolume => {
                self.master_volume.set_if_neq(MasterVolume(value));
            }
            Slider::MusicVolume => {
                self.music_volume.set_if_neq(MusicVolume(value));
            }
            Slider::EffectsVolume => {
                self.effects_volume.set_if_neq(EffectsVolume(value));
            }
            Slider::MouseSensitivity => {
                self.mouse_sensitivity.set_if_neq(MouseSensitivity(value));
            }
        }
    }

    fn save(&self, slider: Slider, config: &ConfigFile) {
        let value = self.get(slider);
        match slider {
            Slider::MasterVolume => config.save_master_volume(value),
            Slider::MusicVolume => config.save_music_volume(value),
            Slider::EffectsVolume => config.save_effects_volume(value),
            Slider::MouseSensitivity => config.save_mouse_sensitivity(value),
        }
    }

    /// One keyboard step, saved at once.
    pub(super) fn step(&mut self, slider: Slider, direction: isize, config: &ConfigFile) {
        self.set(slider, slider.stepped(self.get(slider), direction));
        self.save(slider, config);
    }

    fn is_changed(&self) -> bool {
        self.master_volume.is_changed()
            || self.music_volume.is_changed()
            || self.effects_volume.is_changed()
            || self.mouse_sensitivity.is_changed()
    }
}

#[derive(Component)]
pub(super) struct SliderLabel;
#[derive(Component)]
pub(super) struct SliderTrack;
#[derive(Component)]
pub(super) struct SliderFill;

fn pointer_fraction(pointer_x: f32, track_center_x: f32, track_width: f32) -> f32 {
    ((pointer_x - (track_center_x - track_width / 2.0)) / track_width).clamp(0.0, 1.0)
}

type Tracks<'w, 's> = Query<
    'w,
    's,
    (
        &'static Slider,
        &'static ComputedNode,
        &'static UiGlobalTransform,
    ),
    With<SliderTrack>,
>;

fn set_from_pointer(
    pointer_x: f32,
    slider: Slider,
    node: &ComputedNode,
    transform: &UiGlobalTransform,
    values: &mut SliderValues,
) {
    // Layout is in physical pixels, the pointer in logical ones.
    let to_logical = node.inverse_scale_factor;
    let center_x = transform.to_scale_angle_translation().2.x * to_logical;
    let fraction = pointer_fraction(pointer_x, center_x, node.size.x * to_logical);
    values.set(slider, slider.value_at(fraction));
}

fn click(
    event: On<PointerClick>,
    settings: Res<SettingsMenu>,
    pages: Res<SettingsPages>,
    tracks: Tracks,
    mut selection: ResMut<SettingsSelection>,
    mut values: SliderValues,
    config: Res<ConfigFile>,
) {
    if event.button != PointerButton::Primary || !settings.is_open() {
        return;
    }
    let Ok((&slider, node, transform)) = tracks.get(event.entity) else {
        return;
    };
    let Some(section) = settings.visible_section() else {
        return;
    };
    if !pages
        .targets(section)
        .contains(&SelectionTarget::Slider(slider))
    {
        return;
    }
    selection.0 = SelectionTarget::Slider(slider);
    set_from_pointer(
        event.pointer.position.x,
        slider,
        node,
        transform,
        &mut values,
    );
    values.save(slider, &config);
}

fn drag(
    event: On<PointerDrag>,
    settings: Res<SettingsMenu>,
    pages: Res<SettingsPages>,
    tracks: Tracks,
    mut values: SliderValues,
) {
    if event.button == PointerButton::Primary
        && settings.is_open()
        && let Ok((&slider, node, transform)) = tracks.get(event.entity)
        && pages
            .targets(
                settings
                    .visible_section()
                    .expect("open Settings has a visible section"),
            )
            .contains(&SelectionTarget::Slider(slider))
    {
        set_from_pointer(
            event.pointer.position.x,
            slider,
            node,
            transform,
            &mut values,
        );
    }
}

/// Saves even if the page closed mid-drag, so a released value is never lost.
fn drag_end(
    event: On<PointerDragEnd>,
    sliders: Query<&Slider, With<SliderTrack>>,
    values: SliderValues,
    config: Res<ConfigFile>,
) {
    if event.button == PointerButton::Primary
        && let Ok(&slider) = sliders.get(event.entity)
    {
        values.save(slider, &config);
    }
}

pub(super) fn spawn_row(parent: &mut ChildSpawnerCommands, slider: Slider) {
    parent
        .spawn(Node {
            width: percent(100),
            min_height: px(36),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(12),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Text::new(slider.label()),
                ui::text_style(16.0),
                Pickable::IGNORE,
            ));
            row.spawn((
                slider,
                SliderLabel,
                Text::default(),
                ui::text_style(16.0),
                Pickable::IGNORE,
            ));
            row.spawn((
                slider,
                SliderTrack,
                BackgroundColor(Color::srgb(0.05, 0.13, 0.17)),
                BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                Node {
                    width: px(240),
                    max_width: percent(55),
                    flex_shrink: 1.0,
                    height: px(12),
                    border: UiRect::all(px(1)),
                    ..default()
                },
            ))
            .observe(click)
            .observe(drag)
            .observe(drag_end)
            .with_children(|track| {
                track.spawn((
                    slider,
                    SliderFill,
                    BackgroundColor(Color::srgb(0.18, 0.58, 0.72)),
                    Node {
                        height: percent(100),
                        ..default()
                    },
                    Pickable::IGNORE,
                ));
            });
        });
}

pub(super) fn refresh(
    values: SliderValues,
    mut labels: Query<(&Slider, &mut Text), With<SliderLabel>>,
    mut fills: Query<(&Slider, &mut Node), With<SliderFill>>,
) {
    if !values.is_changed() {
        return;
    }
    for (&slider, mut label) in &mut labels {
        let percentage = (values.get(slider) * 100.0)
            .round()
            .checked_as::<u32>()
            .expect("slider values are non-negative and bounded");
        label.set_if_neq(Text::new(format!("{percentage}%")));
    }
    for (&slider, mut node) in &mut fills {
        let width = percent(slider.fraction_of(values.get(slider)) * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_and_keyboard_values_clamp_and_snap() {
        for (x, expected) in [(10.0, 0.0), (90.0, 1.0), (-20.0, 0.0), (120.0, 1.0)] {
            assert_eq!(pointer_fraction(x, 50.0, 80.0), expected);
        }
        assert_eq!(pointer_fraction(50.0, 50.0, 80.0), 0.5);
        assert_eq!(pointer_fraction(620.0, 640.0, 100.0), 0.3);

        let volume = Slider::MasterVolume;
        assert_eq!(volume.stepped(0.35, 1), 0.4);
        assert_eq!(volume.stepped(0.35, -1), 0.3);
        assert_eq!(volume.stepped(0.37, 1), 0.4);
        assert_eq!(volume.stepped(0.37, -1), 0.35);

        for slider in [
            Slider::MasterVolume,
            Slider::MusicVolume,
            Slider::EffectsVolume,
            Slider::MouseSensitivity,
        ] {
            let (min, max) = slider.range();
            assert_eq!(slider.stepped(min, -1), min, "{slider:?}");
            assert_eq!(slider.stepped(max, 1), max, "{slider:?}");
            assert_eq!(slider.value_at(0.0), min, "{slider:?}");
            assert_eq!(slider.value_at(1.0), max, "{slider:?}");
        }

        // Stepping away from the default and back, or clicking near it,
        // returns exactly the unchanged feel.
        let sensitivity = Slider::MouseSensitivity;
        let unity = config::DEFAULT_MOUSE_SENSITIVITY;
        assert_eq!(
            sensitivity.stepped(sensitivity.stepped(unity, 1), -1),
            unity
        );
        assert_eq!(
            sensitivity.stepped(sensitivity.stepped(unity, -1), 1),
            unity
        );
        let near_unity = sensitivity.fraction_of(unity + sensitivity.step() / 4.0);
        assert_eq!(sensitivity.value_at(near_unity), unity);
    }
}
