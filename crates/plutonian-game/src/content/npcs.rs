use super::{
    FlightProfile, Items, Npcs, Shops,
    loadout::{attribute_ranks, materialize_loadout},
};
use crate::{
    attributes::AttributeRanks,
    dialogue::InterruptDialogueOnPlayerHit,
    equipment::Equipment,
    hostility::DefenseGroup,
    inventory::Inventory,
    npc_flight::FleeState,
    quest::{QuestActionOnPlayerHit, hit_quest_action},
    trading::Merchant,
};
use bevy::prelude::*;
use plutonian_content::NpcId;

/// The components one catalog entry's hit behaviors assemble into.
///
/// This is the one assembly path: initial spawns insert it fresh, and
/// restores ensure the same components around the saved dynamic state
/// (a restored [`FleeState`] keeps its home and behavior, so
/// [`Self::ensure_in_world`] inserts the flee state only when the rebuilt
/// actor has none yet). Absent choices insert nothing.
pub(crate) struct NpcHitBehaviors {
    pub(crate) flee: Option<FleeState>,
    pub(crate) interrupt_dialogue: Option<InterruptDialogueOnPlayerHit>,
    pub(crate) protection: Option<DefenseGroup>,
    pub(crate) hit_quest_action: Option<QuestActionOnPlayerHit>,
}

impl NpcHitBehaviors {
    /// Insert every assembled component into a freshly spawned actor.
    pub(crate) fn insert_into(self, entity: &mut EntityCommands) {
        if let Some(flee) = self.flee {
            entity.insert(flee);
        }
        if let Some(interrupt) = self.interrupt_dialogue {
            entity.insert(interrupt);
        }
        if let Some(protection) = self.protection {
            entity.insert(protection);
        }
        if let Some(quest_action) = self.hit_quest_action {
            entity.insert(quest_action);
        }
    }

    /// Insert every assembled component into a freshly spawned actor
    /// outside the command queue.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn insert_into_world(self, entity: &mut EntityWorldMut) {
        if let Some(flee) = self.flee {
            entity.insert(flee);
        }
        if let Some(interrupt) = self.interrupt_dialogue {
            entity.insert(interrupt);
        }
        if let Some(protection) = self.protection {
            entity.insert(protection);
        }
        if let Some(quest_action) = self.hit_quest_action {
            entity.insert(quest_action);
        }
    }

    /// Make a rebuilt actor's components match the catalog without
    /// overwriting dynamic state: an existing flee state keeps its home
    /// and behavior, and choices the catalog does not make are removed.
    pub(crate) fn ensure_in_world(self, entity: &mut EntityWorldMut) {
        match self.flee {
            Some(flee) => {
                if entity.get::<FleeState>().is_none() {
                    entity.insert(flee);
                }
            }
            None => {
                entity.remove::<FleeState>();
            }
        }
        match self.interrupt_dialogue {
            Some(interrupt) => {
                entity.insert(interrupt);
            }
            None => {
                entity.remove::<InterruptDialogueOnPlayerHit>();
            }
        }
        match self.protection {
            Some(protection) => {
                entity.insert(protection);
            }
            None => {
                entity.remove::<DefenseGroup>();
            }
        }
        match self.hit_quest_action {
            Some(quest_action) => {
                entity.insert(quest_action);
            }
            None => {
                entity.remove::<QuestActionOnPlayerHit>();
            }
        }
    }
}

/// Build the authored [`Merchant`] component for `id`, if this NPC runs a shop.
pub(crate) fn npc_merchant(npcs: &Npcs, id: NpcId, shops: &Shops) -> Option<Merchant> {
    npcs.shop(id)
        .map(|shop| super::shops::build_merchant(shops, shop))
}

/// Assemble `id`'s authored hit behaviors into gameplay components.
pub(crate) fn npc_hit_behaviors(npcs: &Npcs, id: NpcId) -> NpcHitBehaviors {
    NpcHitBehaviors {
        flee: match npcs.flight(id) {
            FlightProfile::None => None,
            FlightProfile::Civilian => Some(FleeState::new(false)),
            FlightProfile::Refusing => Some(FleeState::new(true)),
            FlightProfile::Unset => {
                unreachable!("resolved flight profiles are concrete")
            }
        },
        interrupt_dialogue: npcs
            .interrupts_dialogue(id)
            .then_some(InterruptDialogueOnPlayerHit),
        protection: npcs.protection(id),
        hit_quest_action: npcs
            .hit_quest_action(id)
            .map(|action| QuestActionOnPlayerHit(hit_quest_action(action))),
    }
}

/// Materialize `id`'s validated authored attributes, inventory, and equipment.
pub fn npc_loadout(
    npcs: &Npcs,
    id: NpcId,
    items: &Items,
) -> (AttributeRanks, Inventory, Equipment) {
    try_npc_loadout(npcs, id, items).expect("NPC loadouts must be validated during boot")
}

