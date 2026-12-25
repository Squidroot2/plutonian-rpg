use crate::{
    charger_roach, crossing::VILLAGER_BODY_SIZE, player::PLAYER_COLLIDER_LENGTH,
    player::PLAYER_COLLIDER_RADIUS, spitter_roach,
};
use strum::VariantArray;

/// A named body size the mesh is generated for.
///
/// Each class costs its own generation in every Area,
/// so add one only for bodies that no existing class fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(crate) enum AgentSize {
    /// Guards, who share the player's capsule, and villagers.
    Humanoid,
    /// Worms, Centiworms and every roach.
    /// As wide as the Charger, the widest of them,
    /// and as tall as the Spitter, the tallest.
    Large,
}

impl AgentSize {
    pub(crate) const fn radius_m(self) -> f32 {
        match self {
            Self::Humanoid => PLAYER_COLLIDER_RADIUS.max(VILLAGER_BODY_SIZE.z * 0.5),
            Self::Large => charger_roach::COLLIDER_SIZE.x * 0.5,
        }
    }

    pub(super) const fn height_m(self) -> f32 {
        match self {
            Self::Humanoid => {
                (PLAYER_COLLIDER_LENGTH + 2.0 * PLAYER_COLLIDER_RADIUS).max(VILLAGER_BODY_SIZE.y)
            }
            Self::Large => spitter_roach::COLLIDER_SIZE.y,
        }
    }
}
