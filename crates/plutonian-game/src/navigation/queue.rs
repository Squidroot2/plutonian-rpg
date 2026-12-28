//! Shared per-fixed-tick budget, priority queue, and invalidation for follower path searches.
//!
//! Runtime [`PathFollower`](super::follow::PathFollower) searches submit through [`PathQueue`];
//! [`dispatch_path_requests`] drains up to the configured budget once per fixed tick in
//! `FixedPostUpdate`. Direct validation queries keep using
//! [`Navigation::find_path`](super::query::Navigation::find_path).

use super::{
    query::{Navigation, PathError},
    size::AgentSize,
};
use crate::{
    GameState,
    combat::Dead,
    workload::{Counter, count},
    world::{AreaId, WorldLayout},
};
use bevy::{platform::collections::HashMap, prelude::*};

/// Default maximum runtime follower path searches executed per fixed tick.
///
/// Chosen from the pre-#1171 measured `path-requests-30` and `distant-500` costs (see
/// `docs/contributing/population_baseline.md`): caps per-tick search work well
/// under the 15.625 ms fixed step while draining synchronized bursts within a few ticks.
pub const DEFAULT_SEARCHES_PER_TICK: usize = 8;

const PRIORITY_COUNT: usize = 3;
/// Number of low-priority slots reserved when any waiting request exceeds its wait bound.
const MIN_FAIRNESS_SLOTS: usize = 1;

/// Urgency tier for runtime follower path searches.
///
/// Higher tiers run before lower tiers while waiting lower-priority requests
/// still progress once they age past [`Self::max_wait_ticks`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PathPriority {
    /// Ambient or routine civilian travel away from immediate combat.
    #[default]
    Routine = 0,
    /// Observable movement such as civilians returning after flight or quest walks home.
    Observable = 1,
    /// Active combat pursuit, search, or guard chase.
    Combat = 2,
}

impl PathPriority {
    const fn index(self) -> usize {
        match self {
            Self::Routine => 0,
            Self::Observable => 1,
            Self::Combat => 2,
        }
    }

    /// Ticks a request of this tier may wait before becoming eligible for
    /// starvation-prevention fairness slots.
    pub const fn max_wait_ticks(self) -> u64 {
        match self {
            Self::Routine => 16,
            Self::Observable => 8,
            Self::Combat => 0,
        }
    }
}

/// Identifies which follower component on an entity owns a queued request.
///
/// Keeps cancellation scoped to one component even when an entity carries
/// multiple followers (for example both `NpcRoute` and `FleeState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PathSlot {
    Return,
    Route,
    Flee,
    Homebound,
}

/// Key uniquely identifying one runtime [`PathFollower`](super::follow::PathFollower).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PathKey {
    pub(crate) owner: Entity,
    pub(crate) slot: PathSlot,
}

impl PathKey {
    pub(crate) const fn new(owner: Entity, slot: PathSlot) -> Self {
        Self { owner, slot }
    }
}

/// Opaque ticket distinguishing successive requests from the same follower.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PathTicket(u64);

/// Parameters for one queued path query.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PathRequest {
    pub(crate) area: AreaId,
    pub(crate) size: AgentSize,
    pub(crate) start: Vec3,
    pub(crate) goal: Vec3,
    pub(crate) priority: PathPriority,
}

/// Result of polling an active ticket from [`PathQueue`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PollResult {
    /// Still queued for dispatch on an upcoming tick.
    Pending,
    /// Search completed and matched the expected ticket, Area, and layout.
    Completed(PathResult),
    /// Request was cleared (e.g. failed transfer), cancelled, or discarded as mismatched.
    Missing,
}

/// Completed outcome for a [`PathTicket`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PathResult {
    Ready { goal: Vec3, corners: Vec<Vec3> },
    Failed(PathError),
}

