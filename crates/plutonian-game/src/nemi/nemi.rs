use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{Dead, HitReaction, RemoveColliderOnDeath},
    content::{Areas, BackgroundId, Items, NpcId},
    dialogue::{self, Dialogue, DialogueCatalog, DialogueContextRef, Speaker},
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, InteractionSystems, unobstructed},
    inventory::Inventory,
    npc_flight::FleeState,
    order::OrderRank,
    player::Player,
    player_menu::PlayerMenu,
    powers::KnownPowers,
    quest::{QuestAction, QuestJournal},
    skills::SkillRanks,
    terrain::ground_heading,
    trading::{Merchant, ShopUnlocks},
    world::{AreaId, WorldLayout},
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Speaker point above Nemi's feet, preserving the world-space point the
/// old centred origin reached with a 0.35 m height above its 0.9 m offset.
const INTERACTION_HEIGHT: f32 = 1.25;
const HIT_REACTION_SECONDS: f32 = 0.16;
const EXPERIENCE_REWARD: u16 = 35;
/// Nemi stands taller than other Plutonians.
const COLLIDER_HEIGHT_M: f32 = 2.06;
/// Starting shelter bounds in Nivalis Basin-local metres, matching
/// `starting_tent` in `assets.py`.
const TENT_DOOR_X: f32 = 6.4;
const TENT_MAX_X: f32 = 13.6;
const TENT_CENTER_Z: f32 = -3.0;
const TENT_HALF_WIDTH_Z: f32 = 3.6;
/// Basin-local X threshold past the tent doorway where Nemi initiates conversation.
const GREET_EXIT_X: f32 = 5.6;

pub(crate) fn collider() -> Collider {
    crate::crossing::villager_collider(COLLIDER_HEIGHT_M)
}

pub struct NemiPlugin;

pub fn speaker() -> Speaker {
    Speaker::new(NpcId::Nemi, AreaId::NivalisBasin, INTERACTION_HEIGHT)
}

/// Nemi's story identity. Hit behaviors (refusing flight, dialogue
/// interruption, the attacked-keeper quest fact and outpost protection)
/// are catalog choices assembled at spawn like every other NPC's; only
/// greeting, hit reaction, collider removal and XP are intrinsic here.
#[derive(Component, Default)]
#[require(
    HitReaction = HitReaction::new(HIT_REACTION_SECONDS),
    RemoveColliderOnDeath = RemoveColliderOnDeath,
    OpeningGreeting,
)]
#[require(crate::experience::ExperienceReward = crate::experience::ExperienceReward::new(EXPERIENCE_REWARD))]
pub struct Nemi;

/// Tracks Nemi's one-time automatic greeting when the player steps out of the starting tent.
#[derive(Component, Default)]
pub(crate) struct OpeningGreeting {
    saw_player_in_tent: bool,
    done: bool,
}

impl Plugin for NemiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            initiate_opening_greeting
                .after(crate::npc_flight::sync_speaker)
                .after(InteractionSystems)
                .run_if(in_state(GameState::Playing))
                .run_if(crate::world::transfer::input_unlocked),
        );
    }
}

