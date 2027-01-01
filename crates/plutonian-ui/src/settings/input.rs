use super::{
    bindings,
    pages::SettingsPages,
    preferences::{PreferenceAction, PreferenceEdits},
    session::SettingsMenu,
    settings::{Action, Section, SelectionTarget, SettingsSelection},
    slider::{Slider, SliderTrack, SliderValues},
};
use crate::menu_ui;
use bevy::prelude::*;
use plutonian_game::controls::{Control, Keybinds};

pub(super) fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut settings: ResMut<SettingsMenu>,
    pages: Res<SettingsPages>,
    mut selection: ResMut<SettingsSelection>,
    mut bindings: ResMut<Keybinds>,
    mut sliders: SliderValues,
    mut preferences: PreferenceEdits,
    mut was_open: Local<bool>,
) {
    if !settings.is_open() {
        *was_open = false;
        return;
    }
    if !*was_open {
        // The menu may have opened earlier in this frame. Swallow the input
        // that opened it so it cannot also activate the first row.
        *was_open = true;
        let first = pages.targets(Section::Categories).first().copied();
        settings.focus_initial(first, &mut selection);
        return;
    }
    if settings.rebind_capture().is_some() {
        if keys.just_pressed(KeyCode::Escape) {
            activate(
                Action::Back,
                false,
                &mut settings,
                &pages,
                &mut selection,
                &mut bindings,
                &mut preferences,
            );
        } else {
            bindings::capture_input(
                &keys,
                &mouse,
                &mut settings,
                &mut selection,
                &mut bindings,
                preferences.config(),
            );
        }
        if !settings.is_open() {
            *was_open = false;
        }
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        activate(
            Action::Back,
            false,
            &mut settings,
            &pages,
            &mut selection,
            &mut bindings,
            &mut preferences,
        );
        if !settings.is_open() {
            *was_open = false;
        }
        return;
    }

    let active = settings
        .visible_section()
        .expect("open Settings has a visible section");
    let targets = pages.targets(active);
    let Some(&first_target) = targets.first() else {
        return;
    };
    // A stale highlight belongs to another screen; recover at the first row.
    if !targets.contains(&selection.0) {
        selection.0 = first_target;
    }
    let direction = menu_ui::menu_direction(&bindings, &keys);
    if direction != 0
        && let Some(target) = adjacent_target(targets, selection.0, direction)
    {
        selection.0 = target;
    }
    if let SelectionTarget::Slider(slider) = selection.0 {
        let direction = if bindings.just_pressed(Control::MenuLeft, &keys) {
            -1
        } else if bindings.just_pressed(Control::MenuRight, &keys) {
            1
        } else {
            0
        };
        if direction != 0 {
            sliders.step(slider, direction, preferences.config());
        }
    }
    if bindings.just_pressed(Control::MenuAction, &keys)
        && let SelectionTarget::Action(action) = selection.0
    {
        activate(
            action,
            false,
            &mut settings,
            &pages,
            &mut selection,
            &mut bindings,
            &mut preferences,
        );
        if !settings.is_open() {
            *was_open = false;
        }
    }
}

/// A pointer can activate only an action on the currently visible page.
pub(super) fn click(
    event: On<PointerClick>,
    actions: Query<&Action>,
    sections: Query<&Section>,
    parents: Query<&ChildOf>,
    mut settings: ResMut<SettingsMenu>,
    pages: Res<SettingsPages>,
    mut selection: ResMut<SettingsSelection>,
    mut bindings: ResMut<Keybinds>,
    mut preferences: PreferenceEdits,
) {
    let Some(active) = settings.visible_section() else {
        return;
    };
    if settings.is_open()
        && event.button == PointerButton::Primary
        && entity_section(event.entity, &sections, &parents) == Some(active)
        && let Ok(&action) = actions.get(event.entity)
        && pages
            .targets(active)
            .contains(&SelectionTarget::Action(action))
    {
        selection.0 = SelectionTarget::Action(action);
        activate(
            action,
            true,
            &mut settings,
            &pages,
            &mut selection,
            &mut bindings,
            &mut preferences,
        );
    }
}

