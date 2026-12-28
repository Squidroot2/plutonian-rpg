//! Holding a path between frames and deciding when to plan it again.

use super::{
    query::PathError,
    queue::{PathKey, PathPriority, PathQueue, PathRequest, PathResult, PathTicket, PollResult},
    size::AgentSize,
};
use crate::world::AreaId;
use bevy::prelude::*;

/// The shortest time between two plans for one follower.
pub(crate) const REPLAN_INTERVAL_SECONDS: f32 = 0.5;
/// Deterministic spread added above [`REPLAN_INTERVAL_SECONDS`] so a cohort
/// that fails or stalls together does not retry on the same tick.
const REPLAN_STAGGER_SECONDS: f32 = 0.2;
const STAGGER_SLOTS: u8 = 16;
/// A goal that drifts this far from the planned one needs a new path.
const GOAL_MOVED_M: f32 = 0.5;
/// A walker this far from the leg it is on has been pushed off the route.
const OFF_ROUTE_M: f32 = 1.0;
/// Close enough to a corner to turn for the next one.
const CORNER_REACHED_M: f32 = 0.25;
/// Progress is stalled when the next corner gets no nearer for this long.
const STALL_SECONDS: f32 = 1.0;
/// How much nearer the next corner must get to count as progress.
const PROGRESS_M: f32 = 0.2;

/// Outcome of one follower steering tick.
///
/// Distinguishes a queued search ([`Self::Pending`]) from unreachable ground
/// ([`Self::Failed`]) so callers can keep waiting safely instead of giving up
/// or walking through a wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FollowOutcome {
    /// Walk toward this next corner (may still come from the previous valid route while replanning).
    Corner(Vec3),
    /// The walker has reached the goal.
    Arrived,
    /// A search is queued and no safe valid route is available; wait in place.
    Pending,
    /// The search completed with no usable route.
    Failed(PathError),
}

/// Deterministic retry delay strictly within
/// `[REPLAN_INTERVAL_SECONDS, REPLAN_INTERVAL_SECONDS + REPLAN_STAGGER_SECONDS)`.
pub(crate) fn retry_delay_s(seed: u64, attempt: u32) -> f32 {
    let slot = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(u64::from(attempt))
        % u64::from(STAGGER_SLOTS);
    let slot_u8 = u8::try_from(slot).expect("modulo STAGGER_SLOTS fits in u8");
    REPLAN_INTERVAL_SECONDS
        + (f32::from(slot_u8) / f32::from(STAGGER_SLOTS)) * REPLAN_STAGGER_SECONDS
}

/// One planned path and the walker's progress along it.
#[derive(Debug)]
struct Route {
    /// Where the walker stood when planning, then every corner to the goal.
    points: Vec<Vec3>,
    /// Index of the corner being walked to.
    next: usize,
    closest_m: f32,
    stalled_s: f32,
}

impl Route {
    fn turn_to(&mut self, next: usize) {
        self.next = next;
        self.closest_m = f32::INFINITY;
        self.stalled_s = 0.0;
    }

    fn arrived(&self, position: Vec3) -> bool {
        self.next + 1 == self.points.len()
            && flat_distance(position, self.points[self.next]) <= CORNER_REACHED_M
    }

    /// Pass every corner the walker has already reached.
    fn advance(&mut self, position: Vec3) {
        while self.next + 1 < self.points.len()
            && flat_distance(position, self.points[self.next]) <= CORNER_REACHED_M
        {
            self.turn_to(self.next + 1);
        }
    }

    fn off_route(&self, position: Vec3) -> bool {
        let from = self.points[self.next - 1].xz();
        let leg = self.points[self.next].xz() - from;
        // A leg with no length leaves the walker's distance from its one point.
        let along = (position.xz() - from).dot(leg) / leg.length_squared().max(f32::EPSILON);
        position.xz().distance(from + leg * along.clamp(0.0, 1.0)) > OFF_ROUTE_M
    }

    fn stalled(&mut self, position: Vec3, delta_s: f32) -> bool {
        let distance = flat_distance(position, self.points[self.next]);
        if distance <= self.closest_m - PROGRESS_M {
            self.closest_m = distance;
            self.stalled_s = 0.0;
        } else {
            self.stalled_s += delta_s;
        }
        self.stalled_s >= STALL_SECONDS
    }
}

