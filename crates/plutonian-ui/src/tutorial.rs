//! Lifecycle for contextual tutorial tips (#725).
//!
//! A requesting feature owns when its exercise is possible and calls
//! [`TutorialTips::request`] while that context holds. It calls
//! [`TutorialTips::withdraw`] when the player leaves an unfinished
//! exercise and [`TutorialTips::retire`] on success, failure, or any
//! other permanent end to the request. This module owns arbitration,
//! visibility suppression, and display timing only: a tip grants no
//! credit, takes no focus, pauses nothing, consumes no input, and is
//! never written to a checkpoint (see `docs/design/tutorials.md`).
//! Rendering the visible tip with the player's current bindings is the
//! presentation work that consumes [`TutorialTips::visible_tip`].

use super::{
    level_up::LevelBanner,
    settings::{SettingsMenu, TutorialsEnabled},
};
use bevy::prelude::*;
use plutonian_game::player_menu::PlayerMenu;
use plutonian_game::{
    GameState,
    combat::{CombatSystems, Dead},
    content::ContentId,
    controls::Control,
    dialogue::Dialogue,
    experience::ExperienceUpdates,
    interaction::InteractionSystems,
    player::Player,
    quest::{QuestId, QuestJournal},
    save::BedSaveSet,
};

/// Seconds a tip stays visible before it times out.
/// The timer runs only while the tip is the visible one.
pub const TIP_VISIBLE_SECONDS: f32 = 12.0;
/// Minimum unobscured seconds a visible tip stays on screen before yielding
/// to action completion, objective advancement, withdrawal, or a
/// higher-priority tip. Hard clears (disabled tutorials, loading, death,
/// hostility) still remove tips immediately.
pub(crate) const TIP_MIN_VISIBLE_SECONDS: f32 = 5.0;
/// Final seconds of a tip's visible time during which the panel fades out
/// smoothly before retiring without input.
pub(crate) const TIP_FADE_OUT_SECONDS: f32 = 0.6;
/// Seconds after a withdrawal before the same tip may be requested
/// again, so stepping out and straight back in at a zone boundary
/// does not flicker the panel or restart it in a loop.
pub(crate) const TIP_REARM_COOLDOWN_SECONDS: f32 = 2.0;

/// Ordering set for contextual tutorial tip arbitration and popup rendering in `Update`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TutorialSystems;

pub(crate) struct TutorialPlugin;

impl Plugin for TutorialPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TutorialTips>();
        if let Some(enabled) = app
            .world()
            .get_resource::<TutorialsEnabled>()
            .map(|pref| pref.0)
        {
            app.world_mut()
                .resource_mut::<TutorialTips>()
                .set_enabled(enabled);
        }
        app.add_systems(Startup, super::tutorial_popup::setup)
            .add_systems(
                Update,
                (
                    super::footing_tips::sync_footing_tips,
                    super::lantern_tips::sync_lantern_tip,
                )
                    .before(TutorialSystems)
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(BedSaveSet)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (tick, super::tutorial_popup::refresh)
                    .chain()
                    .in_set(TutorialSystems)
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(BedSaveSet),
            );
    }
}

/// Stable identity of one lesson's one exercise.
/// Repeated requests for the same ID deduplicate into a single tip
/// with a single display opportunity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TipId {
    lesson: ContentId,
    exercise: ContentId,
}

#[allow(
    dead_code,
    reason = "the lesson/exercise accessors have no live caller yet; they name the two halves of a tip identity for future renderers and tests"
)]
impl TipId {
    pub const fn new(lesson: ContentId, exercise: ContentId) -> Self {
        Self { lesson, exercise }
    }

    pub(crate) fn lesson(self) -> ContentId {
        self.lesson
    }

    pub(crate) fn exercise(self) -> ContentId {
        self.exercise
    }
}

/// Which current tip wins when several are eligible.
/// Recovery advice that makes the taught action possible outranks
/// the instruction it unblocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipPriority {
    Normal,
    Recovery,
}

impl TipPriority {
    fn rank(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::Recovery => 1,
        }
    }
}

