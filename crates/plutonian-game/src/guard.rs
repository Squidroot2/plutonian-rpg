//! The two outpost guards share an incident response and defend Nivalis.
use crate::{
    GameState,
    appearance::bind_actor_appearance,
    attributes::{CarryLimits, MeleeDamageMultiplier},
    combat::{
        ActorDefeated, CombatSystems, Dead, Hit, HitReaction, LootedCorpseFade,
        RemoveColliderOnDeath,
    },
    content::{
        ActorCapability, ActorKind, ContentId, Enemies, EnemyArchetype, Items, Npcs, Placements,
    },
    dialogue::{Dialogue, Speaker},
    enemy::{self, EncounterClass, Enemy, GroundMovement},
    equipment::{Equipment, EquipmentSlot, bind_equipment_attachments},
    experience::ExperienceReward,
    hostility::{DefenseGroup, Faction, Hostility},
    interaction::{CorpseLoot, InteractionSystems},
    inventory::{Inventory, Pickup},
    loading::{GameAssets, PendingScene, scene_ready},
    navigation::{AgentSize, PathQueue},
    player::{
        ActorVisual, NpcGait, PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET,
        PLUTONIAN_COLLIDER_RADIUS_M, Pace, Player, bind_actor_animation,
    },
    save::EncounterId,
    statuses::{ActorStatuses, StatusProfile},
    weapon::{self, Hand, WeaponAttack, WeaponStance},
    world::{Area, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};
use strum::VariantArray;

const OUTPOST_CENTER_XZ: Vec2 = Vec2::ZERO;
const OUTPOST_RADIUS_M: f32 = 12.0;
const HOME_STOP_DISTANCE_M: f32 = 0.2;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, VariantArray)]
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

    pub(crate) fn from_key(id: ContentId) -> Option<Self> {
        Self::VARIANTS.iter().copied().find(|post| post.key() == id)
    }
}

/// The outpost's guards and residents answer one alarm.
pub const OUTPOST_GROUP: DefenseGroup = DefenseGroup::new(
    ContentId::new("nivalis_outpost"),
    Faction::Nivalis,
    Area::Surface,
    EncounterClass::Consequential,
);

/// Whether the outpost's guards defend the ground at `target`.
pub(crate) fn outpost_defends(hostility: &Hostility, target: Vec3) -> bool {
    hostility.is_hostile(OUTPOST_GROUP)
        && target.xz().distance_squared(OUTPOST_CENTER_XZ) <= OUTPOST_RADIUS_M * OUTPOST_RADIUS_M
}

pub struct GuardPlugin;

impl Plugin for GuardPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_guards)
            .add_systems(
                FixedUpdate,
                plan_guard_actions
                    .after(enemy::snapshot_crowd)
                    .after(crate::crossing::CaravanArrivalSystems)
                    .before(enemy::follow_return_paths)
                    .run_if(in_state(GameState::Playing))
                    .run_if(enemy::no_dialogue)
                    .run_if(any_with_component::<GuardAction>),
            )
            .add_systems(
                FixedUpdate,
                sync_gait
                    .after(enemy::move_ground_enemies)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                strike
                    .run_if(any_with_component::<GuardAction>)
                    .after(InteractionSystems)
                    .in_set(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                resolve_armed_loot
                    .in_set(CombatSystems::React)
                    .before(crate::save::BedSaveSet)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Component)]
struct GuardAction {
    chase_speed: f32,
    next_hand: Hand,
    ready: Option<Hand>,
    chasing: bool,
}

fn spawn_guards(
    event: On<SpawnAreaContent>,
    mut commands: Commands,
    layout: Res<WorldLayout>,
    placements: Res<Placements>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    enemies: Res<Enemies>,
    npcs: Res<Npcs>,
    items: Res<Items>,
) {
    if event.area != crate::world::Area::Surface || *layout != WorldLayout::Campaign {
        return;
    }
    for entry in placements.guard_posts() {
        let _ = spawn_guard_post(
            &mut commands,
            entry,
            &assets,
            &models,
            &enemies,
            &npcs,
            &items,
        );
    }
}

