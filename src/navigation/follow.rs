//! Holding a path between frames and deciding when to plan it again.

use super::{
    query::{Navigation, PathError},
    size::AgentSize,
};
use crate::world::Area;
use bevy::prelude::*;

/// The shortest time between two plans for one follower.
pub(crate) const REPLAN_INTERVAL_SECONDS: f32 = 0.5;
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
    goal: Vec3,
    route: Result<Route, PathError>,
}

/// An actor's path: its corners and how far along them it is.
///
/// Path state is transient and never saved.
#[derive(Component, Debug)]
pub(crate) struct PathFollower {
    size: AgentSize,
    plan: Option<Plan>,
    wait_s: f32,
}

impl PathFollower {
    pub(crate) fn new(size: AgentSize) -> Self {
        Self {
            size,
            plan: None,
            wait_s: 0.0,
        }
    }

    /// Forget the path, so the next call plans immediately.
    pub(crate) fn clear(&mut self) {
        self.plan = None;
        self.wait_s = 0.0;
    }

    /// Where an actor whose origin is `ground_offset` above the floor heads next:
    /// the next corner of the path to `goal`,
    /// or `goal` itself at the path's end or with no route.
    /// Both points are origins, and the answer is one too.
    ///
    /// Call as for [`Self::follow`].
    pub(crate) fn next_point(
        &mut self,
        navigation: &Navigation,
        area: Area,
        position: Vec3,
        goal: Vec3,
        ground_offset: f32,
        delta_s: f32,
    ) -> Vec3 {
        let offset = Vec3::Y * ground_offset;
        self.follow(navigation, area, position - offset, goal - offset, delta_s)
            .ok()
            .flatten()
            .map_or(goal, |corner| corner + offset)
    }

    #[cfg(test)]
    pub(crate) fn size(&self) -> AgentSize {
        self.size
    }

    /// Whether a path is held.
    #[cfg(test)]
    pub(crate) fn is_following(&self) -> bool {
        self.plan.is_some()
    }

    /// The corner to set as the movement destination, or `None` on arrival.
    ///
    /// Call once per movement tick while the actor is walking.
    /// `position` and `goal` are ground positions, as for [`Navigation::find_path`].
    pub(crate) fn follow(
        &mut self,
        navigation: &Navigation,
        area: Area,
        position: Vec3,
        goal: Vec3,
        delta_s: f32,
    ) -> Result<Option<Vec3>, PathError> {
        let size = self.size;
        self.steer(position, goal, delta_s, || {
            navigation.find_path(area, size, position, goal)
        })
    }

