//! Pending-rest attribute and skill allocation screen (#739, #798).
//!
//! Runs as a dedicated step inside [`GameState::SleepMenu`] backed by the
//! transient [`AttributeAllocationDraft`] model from #738/#787. Opening,
//! editing, undoing, resetting, switching tabs, or cancelling never mutates
//! live `AttributeRanks`, `SkillRanks`, `CharacterProgress`, pools, dialogue,
//! save files, or the respawn clock. Confirm and Spend Later resolve the draft
//! into a single [`ValidatedAllocation`] and continue the chosen sleep action
//! (`Sleep` or `Sleep and Save`), while Cancel or Escape returns to the bed
//! choices without sleeping.

use super::{
    menu_ui::{
        BUTTON, DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, PANEL, SELECTED, binding_label,
        button, column, interaction_modal, menu_direction, scroll_hovered, scroll_row_into_view,
        scrollable_pane, set_display,
    },
    mono_text_style,
    orbit_ui::{OrbitTarget, OrbitUiSystems, OrbitView, OrbitViewData, spawn_orbit_view},
    sleep::{ChosenAction, SleepMenuStage},
    styled_text, text_style,
};
use crate::controls::binding_labels;
use crate::{
    GameState,
    attributes::{
        AllocationError, AllocationOutcome, AttributeAllocationDraft, AttributeId, MAX_RANK,
        ValidatedAllocation,
    },
    content::{ContentId, Skills},
    controls::{Control, Keybinds},
    skills::SkillViolation,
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

/// Minimum space for the two panes after the wide panel's padding and border.
/// Use the same wide-layout budget in both directions to avoid oscillating.
const MIN_TWO_PANE_WIDTH_PX: f32 = 820.0;
const PANEL_WIDTH_PERCENT: f32 = 96.0;
const WIDE_PADDING_PX: f32 = 14.0;
const PANEL_BORDER_PX: f32 = 1.0;
const MODAL_MAX_WIDTH_PX: f32 = 1920.0;
const MODAL_MAX_HEIGHT_PX: f32 = 1200.0;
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
            Self::Reset => "Reset All",
            Self::Cancel => "Cancel [Esc]",
        }
    }
}

/// Active editor tab inside the shared sleep allocation screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AllocationTab {
    #[default]
    Attributes,
    Skills,
}

impl AllocationTab {
    fn other(self) -> Self {
        match self {
            Self::Attributes => Self::Skills,
            Self::Skills => Self::Attributes,
        }
    }
}

/// Keyboard focus target on the sleep allocation screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationFocus {
    Tab(AllocationTab),
    Attribute(AttributeId),
    SkillGraph,
    Action(AllocationAction),
}

/// Clickable UI controls on the sleep allocation screen.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationControl {
    SelectTab(AllocationTab),
    SelectAttribute(AttributeId),
    DecreaseAttribute(AttributeId),
    IncreaseAttribute(AttributeId),
    BuySkill,
    UndoSkill,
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
    skills_enabled: bool,
    tab: AllocationTab,
    draft: AttributeAllocationDraft,
    selected: AttributeId,
    selected_skill: OrbitTarget,
    focus: AllocationFocus,
    feedback: Option<String>,
    revision: u64,
    scroll_focused_row: bool,
    reset_preview_scroll: bool,
}

