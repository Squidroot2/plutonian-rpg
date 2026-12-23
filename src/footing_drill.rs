//! Orren's *Find Your Footing* drill: crediting actual movement (#732),
//! Orren's offer and final report dialogue, and the contextual tutorial
//! tips for the current exercise (#733).
//!
//! The journal actions already exist (#731) and the fissure crossings are
//! authored and verified (#730); this module records an action only when
//! the matching exercise succeeds with real movement:
//!
//! - grounded travel at the taught gait inside the named practice zones
//!   around the beacon and the dummy, covering short actual travel so a
//!   stationary toggle or pushing against a wall earns nothing while a
//!   player already moving, or one who retries locally, still credits;
//! - one dodge hop that starts beside the dummy and covers real travel;
//! - a jump launched from the marked takeoff zone whose first landing is
//!   on the intended opposite bank, with the takeoff gait remembered so
//!   releasing sprint in flight still counts for the wide crossing while
//!   sprint first pressed in the air never does.
//!
//! The tracker is pure per-tick logic over the facts fixed movement
//! publishes after each step; the ECS system below feeds it those facts
//! in `FixedUpdate` after `player::movement` and records the returned
//! action in `QuestJournal`. Unfinished attempts are dropped on a miss,
//! on leaving the campaign Surface, on guard hostility, on death, on a
//! transfer, and on a load; completed objectives are journal facts and
//! are never touched here, so walking out and retrying loses nothing.

use crate::{
    GameState,
    attributes::MovementCosts,
    combat::{CombatSystems, Dead},
    content::ContentId,
    controls::Control,
    dialogue::{Dialogue, DialogueContextMut, DialogueContextRef, DialogueRegistry, ReplyId},
    experience::ExperienceUpdates,
    guard::OutpostSecurity,
    interaction::InteractionSystems,
    player::{Dodge, PLAYER_GROUND_OFFSET, Pace, Player, Stamina},
    quest::{FIND_YOUR_FOOTING, QuestAction, QuestJournal},
    save::BedSaveSet,
    ui::tutorial::{TipId, TipObjective, TipPriority, TipRequest, TutorialSystems, TutorialTips},
    world::{
        Area, WorldLayout,
        training_ground::{
            BEACON_PRACTICE_ZONE, DUMMY_PRACTICE_ZONE, FissureCrossing, NARROW_CROSSING,
            SurfaceRect, TRAINING_GROUND_ZONE, WIDE_CROSSING, is_below_shelf_rim,
        },
    },
};
use bevy::prelude::*;

/// Grounded travel at the taught gait inside a practice zone that credits
/// its exercise. Long enough that a blocked push or a stray step onto the
/// zone edge cannot credit, short enough that arriving in the wrong gait
/// and retrying locally a few strides later still does.
const MIN_GROUNDED_TRAVEL_M: f32 = 0.5;
/// Horizontal travel a dodge hop must cover from launch to landing to
/// count as a successful dodge beside the dummy.
const MIN_DODGE_TRAVEL_M: f32 = 0.3;
/// Largest travel between two movement ticks that still counts as one
/// continuous stride. Anything larger is a teleport (respawn, fall
/// recovery, transfer, or load) and drops every unfinished attempt.
const MAX_CONTINUOUS_TICK_TRAVEL_M: f32 = 2.0;

/// The drill's movement actions in journal order. The report itself is
/// dialogue, not movement, and stays with the dialogue system (#733).
const FOOTING_MOVEMENT_ACTIONS: [QuestAction; 6] = [
    QuestAction::RanToBeacon,
    QuestAction::SprintedToDummy,
    QuestAction::DodgedBesideDummy,
    QuestAction::ReachedTrainingGround,
    QuestAction::JumpedNarrowFissure,
    QuestAction::SprintJumpedWideFissure,
];

/// Orren's dialogue profile ID in `data/dialogue/catalog.dialogue.ron`.
pub(crate) const PROFILE: &str = "orren";
/// Explicit acceptance of the drill. Reading lore or leaving the
/// conversation never selects this topic, so neither starts the quest.
pub(crate) const ACCEPT_TOPIC: &str = "accept_footing_drill";
/// The final report, offered only once the journal expects it.
pub(crate) const REPORT_TOPIC: &str = "report_footing_drill";

pub(crate) const DRILL_ACCEPTED: ReplyId = ReplyId("footing_drill_accepted");
pub(crate) const DRILL_REPORTED: ReplyId = ReplyId("footing_drill_reported");

/// Register Orren's offer and report topics. Availability reads the
/// journal's own gates — `can_start` already refuses a dead Orren and a
/// hostile watch — alongside the directly sampled guard alarm, so a
/// hostile watch suppresses both topics on the alarm itself. The reply
/// handlers rely on that availability recheck in `handle_topics`, like
/// the other quest accept/report handlers: an unavailable topic is
/// hidden, and a stale choice naming it is rejected before invoking.
pub(crate) fn register_topics(handlers: &mut DialogueRegistry) {
    handlers.register(
        PROFILE,
        ACCEPT_TOPIC,
        can_accept_drill,
        &[DRILL_ACCEPTED],
        accept_drill,
    );
    handlers.register(
        PROFILE,
        REPORT_TOPIC,
        can_report_drill,
        &[DRILL_REPORTED],
        report_drill,
    );
}

/// The one acceptance gate for the drill, shared by Orren's own offer
/// and Nemi's out-of-practice choice so the two paths cannot diverge:
/// the watch must not be hostile and the journal must still be able to
/// start the quest (which also refuses a dead Orren).
pub(crate) fn can_accept_drill(context: &DialogueContextRef<'_>) -> bool {
    !context.guards_hostile
        && context
            .journal
            .can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting)
}

fn can_report_drill(context: &DialogueContextRef<'_>) -> bool {
    !context.guards_hostile
        && context
            .journal
            .expects(QuestAction::ReportedFindYourFooting)
}

fn accept_drill(context: &mut DialogueContextMut<'_>) -> ReplyId {
    context.journal.record(QuestAction::AcceptedFindYourFooting);
    DRILL_ACCEPTED
}

fn report_drill(context: &mut DialogueContextMut<'_>) -> ReplyId {
    context.journal.record(QuestAction::ReportedFindYourFooting);
    DRILL_REPORTED
}

/// Objective IDs in `data/quests/catalog.quest.ron` for the steps that
/// teach a movement action. Reaching the training ground and reporting
/// teach nothing new, so neither carries a tip.
const RUN_OBJECTIVE: &str = "run_to_beacon";
const SPRINT_OBJECTIVE: &str = "sprint_to_dummy";
const DODGE_OBJECTIVE: &str = "dodge_beside_dummy";
const NARROW_OBJECTIVE: &str = "jump_narrow_end";
const WIDE_OBJECTIVE: &str = "sprint_jump_wide_end";