/// The journal objective a tip belongs to, when it has one.
/// A bound tip whose objective is no longer the journal's current
/// objective for that quest retires silently; unbound tips are
/// generic and retire only through withdraw/retire/clear rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipObjective {
    pub quest: QuestId,
    pub objective: &'static str,
}

impl TipObjective {
    pub const fn new(quest: QuestId, objective: &'static str) -> Self {
        Self { quest, objective }
    }
}

/// One feature's request to show a tip.
/// `controls` are the actions being taught, in use order, resolved
/// against the player's current bindings only at display time;
/// an empty list is advice with no binding to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipRequest {
    pub id: TipId,
    pub priority: TipPriority,
    pub controls: &'static [Control],
    pub objective: Option<TipObjective>,
}

/// Per-request display state. `Active` timers run only while the
/// entry is the visible one; `Exhausted` stays retired for the
/// current visit; `Rearming` counts down after a withdrawal.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TipState {
    Active { remaining_seconds: f32 },
    Exhausted,
    Rearming { cooldown_seconds: f32 },
}

/// Deferred end requested while a visible tip is still inside
/// [`TIP_MIN_VISIBLE_SECONDS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingEnd {
    None,
    Retire,
    Withdraw,
}

#[derive(Clone, Debug)]
struct TipEntry {
    request: TipRequest,
    order: u64,
    state: TipState,
    elapsed_seconds: f32,
    pending_end: PendingEnd,
}

/// All live tip requests plus the one currently visible.
///
/// Transient presentation only: nothing here is checkpointed, and
/// availability is always re-derived by requesters from the current
/// journal, place, and player state after loading or resuming.
#[derive(Resource, Clone, Debug)]
pub struct TutorialTips {
    entries: Vec<TipEntry>,
    next_order: u64,
    visible: Option<TipId>,
    enabled: bool,
}

impl Default for TutorialTips {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            next_order: 0,
            visible: None,
            enabled: true,
        }
    }
}

/// Linear opacity for a visible tip based on its remaining display time.
/// Holds full opacity until the final [`TIP_FADE_OUT_SECONDS`], then fades to zero.
pub(crate) fn visible_opacity(remaining_seconds: f32) -> f32 {
    (remaining_seconds / TIP_FADE_OUT_SECONDS).clamp(0.0, 1.0)
}

impl TutorialTips {
    /// Whether contextual tutorial popups are currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether a request with `id` currently has any live, exhausted, or
    /// re-arming entry, without mutating change detection.
    pub fn has_entry(&self, id: TipId) -> bool {
        self.entries.iter().any(|entry| entry.request.id == id)
    }

    /// Whether a request with `id` currently has an exhausted (timed-out)
    /// entry, without mutating change detection.
    pub(crate) fn is_exhausted(&self, id: TipId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.request.id == id && matches!(entry.state, TipState::Exhausted))
    }

    /// Clear an exhausted (timed-out) entry so its owner can immediately
    /// request a fresh display opportunity. Does nothing if the entry is
    /// absent, active, or re-arming.
    pub(crate) fn rearm_exhausted(&mut self, id: TipId) -> bool {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.request.id == id && matches!(entry.state, TipState::Exhausted))
        else {
            return false;
        };
        self.entries.remove(index);
        true
    }

    /// Whether a request with `id` is currently active or exhausted and can
    /// be withdrawn into a re-arm cooldown without mutating change detection.
    pub(crate) fn can_withdraw(&self, id: TipId) -> bool {
        self.entries.iter().any(|entry| {
            entry.request.id == id
                && !matches!(entry.state, TipState::Rearming { .. })
                && entry.pending_end == PendingEnd::None
        })
    }

    /// Whether a request with `id` still has an entry that has not already
    /// begun a deferred retirement, without mutating change detection.
    pub(crate) fn can_retire(&self, id: TipId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.request.id == id && entry.pending_end != PendingEnd::Retire)
    }

    /// Whether a request with `id` is currently holding on screen before
    /// transitioning to re-arm cooldown, so re-entry can cancel the withdrawal.
    pub(crate) fn is_pending_withdraw(&self, id: TipId) -> bool {
        self.entries.iter().any(|entry| {
            entry.request.id == id
                && matches!(entry.state, TipState::Active { .. })
                && entry.pending_end == PendingEnd::Withdraw
        })
    }

    /// The visible tip together with its current fade-out opacity in `0.0..=1.0`.
    /// Opacity is derived directly from remaining display time so pausing while
    /// obscured freezes the fade at the exact point where reading stopped.
    pub fn visible_tip_view(&self) -> Option<(TipRequest, f32)> {
        let visible = self.visible?;
        self.entries.iter().find_map(|entry| {
            if entry.request.id != visible {
                return None;
            }
            match entry.state {
                TipState::Active { remaining_seconds } => {
                    Some((entry.request, visible_opacity(remaining_seconds)))
                }
                TipState::Exhausted | TipState::Rearming { .. } => None,
            }
        })
    }

    /// Drop every request, waiting tip, and timeout. Used on session
    /// replacement and death; requesters re-derive what is eligible
    /// from the restored state afterwards.
    pub(crate) fn clear_all(&mut self) {
        self.entries.clear();
        self.visible = None;
    }

    /// The tutorials preference. Turning it off clears all tips at
    /// once; turning it back on resurrects none of them, so only a
    /// fresh request for the exercise in front of the player shows.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.clear_all();
        }
    }
}