impl AllocationSession {
    fn new(
        session_id: u64,
        action: SleepChoice,
        draft: AttributeAllocationDraft,
        skills_enabled: bool,
    ) -> Self {
        let initial_tab = if skills_enabled
            && draft.available_points() == 0
            && draft.available_skill_points() > 0
        {
            AllocationTab::Skills
        } else {
            AllocationTab::Attributes
        };
        Self {
            session_id,
            action,
            skills_enabled,
            tab: initial_tab,
            draft,
            selected: AttributeId::VARIANTS[0],
            selected_skill: OrbitTarget::Centre,
            // Start focus on Spend Later so skipping is a single obvious
            // keyboard or pointer action from entry while the active view
            // already displays details without requiring hover.
            focus: AllocationFocus::Action(AllocationAction::SpendLater),
            feedback: None,
            revision: 1,
            scroll_focused_row: false,
            reset_preview_scroll: true,
        }
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn set_tab(&mut self, tab: AllocationTab, focus_tab_button: bool) {
        if !self.skills_enabled && tab == AllocationTab::Skills {
            return;
        }
        let target_focus = if focus_tab_button {
            AllocationFocus::Tab(tab)
        } else {
            match tab {
                AllocationTab::Attributes => AllocationFocus::Attribute(self.selected),
                AllocationTab::Skills => AllocationFocus::SkillGraph,
            }
        };
        let changed_tab = self.tab != tab;
        let changed_focus = self.focus != target_focus;
        self.tab = tab;
        self.focus = target_focus;
        if changed_tab {
            self.feedback = None;
        }
        if changed_tab || changed_focus {
            self.touch();
        }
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

    fn focus_tab(&mut self, tab: AllocationTab) {
        let target = AllocationFocus::Tab(tab);
        if self.focus != target {
            self.focus = target;
            self.touch();
        }
    }

    fn focus_skill_graph(&mut self) {
        if self.focus != AllocationFocus::SkillGraph {
            self.focus = AllocationFocus::SkillGraph;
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
            Err(error) => self.feedback = Some(format_allocation_error(&error, None)),
        }
        self.touch();
    }

    fn decrease(&mut self, id: AttributeId, catalog: Option<&Skills>) {
        let changed_selection = self.selected != id;
        self.selected = id;
        self.focus = AllocationFocus::Attribute(id);
        if changed_selection {
            self.reset_preview_scroll = true;
        }
        let result = if self.skills_enabled {
            match catalog {
                Some(catalog) => self.draft.decrease_with_skills(catalog, id),
                None => Err(AllocationError::InvalidSkillBuild(Vec::new())),
            }
        } else {
            self.draft.decrease(id)
        };
        match result {
            Ok(()) => self.feedback = None,
            Err(error) => self.feedback = Some(format_allocation_error(&error, catalog)),
        }
        self.touch();
    }

    fn buy_skill(&mut self, target: OrbitTarget, catalog: Option<&Skills>) {
        if !self.skills_enabled {
            return;
        }
        self.selected_skill = target;
        self.focus = AllocationFocus::SkillGraph;
        let OrbitTarget::Skill(skill_id) = target else {
            self.feedback =
                Some("Free centre costs 0 skill points — select a perk first.".to_string());
            self.touch();
            return;
        };
        let Some(catalog) = catalog else {
            self.feedback = Some("Skills catalog is unavailable.".to_string());
            self.touch();
            return;
        };
        match self.draft.buy_skill(catalog, skill_id) {
            Ok(()) => self.feedback = None,
            Err(error) => self.feedback = Some(format_allocation_error(&error, Some(catalog))),
        }
        self.touch();
    }

    fn undo_skill(&mut self, target: OrbitTarget, catalog: Option<&Skills>) {
        if !self.skills_enabled {
            return;
        }
        self.selected_skill = target;
        self.focus = AllocationFocus::SkillGraph;
        let OrbitTarget::Skill(skill_id) = target else {
            self.feedback =
                Some("Free centre costs 0 skill points — select a perk first.".to_string());
            self.touch();
            return;
        };
        let Some(catalog) = catalog else {
            self.feedback = Some("Skills catalog is unavailable.".to_string());
            self.touch();
            return;
        };
        match self.draft.undo_skill(catalog, skill_id) {
            Ok(()) => self.feedback = None,
            Err(error) => self.feedback = Some(format_allocation_error(&error, Some(catalog))),
        }
        self.touch();
    }

    fn reset(&mut self) {
        if self.draft.has_changes() {
            self.draft.reset();
            self.feedback = Some(if self.skills_enabled {
                "Draft reset on both tabs to starting ranks for this rest.".into()
            } else {
                "Draft reset to starting ranks for this rest.".into()
            });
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
    /// True during the frame focus entered `SkillGraph` via keyboard so the
    /// same `MenuUp`/`MenuDown` press cannot also move the Orbit selection.
    focused_skill_graph_this_frame: bool,
    last_decision: Option<SleepAllocationDecision>,
}

#[allow(
    dead_code,
    reason = "open/inspection entry points are used by #739/#798 tests, desktop capture, and the #740/#800 bed hookup"
)]
impl SleepAllocation {
    /// Open the sleep allocation step for an attribute-only draft. Clears any
    /// prior decision and suppresses same-frame input.
    pub(crate) fn open(&mut self, action: SleepChoice, draft: AttributeAllocationDraft) {
        self.open_inner(action, draft, false);
    }

    /// Open the shared sleep allocation step for a draft containing both
    /// attribute and Orbit skill budgets (#798). Clears any prior decision and
    /// suppresses same-frame input.
    pub(crate) fn open_with_skills(
        &mut self,
        action: SleepChoice,
        draft: AttributeAllocationDraft,
    ) {
        self.open_inner(action, draft, true);
    }

    fn open_inner(
        &mut self,
        action: SleepChoice,
        draft: AttributeAllocationDraft,
        skills_enabled: bool,
    ) {
        self.next_session_id = self.next_session_id.wrapping_add(1).max(1);
        self.session = Some(AllocationSession::new(
            self.next_session_id,
            action,
            draft,
            skills_enabled,
        ));
        self.opened_this_frame = true;
        self.closed_this_frame = false;
        self.focused_skill_graph_this_frame = false;
        self.last_decision = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn skills_enabled(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.skills_enabled)
    }

    pub(crate) fn tab(&self) -> Option<AllocationTab> {
        self.session.as_ref().map(|session| session.tab)
    }

    pub(crate) fn selected_skill(&self) -> Option<OrbitTarget> {
        self.session.as_ref().map(|session| session.selected_skill)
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
        self.focused_skill_graph_this_frame = false;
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
        catalog: Option<&Skills>,
        chosen: &mut ChosenAction,
        resolved: &mut MessageWriter<SleepAllocationResolved>,
        next: &mut NextState<GameState>,
    ) {
        let Some(session) = self.session.take() else {
            return;
        };
        let action = session.action;
        let allocation = if session.skills_enabled {
            match outcome {
                AllocationOutcome::Confirm => {
                    let Some(catalog) = catalog else {
                        let mut session = session;
                        session.feedback =
                            Some("Cannot confirm skills: skills catalog is unavailable.".into());
                        session.touch();
                        self.session = Some(session);
                        return;
                    };
                    match session.draft.clone().resolve_with_skills(catalog, outcome) {
                        Ok(allocation) => allocation,
                        Err(error) => {
                            let mut session = session;
                            session.feedback = Some(format_allocation_error(&error, Some(catalog)));
                            session.touch();
                            self.session = Some(session);
                            return;
                        }
                    }
                }
                AllocationOutcome::SpendLater => Some(session.draft.spend_later()),
                AllocationOutcome::Cancel => None,
            }
        } else {
            session.draft.resolve(outcome)
        };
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
struct TabBar;

#[derive(Component)]
struct AttributesTabBody;

#[derive(Component)]
struct SkillsTabBody;

#[derive(Component)]
struct SkillsOrbitScroll;

#[derive(Component)]
struct SkillsOrbitHolder;

#[derive(Component)]
struct AllocationOrbitView;

#[derive(Component)]
struct SkillsBalanceBox;

#[derive(Component)]
struct SkillsActionStrip;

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

#[derive(Component, Clone, Copy)]
enum AllocationText {
    HeaderTitle,
    ActionBanner,
    AvailablePoints,
    PointsDetail,
    AvailableSkillPoints,
    SkillPointsDetail,
    TabLabel(AllocationTab),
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
    SkillSelectionTitle,
    SkillSelectionRank,
    SkillActionStatus,
    FooterStatus,
    FooterLegend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavInput {
    Cancel,
    SwitchTab,
    CycleFocus(isize),
    UndoSkill,
    Vertical(isize),
    Horizontal(isize),
    Activate,
}

/// Pure vertical focus step between the attribute rows and the footer action bar.
fn step_vertical(
    current: AllocationFocus,
    tab: AllocationTab,
    direction: isize,
) -> AllocationFocus {
    let variants = AttributeId::VARIANTS;
    match current {
        AllocationFocus::Tab(active_tab) => {
            if direction > 0 {
                match active_tab {
                    AllocationTab::Attributes => AllocationFocus::Attribute(variants[0]),
                    AllocationTab::Skills => AllocationFocus::SkillGraph,
                }
            } else {
                AllocationFocus::Action(AllocationAction::SpendLater)
            }
        }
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
        AllocationFocus::SkillGraph => AllocationFocus::SkillGraph,
        AllocationFocus::Action(_) => match tab {
            AllocationTab::Attributes => {
                if direction > 0 {
                    AllocationFocus::Attribute(variants[0])
                } else {
                    AllocationFocus::Attribute(variants[variants.len() - 1])
                }
            }
            AllocationTab::Skills => AllocationFocus::SkillGraph,
        },
    }
}

/// Pure Tab focus cycle across tab bar, active body, and footer action bar.
fn step_focus_cycle(session: &AllocationSession, direction: isize) -> AllocationFocus {
    let order = [
        AllocationFocus::Tab(session.tab),
        match session.tab {
            AllocationTab::Attributes => AllocationFocus::Attribute(session.selected),
            AllocationTab::Skills => AllocationFocus::SkillGraph,
        },
        AllocationFocus::Action(AllocationAction::Confirm),
    ];
    let current_index = match session.focus {
        AllocationFocus::Tab(_) => 0,
        AllocationFocus::Attribute(_) | AllocationFocus::SkillGraph => 1,
        AllocationFocus::Action(_) => 2,
    };
    let len = isize::try_from(order.len()).expect("focus ring length fits in isize");
    let idx = isize::try_from(current_index).expect("focus ring index fits in isize");
    let next = (idx + direction).rem_euclid(len);
    order[usize::try_from(next).expect("wrapped focus index is non-negative")]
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

fn read_nav_input(
    bindings: &Keybinds,
    keys: &ButtonInput<KeyCode>,
    skills_enabled: bool,
    on_skill_graph: bool,
) -> Option<NavInput> {
    if keys.just_pressed(KeyCode::Escape) {
        return Some(NavInput::Cancel);
    }
    if skills_enabled && keys.just_pressed(KeyCode::Tab) {
        if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
            return Some(NavInput::SwitchTab);
        }
        let direction = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            -1
        } else {
            1
        };
        return Some(NavInput::CycleFocus(direction));
    }
    if on_skill_graph
        && (keys.just_pressed(KeyCode::Backspace) || keys.just_pressed(KeyCode::Delete))
    {
        return Some(NavInput::UndoSkill);
    }
    if !on_skill_graph {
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

fn skill_display_name(id: ContentId, catalog: Option<&Skills>) -> String {
    catalog
        .and_then(|skills| skills.get(id))
        .map_or_else(|| id.to_string(), |skill| skill.name.clone())
}

fn format_skill_names(ids: &[ContentId], catalog: Option<&Skills>) -> String {
    ids.iter()
        .map(|&id| skill_display_name(id, catalog))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_skill_violation(violation: &SkillViolation, catalog: Option<&Skills>) -> String {
    match violation {
        SkillViolation::UnknownSkill(id) => format!("unknown perk {id}"),
        SkillViolation::RankAboveCap { max_rank, .. } => {
            format!("already at maximum rank ({max_rank})")
        }
        SkillViolation::SkillPointMismatch {
            spent,
            pool,
            earned,
            granted,
        } => format!(
            "build overspent ({spent} spent, {pool} banked, {} earned and granted)",
            earned.saturating_add(*granted)
        ),
        SkillViolation::NoSkillPointsRemaining => "no skill points remaining".to_string(),
        SkillViolation::MissingAttribute {
            attribute,
            required,
            current,
            ..
        } => format!(
            "requires {} {required} (current permanent rank {current})",
            attribute.name()
        ),
        SkillViolation::Disconnected { skill } => {
            let neighbours = catalog
                .map(|skills| skills.neighbours(*skill))
                .unwrap_or_default();
            if neighbours.is_empty() {
                "not connected to the free centre".to_string()
            } else {
                format!(
                    "not connected — learn {}",
                    format_skill_names(&neighbours, catalog)
                )
            }
        }
    }
}

/// Format an [`AllocationError`] for the player, naming dependent or stranded
/// perks by their catalog display names whenever the `Skills` catalog is available.
fn format_allocation_error(error: &AllocationError, catalog: Option<&Skills>) -> String {
    match error {
        AllocationError::AttributeRequiredBySkills {
            attribute,
            dependent,
        } => format!(
            "Cannot lower {}: required by {}.",
            attribute.name(),
            format_skill_names(dependent, catalog)
        ),
        AllocationError::SkillRemovalStrandsPerks { skill, stranded } => format!(
            "Cannot undo {}: would disconnect {}.",
            skill_display_name(*skill, catalog),
            format_skill_names(stranded, catalog)
        ),
        AllocationError::NoDraftSkillIncrease(skill) => format!(
            "No draft ranks of {} to undo (confirmed ranks are permanent).",
            skill_display_name(*skill, catalog)
        ),
        AllocationError::SkillPurchaseBlocked { skill, blockers } => {
            let reasons = blockers
                .iter()
                .map(|blocker| format_skill_violation(blocker, catalog))
                .collect::<Vec<_>>()
                .join("; ");
            format!(
                "Cannot learn {}: {reasons}.",
                skill_display_name(*skill, catalog)
            )
        }
        AllocationError::InvalidSkillBuild(violations) => {
            let reasons = violations
                .iter()
                .map(|violation| format_skill_violation(violation, catalog))
                .collect::<Vec<_>>()
                .join("; ");
            format!("Invalid skill build: {reasons}.")
        }
        _ => error.to_string(),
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

fn format_skills_detail(draft: &AttributeAllocationDraft) -> String {
    if draft.spent_skill_points() > 0 {
        format!(
            "{} proposed this rest  ·  {} total available",
            draft.spent_skill_points(),
            draft.available_skill_points()
        )
    } else if draft.remaining_skill_points() == 0 {
        if draft.available_skill_points() == 0 {
            "0 available this rest (level 2+ even levels)".to_string()
        } else {
            format!("All {} points proposed", draft.available_skill_points())
        }
    } else {
        format!(
            "{} total available  ·  1 point per perk rank",
            draft.available_skill_points()
        )
    }
}

fn format_skill_selection_rank(
    draft: &AttributeAllocationDraft,
    selected: OrbitTarget,
    catalog: Option<&Skills>,
) -> String {
    let OrbitTarget::Skill(id) = selected else {
        return "Costs 0 skill points".to_string();
    };
    let confirmed = draft.starting_skill_rank(id);
    let proposed = draft.proposed_skill_rank(id);
    let added = draft.added_skill_ranks(id);
    let max_rank = catalog
        .and_then(|skills| skills.get(id))
        .map_or(usize::from(proposed), |skill| skill.max_rank());
    if added > 0 {
        format!("Rank {confirmed} → {proposed} / {max_rank}  (+{added})")
    } else {
        format!("Rank {confirmed} / {max_rank}")
    }
}

fn format_skill_action_status(
    session: &AllocationSession,
    catalog: Option<&Skills>,
) -> (String, Color) {
    if let Some(feedback) = &session.feedback {
        return (feedback.clone(), TEXT_WARNING);
    }
    let OrbitTarget::Skill(skill_id) = session.selected_skill else {
        return (
            "Select a perk to buy or undo one rank at a time.".to_string(),
            TEXT_MUTED,
        );
    };
    let Some(catalog) = catalog else {
        return ("Skills catalog unavailable.".to_string(), TEXT_WARNING);
    };
    let buy = session.draft.can_buy_skill(catalog, skill_id);
    let undo = session.draft.can_undo_skill(catalog, skill_id);
    let mut parts = Vec::new();
    let mut color = TEXT_MUTED;
    match buy {
        Ok(()) => parts.push("Buy ready (+1 rank).".to_string()),
        Err(error) => {
            parts.push(format_allocation_error(&error, Some(catalog)));
            if session.draft.added_skill_ranks(skill_id) == 0 {
                color = TEXT_WARNING;
            }
        }
    }
    match undo {
        Ok(()) => parts.push("Undo ready (-1 rank).".to_string()),
        Err(AllocationError::NoDraftSkillIncrease(_)) => {}
        Err(error) => {
            parts.push(format_allocation_error(&error, Some(catalog)));
            color = TEXT_WARNING;
        }
    }
    (parts.join("  "), color)
}

fn format_footer_status(session: &AllocationSession) -> (String, Color) {
    if let Some(feedback) = &session.feedback {
        return (feedback.clone(), TEXT_WARNING);
    }
    let draft = &session.draft;
    let action = session.action.label();
    if session.skills_enabled {
        let attr_spent = draft.spent_points();
        let attr_rem = draft.remaining_points();
        let skill_spent = draft.spent_skill_points();
        let skill_rem = draft.remaining_skill_points();
        if draft.has_changes() {
            (
                format!(
                    "Confirm applies +{attr_spent} attr / +{skill_spent} skill ({attr_rem} attr, {skill_rem} skill left) for {action}. Spend Later discards both tabs."
                ),
                TEXT_MUTED,
            )
        } else {
            (
                format!(
                    "Spend Later banks {attr_rem} attr and {skill_rem} skill points and continues to {action}."
                ),
                TEXT_MUTED,
            )
        }
    } else if draft.has_changes() {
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

fn format_footer_legend(bindings: &Keybinds, skills_enabled: bool) -> String {
    let up = binding_label(bindings, Control::MenuUp);
    let down = binding_label(bindings, Control::MenuDown);
    let left = binding_label(bindings, Control::MenuLeft);
    let right = binding_label(bindings, Control::MenuRight);
    let action = binding_labels(bindings, Control::MenuAction);
    if skills_enabled {
        format!(
            "[Ctrl+Tab] Switch Tab   [Tab] Focus   [{up}/{down}/{left}/{right}] Navigate   [{action}] +1 Rank / Activate   [Backspace] -1 Rank   [Esc] Back"
        )
    } else {
        format!(
            "[{up} / {down}] Move   [{left} / {right}] - / + Rank or Action   [{action}] Activate   [Esc] Back to Bed"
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

fn undo_status(
    draft: &AttributeAllocationDraft,
    id: AttributeId,
    skills_enabled: bool,
    catalog: Option<&Skills>,
) -> (String, Color) {
    let check = if skills_enabled {
        match catalog {
            Some(catalog) => draft.can_decrease_with_skills(catalog, id),
            None => draft.can_decrease(id),
        }
    } else {
        draft.can_decrease(id)
    };
    match check {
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
        Err(error @ AllocationError::AttributeRequiredBySkills { .. }) => {
            (format_allocation_error(&error, catalog), TEXT_WARNING)
        }
        Err(error) => (format!("Undo unavailable: {error}."), TEXT_MUTED),
    }
}

/// Register the sleep allocation resources, messages, and systems within
/// [`super::sleep::SleepPlugin`].
pub(super) fn register(app: &mut App) {
    app.init_resource::<SleepAllocation>()
        .add_message::<SleepAllocationResolved>()
        .configure_sets(Update, SleepMenuStage::SyncUi.before(OrbitUiSystems))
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
                sync_orbit_view_state,
            )
                .chain()
                .in_set(SleepMenuStage::SyncUi)
                .run_if(in_state(GameState::SleepMenu)),
        )
        .add_systems(
            Update,
            (sync_orbit_selection, refresh_screen, style_controls)
                .chain()
                .after(OrbitUiSystems)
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

fn current_selected_skill(
    session: &AllocationSession,
    orbit_views: &Query<&OrbitView, With<AllocationOrbitView>>,
) -> OrbitTarget {
    orbit_views
        .single()
        .map_or(session.selected_skill, OrbitView::selected)
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    state: Res<State<GameState>>,
    catalog: Option<Res<Skills>>,
    orbit_views: Query<&OrbitView, With<AllocationOrbitView>>,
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
    let Some((skills_enabled, tab, focus)) = allocation
        .session
        .as_ref()
        .map(|session| (session.skills_enabled, session.tab, session.focus))
    else {
        return;
    };
    let on_skill_graph =
        skills_enabled && tab == AllocationTab::Skills && focus == AllocationFocus::SkillGraph;
    let Some(input) = read_nav_input(&bindings, &keys, skills_enabled, on_skill_graph) else {
        return;
    };
    let catalog_ref = catalog.as_deref();
    match input {
        NavInput::Cancel => {
            allocation.resolve(
                AllocationOutcome::Cancel,
                catalog_ref,
                &mut chosen,
                &mut resolved,
                &mut next,
            );
        }
        NavInput::SwitchTab => {
            let next_tab = tab.other();
            if let Some(session) = allocation.session.as_mut() {
                session.set_tab(next_tab, false);
            }
            if next_tab == AllocationTab::Skills {
                allocation.focused_skill_graph_this_frame = true;
            }
        }
        NavInput::CycleFocus(direction) => {
            let mut entered_skill_graph = false;
            if let Some(session) = allocation.session.as_mut() {
                let target = step_focus_cycle(session, direction);
                match target {
                    AllocationFocus::Tab(active_tab) => session.focus_tab(active_tab),
                    AllocationFocus::Attribute(id) => session.select_attribute(id, true),
                    AllocationFocus::SkillGraph => {
                        entered_skill_graph = true;
                        session.focus_skill_graph();
                    }
                    AllocationFocus::Action(action) => session.focus_action(action),
                }
            }
            if entered_skill_graph {
                allocation.focused_skill_graph_this_frame = true;
            }
        }
        NavInput::UndoSkill => {
            if let Some(session) = allocation.session.as_mut() {
                let selected = current_selected_skill(session, &orbit_views);
                session.undo_skill(selected, catalog_ref);
            }
        }
        NavInput::Vertical(direction) => {
            let mut entered_skill_graph = false;
            if let Some(session) = allocation.session.as_mut() {
                match step_vertical(session.focus, session.tab, direction) {
                    AllocationFocus::Tab(active_tab) => session.focus_tab(active_tab),
                    AllocationFocus::Attribute(id) => session.select_attribute(id, true),
                    AllocationFocus::SkillGraph => {
                        entered_skill_graph = true;
                        session.focus_skill_graph();
                    }
                    AllocationFocus::Action(action) => session.focus_action(action),
                }
            }
            if entered_skill_graph {
                allocation.focused_skill_graph_this_frame = true;
            }
        }
        NavInput::Horizontal(direction) => {
            if let Some(session) = allocation.session.as_mut() {
                match session.focus {
                    AllocationFocus::Tab(current_tab) => {
                        if session.skills_enabled {
                            let target_tab = if direction == 0 {
                                current_tab
                            } else {
                                current_tab.other()
                            };
                            session.set_tab(target_tab, true);
                        }
                    }
                    AllocationFocus::Attribute(id) => {
                        if direction > 0 {
                            session.increase(id);
                        } else {
                            session.decrease(id, catalog_ref);
                        }
                    }
                    AllocationFocus::SkillGraph => {}
                    AllocationFocus::Action(action) => {
                        session.focus_action(step_footer_action(action, direction));
                    }
                }
            }
        }
        NavInput::Activate => match focus {
            AllocationFocus::Tab(active_tab) => {
                if let Some(session) = allocation.session.as_mut() {
                    session.set_tab(active_tab, false);
                }
                if active_tab == AllocationTab::Skills {
                    allocation.focused_skill_graph_this_frame = true;
                }
            }
            AllocationFocus::Attribute(id) => {
                if let Some(session) = allocation.session.as_mut() {
                    session.increase(id);
                }
            }
            AllocationFocus::SkillGraph => {
                if let Some(session) = allocation.session.as_mut() {
                    let selected = current_selected_skill(session, &orbit_views);
                    session.buy_skill(selected, catalog_ref);
                }
            }
            AllocationFocus::Action(action) => {
                activate_action(
                    action,
                    catalog_ref,
                    &mut allocation,
                    &mut chosen,
                    &mut resolved,
                    &mut next,
                );
            }
        },
    }
}

fn activate_action(
    action: AllocationAction,
    catalog: Option<&Skills>,
    allocation: &mut SleepAllocation,
    chosen: &mut ChosenAction,
    resolved: &mut MessageWriter<SleepAllocationResolved>,
    next: &mut NextState<GameState>,
) {
    match action {
        AllocationAction::Confirm => {
            allocation.resolve(AllocationOutcome::Confirm, catalog, chosen, resolved, next);
        }
        AllocationAction::SpendLater => {
            allocation.resolve(
                AllocationOutcome::SpendLater,
                catalog,
                chosen,
                resolved,
                next,
            );
        }
        AllocationAction::Reset => {
            if let Some(session) = allocation.session.as_mut() {
                session.reset();
            }
        }
        AllocationAction::Cancel => {
            allocation.resolve(AllocationOutcome::Cancel, catalog, chosen, resolved, next);
        }
    }
}

fn click(
    mut event: On<PointerClick>,
    controls: Query<&AllocationControl>,
    state: Res<State<GameState>>,
    catalog: Option<Res<Skills>>,
    orbit_views: Query<&OrbitView, With<AllocationOrbitView>>,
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
    let catalog_ref = catalog.as_deref();
    match control {
        AllocationControl::SelectTab(tab) => {
            if let Some(session) = allocation.session.as_mut() {
                session.set_tab(tab, false);
            }
        }
        AllocationControl::SelectAttribute(id) => {
            if let Some(session) = allocation.session.as_mut() {
                session.select_attribute(id, false);
            }
        }
        AllocationControl::DecreaseAttribute(id) => {
            if let Some(session) = allocation.session.as_mut() {
                session.decrease(id, catalog_ref);
            }
        }
        AllocationControl::IncreaseAttribute(id) => {
            if let Some(session) = allocation.session.as_mut() {
                session.increase(id);
            }
        }
        AllocationControl::BuySkill => {
            if let Some(session) = allocation.session.as_mut() {
                let selected = current_selected_skill(session, &orbit_views);
                session.buy_skill(selected, catalog_ref);
            }
        }
        AllocationControl::UndoSkill => {
            if let Some(session) = allocation.session.as_mut() {
                let selected = current_selected_skill(session, &orbit_views);
                session.undo_skill(selected, catalog_ref);
            }
        }
        AllocationControl::Action(action) => {
            if let Some(session) = allocation.session.as_mut() {
                session.focus_action(action);
            }
            activate_action(
                action,
                catalog_ref,
                &mut allocation,
                &mut chosen,
                &mut resolved,
                &mut next,
            );
        }
    }
}

fn sync_orbit_view_state(
    allocation: Res<SleepAllocation>,
    mut orbit_views: Query<&mut OrbitView, With<AllocationOrbitView>>,
    mut last_synced: Local<(u64, u64)>,
) {
    let Ok(mut view) = orbit_views.single_mut() else {
        *last_synced = (0, 0);
        return;
    };
    let accepts_input = allocation.accepts_input();
    let Some(session) = allocation.session.as_ref() else {
        view.set_input(false, false);
        *last_synced = (0, 0);
        return;
    };
    let skills_visible = session.skills_enabled && session.tab == AllocationTab::Skills;
    let accepts_pointer = accepts_input && skills_visible;
    let handles_keyboard = accepts_pointer
        && session.focus == AllocationFocus::SkillGraph
        && !allocation.focused_skill_graph_this_frame;
    if view.input() != (accepts_pointer, handles_keyboard) {
        view.set_input(accepts_pointer, handles_keyboard);
    }

    let token = (session.session_id, session.revision);
    if *last_synced != token {
        if session.skills_enabled {
            let next_data = OrbitViewData::from_draft(&session.draft);
            if view.data() != &next_data {
                view.set_data(next_data);
            }
        }
        *last_synced = token;
    }
}

/// Mirror `OrbitView` selection changes (from keyboard navigation or node
/// clicks inside `OrbitUiSystems`) back into the active session on the same
/// frame so `allocation.selected_skill()` never lags behind the graph.
fn sync_orbit_selection(
    mut allocation: ResMut<SleepAllocation>,
    orbit_views: Query<&OrbitView, With<AllocationOrbitView>>,
) {
    let Ok(view) = orbit_views.single() else {
        return;
    };
    if !allocation.accepts_input() {
        return;
    }
    let Some(session) = allocation.session.as_ref() else {
        return;
    };
    if !(session.skills_enabled && session.tab == AllocationTab::Skills) {
        return;
    }
    let view_selected = view.selected();
    if view_selected != session.selected_skill
        && let Some(session) = allocation.session.as_mut()
    {
        session.selected_skill = view_selected;
        session.focus = AllocationFocus::SkillGraph;
        session.feedback = None;
        session.touch();
    }
}

fn sync_screen(
    mut commands: Commands,
    allocation: Res<SleepAllocation>,
    next: Res<NextState<GameState>>,
    bindings: Res<Keybinds>,
    catalog: Option<Res<Skills>>,
    screens: Query<Entity, With<SleepAllocationScreen>>,
) {
    if allocation.is_open() {
        if screens.is_empty() {
            spawn_screen(&mut commands, &bindings, catalog.is_some());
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

fn spawn_screen(commands: &mut Commands, bindings: &Keybinds, has_skills_catalog: bool) {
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
                        width: percent(PANEL_WIDTH_PERCENT),
                        max_width: px(MODAL_MAX_WIDTH_PX),
                        height: percent(94),
                        max_height: px(MODAL_MAX_HEIGHT_PX),
                        padding: UiRect::all(px(WIDE_PADDING_PX)),
                        row_gap: px(8),
                        border: UiRect::all(px(PANEL_BORDER_PX)),
                        ..column()
                    },
                    BorderColor::all(MENU_IDLE_BORDER),
                    BackgroundColor(PANEL),
                ))
                .with_children(|panel| {
                    spawn_header(panel);
                    spawn_tab_bar(panel);
                    panel
                        .spawn((
                            AttributesTabBody,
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
                    spawn_skills_tab(panel, bindings, has_skills_catalog);
                    spawn_footer(panel, bindings);
                });
        });
}

fn spawn_tab_bar(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            TabBar,
            Node {
                display: Display::None,
                width: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(10),
                row_gap: px(4),
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(8),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|tabs| {
                for tab in [AllocationTab::Attributes, AllocationTab::Skills] {
                    let control = AllocationControl::SelectTab(tab);
                    tabs.spawn((control, button(), BorderColor::all(MENU_IDLE_BORDER)))
                        .insert(Node {
                            min_height: px(34),
                            min_width: px(140),
                            padding: UiRect::axes(px(14), px(6)),
                            border: UiRect::all(px(1)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .observe(click)
                        .with_child((
                            AllocationText::TabLabel(tab),
                            ControlLabel(control),
                            Text::default(),
                            text_style(15.0),
                            Pickable::IGNORE,
                        ));
                }
            });
            bar.spawn((
                Text::new("[Ctrl+Tab] Switch Tab   [Tab] Cycle Focus"),
                styled_text(12.5, TEXT_MUTED),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_skills_tab(
    panel: &mut ChildSpawnerCommands,
    bindings: &Keybinds,
    has_skills_catalog: bool,
) {
    panel
        .spawn((
            SkillsTabBody,
            Node {
                display: Display::None,
                flex_grow: 1.0,
                min_height: px(0),
                min_width: px(0),
                width: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|skills_body| {
            skills_body
                .spawn((SkillsOrbitScroll, scrollable_pane(percent(100))))
                .insert(Node {
                    width: percent(100),
                    flex_grow: 1.0,
                    min_height: px(0),
                    min_width: px(0),
                    padding: UiRect::ZERO,
                    overflow: Overflow::scroll_y(),
                    ..column()
                })
                .insert(BackgroundColor(Color::NONE))
                .with_children(|scroll| {
                    if has_skills_catalog {
                        let initial_data = OrbitViewData::read_only(
                            crate::skills::SkillRanks::default(),
                            crate::attributes::AttributeRanks::default(),
                            crate::level::Level::FIRST,
                            0,
                        );
                        let view = OrbitView::new(initial_data).with_input(false, false);
                        scroll
                            .spawn((
                                SkillsOrbitHolder,
                                Node {
                                    flex_grow: 1.0,
                                    flex_shrink: 0.0,
                                    min_height: px(0),
                                    min_width: px(0),
                                    width: percent(100),
                                    height: percent(100),
                                    ..default()
                                },
                            ))
                            .with_children(|holder| {
                                let entity = spawn_orbit_view(holder, view, bindings);
                                holder.commands().entity(entity).insert(AllocationOrbitView);
                            });
                    } else {
                        scroll.spawn((
                            Text::new("Skills catalog is unavailable."),
                            styled_text(14.0, TEXT_WARNING),
                            Pickable::IGNORE,
                        ));
                    }
                });
            spawn_skills_action_strip(skills_body);
        });
}

fn spawn_skills_action_strip(skills_body: &mut ChildSpawnerCommands) {
    skills_body
        .spawn((
            SkillsActionStrip,
            Node {
                width: percent(100),
                min_width: px(0),
                padding: UiRect::axes(px(10), px(6)),
                border: UiRect::all(px(1)),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(MENU_IDLE_BORDER),
            BackgroundColor(CARD_BG),
        ))
        .with_children(|strip| {
            strip
                .spawn(Node {
                    width: percent(100),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(10),
                    row_gap: px(4),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                })
                .with_children(|top| {
                    top.spawn(Node {
                        align_items: AlignItems::Baseline,
                        column_gap: px(10),
                        flex_wrap: FlexWrap::Wrap,
                        min_width: px(0),
                        ..default()
                    })
                    .with_children(|info| {
                        info.spawn((
                            AllocationText::SkillSelectionTitle,
                            Text::default(),
                            text_style(16.0),
                            Pickable::IGNORE,
                        ));
                        info.spawn((
                            AllocationText::SkillSelectionRank,
                            Text::default(),
                            mono_text_style(14.0),
                            Pickable::IGNORE,
                        ));
                    });
                    top.spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|buttons| {
                        spawn_skill_button(buttons, AllocationControl::BuySkill, "Buy Rank (+1)");
                        spawn_skill_button(buttons, AllocationControl::UndoSkill, "Undo Rank (-1)");
                    });
                });
            strip.spawn((
                AllocationText::SkillActionStatus,
                Text::default(),
                text_style(13.0),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_skill_button(
    parent: &mut ChildSpawnerCommands,
    control: AllocationControl,
    label: &'static str,
) {
    parent
        .spawn((
            control,
            Node {
                min_height: px(32),
                padding: UiRect::axes(px(12), px(4)),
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
            Text::new(label),
            text_style(14.0),
            Pickable::IGNORE,
        ));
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
                        AllocationText::HeaderTitle,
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
                .spawn(Node {
                    align_items: AlignItems::Stretch,
                    column_gap: px(8),
                    row_gap: px(6),
                    flex_wrap: FlexWrap::Wrap,
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|balances| {
                    balances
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
                                mono_text_style(18.0),
                                Pickable::IGNORE,
                            ));
                            points.spawn((
                                AllocationText::PointsDetail,
                                Text::default(),
                                text_style(12.0),
                                Pickable::IGNORE,
                            ));
                        });
                    balances
                        .spawn((
                            SkillsBalanceBox,
                            Node {
                                display: Display::None,
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::FlexEnd,
                                row_gap: px(2),
                                padding: UiRect::axes(px(12), px(8)),
                                border: UiRect::all(px(1)),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BorderColor::all(MENU_IDLE_BORDER),
                            BackgroundColor(POINTS_BOX_BG),
                            Pickable::IGNORE,
                        ))
                        .with_children(|points| {
                            points.spawn((
                                AllocationText::AvailableSkillPoints,
                                Text::default(),
                                mono_text_style(18.0),
                                Pickable::IGNORE,
                            ));
                            points.spawn((
                                AllocationText::SkillPointsDetail,
                                Text::default(),
                                text_style(12.0),
                                Pickable::IGNORE,
                            ));
                        });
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
                AllocationText::FooterLegend,
                Text::new(format_footer_legend(bindings, false)),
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
            Without<SkillsOrbitHolder>,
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
            Without<SkillsOrbitHolder>,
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
            Without<SkillsOrbitHolder>,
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
            Without<SkillsOrbitHolder>,
        ),
    >,
    mut orbit_holder: Query<
        &mut Node,
        (
            With<SkillsOrbitHolder>,
            Without<SleepAllocationScreen>,
            Without<AllocationPanel>,
            Without<AllocationBody>,
            Without<AttributeListPane>,
            Without<PreviewPane>,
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
    let panel_width = (effective_width * PANEL_WIDTH_PERCENT / 100.0).min(MODAL_MAX_WIDTH_PX);
    let content_width = panel_width - 2.0 * (WIDE_PADDING_PX + PANEL_BORDER_PX);
    let compact = content_width < MIN_TWO_PANE_WIDTH_PX;
    let target_direction = if compact {
        FlexDirection::Column
    } else {
        FlexDirection::Row
    };

    if let Ok(mut panel_node) = panel.single_mut() {
        let target_height = if compact { percent(98) } else { percent(94) };
        if panel_node.height != target_height {
            panel_node.height = target_height;
            panel_node.padding = if compact {
                UiRect::all(px(8))
            } else {
                UiRect::all(px(WIDE_PADDING_PX))
            };
            panel_node.row_gap = if compact { px(4) } else { px(8) };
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
    if let Ok(mut holder_node) = orbit_holder.single_mut() {
        // Keep the holder at viewport height. Auto height lets long skill
        // details enlarge the graph and push its buttons outside the viewport.
        let target_min = if compact { px(480) } else { px(0) };
        if holder_node.min_height != target_min {
            holder_node.min_height = target_min;
        }
    }
}

fn select_hovered(
    mut pointer: crate::ui::menu_ui::MenuPointer,
    mut allocation: ResMut<SleepAllocation>,
    controls: Query<&AllocationControl>,
) {
    let target = pointer.target(|entity| controls.get(entity).ok());
    if !allocation.accepts_input() {
        return;
    }
    let Some(&control) = target else {
        return;
    };
    let Some(session) = allocation.session.as_mut() else {
        return;
    };
    match control {
        AllocationControl::SelectTab(tab) => session.focus_tab(tab),
        AllocationControl::SelectAttribute(id)
        | AllocationControl::DecreaseAttribute(id)
        | AllocationControl::IncreaseAttribute(id) => session.select_attribute(id, false),
        AllocationControl::Action(action) => session.focus_action(action),
        AllocationControl::BuySkill | AllocationControl::UndoSkill => {}
    }
}

fn refresh_visibility(
    session: &AllocationSession,
    next_effects_some: bool,
    tab_bars: &mut Query<
        &mut Node,
        (
            With<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    skills_balances: &mut Query<
        &mut Node,
        (
            With<SkillsBalanceBox>,
            Without<TabBar>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    attr_bodies: &mut Query<
        &mut Node,
        (
            With<AttributesTabBody>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    skills_bodies: &mut Query<
        &mut Node,
        (
            With<SkillsTabBody>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    next_cards: &mut Query<
        &mut Node,
        (
            With<NextRankCard>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<UnspendableNote>,
        ),
    >,
    unspendable_notes: &mut Query<
        &mut Node,
        (
            With<UnspendableNote>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
        ),
    >,
) {
    let show_skills = session.skills_enabled;
    let on_skills = show_skills && session.tab == AllocationTab::Skills;
    for mut node in tab_bars {
        set_display(&mut node, show_skills);
    }
    for mut node in skills_balances {
        set_display(&mut node, show_skills);
    }
    for mut node in attr_bodies {
        set_display(&mut node, !on_skills);
    }
    for mut node in skills_bodies {
        set_display(&mut node, on_skills);
    }
    for mut node in next_cards {
        set_display(&mut node, next_effects_some);
    }
    for mut node in unspendable_notes {
        set_display(
            &mut node,
            session.draft.remaining_points() > 0 && !session.draft.can_spend_any(),
        );
    }
}

fn format_allocation_text(
    marker: AllocationText,
    session: &AllocationSession,
    catalog: Option<&Skills>,
    bindings: &Keybinds,
    next_effects: Option<&str>,
    inc_status: &(String, Color),
    undo_text: &(String, Color),
    skill_status: &(String, Color),
    footer_status: &(String, Color),
) -> (String, Color) {
    let draft = &session.draft;
    let selected = session.selected;
    let preview = draft.preview(selected);
    match marker {
        AllocationText::HeaderTitle => (
            if session.skills_enabled {
                "Allocate Points"
            } else {
                "Allocate Attribute Points"
            }
            .to_string(),
            TEXT_PRIMARY,
        ),
        AllocationText::ActionBanner => (session.action.action_banner().to_string(), TEXT_PRIMARY),
        AllocationText::AvailablePoints => (
            format!(
                "{}: {}",
                if session.skills_enabled {
                    "Attributes"
                } else {
                    "Available Points"
                },
                draft.remaining_points()
            ),
            if draft.remaining_points() > 0 {
                TEXT_HIGHLIGHT
            } else {
                TEXT_MUTED
            },
        ),
        AllocationText::PointsDetail => (format_points_detail(draft), TEXT_MUTED),
        AllocationText::AvailableSkillPoints => (
            format!("Skills: {}", draft.remaining_skill_points()),
            if draft.remaining_skill_points() > 0 {
                TEXT_HIGHLIGHT
            } else {
                TEXT_MUTED
            },
        ),
        AllocationText::SkillPointsDetail => (format_skills_detail(draft), TEXT_MUTED),
        AllocationText::TabLabel(tab) => {
            let (label, remaining) = match tab {
                AllocationTab::Attributes => ("Attributes", draft.remaining_points()),
                AllocationTab::Skills => ("Skills", draft.remaining_skill_points()),
            };
            (
                format!("{label} ({remaining})"),
                if session.tab == tab {
                    TEXT_PRIMARY
                } else {
                    TEXT_MUTED
                },
            )
        }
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
            (next_effects.unwrap_or_default().to_string(), TEXT_NEXT_RANK)
        }
        AllocationText::PreviewIncreaseStatus => inc_status.clone(),
        AllocationText::PreviewUndoStatus => undo_text.clone(),
        AllocationText::SkillSelectionTitle => match session.selected_skill {
            OrbitTarget::Centre => ("Free Centre".to_string(), TEXT_PRIMARY),
            OrbitTarget::Skill(id) => (skill_display_name(id, catalog), TEXT_PRIMARY),
        },
        AllocationText::SkillSelectionRank => {
            let added = match session.selected_skill {
                OrbitTarget::Centre => 0,
                OrbitTarget::Skill(id) => draft.added_skill_ranks(id),
            };
            (
                format_skill_selection_rank(draft, session.selected_skill, catalog),
                if added > 0 {
                    TEXT_HIGHLIGHT
                } else {
                    TEXT_PRIMARY
                },
            )
        }
        AllocationText::SkillActionStatus => skill_status.clone(),
        AllocationText::FooterStatus => footer_status.clone(),
        AllocationText::FooterLegend => (
            format_footer_legend(bindings, session.skills_enabled),
            TEXT_MUTED,
        ),
    }
}

fn refresh_screen(
    allocation: Res<SleepAllocation>,
    catalog: Option<Res<Skills>>,
    bindings: Res<Keybinds>,
    mut last_rendered: Local<(u64, u64)>,
    mut texts: Query<(&AllocationText, &mut Text, &mut TextColor)>,
    mut action_badges: Query<
        (&mut BackgroundColor, &mut BorderColor),
        (
            With<ActionBadge>,
            Without<PointsBox>,
            Without<SkillsBalanceBox>,
        ),
    >,
    mut points_boxes: Query<
        &mut BorderColor,
        (
            With<PointsBox>,
            Without<ActionBadge>,
            Without<SkillsBalanceBox>,
        ),
    >,
    mut skills_borders: Query<
        &mut BorderColor,
        (
            With<SkillsBalanceBox>,
            Without<ActionBadge>,
            Without<PointsBox>,
        ),
    >,
    mut tab_bars: Query<
        &mut Node,
        (
            With<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    mut skills_balances: Query<
        &mut Node,
        (
            With<SkillsBalanceBox>,
            Without<TabBar>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    mut attr_bodies: Query<
        &mut Node,
        (
            With<AttributesTabBody>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    mut skills_bodies: Query<
        &mut Node,
        (
            With<SkillsTabBody>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<NextRankCard>,
            Without<UnspendableNote>,
        ),
    >,
    mut next_cards: Query<
        &mut Node,
        (
            With<NextRankCard>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<UnspendableNote>,
        ),
    >,
    mut unspendable_notes: Query<
        &mut Node,
        (
            With<UnspendableNote>,
            Without<TabBar>,
            Without<SkillsBalanceBox>,
            Without<AttributesTabBody>,
            Without<SkillsTabBody>,
            Without<NextRankCard>,
        ),
    >,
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

    let catalog_ref = catalog.as_deref();
    let draft = &session.draft;
    let next_effects = next_rank_description(draft, session.selected);
    let inc_status = increase_status(draft, session.selected);
    let undo_text = undo_status(draft, session.selected, session.skills_enabled, catalog_ref);
    let skill_status = format_skill_action_status(session, catalog_ref);
    let footer_status = format_footer_status(session);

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
    let can_spend_skill = catalog_ref.is_some_and(|skills| draft.can_spend_any_skill(skills));
    for mut border in &mut skills_borders {
        let color = if can_spend_skill {
            POINTS_ACTIVE_BORDER
        } else {
            MENU_IDLE_BORDER
        };
        border.set_if_neq(BorderColor::all(color));
    }
    refresh_visibility(
        session,
        next_effects.is_some(),
        &mut tab_bars,
        &mut skills_balances,
        &mut attr_bodies,
        &mut skills_bodies,
        &mut next_cards,
        &mut unspendable_notes,
    );

    for (marker, mut text, mut color) in &mut texts {
        let (value, target_color) = format_allocation_text(
            *marker,
            session,
            catalog_ref,
            &bindings,
            next_effects.as_deref(),
            &inc_status,
            &undo_text,
            &skill_status,
            &footer_status,
        );
        text.set_if_neq(Text::new(value));
        color.set_if_neq(TextColor(target_color));
    }
}

/// Cached enabled flags for every control on the sleep allocation screen,
/// recomputed only when `(session_id, revision)` changes so idle and hover-only
/// frames avoid repeated catalog traversals and reachability rebuilds.
#[derive(Default)]
struct ControlEnabledCache {
    token: (u64, u64),
    decrease_attr: [bool; AttributeId::VARIANTS.len()],
    increase_attr: [bool; AttributeId::VARIANTS.len()],
    buy_skill: bool,
    undo_skill: bool,
    reset: bool,
}

impl ControlEnabledCache {
    fn sync(&mut self, session: &AllocationSession, catalog: Option<&Skills>) {
        let token = (session.session_id, session.revision);
        if self.token == token {
            return;
        }
        self.token = token;
        let draft = &session.draft;
        for &id in AttributeId::VARIANTS {
            let index = usize::from(id);
            self.decrease_attr[index] = if session.skills_enabled {
                catalog.is_some_and(|skills| draft.can_decrease_with_skills(skills, id).is_ok())
            } else {
                draft.can_decrease(id).is_ok()
            };
            self.increase_attr[index] = draft.can_increase(id).is_ok();
        }
        self.buy_skill = match (session.selected_skill, catalog) {
            (OrbitTarget::Skill(id), Some(skills)) => draft.can_buy_skill(skills, id).is_ok(),
            _ => false,
        };
        self.undo_skill = match (session.selected_skill, catalog) {
            (OrbitTarget::Skill(id), Some(skills)) => draft.can_undo_skill(skills, id).is_ok(),
            _ => false,
        };
        self.reset = draft.has_changes();
    }

    fn is_enabled(&self, control: AllocationControl) -> bool {
        match control {
            AllocationControl::DecreaseAttribute(id) => self.decrease_attr[usize::from(id)],
            AllocationControl::IncreaseAttribute(id) => self.increase_attr[usize::from(id)],
            AllocationControl::BuySkill => self.buy_skill,
            AllocationControl::UndoSkill => self.undo_skill,
            AllocationControl::Action(AllocationAction::Reset) => self.reset,
            AllocationControl::SelectTab(_)
            | AllocationControl::SelectAttribute(_)
            | AllocationControl::Action(_) => true,
        }
    }
}

fn control_colors(
    control: AllocationControl,
    session: &AllocationSession,
    enabled: &ControlEnabledCache,
    hovered: bool,
    pressed: bool,
) -> (Color, Color, bool) {
    let is_enabled = enabled.is_enabled(control);
    match control {
        AllocationControl::SelectTab(tab) => {
            let active = session.tab == tab;
            let focused = session.focus == AllocationFocus::Tab(tab);
            let bg = if active {
                ROW_SELECTED_BG
            } else if hovered || pressed {
                ROW_HOVER_BG
            } else {
                BUTTON
            };
            let border = if focused {
                MENU_SELECTED_BORDER
            } else if active {
                ACTION_SAVE_BORDER
            } else {
                MENU_IDLE_BORDER
            };
            (bg, border, true)
        }
        AllocationControl::SelectAttribute(id) => {
            let focused = session.focus == AllocationFocus::Attribute(id);
            let selected = session.selected == id;
            let bg = if selected {
                ROW_SELECTED_BG
            } else if hovered || pressed {
                ROW_HOVER_BG
            } else {
                ROW_IDLE_BG
            };
            let border = if focused {
                MENU_SELECTED_BORDER
            } else if selected {
                ACTION_SAVE_BORDER
            } else {
                MENU_IDLE_BORDER
            };
            (bg, border, true)
        }
        AllocationControl::DecreaseAttribute(_)
        | AllocationControl::IncreaseAttribute(_)
        | AllocationControl::BuySkill
        | AllocationControl::UndoSkill => {
            let (bg, border) = step_button_colors(is_enabled, hovered, pressed);
            (bg, border, is_enabled)
        }
        AllocationControl::Action(action) => {
            let focused = session.focus == AllocationFocus::Action(action);
            let bg = if !is_enabled {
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
            let border = if focused {
                MENU_SELECTED_BORDER
            } else if !is_enabled {
                DISABLED_BORDER
            } else if action == AllocationAction::SpendLater {
                ACTION_SAVE_BORDER
            } else {
                MENU_IDLE_BORDER
            };
            (bg, border, is_enabled)
        }
    }
}

fn style_controls(
    allocation: Res<SleepAllocation>,
    catalog: Option<Res<Skills>>,
    mut enabled_cache: Local<ControlEnabledCache>,
    mut controls: Query<(
        &AllocationControl,
        Option<&PickingInteraction>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut labels: Query<(&ControlLabel, &mut TextColor)>,
) {
    let Some(session) = allocation.session.as_ref() else {
        enabled_cache.token = (0, 0);
        return;
    };
    enabled_cache.sync(session, catalog.as_deref());
    for (&control, interaction, mut bg, mut border) in &mut controls {
        let hovered = matches!(interaction, Some(PickingInteraction::Hovered));
        let pressed = matches!(interaction, Some(PickingInteraction::Pressed));
        let (target_bg, target_border, _) =
            control_colors(control, session, &enabled_cache, hovered, pressed);
        bg.set_if_neq(BackgroundColor(target_bg));
        border.set_if_neq(BorderColor::all(target_border));
    }
    for (label, mut color) in &mut labels {
        let enabled = enabled_cache.is_enabled(label.0);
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
        (
            With<AttributeListPane>,
            Without<PreviewPane>,
            Without<SkillsOrbitScroll>,
        ),
    >,
    mut preview_panes: Query<
        (&ComputedNode, &RelativeCursorPosition, &mut ScrollPosition),
        (
            With<PreviewPane>,
            Without<AttributeListPane>,
            Without<SkillsOrbitScroll>,
        ),
    >,
    mut orbit_scrolls: Query<
        (&ComputedNode, &RelativeCursorPosition, &mut ScrollPosition),
        (
            With<SkillsOrbitScroll>,
            Without<AttributeListPane>,
            Without<PreviewPane>,
        ),
    >,
    rows: Query<(&AttributeRow, &ComputedNode, &UiGlobalTransform)>,
) {
    if !allocation.is_open() {
        return;
    }
    let delta_y = wheel.map_or(0.0, |scroll| scroll.delta.y);
    if delta_y != 0.0 {
        if allocation.tab() == Some(AllocationTab::Skills) && allocation.skills_enabled() {
            for (node, cursor, mut position) in &mut orbit_scrolls {
                scroll_hovered(delta_y, cursor, node, &mut position);
            }
        } else {
            for (node, _, cursor, mut position) in &mut list_panes {
                scroll_hovered(delta_y, cursor, node, &mut position);
            }
            for (node, cursor, mut position) in &mut preview_panes {
                scroll_hovered(delta_y, cursor, node, &mut position);
            }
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
        for (_, _, mut position) in &mut preview_panes {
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
    if allocation.opened_this_frame
        || allocation.closed_this_frame
        || allocation.focused_skill_graph_this_frame
    {
        allocation.opened_this_frame = false;
        allocation.closed_this_frame = false;
        allocation.focused_skill_graph_this_frame = false;
    }
}

fn clear_session(mut allocation: ResMut<SleepAllocation>) {
    if allocation.is_open()
        || allocation.opened_this_frame
        || allocation.closed_this_frame
        || allocation.focused_skill_graph_this_frame
    {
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

    fn allocation_test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SleepPlugin))
            .insert_state(GameState::SleepMenu)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<ActiveBed>()
            .init_resource::<crate::quest::QuestJournal>()
            .add_message::<SaveAtBed>()
            .add_message::<SleepWithoutSaving>();
        let bed = app
            .world_mut()
            .spawn((Bed, CheckpointBed(STARTING_TENT_BED)))
            .id();
        app.world_mut().resource_mut::<ActiveBed>().0 = Some(bed);
        app.update();
        app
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

    fn click_control(app: &mut App, target: AllocationControl) {
        let entity = control_entity(app, target);
        app.world_mut().trigger(pointer_click(entity));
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
        up: KeyCode,
        down: KeyCode,
        left: KeyCode,
        right: KeyCode,
        action: KeyCode,
    }

    impl InputDriver {
        fn new(app: &mut App, mode: InputMode) -> Self {
            let driver = Self {
                mode,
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
                    click_control(app, AllocationControl::SelectAttribute(target));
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
                    click_control(app, AllocationControl::IncreaseAttribute(id));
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
                    click_control(app, AllocationControl::DecreaseAttribute(id));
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
                        Some(AllocationFocus::Tab(_)) => {
                            press_once(app, self.up);
                            AllocationAction::SpendLater
                        }
                        Some(AllocationFocus::SkillGraph) => {
                            press_once(app, KeyCode::Tab);
                            AllocationAction::Confirm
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
                    app.world_mut().trigger(pointer_click(entity));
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
            let mut app = allocation_test_app();
            let driver = InputDriver::new(&mut app, mode);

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
            let mut app = allocation_test_app();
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
                app.world_mut().trigger(pointer_click(spend_later));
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
        let mut app = allocation_test_app();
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
        crate::ui::menu_ui::move_pointer(&mut app, agility_row);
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

    #[test]
    fn resizing_across_the_panel_breakpoint_preserves_keyboard_focus_until_pointer_motion() {
        let mut app = allocation_test_app();
        open_staged(&mut app, SleepChoice::Sleep, AttributeRanks::default(), 3);
        press_once(&mut app, KeyCode::ArrowDown);
        press_once(&mut app, KeyCode::ArrowRight);
        let strength = control_entity(
            &mut app,
            AllocationControl::SelectAttribute(AttributeId::Strength),
        );
        for (width, direction) in [(840., FlexDirection::Column), (1280., FlexDirection::Row)] {
            let world = app.world_mut();
            world
                .query_filtered::<&mut Node, With<SleepAllocationScreen>>()
                .single_mut(world)
                .expect("allocation screen")
                .width = px(width);
            world
                .entity_mut(strength)
                .insert(PickingInteraction::Hovered);
            app.update();
            let world = app.world_mut();
            assert_eq!(
                world
                    .query_filtered::<&Node, With<AllocationBody>>()
                    .single(world)
                    .expect("allocation body")
                    .flex_direction,
                direction
            );
            assert_eq!(
                world.resource::<SleepAllocation>().focus(),
                Some(AllocationFocus::Attribute(AttributeId::Vitality))
            );
        }
        press_once(&mut app, KeyCode::ArrowLeft);
        assert_eq!(
            app.world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("allocation draft")
                .added(AttributeId::Vitality),
            0
        );
        crate::ui::menu_ui::move_pointer(&mut app, strength);
        app.update();
        assert_eq!(
            app.world().resource::<SleepAllocation>().focus(),
            Some(AllocationFocus::Attribute(AttributeId::Strength))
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
            // Content taller than the viewport, as the rows below lay out,
            // so the wheel clamp's range is real and a wheel step is what
            // moves the list rather than clamping to zero.
            pane_node.content_size = Vec2::new(560.0, 460.0);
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
            after_wheel_y > 0.0 && after_wheel_y < scrolled_y,
            "mouse wheel up over the hovered list pane must scroll toward the top by a step, \
             not clamp away: wheel {after_wheel_y} from {scrolled_y}"
        );
    }

    #[test]
    fn normal_and_compact_layouts_render_previews_caps_glyphs_and_scroll_without_hover() {
        let mut app = allocation_test_app();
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
        let starting_skills = crate::skills::SkillRanks::default();
        let live_progress = CharacterProgress {
            level: Level::new(4).expect("valid test level"),
            unspent: 6,
            skill_unspent: 2,
            granted_skill_points: 0,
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
                .get_mut::<crate::skills::SkillRanks>(player)
                .expect("skills") = starting_skills.clone();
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
        let snapshot_files = || {
            let mut entries: Vec<_> = std::fs::read_dir(&save_dir)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|entry| {
                    let meta = entry.metadata().ok();
                    (
                        entry.file_name(),
                        meta.as_ref().map(std::fs::Metadata::len),
                        meta.and_then(|m| m.modified().ok()),
                    )
                })
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            entries
        };
        let snapshot_live = |world: &World| {
            let player = world.player_entity();
            (
                world.get::<AttributeRanks>(player).expect("ranks").clone(),
                world
                    .get::<crate::skills::SkillRanks>(player)
                    .expect("skills")
                    .clone(),
                *world.get::<CharacterProgress>(player).expect("progress"),
                *world.get::<Meal>(player).expect("meal"),
                world.get::<Health>(player).expect("health").maximum(),
                world.get::<Stamina>(player).expect("stamina").tuning(),
                world.get::<Uumma>(player).expect("uumma").tuning(),
                world.resource::<crate::quest::QuestJournal>().revision(),
                world
                    .get_resource::<crate::dialogue::Dialogue>()
                    .map(crate::dialogue::Dialogue::revision),
                world.resource::<RespawnClock>().day(),
                world.resource::<RunSave>().checkpoint().is_some(),
                snapshot_files(),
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

        // Navigate from Vitality to Reset All (ArrowUp -> SpendLater, ArrowRight -> Reset All, Enter).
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

        exercise_joint_live_isolation_phase(
            &mut app,
            starting_ranks,
            starting_skills,
            live_progress.unspent,
            &snapshot_live,
        );
    }

    fn exercise_joint_live_isolation_phase<T: std::fmt::Debug + PartialEq>(
        app: &mut App,
        starting_ranks: AttributeRanks,
        starting_skills: crate::skills::SkillRanks,
        unspent: u32,
        snapshot_live: &impl Fn(&World) -> T,
    ) {
        // Joint Attributes + Skills phase: edits, blocked undos, Reset All, and Cancel never mutate
        // live attributes, skills, journal, dialogue, clock, checkpoint, or save files.
        let catalog = app.world().resource::<Skills>().clone();
        let concentration = ContentId::new("concentration");
        let still_focus = ContentId::new("still_focus");
        let battlemage = ContentId::new("battlemage");
        let str_req = skill_min_attr(&catalog, "battlemage", AttributeId::Strength);
        let focus_req = skill_min_attr(&catalog, "battlemage", AttributeId::Focus)
            .max(skill_min_attr(&catalog, "still_focus", AttributeId::Focus));
        let joint_ranks = starting_ranks
            .with_rank(AttributeId::Strength, str_req - 1)
            .with_rank(AttributeId::Focus, focus_req);
        {
            let world = app.world_mut();
            let player = world.player_entity();
            *world.get_mut::<AttributeRanks>(player).expect("ranks") = joint_ranks.clone();
        }
        app.update();
        let before_joint = snapshot_live(app.world());
        let projected_level = Level::new(8).expect("projected level");
        let skill_pool = crate::skills::earned_skill_points(projected_level)
            .saturating_sub(starting_skills.spent_points());
        let joint_draft = AttributeAllocationDraft::new_with_skills(
            joint_ranks,
            unspent,
            starting_skills,
            projected_level,
            skill_pool,
            0,
            &catalog,
        )
        .expect("valid staged joint draft");
        app.world_mut()
            .resource_mut::<SleepAllocation>()
            .open_with_skills(SleepChoice::SleepAndSave, joint_draft);
        app.update();
        provide_orbit_layout(app);

        click_control(
            app,
            AllocationControl::IncreaseAttribute(AttributeId::Strength),
        );
        click_control(app, AllocationControl::SelectTab(AllocationTab::Skills));
        select_skill_pointer(app, concentration);
        click_control(app, AllocationControl::BuySkill);
        select_skill_pointer(app, still_focus);
        click_control(app, AllocationControl::BuySkill);
        select_skill_pointer(app, battlemage);
        click_control(app, AllocationControl::BuySkill);
        click_control(app, AllocationControl::SelectTab(AllocationTab::Attributes));
        click_control(
            app,
            AllocationControl::DecreaseAttribute(AttributeId::Strength),
        );
        assert_eq!(snapshot_live(app.world()), before_joint);

        click_control(app, AllocationControl::Action(AllocationAction::Reset));
        assert_eq!(snapshot_live(app.world()), before_joint);

        click_control(app, AllocationControl::Action(AllocationAction::Cancel));
        assert!(!app.world().resource::<SleepAllocation>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
        assert_eq!(snapshot_live(app.world()), before_joint);
    }

    fn joint_test_app() -> App {
        use crate::ui::orbit_ui::OrbitUiPlugin;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SleepPlugin, OrbitUiPlugin))
            .insert_state(GameState::SleepMenu)
            .insert_resource(crate::content::test_skills().clone())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<ActiveBed>()
            .init_resource::<crate::quest::QuestJournal>()
            .add_message::<SaveAtBed>()
            .add_message::<SleepWithoutSaving>();
        let bed = app
            .world_mut()
            .spawn((Bed, CheckpointBed(STARTING_TENT_BED)))
            .id();
        app.world_mut().resource_mut::<ActiveBed>().0 = Some(bed);
        app.update();
        app
    }

    fn open_staged_joint(
        app: &mut App,
        action: SleepChoice,
        ranks: AttributeRanks,
        attr_points: u32,
        skills: crate::skills::SkillRanks,
        level: u32,
    ) {
        let catalog = app.world().resource::<Skills>().clone();
        let projected_level = Level::new(level).expect("valid test level");
        let skill_pool = crate::skills::earned_skill_points(projected_level)
            .saturating_sub(skills.spent_points());
        let draft = AttributeAllocationDraft::new_with_skills(
            ranks,
            attr_points,
            skills,
            projected_level,
            skill_pool,
            0,
            &catalog,
        )
        .expect("valid joint test draft");
        app.world_mut()
            .resource_mut::<SleepAllocation>()
            .open_with_skills(action, draft);
        app.update();
    }

    fn orbit_node_button(app: &mut App, target: OrbitTarget) -> Entity {
        use crate::ui::orbit_ui::OrbitNodeButton;
        let view_entity = app
            .world_mut()
            .query_filtered::<Entity, With<AllocationOrbitView>>()
            .single(app.world())
            .expect("allocation orbit view");
        let world = app.world_mut();
        world
            .query::<(Entity, &OrbitNodeButton)>()
            .iter(world)
            .find_map(|(entity, button)| {
                (button.view == view_entity && button.target == target).then_some(entity)
            })
            .unwrap_or_else(|| panic!("missing OrbitNodeButton for {target:?}"))
    }

    fn select_skill_pointer(app: &mut App, skill_id: ContentId) {
        let btn = orbit_node_button(app, OrbitTarget::Skill(skill_id));
        app.world_mut().trigger(pointer_click(btn));
        app.update();
    }

    fn provide_orbit_layout(app: &mut App) {
        use crate::ui::orbit_ui::OrbitGraphCanvas;
        let view_entity = app
            .world_mut()
            .query_filtered::<Entity, With<AllocationOrbitView>>()
            .single(app.world())
            .expect("allocation orbit view");
        let canvas_entity = app
            .world_mut()
            .query::<(Entity, &OrbitGraphCanvas)>()
            .iter(app.world())
            .find_map(|(entity, canvas)| (canvas.view == view_entity).then_some(entity))
            .expect("allocation orbit canvas");
        app.world_mut()
            .entity_mut(view_entity)
            .insert(ComputedNode {
                size: Vec2::new(920.0, 480.0),
                inverse_scale_factor: 1.0,
                ..default()
            });
        app.world_mut()
            .entity_mut(canvas_entity)
            .insert(ComputedNode {
                size: Vec2::new(520.0, 420.0),
                inverse_scale_factor: 1.0,
                ..default()
            });
        app.update();
    }

    fn press_combo(app: &mut App, modifier: KeyCode, key: KeyCode) {
        {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.press(modifier);
            input.press(key);
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn skill_min_attr(catalog: &Skills, skill_id: &str, attr: AttributeId) -> u8 {
        catalog
            .get(ContentId::new(skill_id))
            .expect("catalog skill exists")
            .ranks[0]
            .requirements
            .iter()
            .find(|req| req.attribute == attr)
            .expect("skill requires attribute")
            .minimum
    }

    fn skill_display(catalog: &Skills, skill_id: &str) -> String {
        catalog
            .get(ContentId::new(skill_id))
            .expect("catalog skill exists")
            .name
            .clone()
    }

    fn allocation_text_value(app: &mut App, match_fn: impl Fn(&AllocationText) -> bool) -> String {
        let world = app.world_mut();
        world
            .query::<(&AllocationText, &Text)>()
            .iter(world)
            .find_map(|(marker, text)| match_fn(marker).then(|| text.0.clone()))
            .expect("expected allocation text node")
    }

    fn assert_joint_balances(app: &mut App, expected_attr: u32, expected_skill: u32) {
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("active draft");
        assert_eq!(draft.remaining_points(), expected_attr, "attribute balance");
        assert_eq!(
            draft.remaining_skill_points(),
            expected_skill,
            "skill balance"
        );
        let attr_text =
            allocation_text_value(app, |m| matches!(m, AllocationText::AvailablePoints));
        let skill_text =
            allocation_text_value(app, |m| matches!(m, AllocationText::AvailableSkillPoints));
        assert!(
            attr_text.contains(&expected_attr.to_string()),
            "attribute balance readout {attr_text:?} must report {expected_attr}"
        );
        assert!(
            skill_text.contains(&expected_skill.to_string()),
            "skill balance readout {skill_text:?} must report {expected_skill}"
        );
    }

    #[test]
    fn joint_draft_tab_defaults_and_proposed_attribute_enables_skill_purchase() {
        let catalog = crate::content::test_skills().clone();
        let concentration = ContentId::new("concentration");
        let still_focus = ContentId::new("still_focus");
        let battlemage = ContentId::new("battlemage");
        let str_req = skill_min_attr(&catalog, "battlemage", AttributeId::Strength);
        let focus_req = skill_min_attr(&catalog, "battlemage", AttributeId::Focus)
            .max(skill_min_attr(&catalog, "still_focus", AttributeId::Focus));
        let base_attrs = AttributeRanks::default()
            .with_rank(AttributeId::Strength, str_req)
            .with_rank(AttributeId::Focus, focus_req);

        let empty_skills = crate::skills::SkillRanks::default();
        let skill_pts_at = |lvl| {
            crate::skills::earned_skill_points(Level::new(lvl).expect("valid test level"))
                .saturating_sub(empty_skills.spent_points())
        };
        // Table over starting budgets: attribute-only, skill-only, and both.
        let cases = [
            (
                "attribute points only",
                base_attrs.clone(),
                3,
                1,
                AllocationTab::Attributes,
                3,
                skill_pts_at(1),
            ),
            (
                "skill points only",
                base_attrs.clone(),
                0,
                4,
                AllocationTab::Skills,
                0,
                skill_pts_at(4),
            ),
            (
                "both budgets",
                base_attrs
                    .clone()
                    .with_rank(AttributeId::Strength, str_req - 1),
                2,
                6,
                AllocationTab::Attributes,
                2,
                skill_pts_at(6),
            ),
        ];

        for (label, attrs, attr_pts, level, expected_tab, exp_attr, exp_skill) in cases {
            let mut app = joint_test_app();
            open_staged_joint(
                &mut app,
                SleepChoice::SleepAndSave,
                attrs,
                attr_pts,
                crate::skills::SkillRanks::default(),
                level,
            );
            assert_eq!(
                app.world().resource::<SleepAllocation>().tab(),
                Some(expected_tab),
                "{label}: initial tab"
            );
            assert_eq!(
                app.world().resource::<SleepAllocation>().focus(),
                Some(AllocationFocus::Action(AllocationAction::SpendLater)),
                "{label}: initial focus stays on Spend Later"
            );
            assert_joint_balances(&mut app, exp_attr, exp_skill);

            // Switch to the opposite tab and confirm both balances remain visible and independent.
            click_control(&mut app, AllocationControl::SelectTab(expected_tab.other()));
            assert_eq!(
                app.world().resource::<SleepAllocation>().tab(),
                Some(expected_tab.other())
            );
            assert_joint_balances(&mut app, exp_attr, exp_skill);
            provide_orbit_layout(&mut app);

            if exp_skill == 0 {
                // Attribute-only refuses buying a skill without changing attribute balance.
                click_control(
                    &mut app,
                    AllocationControl::SelectTab(AllocationTab::Skills),
                );
                select_skill_pointer(&mut app, concentration);
                click_control(&mut app, AllocationControl::BuySkill);
                assert_joint_balances(&mut app, exp_attr, 0);
                assert!(
                    app.world()
                        .resource::<SleepAllocation>()
                        .feedback()
                        .is_some(),
                    "{label}: buying without skill points must explain refusal"
                );
            }
            if exp_attr == 0 {
                // Skill-only refuses increasing an attribute without changing skill balance.
                click_control(
                    &mut app,
                    AllocationControl::SelectTab(AllocationTab::Attributes),
                );
                click_control(
                    &mut app,
                    AllocationControl::IncreaseAttribute(AttributeId::Strength),
                );
                assert_joint_balances(&mut app, 0, exp_skill);
            }
        }

        assert_proposed_attribute_enables_battlemage(
            base_attrs,
            str_req,
            concentration,
            still_focus,
            battlemage,
        );
    }

    fn assert_proposed_attribute_enables_battlemage(
        base_attrs: AttributeRanks,
        str_req: u8,
        concentration: ContentId,
        still_focus: ContentId,
        battlemage: ContentId,
    ) {
        // Proposed Strength increase immediately enables Battlemage, and each activation buys 1 rank.
        let mut app = joint_test_app();
        let attrs = base_attrs.with_rank(AttributeId::Strength, str_req - 1);
        let starting_skills = crate::skills::SkillRanks::default();
        let start_skill_pts =
            crate::skills::earned_skill_points(Level::new(8).expect("valid test level"))
                .saturating_sub(starting_skills.spent_points());
        assert!(start_skill_pts >= 4, "need 4 skill points for this path");
        open_staged_joint(
            &mut app,
            SleepChoice::SleepAndSave,
            attrs,
            2,
            starting_skills,
            8,
        );
        provide_orbit_layout(&mut app);

        click_control(
            &mut app,
            AllocationControl::SelectTab(AllocationTab::Skills),
        );
        select_skill_pointer(&mut app, concentration);
        click_control(&mut app, AllocationControl::BuySkill);
        select_skill_pointer(&mut app, still_focus);
        click_control(&mut app, AllocationControl::BuySkill);
        {
            let draft = app
                .world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("draft");
            assert_eq!(draft.proposed_skill_rank(concentration), 1);
            assert_eq!(draft.added_skill_ranks(concentration), 1);
            assert_eq!(draft.proposed_skill_rank(still_focus), 1);
        }
        assert_joint_balances(&mut app, 2, start_skill_pts - 2);

        // Battlemage is connected via Still Focus but still blocked by Strength < minimum.
        select_skill_pointer(&mut app, battlemage);
        click_control(&mut app, AllocationControl::BuySkill);
        let feedback = app
            .world()
            .resource::<SleepAllocation>()
            .feedback()
            .expect("missing Strength must report feedback")
            .to_string();
        assert!(
            feedback.contains(AttributeId::Strength.name()),
            "expected Strength requirement in feedback, got {feedback:?}"
        );
        assert_joint_balances(&mut app, 2, start_skill_pts - 2);

        // Switch to Attributes, increase Strength by 1, and return: edits retained & Battlemage unlocked.
        click_control(
            &mut app,
            AllocationControl::SelectTab(AllocationTab::Attributes),
        );
        assert_joint_balances(&mut app, 2, start_skill_pts - 2);
        click_control(
            &mut app,
            AllocationControl::IncreaseAttribute(AttributeId::Strength),
        );
        assert_joint_balances(&mut app, 1, start_skill_pts - 2);

        click_control(
            &mut app,
            AllocationControl::SelectTab(AllocationTab::Skills),
        );
        assert_joint_balances(&mut app, 1, start_skill_pts - 2);
        select_skill_pointer(&mut app, battlemage);
        click_control(&mut app, AllocationControl::BuySkill);
        assert_joint_balances(&mut app, 1, start_skill_pts - 3);
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("draft");
        assert_eq!(draft.proposed_skill_rank(concentration), 1);
        assert_eq!(draft.proposed_skill_rank(still_focus), 1);
        assert_eq!(draft.proposed_skill_rank(battlemage), 1);

        // Second activation on Concentration buys rank 2 (exactly one rank per activation).
        select_skill_pointer(&mut app, concentration);
        click_control(&mut app, AllocationControl::BuySkill);
        assert_joint_balances(&mut app, 1, start_skill_pts - 4);
        assert_eq!(
            app.world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("draft")
                .proposed_skill_rank(concentration),
            2
        );
        let orbit_view = app
            .world_mut()
            .query_filtered::<&OrbitView, With<AllocationOrbitView>>()
            .single(app.world())
            .expect("orbit view");
        assert_eq!(orbit_view.data().effective_rank(battlemage), 1);
        assert_eq!(
            orbit_view.data().remaining_skill_points(),
            start_skill_pts - 4
        );
    }

    #[test]
    fn joint_draft_blocks_dependent_and_stranding_undos_until_second_route_exists() {
        let catalog = crate::content::test_skills().clone();
        let concentration = ContentId::new("concentration");
        let still_focus = ContentId::new("still_focus");
        let footwork = ContentId::new("footwork");
        let wide_sweep = ContentId::new("wide_sweep");
        let battlemage = ContentId::new("battlemage");
        let gatherer = ContentId::new("gatherer");
        let battlemage_name = skill_display(&catalog, "battlemage");
        let gatherer_name = skill_display(&catalog, "gatherer");

        let str_req = skill_min_attr(&catalog, "battlemage", AttributeId::Strength);
        let focus_req = skill_min_attr(&catalog, "battlemage", AttributeId::Focus)
            .max(skill_min_attr(&catalog, "still_focus", AttributeId::Focus));
        let end_req = skill_min_attr(&catalog, "gatherer", AttributeId::Endurance);
        let starting_attrs = AttributeRanks::default()
            .with_rank(AttributeId::Strength, str_req - 1)
            .with_rank(AttributeId::Focus, focus_req)
            .with_rank(AttributeId::Endurance, end_req);
        let confirmed = crate::skills::SkillRanks::default().with_rank(gatherer, 1);

        let mut app = joint_test_app();
        let start_skill_pts =
            crate::skills::earned_skill_points(Level::new(12).expect("valid test level"))
                .saturating_sub(confirmed.spent_points());
        assert!(start_skill_pts >= 5, "need 5 skill points for both routes");
        open_staged_joint(
            &mut app,
            SleepChoice::SleepAndSave,
            starting_attrs,
            2,
            confirmed,
            12,
        );
        provide_orbit_layout(&mut app);

        // Raise Strength to meet Battlemage, then propose Concentration -> Still Focus -> Battlemage.
        click_control(
            &mut app,
            AllocationControl::IncreaseAttribute(AttributeId::Strength),
        );
        assert_joint_balances(&mut app, 1, start_skill_pts);
        click_control(
            &mut app,
            AllocationControl::SelectTab(AllocationTab::Skills),
        );
        select_skill_pointer(&mut app, concentration);
        click_control(&mut app, AllocationControl::BuySkill);
        select_skill_pointer(&mut app, still_focus);
        click_control(&mut app, AllocationControl::BuySkill);
        select_skill_pointer(&mut app, battlemage);
        click_control(&mut app, AllocationControl::BuySkill);
        assert_joint_balances(&mut app, 1, start_skill_pts - 3);

        // Blocked attribute undo must name Battlemage and leave both balances untouched.
        click_control(
            &mut app,
            AllocationControl::SelectTab(AllocationTab::Attributes),
        );
        click_control(
            &mut app,
            AllocationControl::DecreaseAttribute(AttributeId::Strength),
        );
        let attr_error = app
            .world()
            .resource::<SleepAllocation>()
            .feedback()
            .expect("blocked Strength undo feedback")
            .to_string();
        assert!(
            attr_error.contains(&battlemage_name),
            "blocked attribute undo must name {battlemage_name:?}, got {attr_error:?}"
        );
        assert_joint_balances(&mut app, 1, start_skill_pts - 3);

        // Blocked path undo must name Battlemage and leave both balances untouched.
        click_control(
            &mut app,
            AllocationControl::SelectTab(AllocationTab::Skills),
        );
        select_skill_pointer(&mut app, still_focus);
        click_control(&mut app, AllocationControl::UndoSkill);
        let path_error = app
            .world()
            .resource::<SleepAllocation>()
            .feedback()
            .expect("blocked path undo feedback")
            .to_string();
        assert!(
            path_error.contains(&battlemage_name),
            "blocked path undo must name {battlemage_name:?}, got {path_error:?}"
        );
        assert_joint_balances(&mut app, 1, start_skill_pts - 3);

        // Undoing a previously confirmed perk is refused and names the perk.
        select_skill_pointer(&mut app, gatherer);
        click_control(&mut app, AllocationControl::UndoSkill);
        let confirmed_error = app
            .world()
            .resource::<SleepAllocation>()
            .feedback()
            .expect("blocked confirmed undo feedback")
            .to_string();
        assert!(
            confirmed_error.contains(&gatherer_name),
            "confirmed undo refusal must name {gatherer_name:?}, got {confirmed_error:?}"
        );

        // Add the second route through Footwork -> Wide Sweep, then undo Still Focus successfully.
        select_skill_pointer(&mut app, footwork);
        click_control(&mut app, AllocationControl::BuySkill);
        select_skill_pointer(&mut app, wide_sweep);
        click_control(&mut app, AllocationControl::BuySkill);
        assert_joint_balances(&mut app, 1, start_skill_pts - 5);
        select_skill_pointer(&mut app, still_focus);
        click_control(&mut app, AllocationControl::UndoSkill);
        assert_joint_balances(&mut app, 1, start_skill_pts - 4);
        let draft = app
            .world()
            .resource::<SleepAllocation>()
            .draft()
            .expect("draft");
        assert_eq!(draft.proposed_skill_rank(still_focus), 0);
        assert_eq!(draft.proposed_skill_rank(footwork), 1);
        assert_eq!(draft.proposed_skill_rank(wide_sweep), 1);
        assert_eq!(draft.proposed_skill_rank(battlemage), 1);
        assert_eq!(draft.proposed_skill_rank(gatherer), 1);
    }

    fn edit_both_tabs(app: &mut App, driver: &InputDriver) {
        let concentration = ContentId::new("concentration");
        match driver.mode {
            InputMode::ReboundKeyboard => {
                driver.increase(app, AttributeId::Strength);
                press_combo(app, KeyCode::ControlLeft, KeyCode::Tab);
                assert_eq!(
                    app.world().resource::<SleepAllocation>().tab(),
                    Some(AllocationTab::Skills)
                );
                assert_eq!(
                    app.world().resource::<SleepAllocation>().focus(),
                    Some(AllocationFocus::SkillGraph)
                );
                // From Centre, MenuLeft navigates to Concentration in the shipped catalog
                // and updates the Skills action strip on the exact same frame.
                // After Reset All, selection remains on Concentration, so only step left
                // when starting at Centre (stepping left from Concentration visits Composure).
                if app.world().resource::<SleepAllocation>().selected_skill()
                    == Some(OrbitTarget::Centre)
                {
                    press_once(app, driver.left);
                }
                assert_eq!(
                    app.world().resource::<SleepAllocation>().selected_skill(),
                    Some(OrbitTarget::Skill(concentration))
                );
                let strip_title = allocation_text_value(app, |m| {
                    matches!(m, AllocationText::SkillSelectionTitle)
                });
                let expected_name = app
                    .world()
                    .resource::<Skills>()
                    .get(concentration)
                    .expect("concentration exists")
                    .name
                    .clone();
                assert_eq!(
                    strip_title, expected_name,
                    "Skills action strip must reflect Orbit selection on the same frame"
                );
                press_once(app, driver.action);
            }
            InputMode::Pointer => {
                driver.increase(app, AttributeId::Strength);
                click_control(app, AllocationControl::SelectTab(AllocationTab::Skills));
                select_skill_pointer(app, concentration);
                click_control(app, AllocationControl::BuySkill);
            }
        }
    }

    #[test]
    fn joint_draft_keyboard_and_pointer_reset_confirm_spend_later_and_cancel() {
        let catalog = crate::content::test_skills().clone();
        let concentration = ContentId::new("concentration");
        let gatherer = ContentId::new("gatherer");
        let str_req = skill_min_attr(&catalog, "footwork", AttributeId::Strength);
        let focus_req = skill_min_attr(&catalog, "concentration", AttributeId::Focus);
        let end_req = skill_min_attr(&catalog, "gatherer", AttributeId::Endurance);
        let starting_attrs = AttributeRanks::default()
            .with_rank(AttributeId::Strength, str_req)
            .with_rank(AttributeId::Focus, focus_req)
            .with_rank(AttributeId::Endurance, end_req);
        let confirmed_skills = crate::skills::SkillRanks::default().with_rank(gatherer, 1);

        for mode in [InputMode::ReboundKeyboard, InputMode::Pointer] {
            let mut app = joint_test_app();
            let driver = InputDriver::new(&mut app, mode);
            exercise_joint_outcomes(
                &mut app,
                &driver,
                &starting_attrs,
                &confirmed_skills,
                str_req,
                concentration,
            );
        }

        // Verify keyboard Backspace undoes a single draft skill rank on the Skills tab,
        // and entering SkillGraph with MenuUp/MenuDown is selection-neutral.
        let mut app = joint_test_app();
        let start_skill_pts =
            crate::skills::earned_skill_points(Level::new(8).expect("valid test level"))
                .saturating_sub(confirmed_skills.spent_points());
        open_staged_joint(
            &mut app,
            SleepChoice::SleepAndSave,
            starting_attrs,
            2,
            confirmed_skills,
            8,
        );
        provide_orbit_layout(&mut app);
        press_combo(&mut app, KeyCode::ControlLeft, KeyCode::Tab);
        press_once(&mut app, KeyCode::KeyA);
        press_once(&mut app, KeyCode::Enter);
        assert_joint_balances(&mut app, 2, start_skill_pts - 1);
        press_once(&mut app, KeyCode::Backspace);
        assert_joint_balances(&mut app, 2, start_skill_pts);

        // Return focus to footer (Tab), then back to SkillGraph (ArrowUp) -> selection stays on Concentration.
        let selected_before = app.world().resource::<SleepAllocation>().selected_skill();
        press_once(&mut app, KeyCode::Tab);
        assert_eq!(
            app.world().resource::<SleepAllocation>().focus(),
            Some(AllocationFocus::Action(AllocationAction::Confirm))
        );
        press_once(&mut app, KeyCode::ArrowUp);
        assert_eq!(
            app.world().resource::<SleepAllocation>().focus(),
            Some(AllocationFocus::SkillGraph)
        );
        assert_eq!(
            app.world().resource::<SleepAllocation>().selected_skill(),
            selected_before,
            "entering SkillGraph via MenuUp must not move Orbit selection on the same frame"
        );
        // Move focus to tab bar (Tab), then back into SkillGraph (ArrowDown) -> still selection-neutral.
        press_once(&mut app, KeyCode::Tab);
        press_once(&mut app, KeyCode::Tab);
        assert_eq!(
            app.world().resource::<SleepAllocation>().focus(),
            Some(AllocationFocus::Tab(AllocationTab::Skills))
        );
        press_once(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world().resource::<SleepAllocation>().focus(),
            Some(AllocationFocus::SkillGraph)
        );
        assert_eq!(
            app.world().resource::<SleepAllocation>().selected_skill(),
            selected_before,
            "entering SkillGraph via MenuDown must not move Orbit selection on the same frame"
        );

        // Settle the one-frame SkillGraph focus latch, then confirm an idle frame
        // does not mark OrbitView changed.
        app.update();
        let orbit_entity = app
            .world_mut()
            .query_filtered::<Entity, With<AllocationOrbitView>>()
            .single(app.world())
            .expect("orbit view");
        let last_tick = app.world().read_change_tick();
        app.update();
        let now_tick = app.world().read_change_tick();
        let changed = app
            .world()
            .entity(orbit_entity)
            .get_change_ticks::<OrbitView>()
            .expect("orbit view ticks")
            .is_changed(last_tick, now_tick);
        assert!(!changed, "idle frame must not mark OrbitView changed");
    }

    fn exercise_joint_outcomes(
        app: &mut App,
        driver: &InputDriver,
        starting_attrs: &AttributeRanks,
        confirmed_skills: &crate::skills::SkillRanks,
        str_req: u8,
        concentration: ContentId,
    ) {
        let start_skill_pts =
            crate::skills::earned_skill_points(Level::new(8).expect("valid test level"))
                .saturating_sub(confirmed_skills.spent_points());
        assert!(start_skill_pts >= 1, "need at least 1 skill point");
        // Reset All trial: clears edits on both tabs while keeping confirmed ranks.
        open_staged_joint(
            app,
            SleepChoice::SleepAndSave,
            starting_attrs.clone(),
            3,
            confirmed_skills.clone(),
            8,
        );
        provide_orbit_layout(app);
        edit_both_tabs(app, driver);
        assert_joint_balances(app, 2, start_skill_pts - 1);
        driver.trigger_action(app, AllocationAction::Reset);
        {
            let draft = app
                .world()
                .resource::<SleepAllocation>()
                .draft()
                .expect("draft");
            assert_eq!(draft.proposed_ranks(), *starting_attrs);
            assert_eq!(draft.proposed_skills(), *confirmed_skills);
            assert!(!draft.has_changes());
        }
        assert_joint_balances(app, 3, start_skill_pts);

        // Partial confirmation trial: commits edits on both tabs and banks remainders.
        if driver.mode == InputMode::ReboundKeyboard {
            press_combo(app, KeyCode::ControlLeft, KeyCode::Tab);
        } else {
            click_control(app, AllocationControl::SelectTab(AllocationTab::Attributes));
        }
        edit_both_tabs(app, driver);
        driver.trigger_action(app, AllocationAction::Confirm);
        let expected_ranks = starting_attrs
            .clone()
            .with_rank(AttributeId::Strength, str_req + 1);
        let expected_skills = confirmed_skills.clone().with_rank(concentration, 1);
        assert_sleep_decision(
            app,
            SleepChoice::SleepAndSave,
            AllocationOutcome::Confirm,
            &expected_ranks,
            1,
            2,
        );
        {
            let validated = app
                .world()
                .resource::<SleepAllocation>()
                .last_decision()
                .expect("confirm decision")
                .allocation
                .as_ref()
                .expect("validated allocation");
            assert_eq!(validated.skills(), &expected_skills);
            assert_eq!(validated.spent_skill_points(), 1);
            assert_eq!(validated.remaining_skill_points(), start_skill_pts - 1);
        }

        // Spend Later trial: discards edits on both tabs and banks both full balances.
        return_to_sleep_menu(app);
        open_staged_joint(
            app,
            SleepChoice::Sleep,
            starting_attrs.clone(),
            3,
            confirmed_skills.clone(),
            8,
        );
        provide_orbit_layout(app);
        edit_both_tabs(app, driver);
        driver.trigger_action(app, AllocationAction::SpendLater);
        assert_sleep_decision(
            app,
            SleepChoice::Sleep,
            AllocationOutcome::SpendLater,
            starting_attrs,
            0,
            3,
        );
        {
            let validated = app
                .world()
                .resource::<SleepAllocation>()
                .last_decision()
                .expect("spend later decision")
                .allocation
                .as_ref()
                .expect("validated allocation");
            assert_eq!(validated.skills(), confirmed_skills);
            assert_eq!(validated.spent_skill_points(), 0);
            assert_eq!(validated.remaining_skill_points(), start_skill_pts);
        }

        // Cancel trial: returns to bed choices without committing either tab.
        return_to_sleep_menu(app);
        open_staged_joint(
            app,
            SleepChoice::SleepAndSave,
            starting_attrs.clone(),
            3,
            confirmed_skills.clone(),
            8,
        );
        provide_orbit_layout(app);
        edit_both_tabs(app, driver);
        if driver.mode == InputMode::ReboundKeyboard {
            press_once(app, KeyCode::Escape);
        } else {
            driver.trigger_action(app, AllocationAction::Cancel);
        }
        assert!(!app.world().resource::<SleepAllocation>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::SleepMenu
        );
        assert_eq!(choice_modal_display(app), Display::Flex);
        let cancel = app
            .world()
            .resource::<SleepAllocation>()
            .last_decision()
            .expect("cancel decision");
        assert_eq!(cancel.outcome, AllocationOutcome::Cancel);
        assert_eq!(cancel.allocation, None);
    }
}