const TIP_LESSON: ContentId = ContentId::new(FIND_YOUR_FOOTING);
/// Toggling run for the beacon run.
pub(crate) const RUN_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("toggle_run"));
/// Holding sprint for the dummy sprint.
pub(crate) const SPRINT_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("sprint"));
/// A dodge beside the dummy.
pub(crate) const DODGE_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("dodge"));
/// A plain jump for the narrow crossing.
pub(crate) const JUMP_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("jump"));
/// Sprinting before takeoff for the wide crossing.
pub(crate) const SPRINT_JUMP_TIP_ID: TipId = TipId::new(TIP_LESSON, ContentId::new("sprint_jump"));
/// Walking until stamina recovers, offered while the pool cannot fund
/// the current exercise. Bound to the current objective like the
/// movement tip it unblocks, so it retires with that step.
pub(crate) const RECOVERY_TIP_ID: TipId =
    TipId::new(TIP_LESSON, ContentId::new("stamina_recovery"));

const ALL_TIP_IDS: [TipId; 6] = [
    RUN_TIP_ID,
    SPRINT_TIP_ID,
    DODGE_TIP_ID,
    JUMP_TIP_ID,
    SPRINT_JUMP_TIP_ID,
    RECOVERY_TIP_ID,
];

/// One exercise's movement tip: its journal objective, the practice or
/// takeoff zone that re-arms the tip on entry after a timeout, and the
/// controls the popup names in use order. Initial display is Surface-wide
/// so the player sees the control hint before reaching the credit zone
/// rather than after.
#[derive(Clone, Copy)]
struct MovementTip {
    id: TipId,
    objective: &'static str,
    rearm_zone: SurfaceRect,
    controls: &'static [Control],
}

const RUN_TIP: MovementTip = MovementTip {
    id: RUN_TIP_ID,
    objective: RUN_OBJECTIVE,
    rearm_zone: BEACON_PRACTICE_ZONE,
    controls: &[Control::ToggleRun],
};
const SPRINT_TIP: MovementTip = MovementTip {
    id: SPRINT_TIP_ID,
    objective: SPRINT_OBJECTIVE,
    rearm_zone: DUMMY_PRACTICE_ZONE,
    controls: &[Control::Sprint],
};
const DODGE_TIP: MovementTip = MovementTip {
    id: DODGE_TIP_ID,
    objective: DODGE_OBJECTIVE,
    rearm_zone: DUMMY_PRACTICE_ZONE,
    controls: &[Control::Dodge],
};
const JUMP_TIP: MovementTip = MovementTip {
    id: JUMP_TIP_ID,
    objective: NARROW_OBJECTIVE,
    rearm_zone: NARROW_CROSSING.takeoff,
    controls: &[Control::Jump],
};
const SPRINT_JUMP_TIP: MovementTip = MovementTip {
    id: SPRINT_JUMP_TIP_ID,
    objective: WIDE_OBJECTIVE,
    rearm_zone: WIDE_CROSSING.takeoff,
    controls: &[Control::Sprint, Control::Jump],
};

fn movement_tip(objective: &str) -> Option<MovementTip> {
    match objective {
        RUN_OBJECTIVE => Some(RUN_TIP),
        SPRINT_OBJECTIVE => Some(SPRINT_TIP),
        DODGE_OBJECTIVE => Some(DODGE_TIP),
        NARROW_OBJECTIVE => Some(JUMP_TIP),
        WIDE_OBJECTIVE => Some(SPRINT_JUMP_TIP),
        _ => None,
    }
}

impl MovementTip {
    fn request(self) -> TipRequest {
        TipRequest {
            id: self.id,
            priority: TipPriority::Normal,
            controls: self.controls,
            objective: Some(TipObjective::new(FIND_YOUR_FOOTING, self.objective)),
        }
    }
}

/// Whether the pool cannot fund the current exercise under the current
/// movement rules: sprinting needs a non-empty pool, a dodge or jump
/// needs its stamina cost. Run toggles cost nothing, so the beacon run
/// never offers recovery help.
fn stamina_blocks(
    objective: &str,
    stamina: Option<&Stamina>,
    costs: Option<&MovementCosts>,
) -> bool {
    let Some(stamina) = stamina else {
        return false;
    };
    match objective {
        SPRINT_OBJECTIVE => stamina.is_empty(),
        DODGE_OBJECTIVE => costs.is_some_and(|costs| !stamina.can_spend(costs.dodge)),
        NARROW_OBJECTIVE => costs.is_some_and(|costs| !stamina.can_spend(costs.jump)),
        WIDE_OBJECTIVE => {
            stamina.is_empty() || costs.is_some_and(|costs| !stamina.can_spend(costs.jump))
        }
        _ => false,
    }
}

/// One fixed movement tick's facts about the player, as the credit rules
/// see them after collision has settled for the tick.
#[derive(Clone, Copy)]
struct FootingSample {
    position: Vec3,
    grounded: bool,
    pace: Pace,
    dodge_active: bool,
    velocity: Vec3,
    /// The player is on the campaign Surface, alive, and the guards are
    /// friendly. The shared alarm is read directly as well as through
    /// the journal mirror, so an attempt drops on the alarm itself
    /// rather than only once the mirror has settled.
    context_active: bool,
}

#[derive(Clone, Copy)]
struct JumpAttempt {
    action: QuestAction,
    takeoff_pace: Pace,
}

/// Transient drill attempts for the single player. Nothing here persists:
/// the journal owns credited steps, and a load rebuilds this tracker
/// empty, so a partial jump can never become checkpoint progress.
#[derive(Resource, Default)]
pub(crate) struct FootingDrillTracker {
    last_position: Option<Vec3>,
    was_grounded: bool,
    expected: Option<QuestAction>,
    grounded_travel_m: f32,
    jump_attempt: Option<JumpAttempt>,
    dodge_start: Option<Vec3>,
}

impl FootingDrillTracker {
    fn reset_attempts(&mut self) {
        self.grounded_travel_m = 0.0;
        self.jump_attempt = None;
        self.dodge_start = None;
    }

    fn remember(&mut self, sample: FootingSample) {
        self.last_position = Some(sample.position);
        self.was_grounded = sample.grounded;
    }