/// Queue diagnostics collected over a session (transient, never saved).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathQueueStats {
    /// Largest number of pending requests seen at dispatch time.
    pub peak_depth: usize,
    /// Number of searches executed on the most recent fixed tick.
    pub last_dispatched: usize,
    /// Total searches executed.
    pub completed: u64,
    /// Total requests cancelled before dispatch or discarded as stale.
    pub invalidated: u64,
    /// Total pending requests replaced in place by a newer goal for the same slot.
    pub coalesced: u64,
    /// Completed requests by priority (`[Routine, Observable, Combat]`).
    pub completed_by_priority: [u64; PRIORITY_COUNT],
    /// Maximum wait in fixed ticks observed at dispatch, by priority.
    pub max_wait_ticks_by_priority: [u64; PRIORITY_COUNT],
    /// Total wait in fixed ticks accumulated at dispatch, by priority.
    pub total_wait_ticks_by_priority: [u64; PRIORITY_COUNT],
    /// Searches dispatched through a starvation-prevention fairness slot.
    pub fairness_dispatches: u64,
}

impl PathQueueStats {
    pub const fn completed_for(&self, priority: PathPriority) -> u64 {
        self.completed_by_priority[priority.index()]
    }
}

#[derive(Clone, Debug)]
struct QueuedEntry {
    ticket: PathTicket,
    key: PathKey,
    request: PathRequest,
    enqueued_tick: u64,
    /// Monotonic submission order used for deterministic FIFO tie-breaking.
    seq: u64,
}

struct CompletedEntry {
    ticket: PathTicket,
    area: AreaId,
    layout: Option<WorldLayout>,
    result: PathResult,
}

/// One request popped by [`PathQueue::pop_next_batch`], ready to execute.
#[derive(Clone, Debug)]
pub(crate) struct DispatchedRequest {
    pub(crate) ticket: PathTicket,
    pub(crate) key: PathKey,
    pub(crate) request: PathRequest,
    wait_ticks: u64,
    fairness: bool,
}

/// Shared, tunable per-fixed-tick pathfinding request queue.
///
/// Transient runtime state: never saved and cleared on load or Area transfer.
#[derive(Resource)]
pub struct PathQueue {
    budget: usize,
    tick: u64,
    next_ticket: u64,
    next_seq: u64,
    pending: Vec<QueuedEntry>,
    /// Active ticket for each live `(owner, slot)` for O(1) presence/ticket lookup;
    /// coalescing updates the matching entry in `pending`.
    pending_by_key: HashMap<PathKey, PathTicket>,
    completed: HashMap<PathKey, CompletedEntry>,
    stats: PathQueueStats,
}

impl Default for PathQueue {
    fn default() -> Self {
        Self::with_budget(DEFAULT_SEARCHES_PER_TICK)
    }
}

