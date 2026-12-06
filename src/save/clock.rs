use super::*;

/// The active run's clock, distinct from the checkpoint until the next save.
#[derive(Resource, Clone, Default)]
pub(crate) struct RespawnClock {
    pub(super) day: u32,
    pub(super) surface_last_kill: Option<u32>,
    pub(super) relay_last_kill: Option<u32>,
}

impl RespawnClock {
    pub(crate) fn day(&self) -> u32 {
        self.day
    }

    pub(super) fn last_kill_mut(&mut self, area: Area) -> &mut Option<u32> {
        match area {
            Area::Surface => &mut self.surface_last_kill,
            Area::OldRelay => &mut self.relay_last_kill,
        }
    }

    pub(super) fn due(&self, area: Area) -> bool {
        let last = match area {
            Area::Surface => self.surface_last_kill,
            Area::OldRelay => self.relay_last_kill,
        };
        last.is_some_and(|day| self.day.saturating_sub(day) >= RESPAWN_DAYS)
    }
}

#[derive(Message)]
pub(crate) struct RenewArea(pub(crate) Area);

pub(super) fn next_sleep_clock(clock: &RespawnClock) -> (RespawnClock, Vec<Area>) {
    let mut next = clock.clone();
    next.day = next.day.saturating_add(1);
    let due: Vec<_> = [Area::Surface, Area::OldRelay]
        .into_iter()
        .filter(|&area| next.due(area))
        .collect();
    for &area in &due {
        *next.last_kill_mut(area) = None;
    }
    (next, due)
}
