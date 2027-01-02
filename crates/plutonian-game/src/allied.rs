//! Reusable allied-versus-hostile Plutonian faction combat.
//!
//! Non-player Plutonian actors carrying [`AlliedFighter`] and [`AlliedAction`]
//! acquire hostile opposing targets, path to them over the humanoid navigation
//! mesh, and strike through the shared melee resolver in
//! [`crate::guard::choose_strike`] and [`crate::guard::advance_strike`].
//!
//! Friendly-fire rules follow [`Hostility`]: while an ally's optional
//! [`DefenseGroup`] is not hostile to the player, it never targets the player
//! or fellow allies of the same [`Faction`]. If the player intentionally hits
//! an ally carrying a [`DefenseGroup`], [`HostilityPlugin`](crate::hostility::HostilityPlugin)
//! raises that group's alarm and the fighter turns hostile toward the player.

use crate::{
    GameState,
    attributes::{AttributeRanks, CarryLimits, MeleeDamageMultiplier},
    clan::{ClanCasterAction, ClanHunterAction},
    combat::{CombatSystems, ConfirmedHit, Dead, Hit, HitReaction, RemoveColliderOnDeath},
    content::{ActorCapability, ActorKind, Items},
    dialogue::Dialogue,
    enemy::{self, EncounterClass, Enemy, GroundMovement, ReturnPath},
    equipment::Equipment,
    experience::ExperienceReward,
    guard::{StrikeState, advance_strike, choose_strike, gait_for},
    hostility::{DefenseGroup, Faction, Hostility},
    interaction::{CorpseLoot, InteractionSystems},
    inventory::Inventory,
    navigation::{AgentSize, PathQueue},
    player::{
        NpcGait, PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M, Player,
    },
    save::EncounterId,
    statuses::{ActorStatuses, StatusProfile},
    weapon::{WeaponAttack, WeaponStance},
    world::{AreaId, SessionEntity, WorldLayout},
};
use avian3d::prelude::*;
use bevy::prelude::*;

const HOME_STOP_DISTANCE_M: f32 = 0.2;

/// Distance multiplier applied to the current target or most recent attacker
/// when comparing candidates, so fighters stay committed instead of
/// ping-ponging between nearly equidistant foes.
const THREAT_DISTANCE_FACTOR: f32 = 0.75;

/// Body-center position of an allied fighter, lifting feet-origin actors
/// (`ground_offset == 0.0`, such as stationed NPCs) to torso height so sight
/// rays, melee sweeps, and enemy spells target the capsule rather than the floor.
pub(crate) fn body_center(position: Vec3, ground_offset: f32) -> Vec3 {
    position + Vec3::Y * (PLAYER_GROUND_OFFSET - ground_offset)
}

/// A sighted combatant candidate with its floor position for navmesh queries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TargetCandidate {
    pub(crate) entity: Entity,
    pub(crate) position: Vec3,
    pub(crate) ground: Vec3,
}

/// Choose the best target from sighted `candidates` by horizontal proximity,
/// biasing toward the current target and most recent attacker to prevent
/// oscillation. Ties break deterministically by entity ID.
pub(crate) fn select_best_target(
    position: Vec3,
    candidates: impl IntoIterator<Item = TargetCandidate>,
    current: Option<Entity>,
    last_attacker: Option<Entity>,
) -> Option<TargetCandidate> {
    let factor_sq = THREAT_DISTANCE_FACTOR * THREAT_DISTANCE_FACTOR;
    let mut best: Option<(TargetCandidate, f32)> = None;
    for candidate in candidates {
        let dist_sq = position.xz().distance_squared(candidate.position.xz());
        let is_preferred =
            current == Some(candidate.entity) || last_attacker == Some(candidate.entity);
        let score = if is_preferred {
            dist_sq * factor_sq
        } else {
            dist_sq
        };
        let wins = match best {
            None => true,
            Some((prev, prev_score)) => {
                score
                    .total_cmp(&prev_score)
                    .then_with(|| candidate.entity.cmp(&prev.entity))
                    == std::cmp::Ordering::Less
            }
        };
        if wins {
            best = Some((candidate, score));
        }
    }
    best.map(|(candidate, _)| candidate)
}

