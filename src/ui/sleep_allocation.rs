//! Pending-rest attribute allocation screen (#739).
//!
//! Runs as a dedicated step inside [`GameState::SleepMenu`] backed by the
//! transient [`AttributeAllocationDraft`] model from #738. Opening, editing,
//! undoing, resetting, or cancelling never mutates live `AttributeRanks`,
//! `CharacterProgress`, pools, save files, or the respawn clock. Confirm and
//! Spend Later resolve the draft into a [`ValidatedAllocation`] and continue
//! the chosen sleep action (`Sleep` or `Sleep and Save`), while Cancel or
//! Escape returns to the bed choices without sleeping.

use super::{
    menu_ui::{
        BUTTON, DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, PANEL, SELECTED, binding_label,
        binding_labels, button, column, interaction_modal, menu_direction, scroll_hovered,
        scroll_row_into_view, scrollable_pane, set_display,
    },
    mono_text_style,
    sleep::{ChosenAction, SleepMenuStage},
    text_style,
};
use crate::{
    GameState,
    attributes::{
        AllocationOutcome, AttributeAllocationDraft, AttributeId, MAX_RANK, ValidatedAllocation,
    },
    controls::{Control, Keybinds},
};
use bevy::{
    ecs::schedule::ApplyDeferred,
    input::mouse::AccumulatedMouseScroll,
    picking::hover::PickingInteraction,
    prelude::*,
    ui::{FocusPolicy, RelativeCursorPosition, UiGlobalTransform, UiSystems},
    window::PrimaryWindow,
};
use strum::VariantArray;

/// Viewport width below which the allocation body switches from two side-by-side
/// panes to a stacked vertical layout so long effect previews and rows stay
/// readable without horizontal cramping (e.g. 640x704 compact layouts).
pub(crate) const COMPACT_LAYOUT_WIDTH_PX: f32 = 820.0;

const MODAL_MAX_WIDTH_PX: f32 = 960.0;
const MODAL_MAX_HEIGHT_PX: f32 = 724.0;
const STEP_BUTTON_SIZE_PX: f32 = 34.0;
const RANK_READOUT_MIN_WIDTH_PX: f32 = 128.0;

const ROW_IDLE_BG: Color = Color::srgb(0.024, 0.052, 0.072);
const ROW_HOVER_BG: Color = Color::srgb(0.050, 0.125, 0.165);
const ROW_SELECTED_BG: Color = Color::srgb(0.070, 0.165, 0.215);
const CARD_BG: Color = Color::srgb(0.028, 0.062, 0.084);
const POINTS_BOX_BG: Color = Color::srgb(0.045, 0.095, 0.125);
const POINTS_ACTIVE_BORDER: Color = Color::srgb(0.92, 0.78, 0.38);
const ACTION_SAVE_BG: Color = Color::srgb(0.055, 0.145, 0.175);
const ACTION_SAVE_BORDER: Color = Color::srgb(0.36, 0.78, 0.88);
const ACTION_SLEEP_BG: Color = Color::srgb(0.115, 0.090, 0.050);
const ACTION_SLEEP_BORDER: Color = Color::srgb(0.86, 0.68, 0.36);
const STEP_HOVER_BG: Color = Color::srgb(0.16, 0.36, 0.43);
const STEP_PRESSED_BG: Color = Color::srgb(0.22, 0.48, 0.56);
const CONFIRM_BG: Color = Color::srgb(0.075, 0.195, 0.185);
const SPEND_LATER_BG: Color = Color::srgb(0.080, 0.165, 0.215);
const DISABLED_BORDER: Color = Color::srgba(0.35, 0.42, 0.48, 0.28);
const DISABLED_TEXT: Color = Color::srgba(0.55, 0.60, 0.65, 0.48);
const TEXT_PRIMARY: Color = Color::srgb(0.84, 0.93, 0.96);
const TEXT_MUTED: Color = Color::srgb(0.58, 0.72, 0.78);
const TEXT_HIGHLIGHT: Color = Color::srgb(1.0, 0.88, 0.45);
const TEXT_WARNING: Color = Color::srgb(0.98, 0.72, 0.38);
const TEXT_NEXT_RANK: Color = Color::srgb(0.56, 0.88, 0.94);

fn styled_text(size: f32, color: Color) -> (TextFont, TextColor) {
    let (font, _) = text_style(size);
    (font, TextColor(color))
}

/// Sleep action carried into the pending allocation step so the player always
/// sees whether confirming or spending later will update the checkpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SleepChoice {
    #[allow(
        dead_code,
        reason = "constructed by #739 tests, desktop capture, and the #740 plain-Sleep hookup"
    )]
    Sleep,
    #[default]
    SleepAndSave,
}

impl SleepChoice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep",
            Self::SleepAndSave => "Sleep and Save",
        }
    }

    pub(crate) fn action_banner(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep  ·  Does not save checkpoint",
            Self::SleepAndSave => "Sleep and Save  ·  Updates checkpoint",
        }
    }
}

/// Footer actions available on the sleep allocation screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationAction {
    Confirm,
    SpendLater,
    Reset,
    Cancel,
}

const FOOTER_ACTIONS: [AllocationAction; 4] = [
    AllocationAction::Confirm,
    AllocationAction::SpendLater,
    AllocationAction::Reset,
    AllocationAction::Cancel,
];

impl AllocationAction {
    fn label(self) -> &'static str {
        match self {
            Self::Confirm => "Confirm",
            Self::SpendLater => "Spend Later",
            Self::Reset => "Reset",
            Self::Cancel => "Cancel [Esc]",
        }
    }
}

/// Keyboard focus target on the sleep allocation screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationFocus {
    Attribute(AttributeId),
    Action(AllocationAction),
}

/// Clickable UI controls on the sleep allocation screen.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationControl {
    SelectAttribute(AttributeId),
    DecreaseAttribute(AttributeId),
    IncreaseAttribute(AttributeId),
    Action(AllocationAction),
}

/// Resolution produced when the player finishes the sleep allocation step.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "decision fields are consumed by the bed commit flow (#740) and verified in #739 tests"
)]
pub(crate) struct SleepAllocationDecision {
    pub(crate) action: SleepChoice,
    pub(crate) outcome: AllocationOutcome,
    pub(crate) allocation: Option<ValidatedAllocation>,
}

/// Message emitted whenever the sleep allocation step resolves (`Confirm`,
/// `SpendLater`, or `Cancel`), for bed commit systems (#740) and tests.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub(crate) struct SleepAllocationResolved(
    #[allow(
        dead_code,
        reason = "payload is consumed by the bed commit flow (#740) and verified in #739 tests"
    )]
    pub(crate) SleepAllocationDecision,
);

/// Active transient allocation state while the sleep allocation step is open.
struct AllocationSession {
    session_id: u64,
    action: SleepChoice,
    draft: AttributeAllocationDraft,
    selected: AttributeId,
    focus: AllocationFocus,
    last_hovered: Option<AllocationControl>,
    /// True after the first hover observation establishes a baseline under any
    /// stationary pointer left over from clicking the bed menu.
    hover_initialized: bool,
    feedback: Option<String>,
    revision: u64,
    scroll_focused_row: bool,
    reset_preview_scroll: bool,
}