/// Spawn one authored guard post instance and return its entity.
pub(crate) fn spawn_guard_post(
    commands: &mut Commands,
    entry: &crate::content::GuardPostPlacement,
    assets: &GameAssets,
    models: &Assets<Gltf>,
    enemies: &Enemies,
    npcs: &Npcs,
    items: &Items,
) -> Entity {
    let scene = models
        .get(&assets.character)
        .expect("the loaded character rig must remain available")
        .scenes[0]
        .clone();
    let (name, chase_speed, xp) = enemies
        .get(EnemyArchetype::Guard.id())
        .expect("guard definition is validated")
        .guard_role();
    let post = entry.post();
    let npc = entry.npc();
    let (ranks, inventory, equipment) = npcs.loadout(npc, items);
    let item = equipment
        .get(EquipmentSlot::MainHand)
        .expect("a validated guard must have a main-hand weapon");
    let appearance = npcs.appearance(npc);
    commands
        .spawn((
            (
                Enemy,
                SessionEntity,
                post,
                OUTPOST_GROUP,
                EncounterId::Guard(post),
                entry.class(),
                npc,
                Name::new(name.to_owned()),
            ),
            (
                ranks.actor_components(),
                inventory,
                equipment,
                WeaponAttack::default(),
                WeaponStance::Drawn,
                NpcGait::default(),
            ),
            (
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
                RigidBody::Kinematic,
                CustomPositionIntegration,
                entry.home(),
                Visibility::default(),
            ),
            (
                StatusProfile::new(
                    ActorKind::Enemy,
                    [ActorCapability::Movement, ActorCapability::MeleeAttack],
                ),
                ActorStatuses::default(),
                GroundMovement::new(chase_speed, PLAYER_GROUND_OFFSET),
                enemy::ReturnPath::new(AgentSize::Humanoid, Area::Surface),
                GuardAction {
                    chase_speed,
                    next_hand: Hand::Main,
                    ready: None,
                    chasing: false,
                },
                HitReaction::new(enemy::HIT_REACTION_SECONDS),
                RemoveColliderOnDeath,
                ExperienceReward::new(xp),
                CorpseLoot {
                    stacks: vec![Pickup { item, quantity: 1 }],
                    area: Area::Surface,
                },
                Speaker::new(npc, Area::Surface, entry.interaction_height_m),
            ),
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    ActorVisual::Npc,
                    PendingScene,
                    WorldAssetRoot(scene.clone()),
                    Transform::from_translation(-Vec3::Y * PLAYER_GROUND_OFFSET)
                        .with_scale(Vec3::splat(appearance.scale())),
                    appearance,
                ))
                .observe(scene_ready)
                .observe(bind_actor_animation)
                .observe(bind_equipment_attachments)
                .observe(bind_actor_appearance);
            enemy::spawn_hit_glow(parent);
        })
        .id()
}

fn plan_guard_actions(
    crowd: Res<enemy::PursuitCrowd>,
    time: Res<Time<Fixed>>,
    items: Res<Items>,
    placements: Res<Placements>,
    hostility: Res<Hostility>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<WorldLayout>>,
    players: Query<(Entity, &Transform), (With<Player>, Without<GuardPost>, Without<Dead>)>,
    mut guards: Query<
        (
            Entity,
            &GuardPost,
            &mut Transform,
            &mut GroundMovement,
            &mut GuardAction,
            &WeaponAttack,
            &Equipment,
            &Inventory,
            &CarryLimits,
            Option<&mut enemy::ReturnPath>,
        ),
        (Without<Player>, Without<Dead>),
    >,
) {
    let Ok((player, target)) = players.single() else {
        return;
    };
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let shared_target_ground = enemy::target_ground(&crowd, &spatial, target.translation);
    for (
        entity,
        post,
        mut pose,
        mut movement,
        mut action,
        attack,
        equipment,
        bag,
        limits,
        mut path,
    ) in &mut guards
    {
        movement.destination = None;
        movement.speed =
            limits.ground_speed(bag.carried_weight_hg(equipment, &items), action.chase_speed);
        action.ready = None;
        if !outpost_defends(&hostility, target.translation) {
            if action.chasing {
                action.chasing = false;
                if let Some(path) = path.as_deref_mut() {
                    path.clear();
                }
            }
            let home = placements.guard_post(*post).home();
            if pose.translation.xz().distance(home.translation.xz()) > HOME_STOP_DISTANCE_M {
                // Posts are authored on the floor, a ground offset below the guard's origin.
                movement.homeward = Some(home.translation + Vec3::Y * PLAYER_GROUND_OFFSET);
            } else {
                pose.set_if_neq(pose.with_rotation(home.rotation));
            }
            continue;
        }
        if !action.chasing {
            action.chasing = true;
            if let Some(path) = path.as_deref_mut() {
                path.clear();
            }
        }
        if attack.active() {
            continue;
        }
        if let Some((hand, facing)) = choose_strike(
            &items,
            equipment,
            action.next_hand,
            &spatial,
            entity,
            player,
            pose.translation,
            target.translation,
        ) {
            pose.rotation = facing;
            action.ready = Some(hand);
        } else {
            movement.destination = Some(enemy::pursue_destination(
                entity,
                pose.translation,
                target.translation,
                shared_target_ground,
                delta,
                &mut queue,
                layout,
                &crowd,
                &spatial,
                &mut movement,
                path.as_deref_mut(),
                enemy::TargetPassing::Compute,
            ));
        }
    }
}

