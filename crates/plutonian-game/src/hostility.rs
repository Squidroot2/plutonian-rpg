//! Which defending groups the player has provoked.
//!
//! An alarm belongs to one [`DefenseGroup`], never to its [`Faction`], so two
//! camps of one faction react independently. [`Hostility`] is the only record
//! of those alarms: raise them and read them here.

use std::collections::BTreeMap;

use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit},
    content::ContentId,
    enemy::EncounterClass,
    player::Player,
    world::Area,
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
    UntilRenewal(Area),
}

/// The actors that answer one alarm together.
/// A confirmed player hit on an actor carrying this raises the group's alarm;
/// spawn code declares it, and roles or story markers grant no protection.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefenseGroup {
    /// Stable across sessions and saves, so never derived from an entity.
    pub id: ContentId,
    pub faction: Faction,
    pub lifetime: AlarmLifetime,
}

impl DefenseGroup {
    /// A group stationed in `area`, whose alarm lasts as long as its members'
    /// deaths do under the renewal rules for `class`.
    pub const fn new(id: ContentId, faction: Faction, area: Area, class: EncounterClass) -> Self {
        let lifetime = if class.is_disposable() {
            AlarmLifetime::UntilRenewal(area)
        } else {
            AlarmLifetime::Permanent
        };
        Self {
            id,
            faction,
            lifetime,
        }
    }
}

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

    /// Forget the alarms of groups replaced by the renewal of a `due` Area.
    pub(crate) fn renew(&mut self, due: impl Fn(Area) -> bool) {
        self.0.retain(|_, lifetime| match *lifetime {
            AlarmLifetime::Permanent => true,
            AlarmLifetime::UntilRenewal(area) => !due(area),
        });
    }
}

/// Owns the [`Hostility`] record and raises alarms from confirmed player hits.
pub struct HostilityPlugin;

impl Plugin for HostilityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hostility>().add_systems(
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
mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, Health, Hit},
        dialogue::Dialogue,
        guard::OUTPOST_GROUP,
    };
    use bevy::state::app::StatesPlugin;

    fn camp(id: &str, class: EncounterClass) -> DefenseGroup {
        DefenseGroup::new(ContentId::new(id), Faction::Clan, Area::Surface, class)
    }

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
    fn renewal_ends_disposable_alarms_in_due_areas_only() {
        let consequential = camp("story_camp", EncounterClass::Consequential);
        let disposable = camp("patrol", EncounterClass::Disposable);
        let mut hostility = Hostility::default();
        hostility.raise(consequential);
        hostility.raise(disposable);

        hostility.renew(|area| area != Area::Surface);
        assert!(hostility.is_hostile(disposable), "its Area is not due");

        hostility.renew(|area| area == Area::Surface);
        assert!(!hostility.is_hostile(disposable));
        assert!(hostility.is_hostile(consequential));
    }
}