fn flat_distance(from: Vec3, to: Vec3) -> f32 {
    from.xz().distance(to.xz())
}

#[derive(Debug)]
struct Plan {
    area: AreaId,
    goal: Vec3,
    route: Result<Route, PathError>,
}

#[derive(Clone, Copy, Debug)]
struct PendingRequest {
    ticket: PathTicket,
    area: AreaId,
    start: Vec3,
    goal: Vec3,
    priority: PathPriority,
}

/// An actor's path: its corners and how far along them it is.
///
/// Path state is transient and never saved.
#[derive(Component, Debug)]
pub struct PathFollower {
    size: AgentSize,
    plan: Option<Plan>,
    pending: Option<PendingRequest>,
    /// Ticket dropped by [`Self::clear`] outside a queue-bearing system,
    /// forwarded to [`PathQueue::cancel_ticket`] on the next sync.
    cancelled: Option<PathTicket>,
    wait_s: f32,
    attempts: u32,
}

impl PathFollower {
    pub(crate) fn new(size: AgentSize) -> Self {
        Self {
            size,
            plan: None,
            pending: None,
            cancelled: None,
            wait_s: 0.0,
            attempts: 0,
        }
    }

    /// Forget the path and mark any pending request for cancellation,
    /// so the next call plans immediately without applying stale results.
    pub fn clear(&mut self) {
        self.plan = None;
        self.cancelled = self.pending.take().map(|req| req.ticket).or(self.cancelled);
        self.wait_s = 0.0;
    }

    /// Forward any cancellation left by [`Self::clear`] to `queue`.
    pub(crate) fn sync_cancellation(&mut self, queue: &mut PathQueue) {
        if let Some(ticket) = self.cancelled.take() {
            queue.cancel_ticket(ticket);
        }
    }

    /// Cancel any active request immediately in `queue` and forget the current plan.
    pub(crate) fn clear_in(&mut self, queue: &mut PathQueue) {
        self.clear();
        self.sync_cancellation(queue);
    }

    pub fn size(&self) -> AgentSize {
        self.size
    }

    /// Whether a path is held or a search is queued.
    pub(crate) fn is_following(&self) -> bool {
        self.plan.is_some() || self.pending.is_some()
    }