    /// Advance one movement tick. `expected` is the journal's current
    /// drill action this tick, if any; the returned action, when present,
    /// is the exercise this tick completed and is ready to record.
    fn tick(
        &mut self,
        sample: FootingSample,
        expected: Option<QuestAction>,
    ) -> Option<QuestAction> {
        if !sample.context_active || expected != self.expected {
            self.reset_attempts();
            self.expected = expected;
            if !sample.context_active {
                self.remember(sample);
                return None;
            }
        }
        let discontinuous = self.last_position.is_some_and(|last| {
            sample.position.xz().distance(last.xz()) > MAX_CONTINUOUS_TICK_TRAVEL_M
        });
        if discontinuous {
            self.reset_attempts();
        }
        let launched = self.was_grounded && !sample.grounded;
        if launched && sample.dodge_active {
            self.begin_dodge(expected);
        } else if launched && sample.velocity.y > 0.0 {
            self.begin_jump(sample, expected);
        }
        let landed = !self.was_grounded && sample.grounded && self.last_position.is_some();
        let credit = if landed {
            self.resolve_landing(sample)
        } else {
            None
        };
        let step_m = self
            .last_position
            .map_or(0.0, |last| sample.position.xz().distance(last.xz()));
        self.remember(sample);
        if credit.is_some() {
            return credit;
        }
        if discontinuous {
            self.grounded_travel_m = 0.0;
            return None;
        }
        self.accumulate_grounded_travel(sample, expected, step_m)
    }

    fn begin_dodge(&mut self, expected: Option<QuestAction>) {
        self.jump_attempt = None;
        if expected == Some(QuestAction::DodgedBesideDummy)
            && let Some(start) = self.last_position
            && DUMMY_PRACTICE_ZONE.contains_xz(start.xz())
        {
            self.dodge_start = Some(start);
        }
    }

    fn begin_jump(&mut self, sample: FootingSample, expected: Option<QuestAction>) {
        self.dodge_start = None;
        let Some(action) = expected else {
            return;
        };
        let crossing = match action {
            QuestAction::JumpedNarrowFissure => NARROW_CROSSING,
            QuestAction::SprintJumpedWideFissure => WIDE_CROSSING,
            _ => return,
        };
        let Some(takeoff) = self.last_position else {
            return;
        };
        // The takeoff point is the last grounded position, before the
        // launch tick's own travel carried the player past the lip.
        if crossing.takeoff.contains_xz(takeoff.xz())
            && sample.velocity.x * crossing.travel_dir_x > 0.0
        {
            self.jump_attempt = Some(JumpAttempt {
                action,
                takeoff_pace: sample.pace,
            });
        }
    }

    /// Resolve the first grounded tick after any airborne tick: a tracked
    /// attempt either credits here or is dropped, never carried over.
    fn resolve_landing(&mut self, sample: FootingSample) -> Option<QuestAction> {
        let mut credit = None;
        if let Some(start) = self.dodge_start.take()
            && sample.position.xz().distance(start.xz()) >= MIN_DODGE_TRAVEL_M
        {
            credit = Some(QuestAction::DodgedBesideDummy);
        }
        if let Some(attempt) = self.jump_attempt.take()
            && jump_landing_credits(attempt, sample.position)
        {
            credit = Some(attempt.action);
        }
        credit
    }

    fn accumulate_grounded_travel(
        &mut self,
        sample: FootingSample,
        expected: Option<QuestAction>,
        step_m: f32,
    ) -> Option<QuestAction> {
        let Some(action) = expected else {
            self.grounded_travel_m = 0.0;
            return None;
        };
        let (zone, pace_ok) = match action {
            QuestAction::RanToBeacon => (BEACON_PRACTICE_ZONE, sample.pace == Pace::Run),
            QuestAction::SprintedToDummy => (DUMMY_PRACTICE_ZONE, sample.pace == Pace::Sprint),
            QuestAction::ReachedTrainingGround => (TRAINING_GROUND_ZONE, true),
            _ => {
                self.grounded_travel_m = 0.0;
                return None;
            }
        };
        if !sample.grounded || !pace_ok || !zone.contains_xz(sample.position.xz()) {
            self.grounded_travel_m = 0.0;
            return None;
        }
        self.grounded_travel_m += step_m;
        (self.grounded_travel_m >= MIN_GROUNDED_TRAVEL_M).then_some(action)
    }
}

fn jump_landing_credits(attempt: JumpAttempt, position: Vec3) -> bool {
    let crossing: FissureCrossing = match attempt.action {
        QuestAction::JumpedNarrowFissure => NARROW_CROSSING,
        QuestAction::SprintJumpedWideFissure => WIDE_CROSSING,
        _ => return false,
    };
    let pace_ok =
        attempt.action == QuestAction::JumpedNarrowFissure || attempt.takeoff_pace == Pace::Sprint;
    let feet = position - Vec3::Y * PLAYER_GROUND_OFFSET;
    pace_ok && crossing.landing.contains_xz(position.xz()) && !is_below_shelf_rim(feet)
}

pub(crate) struct FootingDrillPlugin;