impl TutorialTips {
    /// The tip the presentation should show now, if any.
    /// Hidden while gameplay is obscured, even though the request
    /// (and its remaining reading time) is retained.
    #[allow(
        dead_code,
        reason = "visible_tip is the test-facing accessor; live rendering reads visible_tip_view"
    )]
    pub fn visible_tip(&self) -> Option<TipRequest> {
        self.visible_tip_view().map(|(request, _)| request)
    }

    /// Register or refresh a tip request. A duplicate request for a
    /// live tip updates its priority, controls, and objective binding
    /// without restarting its display timer. Re-requesting a tip whose
    /// withdrawal is still holding cancels that withdrawal and restores
    /// its remaining full window. Returns whether the request is live
    /// (it is not while tutorials are disabled, the tip has timed out
    /// this visit, is retiring, or is re-arming).
    pub fn request(&mut self, request: TipRequest) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.request.id == request.id)
        {
            if let TipState::Active { remaining_seconds } = &mut entry.state {
                if entry.pending_end == PendingEnd::Retire {
                    return false;
                }
                if entry.pending_end == PendingEnd::Withdraw {
                    entry.pending_end = PendingEnd::None;
                    *remaining_seconds = (TIP_VISIBLE_SECONDS - entry.elapsed_seconds).max(0.0);
                }
                entry.request = request;
                return true;
            }
            return false;
        }
        let order = self.next_order;
        self.next_order = self.next_order.wrapping_add(1);
        self.entries.push(TipEntry {
            request,
            order,
            state: TipState::Active {
                remaining_seconds: TIP_VISIBLE_SECONDS,
            },
            elapsed_seconds: 0.0,
            pending_end: PendingEnd::None,
        });
        true
    }

    /// The player left this tip's exercise context without finishing
    /// it. If the tip is currently visible and has not yet met
    /// [`TIP_MIN_VISIBLE_SECONDS`], it finishes that hold before
    /// entering its re-arm cooldown; otherwise it transitions at once.
    pub(crate) fn withdraw(&mut self, id: TipId) {
        let is_visible = self.visible == Some(id);
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.request.id == id) {
            if entry.pending_end == PendingEnd::Retire
                || matches!(entry.state, TipState::Rearming { .. })
            {
                return;
            }
            if is_visible && defer_entry_end(entry, PendingEnd::Withdraw) {
                return;
            }
            entry.state = TipState::Rearming {
                cooldown_seconds: TIP_REARM_COOLDOWN_SECONDS,
            };
            entry.pending_end = PendingEnd::None;
        }
        if is_visible {
            self.visible = None;
        }
    }

    /// The request is permanently over: success, failure, or the
    /// objective moved on. If the tip is currently visible and has not
    /// yet met [`TIP_MIN_VISIBLE_SECONDS`], it stays on screen until
    /// that hold finishes before clearing; otherwise it clears at once.
    pub(crate) fn retire(&mut self, id: TipId) {
        if self.visible == Some(id)
            && let Some(entry) = self.entries.iter_mut().find(|entry| entry.request.id == id)
            && defer_entry_end(entry, PendingEnd::Retire)
        {
            return;
        }
        self.retire_immediately(id);
    }

    /// Remove a tip immediately without waiting for
    /// [`TIP_MIN_VISIBLE_SECONDS`], for hard interrupts such as outpost
    /// hostility or test teardown.
    pub fn retire_immediately(&mut self, id: TipId) {
        if self.visible == Some(id) {
            self.visible = None;
        }
        self.entries.retain(|entry| entry.request.id != id);
    }
}