    /// Follow a queued path to `goal` (both ground positions), returning the next
    /// corner, arrival, [`FollowOutcome::Pending`] when waiting safely with no
    /// usable route, or [`FollowOutcome::Failed`] when the search failed.
    ///
    /// Call once per movement tick while the actor is walking.
    pub(crate) fn follow(
        &mut self,
        queue: &mut PathQueue,
        key: PathKey,
        area: AreaId,
        priority: PathPriority,
        position: Vec3,
        goal: Vec3,
        delta_s: f32,
        layout: Option<crate::world::WorldLayout>,
    ) -> FollowOutcome {
        self.sync_cancellation(queue);
        self.wait_s = (self.wait_s - delta_s).max(0.0);

        // Changing Areas invalidates both the held route and any pending request.
        if self.plan.as_ref().is_some_and(|plan| plan.area != area) {
            self.plan = None;
            self.wait_s = 0.0;
        }
        if let Some(pending) = self.pending {
            if pending.area != area {
                queue.cancel_ticket(pending.ticket);
                self.pending = None;
                self.wait_s = 0.0;
            }
        }

        // Poll our active ticket: apply completed routes, or clear missing/discarded
        // tickets (e.g. after a failed transfer cleared the queue) so we can resubmit.
        if let Some(pending) = self.pending {
            match queue.poll(key, pending.ticket, area, layout) {
                PollResult::Pending => {}
                PollResult::Missing => {
                    self.pending = None;
                    self.wait_s = 0.0;
                }
                PollResult::Completed(result) => {
                    self.pending = None;
                    self.wait_s = retry_delay_s(key.owner.to_bits(), self.attempts);
                    self.attempts = self.attempts.wrapping_add(1);
                    let route = match result {
                        PathResult::Ready {
                            goal: solved_goal,
                            mut corners,
                        } => {
                            if corners.is_empty() {
                                corners.push(solved_goal);
                            }
                            let mut route = Route {
                                points: std::iter::once(pending.start).chain(corners).collect(),
                                next: 0,
                                closest_m: f32::INFINITY,
                                stalled_s: 0.0,
                            };
                            route.turn_to(1);
                            route.advance(position);
                            Ok(route)
                        }
                        PathResult::Failed(error) => Err(error),
                    };
                    self.plan = Some(Plan {
                        area: pending.area,
                        goal: pending.goal,
                        route,
                    });
                }
            }
        }

        let (outdated, off_route, stalled) = match &mut self.plan {
            None => (true, false, false),
            Some(plan) => {
                let goal_moved = plan.goal.distance(goal) > GOAL_MOVED_M;
                match &mut plan.route {
                    Err(_) => (true, false, false),
                    Ok(route) => {
                        route.advance(position);
                        if route.arrived(position) {
                            (goal_moved, false, false)
                        } else {
                            let off = route.off_route(position);
                            let stall = route.stalled(position, delta_s);
                            (goal_moved || off || stall, off, stall)
                        }
                    }
                }
            }
        };

        let pending_superseded = self.pending.is_some_and(|pending| {
            pending.goal.distance(goal) > GOAL_MOVED_M || priority > pending.priority
        });

        let should_submit = if self.pending.is_some() {
            pending_superseded
        } else {
            outdated && self.wait_s <= 0.0
        };

        if should_submit {
            let ticket = queue.submit(
                key,
                PathRequest {
                    area,
                    size: self.size,
                    start: position,
                    goal,
                    priority,
                },
            );
            self.pending = Some(PendingRequest {
                ticket,
                area,
                start: position,
                goal,
                priority,
            });
        }

        match &self.plan {
            Some(Plan {
                route: Ok(route), ..
            }) => {
                if route.arrived(position) {
                    FollowOutcome::Arrived
                } else if (off_route || stalled) && self.pending.is_some() {
                    // Pushing off the leg or stalling against a blocker makes the old
                    // corner unsafe to force while a replacement search is queued.
                    FollowOutcome::Pending
                } else {
                    FollowOutcome::Corner(route.points[route.next])
                }
            }
            Some(Plan {
                route: Err(error), ..
            }) => FollowOutcome::Failed(*error),
            None => FollowOutcome::Pending,
        }
    }

