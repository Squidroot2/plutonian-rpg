use super::*;

/// The active run's clock, distinct from the checkpoint until the next save.
#[derive(Resource, Clone, Default)]
pub(crate) struct RespawnClock {
    pub(super) day: u32,
    pub(super) surface_last_kill: Option<u32>,
    pub(super) relay_last_kill: Option<u32>,
    pub(super) worm_nest_last_kill: Option<u32>,
    pub(super) inn_cellar_last_kill: Option<u32>,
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
            auditor_meeting_day: world.auditor_meeting_day,
        }
    }

    pub(crate) fn day(&self) -> u32 {
        self.day
    }

    pub(crate) fn auditor_meeting_day(&self) -> Option<u32> {
        self.auditor_meeting_day
    }

    /// Stamp the day the auditor meeting completed, once; later calls keep
    /// the first day so the residency gate stays anchored to the meeting.
    pub(crate) fn record_auditor_meeting(&mut self) {
        if self.auditor_meeting_day.is_none() {
            self.auditor_meeting_day = Some(self.day);
        }
    }

    #[cfg(test)]
    pub(crate) fn last_kill(&self, area: Area) -> Option<u32> {
        match area {
            Area::Surface => self.surface_last_kill,
            Area::OldRelay => self.relay_last_kill,
            Area::WormNest => self.worm_nest_last_kill,
            Area::InnCellar => self.inn_cellar_last_kill,
        }
    }

    pub(super) fn last_kill_mut(&mut self, area: Area) -> &mut Option<u32> {
        match area {
            Area::Surface => &mut self.surface_last_kill,
            Area::OldRelay => &mut self.relay_last_kill,
            Area::WormNest => &mut self.worm_nest_last_kill,
            Area::InnCellar => &mut self.inn_cellar_last_kill,
        }
    }

    pub(super) fn due(&self, area: Area) -> bool {
        let last = match area {
            Area::Surface => self.surface_last_kill,
            Area::OldRelay => self.relay_last_kill,
            Area::WormNest => self.worm_nest_last_kill,
            Area::InnCellar => self.inn_cellar_last_kill,
        };
        last.is_some_and(|day| self.day.saturating_sub(day) >= RESPAWN_DAYS)
    }
}

#[derive(Message)]
pub(crate) struct RenewArea(pub(crate) Area);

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
