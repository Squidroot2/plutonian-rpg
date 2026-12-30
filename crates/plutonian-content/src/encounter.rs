//! Stable encounter identities and renewal classes.

use crate::{ContentId, GuardPost};

/// How an encounter behaves at renewal, death, and reward time.
///
/// Disposable actors are populations: their bodies return with their area,
/// their corpses clear at sleep, and their kills award repeatable,
/// level-scaled XP. Consequential actors are individuals: their bodies,
/// corpses, and contribution credit persist in a checkpoint, and their
/// one-time reward is gated on player damage.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EncounterClass {
    #[default]
    Disposable,
    Consequential,
}

impl EncounterClass {
    pub const fn is_disposable(self) -> bool {
        matches!(self, Self::Disposable)
    }

    pub const fn is_consequential(self) -> bool {
        matches!(self, Self::Consequential)
    }

    pub const fn from_consequential(consequential: bool) -> Self {
        if consequential {
            Self::Consequential
        } else {
            Self::Disposable
        }
    }
}

#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EncounterId {
    Guard(GuardPost),
    Added(ContentId),
}

impl EncounterId {
    pub fn key(self) -> ContentId {
        match self {
            Self::Guard(post) => post.key(),
            Self::Added(id) => id,
        }
    }

    pub fn from_key(id: ContentId) -> Self {
        GuardPost::from_key(id).map_or(Self::Added(id), Self::Guard)
    }
}