impl Plugin for FootingDrillPlugin {
    fn build(&self, app: &mut App) {
        register_topics(
            &mut app
                .init_resource::<DialogueRegistry>()
                .world_mut()
                .resource_mut(),
        );
        app.init_resource::<FootingDrillTracker>()
            .add_systems(
                FixedUpdate,
                credit_footing_drill
                    .after(crate::player::movement)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                sync_footing_tips
                    .before(TutorialSystems)
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(BedSaveSet)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(OnEnter(GameState::Loading), clear_tracker)
            .add_systems(OnEnter(GameState::Transferring), clear_tracker);
    }
}

/// Whether any drill tip currently has an entry, checked through a
/// shared borrow so idle frames never take mutable access.
fn any_tip_present(tips: &TutorialTips) -> bool {
    ALL_TIP_IDS.iter().any(|id| tips.has_entry(*id))
}

/// Retire every drill tip immediately, for hard interrupts like hostility
/// where combat takes over right away.
fn retire_all_tips_immediately(tips: &mut TutorialTips) {
    for id in ALL_TIP_IDS {
        if tips.has_entry(id) {
            tips.retire_immediately(id);
        }
    }
}

/// Retire every drill tip, movement and recovery alike, allowing the
/// currently visible tip to finish its minimum reading hold.
fn retire_all_tips(tips: &mut TutorialTips) {
    for id in ALL_TIP_IDS {
        if tips.can_retire(id) {
            tips.retire(id);
        }
    }
}

/// Request, withdraw, and retire the current exercise's tip from live
/// journal state, area, and stamina. Tips show anywhere on the campaign
/// Surface (grounded or airborne) so the player sees each instruction
/// before entering the credit zone. Entering `tip.rearm_zone` after a
/// tip times out re-arms it once per entry so travelling slowly or
/// retrying after a miss never loses the hint for good. Requests happen
/// only once per entry and withdrawals only from a live state, so idle
/// frames never mutate `TutorialTips`. While dialogue is open nothing is
/// requested: the tip connects to the exercise only after the
/// conversation closes (the tutorial tick also hides and pauses tips
/// behind dialogue). Hostile drills clear everything immediately;
/// completed drills let the visible tip finish its minimum hold.
fn sync_footing_tips(
    journal: Option<Res<QuestJournal>>,
    security: Option<Res<OutpostSecurity>>,
    layout: Option<Res<WorldLayout>>,
    dialogue: Option<Res<Dialogue>>,
    players: Query<
        (
            &Player,
            &Transform,
            Option<&Stamina>,
            Option<&MovementCosts>,
        ),
        Without<Dead>,
    >,
    tips: Option<ResMut<TutorialTips>>,
    mut zone_entry: Local<Option<(TipId, bool)>>,
) {
    let Some(mut tips) = tips else {
        return;
    };
    let Some(journal) = journal.as_deref() else {
        return;
    };
    let hostile = journal.guard_hostile() || security.as_deref().is_some_and(|alarm| alarm.hostile);
    let Some(tip) = journal
        .current_objective(FIND_YOUR_FOOTING)
        .and_then(movement_tip)
    else {
        *zone_entry = None;
        if any_tip_present(&tips) {
            if hostile {
                retire_all_tips_immediately(&mut tips);
            } else if journal.status(FIND_YOUR_FOOTING).is_some() {
                retire_all_tips(&mut tips);
            }
        }
        return;
    };
    if hostile {
        *zone_entry = None;
        if any_tip_present(&tips) {
            retire_all_tips_immediately(&mut tips);
        }
        return;
    }
    if dialogue.as_deref().is_some_and(Dialogue::is_open) {
        return;
    }
    let Ok((player, transform, stamina, costs)) = players.single() else {
        return;
    };
    let in_context =
        layout.as_deref() == Some(&WorldLayout::Campaign) && player.area == Area::Surface;
    if !in_context {
        *zone_entry = None;
        if tips.can_withdraw(tip.id) {
            tips.withdraw(tip.id);
        }
        if tips.can_withdraw(RECOVERY_TIP_ID) {
            tips.withdraw(RECOVERY_TIP_ID);
        }
        return;
    }
    let in_zone = tip.rearm_zone.contains_xz(transform.translation.xz());
    let entered_zone =
        matches!(*zone_entry, Some((prev_id, false)) if prev_id == tip.id) && in_zone;
    *zone_entry = Some((tip.id, in_zone));
    for id in ALL_TIP_IDS {
        if id != tip.id && id != RECOVERY_TIP_ID && tips.can_retire(id) {
            tips.retire(id);
        }
    }
    if tips.is_enabled() && entered_zone && tips.is_exhausted(tip.id) {
        tips.rearm_exhausted(tip.id);
    }
    if tips.is_enabled() && (!tips.has_entry(tip.id) || tips.is_pending_withdraw(tip.id)) {
        tips.request(tip.request());
    }
    if stamina_blocks(tip.objective, stamina, costs) {
        if tips.is_enabled()
            && (!tips.has_entry(RECOVERY_TIP_ID) || tips.is_pending_withdraw(RECOVERY_TIP_ID))
        {
            tips.request(TipRequest {
                id: RECOVERY_TIP_ID,
                priority: TipPriority::Recovery,
                controls: &[Control::Forward],
                objective: Some(TipObjective::new(FIND_YOUR_FOOTING, tip.objective)),
            });
        }
    } else if tips.can_retire(RECOVERY_TIP_ID) {
        tips.retire(RECOVERY_TIP_ID);
    }
}

fn clear_tracker(mut tracker: ResMut<FootingDrillTracker>) {
    *tracker = FootingDrillTracker::default();
}

/// Feed one fixed movement tick to the tracker and record whatever
/// exercise it completed. Runs after `player::movement` in `FixedUpdate`,
/// so same-frame `Update` journal reactions (guard hostility, experience,
/// bed-save capture) already see the credit, while the shared alarm is
/// also sampled directly, so an attempt drops on the alarm itself.
fn credit_footing_drill(
    layout: Res<WorldLayout>,
    security: Option<Res<OutpostSecurity>>,
    journal: Option<ResMut<QuestJournal>>,
    mut tracker: ResMut<FootingDrillTracker>,
    players: Query<(
        &Player,
        &Transform,
        &Dodge,
        bevy::ecs::query::Has<crate::combat::Dead>,
    )>,
) {
    let Some(mut journal) = journal else {
        return;
    };
    let Ok((player, transform, dodge, dead)) = players.single() else {
        return;
    };
    let expected = FOOTING_MOVEMENT_ACTIONS
        .into_iter()
        .find(|action| journal.expects(*action));
    let sample = FootingSample {
        position: transform.translation,
        grounded: player.grounded,
        pace: player.pace,
        dodge_active: dodge.active(),
        velocity: player.velocity,
        context_active: *layout == WorldLayout::Campaign
            && player.area == Area::Surface
            && !dead
            && !journal.guard_hostile()
            && !security.as_deref().is_some_and(|alarm| alarm.hostile),
    };
    if let Some(action) = tracker.tick(sample, expected)
        && journal.expects(action)
    {
        journal.record(action);
    }
}

#[cfg(test)]
mod tests {
    use super::{FootingDrillTracker, FootingSample};
    use crate::{
        player::Pace,
        quest::QuestAction,
        world::{
            WorldLayout,
            training_ground::{
                BEACON_PRACTICE_ZONE, DUMMY_PRACTICE_ZONE, NARROW_CROSSING, TRAINING_GROUND_ZONE,
                WIDE_CROSSING,
            },
        },
    };
    use bevy::prelude::*;

    fn grounded(xz: Vec2, pace: Pace) -> FootingSample {
        FootingSample {
            position: Vec3::new(xz.x, 0.0, xz.y),
            grounded: true,
            pace,
            dodge_active: false,
            velocity: Vec3::ZERO,
            context_active: true,
        }
    }

    fn airborne(xz: Vec2, pace: Pace, velocity: Vec3) -> FootingSample {
        FootingSample {
            grounded: false,
            dodge_active: false,
            velocity,
            ..grounded(xz, pace)
        }
    }

    fn dodge_airborne(xz: Vec2) -> FootingSample {
        FootingSample {
            grounded: false,
            dodge_active: true,
            velocity: Vec3::new(0.0, 1.5, 8.0),
            ..grounded(xz, Pace::Walk)
        }
    }

    fn inactive(mut sample: FootingSample) -> FootingSample {
        sample.context_active = false;
        sample
    }

    /// Grounded samples stepping 0.2 m along `heading` from `start`.
    fn strides(start: Vec2, heading: Vec2, count: usize, pace: Pace) -> Vec<FootingSample> {
        // Grounded samples stepping 0.2 m along `heading` from `start`.
        let mut samples = Vec::with_capacity(count);
        let mut position = start;
        for _ in 0..count {
            samples.push(grounded(position, pace));
            position += heading * 0.2;
        }
        samples
    }

    /// Airborne samples along a straight flight path, spaced like real
    /// movement ticks so no step looks like a teleport to the tracker.
    fn airborne_path(from: Vec2, to: Vec2, pace: Pace, velocity_x: f32) -> Vec<FootingSample> {
        let total = from.distance(to);
        let mut samples = Vec::new();
        let mut travelled = 0.9;
        while travelled < total {
            let point = from.lerp(to, travelled / total);
            samples.push(airborne(point, pace, Vec3::new(velocity_x, -1.0, 0.0)));
            travelled += 0.9;
        }
        samples.push(airborne(to, pace, Vec3::new(velocity_x, -1.0, 0.0)));
        samples
    }

