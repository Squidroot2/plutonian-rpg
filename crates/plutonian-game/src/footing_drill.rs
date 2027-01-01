//! Orren's *Find Your Footing* drill: crediting actual movement (#732).
//! The contextual tutorial tips live in `crate::ui::footing_tips` (#733).
//! Orren's offer and final report are authored in the dialogue catalog.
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
//! on leaving the campaign Nivalis Basin, on guard hostility, on death, on a
//! transfer, and on a load; completed objectives are journal facts and
//! are never touched here, so walking out and retrying loses nothing.

use crate::{
    GameState,
    content::Areas,
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    player::{Dodge, PLAYER_GROUND_OFFSET, Pace, Player},
    quest::{QuestAction, QuestJournal},
    world::{
        AreaId, WorldLayout,
        training_ground::{
            BEACON_PRACTICE_ZONE, DUMMY_PRACTICE_ZONE, FissureCrossing, NARROW_CROSSING,
            TRAINING_GROUND_ZONE, WIDE_CROSSING, is_below_shelf_rim,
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

/// One fixed movement tick's facts about the player, as the credit rules
/// see them after collision has settled for the tick.
#[derive(Clone, Copy)]
struct FootingSample {
    /// Basin-local position whenever the layout is the campaign Basin and
    /// conversion succeeds (converted once by `credit_footing_drill`), so
    /// the tracker's remembered previous sample and derived foot height
    /// share its frame; otherwise the raw world position. The frame does
    /// not follow `context_active`: dead or guard-hostile campaign ticks
    /// still carry the local position, only without crediting, so
    /// `last_position` never mixes frames while the context toggles.
    position: Vec3,
    grounded: bool,
    pace: Pace,
    dodge_active: bool,
    velocity: Vec3,
    /// The player is on the campaign Nivalis Basin, alive, and the guards are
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

pub struct FootingDrillPlugin;

impl Plugin for FootingDrillPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FootingDrillTracker>()
            .add_systems(
                FixedUpdate,
                credit_footing_drill
                    .after(crate::player::movement)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(OnEnter(GameState::Loading), clear_tracker)
            .add_systems(OnEnter(GameState::Transferring), clear_tracker);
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
    areas: Option<Res<Areas>>,
    hostility: Option<Res<Hostility>>,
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
    // The practice zones, fissure lips and shelf heights are Basin-local,
    // so resolve the campaign player's world position once at this
    // boundary. Velocity, dodge, pace and the distances between samples
    // are translation-invariant and stay unchanged.
    let basin_local = if *layout == WorldLayout::Campaign && player.area == AreaId::NivalisBasin {
        areas
            .as_deref()
            .and_then(|areas| {
                areas
                    .world_to_local(AreaId::NivalisBasin, transform.translation.to_array())
                    .ok()
            })
            .map(Vec3::from_array)
    } else {
        None
    };
    let sample = FootingSample {
        position: basin_local.unwrap_or(transform.translation),
        grounded: player.grounded,
        pace: player.pace,
        dodge_active: dodge.active(),
        velocity: player.velocity,
        context_active: basin_local.is_some()
            && !dead
            && !journal.guard_hostile()
            && !hostility
                .as_deref()
                .is_some_and(|hostility| hostility.is_hostile(OUTPOST_GROUP)),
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
            WorldSite,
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
        // Zones and site data are both Basin-local.
        let beacon = WorldSite::Beacon.campaign_local();
        let dummy = WorldSite::Dummy.campaign_local();
        // Zone centers and landmark points are relationships, not tuned
        // coordinates: the beacon and dummy anchors must sit inside the
        // zones named for them and outside each other's zones. The two
        // zones share one boundary line, which is harmless because the
        // expected action selects the zone each tick.
        assert!(BEACON_PRACTICE_ZONE.contains_xz(beacon.xz()));
        assert!(DUMMY_PRACTICE_ZONE.contains_xz(dummy.xz()));
        assert!(!BEACON_PRACTICE_ZONE.contains_xz(dummy.xz()));
        assert!(!DUMMY_PRACTICE_ZONE.contains_xz(beacon.xz()));
        assert!(!TRAINING_GROUND_ZONE.contains_xz(dummy.xz()));
        assert!(!TRAINING_GROUND_ZONE.contains_xz(beacon.xz()));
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
}
