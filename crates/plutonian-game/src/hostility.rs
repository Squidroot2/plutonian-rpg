//! Which defending groups the player has provoked.
//!
//! An alarm belongs to one [`DefenseGroup`], never to its [`Faction`], so two
//! camps of one faction react independently. [`Hostility`] is the only record
//! of those alarms: raise them and read them here.

use std::collections::BTreeMap;

use crate::{
    GameState,
    clan::{BASIN_PATROL_GROUP, HUNTING_CAMP_GROUP},
    combat::{CombatSystems, ConfirmedHit},
    content::ContentId,
    enemy::EncounterClass,
    guard::OUTPOST_GROUP,
    player::Player,
    world::AreaId,
};
use bevy::prelude::*;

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

/// The actors that answer one alarm together.
/// A confirmed player hit on an actor carrying this raises the group's alarm;
/// named NPCs opt in through the catalog's `protection` field.
/// A group whose members engage on sight also raises its alarm when one of
/// them sights the player; story camps that open with a confrontation do not.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefenseGroup {
    /// Stable across sessions and saves, so never derived from an entity.
    pub id: ContentId,
    pub faction: Faction,
    /// The Area this group is stationed in.
    pub area: AreaId,
    pub engage_on_sight: bool,
    pub lifetime: AlarmLifetime,
}

impl DefenseGroup {
    /// The registered group named `id`, if a save or catalog may refer to it.
    pub(crate) fn by_id(id: ContentId) -> Option<Self> {
        KNOWN_GROUPS.iter().copied().find(|group| group.id == id)
    }

    /// A group stationed in `area`, whose alarm lasts as long as its members'
    /// deaths do under the renewal rules for `class`.
    pub const fn new(
        id: ContentId,
        faction: Faction,
        area: AreaId,
        class: EncounterClass,
        engage_on_sight: bool,
    ) -> Self {
        let lifetime = if class.is_disposable() {
            AlarmLifetime::UntilRenewal(area)
        } else {
            AlarmLifetime::Permanent
        };
        Self {
            id,
            faction,
            area,
            engage_on_sight,
            lifetime,
        }
    }
}

/// Every group a save may record.
/// A new camp is added here, or a checkpoint with its alarm is refused.
const KNOWN_GROUPS: &[DefenseGroup] = &[
    OUTPOST_GROUP,
    HUNTING_CAMP_GROUP,
    BASIN_PATROL_GROUP,
    #[cfg(test)]
    tests::STORY_CAMP,
    #[cfg(test)]
    tests::PATROL_CAMP,
];

/// The groups currently hostile to the player, keyed by group ID.
/// Saves store this as it is, so IDs stay strings as they do on the wire.
#[derive(
    Resource,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct Hostility(BTreeMap<String, AlarmLifetime>);

impl Hostility {
    pub fn raise(&mut self, group: DefenseGroup) {
        self.0.insert(group.id.as_str().to_owned(), group.lifetime);
    }

    pub fn is_hostile(&self, group: DefenseGroup) -> bool {
        self.0.contains_key(group.id.as_str())
    }

    /// Whether every recorded alarm names a known group with its own lifetime.
    pub(crate) fn is_valid(&self) -> bool {
        self.0.iter().all(|(id, &lifetime)| {
            KNOWN_GROUPS
                .iter()
                .any(|group| group.id.as_str() == id && group.lifetime == lifetime)
        })
    }

    /// Forget the alarms of groups replaced by the renewal of a `due` Area.
    pub(crate) fn renew(&mut self, due: impl Fn(AreaId) -> bool) {
        self.0.retain(|_, lifetime| match *lifetime {
            AlarmLifetime::Permanent => true,
            AlarmLifetime::UntilRenewal(area) => !due(area),
        });
    }
}

/// A defending group's alarm raised by an AI controller that sighted
/// the player (see [`DefenseGroup::engage_on_sight`]). Controllers
/// trigger this instead of writing [`Hostility`] themselves, keeping
/// the record single-writer through its observers and hit reactor.
#[derive(Event)]
pub struct RaiseAlarm(pub DefenseGroup);