fn initiate_opening_greeting(
    layout: Res<WorldLayout>,
    areas: Option<Res<Areas>>,
    spatial: SpatialQuery,
    items: Res<Items>,
    journal: Res<QuestJournal>,
    catalog: Option<Res<DialogueCatalog>>,
    hostility: Option<Res<Hostility>>,
    shop_unlocks: Option<Res<ShopUnlocks>>,
    mut dialogue: ResMut<Dialogue>,
    menu: Option<Res<PlayerMenu>>,
    players: Query<
        (
            Entity,
            &Player,
            &Transform,
            &Inventory,
            &AttributeRanks,
            &SkillRanks,
            &KnownPowers,
            &OrderRank,
            Option<&BackgroundId>,
        ),
        (Without<Dead>, Without<Nemi>),
    >,
    mut keepers: Query<
        (
            Entity,
            &mut OpeningGreeting,
            &FleeState,
            &Speaker,
            Option<&Merchant>,
            &mut Transform,
        ),
        (With<Nemi>, Without<Dead>, Without<Player>),
    >,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let (
        Ok((
            player,
            controller,
            player_transform,
            inventory,
            ranks,
            skills,
            known_powers,
            &order_rank,
            background,
        )),
        Ok((nemi, mut greeting, flee, speaker, merchant, mut nemi_transform)),
    ) = (players.single(), keepers.single_mut())
    else {
        return;
    };
    if greeting.done || controller.area != AreaId::NivalisBasin {
        return;
    }
    let player_pos = player_transform.translation;
    // The tent bounds are Basin-local; resolve the player's world position
    // once at this boundary. The eye, speaker point, distance and
    // obstruction checks below stay in world space.
    let Some(local_pos) = areas
        .as_deref()
        .and_then(|areas| {
            areas
                .world_to_local(AreaId::NivalisBasin, player_pos.to_array())
                .ok()
        })
        .map(Vec3::from_array)
    else {
        return;
    };
    let in_tent = local_pos.x > TENT_DOOR_X
        && local_pos.x < TENT_MAX_X
        && (local_pos.z - TENT_CENTER_Z).abs() < TENT_HALF_WIDTH_Z;
    if in_tent {
        if !greeting.saw_player_in_tent {
            greeting.saw_player_in_tent = true;
        }
        return;
    }
    if !greeting.saw_player_in_tent
        || local_pos.x > GREET_EXIT_X
        || !controller.grounded
        || !flee.can_talk()
        || flee.refuses()
        || dialogue.is_open()
        || menu.is_some_and(|menu| menu.is_open())
    {
        return;
    }
    if !journal.expects_fact(crate::quest::TALKED_TO_NEMI) {
        if journal.has_fact(crate::quest::TALKED_TO_NEMI)
            || journal.has_occurred(QuestAction::AttackedNemi)
        {
            greeting.done = true;
        }
        return;
    }
    let Some(catalog) = catalog else {
        return;
    };
    let eye = player_pos + Vec3::Y * INTERACT_HEIGHT;
    let delta = speaker.point(&nemi_transform) - eye;
    let distance = delta.length();
    // Match the active conversation distance check so dialogue never opens only
    // to close immediately on the next frame.
    if distance >= INTERACT_RANGE || !unobstructed(&spatial, eye, delta, distance, player, nemi) {
        return;
    }
    let Some(profile) = catalog.profile(speaker.profile) else {
        return;
    };
    let can_trade = merchant.is_some_and(|merchant| {
        shop_unlocks
            .as_deref()
            .is_some_and(|unlocks| unlocks.is_unlocked(merchant.id()))
    });
    let context = DialogueContextRef {
        journal: &journal,
        inventory,
        items: &items,
        skills,
        known_powers,
        order_rank,
        background: background.copied(),
        can_trade,
        guards_hostile: journal.guard_hostile()
            || hostility
                .as_deref()
                .is_some_and(|hostility| hostility.is_hostile(OUTPOST_GROUP)),
    };
    let first = dialogue::first_eligible_topic(profile, &context, ranks.rank(AttributeId::Charm));
    nemi_transform.rotation = ground_heading((player_pos - nemi_transform.translation).with_y(0.0));
    dialogue.start(nemi, speaker, profile, first);
    greeting.done = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use crate::{
        attributes::CarryLimits,
        combat::{CombatPlugin, CombatSystems, Health, Hit},
        content::{ActorCapability, ActorKind, ContentId, ItemKind, test_items, test_statuses},
        dialogue::{InterruptDialogueOnPlayerHit, interrupt_on_player_hit, test_catalog},
        equipment::Equipment,
        navigation::NavigationMeshes,
        npc_flight::flee_on_player_hit,
        player::{NpcGait, PLAYER_GROUND_OFFSET},
        quest::{self, LAST_LIGHT, QuestActionOnPlayerHit, QuestStatus, test_journal},
        statuses::{ActorStatuses, StatusProfile, StatusesPlugin},
        test_app::{base_app, finish_app, spawn_static_floor},
        weapon::{Hand, WeaponAttack},
        world::WorldLayout,
    };
    use bevy::state::app::StatesPlugin;

    fn reaction_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(test_journal())
            .init_resource::<Dialogue>()
            .add_systems(
                Update,
                (
                    interrupt_on_player_hit,
                    flee_on_player_hit,
                    quest::react_to_player_hits,
                )
                    .in_set(CombatSystems::React),
            );
        app
    }

    fn start_conversation(app: &mut App, entity: Entity) {
        let catalog = test_catalog();
        let profile = catalog.profile(NpcId::Nemi).expect("shipped Nemi profile");
        let talker = speaker();
        app.world_mut()
            .resource_mut::<Dialogue>()
            .start(entity, &talker, profile, None);
    }

    #[test]
    fn only_confirmed_player_damage_fails_the_keeper_quest() {
        let mut app = reaction_app();
        let world = app.world_mut();
        let player = world.spawn(Player::default()).id();
        let other = world.spawn_empty().id();
        let initial_home = Vec3::new(1.0, 0.0, 2.0);
        let mut keeper_entity = world.spawn((
            Nemi,
            Health::new(84.0),
            Transform::from_translation(initial_home),
            Collider::sphere(0.4),
        ));
        crate::content::npc_hit_behaviors(&crate::content::test_npcs(), NpcId::Nemi)
            .insert_into_world(&mut keeper_entity);
        let keeper = keeper_entity.id();
        start_conversation(&mut app, keeper);
        let strike = Hit {
            source: player,
            target: keeper,
            damage: 0,
            contact: None,
        };
        app.world_mut().write_message(strike);
        app.world_mut().write_message(Hit {
            source: other,
            damage: 1,
            ..strike
        });
        app.update();
        assert_eq!(
            app.world().resource::<QuestJournal>().status(LAST_LIGHT),
            Some(QuestStatus::Active)
        );
        assert!(
            app.world()
                .get::<FleeState>(keeper)
                .expect("Nemi flee state")
                .can_talk()
        );
        assert!(!app.world().resource::<Dialogue>().is_closing());
        assert_eq!(
            app.world()
                .get::<Health>(keeper)
                .expect("Nemi health")
                .current(),
            83.0
        );

        app.world_mut().write_message(Hit {
            damage: 10,
            ..strike
        });
        app.update();
        assert_eq!(
            app.world().resource::<QuestJournal>().status(LAST_LIGHT),
            Some(QuestStatus::Failed)
        );
        assert!(app.world().resource::<Dialogue>().is_closing());
        let flee = app
            .world()
            .get::<FleeState>(keeper)
            .expect("Nemi flee state");
        assert!(!flee.can_talk());
        assert_eq!(flee.home(), Some(initial_home));

        // Repeated confirmed hits preserve the first captured home and journal state.
        app.world_mut()
            .get_mut::<Transform>(keeper)
            .expect("Nemi transform")
            .translation = Vec3::new(9.0, 0.0, -4.0);
        app.world_mut().write_message(Hit {
            damage: 5,
            ..strike
        });
        app.update();
        assert_eq!(
            app.world()
                .get::<FleeState>(keeper)
                .expect("Nemi flee state")
                .home(),
            Some(initial_home)
        );
        assert_eq!(
            app.world().resource::<QuestJournal>().status(LAST_LIGHT),
            Some(QuestStatus::Failed)
        );

        app.world_mut().write_message(Hit {
            damage: u16::MAX,
            ..strike
        });
        app.update();
        assert!(app.world().get::<Dead>(keeper).is_some());
        assert!(app.world().get::<Collider>(keeper).is_none());
    }

    #[test]
    fn player_hit_capabilities_act_independently_without_nemi_marker() {
        let cases = [
            ("interrupt only", true, false, false, false, false),
            (
                "interrupt leaves another speaker open",
                true,
                false,
                false,
                false,
                true,
            ),
            ("flee only", false, true, false, false, false),
            ("quest credit only", false, false, true, false, false),
            ("combined non-lethal", true, true, true, false, false),
            (
                "combined lethal interrupts and credits without fleeing",
                true,
                true,
                true,
                true,
                false,
            ),
        ];
        for (name, interrupt, flee, credit, lethal, talk_to_other) in cases {
            let mut app = reaction_app();
            let world = app.world_mut();
            let player = world.spawn(Player::default()).id();
            let other = world.spawn_empty().id();
            let home = Vec3::new(2.0, 0.0, 3.0);
            let mut entity = world.spawn((Health::new(20.0), Transform::from_translation(home)));
            if interrupt {
                entity.insert(InterruptDialogueOnPlayerHit);
            }
            if flee {
                entity.insert(FleeState::civilian());
            }
            if credit {
                entity.insert(QuestActionOnPlayerHit(QuestAction::AttackedNemi));
            }
            let target = entity.id();
            assert!(
                app.world().get::<Nemi>(target).is_none(),
                "{name}: test actor must not carry Nemi"
            );
            let active_speaker = if talk_to_other {
                app.world_mut().spawn_empty().id()
            } else {
                target
            };
            start_conversation(&mut app, active_speaker);

            // Rejected (0-damage) and non-player hits trigger no player-only reactions.
            app.world_mut().write_message(Hit {
                source: player,
                target,
                damage: 0,
                contact: None,
            });
            app.world_mut().write_message(Hit {
                source: other,
                target,
                damage: 1,
                contact: None,
            });
            app.update();
            assert!(
                !app.world().resource::<Dialogue>().is_closing(),
                "{name}: rejected/non-player hits must not interrupt"
            );
            if flee {
                assert!(
                    app.world()
                        .get::<FleeState>(target)
                        .expect("flee state")
                        .can_talk(),
                    "{name}: rejected/non-player hits must not trigger flight"
                );
            }
            assert!(
                !app.world()
                    .resource::<QuestJournal>()
                    .has_occurred(QuestAction::AttackedNemi),
                "{name}: rejected/non-player hits must not award quest credit"
            );

            // Confirmed player hit triggers only the opted-in capabilities.
            app.world_mut().write_message(Hit {
                source: player,
                target,
                damage: if lethal { u16::MAX } else { 5 },
                contact: None,
            });
            app.update();
            assert_eq!(
                app.world().resource::<Dialogue>().is_closing(),
                interrupt && !talk_to_other,
                "{name}: dialogue interruption mismatch"
            );
            assert_eq!(
                app.world()
                    .resource::<QuestJournal>()
                    .has_occurred(QuestAction::AttackedNemi),
                credit,
                "{name}: quest credit mismatch"
            );
            if flee {
                let state = app.world().get::<FleeState>(target).expect("flee state");
                assert_eq!(
                    state.can_talk(),
                    lethal,
                    "{name}: flight must start only while living"
                );
                assert_eq!(
                    state.home(),
                    if lethal { None } else { Some(home) },
                    "{name}: home capture mismatch"
                );
            }
        }
    }

    fn flee_app(armed: bool) -> (App, Entity, Entity) {
        let mut app = base_app(Duration::from_millis(20));
        app.add_plugins((
            CombatPlugin,
            StatusesPlugin,
            NemiPlugin,
            crate::npc_flight::NpcFlightPlugin,
            crate::navigation::PathQueuePlugin,
        ))
        .insert_resource(Time::<Fixed>::from_duration(Duration::from_millis(20)))
        .insert_resource(test_statuses().clone())
        .insert_resource(crate::content::test_npcs())
        .insert_resource(test_journal())
        .init_resource::<Dialogue>()
        // No meshes, so a return heads straight home.
        .insert_resource(WorldLayout::SmokeArena)
        .init_resource::<NavigationMeshes>();
        finish_app(&mut app, 0);
        spawn_static_floor(&mut app);
        let mut equipment = Equipment::default();
        let mut swings = WeaponAttack::default();
        if armed {
            let mut bag = Inventory::default();
            assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
            equipment
                .equip(&mut bag, ItemKind::FieldSpear, 10, 5, test_items())
                .expect("fixture spear must equip");
            swings.begin(Hand::Main, &equipment, test_items(), None, false);
        } else {
            swings.begin_fist(Hand::Main, &equipment);
        }
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(100.0),
                StatusProfile::new(
                    ActorKind::Player,
                    [ActorCapability::Movement, ActorCapability::MeleeAttack],
                ),
                ActorStatuses::default(),
                Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, 0.0),
                equipment,
                swings,
            ))
            .id();
        let mut keeper = app.world_mut().spawn((
            Nemi,
            Health::new(1_000.0),
            StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
            ActorStatuses::default(),
            Transform::from_xyz(0.0, 0.0, 1.5),
            collider(),
            RigidBody::Kinematic,
            CustomPositionIntegration,
        ));
        crate::content::npc_hit_behaviors(&crate::content::test_npcs(), NpcId::Nemi)
            .insert_into_world(&mut keeper);
        keeper.insert((
            NpcGait::default(),
            CarryLimits::default(),
            crate::inventory::Inventory::<ItemKind>::default(),
            Equipment::<ItemKind>::default(),
        ));
        let keeper = keeper.id();
        (app, player, keeper)
    }

    fn flee_travel(app: &mut App, keeper: Entity, seconds: f64) -> f32 {
        let start = app
            .world()
            .get::<Transform>(keeper)
            .expect("keeper has a transform")
            .translation;
        let ticks = u64::try_from(Duration::from_secs_f64(seconds).as_millis() / u128::from(20u32))
            .expect("test step count fits in u64");
        for _ in 0..ticks {
            app.update();
        }
        let end = app
            .world()
            .get::<Transform>(keeper)
            .expect("keeper has a transform")
            .translation;
        (end - start).xz().length()
    }

    #[test]
    fn fleeing_keeper_is_slowed_by_a_confirmed_spear_hit() {
        let definition = test_statuses()
            .get(ContentId::new("timed_movement_slow"))
            .expect("shipped slow definition");
        let single = 1.0 - f64::from(definition.strength.amount) / 100.0;

        let (mut slowed_app, player, keeper) = flee_app(true);
        slowed_app.world_mut().write_message(Hit {
            source: player,
            target: keeper,
            damage: 1,
            contact: None,
        });
        slowed_app.update();
        assert!(
            !slowed_app
                .world()
                .get::<FleeState>(keeper)
                .expect("keeper flee state")
                .can_talk(),
            "a confirmed player hit must send the keeper fleeing"
        );
        assert_eq!(
            slowed_app
                .world()
                .get::<ActorStatuses>(keeper)
                .expect("keeper statuses")
                .instances()
                .len(),
            1,
            "the spear hit must admit the slow"
        );
        let slowed = flee_travel(&mut slowed_app, keeper, 1.0);

        let (mut plain_app, player, keeper) = flee_app(false);
        plain_app.world_mut().write_message(Hit {
            source: player,
            target: keeper,
            damage: 1,
            contact: None,
        });
        plain_app.update();
        assert!(
            plain_app
                .world()
                .get::<ActorStatuses>(keeper)
                .expect("keeper statuses")
                .instances()
                .is_empty(),
            "an unarmed hit must admit no slow"
        );
        let ordinary = flee_travel(&mut plain_app, keeper, 1.0);

        assert!(ordinary > 3.0, "keeper must actually flee: {ordinary}");
        let ratio = f64::from(slowed / ordinary);
        assert!(
            (ratio - single).abs() < 0.1,
            "flee travel ratio {ratio:.2} must track the slow factor {single:.2}"
        );
    }
}