/// If `entry` is active and still inside [`TIP_MIN_VISIBLE_SECONDS`],
/// mark its deferred end and clamp remaining time to at least
/// [`TIP_FADE_OUT_SECONDS`] so the popup never snaps down from full
/// opacity during the final sliver of the hold.
fn defer_entry_end(entry: &mut TipEntry, end: PendingEnd) -> bool {
    let hold_left = TIP_MIN_VISIBLE_SECONDS - entry.elapsed_seconds;
    if hold_left <= 0.0 {
        return false;
    }
    let TipState::Active { remaining_seconds } = &mut entry.state else {
        return false;
    };
    entry.pending_end = end;
    let fade_remaining = hold_left.max(TIP_FADE_OUT_SECONDS);
    *remaining_seconds = (*remaining_seconds).min(fade_remaining);
    true
}

/// The eligible tip to show: any active tip that has already started
/// showing and is still inside [`TIP_MIN_VISIBLE_SECONDS`] stays put
/// (even across an obscuring pause where `current` was cleared);
/// otherwise highest priority wins, then the tip already showing (so
/// equal-priority tips do not swap and flicker), then the earliest request.
fn choose_visible(entries: &[TipEntry], current: Option<TipId>) -> Option<TipId> {
    if let Some(holding) = entries.iter().find(|entry| {
        matches!(entry.state, TipState::Active { .. })
            && entry.elapsed_seconds > 0.0
            && entry.elapsed_seconds < TIP_MIN_VISIBLE_SECONDS
    }) {
        return Some(holding.request.id);
    }
    let mut best: Option<&TipEntry> = None;
    for entry in entries {
        if !matches!(entry.state, TipState::Active { .. }) {
            continue;
        }
        let wins = match best {
            None => true,
            Some(best) => {
                entry
                    .request
                    .priority
                    .rank()
                    .cmp(&best.request.priority.rank())
                    == std::cmp::Ordering::Greater
                    || entry.request.priority == best.request.priority
                        && (Some(entry.request.id) == current
                            || Some(entry.request.id) != current
                                && Some(best.request.id) != current
                                && entry.order < best.order)
            }
        };
        if wins {
            best = Some(entry);
        }
    }
    best.map(|entry| entry.request.id)
}