pub(super) fn try_npc_loadout(
    npcs: &Npcs,
    id: NpcId,
    items: &Items,
) -> Result<(AttributeRanks, Inventory, Equipment), String> {
    let (ranks, plan) = npcs.plan_loadout(id, items)?;
    let ranks = attribute_ranks(&ranks)?;
    let (bag, equipment) = materialize_loadout(&plan, &ranks, items);
    Ok((ranks, bag, equipment))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{AreaId, HitQuestAction, test_npcs};

    fn catalog_hit_app(npcs: &Npcs, items: &Items) -> (App, Entity, Entity) {
        use crate::{
            combat::{CombatPlugin, CombatSystems},
            dialogue::{Dialogue, interrupt_on_player_hit},
            hostility::HostilityPlugin,
            navigation::{NavigationMeshes, PathQueuePlugin},
            npc_flight::NpcFlightPlugin,
            player::Player,
            quest::{self, test_journal},
            save::LiveAreaRecords,
            test_app::{STEP, base_app, finish_app, spawn_static_floor},
            world::WorldLayout,
        };
        let mut app = base_app(STEP);
        app.add_plugins((
            CombatPlugin,
            HostilityPlugin,
            NpcFlightPlugin,
            PathQueuePlugin,
        ))
        .insert_resource(npcs.clone())
        .insert_resource(Time::<Fixed>::from_duration(STEP))
        .insert_resource(WorldLayout::SmokeArena)
        .init_resource::<NavigationMeshes>()
        .init_resource::<LiveAreaRecords>()
        .insert_resource(test_journal())
        .init_resource::<Dialogue>()
        .add_systems(
            Update,
            (interrupt_on_player_hit, quest::react_to_player_hits).in_set(CombatSystems::React),
        );
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_translation(-Vec3::Z)))
            .id();
        spawn_static_floor(&mut app);
        let target = spawn_catalog_hit_target(app.world_mut(), npcs, items);
        finish_app(&mut app, 1);
        (app, player, target)
    }

    fn spawn_catalog_hit_target(world: &mut World, npcs: &Npcs, items: &Items) -> Entity {
        let mut commands = world.commands();
        let target = crate::crossing::spawn_stationed_speaker(
            &mut commands,
            npcs,
            items,
            crate::content::test_shops(),
            &Handle::default(),
            NpcId::Ilo,
            Vec3::ZERO,
            Vec3::Z,
            &crate::quest::QuestJournal::default(),
        );
        world.flush();
        target
    }

    #[test]
    fn catalog_hit_behaviors_fire_only_as_configured() {
        use crate::guard::OUTPOST_GROUP;
        let items = crate::content::test_items();
        // (label, flight, interrupt dialogue, quest credit, protection):
        // each row is the shipped Ilo combination or a recombination of
        // it a catalog author could write in RON alone.
        let cases = [
            ("shipped", FlightProfile::Civilian, true, false, false),
            ("recombined", FlightProfile::Refusing, true, true, true),
            ("flight only", FlightProfile::Civilian, false, false, false),
        ];
        for (label, flight, interrupt, quest, protection) in cases {
            let mut npcs = test_npcs();
            npcs.set_test_hit_behaviors(
                NpcId::Ilo,
                flight,
                interrupt,
                quest.then_some(HitQuestAction::AttackedNemi),
                protection.then_some(OUTPOST_GROUP.id),
            );
            npcs.validate(items)
                .expect("the fixture combination must validate");
            let (mut app, player, target) = catalog_hit_app(&npcs, items);
            assert_catalog_hit(
                &mut app, player, target, label, interrupt, quest, protection,
            );

            let wait_for_motion = |world: &mut World| {
                world
                    .get::<Transform>(target)
                    .expect("Ilo pose")
                    .translation
                    .xz()
                    .length()
                    > 0.1
            };
            crate::test_app::step_until(&mut app, 60, wait_for_motion);

            let world = app.world_mut();
            let saved_flight = world
                .get::<FleeState>(target)
                .expect("Ilo flight")
                .snapshot();
            crate::save::capture_area_records(world, AreaId::NivalisBasin);
            assert!(world.despawn(target));
            let rebuilt = spawn_catalog_hit_target(world, &npcs, items);
            // Exercise a rebuild that relies on restore to supply every hit component.
            world.entity_mut(rebuilt).remove::<(
                FleeState,
                InterruptDialogueOnPlayerHit,
                DefenseGroup,
                QuestActionOnPlayerHit,
            )>();
            crate::save::restore_area_records(
                world,
                AreaId::NivalisBasin,
                crate::save::LiveRestoreMode::Reentry,
            );
            assert_eq!(
                world
                    .get::<FleeState>(rebuilt)
                    .expect("restored Ilo flight")
                    .snapshot(),
                saved_flight,
                "{label}: Area re-entry must preserve flight in progress"
            );

            // Clear the first hit's effects so the second hit must produce them again.
            world.insert_resource(crate::quest::test_journal());
            world.insert_resource(crate::hostility::Hostility::default());
            world.insert_resource(crate::dialogue::Dialogue::default());
            assert_catalog_hit(
                &mut app, player, rebuilt, label, interrupt, quest, protection,
            );
        }
    }

    fn assert_catalog_hit(
        app: &mut App,
        player: Entity,
        target: Entity,
        label: &str,
        interrupt: bool,
        quest: bool,
        protection: bool,
    ) {
        use crate::{
            combat::Hit,
            dialogue::{Dialogue, Speaker, test_catalog},
            guard::OUTPOST_GROUP,
            hostility::Hostility,
            quest::{QuestAction, QuestJournal},
        };
        let catalog = test_catalog();
        let profile = catalog
            .profile(NpcId::Nemi)
            .expect("the shipped Nemi profile");
        let talker = Speaker::new(NpcId::Ilo, AreaId::NivalisBasin, 0.35);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .start(target, &talker, profile, None);
        app.world_mut().write_message(Hit {
            source: player,
            target,
            damage: 1,
            contact: None,
        });
        app.update();
        assert!(
            !app.world()
                .get::<FleeState>(target)
                .expect("Ilo flee state")
                .can_talk(),
            "{label}: the configured flight must fire"
        );
        assert_eq!(
            app.world().resource::<Dialogue>().is_closing(),
            interrupt,
            "{label}: dialogue interruption mismatch"
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::AttackedNemi),
            quest,
            "{label}: quest credit mismatch"
        );
        assert_eq!(
            app.world()
                .resource::<Hostility>()
                .is_hostile(OUTPOST_GROUP),
            protection,
            "{label}: protection alarm mismatch"
        );
    }
}
