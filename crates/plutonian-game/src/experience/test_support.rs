use super::Experience;
use crate::{level::Level, player::CharacterProgress};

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