impl AllocationSession {
    fn new(session_id: u64, action: SleepChoice, draft: AttributeAllocationDraft) -> Self {
        Self {
            session_id,
            action,
            draft,
            selected: AttributeId::VARIANTS[0],
            // Start focus on Spend Later so skipping is a single obvious
            // keyboard or pointer action from entry while the preview pane
            // already displays the first attribute without requiring hover.
            focus: AllocationFocus::Action(AllocationAction::SpendLater),
            last_hovered: None,
            hover_initialized: false,
            feedback: None,
            revision: 1,
            scroll_focused_row: false,
            reset_preview_scroll: true,
        }
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn select_attribute(&mut self, id: AttributeId, from_keyboard: bool) {
        let changed_selection = self.selected != id;
        let changed_focus = self.focus != AllocationFocus::Attribute(id);
        self.selected = id;
        self.focus = AllocationFocus::Attribute(id);
        if changed_selection {
            self.feedback = None;
            self.reset_preview_scroll = true;
        }
        if from_keyboard {
            self.scroll_focused_row = true;
        }
        if changed_selection || changed_focus {
            self.touch();
        }
    }

    fn focus_action(&mut self, action: AllocationAction) {
        let target = AllocationFocus::Action(action);
        if self.focus != target {
            self.focus = target;
            self.touch();
        }
    }

    fn increase(&mut self, id: AttributeId) {
        let changed_selection = self.selected != id;
        self.selected = id;
        self.focus = AllocationFocus::Attribute(id);
        if changed_selection {
            self.reset_preview_scroll = true;
        }
        match self.draft.increase(id) {
            Ok(()) => self.feedback = None,
            Err(error) => self.feedback = Some(error.to_string()),
        }
        self.touch();
    }

    fn decrease(&mut self, id: AttributeId) {
        let changed_selection = self.selected != id;
        self.selected = id;
        self.focus = AllocationFocus::Attribute(id);
        if changed_selection {
            self.reset_preview_scroll = true;
        }
        match self.draft.decrease(id) {
            Ok(()) => self.feedback = None,
            Err(error) => self.feedback = Some(error.to_string()),
        }
        self.touch();
    }

    fn reset(&mut self) {
        if self.draft.has_changes() {
            self.draft.reset();
            self.feedback = Some("Draft reset to starting ranks for this rest.".into());
        } else {
            self.feedback = Some("No draft changes to reset.".into());
        }
        self.touch();
    }
}

/// Resource owning the sleep allocation step inside [`GameState::SleepMenu`].
///
/// The active draft is transient and cleared on exit from `SleepMenu`; the
/// resolved [`SleepAllocationDecision`] stays readable through `Sleeping` until
/// `Playing` resumes or a new allocation opens.
#[derive(Resource, Default)]
pub(crate) struct SleepAllocation {
    session: Option<AllocationSession>,
    /// Monotonic session counter so reopening back-to-back never collides with
    /// the UI's last rendered `(session_id, revision)` token.
    next_session_id: u64,
    /// True during the frame the screen opened so the opening input cannot
    /// immediately activate a choice on the new screen.
    opened_this_frame: bool,
    /// True during the frame the screen closed back to bed choices so Cancel or
    /// Escape cannot also dismiss `SleepMenu` on the same frame.
    closed_this_frame: bool,
    last_decision: Option<SleepAllocationDecision>,
}

#[allow(
    dead_code,
    reason = "open/inspection entry points are used by #739 tests, desktop capture, and the #740 bed hookup"
)]
impl SleepAllocation {
    /// Open the sleep allocation step for the chosen sleep action and pending
    /// rest draft. Clears any prior decision and suppresses same-frame input.
    pub(crate) fn open(&mut self, action: SleepChoice, draft: AttributeAllocationDraft) {
        self.next_session_id = self.next_session_id.wrapping_add(1).max(1);
        self.session = Some(AllocationSession::new(self.next_session_id, action, draft));
        self.opened_this_frame = true;
        self.closed_this_frame = false;
        self.last_decision = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn accepts_input(&self) -> bool {
        self.session.is_some() && !self.opened_this_frame
    }

    /// True while the allocation screen owns `SleepMenu` input or just closed
    /// on this frame, preventing bed-choice input bleed.
    pub(crate) fn blocks_bed_menu(&self) -> bool {
        self.session.is_some() || self.closed_this_frame
    }

    pub(crate) fn clear_session(&mut self) {
        self.session = None;
        self.opened_this_frame = false;
        self.closed_this_frame = false;
    }

    pub(crate) fn clear_decision(&mut self) {
        self.last_decision = None;
    }

    pub(crate) fn last_decision(&self) -> Option<&SleepAllocationDecision> {
        self.last_decision.as_ref()
    }

    pub(crate) fn action(&self) -> Option<SleepChoice> {
        self.session.as_ref().map(|session| session.action)
    }

    pub(crate) fn draft(&self) -> Option<&AttributeAllocationDraft> {
        self.session.as_ref().map(|session| &session.draft)
    }

    pub(crate) fn selected_attribute(&self) -> Option<AttributeId> {
        self.session.as_ref().map(|session| session.selected)
    }

    pub(crate) fn focus(&self) -> Option<AllocationFocus> {
        self.session.as_ref().map(|session| session.focus)
    }

    pub(crate) fn feedback(&self) -> Option<&str> {
        self.session
            .as_ref()
            .and_then(|session| session.feedback.as_deref())
    }

    fn resolve(
        &mut self,
        outcome: AllocationOutcome,
        chosen: &mut ChosenAction,
        resolved: &mut MessageWriter<SleepAllocationResolved>,
        next: &mut NextState<GameState>,
    ) {
        let Some(session) = self.session.take() else {
            return;
        };
        let action = session.action;
        let allocation = session.draft.resolve(outcome);
        let decision = SleepAllocationDecision {
            action,
            outcome,
            allocation,
        };
        self.last_decision = Some(decision.clone());
        resolved.write(SleepAllocationResolved(decision));
        self.opened_this_frame = false;
        match outcome {
            AllocationOutcome::Confirm | AllocationOutcome::SpendLater => {
                chosen.set_choice(action);
                next.set(GameState::Sleeping);
            }
            AllocationOutcome::Cancel => {
                self.closed_this_frame = true;
            }
        }
    }
}

/// Root modal overlay for the sleep allocation screen, exposed for compact
/// layout verification and desktop captures.
#[derive(Component)]
pub(crate) struct SleepAllocationScreen;

#[derive(Component)]
struct AllocationPanel;

#[derive(Component)]
struct AllocationBody;

#[derive(Component)]
pub(crate) struct AttributeListPane;

#[derive(Component)]
pub(crate) struct PreviewPane;

#[derive(Component)]
struct ActionBadge;

#[derive(Component)]
struct PointsBox;

#[derive(Component)]
struct NextRankCard;

#[derive(Component)]
struct UnspendableNote;

#[derive(Component)]
struct AttributeRow(AttributeId);

#[derive(Component)]
struct ControlLabel(AllocationControl);

#[derive(Component)]
enum AllocationText {
    ActionBanner,
    AvailablePoints,
    PointsDetail,
    RowRank(AttributeId),
    PreviewTitle,
    PreviewPurpose,
    PreviewRank,
    PreviewBeforeLabel,
    PreviewBeforeEffects,
    PreviewAfterLabel,
    PreviewAfterEffects,
    PreviewNextLabel,
    PreviewNextEffects,
    PreviewIncreaseStatus,
    PreviewUndoStatus,
    FooterStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavInput {
    Cancel,
    Vertical(isize),
    Horizontal(isize),
    Activate,
}

/// Pure vertical focus step between the attribute rows and the footer action bar.
fn step_vertical(current: AllocationFocus, direction: isize) -> AllocationFocus {
    let variants = AttributeId::VARIANTS;
    match current {
        AllocationFocus::Attribute(id) => {
            let index = usize::from(id);
            if direction > 0 {
                if index + 1 < variants.len() {
                    AllocationFocus::Attribute(variants[index + 1])
                } else {
                    AllocationFocus::Action(AllocationAction::Confirm)
                }
            } else if index > 0 {
                AllocationFocus::Attribute(variants[index - 1])
            } else {
                AllocationFocus::Action(AllocationAction::SpendLater)
            }
        }
        AllocationFocus::Action(_) => {
            if direction > 0 {
                AllocationFocus::Attribute(variants[0])
            } else {
                AllocationFocus::Attribute(variants[variants.len() - 1])
            }
        }
    }
}

/// Pure horizontal focus step across the footer action buttons with wrap-around.
fn step_footer_action(current: AllocationAction, direction: isize) -> AllocationAction {
    let index = FOOTER_ACTIONS
        .iter()
        .position(|&action| action == current)
        .unwrap_or(0);
    let index = isize::try_from(index).expect("footer action index fits in isize");
    let len = isize::try_from(FOOTER_ACTIONS.len()).expect("footer action count fits in isize");
    let next = (index + direction).rem_euclid(len);
    FOOTER_ACTIONS[usize::try_from(next).expect("wrapped footer index is non-negative")]
}

fn read_nav_input(bindings: &Keybinds, keys: &ButtonInput<KeyCode>) -> Option<NavInput> {
    if keys.just_pressed(KeyCode::Escape) {
        return Some(NavInput::Cancel);
    }
    let vertical = menu_direction(bindings, keys);
    if vertical != 0 {
        return Some(NavInput::Vertical(vertical));
    }
    if bindings.just_pressed(Control::MenuLeft, keys) {
        return Some(NavInput::Horizontal(-1));
    }
    if bindings.just_pressed(Control::MenuRight, keys) {
        return Some(NavInput::Horizontal(1));
    }
    if bindings.just_pressed(Control::MenuAction, keys) {
        return Some(NavInput::Activate);
    }
    None
}

/// Format a row's current and proposed rank readout for the monospace font
/// (`IBM Plex Mono`, which covers the `→` arrow glyph).
pub(crate) fn format_row_rank(draft: &AttributeAllocationDraft, id: AttributeId) -> String {
    let start = draft.starting_rank(id);
    let proposed = draft.proposed_rank(id);
    let added = draft.added(id);
    if added > 0 && proposed >= MAX_RANK {
        format!("{start} → {proposed} (+{added} MAX)")
    } else if added > 0 {
        format!("{start} → {proposed} (+{added})")
    } else if proposed >= MAX_RANK {
        format!("{start} (MAX)")
    } else {
        start.to_string()
    }
}

/// Format the selected attribute's rank headline for the monospace font.
fn format_preview_rank(draft: &AttributeAllocationDraft, id: AttributeId) -> String {
    let preview = draft.preview(id);
    if preview.added > 0 && preview.proposed_rank >= MAX_RANK {
        format!(
            "Rank {} → {}  (+{} this rest, MAX)",
            preview.starting_rank, preview.proposed_rank, preview.added
        )
    } else if preview.added > 0 {
        format!(
            "Rank {} → {}  (+{} this rest)",
            preview.starting_rank, preview.proposed_rank, preview.added
        )
    } else if preview.proposed_rank >= MAX_RANK {
        format!("Rank {}  (Maximum rank)", preview.starting_rank)
    } else {
        format!("Rank {}  (no draft change)", preview.starting_rank)
    }
}

fn format_points_detail(draft: &AttributeAllocationDraft) -> String {
    if draft.remaining_points() > 0 && !draft.can_spend_any() {
        format!(
            "All attributes at max rank ({MAX_RANK})  ·  {} banked",
            draft.available_points()
        )
    } else if draft.spent_points() > 0 {
        format!(
            "{} allocated this rest  ·  {} total available",
            draft.spent_points(),
            draft.available_points()
        )
    } else if draft.remaining_points() == 0 {
        format!("All {} points allocated", draft.available_points())
    } else {
        format!(
            "{} total available  ·  Spend now or choose Spend Later",
            draft.available_points()
        )
    }
}

fn format_footer_status(session: &AllocationSession) -> (String, Color) {
    if let Some(feedback) = &session.feedback {
        return (feedback.clone(), TEXT_WARNING);
    }
    let draft = &session.draft;
    let action = session.action.label();
    if draft.has_changes() {
        let spent = draft.spent_points();
        let plural = if spent == 1 { "" } else { "s" };
        let remaining = draft.remaining_points();
        (
            format!(
                "Confirm applies +{spent} rank{plural} and banks {remaining} remaining for {action}. Spend Later discards edits and banks all {}.",
                draft.available_points()
            ),
            TEXT_MUTED,
        )
    } else {
        (
            format!(
                "Spend Later keeps all {} points banked and continues to {action}.",
                draft.available_points()
            ),
            TEXT_MUTED,
        )
    }
}

fn next_rank_description(draft: &AttributeAllocationDraft, id: AttributeId) -> Option<String> {
    draft.can_increase(id).ok()?;
    let next_rank = draft.proposed_rank(id).checked_add(1)?;
    let next_ranks = draft.proposed_ranks().with_rank(id, next_rank);
    Some(next_ranks.effects().describe(id))
}

fn increase_status(draft: &AttributeAllocationDraft, id: AttributeId) -> (String, Color) {
    match draft.can_increase(id) {
        Ok(()) => (
            format!(
                "Increase available: 1 point raises rank to {}.",
                draft.proposed_rank(id) + 1
            ),
            TEXT_MUTED,
        ),
        Err(error) => (format!("Increase unavailable: {error}."), TEXT_WARNING),
    }
}

fn undo_status(draft: &AttributeAllocationDraft, id: AttributeId) -> (String, Color) {
    match draft.can_decrease(id) {
        Ok(()) => {
            let added = draft.added(id);
            let plural = if added == 1 { "" } else { "s" };
            (
                format!(
                    "Undo available: lowers draft rank by 1 ({added} rank{plural} added this rest)."
                ),
                TEXT_MUTED,
            )
        }
        Err(error) => (format!("Undo unavailable: {error}."), TEXT_MUTED),
    }
}

/// Register the sleep allocation resources, messages, and systems within
/// [`super::sleep::SleepPlugin`].
pub(super) fn register(app: &mut App) {
    app.init_resource::<SleepAllocation>()
        .add_message::<SleepAllocationResolved>()
        .add_systems(OnExit(GameState::SleepMenu), clear_session)
        .add_systems(
            Update,
            navigate
                .in_set(SleepMenuStage::AllocationInput)
                .run_if(in_state(GameState::SleepMenu)),
        )
        .add_systems(
            Update,
            (
                sync_screen,
                ApplyDeferred,
                update_layout,
                select_hovered,
                refresh_screen,
                style_controls,
            )
                .chain()
                .in_set(SleepMenuStage::SyncUi)
                .run_if(in_state(GameState::SleepMenu)),
        )
        .add_systems(
            PostUpdate,
            scroll_panes
                .after(UiSystems::Layout)
                .run_if(in_state(GameState::SleepMenu)),
        )
        .add_systems(Last, clear_frame_latches)
        .add_systems(OnEnter(GameState::Playing), clear_decision);
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    mut allocation: ResMut<SleepAllocation>,
    mut chosen: ResMut<ChosenAction>,
    mut resolved: MessageWriter<SleepAllocationResolved>,
) {
    if *state.get() != GameState::SleepMenu
        || !matches!(*next, NextState::Unchanged)
        || !allocation.accepts_input()
    {
        return;
    }
    let Some(input) = read_nav_input(&bindings, &keys) else {
        return;
    };
    match input {
        NavInput::Cancel => {
            allocation.resolve(
                AllocationOutcome::Cancel,
                &mut chosen,
                &mut resolved,
                &mut next,
            );
        }
        NavInput::Vertical(direction) => {
            if let Some(session) = allocation.session.as_mut() {
                match step_vertical(session.focus, direction) {
                    AllocationFocus::Attribute(id) => session.select_attribute(id, true),
                    AllocationFocus::Action(action) => session.focus_action(action),
                }
            }
        }
        NavInput::Horizontal(direction) => {
            if let Some(session) = allocation.session.as_mut() {
                match session.focus {
                    AllocationFocus::Attribute(id) => {
                        if direction > 0 {
                            session.increase(id);
                        } else {
                            session.decrease(id);
                        }
                    }
                    AllocationFocus::Action(action) => {
                        session.focus_action(step_footer_action(action, direction));
                    }
                }
            }
        }
        NavInput::Activate => {
            let Some(focus) = allocation.session.as_ref().map(|session| session.focus) else {
                return;
            };
            match focus {
                AllocationFocus::Attribute(id) => {
                    if let Some(session) = allocation.session.as_mut() {
                        session.increase(id);
                    }
                }
                AllocationFocus::Action(action) => {
                    activate_action(
                        action,
                        &mut allocation,
                        &mut chosen,
                        &mut resolved,
                        &mut next,
                    );
                }
            }
        }
    }
}

fn activate_action(
    action: AllocationAction,
    allocation: &mut SleepAllocation,
    chosen: &mut ChosenAction,
    resolved: &mut MessageWriter<SleepAllocationResolved>,
    next: &mut NextState<GameState>,
) {
    match action {
        AllocationAction::Confirm => {
            allocation.resolve(AllocationOutcome::Confirm, chosen, resolved, next);
        }
        AllocationAction::SpendLater => {
            allocation.resolve(AllocationOutcome::SpendLater, chosen, resolved, next);
        }
        AllocationAction::Reset => {
            if let Some(session) = allocation.session.as_mut() {
                session.reset();
            }
        }
        AllocationAction::Cancel => {
            allocation.resolve(AllocationOutcome::Cancel, chosen, resolved, next);
        }
    }
}

fn click(
    mut event: On<PointerClick>,
    controls: Query<&AllocationControl>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    mut allocation: ResMut<SleepAllocation>,
    mut chosen: ResMut<ChosenAction>,
    mut resolved: MessageWriter<SleepAllocationResolved>,
) {
    let Ok(&control) = controls.get(event.entity) else {
        return;
    };
    event.propagate(false);
    if *state.get() != GameState::SleepMenu
        || event.button != PointerButton::Primary
        || !matches!(*next, NextState::Unchanged)
        || !allocation.accepts_input()
    {
        return;
    }
    match control {
        AllocationControl::SelectAttribute(id) => {
            if let Some(session) = allocation.session.as_mut() {
                session.select_attribute(id, false);
            }
        }
        AllocationControl::DecreaseAttribute(id) => {
            if let Some(session) = allocation.session.as_mut() {
                session.decrease(id);
            }
        }
        AllocationControl::IncreaseAttribute(id) => {
            if let Some(session) = allocation.session.as_mut() {
                session.increase(id);
            }
        }
        AllocationControl::Action(action) => {
            if let Some(session) = allocation.session.as_mut() {
                session.focus_action(action);
            }
            activate_action(
                action,
                &mut allocation,
                &mut chosen,
                &mut resolved,
                &mut next,
            );
        }
    }
}

fn sync_screen(
    mut commands: Commands,
    allocation: Res<SleepAllocation>,
    next: Res<NextState<GameState>>,
    bindings: Res<Keybinds>,
    screens: Query<Entity, With<SleepAllocationScreen>>,
) {
    if allocation.is_open() {
        if screens.is_empty() {
            spawn_screen(&mut commands, &bindings);
        }
    } else if !matches!(*next, NextState::Pending(GameState::Sleeping)) {
        // When Confirm or Spend Later queues `Sleeping`, let
        // `DespawnOnExit(GameState::SleepMenu)` despawn the screen on the next
        // frame as the sleep fade starts instead of flashing an empty frame.
        for entity in &screens {
            commands.entity(entity).despawn();
        }
    }
}

fn spawn_screen(commands: &mut Commands, bindings: &Keybinds) {
    commands
        .spawn((
            SleepAllocationScreen,
            interaction_modal(GameState::SleepMenu),
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    AllocationPanel,
                    Node {
                        width: percent(94),
                        max_width: px(MODAL_MAX_WIDTH_PX),
                        height: percent(90),
                        max_height: px(MODAL_MAX_HEIGHT_PX),
                        padding: UiRect::all(px(14)),
                        row_gap: px(8),
                        border: UiRect::all(px(1)),
                        ..column()
                    },
                    BorderColor::all(MENU_IDLE_BORDER),
                    BackgroundColor(PANEL),
                ))
                .with_children(|panel| {
                    spawn_header(panel);
                    panel
                        .spawn((
                            AllocationBody,
                            Node {
                                flex_grow: 1.0,
                                min_height: px(0),
                                min_width: px(0),
                                width: percent(100),
                                flex_direction: FlexDirection::Row,
                                column_gap: px(12),
                                ..default()
                            },
                        ))
                        .with_children(|body| {
                            spawn_attribute_list(body);
                            spawn_preview_pane(body);
                        });
                    spawn_footer(panel, bindings);
                });
        });
}