fn raise_alarm(event: On<RaiseAlarm>, mut hostility: ResMut<Hostility>) {
    hostility.raise(event.0);
}

/// Owns the [`Hostility`] record and raises alarms from confirmed player hits.
pub struct HostilityPlugin;

impl Plugin for HostilityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hostility>()
            .add_observer(raise_alarm)
            .add_systems(
                Update,
                react_to_player_hit
                    .in_set(CombatSystems::React)
                    .before(crate::save::BedSaveSet)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn react_to_player_hit(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(), With<Player>>,
    members: Query<&DefenseGroup>,
    mut hostility: ResMut<Hostility>,
) {
    for hit in hits.read() {
        if players.contains(hit.source)
            && let Ok(&group) = members.get(hit.target)
            && !hostility.is_hostile(group)
        {
            hostility.raise(group);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, Health, Hit},
        dialogue::Dialogue,
    };
    use bevy::state::app::StatesPlugin;

    const fn camp(id: &str, class: EncounterClass) -> DefenseGroup {
        DefenseGroup::new(
            ContentId::new(id),
            Faction::Clan,
            AreaId::NivalisBasin,
            class,
            false,
        )
    }

    /// Fixture camps, standing in until Clan content registers its own.
    pub(crate) const STORY_CAMP: DefenseGroup = camp("story_camp", EncounterClass::Consequential);
    pub(crate) const PATROL_CAMP: DefenseGroup = camp("patrol_camp", EncounterClass::Disposable);

    #[test]
    fn a_hit_provokes_only_the_struck_group_whatever_its_faction() {
        let north = camp("north_camp", EncounterClass::Consequential);
        let south = camp("south_camp", EncounterClass::Disposable);
        let groups = [north, south, OUTPOST_GROUP];
        for struck in groups {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, HostilityPlugin))
                .insert_state(GameState::Playing)
                .init_resource::<Dialogue>();
            let player = app
                .world_mut()
                .spawn((Player::default(), Transform::default()))
                .id();
            let member = app.world_mut().spawn((struck, Health::new(84.0))).id();
            app.world_mut().write_message(Hit {
                source: player,
                target: member,
                damage: 1,
                contact: None,
            });
            app.update();

            let hostility = app.world().resource::<Hostility>();
            for group in groups {
                assert_eq!(
                    hostility.is_hostile(group),
                    group == struck,
                    "hit on {}: {}",
                    struck.id,
                    group.id
                );
            }
        }
    }

    #[test]
    fn a_record_is_valid_only_for_known_groups_with_their_own_lifetime() {
        let renamed = DefenseGroup {
            id: ContentId::new("nivalis_outpost_typo"),
            ..OUTPOST_GROUP
        };
        let renewing = DefenseGroup {
            lifetime: AlarmLifetime::UntilRenewal(AreaId::NivalisBasin),
            ..OUTPOST_GROUP
        };
        for (group, valid) in [(OUTPOST_GROUP, true), (renamed, false), (renewing, false)] {
            let mut hostility = Hostility::default();
            hostility.raise(group);
            assert_eq!(hostility.is_valid(), valid, "{group:?}");
        }
    }

    #[test]
    fn renewal_ends_disposable_alarms_in_due_areas_only() {
        let consequential = camp("story_camp", EncounterClass::Consequential);
        let basin_patrol = camp("patrol", EncounterClass::Disposable);
        let area = AreaId::ClaraAbbey;
        let disposable = DefenseGroup::new(
            ContentId::new("high_ice_patrol"),
            Faction::Clan,
            area,
            EncounterClass::Disposable,
            false,
        );
        let mut hostility = Hostility::default();
        hostility.raise(consequential);
        hostility.raise(disposable);
        hostility.raise(basin_patrol);

        let due = [area];
        hostility.renew(|candidate| due.contains(&candidate));
        assert!(hostility.is_hostile(basin_patrol), "its Area is not due");
        assert!(!hostility.is_hostile(disposable));
        assert!(hostility.is_hostile(consequential));
    }
}
