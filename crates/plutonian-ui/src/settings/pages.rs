use super::{
    settings::{Action, Section, SelectionTarget},
    slider::Slider,
};
use bevy::prelude::Resource;
use plutonian_game::controls::{Control, KeybindCategory, KeybindSlot};
use strum::VariantArray;

const KEYBIND_GROUPS: [(KeybindCategory, &str); 3] = [
    (KeybindCategory::Gameplay, "Gameplay"),
    (KeybindCategory::Menu, "Menu"),
    (KeybindCategory::MenuShortcuts, "Menu shortcuts"),
];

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

pub(super) struct KeybindRow {
    pub(super) control: Control,
    pub(super) slot_actions: [Action; 2],
}

impl KeybindRow {
    fn new(control: Control) -> Self {
        Self {
            control,
            slot_actions: [
                Action::Rebind(control, KeybindSlot::Primary),
                Action::Rebind(control, KeybindSlot::Secondary),
            ],
        }
    }
}

pub(super) struct KeybindGroup {
    pub(super) title: &'static str,
    pub(super) rows: Vec<KeybindRow>,
}

pub(super) struct KeybindsPage {
    pub(super) groups: Vec<KeybindGroup>,
    pub(super) footer: [Action; 2],
    targets: Vec<SelectionTarget>,
}

impl KeybindsPage {
    fn new() -> Self {
        let groups = KEYBIND_GROUPS
            .into_iter()
            .map(|(category, title)| KeybindGroup {
                title,
                rows: Control::VARIANTS
                    .iter()
                    .copied()
                    .filter(|control| control.keybind_category() == category)
                    .map(KeybindRow::new)
                    .collect(),
            })
            .collect::<Vec<_>>();
        let footer = [Action::ResetBindings, Action::Back];
        let targets = groups
            .iter()
            .flat_map(|group| {
                group
                    .rows
                    .iter()
                    .flat_map(|row| row.slot_actions.iter().copied())
            })
            .chain(footer.iter().copied())
            .map(SelectionTarget::Action)
            .collect();

        Self {
            groups,
            footer,
            targets,
        }
    }
}

pub(super) struct ResetConfirmPage {
    pub(super) prompt: &'static str,
    pub(super) actions: [Action; 2],
    targets: [SelectionTarget; 2],
}

impl ResetConfirmPage {
    fn new() -> Self {
        let actions = [Action::CancelResetBindings, Action::ConfirmResetBindings];
        Self {
            prompt: "Restore all keybinds to their defaults? \
                     Your current bindings will be lost.",
            actions,
            targets: actions.map(SelectionTarget::Action),
        }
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
    keybinds: KeybindsPage,
    reset_confirm: ResetConfirmPage,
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
                SettingsRow::Button(Action::CycleWindowSize),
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
            keybinds: KeybindsPage::new(),
            reset_confirm: ResetConfirmPage::new(),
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
            Section::Keybinds => &self.keybinds.targets,
            Section::Capture => &[],
            Section::ResetConfirm => &self.reset_confirm.targets,
        }
    }

    pub(super) fn keybinds(&self) -> &KeybindsPage {
        &self.keybinds
    }

    pub(super) fn reset_confirm(&self) -> &ResetConfirmPage {
        &self.reset_confirm
    }
}