fn tick(
    time: Res<Time>,
    state: Res<State<GameState>>,
    menu: Option<Res<PlayerMenu>>,
    dialogue: Option<Res<Dialogue>>,
    settings: Option<Res<SettingsMenu>>,
    journal: Option<Res<QuestJournal>>,
    dead_player: Query<(), (With<Player>, With<Dead>)>,
    level_banners: Query<(), With<LevelBanner>>,
    mut tips: ResMut<TutorialTips>,
) {
    // Disabled tutorials, session replacement (Loading), and death
    // clear everything rather than merely hiding it.
    let clearing =
        !tips.enabled || *state.get() == GameState::Loading || dead_player.iter().next().is_some();
    if clearing {
        if !tips.entries.is_empty() || tips.visible.is_some() {
            tips.clear_all();
        }
        return;
    }
    // A tip bound to a journal objective retires once that objective is
    // no longer current; a currently visible tip inside its minimum hold
    // finishes that hold before disappearing.
    if let Some(journal) = journal.as_deref() {
        prune_stale_objectives(&mut tips, journal);
    }
    // Obscured gameplay hides the panel and pauses every timer;
    // requests keep their remaining reading opportunity.
    // Wait for any active level-up celebration to finish too so
    // the banner and contextual tip never compete for attention.
    let obscured = *state.get() != GameState::Playing
        || menu.as_deref().is_some_and(PlayerMenu::is_open)
        || dialogue.as_deref().is_some_and(Dialogue::is_open)
        || settings.as_deref().is_some_and(SettingsMenu::is_open)
        || level_banners.iter().next().is_some();
    if obscured {
        if tips.visible.is_some() {
            tips.visible = None;
        }
        return;
    }
    if tips.entries.is_empty() {
        return;
    }
    let delta = time.delta_secs();
    // Re-arm cooldowns count down only in unobscured play.
    let mut rearming_expired = false;
    for entry in &mut tips.entries {
        if let TipState::Rearming { cooldown_seconds } = &mut entry.state {
            *cooldown_seconds -= delta;
            rearming_expired |= *cooldown_seconds <= 0.0;
        }
    }
    if rearming_expired {
        tips.entries
            .retain(|entry| !matches!(entry.state, TipState::Rearming { cooldown_seconds } if cooldown_seconds <= 0.0));
    }
    // Only the visible tip's timer runs.
    let mut retire_visible = false;
    if let Some(visible) = tips.visible
        && let Some(entry) = tips
            .entries
            .iter_mut()
            .find(|entry| entry.request.id == visible)
        && let TipState::Active { remaining_seconds } = &mut entry.state
    {
        entry.elapsed_seconds += delta;
        *remaining_seconds -= delta;
        if *remaining_seconds <= 0.0 {
            match entry.pending_end {
                PendingEnd::Retire => retire_visible = true,
                PendingEnd::Withdraw => {
                    entry.state = TipState::Rearming {
                        cooldown_seconds: TIP_REARM_COOLDOWN_SECONDS,
                    };
                    entry.pending_end = PendingEnd::None;
                }
                PendingEnd::None => entry.state = TipState::Exhausted,
            }
        }
    }
    if retire_visible && let Some(visible) = tips.visible.take() {
        tips.entries.retain(|entry| entry.request.id != visible);
    }
    let next = choose_visible(&tips.entries, tips.visible);
    if tips.visible != next {
        tips.visible = next;
    }
}