    fn jump_sequence(
        takeoff: Vec2,
        velocity_x: f32,
        takeoff_pace: Pace,
        landing: Vec2,
    ) -> Vec<FootingSample> {
        let launch = takeoff + Vec2::new(velocity_x.signum() * 0.1, 0.0);
        [
            vec![
                grounded(takeoff, takeoff_pace),
                airborne(launch, takeoff_pace, Vec3::new(velocity_x, 4.5, 0.0)),
            ],
            airborne_path(launch, landing, Pace::Walk, velocity_x),
            vec![grounded(landing, Pace::Walk)],
        ]
        .concat()
    }

    fn credited(initial: Option<QuestAction>, samples: Vec<FootingSample>) -> Vec<QuestAction> {
        let mut tracker = FootingDrillTracker::default();
        let mut expected = initial;
        let mut credited = Vec::new();
        for sample in samples {
            if let Some(action) = tracker.tick(sample, expected) {
                assert_eq!(
                    Some(action),
                    expected,
                    "tracker only credits the current step"
                );
                credited.push(action);
                expected = match action {
                    QuestAction::RanToBeacon => Some(QuestAction::SprintedToDummy),
                    QuestAction::SprintedToDummy => Some(QuestAction::DodgedBesideDummy),
                    QuestAction::DodgedBesideDummy => Some(QuestAction::ReachedTrainingGround),
                    QuestAction::ReachedTrainingGround => Some(QuestAction::JumpedNarrowFissure),
                    QuestAction::JumpedNarrowFissure => Some(QuestAction::SprintJumpedWideFissure),
                    QuestAction::SprintJumpedWideFissure => None,
                    _ => None,
                };
            }
        }
        credited
    }

    #[test]
    fn practice_zones_hold_their_landmarks() {
        let layout = WorldLayout::Campaign;
        // Zone centers and landmark points are relationships, not tuned
        // coordinates: the beacon and dummy anchors must sit inside the
        // zones named for them and outside each other's zones. The two
        // zones share one boundary line, which is harmless because the
        // expected action selects the zone each tick.
        assert!(BEACON_PRACTICE_ZONE.contains_xz(layout.beacon().xz()));
        assert!(DUMMY_PRACTICE_ZONE.contains_xz(layout.dummy().xz()));
        assert!(!BEACON_PRACTICE_ZONE.contains_xz(layout.dummy().xz()));
        assert!(!DUMMY_PRACTICE_ZONE.contains_xz(layout.beacon().xz()));
        assert!(!TRAINING_GROUND_ZONE.contains_xz(layout.dummy().xz()));
        assert!(!TRAINING_GROUND_ZONE.contains_xz(layout.beacon().xz()));
        assert!(TRAINING_GROUND_ZONE.contains_xz(NARROW_CROSSING.takeoff.center()));
        assert!(TRAINING_GROUND_ZONE.contains_xz(WIDE_CROSSING.landing.center()));
    }

    type FootingCase = (
        &'static str,
        Option<QuestAction>,
        Vec<FootingSample>,
        Vec<QuestAction>,
    );

    fn grounded_footing_cases() -> Vec<FootingCase> {
        use QuestAction::{DodgedBesideDummy, RanToBeacon, ReachedTrainingGround, SprintedToDummy};

        let beacon_edge = Vec2::new(
            BEACON_PRACTICE_ZONE.min_x + 0.4,
            BEACON_PRACTICE_ZONE.center().y,
        );
        let dummy_edge = Vec2::new(
            DUMMY_PRACTICE_ZONE.min_x + 0.4,
            DUMMY_PRACTICE_ZONE.center().y,
        );
        let dummy_center = DUMMY_PRACTICE_ZONE.center();
        let yard_edge = Vec2::new(
            TRAINING_GROUND_ZONE.max_x - 0.4,
            TRAINING_GROUND_ZONE.center().y,
        );

        vec![
            (
                "already running through the beacon zone credits running itself",
                Some(RanToBeacon),
                strides(beacon_edge, Vec2::X, 8, Pace::Run),
                vec![RanToBeacon],
            ),
            (
                "walking to the beacon, toggling in place, then running locally",
                Some(RanToBeacon),
                [
                    strides(beacon_edge, Vec2::X, 8, Pace::Walk),
                    vec![grounded(beacon_edge + Vec2::X * 2.0, Pace::Walk); 4],
                    strides(beacon_edge + Vec2::X * 2.0, Vec2::X, 8, Pace::Run),
                ]
                .concat(),
                vec![RanToBeacon],
            ),
            (
                "running against a wall in the beacon zone earns nothing",
                Some(RanToBeacon),
                vec![grounded(BEACON_PRACTICE_ZONE.center(), Pace::Run); 8],
                vec![],
            ),
            (
                "sprinting at the beacon does not credit the run, running after does",
                Some(RanToBeacon),
                [
                    strides(beacon_edge, Vec2::X, 8, Pace::Sprint),
                    strides(beacon_edge + Vec2::X * 2.0, Vec2::X, 8, Pace::Run),
                ]
                .concat(),
                vec![RanToBeacon],
            ),
            (
                "running to the beacon zone does not credit the sprint step",
                Some(SprintedToDummy),
                [
                    strides(beacon_edge, Vec2::X, 8, Pace::Sprint),
                    strides(dummy_edge, Vec2::X, 8, Pace::Run),
                    strides(dummy_edge + Vec2::X * 2.0, Vec2::X, 8, Pace::Sprint),
                ]
                .concat(),
                vec![SprintedToDummy],
            ),
            (
                "a stationary backward dodge beside the dummy credits",
                Some(DodgedBesideDummy),
                vec![
                    grounded(dummy_center, Pace::Walk),
                    dodge_airborne(dummy_center + Vec2::Y * 0.4),
                    dodge_airborne(dummy_center + Vec2::Y * 0.9),
                    grounded(dummy_center + Vec2::Y * 1.3, Pace::Walk),
                ],
                vec![DodgedBesideDummy],
            ),
            (
                "a dodge blocked beside the dummy earns nothing, a clear retry credits",
                Some(DodgedBesideDummy),
                vec![
                    grounded(dummy_center, Pace::Walk),
                    dodge_airborne(dummy_center + Vec2::Y * 0.05),
                    grounded(dummy_center + Vec2::Y * 0.08, Pace::Walk),
                    grounded(dummy_center, Pace::Walk),
                    dodge_airborne(dummy_center + Vec2::Y * 0.4),
                    grounded(dummy_center + Vec2::Y * 1.3, Pace::Walk),
                ],
                vec![DodgedBesideDummy],
            ),
            (
                "a dodge away from the dummy earns nothing",
                Some(DodgedBesideDummy),
                vec![
                    grounded(BEACON_PRACTICE_ZONE.center(), Pace::Walk),
                    dodge_airborne(BEACON_PRACTICE_ZONE.center() + Vec2::Y * 0.4),
                    grounded(BEACON_PRACTICE_ZONE.center() + Vec2::Y * 1.3, Pace::Walk),
                ],
                vec![],
            ),
            (
                "a jump in place inside the yard does not credit arrival, walking in does",
                Some(ReachedTrainingGround),
                [
                    vec![
                        grounded(yard_edge, Pace::Walk),
                        airborne(yard_edge, Pace::Walk, Vec3::new(0.0, 4.5, 0.0)),
                        grounded(yard_edge, Pace::Walk),
                    ],
                    strides(yard_edge, Vec2::NEG_X, 8, Pace::Walk),
                ]
                .concat(),
                vec![ReachedTrainingGround],
            ),
        ]
    }

