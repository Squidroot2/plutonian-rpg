use super::{
    settings::{Action, Section, SelectionTarget},
    slider::Slider,
};
use bevy::prelude::Resource;
use plutonian_game::controls::{Control, KeybindCategory, KeybindSlot};
use strum::VariantArray;

#[derive(Clone, Copy)]
pub(super) enum SettingsNotice {
    AntiAliasing,
    Ssao,
    SilentMusic,
}

#[derive(Clone, Copy)]
pub(super) enum SettingsRow {
    Button(Action),
    Slider(Slider),
    Notice(SettingsNotice),
}

impl SettingsRow {
    fn target(self) -> Option<SelectionTarget> {
        match self {
            Self::Button(action) => Some(SelectionTarget::Action(action)),
            Self::Slider(slider) => Some(SelectionTarget::Slider(slider)),
            Self::Notice(_) => None,
        }
    }
}

struct SettingsPageRows {
    rows: Vec<SettingsRow>,
    targets: Vec<SelectionTarget>,
}

impl SettingsPageRows {
    fn new(rows: Vec<SettingsRow>) -> Self {
        let targets = rows.iter().filter_map(|row| row.target()).collect();
        Self { rows, targets }
    }
}

/// Ordered ordinary-page rows and the selectable targets derived from them.
/// This resource is built once with the Settings plugin and then only read.
#[derive(Resource)]
pub(super) struct SettingsPages {
    categories: SettingsPageRows,
    display: SettingsPageRows,
    gameplay: SettingsPageRows,
    sound: SettingsPageRows,
    controls: SettingsPageRows,
    keybind_targets: Vec<SelectionTarget>,
    capture_targets: Vec<SelectionTarget>,
    reset_targets: [SelectionTarget; 2],
}

impl SettingsPages {
    pub(super) fn new() -> Self {
        Self {
            categories: SettingsPageRows::new(vec![
                SettingsRow::Button(Action::OpenDisplay),
                SettingsRow::Button(Action::OpenGameplay),
                SettingsRow::Button(Action::OpenSound),
                SettingsRow::Button(Action::OpenControls),
                SettingsRow::Button(Action::Back),
            ]),
            display: SettingsPageRows::new(vec![
                SettingsRow::Button(Action::ToggleDisplay),
                SettingsRow::Button(Action::ToggleVsync),
                SettingsRow::Button(Action::CycleAntiAliasing),
                SettingsRow::Notice(SettingsNotice::AntiAliasing),
                SettingsRow::Button(Action::CycleBloom),
                SettingsRow::Button(Action::CycleDirectionalShadows),
                SettingsRow::Button(Action::ToggleSsao),
                SettingsRow::Notice(SettingsNotice::Ssao),
                SettingsRow::Button(Action::CycleFps),
                SettingsRow::Button(Action::Back),
            ]),
            gameplay: SettingsPageRows::new(vec![
                SettingsRow::Button(Action::ToggleAutoTrack),
                SettingsRow::Button(Action::ToggleTutorials),
                SettingsRow::Button(Action::Back),
            ]),
            sound: SettingsPageRows::new(vec![
                SettingsRow::Slider(Slider::MasterVolume),
                SettingsRow::Slider(Slider::MusicVolume),
                SettingsRow::Notice(SettingsNotice::SilentMusic),
                SettingsRow::Slider(Slider::EffectsVolume),
                SettingsRow::Button(Action::Back),
            ]),
            controls: SettingsPageRows::new(vec![
                SettingsRow::Slider(Slider::MouseSensitivity),
                SettingsRow::Button(Action::Keybinds),
                SettingsRow::Button(Action::Back),
            ]),
            keybind_targets: keybind_targets(),
            capture_targets: Vec::new(),
            reset_targets: [
                SelectionTarget::Action(Action::CancelResetBindings),
                SelectionTarget::Action(Action::ConfirmResetBindings),
            ],
        }
    }

    pub(super) fn rows(&self, section: Section) -> Option<&[SettingsRow]> {
        match section {
            Section::Categories => Some(&self.categories.rows),
            Section::Display => Some(&self.display.rows),
            Section::Gameplay => Some(&self.gameplay.rows),
            Section::Sound => Some(&self.sound.rows),
            Section::Controls => Some(&self.controls.rows),
            Section::Keybinds | Section::Capture | Section::ResetConfirm => None,
        }
    }

    pub(super) fn targets(&self, section: Section) -> &[SelectionTarget] {
        match section {
            Section::Categories => &self.categories.targets,
            Section::Display => &self.display.targets,
            Section::Gameplay => &self.gameplay.targets,
            Section::Sound => &self.sound.targets,
            Section::Controls => &self.controls.targets,
            Section::Keybinds => &self.keybind_targets,
            Section::Capture => &self.capture_targets,
            Section::ResetConfirm => &self.reset_targets,
        }
    }
}

fn keybind_targets() -> Vec<SelectionTarget> {
    let mut targets = Vec::new();
    for category in [
        KeybindCategory::Gameplay,
        KeybindCategory::Menu,
        KeybindCategory::MenuShortcuts,
    ] {
        for control in Control::VARIANTS
            .iter()
            .filter(|control| control.keybind_category() == category)
        {
            targets.extend([
                SelectionTarget::Action(Action::Rebind(*control, KeybindSlot::Primary)),
                SelectionTarget::Action(Action::Rebind(*control, KeybindSlot::Secondary)),
            ]);
        }
    }
    targets.extend([
        SelectionTarget::Action(Action::ResetBindings),
        SelectionTarget::Action(Action::Back),
    ]);
    targets
}
