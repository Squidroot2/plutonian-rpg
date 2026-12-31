use super::settings::{Action, Section, SelectionTarget, SettingsSelection};
use bevy::prelude::Resource;
use plutonian_game::controls::{Control, KeybindSlot};

/// The exclusive state of the Settings menu and its modal prompts.
#[derive(Resource, Default)]
pub struct SettingsMenu {
    state: SettingsState,
}

#[derive(Default)]
enum SettingsState {
    #[default]
    Closed,
    Categories,
    Display,
    Gameplay,
    Sound,
    Controls,
    Keybinds,
    Capturing {
        control: Control,
        slot: KeybindSlot,
        notice: CaptureNotice,
    },
    ConfirmReset,
}

#[derive(Default)]
struct CaptureNotice {
    message: String,
    /// Pointer activation can reach capture before the next navigation pass.
    ignore_opening_click: bool,
}

impl SettingsMenu {
    pub fn is_open(&self) -> bool {
        !matches!(self.state, SettingsState::Closed)
    }

    pub fn is_keybinds_open(&self) -> bool {
        matches!(
            self.state,
            SettingsState::Keybinds | SettingsState::Capturing { .. } | SettingsState::ConfirmReset
        )
    }

    pub fn rebind_capture(&self) -> Option<(Control, KeybindSlot)> {
        match self.state {
            SettingsState::Capturing { control, slot, .. } => Some((control, slot)),
            _ => None,
        }
    }

    pub(super) fn visible_section(&self) -> Option<Section> {
        Some(match self.state {
            SettingsState::Closed => return None,
            SettingsState::Categories => Section::Categories,
            SettingsState::Display => Section::Display,
            SettingsState::Gameplay => Section::Gameplay,
            SettingsState::Sound => Section::Sound,
            SettingsState::Controls => Section::Controls,
            SettingsState::Keybinds => Section::Keybinds,
            SettingsState::Capturing { .. } => Section::Capture,
            SettingsState::ConfirmReset => Section::ResetConfirm,
        })
    }

    /// The ordinary section query used by navigation and tests. Closed
    /// Settings have no visible section, so this fallback is only meaningful
    /// while callers already know the menu is open.
    #[cfg(test)]
    pub(super) fn active_section(&self) -> Section {
        self.visible_section().unwrap_or(Section::Categories)
    }

    #[cfg(test)]
    pub(super) fn is_reset_confirm_open(&self) -> bool {
        matches!(self.state, SettingsState::ConfirmReset)
    }

    pub(super) fn capture_notice(&self) -> Option<&str> {
        match &self.state {
            SettingsState::Capturing { notice, .. } => Some(&notice.message),
            _ => None,
        }
    }

    /// Open on Categories. Reopening always discards modal state and notices.
    pub fn open(&mut self) {
        self.state = SettingsState::Categories;
    }

    pub(super) fn enter_page(
        &mut self,
        page: Section,
        first_target: Option<SelectionTarget>,
        selection: &mut SettingsSelection,
    ) {
        self.state = match page {
            Section::Categories => SettingsState::Categories,
            Section::Display => SettingsState::Display,
            Section::Gameplay => SettingsState::Gameplay,
            Section::Sound => SettingsState::Sound,
            Section::Controls => SettingsState::Controls,
            Section::Keybinds => SettingsState::Keybinds,
            Section::Capture | Section::ResetConfirm => {
                unreachable!("prompt sections are entered through their owning actions")
            }
        };
        if let Some(first) = first_target {
            selection.0 = first;
        }
    }

    /// Set the initial category focus after the input that opened Settings.
    pub(super) fn focus_initial(
        &self,
        first_target: Option<SelectionTarget>,
        selection: &mut SettingsSelection,
    ) {
        if self.is_open()
            && let Some(first) = first_target
        {
            selection.0 = first;
        }
    }

    /// Return to the owning page and restore the action that opened a prompt
    /// or the child page. Returns `true` when Settings closes.
    pub(super) fn back(&mut self, selection: &mut SettingsSelection) -> bool {
        let (state, action) = match self.state {
            SettingsState::Closed => return true,
            SettingsState::Categories => {
                self.state = SettingsState::Closed;
                return true;
            }
            SettingsState::Display => (SettingsState::Categories, Action::OpenDisplay),
            SettingsState::Gameplay => (SettingsState::Categories, Action::OpenGameplay),
            SettingsState::Sound => (SettingsState::Categories, Action::OpenSound),
            SettingsState::Controls => (SettingsState::Categories, Action::OpenControls),
            SettingsState::Keybinds => (SettingsState::Controls, Action::Keybinds),
            SettingsState::Capturing { control, slot, .. } => {
                (SettingsState::Keybinds, Action::Rebind(control, slot))
            }
            SettingsState::ConfirmReset => (SettingsState::Keybinds, Action::ResetBindings),
        };
        self.state = state;
        selection.0 = SelectionTarget::Action(action);
        false
    }

    pub(super) fn begin_capture(
        &mut self,
        control: Control,
        slot: KeybindSlot,
        ignore_opening_click: bool,
        selection: &mut SettingsSelection,
    ) {
        self.state = SettingsState::Capturing {
            control,
            slot,
            notice: CaptureNotice {
                ignore_opening_click,
                ..CaptureNotice::default()
            },
        };
        selection.0 = SelectionTarget::Action(Action::Rebind(control, slot));
    }

    pub(super) fn consume_opening_click(&mut self) -> bool {
        match &mut self.state {
            SettingsState::Capturing { notice, .. } => {
                std::mem::take(&mut notice.ignore_opening_click)
            }
            _ => false,
        }
    }

    pub(super) fn set_capture_notice(&mut self, notice: String) {
        if let SettingsState::Capturing {
            notice: current, ..
        } = &mut self.state
        {
            current.message = notice;
        }
    }

    pub(super) fn begin_reset(&mut self, selection: &mut SettingsSelection) {
        self.state = SettingsState::ConfirmReset;
        selection.0 = SelectionTarget::Action(Action::CancelResetBindings);
    }

    pub(super) fn capture_finished(
        &mut self,
        control: Control,
        slot: KeybindSlot,
        selection: &mut SettingsSelection,
    ) {
        self.state = SettingsState::Keybinds;
        selection.0 = SelectionTarget::Action(Action::Rebind(control, slot));
    }

    pub(super) fn reset_finished(&mut self, selection: &mut SettingsSelection) {
        self.state = SettingsState::Keybinds;
        selection.0 = SelectionTarget::Action(Action::ResetBindings);
    }

    #[cfg(test)]
    pub(crate) fn is_on_categories(&self) -> bool {
        matches!(self.state, SettingsState::Categories)
    }

    #[cfg(test)]
    pub(crate) fn close(&mut self) {
        self.state = SettingsState::Closed;
    }
}
