use crate::{
    charger_roach,
    crossing::VILLAGER_BODY_SIZE,
    player::{PLAYER_COLLIDER_LENGTH, PLUTONIAN_COLLIDER_RADIUS_M},
    spitter_roach,
};
use strum::VariantArray;

/// A named body size the mesh is generated for.
///
/// Each class costs its own generation in every Area,
/// so add one only for bodies that no existing class fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(crate) enum AgentSize {
    /// Plutonians, who all share one collision radius.
    Humanoid,
    /// Worms, Centiworms and every roach.
    /// As wide as the Charger, the widest of them,
    /// and as tall as the Spitter, the tallest.
    Large,
}

impl AgentSize {
    pub(crate) const fn radius_m(self) -> f32 {
        match self {
            Self::Humanoid => PLUTONIAN_COLLIDER_RADIUS_M,
            Self::Large => charger_roach::COLLIDER_SIZE.x * 0.5,
        }
    }

    pub(super) const fn height_m(self) -> f32 {
        match self {
            Self::Humanoid => (PLAYER_COLLIDER_LENGTH + 2.0 * PLUTONIAN_COLLIDER_RADIUS_M)
                .max(VILLAGER_BODY_SIZE.y),
            Self::Large => spitter_roach::COLLIDER_SIZE.y,
        }
    }

    /// Stable filename and fingerprint identifier for this size class.
    pub(super) const fn cache_slug(self) -> &'static str {
        match self {
            Self::Humanoid => "humanoid",
            Self::Large => "large",
        }
    }
}