impl PathQueue {
    pub fn with_budget(max_searches_per_tick: usize) -> Self {
        Self {
            budget: max_searches_per_tick,
            tick: 0,
            next_ticket: 1,
            next_seq: 1,
            pending: Vec::new(),
            pending_by_key: HashMap::default(),
            completed: HashMap::default(),
            stats: PathQueueStats::default(),
        }
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Tune the maximum number of follower searches executed per fixed tick.
    pub fn set_budget(&mut self, max_searches_per_tick: usize) {
        self.budget = max_searches_per_tick;
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn stats(&self) -> PathQueueStats {
        self.stats
    }

    /// Reset diagnostics without altering queued entries.
    pub fn reset_stats(&mut self) {
        self.stats = PathQueueStats::default();
    }

    /// Enqueue or coalesce a request for `key`, returning the new matching ticket.
    ///
    /// Any previously completed result for `key` is discarded immediately so a
    /// stale route can never be applied after a new target is requested.
    pub(crate) fn submit(&mut self, key: PathKey, request: PathRequest) -> PathTicket {
        if self.completed.remove(&key).is_some() {
            self.record_invalidation();
        }
        let ticket = PathTicket(self.next_ticket);
        self.next_ticket = self.next_ticket.wrapping_add(1);
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);

        if self.pending_by_key.contains_key(&key) {
            if let Some(existing) = self.pending.iter_mut().find(|entry| entry.key == key) {
                // Keep the older enqueue time so a moving target cannot starve itself.
                existing.ticket = ticket;
                existing.request = request;
                existing.seq = seq;
                self.pending_by_key.insert(key, ticket);
                self.stats.coalesced += 1;
                count(Counter::RoutesCoalesced);
                return ticket;
            }
        }

        self.pending_by_key.insert(key, ticket);
        self.pending.push(QueuedEntry {
            ticket,
            key,
            request,
            enqueued_tick: self.tick,
            seq,
        });
        ticket
    }

    /// Poll `key` for `ticket`, checking `area` and `layout` on completed entries.
    ///
    /// Returns [`PollResult::Pending`] while queued, [`PollResult::Completed`] on a
    /// matching result, or [`PollResult::Missing`] when the request was cleared,
    /// cancelled, or discarded due to a mismatch (so the caller can resubmit).
    pub(crate) fn poll(
        &mut self,
        key: PathKey,
        ticket: PathTicket,
        area: AreaId,
        layout: Option<WorldLayout>,
    ) -> PollResult {
        if let Some(entry) = self.completed.remove(&key) {
            let layout_matches = match (entry.layout, layout) {
                (Some(expected), Some(current)) => expected == current,
                _ => true,
            };
            return if entry.ticket == ticket && entry.area == area && layout_matches {
                PollResult::Completed(entry.result)
            } else {
                self.record_invalidation();
                PollResult::Missing
            };
        }
        if self.pending_by_key.get(&key) == Some(&ticket) {
            PollResult::Pending
        } else {
            PollResult::Missing
        }
    }

    /// Cancel a specific ticket if it is still pending or completed.
    pub(crate) fn cancel_ticket(&mut self, ticket: PathTicket) {
        let mut removed = false;
        if let Some(index) = self.pending.iter().position(|entry| entry.ticket == ticket) {
            let entry = self.pending.swap_remove(index);
            if self.pending_by_key.get(&entry.key) == Some(&ticket) {
                self.pending_by_key.remove(&entry.key);
            }
            removed = true;
        }
        let matching_key = self
            .completed
            .iter()
            .find_map(|(&key, entry)| (entry.ticket == ticket).then_some(key));
        if let Some(key) = matching_key {
            self.completed.remove(&key);
            removed = true;
        }
        if removed {
            self.record_invalidation();
        }
    }

    /// Cancel every pending and completed request owned by `entity`.
    pub fn cancel_entity(&mut self, entity: Entity) {
        let before_pending = self.pending.len();
        self.pending.retain(|entry| {
            let keep = entry.key.owner != entity;
            if !keep {
                self.pending_by_key.remove(&entry.key);
            }
            keep
        });
        let dropped_pending = before_pending - self.pending.len();

        let before_completed = self.completed.len();
        self.completed.retain(|key, _| key.owner != entity);
        let dropped_completed = before_completed - self.completed.len();

        self.record_invalidations(dropped_pending + dropped_completed);
    }

    /// Cancel any pending or completed request for one `(entity, slot)`.
    pub(crate) fn cancel_key(&mut self, key: PathKey) {
        let mut dropped = 0usize;
        if self.pending_by_key.remove(&key).is_some() {
            let before = self.pending.len();
            self.pending.retain(|entry| entry.key != key);
            dropped += before - self.pending.len();
        }
        if self.completed.remove(&key).is_some() {
            dropped += 1;
        }
        self.record_invalidations(dropped);
    }

    /// Drop every pending and completed request (on Area transfer, load, or session reset).
    pub fn clear(&mut self) {
        let dropped = self.pending.len() + self.completed.len();
        self.pending.clear();
        self.pending_by_key.clear();
        self.completed.clear();
        self.record_invalidations(dropped);
    }

    /// Pop up to [`Self::budget`] requests for the current tick, record peak depth,
    /// and advance the internal tick counter.
    ///
    /// Serves starvation-eligible requests (waited `>= max_wait_ticks`) via reserved
    /// fairness slots first, then fills remaining capacity by priority descending and
    /// `(enqueued_tick, seq)` ascending.
    pub(crate) fn pop_next_batch(&mut self) -> Vec<DispatchedRequest> {
        let depth = self.pending.len();
        self.stats.peak_depth = self.stats.peak_depth.max(depth);
        let current_tick = self.tick;
        self.tick = self.tick.wrapping_add(1);

        let limit = self.budget.min(depth);
        if limit == 0 {
            self.stats.last_dispatched = 0;
            return Vec::new();
        }

        let mut batch = Vec::with_capacity(limit);
        let fairness_cap = if limit == 1 {
            1
        } else {
            (limit / 4).max(MIN_FAIRNESS_SLOTS)
        };

        // Reserve fairness slots for lower-priority requests past their wait bound.
        let mut fairness_used = 0usize;
        while fairness_used < fairness_cap && batch.len() < limit {
            let Some(index) = self.next_starved_index(current_tick) else {
                break;
            };
            let entry = self.pending.swap_remove(index);
            self.pending_by_key.remove(&entry.key);
            batch.push(DispatchedRequest {
                ticket: entry.ticket,
                key: entry.key,
                request: entry.request,
                wait_ticks: current_tick.saturating_sub(entry.enqueued_tick),
                fairness: true,
            });
            fairness_used += 1;
        }

        // Fill remaining capacity by priority descending, then FIFO (enqueued_tick, seq).
        while batch.len() < limit {
            let Some(index) = self.next_priority_index() else {
                break;
            };
            let entry = self.pending.swap_remove(index);
            self.pending_by_key.remove(&entry.key);
            batch.push(DispatchedRequest {
                ticket: entry.ticket,
                key: entry.key,
                request: entry.request,
                wait_ticks: current_tick.saturating_sub(entry.enqueued_tick),
                fairness: false,
            });
        }

        self.stats.last_dispatched = batch.len();
        batch
    }

    /// Record the result of executing one dispatched request.
    pub(crate) fn finish(
        &mut self,
        dispatched: &DispatchedRequest,
        layout: Option<WorldLayout>,
        result: PathResult,
    ) {
        let bucket = dispatched.request.priority.index();
        self.stats.completed += 1;
        self.stats.completed_by_priority[bucket] += 1;
        self.stats.max_wait_ticks_by_priority[bucket] =
            self.stats.max_wait_ticks_by_priority[bucket].max(dispatched.wait_ticks);
        self.stats.total_wait_ticks_by_priority[bucket] += dispatched.wait_ticks;
        if dispatched.fairness {
            self.stats.fairness_dispatches += 1;
        }
        // Only publish the result if a newer request for the same slot was not queued meanwhile.
        if self.pending_by_key.contains_key(&dispatched.key) {
            self.record_invalidation();
            return;
        }
        if self.completed.contains_key(&dispatched.key) {
            self.record_invalidation();
        }
        self.completed.insert(
            dispatched.key,
            CompletedEntry {
                ticket: dispatched.ticket,
                area: dispatched.request.area,
                layout,
                result,
            },
        );
    }

    /// Execute one fixed tick's budgeted batch using `search`.
    ///
    /// Useful for unit tests that exercise [`PathQueue`] without a full Bevy `App`.
    #[cfg(test)]
    pub(crate) fn dispatch_with(
        &mut self,
        mut search: impl FnMut(&PathRequest) -> Result<Vec<Vec3>, PathError>,
    ) -> usize {
        let batch = self.pop_next_batch();
        let count = batch.len();
        for item in batch {
            let result = match search(&item.request) {
                Ok(corners) => PathResult::Ready {
                    goal: item.request.goal,
                    corners,
                },
                Err(error) => PathResult::Failed(error),
            };
            self.finish(&item, None, result);
        }
        count
    }

    fn next_starved_index(&self, current_tick: u64) -> Option<usize> {
        self.pending
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.request.priority != PathPriority::Combat
                    && current_tick.saturating_sub(entry.enqueued_tick)
                        >= entry.request.priority.max_wait_ticks()
            })
            .min_by_key(|(_, entry)| {
                (
                    entry.enqueued_tick,
                    std::cmp::Reverse(entry.request.priority),
                    entry.seq,
                )
            })
            .map(|(index, _)| index)
    }

    fn next_priority_index(&self) -> Option<usize> {
        self.pending
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| {
                (
                    std::cmp::Reverse(entry.request.priority),
                    entry.enqueued_tick,
                    entry.seq,
                )
            })
            .map(|(index, _)| index)
    }

    fn record_invalidation(&mut self) {
        self.stats.invalidated += 1;
        count(Counter::RoutesInvalidated);
    }

    fn record_invalidations(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        let added = u64::try_from(n).expect("queue size fits in u64");
        self.stats.invalidated += added;
        for _ in 0..n {
            count(Counter::RoutesInvalidated);
        }
    }
}