    fn narrow_crossing_footing_cases() -> Vec<FootingCase> {
        use QuestAction::JumpedNarrowFissure;

        let narrow_takeoff = NARROW_CROSSING.takeoff.center();
        let narrow_gap = NARROW_CROSSING.gap.center();
        let narrow_landing = NARROW_CROSSING.landing.center();

        // Each row: label, current step, samples, actions that must credit.
        vec![
            (
                "a jump in place on the narrow approach earns nothing",
                Some(JumpedNarrowFissure),
                vec![
                    grounded(narrow_takeoff, Pace::Walk),
                    airborne(narrow_takeoff, Pace::Walk, Vec3::new(0.0, 4.5, 0.0)),
                    grounded(narrow_takeoff, Pace::Walk),
                ],
                vec![],
            ),
            (
                "touching down in the fissure drops the narrow attempt, the retry credits",
                Some(JumpedNarrowFissure),
                [
                    jump_sequence(narrow_takeoff, -2.5, Pace::Walk, narrow_gap),
                    jump_sequence(narrow_takeoff, -2.5, Pace::Walk, narrow_landing),
                ]
                .concat(),
                vec![JumpedNarrowFissure],
            ),
            (
                "jumping back from the far bank is the wrong bank and earns nothing",
                Some(JumpedNarrowFissure),
                jump_sequence(narrow_landing, 2.5, Pace::Walk, narrow_takeoff),
                vec![],
            ),
            (
                "leaping away from the crossing with the takeoff inside its zone earns nothing",
                Some(JumpedNarrowFissure),
                [
                    vec![
                        grounded(narrow_takeoff, Pace::Walk),
                        airborne(
                            narrow_takeoff + Vec2::X * 0.1,
                            Pace::Walk,
                            Vec3::new(2.5, 4.5, 0.0),
                        ),
                    ],
                    airborne_path(
                        narrow_takeoff + Vec2::X * 0.1,
                        narrow_landing,
                        Pace::Walk,
                        -2.5,
                    ),
                    vec![grounded(narrow_landing, Pace::Walk)],
                ]
                .concat(),
                vec![],
            ),
        ]
    }

    fn wide_crossing_footing_cases() -> Vec<FootingCase> {
        use QuestAction::SprintJumpedWideFissure;

        let beacon_edge = Vec2::new(
            BEACON_PRACTICE_ZONE.min_x + 0.4,
            BEACON_PRACTICE_ZONE.center().y,
        );
        let dummy_edge = Vec2::new(
            DUMMY_PRACTICE_ZONE.min_x + 0.4,
            DUMMY_PRACTICE_ZONE.center().y,
        );
        let narrow_takeoff = NARROW_CROSSING.takeoff.center();
        let narrow_landing = NARROW_CROSSING.landing.center();
        let wide_takeoff = WIDE_CROSSING.takeoff.center();
        let wide_gap = WIDE_CROSSING.gap.center();
        let wide_landing = WIDE_CROSSING.landing.center();

        // Each row: label, current step, samples, actions that must credit.
        vec![
            (
                "walking around the wide end without jumping earns nothing",
                Some(SprintJumpedWideFissure),
                {
                    let north_bypass = Vec2::new(WIDE_CROSSING.takeoff.center().x, -33.5);
                    [
                        strides(wide_takeoff, Vec2::new(0.0, -1.0), 8, Pace::Walk),
                        strides(north_bypass, Vec2::X, 8, Pace::Walk),
                        vec![grounded(wide_landing, Pace::Walk)],
                    ]
                    .concat()
                },
                vec![],
            ),
            (
                "a wide jump begun at a run earns nothing even with sprint pressed in the air",
                Some(SprintJumpedWideFissure),
                [
                    vec![
                        grounded(wide_takeoff, Pace::Run),
                        airborne(
                            wide_takeoff + Vec2::X * 0.2,
                            Pace::Run,
                            Vec3::new(5.2, 4.5, 0.0),
                        ),
                    ],
                    airborne_path(
                        wide_takeoff + Vec2::X * 0.2,
                        wide_landing,
                        Pace::Sprint,
                        5.2,
                    ),
                    vec![grounded(wide_landing, Pace::Walk)],
                    jump_sequence(wide_takeoff, 8.4, Pace::Sprint, wide_landing),
                ]
                .concat(),
                vec![SprintJumpedWideFissure],
            ),
            (
                "releasing sprint in flight keeps the wide credit",
                Some(SprintJumpedWideFissure),
                jump_sequence(wide_takeoff, 8.4, Pace::Sprint, wide_landing),
                vec![SprintJumpedWideFissure],
            ),
            (
                "a mid-jump teleport discards the wide attempt before the landing",
                Some(SprintJumpedWideFissure),
                vec![
                    grounded(wide_takeoff, Pace::Sprint),
                    airborne(
                        wide_takeoff + Vec2::X * 0.2,
                        Pace::Sprint,
                        Vec3::new(8.4, 4.5, 0.0),
                    ),
                    airborne(wide_landing, Pace::Walk, Vec3::new(8.4, -1.0, 0.0)),
                    grounded(wide_landing, Pace::Walk),
                ],
                vec![],
            ),
            (
                "going hostile mid-jump discards the wide attempt",
                Some(SprintJumpedWideFissure),
                vec![
                    grounded(wide_takeoff, Pace::Sprint),
                    airborne(
                        wide_takeoff + Vec2::X * 0.2,
                        Pace::Sprint,
                        Vec3::new(8.4, 4.5, 0.0),
                    ),
                    inactive(airborne(wide_gap, Pace::Walk, Vec3::new(8.4, -1.0, 0.0))),
                    grounded(wide_landing, Pace::Walk),
                ],
                vec![],
            ),
            (
                "a transfer or load mid-jump discards the wide attempt",
                Some(SprintJumpedWideFissure),
                vec![
                    grounded(wide_takeoff, Pace::Sprint),
                    airborne(
                        wide_takeoff + Vec2::X * 0.2,
                        Pace::Sprint,
                        Vec3::new(8.4, 4.5, 0.0),
                    ),
                    inactive(grounded(wide_takeoff, Pace::Walk)),
                    grounded(wide_landing, Pace::Walk),
                ],
                vec![],
            ),
            (
                "movement before acceptance credits nothing retroactively",
                None,
                [
                    strides(beacon_edge, Vec2::X, 8, Pace::Run),
                    strides(dummy_edge, Vec2::X, 8, Pace::Sprint),
                    jump_sequence(narrow_takeoff, -2.5, Pace::Walk, narrow_landing),
                ]
                .concat(),
                vec![],
            ),
        ]
    }