    fn steer(
        &mut self,
        position: Vec3,
        goal: Vec3,
        delta_s: f32,
        find_path: impl FnOnce() -> Result<Vec<Vec3>, PathError>,
    ) -> Result<Option<Vec3>, PathError> {
        self.wait_s = (self.wait_s - delta_s).max(0.0);
        let outdated = match &mut self.plan {
            None => true,
            Some(plan) => {
                plan.goal.distance(goal) > GOAL_MOVED_M
                    || match &mut plan.route {
                        Err(_) => true,
                        Ok(route) => {
                            route.advance(position);
                            !route.arrived(position)
                                && (route.off_route(position) || route.stalled(position, delta_s))
                        }
                    }
            }
        };
        if outdated && self.wait_s <= 0.0 {
            self.wait_s = REPLAN_INTERVAL_SECONDS;
            let route = find_path().map(|mut corners| {
                // A route always has a leg to walk.
                if corners.is_empty() {
                    corners.push(goal);
                }
                let mut route = Route {
                    points: std::iter::once(position).chain(corners).collect(),
                    next: 0,
                    closest_m: f32::INFINITY,
                    stalled_s: 0.0,
                };
                route.turn_to(1);
                route.advance(position);
                route
            });
            self.plan = Some(Plan { goal, route });
        }
        let plan = self
            .plan
            .as_ref()
            .expect("a follower without a plan is outdated and has no wait");
        match &plan.route {
            Err(error) => Err(*error),
            Ok(route) => Ok((!route.arrived(position)).then(|| route.points[route.next])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK_S: f32 = 0.05;

    struct Walk {
        follower: PathFollower,
        plans: usize,
    }

    impl Walk {
        fn new() -> Self {
            Self {
                follower: PathFollower::new(AgentSize::Humanoid),
                plans: 0,
            }
        }

        /// Stand at `position` for `seconds`, planning a route round one corner.
        fn hold(&mut self, position: Vec3, goal: Vec3, seconds: f32) -> Option<Vec3> {
            let mut next = None;
            let mut elapsed = 0.0;
            while elapsed <= seconds {
                next = self
                    .follower
                    .steer(position, goal, TICK_S, || {
                        self.plans += 1;
                        Ok(vec![Vec3::new(4.0, 0.0, 0.0), goal])
                    })
                    .expect("the planner finds a route");
                elapsed += TICK_S;
            }
            next
        }
    }

    #[test]
    fn follower_turns_at_corners_and_arrives() {
        let goal = Vec3::new(4.0, 0.0, 4.0);
        let corner = Vec3::new(4.0, 0.0, 0.0);
        let mut walk = Walk::new();
        assert_eq!(walk.hold(Vec3::ZERO, goal, 0.0), Some(corner));
        assert_eq!(walk.hold(corner, goal, 0.0), Some(goal));
        assert_eq!(walk.hold(goal, goal, STALL_SECONDS * 3.0), None);
        assert_eq!(walk.plans, 1, "arriving is not a stall");
    }

    #[test]
    fn follower_replans_for_a_moved_goal_a_push_or_a_stall_at_a_limited_rate() {
        let goal = Vec3::new(4.0, 0.0, 4.0);
        let start = Vec3::ZERO;
        let settle = REPLAN_INTERVAL_SECONDS;
        for (case, position, new_goal, seconds) in [
            ("moved goal", start, goal + Vec3::X * 2.0, settle),
            ("pushed off the route", Vec3::Z * 3.0, goal, settle),
            ("stalled", start, goal, STALL_SECONDS + settle),
        ] {
            let mut walk = Walk::new();
            walk.hold(start, goal, 0.0);
            walk.hold(position, new_goal, 0.0);
            assert_eq!(walk.plans, 1, "{case}: waits for the replan interval");
            walk.hold(position, new_goal, seconds);
            assert!(walk.plans > 1, "{case}: plans again");
        }

        let mut walk = Walk::new();
        walk.hold(start, goal, 0.0);
        walk.hold(start + Vec3::X * 0.1, goal + Vec3::X * 0.1, settle);
        assert_eq!(walk.plans, 1, "small drift keeps the path");
    }

    #[test]
    fn follower_walks_to_the_goal_when_a_plan_has_no_corners() {
        let mut follower = PathFollower::new(AgentSize::Humanoid);
        let goal = Vec3::X * 0.1;
        for (position, next) in [(Vec3::ZERO, None), (Vec3::Z * 3.0, Some(goal))] {
            let steered = follower.steer(position, goal, TICK_S, || Ok(Vec::new()));
            assert_eq!(steered, Ok(next), "from {position}");
        }
    }

    #[test]
    fn follower_retries_a_missing_route_at_the_replan_rate() {
        let mut follower = PathFollower::new(AgentSize::Humanoid);
        let mut plans = 0;
        let ticks = 40;
        for _ in 0..ticks {
            let next = follower.steer(Vec3::ZERO, Vec3::X, TICK_S, || {
                plans += 1;
                Err(PathError::NoRoute)
            });
            assert_eq!(next, Err(PathError::NoRoute));
        }
        assert!(plans > 1, "retries");
        assert!(plans < ticks / 4, "not on every tick: {plans}");
    }
}