/// Retire entries whose bound journal objective is no longer current,
/// letting the currently visible tip finish [`TIP_MIN_VISIBLE_SECONDS`].
fn prune_stale_objectives(tips: &mut TutorialTips, journal: &QuestJournal) {
    let visible = tips.visible;
    let mut changed = false;
    for entry in &mut tips.entries {
        let is_stale = entry.request.objective.is_some_and(|binding| {
            journal.current_objective(binding.quest) != Some(binding.objective)
        });
        if !is_stale {
            continue;
        }
        if Some(entry.request.id) == visible {
            if entry.pending_end != PendingEnd::Retire {
                let _ = defer_entry_end(entry, PendingEnd::Retire);
                changed = true;
            }
        } else {
            changed = true;
        }
    }
    if !changed {
        return;
    }
    tips.entries.retain(|entry| {
        let is_stale = entry.request.objective.is_some_and(|binding| {
            journal.current_objective(binding.quest) != Some(binding.objective)
        });
        !is_stale || (Some(entry.request.id) == visible && entry.pending_end == PendingEnd::Retire)
    });
    if tips
        .visible
        .is_some_and(|id| !tips.entries.iter().any(|entry| entry.request.id == id))
    {
        tips.visible = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::{
        combat::Dead,
        controls::Control,
        dialogue::Dialogue,
        player::Player,
        player_menu::{MenuTab, PlayerMenu},
        quest::{QuestAction, test_journal},
        test_app::{base_app, finish_app},
    };
    use std::time::Duration;

    const STEP_MS: u64 = 20;
    const LESSON: ContentId = ContentId::new("move_drill");
    const MOVEMENT: TipId = TipId::new(LESSON, ContentId::new("sprint_jump"));
    const RECOVERY: TipId = TipId::new(LESSON, ContentId::new("stamina_recovery"));
    const DODGE: TipId = TipId::new(LESSON, ContentId::new("dodge"));

    fn movement_tip() -> TipRequest {
        TipRequest {
            id: MOVEMENT,
            priority: TipPriority::Normal,
            controls: &[Control::Sprint, Control::Jump],
            objective: None,
        }
    }

    fn recovery_tip() -> TipRequest {
        TipRequest {
            id: RECOVERY,
            priority: TipPriority::Recovery,
            controls: &[Control::Forward],
            objective: None,
        }
    }

    fn dodge_tip() -> TipRequest {
        TipRequest {
            id: DODGE,
            priority: TipPriority::Normal,
            controls: &[Control::Dodge],
            objective: None,
        }
    }

    fn tip_app() -> App {
        let mut app = base_app(Duration::from_millis(STEP_MS));
        app.init_resource::<PlayerMenu>()
            .init_resource::<Dialogue>()
            .add_plugins(TutorialPlugin);
        finish_app(&mut app, 0);
        app
    }

    fn ticks(milliseconds: u64) -> usize {
        let tick_count = milliseconds.div_ceil(STEP_MS);
        usize::try_from(tick_count).expect("tick count fits in usize")
    }

    fn advance(app: &mut App, milliseconds: u64) {
        for _ in 0..ticks(milliseconds) {
            app.update();
        }
    }

    fn milliseconds(seconds: f32) -> u64 {
        use az::CheckedAs;
        (f64::from(seconds) * 1000.0)
            .ceil()
            .checked_as::<u64>()
            .expect("test duration fits in u64 milliseconds")
    }

    fn advance_seconds(app: &mut App, seconds: f32) {
        advance(app, milliseconds(seconds));
    }

    fn request(app: &mut App, tip: TipRequest) -> bool {
        app.world_mut().resource_mut::<TutorialTips>().request(tip)
    }

    fn visible_id(app: &mut App) -> Option<TipId> {
        app.world()
            .resource::<TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id)
    }

    #[test]
    fn request_shows_one_tip_and_duplicates_do_not_restart_the_timer() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        // Half the display time passes, then the owner re-requests
        // every frame (as a per-tick condition check would). The
        // duplicates must not buy a fresh display opportunity.
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS / 2.0);
        for _ in 0..ticks(milliseconds(TIP_VISIBLE_SECONDS / 2.0)) {
            assert!(request(&mut app, movement_tip()));
            app.update();
        }
        // One frame at each end does not decrement, so allow a small
        // margin past the nominal duration before asserting.
        advance_seconds(&mut app, 0.1);
        assert_eq!(
            visible_id(&mut app),
            None,
            "total visible time reached the timeout despite duplicate requests"
        );
    }

    #[test]
    fn timeout_stays_retired_this_visit_and_reentry_rearms_after_cooldown() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        app.update();
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS + 1.0);
        assert_eq!(visible_id(&mut app), None, "tip timed out without input");

        // Still standing in the exercise: requesting again does not
        // nag in a loop.
        assert!(!request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), None);

        // Leaving and immediately returning is inside the re-arm
        // cooldown, so the boundary does not flicker it back.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .withdraw(MOVEMENT);
        assert!(!request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), None);

        // After the cooldown, re-entry shows a fresh full opportunity.
        advance_seconds(&mut app, TIP_REARM_COOLDOWN_SECONDS + 0.5);
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS / 2.0);
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
    }

    #[test]
    fn dialogue_pauses_the_timer_without_consuming_the_opportunity() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        app.update();
        // One second of reading time remains.
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 1.0);
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("A conversation.");
        app.update();
        assert_eq!(visible_id(&mut app), None, "hidden while dialogue is open");
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS * 3.0);
        assert_eq!(visible_id(&mut app), None);

        // Closing the dialogue resumes the same tip with the time it
        // had left: neither expired during the conversation nor reset.
        *app.world_mut().resource_mut::<Dialogue>() = Dialogue::default();
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, 0.5);
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, 1.0);
        assert_eq!(
            visible_id(&mut app),
            None,
            "only the pre-dialogue remainder ran after resuming"
        );
    }

    #[test]
    fn menu_and_pause_suppress_without_expiring() {
        let mut app = tip_app();
        app.world_mut().spawn(Player::default());
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Quest);
        app.update();
        assert_eq!(visible_id(&mut app), None, "hidden while the menu is open");
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS + 1.0);
        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(MOVEMENT),
            "resumes after the menu"
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.update();
        assert_eq!(visible_id(&mut app), None, "hidden while paused");
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(MOVEMENT),
            "resumes after unpausing"
        );
    }

    #[test]
    fn recovery_help_preempts_and_the_movement_tip_resumes_with_its_remainder() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        app.update();
        // Two seconds of the movement tip remain when stamina runs out.
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 2.0);

        assert!(request(&mut app, recovery_tip()));
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(RECOVERY),
            "recovery advice that unblocks the move wins once the hold has elapsed"
        );

        // Stamina recovers immediately: recovery holds for its minimum
        // visible window before yielding back to the still-current
        // movement tip, which resumes with its pre-recovery remainder.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire(RECOVERY);
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(RECOVERY),
            "retired recovery tip stays on screen during its minimum hold"
        );
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, 1.0);
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, 1.5);
        assert_eq!(
            visible_id(&mut app),
            None,
            "the movement tip kept only its pre-recovery remainder"
        );
    }

    #[test]
    fn visible_tip_holds_against_preemption_retirement_and_withdrawal_until_min_time() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        // A higher-priority tip waits until the visible tip finishes its
        // minimum display window, including across an obscuring menu pause.
        advance_seconds(&mut app, 0.5);
        assert!(request(&mut app, recovery_tip()));
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(MOVEMENT),
            "higher-priority tip must not cut off a freshly shown tip"
        );
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Quest);
        app.update();
        assert_eq!(visible_id(&mut app), None, "hidden while menu is open");
        *app.world_mut().resource_mut::<PlayerMenu>() = PlayerMenu::default();
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(MOVEMENT),
            "minimum hold survives an obscuring menu pause"
        );
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS - 0.3);
        assert_eq!(
            visible_id(&mut app),
            Some(RECOVERY),
            "higher-priority tip takes over once the minimum hold ends"
        );

        // Withdrawing inside the minimum hold keeps the tip up, and
        // re-requesting before the hold finishes cancels the withdrawal.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .withdraw(RECOVERY);
        app.update();
        assert_eq!(visible_id(&mut app), Some(RECOVERY));
        assert!(request(&mut app, recovery_tip()));
        advance_seconds(
            &mut app,
            TIP_MIN_VISIBLE_SECONDS - TIP_FADE_OUT_SECONDS * 0.5,
        );
        assert_eq!(
            visible_id(&mut app),
            Some(RECOVERY),
            "re-entering before the hold finished keeps the tip visible"
        );

        // Retiring inside the final fade-out sliver of the hold keeps full
        // opacity and fades smoothly over TIP_FADE_OUT_SECONDS instead of snapping.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire(RECOVERY);
        let (_, opacity_at_retire) = app
            .world()
            .resource::<TutorialTips>()
            .visible_tip_view()
            .expect("still visible right after late retire");
        assert!(
            (opacity_at_retire - 1.0).abs() < f32::EPSILON,
            "late retire must not snap opacity down, got {opacity_at_retire}"
        );
        advance_seconds(&mut app, TIP_FADE_OUT_SECONDS + 0.1);
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        // Immediate retirement still bypasses the hold for hard interrupts.
        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire_immediately(MOVEMENT);
        app.update();
        assert_eq!(visible_id(&mut app), None);
    }

    #[test]
    fn waiting_tip_keeps_its_full_opportunity_behind_competing_help() {
        let mut app = tip_app();
        // Both requests arrive before either shows: the movement tip
        // would be blocked by the empty stamina pool, so recovery
        // wins and the movement tip waits untouched.
        assert!(request(&mut app, movement_tip()));
        assert!(request(&mut app, recovery_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(RECOVERY));
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 2.0);
        assert_eq!(visible_id(&mut app), Some(RECOVERY));

        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire(RECOVERY);
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, TIP_VISIBLE_SECONDS - 1.0);
        assert_eq!(
            visible_id(&mut app),
            Some(MOVEMENT),
            "the waiting tip still has nearly its whole opportunity"
        );
    }

    #[test]
    fn success_retirement_shows_the_next_tip_and_clears_the_first() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        assert!(request(&mut app, dodge_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        app.world_mut()
            .resource_mut::<TutorialTips>()
            .retire(MOVEMENT);
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(MOVEMENT),
            "first tip stays visible through its minimum hold after retirement"
        );
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        assert_eq!(visible_id(&mut app), Some(DODGE));

        app.world_mut().resource_mut::<TutorialTips>().retire(DODGE);
        app.update();
        assert_eq!(
            visible_id(&mut app),
            Some(DODGE),
            "next tip also keeps its minimum hold before clearing"
        );
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        assert_eq!(visible_id(&mut app), None);
    }

    #[test]
    fn disabling_clears_everything_and_reenabling_reshows_no_backlog() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        assert!(request(&mut app, dodge_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(false);
        app.update();
        assert_eq!(visible_id(&mut app), None);
        assert!(!request(&mut app, movement_tip()), "no new tips while off");
        app.update();
        assert_eq!(visible_id(&mut app), None);

        app.world_mut()
            .resource_mut::<TutorialTips>()
            .set_enabled(true);
        app.update();
        assert_eq!(
            visible_id(&mut app),
            None,
            "re-enabling does not resurrect tips for finished contexts"
        );
        // Only a fresh request for the current exercise shows.
        assert!(request(&mut app, dodge_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(DODGE));
    }

    #[test]
    fn death_clears_requests_instead_of_pausing_them() {
        let mut app = tip_app();
        let player = app.world_mut().spawn(Player::default()).id();
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_eq!(visible_id(&mut app), None);

        // A merely-hidden tip would resume here; a cleared one does not.
        app.world_mut().entity_mut(player).remove::<Dead>();
        app.update();
        assert_eq!(visible_id(&mut app), None, "death cleared the request");

        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
    }

    #[test]
    fn loading_clears_the_session_and_tips_rederive_afterwards() {
        let mut app = tip_app();
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        app.update();
        app.update();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(
            visible_id(&mut app),
            None,
            "session replacement cleared the old session's tips"
        );

        // The requester re-derives eligibility from the restored
        // context and asks again.
        assert!(request(&mut app, movement_tip()));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
    }

    #[test]
    fn journal_objective_binding_retires_the_tip_when_the_objective_moves_on() {
        let mut app = tip_app();
        app.insert_resource(test_journal());
        let mut bound = movement_tip();
        bound.objective = Some(TipObjective::new(QuestId::new("last_light"), "meet_nemi"));
        assert!(request(&mut app, bound));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        // The journal advances (success): the tip bound to the old
        // objective holds for its minimum visible window before retiring.
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .record_declared_fact(
                &plutonian_game::quest::test_facts(),
                plutonian_game::quest::TALKED_TO_NEMI,
            )
            .expect("shipped fact");
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        assert_eq!(visible_id(&mut app), None);

        // A tip bound to the new current objective shows, and a
        // journal restored at a later objective (as after loading a
        // checkpoint past this step) holds then clears it in turn.
        let mut next = movement_tip();
        next.objective = Some(TipObjective::new(
            QuestId::new("last_light"),
            "recover_core",
        ));
        assert!(request(&mut app, next));
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));

        let mut later = test_journal();
        later
            .record_declared_fact(
                &plutonian_game::quest::test_facts(),
                plutonian_game::quest::TALKED_TO_NEMI,
            )
            .expect("shipped fact");
        later.record(QuestAction::RecoveredCore);
        let restored = plutonian_game::quest::restore_test_journal(&later.snapshot());
        assert_eq!(
            restored.current_objective(QuestId::new("last_light")),
            Some("return_core")
        );
        app.insert_resource(restored);
        app.update();
        assert_eq!(visible_id(&mut app), Some(MOVEMENT));
        advance_seconds(&mut app, TIP_MIN_VISIBLE_SECONDS + 0.1);
        assert_eq!(
            visible_id(&mut app),
            None,
            "stale bound tip clears once its minimum hold finishes"
        );
    }
}
