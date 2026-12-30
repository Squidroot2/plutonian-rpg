//! The outpost's authored guard posts.

use crate::ContentId;
use strum::VariantArray;

#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, VariantArray)]
pub enum GuardPost {
    West,
    East,
}

impl GuardPost {
    pub const fn key(self) -> ContentId {
        match self {
            Self::West => ContentId::new("guard_west"),
            Self::East => ContentId::new("guard_east"),
        }
    }

    pub fn from_key(id: ContentId) -> Option<Self> {
        Self::VARIANTS.iter().copied().find(|post| post.key() == id)
    }
}
