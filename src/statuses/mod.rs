//! Per-actor temporary status effects, confirmed-event triggers, stacking,
//! cooldowns, and read-only quantity evaluation.
mod statuses;
#[cfg(test)]
mod tests;
pub(crate) use statuses::*;