/// Registers the shared [`PathQueue`], its per-tick dispatcher, and lifecycle invalidations.
pub(crate) struct PathQueuePlugin;

impl Plugin for PathQueuePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PathQueue>()
            .add_observer(cancel_on_death)
            .add_systems(OnEnter(GameState::Loading), clear_queue)
            .add_systems(OnEnter(GameState::Transferring), clear_queue)
            .add_systems(
                FixedPostUpdate,
                dispatch_path_requests.run_if(in_state(GameState::Playing)),
            );
    }
}

fn cancel_on_death(event: On<Add<Dead>>, mut queue: ResMut<PathQueue>) {
    queue.cancel_entity(event.entity);
}

fn clear_queue(mut queue: ResMut<PathQueue>) {
    queue.clear();
}

/// Cancel requests belonging to one component slot when that component is removed or despawned.
pub(crate) fn cancel_slot_on_remove<C: Component>(
    slot: PathSlot,
) -> impl Fn(On<Remove<C>>, ResMut<PathQueue>) {
    move |event: On<Remove<C>>, mut queue: ResMut<PathQueue>| {
        queue.cancel_key(PathKey::new(event.entity, slot));
    }
}

/// Drains up to [`PathQueue::budget`] queued requests once per fixed tick.
pub(crate) fn dispatch_path_requests(navigation: Navigation, mut queue: ResMut<PathQueue>) {
    let layout = navigation.layout();
    let batch = queue.pop_next_batch();
    for item in batch {
        let req = &item.request;
        let result = match navigation.find_path(req.area, req.size, req.start, req.goal) {
            Ok(corners) => PathResult::Ready {
                goal: req.goal,
                corners,
            },
            Err(error) => PathResult::Failed(error),
        };
        queue.finish(&item, Some(layout), result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(priority: PathPriority, goal_x: f32) -> PathRequest {
        PathRequest {
            area: AreaId::NivalisBasin,
            size: AgentSize::Humanoid,
            start: Vec3::ZERO,
            goal: Vec3::new(goal_x, 0.0, 0.0),
            priority,
        }
    }

    #[test]
    fn synchronized_burst_respects_budget_every_tick_and_records_stats() {
        let mut queue = PathQueue::with_budget(4);
        let entities: Vec<Entity> = (0..10)
            .map(|idx| Entity::from_raw_u32(idx + 1).expect("nonzero entity index"))
            .collect();
        let tickets: Vec<(PathKey, PathTicket)> = entities
            .iter()
            .enumerate()
            .map(|(idx, &owner)| {
                let key = PathKey::new(owner, PathSlot::Route);
                let ticket = queue.submit(
                    key,
                    req(
                        PathPriority::Routine,
                        f32::from(u8::try_from(idx).expect("small index")),
                    ),
                );
                (key, ticket)
            })
            .collect();

        let mut per_tick = Vec::new();
        while queue.pending_len() > 0 {
            per_tick.push(queue.dispatch_with(|_| Ok(vec![Vec3::X])));
        }
        assert_eq!(per_tick, vec![4, 4, 2]);
        let stats = queue.stats();
        assert_eq!(stats.peak_depth, 10);
        assert_eq!(stats.completed, 10);
        assert_eq!(stats.completed_by_priority, [10, 0, 0]);
        assert_eq!(stats.max_wait_ticks_by_priority[0], 2);
        assert_eq!(stats.total_wait_ticks_by_priority[0], 8);
        assert_eq!(stats.invalidated, 0);
        for (key, ticket) in tickets {
            assert!(matches!(
                queue.poll(key, ticket, AreaId::NivalisBasin, None),
                PollResult::Completed(_)
            ));
        }
    }

    #[test]
    fn sustained_urgent_arrivals_never_starve_waiting_lower_priority_requests() {
        let mut queue = PathQueue::with_budget(2);
        let waiting_entity = Entity::from_raw_u32(1).expect("nonzero entity");
        let waiting_key = PathKey::new(waiting_entity, PathSlot::Route);
        let waiting_ticket = queue.submit(waiting_key, req(PathPriority::Routine, 10.0));

        let mut served_waiting = false;
        let max_ticks = PathPriority::Routine.max_wait_ticks() + 4;
        for tick in 0..max_ticks {
            // Two new urgent combat requests arrive every tick — matching the full budget.
            for offset in 0..2u32 {
                let raw = 100 + u32::try_from(tick).expect("small") * 2 + offset;
                let key = PathKey::new(
                    Entity::from_raw_u32(raw).expect("nonzero"),
                    PathSlot::Return,
                );
                queue.submit(key, req(PathPriority::Combat, 1.0));
            }
            queue.dispatch_with(|_| Ok(vec![Vec3::X]));
            if matches!(
                queue.poll(waiting_key, waiting_ticket, AreaId::NivalisBasin, None),
                PollResult::Completed(_)
            ) {
                served_waiting = true;
                break;
            }
        }
        assert!(
            served_waiting,
            "a waiting Routine request must still be served under sustained Combat load"
        );
        let stats = queue.stats();
        assert!(stats.fairness_dispatches >= 1);
        assert!(stats.completed_by_priority[PathPriority::Combat.index()] > 0);
        assert_eq!(
            stats.completed_by_priority[PathPriority::Routine.index()],
            1
        );
    }

    #[test]
    fn priority_orders_combat_before_observable_before_routine() {
        let mut queue = PathQueue::with_budget(1);
        let routine = PathKey::new(Entity::from_raw_u32(1).expect("nz"), PathSlot::Route);
        let observable = PathKey::new(Entity::from_raw_u32(2).expect("nz"), PathSlot::Flee);
        let combat = PathKey::new(Entity::from_raw_u32(3).expect("nz"), PathSlot::Return);

        let t_routine = queue.submit(routine, req(PathPriority::Routine, 1.0));
        let t_obs = queue.submit(observable, req(PathPriority::Observable, 2.0));
        let t_combat = queue.submit(combat, req(PathPriority::Combat, 3.0));

        let mut order = Vec::new();
        while queue.pending_len() > 0 {
            queue.dispatch_with(|request| {
                order.push(request.priority);
                Ok(vec![request.goal])
            });
        }
        assert_eq!(
            order,
            vec![
                PathPriority::Combat,
                PathPriority::Observable,
                PathPriority::Routine
            ]
        );
        assert!(matches!(
            queue.poll(combat, t_combat, AreaId::NivalisBasin, None),
            PollResult::Completed(_)
        ));
        assert!(matches!(
            queue.poll(observable, t_obs, AreaId::NivalisBasin, None),
            PollResult::Completed(_)
        ));
        assert!(matches!(
            queue.poll(routine, t_routine, AreaId::NivalisBasin, None),
            PollResult::Completed(_)
        ));
    }

    #[test]
    fn coalescing_cancellation_and_area_mismatch_invalidate_old_results() {
        let mut queue = PathQueue::with_budget(4);
        let entity = Entity::from_raw_u32(7).expect("nz");
        let key = PathKey::new(entity, PathSlot::Return);

        let first = queue.submit(key, req(PathPriority::Combat, 1.0));
        let second = queue.submit(key, req(PathPriority::Combat, 5.0));
        assert_ne!(first, second);
        assert_eq!(queue.pending_len(), 1, "superseded request coalesced");
        assert_eq!(queue.stats().coalesced, 1);

        queue.dispatch_with(|request| Ok(vec![request.goal]));
        assert_eq!(
            queue.poll(key, first, AreaId::NivalisBasin, None),
            PollResult::Missing,
            "old ticket must not read newer result"
        );
        assert_eq!(queue.stats().invalidated, 1);

        let third = queue.submit(key, req(PathPriority::Combat, 9.0));
        queue.dispatch_with(|request| Ok(vec![request.goal]));
        assert_eq!(
            queue.poll(key, third, AreaId::OldRelay, None),
            PollResult::Missing,
            "result from another AreaId must be discarded"
        );

        let fourth = queue.submit(key, req(PathPriority::Combat, 12.0));
        queue.cancel_entity(entity);
        assert_eq!(queue.pending_len(), 0);
        assert_eq!(
            queue.poll(key, fourth, AreaId::NivalisBasin, None),
            PollResult::Missing,
            "cancelled ticket reports Missing so callers never wait forever"
        );
        queue.dispatch_with(|request| Ok(vec![request.goal]));
        assert_eq!(
            queue.poll(key, fourth, AreaId::NivalisBasin, None),
            PollResult::Missing
        );

        let fifth = queue.submit(key, req(PathPriority::Combat, 15.0));
        assert_eq!(
            queue.poll(key, fifth, AreaId::NivalisBasin, None),
            PollResult::Pending
        );
        queue.clear();
        assert_eq!(
            queue.poll(key, fifth, AreaId::NivalisBasin, None),
            PollResult::Missing,
            "cleared queue reports Missing so callers resubmit after failed transfer"
        );
    }
}
