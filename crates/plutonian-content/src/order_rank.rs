//! Standing in The Order of The Creator (`docs/design/mystic-order.md`).

/// The player's confirmed rank in The Order, lowest first,
/// so `>=` asks whether a rank has been reached.
///
/// A component on the player: a replaced session respawns it from the
/// checkpoint, and only a bed save makes a promotion permanent.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum OrderRank {
    /// Not a member.
    #[default]
    None,
    Novice,
    Fellow,
    Elder,
    Master,
}

impl OrderRank {
    /// The rank's title, or nothing for a non-member.
    pub const fn title(self) -> Option<&'static str> {
        match self {
            Self::None => Option::None,
            Self::Novice => Some("Novice"),
            Self::Fellow => Some("Fellow"),
            Self::Elder => Some("Elder"),
            Self::Master => Some("Master"),
        }
    }
}