/// Configuration for a non-player Plutonian allied fighter.
#[derive(Component, Clone, Copy, Debug)]
pub struct AlliedFighter {
    pub home: Transform,
    pub faction: Faction,
    pub speed_mps: f32,
    pub sight_m: f32,
    pub leash_m: f32,
}

/// High-level combat state for an [`AlliedFighter`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlliedPhase {
    #[default]
    Idle,
    Engaged,
    Returning,
}

/// Per-frame AI and melee swing state for an [`AlliedFighter`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct AlliedAction {
    pub phase: AlliedPhase,
    pub target: Option<Entity>,
    pub last_attacker: Option<Entity>,
    pub(crate) strike: StrikeState,
}

impl AlliedAction {
    /// Whether this fighter is currently engaged in combat.
    pub fn engaged(&self) -> bool {
        self.phase == AlliedPhase::Engaged
    }
}

/// Registers allied fighter planning, melee strikes, attacker tracking, and gait sync.
pub struct AlliedPlugin;

impl Plugin for AlliedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            plan_allied_fighters
                .after(enemy::snapshot_crowd)
                .before(enemy::follow_return_paths)
                .run_if(in_state(GameState::Playing))
                .run_if(enemy::no_dialogue)
                .run_if(any_with_component::<AlliedAction>),
        )
        .add_systems(
            FixedUpdate,
            sync_gait
                .after(enemy::move_ground_enemies)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            Update,
            strike_allied_fighters
                .run_if(any_with_component::<AlliedAction>)
                .after(InteractionSystems)
                .in_set(CombatSystems::Detect)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            Update,
            record_allied_attackers
                .in_set(CombatSystems::React)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

/// Parameters for spawning a reusable allied Plutonian fighter.
pub struct AlliedSpawnParams {
    pub name: String,
    pub area: AreaId,
    pub id: EncounterId,
    pub class: EncounterClass,
    pub group: Option<DefenseGroup>,
    pub faction: Faction,
    pub home: Transform,
    pub speed_mps: f32,
    pub sight_m: f32,
    pub leash_m: f32,
    pub xp: u16,
}

/// Spawn a humanoid allied fighter with standard physics, combat, navmesh
/// pathfinding, and save-persistence components.
pub fn spawn_allied_fighter(
    commands: &mut Commands,
    params: AlliedSpawnParams,
    ranks: AttributeRanks,
    inventory: Inventory,
    equipment: Equipment,
) -> Entity {
    let mut entity = commands.spawn((
        (
            SessionEntity,
            params.id,
            params.class,
            Name::new(params.name),
            AlliedFighter {
                home: params.home,
                faction: params.faction,
                speed_mps: params.speed_mps,
                sight_m: params.sight_m,
                leash_m: params.leash_m,
            },
            AlliedAction::default(),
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
            params.home,
            Visibility::default(),
        ),
        (
            StatusProfile::new(
                ActorKind::Npc,
                [ActorCapability::Movement, ActorCapability::MeleeAttack],
            ),
            ActorStatuses::default(),
            GroundMovement::new(params.speed_mps, PLAYER_GROUND_OFFSET),
            ReturnPath::new(AgentSize::Humanoid, params.area),
            HitReaction::new(enemy::HIT_REACTION_SECONDS),
            RemoveColliderOnDeath,
            ExperienceReward::new(params.xp),
            CorpseLoot::empty(params.area),
        ),
    ));
    if let Some(group) = params.group {
        entity.insert(group);
    }
    entity.id()
}

fn record_allied_attackers(
    mut hits: MessageReader<ConfirmedHit>,
    mut allies: Query<&mut AlliedAction, (With<AlliedFighter>, Without<Dead>)>,
    living: Query<(), Without<Dead>>,
) {
    for hit in hits.read() {
        if living.contains(hit.source)
            && let Ok(mut action) = allies.get_mut(hit.target)
        {
            action.last_attacker = Some(hit.source);
        }
    }
}

fn is_enemy_hostile(
    group: Option<&DefenseGroup>,
    caster: Option<&ClanCasterAction>,
    hunter: Option<&ClanHunterAction>,
    hostility: &Hostility,
    ally_faction: Faction,
) -> bool {
    let Some(group) = group else {
        return true;
    };
    if group.faction == ally_faction {
        return false;
    }
    hostility.is_hostile(*group)
        || group.engage_on_sight
        || caster.is_some_and(ClanCasterAction::engaged)
        || hunter.is_some_and(ClanHunterAction::engaged)
}

#[expect(
    clippy::too_many_arguments,
    reason = "one focused system with explicit ECS dependencies"
)]
fn plan_allied_fighters(
    crowd: Res<enemy::PursuitCrowd>,
    time: Res<Time<Fixed>>,
    items: Res<Items>,
    hostility: Res<Hostility>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<WorldLayout>>,
    players: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    enemies: Query<
        (
            Entity,
            &Transform,
            Option<&DefenseGroup>,
            Option<&ClanCasterAction>,
            Option<&ClanHunterAction>,
        ),
        (
            With<Enemy>,
            Without<AlliedFighter>,
            Without<crate::frost_puff::FrostPuff>,
            Without<Dead>,
        ),
    >,
    mut allies: Query<
        (
            Entity,
            &AlliedFighter,
            Option<&DefenseGroup>,
            &mut Transform,
            &mut GroundMovement,
            &mut AlliedAction,
            &WeaponAttack,
            &Equipment,
            &Inventory,
            &CarryLimits,
            Option<&mut ReturnPath>,
        ),
        (Without<Player>, Without<Enemy>, Without<Dead>),
    >,
    mut sighted: Local<Vec<TargetCandidate>>,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let player = players.single().ok();
    for (
        entity,
        ally,
        group,
        mut pose,
        mut movement,
        mut action,
        attack,
        equipment,
        bag,
        limits,
        mut path,
    ) in &mut allies
    {
        movement.destination = None;
        movement.speed =
            limits.ground_speed(bag.carried_weight_hg(equipment, &items), ally.speed_mps);
        action.strike.ready = None;
        let position = pose.translation;
        let body_pos = body_center(position, movement.ground_offset);
        let hostile_to_player = group.is_some_and(|g| hostility.is_hostile(*g))
            || player.is_some_and(|(p, _)| action.last_attacker == Some(p));
        let returning = action.phase == AlliedPhase::Returning;
        sighted.clear();
        if hostile_to_player {
            if let Some((player_entity, player_pose)) = player {
                let sighting = enemy::sight_target(
                    &spatial,
                    &crowd.sight,
                    body_pos,
                    Some(player_pose.translation),
                    ally.home.translation,
                    ally.sight_m,
                    ally.leash_m,
                );
                if sighting.can_reacquire(returning) {
                    sighted.push(TargetCandidate {
                        entity: player_entity,
                        position: player_pose.translation,
                        ground: enemy::target_ground(&crowd, &spatial, player_pose.translation),
                    });
                }
            }
        } else {
            for (enemy_entity, enemy_pose, enemy_group, caster, hunter) in &enemies {
                let attacker = action.last_attacker == Some(enemy_entity);
                if !attacker
                    && !is_enemy_hostile(enemy_group, caster, hunter, &hostility, ally.faction)
                {
                    continue;
                }
                let sighting = enemy::sight_target(
                    &spatial,
                    &crowd.sight,
                    body_pos,
                    Some(enemy_pose.translation),
                    ally.home.translation,
                    ally.sight_m,
                    ally.leash_m,
                );
                if sighting.sees_target || (attacker && sighting.has_sight) {
                    sighted.push(TargetCandidate {
                        entity: enemy_entity,
                        position: enemy_pose.translation,
                        ground: crowd.actor_ground(enemy_entity, || {
                            enemy::ground_under(&spatial, &crowd.sight, enemy_pose.translation)
                        }),
                    });
                }
            }
        }
        let Some(chosen) = select_best_target(
            position,
            sighted.iter().copied(),
            action.target,
            action.last_attacker,
        ) else {
            action.target = None;
            action.last_attacker = None;
            if position.xz().distance(ally.home.translation.xz()) > HOME_STOP_DISTANCE_M {
                action.phase = AlliedPhase::Returning;
                movement.homeward = Some(ally.home.translation);
            } else {
                action.phase = AlliedPhase::Idle;
                pose.set_if_neq(pose.with_rotation(ally.home.rotation));
                if let Some(path) = path.as_deref_mut() {
                    path.clear();
                }
            }
            continue;
        };
        action.target = Some(chosen.entity);
        action.phase = AlliedPhase::Engaged;
        if attack.active() {
            continue;
        }
        if let Some((hand, facing)) = choose_strike(
            &items,
            equipment,
            action.strike.next_hand,
            &spatial,
            entity,
            chosen.entity,
            body_pos,
            chosen.position,
        ) {
            pose.rotation = facing;
            action.strike.ready = Some(hand);
        } else {
            movement.destination = Some(enemy::pursue_destination(
                entity,
                position,
                chosen.position,
                chosen.ground,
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

fn strike_allied_fighters(
    items: Res<Items>,
    dialogue: Res<Dialogue>,
    time: Res<Time>,
    spatial: SpatialQuery,
    living: Query<(), Without<Dead>>,
    mut allies: Query<
        (
            Entity,
            &Transform,
            &GroundMovement,
            &Equipment,
            &MeleeDamageMultiplier,
            Option<&AttributeRanks>,
            &mut AlliedAction,
            &mut WeaponAttack,
        ),
        (With<AlliedFighter>, Without<Dead>),
    >,
    mut hits: MessageWriter<Hit>,
) {
    for (entity, pose, movement, equipment, melee, ranks, mut action, mut attack) in &mut allies {
        let target = action
            .target
            .filter(|t| !dialogue.is_open() && action.engaged() && living.contains(*t));
        let Some(target) = target else {
            attack.cancel();
            action.strike.ready = None;
            continue;
        };
        let body_pose =
            pose.with_translation(body_center(pose.translation, movement.ground_offset));
        advance_strike(
            &mut attack,
            &mut action.strike,
            equipment,
            *melee,
            ranks,
            time.delta_secs(),
            &items,
            &spatial,
            entity,
            &body_pose,
            target,
            &mut hits,
        );
    }
}

fn sync_gait(mut allies: Query<(&GroundMovement, &mut NpcGait), With<AlliedFighter>>) {
    for (movement, mut gait) in &mut allies {
        gait.set_if_neq(gait_for(movement));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        clan::{BASIN_PATROL_GROUP, ClanPlugin, spawn_fighter},
        combat::Health,
        content::{
            ContentId, EnemyArchetype, test_enemies, test_items, test_npcs, test_placements,
            test_statuses,
        },
        controls::Keybinds,
        experience::{DiscoveredLocations, Experience, ExperiencePlugin, LastDiscovery},
        guard::OUTPOST_GROUP,
        hostility::HostilityPlugin,
        inventory::ItemKind,
        player::CharacterProgress,
        powers::PowersPlugin,
        ranged::RangedPlugin,
        test_app::{STEP, spawn_static_floor, step_until},
    };
    use bevy::ecs::system::RunSystemOnce;
    use std::sync::{Arc, Mutex};

    fn allied_test_app() -> App {
        let mut app = crate::enemy::tests::test_app_builder();
        app.add_plugins((
            AlliedPlugin,
            ClanPlugin,
            HostilityPlugin,
            PowersPlugin,
            RangedPlugin,
            ExperiencePlugin,
        ))
        .add_message::<crate::save::RenewArea>()
        .insert_resource(test_enemies().clone())
        .insert_resource(test_placements().clone())
        .insert_resource(test_statuses().clone())
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Keybinds>()
        .init_resource::<crate::quest::QuestJournal>()
        .insert_resource(Time::<Fixed>::from_duration(STEP));
        crate::test_app::finish_app(&mut app, 3);
        app
    }

    fn spawn_player(app: &mut App, position: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Player::default(),
                Health::new(500.0),
                Experience::default(),
                CharacterProgress::default(),
                DiscoveredLocations::default(),
                LastDiscovery::default(),
                RigidBody::Static,
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
                Transform::from_translation(position),
            ))
            .id()
    }

    fn spawn_ally(
        app: &mut App,
        id: &str,
        home: Vec3,
        group: Option<DefenseGroup>,
        health: f64,
    ) -> Entity {
        let items = test_items().clone();
        let npcs = test_npcs();
        let (mut ranks, mut bag, mut equipment) =
            crate::content::npc_loadout(&npcs, crate::content::NpcId::Sella, &items);
        if equipment
            .weapon(crate::equipment::EquipmentSlot::MainHand, &items)
            .is_none()
        {
            assert!(bag.add(ItemKind::Shortsword, 1, &items));
            let _ = equipment.equip_in(
                &mut bag,
                crate::equipment::EquipmentSlot::MainHand,
                ItemKind::Shortsword,
                98,
                5,
                &items,
            );
        }
        let _ = &mut ranks;
        let spawned: Arc<Mutex<Option<Entity>>> = Arc::new(Mutex::new(None));
        let captured = Arc::clone(&spawned);
        let id = ContentId::new(id);
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                let entity = spawn_allied_fighter(
                    &mut commands,
                    AlliedSpawnParams {
                        name: "Allied Miner".to_owned(),
                        area: AreaId::NivalisBasin,
                        id: EncounterId::Added(id),
                        class: EncounterClass::Consequential,
                        group,
                        faction: Faction::Nivalis,
                        home: Transform::from_translation(home),
                        speed_mps: 5.5,
                        sight_m: 16.0,
                        leash_m: 20.0,
                        xp: 25,
                    },
                    ranks.clone(),
                    bag.clone(),
                    equipment.clone(),
                );
                *captured.lock().expect("spawn capture") = Some(entity);
            })
            .expect("ally spawn system");
        let entity = spawned
            .lock()
            .expect("spawn capture")
            .expect("ally spawned");
        let mut h = app.world_mut().get_mut::<Health>(entity).expect("health");
        h.set_maximum(health);
        h.set_current(health);
        entity
    }

    fn spawn_clan(
        app: &mut App,
        archetype: EnemyArchetype,
        home: Vec3,
        id: &str,
        class: EncounterClass,
        group: DefenseGroup,
    ) -> Entity {
        let enemies = test_enemies().clone();
        let items = test_items().clone();
        let spawned: Arc<Mutex<Option<Entity>>> = Arc::new(Mutex::new(None));
        let captured = Arc::clone(&spawned);
        let id = ContentId::new(id);
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                let definition = enemies
                    .get(archetype.id())
                    .expect("shipped clan definition");
                let entity = spawn_fighter(
                    &mut commands,
                    None,
                    definition,
                    &items,
                    Transform::from_translation(home),
                    AreaId::NivalisBasin,
                    EncounterId::Added(id),
                    class,
                    group,
                );
                *captured.lock().expect("spawn capture") = Some(entity);
            })
            .expect("clan spawn system");
        spawned
            .lock()
            .expect("spawn capture")
            .expect("fighter spawned")
    }

    #[test]
    fn target_selection_balances_proximity_and_threat_bias() {
        let near = Entity::from_bits(1);
        let slightly_farther = Entity::from_bits(2);
        let much_farther = Entity::from_bits(3);
        let cases = [
            // (current, last_attacker, expected)
            (None, None, Some(near)),
            (Some(slightly_farther), None, Some(slightly_farther)),
            (None, Some(slightly_farther), Some(slightly_farther)),
            // Bias does not override a target that is much closer.
            (Some(much_farther), None, Some(near)),
        ];
        for (current, last_attacker, expected) in cases {
            let candidates = [
                TargetCandidate {
                    entity: near,
                    position: Vec3::new(0.0, 0.0, 4.0),
                    ground: Vec3::ZERO,
                },
                TargetCandidate {
                    entity: slightly_farther,
                    position: Vec3::new(0.0, 0.0, 4.8),
                    ground: Vec3::ZERO,
                },
                TargetCandidate {
                    entity: much_farther,
                    position: Vec3::new(0.0, 0.0, 12.0),
                    ground: Vec3::ZERO,
                },
            ];
            let chosen = select_best_target(Vec3::ZERO, candidates, current, last_attacker);
            assert_eq!(chosen.map(|c| c.entity), expected);
        }
    }

    #[test]
    fn ally_engages_hunter_and_caster_draws_pressure_and_disengages_on_victory() {
        let mut app = allied_test_app();
        spawn_static_floor(&mut app);
        // Player stands well back so allies and Clan fighters draw each other.
        let player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, -14.0));
        let ally = spawn_ally(
            &mut app,
            "test_ally_survivor",
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            400.0,
        );
        let hunter = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
            "test_clan_hunter_vs_ally",
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );
        let caster = spawn_clan(
            &mut app,
            EnemyArchetype::ClanCaster,
            Vec3::new(3.0, PLAYER_GROUND_OFFSET, 6.0),
            "test_clan_caster_vs_ally",
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );

        let ally_initial = app.world().get::<Health>(ally).expect("ally hp").current();
        let hunter_initial = app
            .world()
            .get::<Health>(hunter)
            .expect("hunter hp")
            .current();
        let caster_initial = app
            .world()
            .get::<Health>(caster)
            .expect("caster hp")
            .current();

        // Step until both Clan fighters are engaged and damage has traded.
        let mut ally_damaged = false;
        let mut enemy_damaged = false;
        step_until(&mut app, 400, |world| {
            ally_damaged |= world.get::<Health>(ally).expect("ally hp").current() < ally_initial;
            enemy_damaged |= world.get::<Health>(hunter).expect("hunter hp").current()
                < hunter_initial
                || world.get::<Health>(caster).expect("caster hp").current() < caster_initial;
            ally_damaged && enemy_damaged
        });
        assert!(
            app.world()
                .get::<Health>(player)
                .expect("player hp")
                .is_full(),
            "distant player stays unharmed while ally fights"
        );

        // Defeat both Clan fighters and verify the surviving ally disengages cleanly.
        for enemy in [hunter, caster] {
            app.world_mut()
                .get_mut::<Health>(enemy)
                .expect("enemy hp")
                .set_current(0.0);
        }
        step_until(&mut app, 250, |world| {
            let action = world.get::<AlliedAction>(ally).expect("ally action");
            action.target.is_none() && !action.engaged()
        });
    }

    #[test]
    fn clan_caster_crystal_bolt_damages_allied_fighter_and_can_kill_permanently() {
        let mut app = allied_test_app();
        spawn_static_floor(&mut app);
        // Keep player out of sight/leash so Caster targets only the ally.
        let _player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, -19.0));
        let ally = spawn_ally(
            &mut app,
            "test_ally_bolt_target",
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            10.0,
        );
        // Place Caster at its preferred firing distance with a clear line.
        let _caster = spawn_clan(
            &mut app,
            EnemyArchetype::ClanCaster,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 6.0),
            "test_caster_vs_fragile_ally",
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );

        step_until(&mut app, 400, |world| world.get::<Dead>(ally).is_some());
    }

    #[test]
    fn ally_ignores_player_and_fellows_until_player_attacks_then_turns_hostile() {
        let mut app = allied_test_app();
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0));
        let ally_a = spawn_ally(
            &mut app,
            "test_ally_a",
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 2.0),
            Some(OUTPOST_GROUP),
            200.0,
        );
        let ally_b = spawn_ally(
            &mut app,
            "test_ally_b",
            Vec3::new(1.5, PLAYER_GROUND_OFFSET, 2.0),
            Some(OUTPOST_GROUP),
            200.0,
        );
        let ungrouped = spawn_ally(
            &mut app,
            "test_ally_ungrouped",
            Vec3::new(-1.5, PLAYER_GROUND_OFFSET, 2.0),
            None,
            200.0,
        );

        for _ in 0..30 {
            app.update();
        }
        assert!(
            app.world().get::<Health>(player).expect("player").is_full(),
            "allies do not attack the player while allied"
        );
        assert!(
            app.world().get::<Health>(ally_b).expect("ally_b").is_full(),
            "allies do not attack each other"
        );
        assert!(
            app.world()
                .get::<AlliedAction>(ally_a)
                .expect("action")
                .target
                .is_none(),
            "idle allies acquire no target when no enemies are present"
        );

        // Player intentionally strikes ally_a -> raises OUTPOST_GROUP hostility.
        app.world_mut().write_message(Hit {
            source: player,
            target: ally_a,
            damage: 5,
            contact: None,
        });
        step_until(&mut app, 60, |world| {
            world.resource::<Hostility>().is_hostile(OUTPOST_GROUP)
                && world.get::<AlliedAction>(ally_a).expect("action").target == Some(player)
        });

        // Player intentionally strikes an ungrouped ally -> it still retaliates.
        app.world_mut().write_message(Hit {
            source: player,
            target: ungrouped,
            damage: 5,
            contact: None,
        });
        step_until(&mut app, 60, |world| {
            world.get::<AlliedAction>(ungrouped).expect("action").target == Some(player)
        });
    }

    #[test]
    fn ally_hit_raises_whole_clan_camp_alarm() {
        use crate::clan::HUNTING_CAMP_GROUP;

        let mut app = allied_test_app();
        spawn_static_floor(&mut app);
        let _player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, -18.0));
        let ally = spawn_ally(
            &mut app,
            "test_ally_provoker",
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            200.0,
        );
        let struck = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 3.0),
            "test_camp_struck",
            EncounterClass::Consequential,
            HUNTING_CAMP_GROUP,
        );
        let _bystander = spawn_clan(
            &mut app,
            EnemyArchetype::ClanCaster,
            Vec3::new(4.0, PLAYER_GROUND_OFFSET, 6.0),
            "test_camp_bystander",
            EncounterClass::Consequential,
            HUNTING_CAMP_GROUP,
        );
        assert!(
            !app.world()
                .resource::<Hostility>()
                .is_hostile(HUNTING_CAMP_GROUP)
        );

        app.world_mut().write_message(Hit {
            source: ally,
            target: struck,
            damage: 5,
            contact: None,
        });
        step_until(&mut app, 20, |world| {
            world.resource::<Hostility>().is_hostile(HUNTING_CAMP_GROUP)
        });
    }

    #[test]
    fn consequential_xp_requires_player_damage_even_when_allies_finish_enemy() {
        let mut app = allied_test_app();
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, -14.0));
        let hunter_solo = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
            "test_hunter_solo_kill",
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );
        let hunter_assisted = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(3.0, PLAYER_GROUND_OFFSET, 4.0),
            "test_hunter_assisted_kill",
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );
        let ally = spawn_ally(
            &mut app,
            "test_ally_xp_helper",
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 2.0),
            None,
            400.0,
        );

        // Ally kills hunter_solo without player damage -> 0 XP.
        app.world_mut().write_message(Hit {
            source: ally,
            target: hunter_solo,
            damage: 500,
            contact: None,
        });
        app.update();
        assert!(app.world().get::<Dead>(hunter_solo).is_some());
        assert_eq!(
            app.world().get::<Experience>(player).expect("xp").0,
            0,
            "no XP when ally kills consequential enemy without player damage"
        );

        // Player chips hunter_assisted, ally lands final blow -> player earns XP.
        app.world_mut().write_message(Hit {
            source: player,
            target: hunter_assisted,
            damage: 2,
            contact: None,
        });
        app.update();
        app.world_mut().write_message(Hit {
            source: ally,
            target: hunter_assisted,
            damage: 500,
            contact: None,
        });
        app.update();
        assert!(app.world().get::<Dead>(hunter_assisted).is_some());
        assert!(
            app.world().get::<Experience>(player).expect("xp").0 > 0,
            "player earns XP when contributing damage before ally's killing blow"
        );
    }

    #[test]
    fn consequential_ally_and_enemy_deaths_persist_across_area_transfer() {
        let mut app = allied_test_app();
        app.init_resource::<crate::save::LiveAreaRecords>()
            .insert_resource(test_npcs());
        spawn_static_floor(&mut app);
        let _player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, -14.0));
        let dead_ally_id = "test_persist_dead_ally";
        let living_ally_id = "test_persist_living_ally";
        let dead_enemy_id = "test_persist_dead_enemy";
        let dead_ally = spawn_ally(
            &mut app,
            dead_ally_id,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            100.0,
        );
        let living_ally = spawn_ally(
            &mut app,
            living_ally_id,
            Vec3::new(2.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            100.0,
        );
        let dead_enemy = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 5.0),
            dead_enemy_id,
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );

        // Kill one ally and one enemy; leave the second ally alive.
        app.world_mut()
            .get_mut::<Health>(dead_ally)
            .expect("hp")
            .set_current(0.0);
        app.world_mut().entity_mut(dead_ally).insert(Dead);
        app.world_mut()
            .get_mut::<Health>(dead_enemy)
            .expect("hp")
            .set_current(0.0);
        app.world_mut().entity_mut(dead_enemy).insert(Dead);

        // Capture records for NivalisBasin, despawn, respawn fresh, and restore.
        crate::save::capture_area_records(app.world_mut(), AreaId::NivalisBasin);
        for entity in [dead_ally, living_ally, dead_enemy] {
            app.world_mut().despawn(entity);
        }

        let new_dead_ally = spawn_ally(
            &mut app,
            dead_ally_id,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            100.0,
        );
        let new_living_ally = spawn_ally(
            &mut app,
            living_ally_id,
            Vec3::new(2.0, PLAYER_GROUND_OFFSET, 0.0),
            None,
            100.0,
        );
        let new_dead_enemy = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, 5.0),
            dead_enemy_id,
            EncounterClass::Consequential,
            BASIN_PATROL_GROUP,
        );

        crate::save::restore_area_records(
            app.world_mut(),
            AreaId::NivalisBasin,
            crate::save::LiveRestoreMode::Reentry,
        );
        assert!(
            app.world().get::<Dead>(new_dead_ally).is_some(),
            "dead consequential ally stays dead after Area transfer"
        );
        assert!(
            app.world().get::<Dead>(new_living_ally).is_none(),
            "living ally stays alive after Area transfer"
        );
        assert!(
            app.world().get::<Dead>(new_dead_enemy).is_some(),
            "dead consequential enemy stays dead after Area transfer"
        );
    }
}