    /// Where an actor whose origin is `ground_offset` above the floor heads next:
    /// the next corner of the path to `goal`, `None` while waiting safely for a
    /// queued search, or `Some(goal)` at the path's end or when no route exists.
    /// Both points are origins, and the answer is one too.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors follow() with ground offset"
    )]
    pub(crate) fn next_point(
        &mut self,
        queue: &mut PathQueue,
        key: PathKey,
        area: AreaId,
        priority: PathPriority,
        position: Vec3,
        goal: Vec3,
        ground_offset: f32,
        delta_s: f32,
        layout: Option<crate::world::WorldLayout>,
    ) -> Option<Vec3> {
        let offset = Vec3::Y * ground_offset;
        match self.follow(
            queue,
            key,
            area,
            priority,
            position - offset,
            goal - offset,
            delta_s,
            layout,
        ) {
            FollowOutcome::Corner(corner) => Some(corner + offset),
            FollowOutcome::Arrived | FollowOutcome::Failed(_) => Some(goal),
            FollowOutcome::Pending => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::queue::PathSlot, *};

    const TICK_S: f32 = 0.05;

    struct Walk {
        key: PathKey,
        queue: PathQueue,
        follower: PathFollower,
        plans: usize,
    }

    impl Walk {
        fn new() -> Self {
            Self::with_entity(1)
        }

        fn with_entity(raw: u32) -> Self {
            Self {
                key: PathKey::new(Entity::from_raw_u32(raw).expect("nonzero"), PathSlot::Route),
                queue: PathQueue::default(),
                follower: PathFollower::new(AgentSize::Humanoid),
                plans: 0,
            }
        }

        /// Step at `position` for `seconds`, planning a route round one corner.
        fn hold(&mut self, position: Vec3, goal: Vec3, seconds: f32) -> FollowOutcome {
            let mut outcome = FollowOutcome::Pending;
            let mut elapsed = 0.0;
            while elapsed <= seconds {
                outcome = self.follower.follow(
                    &mut self.queue,
                    self.key,
                    AreaId::NivalisBasin,
                    PathPriority::Routine,
                    position,
                    goal,
                    TICK_S,
                    None,
                );
                self.queue.dispatch_with(|request| {
                    self.plans += 1;
                    Ok(vec![Vec3::new(4.0, 0.0, 0.0), request.goal])
                });
                elapsed += TICK_S;
            }
            outcome
        }
    }

    #[test]
    fn follower_turns_at_corners_and_arrives() {
        let goal = Vec3::new(4.0, 0.0, 4.0);
        let corner = Vec3::new(4.0, 0.0, 0.0);
        let mut walk = Walk::new();
        // First call enqueues and waits safely; next tick consumes the route.
        assert_eq!(walk.hold(Vec3::ZERO, goal, 0.0), FollowOutcome::Pending);
        assert_eq!(
            walk.hold(Vec3::ZERO, goal, 0.0),
            FollowOutcome::Corner(corner)
        );
        assert_eq!(walk.hold(corner, goal, 0.0), FollowOutcome::Corner(goal));
        assert_eq!(
            walk.hold(goal, goal, STALL_SECONDS * 3.0),
            FollowOutcome::Arrived
        );
        assert_eq!(walk.plans, 1, "arriving is not a stall");
    }

    #[test]
    fn follower_replans_for_a_moved_goal_a_push_or_a_stall_at_a_limited_rate() {
        let goal = Vec3::new(4.0, 0.0, 4.0);
        let start = Vec3::ZERO;
        let settle = REPLAN_INTERVAL_SECONDS + REPLAN_STAGGER_SECONDS;
        for (case, position, new_goal, seconds) in [
            ("moved goal", start, goal + Vec3::X * 2.0, settle),
            ("pushed off the route", Vec3::Z * 3.0, goal, settle),
            ("stalled", start, goal, STALL_SECONDS + settle),
        ] {
            let mut walk = Walk::new();
            walk.hold(start, goal, TICK_S);
            assert_eq!(walk.plans, 1);
            walk.hold(position, new_goal, 0.0);
            assert_eq!(walk.plans, 1, "{case}: waits for the replan interval");
            walk.hold(position, new_goal, seconds);
            assert!(walk.plans > 1, "{case}: plans again");
        }

        let mut walk = Walk::new();
        walk.hold(start, goal, TICK_S);
        walk.hold(start + Vec3::X * 0.1, goal + Vec3::X * 0.1, settle);
        assert_eq!(walk.plans, 1, "small drift keeps the path");
    }

    #[test]
    fn follower_keeps_valid_route_on_goal_drift_but_waits_when_off_route_or_pending() {
        let mut walk = Walk::new();
        let goal = Vec3::new(4.0, 0.0, 4.0);
        let corner = Vec3::new(4.0, 0.0, 0.0);
        walk.hold(Vec3::ZERO, goal, TICK_S);
        assert_eq!(walk.plans, 1);

        // Wait out the replan cooldown while staying on route.
        let moved = goal + Vec3::X * 3.0;
        walk.queue.set_budget(0);
        let while_replanning = walk.hold(
            Vec3::ZERO,
            moved,
            REPLAN_INTERVAL_SECONDS + REPLAN_STAGGER_SECONDS,
        );
        assert_eq!(
            while_replanning,
            FollowOutcome::Corner(corner),
            "on-route follower keeps following its safe previous route while replan is pending"
        );

        // Pushing off-route while replan is pending waits safely instead of steering across a wall.
        let pushed = walk.hold(Vec3::Z * 3.0, moved, 0.0);
        assert_eq!(pushed, FollowOutcome::Pending);
    }

    #[test]
    fn follower_walks_to_the_goal_when_a_plan_has_no_corners() {
        let mut follower = PathFollower::new(AgentSize::Humanoid);
        let mut queue = PathQueue::default();
        let key = PathKey::new(Entity::from_raw_u32(1).expect("nz"), PathSlot::Route);
        let goal = Vec3::X * 0.1;
        for (position, expected) in [
            (Vec3::ZERO, FollowOutcome::Arrived),
            (Vec3::Z * 3.0, FollowOutcome::Corner(goal)),
        ] {
            follower.clear_in(&mut queue);
            assert_eq!(
                follower.follow(
                    &mut queue,
                    key,
                    AreaId::NivalisBasin,
                    PathPriority::Routine,
                    position,
                    goal,
                    TICK_S,
                    None
                ),
                FollowOutcome::Pending
            );
            queue.dispatch_with(|_| Ok(Vec::new()));
            let steered = follower.follow(
                &mut queue,
                key,
                AreaId::NivalisBasin,
                PathPriority::Routine,
                position,
                goal,
                TICK_S,
                None,
            );
            assert_eq!(steered, expected, "from {position}");
        }
    }

    #[test]
    fn follower_retries_a_missing_route_at_staggered_replan_rates() {
        let mut follower = PathFollower::new(AgentSize::Humanoid);
        let mut queue = PathQueue::default();
        let key = PathKey::new(Entity::from_raw_u32(1).expect("nz"), PathSlot::Route);
        let mut plans = 0;
        let ticks = 40;
        for tick in 0..ticks {
            let outcome = follower.follow(
                &mut queue,
                key,
                AreaId::NivalisBasin,
                PathPriority::Routine,
                Vec3::ZERO,
                Vec3::X,
                TICK_S,
                None,
            );
            queue.dispatch_with(|_| {
                plans += 1;
                Err(PathError::NoRoute)
            });
            if tick == 0 {
                assert_eq!(outcome, FollowOutcome::Pending);
            } else {
                assert_eq!(outcome, FollowOutcome::Failed(PathError::NoRoute));
            }
        }
        assert!(plans > 1, "retries");
        assert!(plans < ticks / 4, "not on every tick: {plans}");

        // Cohort retry delays are deterministic and spread across distinct values.
        let delays: std::collections::BTreeSet<u32> = (1..=32u64)
            .map(|seed| {
                az::SaturatingAs::saturating_as::<u32>((retry_delay_s(seed, 0) * 1000.0).round())
            })
            .collect();
        assert!(
            delays.len() > 4,
            "stagger should spread retry timings: {delays:?}"
        );
        for seed in 1..=32u64 {
            let delay = retry_delay_s(seed, 0);
            assert!(delay >= REPLAN_INTERVAL_SECONDS);
            assert!(delay < REPLAN_INTERVAL_SECONDS + REPLAN_STAGGER_SECONDS);
        }
    }

    #[test]
    fn follower_resubmits_after_queue_clear_and_keeps_submission_start() {
        let mut follower = PathFollower::new(AgentSize::Humanoid);
        let mut queue = PathQueue::with_budget(1);
        let key = PathKey::new(Entity::from_raw_u32(9).expect("nz"), PathSlot::Route);
        let start = Vec3::ZERO;
        let corner = Vec3::new(4.0, 0.0, 0.0);
        let goal = Vec3::new(4.0, 0.0, 4.0);

        // First request is queued, then cleared (as on a failed Area transfer).
        assert_eq!(
            follower.follow(
                &mut queue,
                key,
                AreaId::NivalisBasin,
                PathPriority::Routine,
                start,
                goal,
                TICK_S,
                None,
            ),
            FollowOutcome::Pending
        );
        queue.clear();
        assert_eq!(queue.pending_len(), 0);

        // Unchanged goal and priority must resubmit instead of stranding forever.
        assert_eq!(
            follower.follow(
                &mut queue,
                key,
                AreaId::NivalisBasin,
                PathPriority::Routine,
                start,
                goal,
                TICK_S,
                None,
            ),
            FollowOutcome::Pending
        );
        assert_eq!(queue.pending_len(), 1);
        queue.dispatch_with(|_| Ok(vec![corner, goal]));

        // Even if the actor moved slightly while waiting, the route starts from
        // the submitted start point, so the first leg remains anchored there.
        let drifted = Vec3::new(0.0, 0.0, 0.3);
        assert_eq!(
            follower.follow(
                &mut queue,
                key,
                AreaId::NivalisBasin,
                PathPriority::Routine,
                drifted,
                goal,
                TICK_S,
                None,
            ),
            FollowOutcome::Corner(corner)
        );
        let route = match &follower.plan {
            Some(Plan {
                route: Ok(route), ..
            }) => route,
            other => panic!("expected ready route, got {other:?}"),
        };
        assert_eq!(route.points[0], start);
    }
}