fn spawn_header(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn(Node {
            width: percent(100),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(12),
            row_gap: px(8),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|header| {
            header
                .spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    min_width: px(0),
                    ..default()
                })
                .with_children(|left| {
                    left.spawn((
                        Text::new("Allocate Attribute Points"),
                        text_style(22.0),
                        Pickable::IGNORE,
                    ));
                    left.spawn((
                        ActionBadge,
                        Node {
                            padding: UiRect::axes(px(10), px(4)),
                            border: UiRect::all(px(1)),
                            align_self: AlignSelf::FlexStart,
                            ..default()
                        },
                        BorderColor::all(ACTION_SAVE_BORDER),
                        BackgroundColor(ACTION_SAVE_BG),
                        Pickable::IGNORE,
                    ))
                    .with_child((
                        AllocationText::ActionBanner,
                        Text::default(),
                        text_style(14.0),
                        Pickable::IGNORE,
                    ));
                });
            header
                .spawn((
                    PointsBox,
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexEnd,
                        row_gap: px(2),
                        padding: UiRect::axes(px(12), px(8)),
                        border: UiRect::all(px(1)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BorderColor::all(POINTS_ACTIVE_BORDER),
                    BackgroundColor(POINTS_BOX_BG),
                    Pickable::IGNORE,
                ))
                .with_children(|points| {
                    points.spawn((
                        AllocationText::AvailablePoints,
                        Text::default(),
                        mono_text_style(19.0),
                        Pickable::IGNORE,
                    ));
                    points.spawn((
                        AllocationText::PointsDetail,
                        Text::default(),
                        text_style(12.5),
                        Pickable::IGNORE,
                    ));
                });
        });
}

