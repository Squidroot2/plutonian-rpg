use super::{DiscoveredLocations, Experience};
use crate::{content::Locations, level::Level, player::CharacterProgress};

/// Total earned XP, including thresholds already reached.
pub fn earned(xp: &Experience, progress: &CharacterProgress) -> u64 {
    // Derive the expected balance from production progression rather than
    // restating the points-per-level tuning value here.
    let mut fresh_progress = CharacterProgress::default();
    fresh_progress.advance_to(progress.level);
    assert_eq!(
        progress.unspent, fresh_progress.unspent,
        "these scenarios leave all level-up attribute points unspent"
    );
    let thresholds: u64 = (1..progress.level.get())
        .map(|value| {
            Experience::required(Level::new(value).expect("valid prior level"))
                .expect("prior level has a threshold")
        })
        .sum();
    thresholds + xp.0
}

/// Player and discovery XP at the start of a smoke award window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XpBaseline {
    earned: u64,
    level: Level,
    discovered_xp: u64,
}

impl XpBaseline {
    pub fn capture(
        xp: &Experience,
        progress: &CharacterProgress,
        discovered: &DiscoveredLocations,
        locations: &Locations,
    ) -> Self {
        Self {
            earned: earned(xp, progress),
            level: progress.level,
            discovered_xp: discovered_total(locations, discovered),
        }
    }

    pub fn level(self) -> Level {
        self.level
    }
}

fn discovered_total(locations: &Locations, discovered: &DiscoveredLocations) -> u64 {
    locations
        .locations
        .iter()
        .filter(|location| discovered.0.contains(&location.id))
        .map(|location| u64::from(location.xp))
        .sum()
}

/// Verify the catalog-derived reward plus any discoveries in the same window.
pub fn assert_xp_award(
    label: &str,
    baseline: XpBaseline,
    reward: u64,
    xp: &Experience,
    progress: &CharacterProgress,
    discovered: &DiscoveredLocations,
    locations: &Locations,
) {
    let discoveries = discovered_total(locations, discovered) - baseline.discovered_xp;
    assert_eq!(
        earned(xp, progress),
        baseline.earned + reward + discoveries,
        "{label}: expected {reward} reward XP and {discoveries} discovery XP on top of {} earned XP",
        baseline.earned
    );
}
