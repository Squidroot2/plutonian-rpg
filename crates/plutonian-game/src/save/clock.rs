use super::*;

/// Days in the Plutonian week, in fixed order.
///
/// Named after Pluto and its five moons. Every weekday has equal standing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, VariantArray)]
pub enum Weekday {
    Pluna,
    Chara,
    Stygia,
    Kerros,
    Nix,
    Hydra,
}

impl Weekday {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pluna => "Pluna",
            Self::Chara => "Chara",
            Self::Stygia => "Stygia",
            Self::Kerros => "Kerros",
            Self::Nix => "Nix",
            Self::Hydra => "Hydra",
        }
    }

    pub(crate) fn from_day(day: u32) -> Self {
        let count = u32::try_from(Self::VARIANTS.len()).expect("weekday count fits in u32");
        let index = usize::try_from(day % count).expect("weekday index fits in usize");
        Self::VARIANTS[index]
    }
}

/// Calendar date derived from a zero-based stored game day
/// (`RespawnClock::day()` or `SavedWorld.day`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlutonianDate {
    pub weekday: Weekday,
    /// One-based day count across weeks, widened so `u32::MAX` never overflows.
    pub day_number: u64,
}

impl PlutonianDate {
    pub fn from_day(day: u32) -> Self {
        Self {
            weekday: Weekday::from_day(day),
            day_number: u64::from(day) + 1,
        }
    }
}

impl std::fmt::Display for PlutonianDate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} · Day {}", self.weekday.name(), self.day_number)
    }
}

/// The active run's clock, distinct from the checkpoint until the next save.
#[derive(Resource, Clone, Default)]
pub struct RespawnClock {
    pub(super) day: u32,
    /// The day each Area last had a kill that renewal counts, by Area.
    /// Areas with no entry have had no such kill.
    pub(super) last_kill_days: std::collections::BTreeMap<AreaId, u32>,
    /// The day each renewing pickup was last gathered, by stable pickup
    /// ID. Pickups with no entry are present or were never gathered;
    /// one-time pickups never gain an entry.
    pub(super) gathered_pickup_days: std::collections::BTreeMap<ContentId, u32>,
    pub(super) auditor_meeting_day: Option<u32>,
}

impl RespawnClock {
    pub(super) fn from_world(world: &SavedWorld) -> Self {
        Self {
            day: world.day,
            last_kill_days: world.last_kill_days.clone(),
            gathered_pickup_days: world.gathered_pickup_days.clone(),
            auditor_meeting_day: world.auditor_meeting_day,
        }
    }

    pub fn day(&self) -> u32 {
        self.day
    }

    pub fn set_day(&mut self, day: u32) {
        self.day = day;
    }

    pub fn auditor_meeting_day(&self) -> Option<u32> {
        self.auditor_meeting_day
    }

    /// Stamp the day the auditor meeting completed, once; later calls keep
    /// the first day so the residency gate stays anchored to the meeting.
    pub(crate) fn record_auditor_meeting(&mut self) {
        if self.auditor_meeting_day.is_none() {
            self.auditor_meeting_day = Some(self.day);
        }
    }

    pub fn last_kill(&self, area: AreaId) -> Option<u32> {
        self.last_kill_days.get(&area).copied()
    }

    pub(super) fn record_kill(&mut self, area: AreaId, day: u32) {
        self.last_kill_days.insert(area, day);
    }

    pub(super) fn clear_kill(&mut self, area: AreaId) {
        self.last_kill_days.remove(&area);
    }

    pub(super) fn due(&self, area: AreaId) -> bool {
        self.last_kill(area)
            .is_some_and(|day| self.day.saturating_sub(day) >= RESPAWN_DAYS)
    }

    /// Start the regrowth cooldown for a gathered renewing pickup, stamped
    /// with the current day. Gathering any other source never moves it.
    pub(crate) fn record_gathered_pickup(&mut self, id: ContentId) {
        let day = self.day;
        self.gathered_pickup_days.insert(id, day);
    }

    pub fn gathered_pickup_day(&self, id: ContentId) -> Option<u32> {
        self.gathered_pickup_days.get(&id).copied()
    }

    pub(super) fn pickup_due(&self, id: ContentId) -> bool {
        self.gathered_pickup_day(id)
            .is_some_and(|day| self.day.saturating_sub(day) >= RESPAWN_DAYS)
    }

    pub(super) fn clear_gathered_pickup(&mut self, id: ContentId) {
        self.gathered_pickup_days.remove(&id);
    }
}

#[derive(Message)]
pub struct RenewArea(pub AreaId);

/// One gathered renewing pickup has regrown. Unlike [`RenewArea`], this
/// never resets encounters, corpses, or drops.
#[derive(Message)]
pub struct RenewPickup(pub ContentId);

/// Advance the clock one day for a sleep and return the Areas whose
/// encounters renew plus the individual pickups that regrow, with both
/// sets of timers cleared in the returned clock so each fires once.
pub(super) fn next_sleep_clock(
    clock: &RespawnClock,
) -> (RespawnClock, Vec<AreaId>, Vec<ContentId>) {
    let mut next = clock.clone();
    next.day = next.day.saturating_add(1);
    let due: Vec<_> = next
        .last_kill_days
        .keys()
        .copied()
        .filter(|&area| next.due(area))
        .collect();
    for &area in &due {
        next.clear_kill(area);
    }
    let due_pickups: Vec<_> = next
        .gathered_pickup_days
        .keys()
        .copied()
        .filter(|&id| next.pickup_due(id))
        .collect();
    for &id in &due_pickups {
        next.clear_gathered_pickup(id);
    }
    (next, due, due_pickups)
}

/// The shared morning decision for one sleep night, computed once from the
/// active clock and hostility without mutating either.
pub(super) struct Turnover {
    pub(super) next_clock: RespawnClock,
    pub(super) due_areas: Vec<AreaId>,
    pub(super) due_pickups: Vec<ContentId>,
    pub(super) hostility: Hostility,
}

impl Turnover {
    /// Advance the clock one day and resolve both independent renewal
    /// deadlines plus post-renewal hostility in one pass.
    pub(super) fn for_sleep(clock: &RespawnClock, hostility: &Hostility) -> Self {
        let (next_clock, due_areas, due_pickups) = next_sleep_clock(clock);
        let mut hostility = hostility.clone();
        hostility.renew(|area| due_areas.contains(&area));
        Self {
            next_clock,
            due_areas,
            due_pickups,
            hostility,
        }
    }

    pub(super) fn next_day(&self) -> u32 {
        self.next_clock.day
    }
}