    fn crossing_footing_cases() -> Vec<FootingCase> {
        narrow_crossing_footing_cases()
            .into_iter()
            .chain(wide_crossing_footing_cases())
            .collect()
    }

    #[test]
    fn footing_credit_rejects_every_shortcut_and_credits_each_real_exercise() {
        for (label, initial, samples, expected) in grounded_footing_cases()
            .into_iter()
            .chain(crossing_footing_cases())
        {
            assert_eq!(credited(initial, samples), expected, "{label}");
        }
    }

    const TIP_TEST_STEP_MS: u64 = 20;

    fn tip_app(actions: &[QuestAction], xz: Vec2, stamina_current: f64) -> (App, Entity) {
        use crate::{
            attributes::MovementCosts,
            dialogue::Dialogue,
            guard::OutpostSecurity,
            player::{Player, Stamina},
            quest::test_journal,
            test_app::{base_app, finish_app},
            ui::tutorial::TutorialPlugin,
            world::WorldLayout,
        };
        use std::time::Duration;

        let mut journal = test_journal();
        for &action in actions {
            journal.record(action);
        }
        journal.take_completion_xp();
        let mut app = base_app(Duration::from_millis(TIP_TEST_STEP_MS));
        app.insert_resource(journal)
            .insert_resource(WorldLayout::Campaign)
            .init_resource::<Dialogue>()
            .init_resource::<OutpostSecurity>()
            .add_plugins((super::FootingDrillPlugin, TutorialPlugin));
        let mut player = Player::default();
        player.grounded = true;
        let mut stamina = Stamina::new(100.0, 5.0);
        stamina.set_current(stamina_current);
        let entity = app
            .world_mut()
            .spawn((
                player,
                Transform::from_xyz(xz.x, 0.0, xz.y),
                stamina,
                MovementCosts::default(),
            ))
            .id();
        finish_app(&mut app, 0);
        (app, entity)
    }

    fn visible_tip(app: &App) -> Option<crate::ui::tutorial::TipId> {
        app.world()
            .resource::<crate::ui::tutorial::TutorialTips>()
            .visible_tip()
            .map(|tip| tip.id)
    }