/// Route every validated Settings action synchronously through one path.
fn activate(
    action: Action,
    ignore_opening_click: bool,
    settings: &mut SettingsMenu,
    pages: &SettingsPages,
    selection: &mut SettingsSelection,
    bindings: &mut Keybinds,
    preferences: &mut PreferenceEdits,
) {
    match action {
        Action::Back => {
            settings.back(selection);
        }
        Action::OpenDisplay => settings.enter_page(
            Section::Display,
            pages.targets(Section::Display).first().copied(),
            selection,
        ),
        Action::OpenGameplay => settings.enter_page(
            Section::Gameplay,
            pages.targets(Section::Gameplay).first().copied(),
            selection,
        ),
        Action::OpenSound => settings.enter_page(
            Section::Sound,
            pages.targets(Section::Sound).first().copied(),
            selection,
        ),
        Action::OpenControls => settings.enter_page(
            Section::Controls,
            pages.targets(Section::Controls).first().copied(),
            selection,
        ),
        Action::Keybinds => settings.enter_page(
            Section::Keybinds,
            pages.targets(Section::Keybinds).first().copied(),
            selection,
        ),
        Action::Rebind(_, _)
        | Action::ResetBindings
        | Action::CancelResetBindings
        | Action::ConfirmResetBindings => {
            let handled = bindings::activate(
                action,
                settings,
                selection,
                bindings,
                preferences.config(),
                ignore_opening_click,
            );
            debug_assert!(handled, "binding action is handled by bindings");
        }
        Action::ToggleDisplay => preferences.apply(PreferenceAction::ToggleDisplay),
        Action::CycleWindowSize => preferences.apply(PreferenceAction::CycleWindowSize),
        Action::ToggleVsync => preferences.apply(PreferenceAction::ToggleVsync),
        Action::CycleAntiAliasing => preferences.apply(PreferenceAction::CycleAntiAliasing),
        Action::CycleBloom => preferences.apply(PreferenceAction::CycleBloom),
        Action::CycleDirectionalShadows => {
            preferences.apply(PreferenceAction::CycleDirectionalShadows);
        }
        Action::ToggleSsao => preferences.apply(PreferenceAction::ToggleSsao),
        Action::CycleFps => preferences.apply(PreferenceAction::CycleFps),
        Action::ToggleAutoTrack => preferences.apply(PreferenceAction::ToggleAutoTrack),
        Action::ToggleTutorials => preferences.apply(PreferenceAction::ToggleTutorials),
    }
}

pub(super) fn adjacent_target(
    targets: &[SelectionTarget],
    current: SelectionTarget,
    direction: isize,
) -> Option<SelectionTarget> {
    if targets.is_empty() {
        return None;
    }
    let index = targets
        .iter()
        .position(|target| *target == current)
        .unwrap_or(0);
    let index = isize::try_from(index).expect("settings selection belongs to the visible screen");
    let length = isize::try_from(targets.len()).expect("settings target count fits in isize");
    let index = (index + direction).rem_euclid(length);
    Some(targets[usize::try_from(index).expect("remainder is non-negative")])
}

pub(super) fn entity_section(
    mut entity: Entity,
    sections: &Query<&Section>,
    parents: &Query<&ChildOf>,
) -> Option<Section> {
    loop {
        if let Ok(&section) = sections.get(entity) {
            return Some(section);
        }
        entity = parents.get(entity).ok()?.parent();
    }
}

/// Moves the selection to the control the pointer moved onto.
pub(super) fn select_hovered_target(
    mut pointer: crate::menu_ui::MenuPointer,
    settings: Res<SettingsMenu>,
    pages: Res<SettingsPages>,
    mut selection: ResMut<SettingsSelection>,
    actions: Query<(&Action, &ComputedNode)>,
    tracks: Query<(&Slider, &ComputedNode), With<SliderTrack>>,
    sections: Query<&Section>,
    parents: Query<&ChildOf>,
    drags: Query<&bevy::ui_widgets::ScrollbarDragState>,
) {
    let target = pointer.target(|entity| {
        if !settings.is_open() || settings.rebind_capture().is_some() {
            return None;
        }
        let active = settings
            .visible_section()
            .expect("open Settings has a visible section");
        if entity_section(entity, &sections, &parents) != Some(active) {
            return None;
        }
        let targets = pages.targets(active);
        if let Ok((&action, node)) = actions.get(entity) {
            let target = SelectionTarget::Action(action);
            return (targets.contains(&target) && node.size != Vec2::ZERO).then_some(target);
        }
        let (&slider, node) = tracks.get(entity).ok()?;
        let target = SelectionTarget::Slider(slider);
        (targets.contains(&target) && node.size != Vec2::ZERO).then_some(target)
    });
    // Moves are consumed above either way. While the scrollbar thumb is
    // being dragged, a move drifting over the rows must not select them:
    // `scroll_keybinds` would then pull the list to the new selection and
    // fight the drag.
    let dragging = drags.iter().any(|drag| drag.dragging);
    if !dragging && let Some(target) = target {
        selection.0 = target;
    }
}
