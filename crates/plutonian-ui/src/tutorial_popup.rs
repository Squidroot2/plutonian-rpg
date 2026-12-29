//! Presentation for the active contextual tutorial tip (#726).
//!
//! Renders at most one prominent, high-contrast callout panel above the bottom
//! HUD and interaction prompt whenever [`TutorialTips::visible_tip_view`]
//! returns a tip. Control bindings are resolved strictly at display time
//! through [`menu_ui::first_binding_label`] (primary, else secondary, keyboard
//! or mouse), never baked into tip text or quest/dialogue data. Unbound
//! controls describe the action without displaying a placeholder key.

use super::{
    menu_ui, text_style,
    tutorial::{TipPriority, TipRequest, TutorialTips},
};
use bevy::prelude::*;
use plutonian_game::controls::{Control, Keybinds};

/// Distance from the bottom edge of the viewport to the tutorial popup row.
/// Clears the centered pool-bar stack and flank icons (`10..48px`) as well as
/// `StatusText` (`left: 30px, bottom: 65px`), including when a long interaction
/// prompt wraps onto two lines at compact window widths.
pub(crate) const TUTORIAL_POPUP_BOTTOM_PX: f32 = 128.0;
/// Maximum panel width so multi-part instructions stay comfortable to read at
/// the larger font size while still fitting inside a 640px compact viewport
/// with both side margins preserved.
pub(crate) const TUTORIAL_POPUP_MAX_WIDTH_PX: f32 = 600.0;
/// Minimum horizontal viewport margin kept clear on either side of the panel.
pub(crate) const TUTORIAL_POPUP_SIDE_MARGIN_PX: f32 = 16.0;
const TUTORIAL_POPUP_PADDING_X_PX: f32 = 22.0;
const TUTORIAL_POPUP_PADDING_Y_PX: f32 = 14.0;
const TUTORIAL_POPUP_ROW_GAP_PX: f32 = 4.0;
const TUTORIAL_POPUP_BORDER_PX: f32 = 2.0;
const TUTORIAL_POPUP_ACCENT_BORDER_PX: f32 = 5.0;
const TUTORIAL_POPUP_RADIUS_PX: f32 = 8.0;
const TUTORIAL_POPUP_LABEL_FONT_SIZE_PX: f32 = 12.0;
const TUTORIAL_POPUP_FONT_SIZE_PX: f32 = 22.0;
/// Darker, higher-opacity slate backing matching the menu panel palette so
/// the callout separates cleanly from bright ice terrain and dim caves.
const TUTORIAL_POPUP_BG_COLOR: Color = Color::srgba(0.025, 0.055, 0.085, 0.94);
/// Bright cyan framing for normal tips.
const TUTORIAL_POPUP_BORDER_COLOR: Color = Color::srgba(0.38, 0.84, 0.95, 0.72);
const TUTORIAL_POPUP_ACCENT_COLOR: Color = Color::srgba(0.45, 0.90, 1.0, 0.98);
/// Warm amber framing for recovery tips so urgent unblockers read distinctly.
const TUTORIAL_POPUP_RECOVERY_BORDER_COLOR: Color = Color::srgba(0.95, 0.74, 0.28, 0.78);
const TUTORIAL_POPUP_RECOVERY_ACCENT_COLOR: Color = Color::srgba(1.0, 0.82, 0.34, 0.98);
/// High-contrast ice-white body text.
const TUTORIAL_POPUP_TEXT_COLOR: Color = Color::srgb(0.94, 0.98, 1.0);

#[derive(Component)]
pub struct TutorialPopupRow;

#[derive(Component)]
pub(crate) struct TutorialPopupPanel;

#[derive(Component)]
pub(crate) struct TutorialPopupLabel;

#[derive(Component)]
pub struct TutorialPopupText;