    #[test]
    fn footing_tips_follow_the_current_exercise_zone_and_stamina() {
        use crate::quest::QuestAction as Action;

        let to_run = [Action::AcceptedFindYourFooting];
        let to_sprint = [Action::AcceptedFindYourFooting, Action::RanToBeacon];
        let to_dodge = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
        ];
        let to_reach = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
        ];
        let to_narrow = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
            Action::ReachedTrainingGround,
        ];
        let to_wide = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
            Action::ReachedTrainingGround,
            Action::JumpedNarrowFissure,
        ];
        let to_report = [
            Action::AcceptedFindYourFooting,
            Action::RanToBeacon,
            Action::SprintedToDummy,
            Action::DodgedBesideDummy,
            Action::ReachedTrainingGround,
            Action::JumpedNarrowFissure,
            Action::SprintJumpedWideFissure,
        ];

        // Each row: label, journal steps granting the objective, player
        // position, stamina pool, and the tip that must be visible.
        let cases: Vec<(&str, &[QuestAction], Vec2, f64, Option<super::TipId>)> = vec![
            (
                "run tip shows anywhere on the surface, not only at the beacon",
                &to_run,
                Vec2::new(-4.22, -11.23),
                100.0,
                Some(super::RUN_TIP_ID),
            ),
            (
                "sprint tip shows anywhere on the surface, not only at the dummy",
                &to_sprint,
                BEACON_PRACTICE_ZONE.center(),
                100.0,
                Some(super::SPRINT_TIP_ID),
            ),
            (
                "empty pool offers recovery instead of sprint",
                &to_sprint,
                DUMMY_PRACTICE_ZONE.center(),
                0.0,
                Some(super::RECOVERY_TIP_ID),
            ),
            (
                "dodge tip shows away from the dummy",
                &to_dodge,
                Vec2::ZERO,
                100.0,
                Some(super::DODGE_TIP_ID),
            ),
            (
                "pool below the dodge cost offers recovery",
                &to_dodge,
                DUMMY_PRACTICE_ZONE.center(),
                1.0,
                Some(super::RECOVERY_TIP_ID),
            ),
            (
                "reaching the training ground teaches nothing new",
                &to_reach,
                TRAINING_GROUND_ZONE.center(),
                100.0,
                None,
            ),
            (
                "jump tip shows before reaching the narrow takeoff slab",
                &to_narrow,
                TRAINING_GROUND_ZONE.center(),
                100.0,
                Some(super::JUMP_TIP_ID),
            ),
            (
                "pool below the jump cost offers recovery at the narrow end",
                &to_narrow,
                NARROW_CROSSING.takeoff.center(),
                1.0,
                Some(super::RECOVERY_TIP_ID),
            ),
            (
                "sprint-jump tip shows before reaching the wide takeoff slab",
                &to_wide,
                Vec2::ZERO,
                100.0,
                Some(super::SPRINT_JUMP_TIP_ID),
            ),
            (
                "empty pool offers recovery instead of the sprint-jump",
                &to_wide,
                WIDE_CROSSING.takeoff.center(),
                0.0,
                Some(super::RECOVERY_TIP_ID),
            ),
            (
                "the report step carries no tip",
                &to_report,
                BEACON_PRACTICE_ZONE.center(),
                100.0,
                None,
            ),
        ];
        for (label, actions, xz, stamina, expected) in cases {
            let (mut app, _) = tip_app(actions, xz, stamina);
            app.update();
            app.update();
            assert_eq!(visible_tip(&app), expected, "{label}");
            if expected.is_none() {
                let tips = app.world().resource::<crate::ui::tutorial::TutorialTips>();
                assert!(
                    super::ALL_TIP_IDS.iter().all(|id| !tips.has_entry(*id)),
                    "{label}: no drill tip may linger"
                );
            }
        }
    }

    #[test]
    fn footing_recovery_preempts_then_retires_and_hostility_clears_every_tip() {
        use crate::{
            guard::OutpostSecurity,
            player::{Player, Stamina},
            quest::{FIND_YOUR_FOOTING, QuestAction},
        };

        let to_wide = [
            QuestAction::AcceptedFindYourFooting,
            QuestAction::RanToBeacon,
            QuestAction::SprintedToDummy,
            QuestAction::DodgedBesideDummy,
            QuestAction::ReachedTrainingGround,
            QuestAction::JumpedNarrowFissure,
        ];
        let (mut app, player) = tip_app(&to_wide, WIDE_CROSSING.takeoff.center(), 0.0);
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), Some(super::RECOVERY_TIP_ID));
        assert!(
            app.world()
                .resource::<crate::ui::tutorial::TutorialTips>()
                .has_entry(super::SPRINT_JUMP_TIP_ID),
            "the movement tip waits behind recovery advice"
        );

        // Stamina recovers: recovery finishes its minimum display hold
        // before retiring and revealing the movement tip.
        use crate::ui::tutorial::{TIP_MIN_VISIBLE_SECONDS, TIP_REARM_COOLDOWN_SECONDS};
        use az::CheckedAs;
        let ticks_for = |seconds: f32| {
            let ms = ((f64::from(seconds) + 0.5) * 1000.0)
                .ceil()
                .checked_as::<u64>()
                .expect("duration budget fits in u64");
            usize::try_from(ms.div_ceil(TIP_TEST_STEP_MS)).expect("duration budget fits in usize")
        };

        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(100.0);
        app.update();
        assert_eq!(
            visible_tip(&app),
            Some(super::RECOVERY_TIP_ID),
            "recovery stays visible through its minimum hold"
        );
        let mut showed_movement = false;
        for _ in 0..ticks_for(TIP_MIN_VISIBLE_SECONDS) {
            app.update();
            if visible_tip(&app) == Some(super::SPRINT_JUMP_TIP_ID) {
                showed_movement = true;
                break;
            }
        }
        assert!(
            showed_movement,
            "movement tip appears once recovery finishes its hold"
        );

        // Leaving the surface holds the tip for its minimum window
        // before entering re-arm cooldown; returning immediately inside
        // the cooldown shows nothing, and returning afterward re-offers it.
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = crate::world::Area::OldRelay;
        let mut withdrew = false;
        for _ in 0..ticks_for(TIP_MIN_VISIBLE_SECONDS) {
            app.update();
            if visible_tip(&app).is_none() {
                withdrew = true;
                break;
            }
        }
        assert!(
            withdrew,
            "leaving the surface withdraws the tip after its hold"
        );
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = crate::world::Area::Surface;
        app.update();
        assert_eq!(visible_tip(&app), None, "inside the re-arm cooldown");
        // Wait out the re-arm cooldown on condition, with the budget
        // derived from the cooldown itself and this app's fixed step.
        let mut rearmed = false;
        for _ in 0..ticks_for(TIP_REARM_COOLDOWN_SECONDS) {
            app.update();
            if visible_tip(&app) == Some(super::SPRINT_JUMP_TIP_ID) {
                rearmed = true;
                break;
            }
        }
        assert!(rearmed, "returning after the cooldown re-arms the tip");

        // Let the wide sprint-jump tip time out while away from its takeoff
        // slab: entering the slab afterwards re-arms it once, and staying
        // inside after a timeout does not nag in a loop.
        use crate::ui::tutorial::TIP_VISIBLE_SECONDS;
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = Vec3::ZERO;
        app.update();
        assert_eq!(visible_tip(&app), Some(super::SPRINT_JUMP_TIP_ID));
        let mut timed_out = false;
        for _ in 0..ticks_for(TIP_VISIBLE_SECONDS + 1.0) {
            app.update();
            if visible_tip(&app).is_none() {
                timed_out = true;
                break;
            }
        }
        assert!(timed_out, "tip times out while travelling away from zone");
        let slab = WIDE_CROSSING.takeoff.center();
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = Vec3::new(slab.x, 0.0, slab.y);
        app.update();
        assert_eq!(
            visible_tip(&app),
            Some(super::SPRINT_JUMP_TIP_ID),
            "entering the takeoff slab re-arms a timed-out tip"
        );
        for _ in 0..ticks_for(TIP_VISIBLE_SECONDS + 1.0) {
            app.update();
            if visible_tip(&app).is_none() {
                break;
            }
        }
        app.update();
        assert_eq!(
            visible_tip(&app),
            None,
            "staying inside the slab after timeout does not re-arm in a loop"
        );

        // Hostility fails the drill: the alarm and its journal mirror
        // clear the current tip and every waiting entry with it.
        app.world_mut().resource_mut::<OutpostSecurity>().hostile = true;
        app.world_mut()
            .resource_mut::<crate::quest::QuestJournal>()
            .sync_guard_hostility(true);
        app.update();
        app.update();
        let tips = app.world().resource::<crate::ui::tutorial::TutorialTips>();
        assert_eq!(
            app.world()
                .resource::<crate::quest::QuestJournal>()
                .status(FIND_YOUR_FOOTING),
            Some(crate::quest::QuestStatus::Failed)
        );
        assert!(
            super::ALL_TIP_IDS.iter().all(|id| !tips.has_entry(*id)),
            "hostility clears current and pending tips, recovery included"
        );
        assert_eq!(tips.visible_tip().map(|tip| tip.id), None);
    }

    #[test]
    fn footing_tips_wait_for_dialogue_to_close_and_stay_off_when_disabled() {
        use crate::{dialogue::Dialogue, quest::QuestAction};

        let (mut app, _) = tip_app(
            &[QuestAction::AcceptedFindYourFooting],
            BEACON_PRACTICE_ZONE.center(),
            100.0,
        );
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("A conversation at the beacon.");
        app.update();
        app.update();
        assert!(
            !app.world()
                .resource::<crate::ui::tutorial::TutorialTips>()
                .has_entry(super::RUN_TIP_ID),
            "no tip is requested while dialogue is open"
        );

        *app.world_mut().resource_mut::<Dialogue>() = Dialogue::default();
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), Some(super::RUN_TIP_ID));

        // Disabling tutorials clears live tips and requests none; the
        // journal objective is untouched either way.
        app.world_mut()
            .resource_mut::<crate::ui::tutorial::TutorialTips>()
            .set_enabled(false);
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), None);
        assert!(
            !app.world()
                .resource::<crate::ui::tutorial::TutorialTips>()
                .has_entry(super::RUN_TIP_ID)
        );
        assert!(
            app.world()
                .resource::<crate::quest::QuestJournal>()
                .expects(QuestAction::RanToBeacon)
        );

        // Re-enabling considers only the exercise in front of the player.
        app.world_mut()
            .resource_mut::<crate::ui::tutorial::TutorialTips>()
            .set_enabled(true);
        app.update();
        app.update();
        assert_eq!(visible_tip(&app), Some(super::RUN_TIP_ID));
    }
}