fn choose_strike(
    items: &Items,
    equipment: &Equipment,
    next_hand: Hand,
    spatial: &SpatialQuery,
    guard: Entity,
    target: Entity,
    position: Vec3,
    target_position: Vec3,
) -> Option<(Hand, Quat)> {
    [next_hand, other_hand(next_hand)]
        .into_iter()
        .find_map(|hand| {
            let (profile, stats) = items[equipment.get(hand.slot())?].attack()?;
            let delta = target_position - position;
            let facing = weapon::weapon_heading(profile, hand, delta);
            let hit =
                weapon::weapon_contact(profile, stats, hand, spatial, guard, position, facing)?;
            (hit.target == target).then_some((hand, facing))
        })
}

fn other_hand(hand: Hand) -> Hand {
    match hand {
        Hand::Main => Hand::Off,
        Hand::Off => Hand::Main,
    }
}

fn strike(
    items: Res<Items>,
    hostility: Res<Hostility>,
    dialogue: Res<Dialogue>,
    time: Res<Time>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut guards: Query<
        (
            Entity,
            &Transform,
            &Equipment,
            &MeleeDamageMultiplier,
            Option<&crate::attributes::AttributeRanks>,
            &mut GuardAction,
            &mut WeaponAttack,
        ),
        (With<GuardPost>, Without<Dead>),
    >,
    mut hits: MessageWriter<Hit>,
) {
    let target = player
        .single()
        .ok()
        .filter(|(_, pose)| !dialogue.is_open() && outpost_defends(&hostility, pose.translation));
    for (entity, pose, equipment, melee, ranks, mut action, mut attack) in &mut guards {
        let Some((player, _)) = target else {
            attack.cancel();
            action.ready = None;
            continue;
        };
        if attack.active() {
            for &hand in Hand::VARIANTS {
                if let Some(hit) = attack.strike(
                    hand,
                    equipment,
                    time.delta_secs()
                        * ranks.map_or(1.0, crate::attributes::AttributeRanks::weapon_speed),
                    *melee,
                    &spatial,
                    entity,
                    pose,
                ) && hit.target == player
                {
                    hits.write(hit);
                }
            }
        } else if let Some(hand) = action.ready.take()
            && attack.begin(hand, equipment, &items, None, false)
        {
            action.next_hand = other_hand(hand);
        }
    }
}

fn sync_gait(mut guards: Query<(&GroundMovement, &mut NpcGait), With<GuardPost>>) {
    for (movement, mut gait) in &mut guards {
        gait.set_if_neq(if !movement.moving {
            NpcGait::Idle
        } else if movement.speed <= Pace::Walk.speed() {
            NpcGait::Walk(movement.speed)
        } else {
            NpcGait::Run(movement.speed)
        });
    }
}

