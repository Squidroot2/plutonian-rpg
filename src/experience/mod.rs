//! Combat, quest, and location-discovery XP, thresholds, player level gains,
//! and the XP award notices.
mod experience;
#[cfg(any(test, feature = "smoke"))]
pub(crate) mod test_support;
pub(crate) use experience::*;