/// Format a tip request using the player's current bindings.
///
/// The first bound binding (primary, else secondary) is named in use order.
/// Unbound controls never render `"None"` or any placeholder key: the text
/// states the expected action and directs the player to Settings.
pub fn format_tip_text(request: &TipRequest, bindings: &Keybinds) -> String {
    let label = |control| menu_ui::first_binding_label(bindings, control);
    if request.id == super::sleep::REST_TIP_ID {
        return format_rest_tip(label(Control::Interact));
    }
    match (request.priority, request.controls) {
        (TipPriority::Recovery, [] | [Control::Forward]) => {
            "Stop moving to recover stamina\nWalk, not run to recover slowly".into()
        }
        (_, [Control::ToggleRun]) => match label(Control::ToggleRun) {
            Some(key) => format!("Press {key} to toggle run."),
            None => "Toggle run is unbound — set in Settings.".into(),
        },
        (_, [Control::Sprint]) => match label(Control::Sprint) {
            Some(key) => format!("Hold {key} while moving to sprint."),
            None => "Hold while moving to sprint (Sprint unbound — set in Settings).".into(),
        },
        (_, [Control::Dodge]) => match label(Control::Dodge) {
            Some(key) => format!("Press {key} to dodge."),
            None => "Press to dodge (Dodge unbound — set in Settings).".into(),
        },
        (_, [Control::Jump]) => match label(Control::Jump) {
            Some(key) => format!("Press {key} to jump."),
            None => "Press to jump (Jump unbound — set in Settings).".into(),
        },
        (_, [Control::Lantern]) => match label(Control::Lantern) {
            Some(key) => format!("Press {key} to toggle the lantern."),
            None => "Toggle lantern is unbound — set in Settings.".into(),
        },
        (_, [Control::Sprint, Control::Jump]) => {
            format_sprint_jump(label(Control::Sprint), label(Control::Jump))
        }
        (_, controls) => format_generic_controls(controls, bindings),
    }
}

fn format_rest_tip(interact: Option<String>) -> String {
    match interact {
        Some(key) => format!(
            "Press {key} at a bed to heal and spend or keep points. Only Sleep and Save sets a checkpoint."
        ),
        None => "Sleep at a bed to heal and spend or keep points. Only Sleep and Save sets a checkpoint (Interact unbound — set in Settings).".into(),
    }
}

fn format_sprint_jump(sprint: Option<String>, jump: Option<String>) -> String {
    match (sprint, jump) {
        (Some(sprint), Some(jump)) => {
            format!("Hold {sprint} on the ground, then press {jump} before takeoff.")
        }
        (Some(sprint), None) => {
            format!(
                "Hold {sprint} on the ground, then jump before takeoff (Jump unbound — set in Settings)."
            )
        }
        (None, Some(jump)) => {
            format!(
                "Hold sprint on the ground, then press {jump} before takeoff (Sprint unbound — set in Settings)."
            )
        }
        (None, None) => {
            "Hold sprint on the ground, then jump before takeoff (Sprint and Jump unbound — set in Settings).".into()
        }
    }
}

fn format_generic_controls(controls: &[Control], bindings: &Keybinds) -> String {
    match controls {
        [] => String::new(),
        [control] => match menu_ui::first_binding_label(bindings, *control) {
            Some(key) => format!("Use {key} for {}.", control.label()),
            None => format!("{} is unbound — set in Settings.", control.label()),
        },
        many => {
            let mut parts = Vec::with_capacity(many.len());
            let mut unbound = Vec::new();
            for &control in many {
                match menu_ui::first_binding_label(bindings, control) {
                    Some(key) => parts.push(format!("{key} ({})", control.label())),
                    None => {
                        parts.push(control.label().to_owned());
                        unbound.push(control.label());
                    }
                }
            }
            let sequence = parts.join(", then ");
            if unbound.is_empty() {
                format!("{sequence}.")
            } else {
                format!(
                    "{sequence} ({} unbound — set in Settings).",
                    unbound.join(" and ")
                )
            }
        }
    }
}

