//! Temporary shared progress for screenshot drivers that have not
//! moved to their own typed step yet.
//!
//! Each remaining driver still wraps its inner step in [`ShotStep`] and
//! starts from `WaitPlaying`. Delete this module when the last driver
//! migrates (see #1580).

use super::{
    arbitrary, bombs, cast, crafting, dialogue, inn_cellar, map, orbit, outdoor_area, power_cavern,
    quest_hud, relay, roster, sleep_allocation, worm_nest,
};
use bevy::prelude::*;

/// Legacy world-driver progress.
/// Drivers run only once startup has handed off and play was reached.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub(super) enum ShotStep {
    #[default]
    WaitPlaying,
    OpenMap(map::View),
    SettleMap(map::View, u8),
    WaitMapCapture(map::View, Entity),
    Cast(cast::Step),
    Bombs(bombs::Step),
    Crafting(crafting::Step),
    WormNest(worm_nest::Step),
    InnCellar(inn_cellar::Step),
    OutdoorArea(outdoor_area::Step),
    Relay(relay::Step),
    PowerCavern(power_cavern::Step),
    Roster(roster::Step),
    QuestHud(quest_hud::Step),
    SleepAllocation(sleep_allocation::Step),
    Orbit(orbit::Step),
    Dialogue(dialogue::Step),
    Arbitrary(arbitrary::Step),
}

/// Tracks a legacy driver from `WaitPlaying` with the typed watchdog.
pub(super) fn track(app: &mut App) {
    super::runner::track(app, ShotStep::WaitPlaying);
}
