//! Static declarations of defending groups that answer one alarm together.
//!
//! Runtime alarm state, observers, and hostility checks live in gameplay.

use crate::{AreaId, ContentId, EncounterClass};

/// Who a group belongs to.
/// Affiliation alone never spreads an alarm from one group to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faction {
    Nivalis,
    Clan,
}

/// How long a provoked group stays hostile.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub enum AlarmLifetime {
    /// For the rest of the run.
    Permanent,
    /// Until this Area renews its disposable population.
    UntilRenewal(AreaId),
}

/// The alarm lifetime matching an encounter's renewal rules in `area`.
pub const fn alarm_lifetime(area: AreaId, class: EncounterClass) -> AlarmLifetime {
    if class.is_disposable() {
        AlarmLifetime::UntilRenewal(area)
    } else {
        AlarmLifetime::Permanent
    }
}

/// The actors that answer one alarm together.
/// A confirmed player hit on an actor carrying this raises the group's alarm;
/// named NPCs opt in through the catalog's `protection` field.
/// A group whose members engage on sight also raises its alarm when one of
/// them sights the player; story camps that open with a confrontation do not.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefenseGroup {
    /// Stable across sessions and saves, so never derived from an entity.
    pub id: ContentId,
    pub faction: Faction,
    /// The Area this group is stationed in.
    pub area: AreaId,
    pub engage_on_sight: bool,
    pub lifetime: AlarmLifetime,
}

/// The outpost's guards and residents answer one alarm.
pub const OUTPOST_GROUP: DefenseGroup = DefenseGroup {
    id: ContentId::new("nivalis_outpost"),
    faction: Faction::Nivalis,
    area: AreaId::NivalisBasin,
    engage_on_sight: false,
    lifetime: AlarmLifetime::Permanent,
};

/// The story hunting camp beyond Clara Abbey: consequential, so its
/// alarm, deaths, and corpses persist for the rest of the run.
pub const HUNTING_CAMP_GROUP: DefenseGroup = DefenseGroup {
    id: ContentId::new("clan_hunting_camp"),
    faction: Faction::Clan,
    area: AreaId::ClaraAbbey,
    engage_on_sight: false,
    lifetime: AlarmLifetime::Permanent,
};

/// A disposable open-ice Clan patrol: its alarm is forgotten when its
/// Area renews, exactly like its members' bodies.
/// Patrols engage on sight, unlike the story camp's confrontation.
pub const BASIN_PATROL_GROUP: DefenseGroup = DefenseGroup {
    id: ContentId::new("clan_basin_patrol"),
    faction: Faction::Clan,
    area: AreaId::NivalisBasin,
    engage_on_sight: true,
    lifetime: AlarmLifetime::UntilRenewal(AreaId::NivalisBasin),
};

/// The disposable Clan squad holding the Ice Vault off the northeast shelf:
/// engages on sight, and forgets its alarm when `ice_vault` renews.
pub const ICE_VAULT_GROUP: DefenseGroup = DefenseGroup {
    id: ContentId::new("clan_ice_vault"),
    faction: Faction::Clan,
    area: AreaId::IceVault,
    engage_on_sight: true,
    lifetime: AlarmLifetime::UntilRenewal(AreaId::IceVault),
};

/// The Clan garrison occupying the methane mine: consequential, so its
/// alarm, deaths, and corpses persist for the rest of the run, and it
/// engages intruders on sight.
pub const METHANE_MINE_GROUP: DefenseGroup = DefenseGroup {
    id: ContentId::new("clan_methane_mine"),
    faction: Faction::Clan,
    area: AreaId::MethaneMine,
    engage_on_sight: true,
    lifetime: AlarmLifetime::Permanent,
};

/// Every authored defending group a save or catalog may refer to.
pub const DEFENSE_GROUPS: &[DefenseGroup] = &[
    OUTPOST_GROUP,
    HUNTING_CAMP_GROUP,
    BASIN_PATROL_GROUP,
    ICE_VAULT_GROUP,
    METHANE_MINE_GROUP,
];

impl DefenseGroup {
    /// The registered group named `id`, if a save or catalog may refer to it.
    pub fn by_id(id: ContentId) -> Option<Self> {
        DEFENSE_GROUPS.iter().copied().find(|group| group.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn registered_defense_groups_have_unique_ids_and_lookup_round_trips() {
        let mut seen = BTreeSet::new();
        for &group in DEFENSE_GROUPS {
            assert!(
                seen.insert(group.id),
                "duplicate defense group {}",
                group.id
            );
            assert_eq!(DefenseGroup::by_id(group.id), Some(group));
        }
        assert_eq!(DefenseGroup::by_id(ContentId::new("unknown_group")), None);
    }
}