fn resolve_armed_loot(
    mut defeats: MessageReader<ActorDefeated>,
    mut guards: Query<(&Equipment, &mut CorpseLoot), With<GuardPost>>,
    mut commands: Commands,
) {
    for ActorDefeated(entity) in defeats.read() {
        if let Ok((equipment, mut loot)) = guards.get_mut(*entity) {
            loot.stacks = equipment
                .get(EquipmentSlot::MainHand)
                .map(|item| vec![Pickup { item, quantity: 1 }])
                .unwrap_or_default();
            if loot.is_empty() {
                commands.entity(*entity).insert(LootedCorpseFade(0.0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{CombatPlugin, Dead, Health, Hit},
        dialogue::Dialogue,
        hostility::HostilityPlugin,
    };
    use bevy::state::app::StatesPlugin;

    fn outpost_hostile(app: &App) -> bool {
        app.world()
            .resource::<Hostility>()
            .is_hostile(OUTPOST_GROUP)
    }

    fn armed_encounter(dual_wield: bool) -> (App, Entity, Entity) {
        use crate::content::{NpcId, test_items, test_npcs, test_placements};

        let mut app = crate::enemy::tests::test_app_builder();
        app.add_plugins((GuardPlugin, HostilityPlugin))
            .insert_resource(test_placements().clone())
            .insert_resource(crate::content::test_npcs());
        app.finish();
        app.cleanup();
        let items = test_items();
        let (ranks, mut bag, mut equipment) = test_npcs().loadout(NpcId::Sella, items);
        assert_eq!(ranks.effects().health, 120.0);
        assert_eq!(equipment.total_defense(items, false), 8);
        if dual_wield {
            assert!(bag.add(
                crate::inventory::ItemKind::Shortsword,
                2,
                crate::content::test_items()
            ));
            for slot in EquipmentSlot::HANDS {
                assert_eq!(
                    equipment.equip_in(
                        &mut bag,
                        slot,
                        crate::inventory::ItemKind::Shortsword,
                        98,
                        5,
                        items
                    ),
                    Ok(true)
                );
            }
        }
        let weapon = equipment
            .get(EquipmentSlot::MainHand)
            .expect("guard is armed");
        let world = app.world_mut();
        world.resource_mut::<Hostility>().raise(OUTPOST_GROUP);
        let player = world
            .spawn((
                Player::default(),
                Health::new(200.0),
                RigidBody::Static,
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
                Transform::from_xyz(
                    0.0,
                    PLAYER_GROUND_OFFSET,
                    if dual_wield { 1.1 } else { 2.25 },
                ),
            ))
            .id();
        let guard = world
            .spawn((
                GuardPost::West,
                ranks.actor_components(),
                bag,
                equipment,
                WeaponAttack::default(),
                GroundMovement::new(5.5, PLAYER_GROUND_OFFSET),
                Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, 0.0),
                GuardAction {
                    chase_speed: 5.5,
                    next_hand: Hand::Main,
                    ready: None,
                    chasing: false,
                },
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: weapon,
                        quantity: 1,
                    }],
                    area: Area::Surface,
                },
            ))
            .id();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        (app, player, guard)
    }

    #[test]
    fn guard_uses_the_catalog_polearm_damage_and_drops_the_equipped_weapon() {
        let (mut app, player, guard) = armed_encounter(false);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Health>(player)
                .expect("player health")
                .current(),
            144.0
        );
        app.world_mut().write_message(Hit {
            source: player,
            target: guard,
            damage: u16::MAX,
            contact: None,
        });
        app.update();
        let world = app.world();
        assert!(world.get::<Dead>(guard).is_some());
        let loot = world
            .get::<CorpseLoot>(guard)
            .expect("guard corpse")
            .stacks
            .first()
            .copied()
            .expect("unlooted weapon");
        assert_eq!((loot.item.as_str(), loot.quantity), ("guard_polearm", 1));
    }

    #[test]
    fn a_guard_walks_round_a_wall_to_its_post_and_can_engage_again() {
        use crate::{
            content::test_placements,
            enemy::{
                ReturnPath,
                returning_tests::{
                    FROM_WALL_M, RETURN_BUDGET, flat_distance, following, place, walled_app,
                },
            },
            navigation::AgentSize,
            test_app::step_until,
        };

        let home = test_placements()
            .guard_posts()
            .find(|entry| entry.post() == GuardPost::West)
            .expect("the west post")
            .home()
            .translation;
        let origin = home + Vec3::Y * PLAYER_GROUND_OFFSET;
        let mut app = walled_app(home + Vec3::Z * FROM_WALL_M, |app| {
            app.add_plugins((GuardPlugin, HostilityPlugin))
                .insert_resource(test_placements().clone())
                .insert_resource(crate::content::test_npcs());
        });
        let (ranks, bag, equipment) = crate::content::test_npcs()
            .loadout(crate::content::NpcId::Sella, crate::content::test_items());
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_translation(origin + Vec3::Z * 40.0),
            ))
            .id();
        let guard = app
            .world_mut()
            .spawn((
                Enemy,
                GuardPost::West,
                ranks.actor_components(),
                bag,
                equipment,
                WeaponAttack::default(),
                GroundMovement::new(5.5, PLAYER_GROUND_OFFSET),
                ReturnPath::new(AgentSize::Humanoid, Area::Surface),
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
                RigidBody::Kinematic,
                CustomPositionIntegration,
                Transform::from_translation(origin + Vec3::Z * 2.0 * FROM_WALL_M),
                GuardAction {
                    chase_speed: 5.5,
                    next_hand: Hand::Main,
                    ready: None,
                    chasing: false,
                },
            ))
            .id();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert!(following(app.world(), guard), "takes a path");
        step_until(&mut app, RETURN_BUDGET, |world| {
            world
                .get::<Transform>(guard)
                .is_some_and(|pose| pose.translation.xz().distance(home.xz()) < 0.3)
        });
        step_until(&mut app, 100, |world| !following(world, guard));

        place(&mut app, player, origin + Vec3::X * 4.0);
        app.world_mut()
            .resource_mut::<Hostility>()
            .raise(OUTPOST_GROUP);
        step_until(&mut app, RETURN_BUDGET, |world| {
            world
                .get::<Transform>(guard)
                .is_some_and(|pose| pose.translation.x > home.x + 1.0)
        });
        assert!(!following(app.world(), guard), "pursuit holds no path");
        assert!(flat_distance(&app, guard, home) > 0.5);
    }

    #[test]
    fn guard_alternates_hands_with_a_dual_wield_loadout() {
        let (mut app, _, guard) = armed_encounter(true);
        let mut seen = Vec::new();
        for _ in 0..85 {
            app.update();
            let swing = app
                .world()
                .get::<WeaponAttack>(guard)
                .expect("guard attack state");
            for &hand in Hand::VARIANTS {
                if swing.current(hand).is_some() && seen.last() != Some(&hand) {
                    seen.push(hand);
                }
            }
        }
        assert!(
            seen.starts_with(&[Hand::Main, Hand::Off, Hand::Main]),
            "{seen:?}"
        );
    }

    #[test]
    fn only_confirmed_player_hits_on_protected_actors_raise_the_alarm() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            CombatPlugin,
            GuardPlugin,
            HostilityPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_resource::<Dialogue>();
        let world = app.world_mut();
        let player = world.spawn((Player::default(), Transform::default())).id();
        let stranger = world.spawn_empty().id();
        let civilian = world.spawn(Health::new(10.0)).id();
        let protected = world.spawn((OUTPOST_GROUP, Health::new(84.0))).id();
        // Engagement needs a living guard to mobilize.
        world.spawn(GuardPost::East);
        for (source, target, damage) in [
            (player, protected, 0),
            (stranger, protected, 1),
            (player, civilian, 1),
        ] {
            world.write_message(Hit {
                source,
                target,
                damage,
                contact: None,
            });
        }
        app.update();
        assert!(!outpost_hostile(&app));

        for damage in [1, 140] {
            app.world_mut().write_message(Hit {
                source: player,
                target: protected,
                damage,
                contact: None,
            });
            app.update();
            assert!(outpost_hostile(&app));
        }
        assert!(app.world().get::<Dead>(protected).is_some());
        assert_eq!(
            *app.world().resource::<crate::combat::CombatState>(),
            crate::combat::CombatState::Engaged
        );
    }

    #[test]
    fn the_alarm_fails_orren_drill_while_orren_lives_and_a_friendly_rollback_revives_it() {
        use crate::{
            content::NpcId,
            quest::{
                FIND_YOUR_FOOTING, FIND_YOUR_FOOTING_HOSTILE_REASON, QuestAction, QuestOutcome,
                QuestStatus, restore_test_journal, test_journal,
            },
        };

        let mut journal = test_journal();
        journal.record(QuestAction::AcceptedFindYourFooting);
        journal.record(QuestAction::RanToBeacon);
        journal.take_completion_xp();
        let friendly = journal.snapshot();

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            CombatPlugin,
            GuardPlugin,
            HostilityPlugin,
            crate::quest::QuestPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_asset::<StandardMaterial>()
        .init_resource::<Dialogue>()
        .insert_resource(crate::content::test_npcs())
        .insert_resource(journal);
        let world = app.world_mut();
        let player = world.spawn((Player::default(), Health::new(200.0))).id();
        let keeper = world.spawn((OUTPOST_GROUP, Health::new(84.0))).id();
        let orren = world
            .spawn((GuardPost::East, NpcId::Orren, Health::new(140.0)))
            .id();

        world.write_message(Hit {
            source: player,
            target: keeper,
            damage: 10,
            contact: None,
        });
        app.update();

        let world = app.world_mut();
        assert!(world.resource::<Hostility>().is_hostile(OUTPOST_GROUP));
        assert!(
            world.get::<Dead>(orren).is_none(),
            "the alarm needs no death and no pursuit of Orren"
        );
        assert_eq!(
            world.get::<Health>(orren).expect("Orren health").current(),
            140.0
        );
        let mut journal = world.resource_mut::<crate::quest::QuestJournal>();
        assert_eq!(
            journal.status(FIND_YOUR_FOOTING),
            Some(QuestStatus::Failed),
            "any protected actor raises the alarm the guards share"
        );
        assert!(matches!(
            &journal
                .entries()
                .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
                .expect("failed drill")
                .1
                .outcome,
            QuestOutcome::Failed(reason) if reason.as_str() == FIND_YOUR_FOOTING_HOSTILE_REASON
        ));
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));
        assert_eq!(journal.take_completion_xp(), 0);
        journal.record(QuestAction::SprintedToDummy);
        journal.record(QuestAction::ReportedFindYourFooting);
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert_eq!(journal.take_completion_xp(), 0);

        // Rollback to the friendly checkpoint replaces the journal and
        // clears the alarm together: the drill stands active again
        // until a fresh alarm ends it again with the same reason.
        let restored = restore_test_journal(&friendly);
        world.insert_resource(Hostility::default());
        world.insert_resource(restored);
        app.update();
        let journal = app.world().resource::<crate::quest::QuestJournal>();
        assert!(!journal.guard_hostile());
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::SprintedToDummy));
        assert!(journal.is_tracked(FIND_YOUR_FOOTING));

        app.world_mut().write_message(Hit {
            source: player,
            target: keeper,
            damage: 10,
            contact: None,
        });
        app.update();
        let journal = app.world().resource::<crate::quest::QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
    }

    #[test]
    fn the_alarm_survives_leaving_the_outpost_and_applies_again_on_return() {
        let mut hostility = Hostility::default();
        let center = Vec3::new(OUTPOST_CENTER_XZ.x, 0.0, OUTPOST_CENTER_XZ.y);
        assert!(!outpost_defends(&hostility, center));
        hostility.raise(OUTPOST_GROUP);
        for entry in crate::content::test_placements().guard_posts() {
            assert!(outpost_defends(&hostility, entry.home().translation));
        }
        assert!(outpost_defends(&hostility, WorldLayout::Campaign.keeper()));
        assert!(outpost_defends(
            &hostility,
            center + Vec3::X * OUTPOST_RADIUS_M
        ));
        assert!(!outpost_defends(
            &hostility,
            center + Vec3::X * (OUTPOST_RADIUS_M + 0.1)
        ));
        assert!(outpost_defends(&hostility, center));
    }
}