pub(super) fn setup(mut commands: Commands) {
    let row = commands
        .spawn((
            TutorialPopupRow,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                left: px(0),
                right: px(0),
                bottom: px(TUTORIAL_POPUP_BOTTOM_PX),
                padding: UiRect::horizontal(px(TUTORIAL_POPUP_SIDE_MARGIN_PX)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::FlexEnd,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let panel = commands
        .spawn((
            ChildOf(row),
            TutorialPopupPanel,
            Node {
                max_width: px(TUTORIAL_POPUP_MAX_WIDTH_PX),
                flex_direction: FlexDirection::Column,
                row_gap: px(TUTORIAL_POPUP_ROW_GAP_PX),
                padding: UiRect::axes(
                    px(TUTORIAL_POPUP_PADDING_X_PX),
                    px(TUTORIAL_POPUP_PADDING_Y_PX),
                ),
                border: UiRect::new(
                    px(TUTORIAL_POPUP_ACCENT_BORDER_PX),
                    px(TUTORIAL_POPUP_BORDER_PX),
                    px(TUTORIAL_POPUP_BORDER_PX),
                    px(TUTORIAL_POPUP_BORDER_PX),
                ),
                border_radius: BorderRadius::all(px(TUTORIAL_POPUP_RADIUS_PX)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(TUTORIAL_POPUP_BG_COLOR),
            popup_border_color(TipPriority::Normal, 1.0),
            Pickable::IGNORE,
        ))
        .id();
    let (label_font, _) = text_style(TUTORIAL_POPUP_LABEL_FONT_SIZE_PX);
    commands.spawn((
        ChildOf(panel),
        TutorialPopupLabel,
        Text::new("TIP"),
        label_font,
        TextColor(TUTORIAL_POPUP_ACCENT_COLOR),
        TextLayout::new(Justify::Center, LineBreak::NoWrap),
        Pickable::IGNORE,
    ));
    let (font, _) = text_style(TUTORIAL_POPUP_FONT_SIZE_PX);
    commands.spawn((
        ChildOf(panel),
        TutorialPopupText,
        Text::default(),
        font,
        TextColor(TUTORIAL_POPUP_TEXT_COLOR),
        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
        Pickable::IGNORE,
    ));
}

fn popup_palette(priority: TipPriority) -> (&'static str, Color, Color) {
    match priority {
        TipPriority::Normal => (
            "TIP",
            TUTORIAL_POPUP_BORDER_COLOR,
            TUTORIAL_POPUP_ACCENT_COLOR,
        ),
        TipPriority::Recovery => (
            "RECOVERY",
            TUTORIAL_POPUP_RECOVERY_BORDER_COLOR,
            TUTORIAL_POPUP_RECOVERY_ACCENT_COLOR,
        ),
    }
}

fn popup_border_color(priority: TipPriority, opacity: f32) -> BorderColor {
    let (_, border, accent) = popup_palette(priority);
    let outer = border.with_alpha(border.alpha() * opacity);
    let left = accent.with_alpha(accent.alpha() * opacity);
    BorderColor {
        top: outer,
        right: outer,
        bottom: outer,
        left,
    }
}

pub(super) fn refresh(
    tips: Res<TutorialTips>,
    bindings: Option<Res<Keybinds>>,
    mut row: Single<&mut Node, With<TutorialPopupRow>>,
    mut panel: Single<(&mut BackgroundColor, &mut BorderColor), With<TutorialPopupPanel>>,
    mut label: Single<
        (&mut Text, &mut TextColor),
        (With<TutorialPopupLabel>, Without<TutorialPopupText>),
    >,
    mut text: Single<
        (&mut Text, &mut TextColor),
        (With<TutorialPopupText>, Without<TutorialPopupLabel>),
    >,
    mut cached_tip: Local<Option<(TipRequest, bool)>>,
) {
    let Some((request, opacity)) = tips.visible_tip_view() else {
        *cached_tip = None;
        hide_popup(&mut row, &mut text.0);
        return;
    };
    let Some(bindings) = bindings else {
        *cached_tip = None;
        hide_popup(&mut row, &mut text.0);
        return;
    };
    let is_empty = match *cached_tip {
        Some((cached_request, empty)) if cached_request == request && !bindings.is_changed() => {
            empty
        }
        _ => {
            let copy = format_tip_text(&request, &bindings);
            let empty = copy.is_empty();
            if empty {
                hide_popup(&mut row, &mut text.0);
            } else if text.0.0 != copy {
                text.0.0 = copy;
            }
            *cached_tip = Some((request, empty));
            empty
        }
    };
    if is_empty {
        return;
    }

    if row.display != Display::Flex {
        row.display = Display::Flex;
    }
    let (kicker, _, accent) = popup_palette(request.priority);
    if label.0.0 != kicker {
        label.0.0 = kicker.to_owned();
    }
    let bg = BackgroundColor(
        TUTORIAL_POPUP_BG_COLOR.with_alpha(TUTORIAL_POPUP_BG_COLOR.alpha() * opacity),
    );
    let border = popup_border_color(request.priority, opacity);
    let label_color = TextColor(accent.with_alpha(accent.alpha() * opacity));
    let text_color = TextColor(
        TUTORIAL_POPUP_TEXT_COLOR.with_alpha(TUTORIAL_POPUP_TEXT_COLOR.alpha() * opacity),
    );
    panel.0.set_if_neq(bg);
    panel.1.set_if_neq(border);
    label.1.set_if_neq(label_color);
    text.1.set_if_neq(text_color);
}

fn hide_popup(row: &mut Mut<Node>, text: &mut Mut<Text>) {
    if row.display != Display::None {
        row.display = Display::None;
    }
    if !text.0.is_empty() {
        text.0.clear();
    }
}

/// Read the currently displayed popup text and panel opacity, or `None` when hidden.
#[cfg(test)]
pub(crate) fn displayed_popup(world: &mut World) -> Option<(String, f32)> {
    let display = world
        .query_filtered::<&Node, With<TutorialPopupRow>>()
        .single(world)
        .expect("tutorial popup row")
        .display;
    if display == Display::None {
        return None;
    }
    let (text, color) = world
        .query_filtered::<(&Text, &TextColor), With<TutorialPopupText>>()
        .single(world)
        .expect("tutorial popup text");
    Some((text.0.clone(), color.0.alpha()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        STATUS_BAR_BOTTOM_PX, STATUS_BAR_STACK_HEIGHT_PX,
        settings::SettingsMenu,
        tutorial::{
            TIP_FADE_OUT_SECONDS, TIP_MIN_VISIBLE_SECONDS, TIP_VISIBLE_SECONDS, TipId,
            TutorialPlugin,
        },
    };
    use az::CheckedAs;
    use plutonian_game::{
        content::ContentId,
        controls::Binding,
        dialogue::Dialogue,
        player_menu::{MenuTab, PlayerMenu},
        test_app::{base_app, finish_app},
    };
    use std::time::Duration;

    const STEP_MS: u64 = 20;
    const LESSON: ContentId = ContentId::new("test_lesson");
    const RUN_TIP: TipId = TipId::new(LESSON, ContentId::new("toggle_run"));
    const SPRINT_TIP: TipId = TipId::new(LESSON, ContentId::new("sprint"));
    const DODGE_TIP: TipId = TipId::new(LESSON, ContentId::new("dodge"));
    const JUMP_TIP: TipId = TipId::new(LESSON, ContentId::new("jump"));
    const SPRINT_JUMP_TIP: TipId = TipId::new(LESSON, ContentId::new("sprint_jump"));
    const RECOVERY_TIP: TipId = TipId::new(LESSON, ContentId::new("recovery"));

    fn tip(id: TipId, priority: TipPriority, controls: &'static [Control]) -> TipRequest {
        TipRequest {
            id,
            priority,
            controls,
            objective: None,
        }
    }

    fn popup_app() -> App {
        let mut app = base_app(Duration::from_millis(STEP_MS));
        app.init_resource::<Keybinds>()
            .init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .init_resource::<SettingsMenu>()
            .add_plugins(TutorialPlugin);
        finish_app(&mut app, 0);
        app
    }

    fn advance_seconds(app: &mut App, seconds: f32) {
        let ms = (f64::from(seconds) * 1000.0)
            .ceil()
            .checked_as::<u64>()
            .expect("test duration fits in u64 milliseconds");
        let ticks = usize::try_from(ms.div_ceil(STEP_MS)).expect("tick count fits in usize");
        for _ in 0..ticks {
            app.update();
        }
    }

    fn request(app: &mut App, req: TipRequest) {
        assert!(app.world_mut().resource_mut::<TutorialTips>().request(req));
    }

    #[test]
    fn popup_starts_hidden_and_leaves_no_empty_panel() {
        let mut app = popup_app();
        app.update();
        assert_eq!(displayed_popup(app.world_mut()), None);

        // Even a non-recovery tip with no controls stays hidden instead of
        // painting an empty box.
        request(&mut app, tip(RUN_TIP, TipPriority::Normal, &[]));
        app.update();
        assert_eq!(displayed_popup(app.world_mut()), None);
    }

    #[test]
    fn tip_text_distinguishes_toggle_hold_press_sequence_and_recovery() {
        let bindings = Keybinds::default();
        let run_text = format_tip_text(
            &tip(RUN_TIP, TipPriority::Normal, &[Control::ToggleRun]),
            &bindings,
        );
        let sprint_text = format_tip_text(
            &tip(SPRINT_TIP, TipPriority::Normal, &[Control::Sprint]),
            &bindings,
        );
        let dodge_text = format_tip_text(
            &tip(DODGE_TIP, TipPriority::Normal, &[Control::Dodge]),
            &bindings,
        );
        let jump_text = format_tip_text(
            &tip(JUMP_TIP, TipPriority::Normal, &[Control::Jump]),
            &bindings,
        );
        let sprint_jump_text = format_tip_text(
            &tip(
                SPRINT_JUMP_TIP,
                TipPriority::Normal,
                &[Control::Sprint, Control::Jump],
            ),
            &bindings,
        );
        let recovery_text =
            format_tip_text(&tip(RECOVERY_TIP, TipPriority::Recovery, &[]), &bindings);
        let rest_text = format_tip_text(
            &tip(
                super::super::sleep::REST_TIP_ID,
                TipPriority::Normal,
                &[Control::Interact],
            ),
            &bindings,
        );

        let run_key = menu_ui::binding_label(&bindings, Control::ToggleRun);
        let sprint_key = menu_ui::binding_label(&bindings, Control::Sprint);
        let dodge_key = menu_ui::binding_label(&bindings, Control::Dodge);
        let jump_key = menu_ui::binding_label(&bindings, Control::Jump);
        let interact_key = menu_ui::binding_label(&bindings, Control::Interact);

        assert!(run_text.contains(&run_key) && run_text.to_ascii_lowercase().contains("toggle"));
        assert!(
            sprint_text.contains(&sprint_key) && sprint_text.to_ascii_lowercase().contains("hold")
        );
        assert!(
            dodge_text.contains(&dodge_key) && dodge_text.to_ascii_lowercase().contains("press")
        );
        assert!(jump_text.contains(&jump_key) && jump_text.to_ascii_lowercase().contains("press"));

        // Sprint-jump lists sprint before jump and emphasizes ground takeoff.
        let sprint_pos = sprint_jump_text
            .find(&sprint_key)
            .expect("sprint key present");
        let jump_pos = sprint_jump_text.find(&jump_key).expect("jump key present");
        assert!(sprint_pos < jump_pos, "sprint must appear before jump");
        assert!(sprint_jump_text.contains("ground"));
        assert!(sprint_jump_text.contains("before takeoff"));
        assert_eq!(
            recovery_text,
            "Stop moving to recover stamina\nWalk, not run to recover slowly"
        );
        assert_eq!(
            format_tip_text(
                &tip(RECOVERY_TIP, TipPriority::Recovery, &[Control::Forward]),
                &bindings
            ),
            "Stop moving to recover stamina\nWalk, not run to recover slowly"
        );
        assert!(rest_text.contains(&interact_key), "got: {rest_text}");
        assert!(rest_text.contains("heal"), "got: {rest_text}");
        assert!(
            rest_text.contains("spend or keep points"),
            "got: {rest_text}"
        );
        assert!(
            rest_text.contains("Only Sleep and Save"),
            "got: {rest_text}"
        );
    }

    #[test]
    fn secondary_mouse_long_and_unbound_labels_resolve_at_display_time() {
        let mut bindings = Keybinds::default();

        // Secondary-only mouse binding shows when primary is cleared.
        bindings.apply_config(
            Control::Sprint,
            None,
            Some(Binding::Mouse(MouseButton::Right)),
        );
        let secondary_mouse = format_tip_text(
            &tip(SPRINT_TIP, TipPriority::Normal, &[Control::Sprint]),
            &bindings,
        );
        assert!(
            secondary_mouse.contains("Right click"),
            "got: {secondary_mouse}"
        );
        assert!(!secondary_mouse.contains("None"));

        // Long mouse button label is preserved verbatim without truncation.
        bindings.apply_config(
            Control::Dodge,
            Some(Binding::Mouse(MouseButton::Other(12))),
            None,
        );
        let long_label = format_tip_text(
            &tip(DODGE_TIP, TipPriority::Normal, &[Control::Dodge]),
            &bindings,
        );
        assert!(long_label.contains("Mouse Other(12)"), "got: {long_label}");

        // Unbound controls describe the action and never display "None".
        for control in [
            Control::ToggleRun,
            Control::Sprint,
            Control::Dodge,
            Control::Jump,
            Control::Lantern,
            Control::Forward,
            Control::Interact,
        ] {
            bindings.apply_config(control, None, None);
        }
        let cases = [
            tip(RUN_TIP, TipPriority::Normal, &[Control::ToggleRun]),
            tip(SPRINT_TIP, TipPriority::Normal, &[Control::Sprint]),
            tip(DODGE_TIP, TipPriority::Normal, &[Control::Dodge]),
            tip(JUMP_TIP, TipPriority::Normal, &[Control::Jump]),
            tip(
                super::super::lantern_tips::LANTERN_TIP_ID,
                TipPriority::Normal,
                &[Control::Lantern],
            ),
            tip(
                SPRINT_JUMP_TIP,
                TipPriority::Normal,
                &[Control::Sprint, Control::Jump],
            ),
            tip(
                super::super::sleep::REST_TIP_ID,
                TipPriority::Normal,
                &[Control::Interact],
            ),
        ];
        for req in cases {
            let text = format_tip_text(&req, &bindings);
            assert!(
                !text.contains("None"),
                "unbound tip must not print None: {text}"
            );
            assert!(
                text.contains("Settings"),
                "unbound tip should point to Settings: {text}"
            );
        }

        // The lantern tip names its bound key and, unbound, still names the lantern.
        bindings.apply_config(Control::Lantern, Some(Binding::Key(KeyCode::KeyL)), None);
        let lantern_bound = format_tip_text(
            &tip(
                super::super::lantern_tips::LANTERN_TIP_ID,
                TipPriority::Normal,
                &[Control::Lantern],
            ),
            &bindings,
        );
        assert!(
            lantern_bound.contains("lantern"),
            "bound lantern tip must name the lantern: {lantern_bound}"
        );
        bindings.apply_config(Control::Lantern, None, None);
        let lantern_unbound = format_tip_text(
            &tip(
                super::super::lantern_tips::LANTERN_TIP_ID,
                TipPriority::Normal,
                &[Control::Lantern],
            ),
            &bindings,
        );
        assert!(
            lantern_unbound.to_ascii_lowercase().contains("lantern"),
            "unbound lantern tip must name the lantern: {lantern_unbound}"
        );

        // Mixed sprint-jump: one bound, one unbound.
        bindings.apply_config(Control::Jump, Some(Binding::Key(KeyCode::KeyJ)), None);
        let mixed = format_tip_text(
            &tip(
                SPRINT_JUMP_TIP,
                TipPriority::Normal,
                &[Control::Sprint, Control::Jump],
            ),
            &bindings,
        );
        assert!(mixed.contains("J"), "got: {mixed}");
        assert!(mixed.contains("Sprint unbound"), "got: {mixed}");
        assert!(!mixed.contains("None"), "got: {mixed}");
    }

    #[test]
    fn mid_lesson_rebind_updates_text_without_restarting_timer() {
        let mut app = popup_app();
        request(
            &mut app,
            tip(
                SPRINT_JUMP_TIP,
                TipPriority::Normal,
                &[Control::Sprint, Control::Jump],
            ),
        );
        app.update();
        let defaults = Keybinds::default();
        let sprint_default = menu_ui::binding_label(&defaults, Control::Sprint);
        let jump_default = menu_ui::binding_label(&defaults, Control::Jump);
        let (initial, opacity) = displayed_popup(app.world_mut()).expect("popup visible");
        assert!(initial.contains(&sprint_default) && initial.contains(&jump_default));
        assert!((opacity - 1.0).abs() < f32::EPSILON);

        // Burn most of the reading opportunity before opening Settings.
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 1.2);
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        assert_eq!(displayed_popup(app.world_mut()), None);

        // Rebind Sprint to a mouse button and Jump to a secondary key.
        {
            let mut bindings = app.world_mut().resource_mut::<Keybinds>();
            bindings.apply_config(
                Control::Sprint,
                Some(Binding::Mouse(MouseButton::Back)),
                None,
            );
            bindings.apply_config(Control::Jump, None, Some(Binding::Key(KeyCode::KeyK)));
        }
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS);
        assert_eq!(displayed_popup(app.world_mut()), None);

        // Closing Settings resumes with the new bindings and only the
        // pre-interruption time remaining.
        *app.world_mut().resource_mut::<SettingsMenu>() = SettingsMenu::default();
        app.update();
        let (resumed, _) = displayed_popup(app.world_mut()).expect("popup resumed");
        assert!(
            resumed.contains("Mouse Back") && resumed.contains("K"),
            "got: {resumed}"
        );

        advance_seconds(&mut app, 1.5);
        assert_eq!(
            displayed_popup(app.world_mut()),
            None,
            "rebinding behind Settings must not restart the tip timer"
        );
    }

    #[test]
    fn menu_and_dialogue_hide_popup_and_resume_then_recovery_replaces_and_timeout_fades() {
        let mut app = popup_app();
        request(
            &mut app,
            tip(JUMP_TIP, TipPriority::Normal, &[Control::Jump]),
        );
        app.update();
        assert!(displayed_popup(app.world_mut()).is_some());

        // Dialogue hides the popup without leaving an empty box.
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Wait a moment.");
        app.update();
        assert_eq!(displayed_popup(app.world_mut()), None);
        *app.world_mut().resource_mut::<Dialogue>() = Dialogue::default();
        app.update();
        assert!(displayed_popup(app.world_mut()).is_some());

        // Player menu hides the popup and resumes afterward.
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Quest);
        app.update();
        assert_eq!(displayed_popup(app.world_mut()), None);
        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert!(displayed_popup(app.world_mut()).is_some());

        // Recovery waits for the jump tip's minimum hold before replacing it,
        // and retiring recovery holds it for its own minimum window before restoring jump.
        request(&mut app, tip(RECOVERY_TIP, TipPriority::Recovery, &[]));
        app.update();
        let jump_key = menu_ui::binding_label(&Keybinds::default(), Control::Jump);
        let (held_jump, _) = displayed_popup(app.world_mut()).expect("jump tip holds");
        assert!(held_jump.contains(&jump_key));
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        let (recovery_text, _) = displayed_popup(app.world_mut()).expect("recovery visible");
        assert_eq!(
            recovery_text,
            "Stop moving to recover stamina\nWalk, not run to recover slowly"
        );
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire(RECOVERY_TIP);
        app.update();
        assert!(displayed_popup(app.world_mut()).is_some());
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        let (restored, _) = displayed_popup(app.world_mut()).expect("jump tip restored");
        assert!(restored.contains(&jump_key));

        // Advancing into the final fade-out window lowers opacity below 1.0
        // before retirement hides the panel completely with no input required.
        // Jump already spent its minimum hold window before recovery took over.
        let jump_left_to_fade =
            TIP_VISIBLE_SECONDS - TIP_MIN_VISIBLE_SECONDS - TIP_FADE_OUT_SECONDS * 0.5 - 0.1;
        advance_seconds(&mut app, jump_left_to_fade);
        let (_, fading_alpha) = displayed_popup(app.world_mut()).expect("still fading out");
        assert!(
            fading_alpha > 0.0 && fading_alpha < 1.0,
            "expected partial fade opacity, got {fading_alpha}"
        );

        advance_seconds(&mut app, TIP_FADE_OUT_SECONDS);
        assert_eq!(displayed_popup(app.world_mut()), None);
    }

    #[test]
    fn popup_ignores_picking_wraps_and_clears_lower_hud_and_prompt() {
        let mut app = popup_app();
        app.update();
        let world = app.world_mut();

        let (row_node, row_pick) = world
            .query_filtered::<(&Node, &Pickable), With<TutorialPopupRow>>()
            .single(world)
            .expect("popup row");
        assert_eq!(*row_pick, Pickable::IGNORE);
        assert_eq!(row_node.bottom, px(TUTORIAL_POPUP_BOTTOM_PX));

        let lower_hud_top = STATUS_BAR_BOTTOM_PX + STATUS_BAR_STACK_HEIGHT_PX;
        assert!(
            TUTORIAL_POPUP_BOTTOM_PX > lower_hud_top,
            "popup ({TUTORIAL_POPUP_BOTTOM_PX}) must sit above pool bars and flank icons ({lower_hud_top})"
        );
        // Compact 640x704 viewport must fit the wrapped panel with both side margins.
        const {
            assert!(TUTORIAL_POPUP_MAX_WIDTH_PX + 2.0 * TUTORIAL_POPUP_SIDE_MARGIN_PX <= 640.0);
        }

        let (panel_node, panel_pick) = world
            .query_filtered::<(&Node, &Pickable), With<TutorialPopupPanel>>()
            .single(world)
            .expect("popup panel");
        assert_eq!(*panel_pick, Pickable::IGNORE);
        assert_eq!(panel_node.max_width, px(TUTORIAL_POPUP_MAX_WIDTH_PX));

        let (label_pick, label_layout) = world
            .query_filtered::<(&Pickable, &TextLayout), With<TutorialPopupLabel>>()
            .single(world)
            .expect("popup label");
        assert_eq!(*label_pick, Pickable::IGNORE);
        assert_eq!(label_layout.linebreak, LineBreak::NoWrap);

        let (layout, text_pick) = world
            .query_filtered::<(&TextLayout, &Pickable), With<TutorialPopupText>>()
            .single(world)
            .expect("popup text");
        assert_eq!(*text_pick, Pickable::IGNORE);
        assert_eq!(layout.linebreak, LineBreak::WordBoundary);
    }

    #[test]
    fn hidden_frames_do_not_mark_popup_components_changed_and_retirement_hides_it() {
        let mut app = popup_app();
        app.update();
        app.update();

        let (row_entity, text_entity) = {
            let world = app.world_mut();
            let row = world
                .query_filtered::<Entity, With<TutorialPopupRow>>()
                .single(world)
                .expect("popup row");
            let text = world
                .query_filtered::<Entity, With<TutorialPopupText>>()
                .single(world)
                .expect("popup text");
            (row, text)
        };
        let row_tick = |app: &App| {
            app.world()
                .entity(row_entity)
                .get_ref::<Node>()
                .expect("row node")
                .last_changed()
        };
        let text_tick = |app: &App| {
            app.world()
                .entity(text_entity)
                .get_ref::<Text>()
                .expect("popup text")
                .last_changed()
        };

        let before_row_tick = row_tick(&app);
        let before_text_tick = text_tick(&app);
        app.update();
        app.update();
        assert_eq!(
            row_tick(&app),
            before_row_tick,
            "idle hidden frames must not mark TutorialPopupRow Node changed"
        );
        assert_eq!(
            text_tick(&app),
            before_text_tick,
            "idle hidden frames must not mark TutorialPopupText changed"
        );

        // Showing and then retiring the only visible tip keeps it through its
        // minimum hold before hiding the panel and clearing its text.
        request(
            &mut app,
            tip(JUMP_TIP, TipPriority::Normal, &[Control::Jump]),
        );
        app.update();
        assert!(displayed_popup(app.world_mut()).is_some());

        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire(JUMP_TIP);
        app.update();
        assert!(displayed_popup(app.world_mut()).is_some());
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        assert_eq!(displayed_popup(app.world_mut()), None);
        assert_eq!(
            app.world().get::<Node>(row_entity).expect("row").display,
            Display::None
        );
        assert!(
            app.world()
                .get::<Text>(text_entity)
                .expect("text")
                .0
                .is_empty(),
            "retired tip must clear popup text"
        );

        // Subsequent hidden frames after retirement stay clean as well.
        let retired_row_tick = row_tick(&app);
        let retired_text_tick = text_tick(&app);
        app.update();
        assert_eq!(row_tick(&app), retired_row_tick);
        assert_eq!(text_tick(&app), retired_text_tick);
    }
}
