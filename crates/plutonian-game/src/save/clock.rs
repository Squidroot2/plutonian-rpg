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
    pub(super) surface_last_kill: Option<u32>,
    pub(super) relay_last_kill: Option<u32>,
    pub(super) worm_nest_last_kill: Option<u32>,
    pub(super) inn_cellar_last_kill: Option<u32>,
    pub(super) clara_abbey_last_kill: Option<u32>,
    pub(super) auditor_meeting_day: Option<u32>,
}

impl RespawnClock {
    pub(super) fn from_world(world: &SavedWorld) -> Self {
        Self {
            day: world.day,
            surface_last_kill: world.surface_last_kill,
            relay_last_kill: world.relay_last_kill,
            worm_nest_last_kill: world.worm_nest_last_kill,
            inn_cellar_last_kill: world.inn_cellar_last_kill,
            clara_abbey_last_kill: world.clara_abbey_last_kill,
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

    #[cfg(any(test, feature = "test-support"))]
    pub fn last_kill(&self, area: Area) -> Option<u32> {
        match area {
            Area::Surface => self.surface_last_kill,
            Area::OldRelay => self.relay_last_kill,
            Area::WormNest => self.worm_nest_last_kill,
            Area::InnCellar => self.inn_cellar_last_kill,
            Area::ClaraAbbey => self.clara_abbey_last_kill,
        }
    }

    pub(super) fn last_kill_mut(&mut self, area: Area) -> &mut Option<u32> {
        match area {
            Area::Surface => &mut self.surface_last_kill,
            Area::OldRelay => &mut self.relay_last_kill,
            Area::WormNest => &mut self.worm_nest_last_kill,
            Area::InnCellar => &mut self.inn_cellar_last_kill,
            Area::ClaraAbbey => &mut self.clara_abbey_last_kill,
        }
    }

    pub(super) fn due(&self, area: Area) -> bool {
        let last = match area {
            Area::Surface => self.surface_last_kill,
            Area::OldRelay => self.relay_last_kill,
            Area::WormNest => self.worm_nest_last_kill,
            Area::InnCellar => self.inn_cellar_last_kill,
            Area::ClaraAbbey => self.clara_abbey_last_kill,
        };
        last.is_some_and(|day| self.day.saturating_sub(day) >= RESPAWN_DAYS)
    }
}

#[derive(Message)]
pub struct RenewArea(pub Area);

pub(super) fn next_sleep_clock(clock: &RespawnClock) -> (RespawnClock, Vec<Area>) {
    let mut next = clock.clone();
    next.day = next.day.saturating_add(1);
    let due: Vec<_> = Area::VARIANTS
        .iter()
        .copied()
        .filter(|&area| next.due(area))
        .collect();
    for &area in &due {
        *next.last_kill_mut(area) = None;
    }
    (next, due)
}
