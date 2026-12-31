use super::{
    session::SettingsMenu,
    settings::{Action, SelectionTarget, SettingsSelection},
};
use bevy::prelude::{ButtonInput, KeyCode, MouseButton};
use plutonian_game::{
    config::ConfigFile,
    controls::{Binding, Keybinds},
};

/// Handle the binding-specific Settings actions shared by keyboard and pointer.
pub(super) fn activate(
    action: Action,
    settings: &mut SettingsMenu,
    selection: &mut SettingsSelection,
    bindings: &mut Keybinds,
    config: &ConfigFile,
    ignore_opening_click: bool,
) -> bool {
    match action {
        Action::Rebind(control, slot) => {
            settings.begin_capture(control, slot, ignore_opening_click, selection);
            true
        }
        Action::ResetBindings => {
            settings.begin_reset(selection);
            true
        }
        Action::CancelResetBindings => {
            settings.reset_finished(selection);
            true
        }
        Action::ConfirmResetBindings => {
            *bindings = Keybinds::default();
            config.save(bindings);
            settings.reset_finished(selection);
            true
        }
        _ => false,
    }
}

/// Capture owns all input until it succeeds or is cancelled.
pub(super) fn capture_input(
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
    settings: &mut SettingsMenu,
    selection: &mut SettingsSelection,
    bindings: &mut Keybinds,
    config: &ConfigFile,
) {
    let Some((control, slot)) = settings.rebind_capture() else {
        return;
    };
    let ignore_opening_click = settings.consume_opening_click();

    selection.0 = SelectionTarget::Action(Action::Rebind(control, slot));
    if keys.just_pressed(KeyCode::Escape) {
        settings.capture_finished(control, slot, selection);
        return;
    }

    let key_binding = keys.get_just_pressed().next().copied().map(Binding::Key);
    let mouse_binding = if control.accepts_mouse() {
        mouse
            .get_just_pressed()
            .find(|button| !ignore_opening_click || **button != MouseButton::Left)
            .copied()
            .map(Binding::Mouse)
    } else {
        None
    };
    let binding = key_binding.or(mouse_binding);
    if let Some(binding) = binding {
        if matches!(binding, Binding::Key(KeyCode::Delete)) {
            bindings.clear_slot(control, slot);
            config.save(bindings);
            settings.capture_finished(control, slot, selection);
        } else {
            match bindings.assign(control, slot, binding) {
                Ok(()) => {
                    config.save(bindings);
                    settings.capture_finished(control, slot, selection);
                }
                Err(message) => settings.set_capture_notice(message),
            }
        }
    }
}