fn spawn_attribute_list(body: &mut ChildSpawnerCommands) {
    body.spawn((AttributeListPane, scrollable_pane(percent(56))))
        .insert(Node {
            width: percent(56),
            min_width: px(0),
            min_height: px(0),
            padding: UiRect::all(px(10)),
            row_gap: px(6),
            overflow: Overflow::scroll_y(),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|pane| {
            for &id in AttributeId::VARIANTS {
                spawn_attribute_row(pane, id);
            }
        });
}

fn spawn_attribute_row(pane: &mut ChildSpawnerCommands, id: AttributeId) {
    pane.spawn((
        AttributeRow(id),
        AllocationControl::SelectAttribute(id),
        Node {
            width: percent(100),
            min_width: px(0),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(10),
            padding: UiRect::axes(px(10), px(6)),
            border: UiRect::all(px(1)),
            ..default()
        },
        FocusPolicy::Pass,
        BorderColor::all(MENU_IDLE_BORDER),
        BackgroundColor(ROW_IDLE_BG),
    ))
    .observe(click)
    .with_children(|row| {
        row.spawn((
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|info| {
            info.spawn((Text::new(id.name()), text_style(16.0), Pickable::IGNORE));
            info.spawn((
                Text::new(id.purpose()),
                styled_text(12.5, TEXT_MUTED),
                Pickable::IGNORE,
            ));
        });
        row.spawn(Node {
            align_items: AlignItems::Center,
            column_gap: px(6),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|controls| {
            controls.spawn((
                AllocationText::RowRank(id),
                Text::default(),
                mono_text_style(14.5),
                TextLayout::justify(Justify::Right),
                Node {
                    min_width: px(RANK_READOUT_MIN_WIDTH_PX),
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            spawn_step_button(controls, AllocationControl::DecreaseAttribute(id), "-");
            spawn_step_button(controls, AllocationControl::IncreaseAttribute(id), "+");
        });
    });
}

fn spawn_step_button(
    parent: &mut ChildSpawnerCommands,
    control: AllocationControl,
    symbol: &'static str,
) {
    parent
        .spawn((
            control,
            Node {
                min_width: px(STEP_BUTTON_SIZE_PX),
                min_height: px(STEP_BUTTON_SIZE_PX),
                padding: UiRect::axes(px(8), px(2)),
                border: UiRect::all(px(1)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            FocusPolicy::Pass,
            BorderColor::all(MENU_IDLE_BORDER),
            BackgroundColor(BUTTON),
        ))
        .observe(click)
        .with_child((
            ControlLabel(control),
            Text::new(symbol),
            mono_text_style(18.0),
            Pickable::IGNORE,
        ));
}

fn spawn_preview_pane(body: &mut ChildSpawnerCommands) {
    body.spawn((PreviewPane, scrollable_pane(percent(44))))
        .insert(Node {
            width: percent(44),
            min_width: px(0),
            min_height: px(0),
            padding: UiRect::all(px(10)),
            row_gap: px(6),
            overflow: Overflow::scroll_y(),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|pane| {
            pane.spawn((
                Node {
                    width: percent(100),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Baseline,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(10),
                    row_gap: px(2),
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|top| {
                top.spawn((
                    AllocationText::PreviewTitle,
                    Text::default(),
                    text_style(19.0),
                    Pickable::IGNORE,
                ));
                top.spawn((
                    AllocationText::PreviewRank,
                    Text::default(),
                    mono_text_style(14.5),
                    Pickable::IGNORE,
                ));
            });
            pane.spawn((
                AllocationText::PreviewPurpose,
                Text::default(),
                styled_text(13.5, TEXT_MUTED),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            pane.spawn((
                Text::new("Permanent morning effects (meals expire overnight)"),
                styled_text(12.0, TEXT_MUTED),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            spawn_effect_card(
                pane,
                AllocationText::PreviewBeforeLabel,
                AllocationText::PreviewBeforeEffects,
                14.5,
            );
            spawn_effect_card(
                pane,
                AllocationText::PreviewAfterLabel,
                AllocationText::PreviewAfterEffects,
                14.5,
            );
            pane.spawn((
                NextRankCard,
                Node {
                    width: percent(100),
                    min_width: px(0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    padding: UiRect::axes(px(10), px(6)),
                    border: UiRect::all(px(1)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BorderColor::all(DISABLED_BORDER),
                BackgroundColor(CARD_BG),
                Pickable::IGNORE,
            ))
            .with_children(|card| {
                card.spawn((
                    AllocationText::PreviewNextLabel,
                    Text::default(),
                    styled_text(12.0, TEXT_MUTED),
                    Pickable::IGNORE,
                ));
                card.spawn((
                    AllocationText::PreviewNextEffects,
                    Text::default(),
                    styled_text(13.5, TEXT_NEXT_RANK),
                    Pickable::IGNORE,
                ));
            });
            pane.spawn((
                AllocationText::PreviewIncreaseStatus,
                Text::default(),
                text_style(13.0),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            pane.spawn((
                AllocationText::PreviewUndoStatus,
                Text::default(),
                text_style(12.5),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
            pane.spawn((
                UnspendableNote,
                Text::new(
                    "All attributes are at maximum rank. Confirm or Spend Later keeps remaining points banked.",
                ),
                styled_text(13.0, TEXT_WARNING),
                Node {
                    display: Display::None,
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
        });
}

fn spawn_effect_card(
    pane: &mut ChildSpawnerCommands,
    label_marker: AllocationText,
    value_marker: AllocationText,
    value_size: f32,
) {
    pane.spawn((
        Node {
            width: percent(100),
            min_width: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            padding: UiRect::axes(px(10), px(6)),
            border: UiRect::all(px(1)),
            flex_shrink: 0.0,
            ..default()
        },
        BorderColor::all(MENU_IDLE_BORDER),
        BackgroundColor(CARD_BG),
        Pickable::IGNORE,
    ))
    .with_children(|card| {
        card.spawn((
            label_marker,
            Text::default(),
            styled_text(12.0, TEXT_MUTED),
            Pickable::IGNORE,
        ));
        card.spawn((
            value_marker,
            Text::default(),
            text_style(value_size),
            Pickable::IGNORE,
        ));
    });
}

fn spawn_footer(panel: &mut ChildSpawnerCommands, bindings: &Keybinds) {
    let up = binding_label(bindings, Control::MenuUp);
    let down = binding_label(bindings, Control::MenuDown);
    let left = binding_label(bindings, Control::MenuLeft);
    let right = binding_label(bindings, Control::MenuRight);
    let action = binding_labels(bindings, Control::MenuAction);

    panel
        .spawn(Node {
            width: percent(100),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|footer| {
            footer.spawn((
                AllocationText::FooterStatus,
                Text::default(),
                text_style(14.0),
                Pickable::IGNORE,
            ));
            footer
                .spawn(Node {
                    width: percent(100),
                    align_items: AlignItems::Center,
                    column_gap: px(10),
                    row_gap: px(8),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                })
                .with_children(|bar| {
                    for action in FOOTER_ACTIONS {
                        let control = AllocationControl::Action(action);
                        bar.spawn((control, button(), BorderColor::all(MENU_IDLE_BORDER)))
                            .insert(Node {
                                min_height: px(38),
                                min_width: px(112),
                                padding: UiRect::axes(px(14), px(8)),
                                border: UiRect::all(px(1)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                flex_shrink: 0.0,
                                ..default()
                            })
                            .observe(click)
                            .with_child((
                                ControlLabel(control),
                                Text::new(action.label()),
                                text_style(16.0),
                                Pickable::IGNORE,
                            ));
                    }
                });
            footer.spawn((
                Text::new(format!(
                    "[{up} / {down}] Move   [{left} / {right}] - / + Rank or Action   [{action}] Activate   [Esc] Back to Bed"
                )),
                styled_text(13.0, TEXT_MUTED),
                Pickable::IGNORE,
            ));
        });
}

fn update_layout(
    screens: Query<(&Node, &ComputedNode), With<SleepAllocationScreen>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut panel: Query<
        &mut Node,
        (
            With<AllocationPanel>,
            Without<SleepAllocationScreen>,
            Without<AllocationBody>,
            Without<AttributeListPane>,
            Without<PreviewPane>,
        ),
    >,
    mut body: Query<
        &mut Node,
        (
            With<AllocationBody>,
            Without<SleepAllocationScreen>,
            Without<AllocationPanel>,
            Without<AttributeListPane>,
            Without<PreviewPane>,
        ),
    >,
    mut list_pane: Query<
        &mut Node,
        (
            With<AttributeListPane>,
            Without<SleepAllocationScreen>,
            Without<AllocationPanel>,
            Without<AllocationBody>,
            Without<PreviewPane>,
        ),
    >,
    mut preview_pane: Query<
        &mut Node,
        (
            With<PreviewPane>,
            Without<SleepAllocationScreen>,
            Without<AllocationPanel>,
            Without<AllocationBody>,
            Without<AttributeListPane>,
        ),
    >,
) {
    let Ok((screen_node, screen_computed)) = screens.single() else {
        return;
    };
    let effective_width = if screen_computed.size().x > 0.0 {
        screen_computed.size().x * screen_computed.inverse_scale_factor()
    } else if let Val::Px(width) = screen_node.width {
        width
    } else if let Ok(window) = windows.single() {
        window.width()
    } else {
        MODAL_MAX_WIDTH_PX
    };
    let compact = effective_width < COMPACT_LAYOUT_WIDTH_PX;
    let target_direction = if compact {
        FlexDirection::Column
    } else {
        FlexDirection::Row
    };

    if let Ok(mut panel_node) = panel.single_mut() {
        let target_height = if compact { percent(95) } else { percent(90) };
        if panel_node.height != target_height {
            panel_node.height = target_height;
            panel_node.padding = if compact {
                UiRect::all(px(10))
            } else {
                UiRect::all(px(14))
            };
        }
    }
    if let Ok(mut body_node) = body.single_mut()
        && body_node.flex_direction != target_direction
    {
        body_node.flex_direction = target_direction;
        body_node.column_gap = if compact { px(0) } else { px(12) };
        body_node.row_gap = if compact { px(6) } else { px(0) };
    }
    if let Ok(mut list_node) = list_pane.single_mut() {
        let target_width = if compact { percent(100) } else { percent(56) };
        if list_node.width != target_width {
            list_node.width = target_width;
            list_node.height = if compact { Val::Auto } else { percent(100) };
            list_node.flex_grow = if compact { 0.88 } else { 0.0 };
            list_node.flex_basis = if compact { px(0) } else { Val::Auto };
        }
    }
    if let Ok(mut preview_node) = preview_pane.single_mut() {
        let target_width = if compact { percent(100) } else { percent(44) };
        if preview_node.width != target_width {
            preview_node.width = target_width;
            preview_node.height = if compact { Val::Auto } else { percent(100) };
            preview_node.flex_grow = if compact { 1.12 } else { 0.0 };
            preview_node.flex_basis = if compact { px(0) } else { Val::Auto };
        }
    }
}

fn select_hovered(
    mut allocation: ResMut<SleepAllocation>,
    controls: Query<(&AllocationControl, Option<&PickingInteraction>)>,
) {
    if !allocation.accepts_input() {
        return;
    }
    // Prefer specific +/- or footer action buttons over their containing row.
    let mut hovered_row = None;
    let mut hovered_button = None;
    for (&control, interaction) in &controls {
        if !matches!(
            interaction,
            Some(PickingInteraction::Hovered | PickingInteraction::Pressed)
        ) {
            continue;
        }
        match control {
            AllocationControl::SelectAttribute(_) => hovered_row = Some(control),
            AllocationControl::DecreaseAttribute(_)
            | AllocationControl::IncreaseAttribute(_)
            | AllocationControl::Action(_) => hovered_button = Some(control),
        }
    }
    let hovered = hovered_button.or(hovered_row);
    let Some(session) = allocation.session.as_ref() else {
        return;
    };
    if !session.hover_initialized {
        let Some(session) = allocation.session.as_mut() else {
            return;
        };
        session.last_hovered = hovered;
        session.hover_initialized = true;
        return;
    }
    if hovered == session.last_hovered {
        return;
    }
    let Some(session) = allocation.session.as_mut() else {
        return;
    };
    session.last_hovered = hovered;
    if let Some(control) = hovered {
        match control {
            AllocationControl::SelectAttribute(id)
            | AllocationControl::DecreaseAttribute(id)
            | AllocationControl::IncreaseAttribute(id) => {
                session.select_attribute(id, false);
            }
            AllocationControl::Action(action) => session.focus_action(action),
        }
    }
}

fn refresh_screen(
    allocation: Res<SleepAllocation>,
    mut last_rendered: Local<(u64, u64)>,
    mut texts: Query<(&AllocationText, &mut Text, &mut TextColor)>,
    mut action_badges: Query<
        (&mut BackgroundColor, &mut BorderColor),
        (With<ActionBadge>, Without<PointsBox>),
    >,
    mut points_boxes: Query<&mut BorderColor, (With<PointsBox>, Without<ActionBadge>)>,
    mut next_cards: Query<&mut Node, (With<NextRankCard>, Without<UnspendableNote>)>,
    mut unspendable_notes: Query<&mut Node, (With<UnspendableNote>, Without<NextRankCard>)>,
) {
    let Some(session) = allocation.session.as_ref() else {
        *last_rendered = (0, 0);
        return;
    };
    let token = (session.session_id, session.revision);
    if *last_rendered == token {
        return;
    }
    *last_rendered = token;

    let draft = &session.draft;
    let selected = session.selected;
    let preview = draft.preview(selected);
    let next_effects = next_rank_description(draft, selected);
    let (inc_status, inc_color) = increase_status(draft, selected);
    let (undo_text, undo_color) = undo_status(draft, selected);
    let (footer_text, footer_color) = format_footer_status(session);

    for (mut bg, mut border) in &mut action_badges {
        let (target_bg, target_border) = match session.action {
            SleepChoice::SleepAndSave => (ACTION_SAVE_BG, ACTION_SAVE_BORDER),
            SleepChoice::Sleep => (ACTION_SLEEP_BG, ACTION_SLEEP_BORDER),
        };
        bg.set_if_neq(BackgroundColor(target_bg));
        border.set_if_neq(BorderColor::all(target_border));
    }
    for mut border in &mut points_boxes {
        let color = if draft.can_spend_any() {
            POINTS_ACTIVE_BORDER
        } else {
            MENU_IDLE_BORDER
        };
        border.set_if_neq(BorderColor::all(color));
    }
    for mut node in &mut next_cards {
        set_display(&mut node, next_effects.is_some());
    }
    for mut node in &mut unspendable_notes {
        set_display(
            &mut node,
            draft.remaining_points() > 0 && !draft.can_spend_any(),
        );
    }

    for (marker, mut text, mut color) in &mut texts {
        let (value, target_color) = match *marker {
            AllocationText::ActionBanner => {
                (session.action.action_banner().to_string(), TEXT_PRIMARY)
            }
            AllocationText::AvailablePoints => (
                format!("Available Points: {}", draft.remaining_points()),
                if draft.remaining_points() > 0 {
                    TEXT_HIGHLIGHT
                } else {
                    TEXT_MUTED
                },
            ),
            AllocationText::PointsDetail => (format_points_detail(draft), TEXT_MUTED),
            AllocationText::RowRank(id) => (
                format_row_rank(draft, id),
                if draft.added(id) > 0 {
                    TEXT_HIGHLIGHT
                } else if draft.proposed_rank(id) >= MAX_RANK {
                    TEXT_WARNING
                } else {
                    TEXT_PRIMARY
                },
            ),
            AllocationText::PreviewTitle => (selected.name().to_string(), TEXT_PRIMARY),
            AllocationText::PreviewPurpose => (selected.purpose().to_string(), TEXT_MUTED),
            AllocationText::PreviewRank => (
                format_preview_rank(draft, selected),
                if preview.added > 0 {
                    TEXT_HIGHLIGHT
                } else if preview.proposed_rank >= MAX_RANK {
                    TEXT_WARNING
                } else {
                    TEXT_PRIMARY
                },
            ),
            AllocationText::PreviewBeforeLabel => (
                format!("Current (Rank {})", preview.starting_rank),
                TEXT_MUTED,
            ),
            AllocationText::PreviewBeforeEffects => (preview.before_description(), TEXT_PRIMARY),
            AllocationText::PreviewAfterLabel => (
                if preview.added > 0 {
                    format!(
                        "Proposed (Rank {}, +{})",
                        preview.proposed_rank, preview.added
                    )
                } else {
                    format!("Proposed (Rank {}, unchanged)", preview.proposed_rank)
                },
                if preview.added > 0 {
                    TEXT_HIGHLIGHT
                } else {
                    TEXT_MUTED
                },
            ),
            AllocationText::PreviewAfterEffects => (
                preview.after_description(),
                if preview.added > 0 {
                    TEXT_HIGHLIGHT
                } else {
                    TEXT_PRIMARY
                },
            ),
            AllocationText::PreviewNextLabel => (
                format!(
                    "Next rank (Rank {}, +1)",
                    preview.proposed_rank.saturating_add(1)
                ),
                TEXT_MUTED,
            ),
            AllocationText::PreviewNextEffects => {
                (next_effects.clone().unwrap_or_default(), TEXT_NEXT_RANK)
            }
            AllocationText::PreviewIncreaseStatus => (inc_status.clone(), inc_color),
            AllocationText::PreviewUndoStatus => (undo_text.clone(), undo_color),
            AllocationText::FooterStatus => (footer_text.clone(), footer_color),
        };
        text.set_if_neq(Text::new(value));
        color.set_if_neq(TextColor(target_color));
    }
}

fn style_controls(
    allocation: Res<SleepAllocation>,
    mut controls: Query<(
        &AllocationControl,
        Option<&PickingInteraction>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut labels: Query<(&ControlLabel, &mut TextColor)>,
) {
    let Some(session) = allocation.session.as_ref() else {
        return;
    };
    let draft = &session.draft;
    for (&control, interaction, mut bg, mut border) in &mut controls {
        let hovered = matches!(interaction, Some(PickingInteraction::Hovered));
        let pressed = matches!(interaction, Some(PickingInteraction::Pressed));
        let (target_bg, target_border) = match control {
            AllocationControl::SelectAttribute(id) => {
                let focused = session.focus == AllocationFocus::Attribute(id);
                let selected = session.selected == id;
                let bg_color = if selected {
                    ROW_SELECTED_BG
                } else if hovered || pressed {
                    ROW_HOVER_BG
                } else {
                    ROW_IDLE_BG
                };
                let border_color = if focused {
                    MENU_SELECTED_BORDER
                } else if selected {
                    ACTION_SAVE_BORDER
                } else {
                    MENU_IDLE_BORDER
                };
                (bg_color, border_color)
            }
            AllocationControl::DecreaseAttribute(id) => {
                step_button_colors(draft.can_decrease(id).is_ok(), hovered, pressed)
            }
            AllocationControl::IncreaseAttribute(id) => {
                step_button_colors(draft.can_increase(id).is_ok(), hovered, pressed)
            }
            AllocationControl::Action(action) => {
                let focused = session.focus == AllocationFocus::Action(action);
                let enabled = action != AllocationAction::Reset || draft.has_changes();
                let bg_color = if !enabled {
                    DISABLED
                } else if hovered || pressed {
                    SELECTED
                } else {
                    match action {
                        AllocationAction::Confirm => CONFIRM_BG,
                        AllocationAction::SpendLater => SPEND_LATER_BG,
                        AllocationAction::Reset | AllocationAction::Cancel => BUTTON,
                    }
                };
                let border_color = if focused {
                    MENU_SELECTED_BORDER
                } else if !enabled {
                    DISABLED_BORDER
                } else if action == AllocationAction::SpendLater {
                    ACTION_SAVE_BORDER
                } else {
                    MENU_IDLE_BORDER
                };
                (bg_color, border_color)
            }
        };
        bg.set_if_neq(BackgroundColor(target_bg));
        border.set_if_neq(BorderColor::all(target_border));
    }
    for (label, mut color) in &mut labels {
        let enabled = match label.0 {
            AllocationControl::DecreaseAttribute(id) => draft.can_decrease(id).is_ok(),
            AllocationControl::IncreaseAttribute(id) => draft.can_increase(id).is_ok(),
            AllocationControl::Action(AllocationAction::Reset) => draft.has_changes(),
            AllocationControl::SelectAttribute(_) | AllocationControl::Action(_) => true,
        };
        color.set_if_neq(TextColor(if enabled {
            TEXT_PRIMARY
        } else {
            DISABLED_TEXT
        }));
    }
}

fn step_button_colors(enabled: bool, hovered: bool, pressed: bool) -> (Color, Color) {
    if !enabled {
        (DISABLED, DISABLED_BORDER)
    } else if pressed {
        (STEP_PRESSED_BG, MENU_SELECTED_BORDER)
    } else if hovered {
        (STEP_HOVER_BG, MENU_SELECTED_BORDER)
    } else {
        (SELECTED, MENU_IDLE_BORDER)
    }
}

fn scroll_panes(
    mut allocation: ResMut<SleepAllocation>,
    wheel: Option<Res<AccumulatedMouseScroll>>,
    mut list_panes: Query<
        (
            &ComputedNode,
            &UiGlobalTransform,
            &RelativeCursorPosition,
            &mut ScrollPosition,
        ),
        (With<AttributeListPane>, Without<PreviewPane>),
    >,
    mut preview_panes: Query<
        (&RelativeCursorPosition, &mut ScrollPosition),
        (With<PreviewPane>, Without<AttributeListPane>),
    >,
    rows: Query<(&AttributeRow, &ComputedNode, &UiGlobalTransform)>,
) {
    if !allocation.is_open() {
        return;
    }
    let delta_y = wheel.map_or(0.0, |scroll| scroll.delta.y);
    if delta_y != 0.0 {
        for (_, _, cursor, mut position) in &mut list_panes {
            scroll_hovered(delta_y, cursor, &mut position);
        }
        for (cursor, mut position) in &mut preview_panes {
            scroll_hovered(delta_y, cursor, &mut position);
        }
    }

    let (wants_row_scroll, wants_preview_reset, focus) = match allocation.session.as_ref() {
        Some(session) => (
            session.scroll_focused_row,
            session.reset_preview_scroll,
            session.focus,
        ),
        None => return,
    };
    if wants_preview_reset {
        for (_, mut position) in &mut preview_panes {
            position.0.y = 0.0;
        }
        if let Some(session) = allocation.session.as_mut() {
            session.reset_preview_scroll = false;
        }
    }
    if wants_row_scroll
        && let AllocationFocus::Attribute(id) = focus
        && let Ok((list, list_transform, _, mut position)) = list_panes.single_mut()
        && list.size() != Vec2::ZERO
        && let Some((_, row, row_transform)) = rows
            .iter()
            .find(|(marker, node, _)| marker.0 == id && node.size() != Vec2::ZERO)
    {
        scroll_row_into_view(list, list_transform, &mut position, row, row_transform);
        if let Some(session) = allocation.session.as_mut() {
            session.scroll_focused_row = false;
        }
    }
}

fn clear_frame_latches(mut allocation: ResMut<SleepAllocation>) {
    if allocation.opened_this_frame || allocation.closed_this_frame {
        allocation.opened_this_frame = false;
        allocation.closed_this_frame = false;
    }
}

fn clear_session(mut allocation: ResMut<SleepAllocation>) {
    if allocation.is_open() || allocation.opened_this_frame || allocation.closed_this_frame {
        allocation.clear_session();
    }
}

fn clear_decision(mut allocation: ResMut<SleepAllocation>) {
    if allocation.last_decision.is_some() {
        allocation.clear_decision();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::{AllocationError, AttributeRanks},
        combat::{Health, Uumma},
        controls::Binding,
        food::{Meal, MealEffects, PoolBonus},
        headless::playing_game,
        headless_harness::{open_sleep_menu, tap_key},
        interaction::pointer_click,
        level::Level,
        player::{CharacterProgress, PlayerWorldExt, Stamina},
        save::{
            ActiveBed, Bed, CheckpointBed, RespawnClock, RunSave, STARTING_TENT_BED, SaveAtBed,
            SaveSlot, SleepWithoutSaving,
        },
        ui::{
            MONO_FONT,
            sleep::{SleepChoiceModal, SleepPlugin},
            tutorial::TutorialTips,
        },
    };
    use bevy::{
        input::mouse::MouseScrollUnit, math::Affine2, state::app::StatesPlugin,
        ui::UiGlobalTransform,
    };

    fn allocation_test_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SleepPlugin))
            .insert_state(GameState::SleepMenu)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<ActiveBed>()
            .add_message::<SaveAtBed>()
            .add_message::<SleepWithoutSaving>();
        let bed = app
            .world_mut()
            .spawn((Bed, CheckpointBed(STARTING_TENT_BED)))
            .id();
        app.world_mut().resource_mut::<ActiveBed>().0 = Some(bed);
        let window = app.world_mut().spawn(Window::default()).id();
        let camera = app.world_mut().spawn_empty().id();
        app.update();
        (app, window, camera)
    }

    fn press_once(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn control_entity(app: &mut App, target: AllocationControl) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &AllocationControl)>()
            .iter(world)
            .find_map(|(entity, &control)| (control == target).then_some(entity))
            .unwrap_or_else(|| panic!("missing allocation control {target:?}"))
    }

    fn click_control(app: &mut App, window: Entity, camera: Entity, target: AllocationControl) {
        let entity = control_entity(app, target);
        app.world_mut()
            .trigger(pointer_click(entity, window, camera));
        app.update();
    }

    fn all_shown_texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect()
    }

    fn open_staged(app: &mut App, action: SleepChoice, ranks: AttributeRanks, points: u32) {
        let draft = AttributeAllocationDraft::new(ranks, points).expect("valid test draft");
        app.world_mut()
            .resource_mut::<SleepAllocation>()
            .open(action, draft);
        app.update();
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum InputMode {
        ReboundKeyboard,
        Pointer,
    }

    struct InputDriver {
        mode: InputMode,
        window: Entity,
        camera: Entity,
        up: KeyCode,
        down: KeyCode,
        left: KeyCode,
        right: KeyCode,
        action: KeyCode,
    }

    impl InputDriver {
        fn new(app: &mut App, mode: InputMode, window: Entity, camera: Entity) -> Self {
            let driver = Self {
                mode,
                window,
                camera,
                up: KeyCode::KeyI,
                down: KeyCode::KeyK,
                left: KeyCode::KeyJ,
                right: KeyCode::KeyL,
                action: KeyCode::KeyU,
            };
            if mode == InputMode::ReboundKeyboard {
                let mut binds = app.world_mut().resource_mut::<Keybinds>();
                for (control, key) in [
                    (Control::MenuUp, driver.up),
                    (Control::MenuDown, driver.down),
                    (Control::MenuLeft, driver.left),
                    (Control::MenuRight, driver.right),
                    (Control::MenuAction, driver.action),
                ] {
                    binds.apply_config(control, Some(Binding::Key(key)), None);
                }
            }
            driver
        }

        fn focus_attribute(&self, app: &mut App, target: AttributeId) {
            match self.mode {
                InputMode::ReboundKeyboard => {
                    let target_index = usize::from(target);
                    let current = app.world().resource::<SleepAllocation>().focus();
                    let start_index = match current {
                        Some(AllocationFocus::Attribute(id)) => usize::from(id),
                        _ => {
                            press_once(app, self.down);
                            0
                        }
                    };
                    if start_index < target_index {
                        for _ in start_index..target_index {
                            press_once(app, self.down);
                        }
                    } else {
                        for _ in target_index..start_index {
                            press_once(app, self.up);
                        }
                    }
                }
                InputMode::Pointer => {
                    click_control(
                        app,
                        self.window,
                        self.camera,
                        AllocationControl::SelectAttribute(target),
                    );
                }
            }
        }

        fn increase(&self, app: &mut App, id: AttributeId) {
            match self.mode {
                InputMode::ReboundKeyboard => {
                    self.focus_attribute(app, id);
                    press_once(app, self.right);
                }
                InputMode::Pointer => {
                    click_control(
                        app,
                        self.window,
                        self.camera,
                        AllocationControl::IncreaseAttribute(id),
                    );
                }
            }
        }

        fn decrease(&self, app: &mut App, id: AttributeId) {
            match self.mode {
                InputMode::ReboundKeyboard => {
                    self.focus_attribute(app, id);
                    press_once(app, self.left);
                }
                InputMode::Pointer => {
                    click_control(
                        app,
                        self.window,
                        self.camera,
                        AllocationControl::DecreaseAttribute(id),
                    );
                }
            }
        }

        /// Trigger a footer action on the current frame without advancing past
        /// `StateTransition` so callers can inspect the resolve frame directly.
        fn trigger_action(&self, app: &mut App, target: AllocationAction) {
            match self.mode {
                InputMode::ReboundKeyboard => {
                    let current = app.world().resource::<SleepAllocation>().focus();
                    let current_action = match current {
                        Some(AllocationFocus::Action(action)) => action,
                        Some(AllocationFocus::Attribute(_)) => {
                            self.focus_attribute(app, AttributeId::VARIANTS[0]);
                            press_once(app, self.up);
                            AllocationAction::SpendLater
                        }
                        None => return,
                    };
                    let mut focus = current_action;
                    while focus != target {
                        press_once(app, self.right);
                        focus = step_footer_action(focus, 1);
                    }
                    press_once(app, self.action);
                }
                InputMode::Pointer => {
                    let entity = control_entity(app, AllocationControl::Action(target));
                    app.world_mut()
                        .trigger(pointer_click(entity, self.window, self.camera));
                    app.update();
                }
            }
        }
    }

    fn choice_modal_display(app: &mut App) -> Display {
        let world = app.world_mut();
        world
            .query_filtered::<&Node, With<SleepChoiceModal>>()
            .single(world)
            .expect("bed choice modal exists in SleepMenu")
            .display
    }

    fn assert_sleep_decision(
        app: &mut App,
        expected_action: SleepChoice,
        expected_outcome: AllocationOutcome,
        expected_ranks: &AttributeRanks,
        expected_spent: u32,
        expected_remaining: u32,
    ) {
        if *app.world().resource::<State<GameState>>().get() == GameState::SleepMenu {
            // Confirming/skipping on the resolve frame must keep the bed choice
            // modal hidden and leave the allocation screen up until `Sleeping`
            // enters, so neither the bed menu nor a blank frame flashes.
            assert_eq!(
                choice_modal_display(app),
                Display::None,
                "bed choices must stay hidden on the resolve frame before Sleeping"
            );
            assert_eq!(
                app.world_mut()
                    .query_filtered::<Entity, With<SleepAllocationScreen>>()
                    .iter(app.world())
                    .count(),
                1,
                "allocation screen must stay mounted until Sleeping enters"
            );
            app.update();
        }
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Sleeping
        );
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<SleepAllocationScreen>>()
                .iter(app.world())
                .count(),
            0,
            "entering Sleeping must despawn the allocation screen"
        );
        assert_eq!(
            app.world().resource::<ChosenAction>().choice(),
            Some(expected_action)
        );
        let decision = app
            .world()
            .resource::<SleepAllocation>()
            .last_decision()
            .expect("resolution must record a decision");
        assert_eq!(decision.action, expected_action);
        assert_eq!(decision.outcome, expected_outcome);
        let validated = decision
            .allocation
            .as_ref()
            .expect("Confirm/SpendLater must yield a validated allocation");
        assert_eq!(validated.ranks(), expected_ranks);
        assert_eq!(validated.spent_points(), expected_spent);
        assert_eq!(validated.remaining_points(), expected_remaining);
    }

    fn return_to_sleep_menu(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::SleepMenu);
        app.update();
    }

    fn exercise_edit_reset_confirm_and_skip(
        app: &mut App,
        driver: &InputDriver,
        starting: &AttributeRanks,
    ) {
        open_staged(app, SleepChoice::SleepAndSave, starting.clone(), 3);
        driver.increase(app, AttributeId::Vitality);
        if driver.mode == InputMode::ReboundKeyboard {
            // Verify MenuAction also increases a focused attribute.
            press_once(app, driver.action);
        } else {
            driver.increase(app, AttributeId::Vitality);
        }
        driver.increase(app, AttributeId::Endurance);
        // Empty-budget increase (and for pointer, ensures propagate(false) keeps error feedback).
        driver.increase(app, AttributeId::Focus);
        assert_eq!(
            app.world().resource::<SleepAllocation>().feedback(),
            Some(AllocationError::NoPointsRemaining.to_string().as_str())
        );
        // Undo Endurance, then verify undoing a non-draft rank reports NoDraftIncrease.
        driver.decrease(app, AttributeId::Endurance);
        driver.decrease(app, AttributeId::Endurance);
        assert_eq!(
            app.world().resource::<SleepAllocation>().feedback(),
            Some(
                AllocationError::NoDraftIncrease(AttributeId::Endurance)
                    .to_string()
                    .as_str()
            )
        );
        // Blocked rank cap reports AttributeAtMaxRank.
        driver.increase(app, AttributeId::Strength);
        assert_eq!(
            app.world().resource::<SleepAllocation>().feedback(),
            Some(
                AllocationError::AttributeAtMaxRank(AttributeId::Strength)
                    .to_string()
                    .as_str()
            )
        );
        // Reset restores starting ranks (preserving confirmed ranks above baseline) and full budget.
        driver.trigger_action(app, AllocationAction::Reset);
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("Reset keeps the allocation screen open");
        assert_eq!(draft.proposed_ranks(), *starting);
        assert_eq!(draft.remaining_points(), 3);

        // Partial spend (+1 Focus) and Confirm carrying remaining 2 points forward.
        driver.increase(app, AttributeId::Focus);
        driver.trigger_action(app, AllocationAction::Confirm);
        let expected_partial = starting
            .clone()
            .with_rank(AttributeId::Focus, starting.rank(AttributeId::Focus) + 1);
        assert_sleep_decision(
            app,
            SleepChoice::SleepAndSave,
            AllocationOutcome::Confirm,
            &expected_partial,
            1,
            2,
        );

        // Spend Later after editing discards edits and continues plain Sleep.
        return_to_sleep_menu(app);
        open_staged(app, SleepChoice::Sleep, starting.clone(), 3);
        driver.increase(app, AttributeId::Vitality);
        driver.trigger_action(app, AllocationAction::SpendLater);
        assert_sleep_decision(
            app,
            SleepChoice::Sleep,
            AllocationOutcome::SpendLater,
            starting,
            0,
            3,
        );
    }

    #[test]
    fn keyboard_and_pointer_controls_support_edits_undo_reset_confirm_skip_and_cancel() {
        let starting = AttributeRanks::default()
            .with_rank(AttributeId::Vitality, 18)
            .with_rank(AttributeId::Endurance, 14)
            .with_rank(AttributeId::Strength, MAX_RANK);

        for mode in [InputMode::ReboundKeyboard, InputMode::Pointer] {
            let (mut app, window, camera) = allocation_test_app();
            let driver = InputDriver::new(&mut app, mode, window, camera);

            // Single-action Spend Later from entry for both sleep choices.
            for choice in [SleepChoice::Sleep, SleepChoice::SleepAndSave] {
                open_staged(&mut app, choice, starting.clone(), 4);
                assert_eq!(
                    app.world().resource::<SleepAllocation>().focus(),
                    Some(AllocationFocus::Action(AllocationAction::SpendLater)),
                    "initial focus must land on Spend Later for a single-action skip"
                );
                if mode == InputMode::ReboundKeyboard {
                    press_once(&mut app, driver.action);
                } else {
                    driver.trigger_action(&mut app, AllocationAction::SpendLater);
                }
                assert_sleep_decision(
                    &mut app,
                    choice,
                    AllocationOutcome::SpendLater,
                    &starting,
                    0,
                    4,
                );
                return_to_sleep_menu(&mut app);
            }

            exercise_edit_reset_confirm_and_skip(&mut app, &driver, &starting);

            // Cancel button (and Escape for keyboard) returns to bed choices without sleeping.
            let cancel_paths: &[bool] = if mode == InputMode::ReboundKeyboard {
                &[false, true]
            } else {
                &[false]
            };
            for &via_escape in cancel_paths {
                return_to_sleep_menu(&mut app);
                open_staged(&mut app, SleepChoice::SleepAndSave, starting.clone(), 3);
                driver.increase(&mut app, AttributeId::Vitality);
                if via_escape {
                    press_once(&mut app, KeyCode::Escape);
                } else {
                    driver.trigger_action(&mut app, AllocationAction::Cancel);
                }
                assert!(!app.world().resource::<SleepAllocation>().is_open());
                assert_eq!(
                    *app.world().resource::<State<GameState>>().get(),
                    GameState::SleepMenu
                );
                assert_eq!(
                    choice_modal_display(&mut app),
                    Display::Flex,
                    "cancelling allocation must restore the bed choices"
                );
                let decision = app
                    .world()
                    .resource::<SleepAllocation>()
                    .last_decision()
                    .expect("cancel must record outcome");
                assert_eq!(decision.outcome, AllocationOutcome::Cancel);
                assert_eq!(decision.allocation, None);
            }
        }
    }

    #[test]
    fn opening_and_closing_inputs_do_not_bleed_into_adjacent_steps() {
        // Table over opening inputs (MenuAction key, Escape key, and same-frame PointerClick).
        for opening_key in [Some(KeyCode::Enter), Some(KeyCode::Escape), None] {
            let (mut app, window, camera) = allocation_test_app();
            let draft = AttributeAllocationDraft::new(AttributeRanks::default(), 3)
                .expect("valid test draft");
            app.world_mut()
                .resource_mut::<SleepAllocation>()
                .open(SleepChoice::SleepAndSave, draft);
            if let Some(key) = opening_key {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(key);
                app.update();
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .reset_all();
            } else {
                // First spawn while keeping `opened_this_frame` true to test a same-frame click.
                app.world_mut()
                    .resource_mut::<SleepAllocation>()
                    .opened_this_frame = false;
                app.update();
                let draft = AttributeAllocationDraft::new(AttributeRanks::default(), 3)
                    .expect("valid draft");
                app.world_mut()
                    .resource_mut::<SleepAllocation>()
                    .open(SleepChoice::SleepAndSave, draft);
                let spend_later = control_entity(
                    &mut app,
                    AllocationControl::Action(AllocationAction::SpendLater),
                );
                app.world_mut()
                    .trigger(pointer_click(spend_later, window, camera));
                app.update();
            }
            assert!(
                app.world().resource::<SleepAllocation>().is_open(),
                "opening input {opening_key:?} must not immediately resolve the screen"
            );
            assert!(
                app.world()
                    .resource::<SleepAllocation>()
                    .last_decision()
                    .is_none()
            );
            assert_eq!(
                *app.world().resource::<State<GameState>>().get(),
                GameState::SleepMenu
            );
        }

        // Stationary pointer resting over another button on open must not steal initial focus,
        // and Escape cancelling allocation must not also close SleepMenu to Playing on that frame.
        let (mut app, _, _) = allocation_test_app();
        open_staged(
            &mut app,
            SleepChoice::SleepAndSave,
            AttributeRanks::default(),
            3,
        );
        let confirm = control_entity(
            &mut app,
            AllocationControl::Action(AllocationAction::Confirm),
        );
        app.world_mut()
            .entity_mut(confirm)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world().resource::<SleepAllocation>().focus(),
            Some(AllocationFocus::Action(AllocationAction::SpendLater)),
            "a stationary pointer on entry must not steal initial Spend Later focus"
        );
        let agility_row = control_entity(
            &mut app,
            AllocationControl::SelectAttribute(AttributeId::Agility),
        );
        app.world_mut()
            .entity_mut(confirm)
            .insert(PickingInteraction::None);
        app.world_mut()
            .entity_mut(agility_row)
            .insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world()
                .resource::<SleepAllocation>()
                .selected_attribute(),
            Some(AttributeId::Agility),
            "moving the pointer to another control must update selection"
        );

        // Escape closes allocation back to bed choices without leaving SleepMenu on the same frame.
        press_once(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<SleepAllocation>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
        // Escape on the next frame now closes the bed menu cleanly to Playing.
        press_once(&mut app, KeyCode::Escape);
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );
    }

    fn assert_compact_list_scrolling(app: &mut App) {
        {
            let world = app.world_mut();
            let (mut pane_node, mut pane_transform, mut pane_cursor) = world
                .query_filtered::<(
                    &mut ComputedNode,
                    &mut UiGlobalTransform,
                    &mut RelativeCursorPosition,
                ), With<AttributeListPane>>()
                .single_mut(world)
                .expect("attribute list pane");
            pane_node.size = Vec2::new(560.0, 180.0);
            pane_node.inverse_scale_factor = 1.0;
            *pane_transform =
                UiGlobalTransform::from(Affine2::from_translation(Vec2::new(0.0, 90.0)));
            pane_cursor.cursor_over = true;
            pane_cursor.normalized = Some(Vec2::ZERO);

            for (row, mut row_node, mut row_transform) in world
                .query::<(&AttributeRow, &mut ComputedNode, &mut UiGlobalTransform)>()
                .iter_mut(world)
            {
                row_node.size = Vec2::new(540.0, 56.0);
                row_node.inverse_scale_factor = 1.0;
                let y = 30.0
                    + f32::from(u8::try_from(usize::from(row.0)).expect("7 attributes")) * 64.0;
                *row_transform =
                    UiGlobalTransform::from(Affine2::from_translation(Vec2::new(0.0, y)));
            }
        }
        // Step down to Charm (below the 180px viewport) -> scroll_panes brings Charm into view.
        for _ in 0..4 {
            press_once(app, KeyCode::ArrowDown);
        }
        let scrolled_y = app
            .world_mut()
            .query_filtered::<&ScrollPosition, With<AttributeListPane>>()
            .single(app.world())
            .expect("list scroll")
            .0
            .y;
        assert!(
            scrolled_y > 0.0,
            "keyboard focus on an off-screen attribute row must scroll the list pane, got {scrolled_y}"
        );
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .unit = MouseScrollUnit::Line;
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 2.0);
        app.update();
        let after_wheel_y = app
            .world_mut()
            .query_filtered::<&ScrollPosition, With<AttributeListPane>>()
            .single(app.world())
            .expect("list scroll")
            .0
            .y;
        assert!(
            after_wheel_y < scrolled_y,
            "mouse wheel up over the hovered list pane must scroll toward the top"
        );
    }

    #[test]
    fn normal_and_compact_layouts_render_previews_caps_glyphs_and_scroll_without_hover() {
        let (mut app, _, _) = allocation_test_app();
        let starting = AttributeRanks::default()
            .with_rank(AttributeId::Endurance, 14)
            .with_rank(AttributeId::Agility, 12)
            .with_rank(AttributeId::Strength, MAX_RANK);
        open_staged(&mut app, SleepChoice::SleepAndSave, starting.clone(), 24);

        // Normal desktop width uses side-by-side two-column layout.
        {
            let world = app.world_mut();
            let body = world
                .query_filtered::<&Node, With<AllocationBody>>()
                .single(world)
                .expect("allocation body");
            assert_eq!(body.flex_direction, FlexDirection::Row);
        }

        // Navigate to Agility, add 3 ranks, and verify purpose + long before/after effects
        // render without hover, using only font-safe glyphs (arrows restricted to MONO_FONT).
        for key in [
            KeyCode::ArrowDown,
            KeyCode::ArrowDown,
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::ArrowRight,
            KeyCode::ArrowRight,
        ] {
            press_once(&mut app, key);
        }
        let (preview, remaining) = {
            let draft = app
                .world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("draft");
            (
                draft.preview(AttributeId::Agility),
                draft.remaining_points(),
            )
        };
        let available_points_text = {
            let world = app.world_mut();
            world
                .query::<(&AllocationText, &Text)>()
                .iter(world)
                .find_map(|(marker, text)| {
                    matches!(marker, AllocationText::AvailablePoints).then(|| text.0.clone())
                })
                .expect("available points readout")
        };
        assert!(
            available_points_text.contains(&remaining.to_string()),
            "available points readout {available_points_text:?} must report {remaining}"
        );
        let texts = all_shown_texts(&mut app);
        assert!(
            texts
                .iter()
                .any(|t| t == SleepChoice::SleepAndSave.action_banner())
        );
        assert!(texts.iter().any(|t| t == &preview.before_description()));
        assert!(texts.iter().any(|t| t == &preview.after_description()));
        for &id in AttributeId::VARIANTS {
            assert!(
                texts.iter().any(|t| t == id.purpose()),
                "purpose for {} must be shown without hover",
                id.name()
            );
        }
        {
            let world = app.world_mut();
            for (text, font) in world.query::<(&Text, &TextFont)>().iter(world) {
                if text.0.contains('→') {
                    assert_eq!(
                        font.font,
                        MONO_FONT.into(),
                        "arrow glyphs must use IBM Plex Mono (Exo 2 lacks them): {:?}",
                        text.0
                    );
                }
            }
        }

        // Compact 640x704 width switches to stacked column layout and scrolls overflowing rows.
        {
            let world = app.world_mut();
            let mut screen = world
                .query_filtered::<&mut Node, With<SleepAllocationScreen>>()
                .single_mut(world)
                .expect("allocation screen");
            screen.width = px(640);
            screen.height = px(704);
        }
        app.update();
        {
            let world = app.world_mut();
            let body = world
                .query_filtered::<&Node, With<AllocationBody>>()
                .single(world)
                .expect("allocation body");
            assert_eq!(body.flex_direction, FlexDirection::Column);
        }

        assert_compact_list_scrolling(&mut app);

        // Completely unspendable balance (all ranks at MAX_RANK with remaining points) shows warning.
        let all_capped = AttributeRanks::from_array([MAX_RANK; AttributeId::VARIANTS.len()]);
        open_staged(&mut app, SleepChoice::Sleep, all_capped, 7);
        let unspendable_display = app
            .world_mut()
            .query_filtered::<&Node, With<UnspendableNote>>()
            .single(app.world())
            .expect("unspendable note")
            .display;
        assert_eq!(unspendable_display, Display::Flex);
    }

    #[test]
    fn screen_works_with_tutorials_disabled_and_never_mutates_live_state_files_or_day() {
        let mut app = playing_game();

        // Disable tutorial popups and seed banked points + an active meal on the live player.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(false);
        let starting_ranks = AttributeRanks::default().with_rank(AttributeId::Vitality, 13);
        let live_progress = CharacterProgress {
            level: Level::new(4).expect("valid test level"),
            unspent: 6,
        };
        let active_meal = Meal::eaten(MealEffects {
            health: Some(PoolBonus::Fortify(20)),
            stamina: Some(PoolBonus::Fortify(15)),
            uumma: None,
        });
        {
            let world = app.world_mut();
            let player = world.player_entity();
            *world.get_mut::<AttributeRanks>(player).expect("ranks") = starting_ranks.clone();
            *world
                .get_mut::<CharacterProgress>(player)
                .expect("progress") = live_progress;
            *world.get_mut::<Meal>(player).expect("meal") = active_meal;
        }
        app.update();

        let save_dir = app
            .world()
            .resource::<SaveSlot>()
            .directory()
            .expect("smoke save dir")
            .to_path_buf();
        let file_count = || {
            std::fs::read_dir(&save_dir)
                .map(|entries| entries.count())
                .unwrap_or(0)
        };
        let snapshot_live = |world: &World| {
            let player = world.player_entity();
            (
                world.get::<AttributeRanks>(player).expect("ranks").clone(),
                *world.get::<CharacterProgress>(player).expect("progress"),
                *world.get::<Meal>(player).expect("meal"),
                world.get::<Health>(player).expect("health").maximum(),
                world.get::<Stamina>(player).expect("stamina").tuning(),
                world.get::<Uumma>(player).expect("uumma").tuning(),
                world.resource::<RespawnClock>().day(),
                world.resource::<RunSave>().checkpoint().is_some(),
                file_count(),
            )
        };
        let before = snapshot_live(app.world());

        // Open the real tent bed menu, then stage the allocation screen while tutorials are off.
        let tent_approach = Vec3::new(9.45, 0.08, -3.55);
        open_sleep_menu(&mut app, tent_approach, "tent cot");
        let draft =
            AttributeAllocationDraft::new(starting_ranks.clone(), live_progress.unspent + 3)
                .expect("valid draft");
        app.world_mut()
            .resource_mut::<SleepAllocation>()
            .open(SleepChoice::SleepAndSave, draft);
        app.update();
        assert!(
            app.world().resource::<SleepAllocation>().is_open(),
            "allocation screen must open when tutorial popups are disabled"
        );

        // Edit, undo, reset, and cancel while verifying live progression, saves, and time stay untouched.
        tap_key(&mut app, KeyCode::ArrowDown, "");
        tap_key(&mut app, KeyCode::ArrowRight, "");
        tap_key(&mut app, KeyCode::ArrowRight, "");
        tap_key(&mut app, KeyCode::ArrowLeft, "");
        assert_eq!(snapshot_live(app.world()), before);

        // Navigate from Vitality to Reset (ArrowUp -> SpendLater, ArrowRight -> Reset, Enter).
        tap_key(&mut app, KeyCode::ArrowUp, "");
        tap_key(&mut app, KeyCode::ArrowRight, "");
        tap_key(&mut app, KeyCode::Enter, "");
        let after_reset = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("Reset keeps the allocation screen open");
        assert_eq!(after_reset.proposed_ranks(), starting_ranks);
        assert_eq!(after_reset.remaining_points(), live_progress.unspent + 3);
        assert_eq!(snapshot_live(app.world()), before);

        // Make one more edit, then cancel via Escape and confirm live state stayed untouched.
        tap_key(&mut app, KeyCode::ArrowDown, "");
        tap_key(&mut app, KeyCode::ArrowRight, "");
        tap_key(&mut app, KeyCode::Escape, "");
        assert!(!app.world().resource::<SleepAllocation>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
        assert_eq!(snapshot_live(app.world()), before);
    }
}
