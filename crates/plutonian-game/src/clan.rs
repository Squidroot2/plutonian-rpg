//! Clan squads: Plutonian Casters and Hunters defending one camp.
//!
//! A camp is a [`DefenseGroup`]: every fighter carries the same group, so
//! a confirmed player hit on any member provokes the whole camp through
//! the shared [`Hostility`](crate::hostility::Hostility) record, and no
//! fighter acts hostily until that alarm is raised. Fighters spawn from
//! encounter placements through [`ClanPlugin`]'s own observer (the
//! creature spawner cannot dress a humanoid), and disposable camps renew
//! through its renewal system under the same sleep rules as wildlife.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use crate::{
    GameState,
    allied::{AlliedFighter, TargetCandidate, select_best_target},
    appearance::bind_actor_appearance,
    attributes::{AttributeRanks, CarryLimits, MeleeDamageMultiplier},
    combat::{
        ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health, Hit, HitReaction,
        RemoveColliderOnDeath, Uumma,
    },
    content::{
        ActorCapability, ActorKind, AppearanceChoices, Areas, CLEARED_ICE_VAULT, ClanCasterConfig,
        ClanHunterConfig, ContentId, Enemies, EnemyArchetype, EnemyDefinition, Items,
        PlacedEncounter, Placements, PlutonianAppearance, PowerTargeting, Powers, SurfaceRole,
        clan_loadout, encounter_home,
    },
    dialogue::Dialogue,
    enemy::{self, DESTINATION_EPSILON_SQUARED, EncounterClass, Enemy, GroundMovement, LootTable},
    equipment::{Equipment, bind_equipment_attachments},
    experience::ExperienceReward,
    guard::{StrikeState, advance_strike, choose_strike, gait_for},
    hostility::{DefenseGroup, Hostility, RaiseAlarm},
    interaction::{CorpseLoot, InteractionSystems},
    inventory::Inventory,
    loading::{GameAssets, PendingScene, scene_ready},
    navigation::{AgentSize, PathQueue},
    player::{
        ActorVisual, NpcGait, PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET,
        PLUTONIAN_COLLIDER_RADIUS_M, Player, bind_actor_animation,
    },
    powers::{CastCycle, KnownPowers, RequestCast, caster_components},
    quest::{FactId, QuestJournal},
    ranged::power_release_point,
    save::{BedSaveSet, EncounterId},
    statuses::{ActorStatuses, StatusProfile},
    terrain::ground_heading,
    weapon::{WeaponAttack, WeaponStance},
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

/// The story hunting camp beyond Clara Abbey, the disposable Basin patrol,
/// the permanent garrison occupying the methane mine, and the repeatable
/// Ice Vault hideout squad.
pub use plutonian_content::{
    BASIN_PATROL_GROUP, HUNTING_CAMP_GROUP, ICE_VAULT_GROUP, METHANE_MINE_GROUP,
};

/// Repeatable Clan hideout squads whose full defeat in one visit records a
/// durable one-time clear fact once (shared across #1120, #1121, and #1122).
const HIDEOUT_CLEAR_FACTS: [(DefenseGroup, FactId); 1] = [(ICE_VAULT_GROUP, CLEARED_ICE_VAULT)];

/// How far inside the preferred firing distance still counts as the
/// firing band, mirroring the Spitter roach's tolerance.
const FIRING_ARRIVAL_TOLERANCE_M: f32 = 0.25;
const HOME_STOP_DISTANCE_M: f32 = 0.2;
/// The uniform visual scale range a Clan appearance may author,
/// mirroring the NPC catalog bound.
const APPEARANCE_SCALES: RangeInclusive<f32> = 0.5..=2.0;

/// A mid-range Uumma fighter marker.
#[derive(Component, Clone, Copy, Debug)]
pub struct ClanCaster;

/// A melee escort marker.
#[derive(Component, Clone, Copy, Debug)]
pub struct ClanHunter;

/// One Caster's planner state.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum CasterPhase {
    /// At home in a camp that has not been provoked.
    Waiting,
    /// Engaging the player who provoked the camp.
    Engaged,
    Searching {
        last_seen: Vec3,
        remaining: f32,
    },
    Returning,
}

/// Per-Caster AI state: home anchor, catalog tuning, and cast recovery.
#[derive(Component, Clone, Copy, Debug)]
pub struct ClanCasterAction {
    home: Transform,
    config: ClanCasterConfig,
    phase: CasterPhase,
    last_seen: Option<Vec3>,
    target: Option<Entity>,
    last_attacker: Option<Entity>,
    recovery: f32,
    was_casting: bool,
}

impl ClanCasterAction {
    /// Whether this Caster currently counts as a combat threat.
    pub(crate) fn engaged(&self) -> bool {
        matches!(
            self.phase,
            CasterPhase::Engaged | CasterPhase::Searching { .. }
        )
    }
}

/// One Hunter's pursuit phase, following the shared sight, search,
/// leash, and return rules like every ground pursuer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HunterPhase {
    /// At home in a camp that has not been provoked.
    Waiting,
    /// Pursuing a sighted player.
    Engaged,
    Searching {
        last_seen: Vec3,
        remaining: f32,
    },
    Returning,
}

/// Per-Hunter AI state: home anchor, catalog tuning, hand alternation.
#[derive(Component, Clone, Copy, Debug)]
pub struct ClanHunterAction {
    home: Transform,
    config: ClanHunterConfig,
    phase: HunterPhase,
    last_seen: Option<Vec3>,
    target: Option<Entity>,
    last_attacker: Option<Entity>,
    strike: StrikeState,
}

impl ClanHunterAction {
    /// Whether this Hunter currently counts as a combat threat.
    pub(crate) fn engaged(&self) -> bool {
        matches!(
            self.phase,
            HunterPhase::Engaged | HunterPhase::Searching { .. }
        )
    }
}

/// Renewal runs only in gameplay states, mirroring the save plugin's
/// gate: catalogs may not exist yet while loading.
fn playing_or_sleeping(state: Res<State<GameState>>) -> bool {
    matches!(state.get(), GameState::Playing | GameState::Sleeping)
}

pub struct ClanPlugin;

impl Plugin for ClanPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_clan_camp)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                sync_hideout_clears
                    .run_if(resource_exists::<QuestJournal>)
                    .run_if(any_hideout_clear_pending),
            )
            .add_systems(
                Update,
                renew_clan_encounters
                    .after(crate::save::BedSaveSet)
                    .after(crate::save::SleepEffectsSet)
                    .run_if(playing_or_sleeping),
            )
            .add_systems(
                FixedUpdate,
                plan_hunters
                    .after(enemy::snapshot_crowd)
                    .before(enemy::follow_return_paths)
                    .run_if(in_state(GameState::Playing))
                    .run_if(enemy::no_dialogue)
                    .run_if(any_with_component::<ClanHunterAction>),
            )
            .add_systems(
                FixedUpdate,
                plan_casters
                    .after(enemy::snapshot_crowd)
                    .before(enemy::follow_return_paths)
                    .run_if(in_state(GameState::Playing))
                    .run_if(enemy::no_dialogue)
                    .run_if(any_with_component::<ClanCasterAction>),
            )
            .add_systems(
                FixedUpdate,
                sync_gait
                    .after(enemy::move_ground_enemies)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                strike_hunters
                    .run_if(any_with_component::<ClanHunterAction>)
                    .after(InteractionSystems)
                    .in_set(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (
                    sync_clan_speakers
                        .before(InteractionSystems)
                        .run_if(any_with_component::<ClanSpeaker>),
                    record_clan_attackers.in_set(CombatSystems::React),
                    sync_hideout_clears
                        .in_set(CombatSystems::React)
                        .before(BedSaveSet)
                        .run_if(resource_exists::<QuestJournal>)
                        .run_if(any_hideout_clear_pending),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

/// The character rig scene a Clan visual is dressed from, when the
/// loaded assets are available (headless tests spawn without one).
fn character_scene(
    assets: Option<&GameAssets>,
    models: Option<&Assets<Gltf>>,
) -> Option<Handle<bevy::world_serialization::WorldAsset>> {
    let assets = assets?;
    let models = models?;
    models
        .get(&assets.character)
        .map(|gltf| gltf.scenes[0].clone())
}

fn spawn_clan_camp(
    event: On<SpawnAreaContent>,
    layout: Option<Res<WorldLayout>>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    items: Res<Items>,
    areas: Res<Areas>,
    assets: Option<Res<GameAssets>>,
    models: Option<Res<Assets<Gltf>>>,
    mut commands: Commands,
) {
    if layout.as_deref().copied().unwrap_or(WorldLayout::Campaign) != WorldLayout::Campaign {
        return;
    }
    let scene = character_scene(assets.as_deref(), models.as_deref());
    for entry in placements.encounters() {
        if entry.area != event.area {
            continue;
        }
        let definition = enemies
            .get(entry.enemy)
            .expect("placed encounters must reference validated enemies");
        if !definition.archetype().is_clan() {
            continue;
        }
        let group = entry
            .defense_group()
            .expect("validated clan encounters name their camp");
        let home = clan_home(entry, &areas);
        let entity = spawn_fighter(
            &mut commands,
            scene.as_ref(),
            definition,
            &items,
            home,
            entry.area,
            EncounterId::Added(entry.id),
            entry.class(),
            group,
        );
        if let Some(speaker_id) = entry.speaker {
            commands.entity(entity).insert((
                ClanSpeaker,
                crate::dialogue::Speaker::new(speaker_id, entry.area, 0.35),
                crate::dialogue::InterruptDialogueOnPlayerHit,
            ));
        }
    }
}

/// A Clan fighter's home: placements sit on the floor, and a fighter's origin
/// rests [`PLAYER_GROUND_OFFSET`] above it.
fn clan_home(entry: &PlacedEncounter, areas: &Areas) -> Transform {
    let mut home = encounter_home(entry, areas);
    home.translation.y += PLAYER_GROUND_OFFSET;
    home
}

/// Marker for Clan fighters that also open a confrontation dialogue.
#[derive(Component, Clone, Copy, Debug)]
struct ClanSpeaker;

/// Silence a Clan camp leader's speaker once the camp is hostile (after
/// any active reply page is dismissed so the player reads the final line)
/// or once the leader is dead.
fn sync_clan_speakers(
    hostility: Res<Hostility>,
    dialogue: Res<Dialogue>,
    mut speakers: Query<
        (
            Entity,
            &DefenseGroup,
            &mut crate::dialogue::Speaker,
            Option<&Dead>,
        ),
        With<ClanSpeaker>,
    >,
) {
    let active_reply = match dialogue.screen() {
        Some(crate::dialogue::Screen::Conversation {
            speaker,
            page: crate::dialogue::Page::Reply(_),
            ..
        }) => Some(*speaker),
        _ => None,
    };
    for (entity, group, mut speaker, dead) in &mut speakers {
        let hostile = hostility.is_hostile(*group);
        let silenced = dead.is_some() || (hostile && active_reply != Some(entity));
        let desired = if silenced {
            crate::dialogue::Availability::Unavailable
        } else {
            crate::dialogue::Availability::Friendly
        };
        if speaker.availability != desired {
            speaker.availability = desired;
        }
    }
}

/// Renew disposable Clan placements when their Area renews: the old
/// bodies are replaced at home, full health, with no memory of the
/// previous garrison. Consequential camps are never touched.
pub(crate) fn renew_clan_encounters(
    mut renewals: MessageReader<crate::save::RenewArea>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    items: Res<Items>,
    areas: Res<Areas>,
    assets: Option<Res<GameAssets>>,
    models: Option<Res<Assets<Gltf>>>,
    existing: Query<(Entity, &EncounterId)>,
    mut commands: Commands,
) {
    for renewal in renewals.read() {
        let scene = character_scene(assets.as_deref(), models.as_deref());
        for entry in placements
            .encounters()
            .filter(|entry| entry.area == renewal.0 && entry.class().is_disposable())
        {
            let definition = enemies.get(entry.enemy).expect("validated encounter enemy");
            if !definition.archetype().is_clan() {
                continue;
            }
            let group = entry
                .defense_group()
                .expect("validated clan encounters name their camp");
            let id = EncounterId::Added(entry.id);
            for (entity, _) in existing.iter().filter(|(_, found)| **found == id) {
                commands.entity(entity).despawn();
            }
            let home = clan_home(entry, &areas);
            let entity = spawn_fighter(
                &mut commands,
                scene.as_ref(),
                definition,
                &items,
                home,
                entry.area,
                id,
                entry.class(),
                group,
            );
            commands.entity(entity).insert(enemy::RenewedEncounter);
        }
    }
}

/// Spawn one Clan fighter at `home` under its camp's `group`.
/// `home` is the fighter's actor-origin Transform: placement floors
/// sit [`PLAYER_GROUND_OFFSET`] below it, and every planner treats
/// `action.home` as that same actor-origin anchor.
pub(crate) fn spawn_fighter(
    commands: &mut Commands,
    scene: Option<&Handle<bevy::world_serialization::WorldAsset>>,
    definition: &EnemyDefinition,
    items: &Items,
    home: Transform,
    area: AreaId,
    id: EncounterId,
    class: EncounterClass,
    group: DefenseGroup,
) -> Entity {
    let (ranks, inventory, equipment) =
        clan_loadout(definition, items).expect("validated clan loadout");
    match definition.archetype() {
        EnemyArchetype::ClanCaster => {
            let config = definition.clan_caster_config();
            let mut known = KnownPowers::default();
            for &power in definition.clan_caster_powers() {
                known.learn(power);
            }
            spawn_clan_fighter(
                commands,
                scene,
                definition,
                home,
                area,
                id,
                class,
                group,
                caster_components(ranks, known, area),
                (
                    ClanCaster,
                    GroundMovement::new(config.speed_mps, PLAYER_GROUND_OFFSET),
                    enemy::ReturnPath::new(AgentSize::Humanoid, area),
                    NpcGait::default(),
                    ClanCasterAction {
                        home,
                        config,
                        phase: CasterPhase::Waiting,
                        last_seen: None,
                        target: None,
                        last_attacker: None,
                        recovery: 0.0,
                        was_casting: false,
                    },
                ),
                StatusProfile::new(
                    ActorKind::Enemy,
                    [ActorCapability::Movement, ActorCapability::Casting],
                ),
                inventory,
                equipment,
            )
        }
        EnemyArchetype::ClanHunter => {
            let config = definition.clan_hunter_config();
            spawn_clan_fighter(
                commands,
                scene,
                definition,
                home,
                area,
                id,
                class,
                group,
                ranks.actor_components(),
                (
                    ClanHunter,
                    WeaponAttack::default(),
                    WeaponStance::Drawn,
                    NpcGait::default(),
                    GroundMovement::new(config.speed_mps, PLAYER_GROUND_OFFSET),
                    enemy::ReturnPath::new(AgentSize::Humanoid, area),
                    ClanHunterAction {
                        home,
                        config,
                        phase: HunterPhase::Waiting,
                        last_seen: None,
                        target: None,
                        last_attacker: None,
                        strike: StrikeState::default(),
                    },
                ),
                StatusProfile::new(
                    ActorKind::Enemy,
                    [ActorCapability::Movement, ActorCapability::MeleeAttack],
                ),
                inventory,
                equipment,
            )
        }
        archetype => unreachable!("only Clan archetypes spawn clan fighters: {archetype:?}"),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one focused system with explicit ECS dependencies"
)]
fn spawn_clan_fighter(
    commands: &mut Commands,
    scene: Option<&Handle<bevy::world_serialization::WorldAsset>>,
    definition: &EnemyDefinition,
    home: Transform,
    area: AreaId,
    id: EncounterId,
    class: EncounterClass,
    group: DefenseGroup,
    actor: impl Bundle,
    capabilities: impl Bundle,
    profile: StatusProfile,
    inventory: Inventory,
    equipment: Equipment,
) -> Entity {
    let appearance = clan_appearance();
    let mut fighter = commands.spawn((
        (
            Enemy,
            SessionEntity,
            id,
            class,
            group,
            Name::new(definition.name().to_owned()),
        ),
        actor,
        (inventory, equipment),
        (
            Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            home,
            Visibility::default(),
        ),
        (
            profile,
            ActorStatuses::default(),
            HitReaction::new(enemy::HIT_REACTION_SECONDS),
            RemoveColliderOnDeath,
            match class {
                EncounterClass::Disposable => {
                    ExperienceReward::disposable(definition.xp(), definition.level())
                }
                EncounterClass::Consequential => ExperienceReward::new(definition.xp()),
            },
            CorpseLoot::empty(area),
            LootTable(definition.loot_table().to_vec()),
        ),
        capabilities,
    ));
    if let Some(scene) = scene {
        fighter.with_children(|parent| {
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
        });
    }
    fighter.id()
}

/// The shared Clan look: charcoal dress over amber light, distinct from
/// the Order's pale tones and the guards' patrol kit in any light.
fn clan_appearance() -> PlutonianAppearance {
    let mut tints = BTreeMap::new();
    tints.insert(SurfaceRole::Cloak, [0.16, 0.15, 0.14]);
    tints.insert(SurfaceRole::Phosphor, [1.0, 0.66, 0.26]);
    PlutonianAppearance::new(AppearanceChoices { tints, ..default() }, APPEARANCE_SCALES)
        .expect("clan appearance constants are in range")
}

fn record_clan_attackers(
    mut hits: MessageReader<ConfirmedHit>,
    hostility: Res<Hostility>,
    players: Query<(), (With<Player>, Without<Dead>)>,
    allies: Query<&AlliedFighter, Without<Dead>>,
    mut hunters: Query<(&DefenseGroup, &mut ClanHunterAction), (With<ClanHunter>, Without<Dead>)>,
    mut casters: Query<(&DefenseGroup, &mut ClanCasterAction), (With<ClanCaster>, Without<Dead>)>,
    mut commands: Commands,
) {
    for hit in hits.read() {
        let valid_ally = |group: DefenseGroup| {
            allies
                .get(hit.source)
                .is_ok_and(|ally| ally.faction != group.faction)
        };
        let is_player = players.contains(hit.source);
        if let Ok((&group, mut action)) = hunters.get_mut(hit.target) {
            let ally_hit = valid_ally(group);
            if is_player || ally_hit {
                action.last_attacker = Some(hit.source);
            }
            if ally_hit && !hostility.is_hostile(group) {
                commands.trigger(RaiseAlarm(group));
            }
        }
        if let Ok((&group, mut action)) = casters.get_mut(hit.target) {
            let ally_hit = valid_ally(group);
            if is_player || ally_hit {
                action.last_attacker = Some(hit.source);
            }
            if ally_hit && !hostility.is_hostile(group) {
                commands.trigger(RaiseAlarm(group));
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one focused helper with explicit ECS dependencies"
)]
fn tracked_target_sighting(
    spatial: &SpatialQuery,
    crowd: &enemy::PursuitCrowd,
    position: Vec3,
    home: Vec3,
    sight_m: f32,
    leash_m: f32,
    tracked: Option<Entity>,
    player: Option<(Entity, &Transform)>,
    player_sighting: enemy::TargetSighting,
    allies: &Query<
        (Entity, &Transform, &AlliedFighter),
        (Without<Player>, Without<Enemy>, Without<Dead>),
    >,
) -> enemy::TargetSighting {
    let Some(target) = tracked else {
        return player_sighting;
    };
    if player.is_some_and(|(player_entity, _)| player_entity == target) {
        return player_sighting;
    }
    if let Ok((_, ally_pose, _)) = allies.get(target) {
        enemy::sight_target(
            spatial,
            &crowd.sight,
            position,
            Some(ally_pose.translation),
            home,
            sight_m,
            leash_m,
        )
    } else {
        enemy::TargetSighting {
            near_home: player_sighting.near_home,
            ..default()
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one focused helper with explicit ECS dependencies"
)]
fn gather_clan_targets(
    spatial: &SpatialQuery,
    crowd: &enemy::PursuitCrowd,
    position: Vec3,
    home: Vec3,
    sight_m: f32,
    leash_m: f32,
    group: DefenseGroup,
    group_hostile: bool,
    returning: bool,
    last_attacker: Option<Entity>,
    player: Option<(Entity, &Transform)>,
    shared_target_ground: Option<Vec3>,
    player_sighting: enemy::TargetSighting,
    allies: &Query<
        (Entity, &Transform, &AlliedFighter),
        (Without<Player>, Without<Enemy>, Without<Dead>),
    >,
    sighted: &mut Vec<TargetCandidate>,
) -> bool {
    sighted.clear();
    if let Some((player_entity, player_pose)) = player
        && (group_hostile || group.engage_on_sight)
        && player_sighting.can_reacquire(returning)
    {
        sighted.push(TargetCandidate {
            entity: player_entity,
            position: player_pose.translation,
            ground: shared_target_ground.expect("a living player is present when sighted"),
        });
    }
    let ally_provoked = last_attacker.is_some_and(|attacker| {
        allies
            .get(attacker)
            .is_ok_and(|(_, _, a)| a.faction != group.faction)
    });
    if group_hostile || group.engage_on_sight || ally_provoked {
        for (ally_entity, ally_pose, ally) in allies {
            if ally.faction == group.faction {
                continue;
            }
            if !group_hostile && !group.engage_on_sight && last_attacker != Some(ally_entity) {
                continue;
            }
            let sighting = enemy::sight_target(
                spatial,
                &crowd.sight,
                position,
                Some(ally_pose.translation),
                home,
                sight_m,
                leash_m,
            );
            if sighting.can_reacquire(returning) {
                sighted.push(TargetCandidate {
                    entity: ally_entity,
                    position: ally_pose.translation,
                    ground: crowd.actor_ground(ally_entity, || {
                        enemy::ground_under(spatial, &crowd.sight, ally_pose.translation)
                    }),
                });
            }
        }
    }
    ally_provoked
}

#[expect(
    clippy::too_many_arguments,
    reason = "one focused system with explicit ECS dependencies"
)]
fn plan_hunters(
    crowd: Res<enemy::PursuitCrowd>,
    time: Res<Time<Fixed>>,
    items: Res<Items>,
    hostility: Res<Hostility>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<WorldLayout>>,
    players: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    allies: Query<
        (Entity, &Transform, &AlliedFighter),
        (Without<Player>, Without<Enemy>, Without<Dead>),
    >,
    mut hunters: Query<
        (
            Entity,
            &DefenseGroup,
            &mut Transform,
            &mut GroundMovement,
            &mut ClanHunterAction,
            &WeaponAttack,
            &Equipment,
            &Inventory,
            &CarryLimits,
            Option<&mut enemy::ReturnPath>,
        ),
        (Without<Player>, Without<AlliedFighter>, Without<Dead>),
    >,
    mut commands: Commands,
    mut sighted: Local<Vec<TargetCandidate>>,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let player = players.single().ok();
    let shared_target_ground =
        player.map(|(_, target)| enemy::target_ground(&crowd, &spatial, target.translation));
    for (
        entity,
        group,
        mut pose,
        mut movement,
        mut action,
        attack,
        equipment,
        bag,
        limits,
        mut path,
    ) in &mut hunters
    {
        movement.destination = None;
        movement.speed = limits.ground_speed(
            bag.carried_weight_hg(equipment, &items),
            action.config.speed_mps,
        );
        action.strike.ready = None;
        let position = pose.translation;
        let returning = matches!(action.phase, HunterPhase::Returning);
        let player_sighting = enemy::sight_target(
            &spatial,
            &crowd.sight,
            position,
            player.map(|(_, target)| target.translation),
            action.home.translation,
            action.config.sight_m,
            action.config.leash_m,
        );
        let group_hostile = hostility.is_hostile(*group);
        let ally_provoked = gather_clan_targets(
            &spatial,
            &crowd,
            position,
            action.home.translation,
            action.config.sight_m,
            action.config.leash_m,
            *group,
            group_hostile,
            returning,
            action.last_attacker,
            player,
            shared_target_ground,
            player_sighting,
            &allies,
            &mut sighted,
        );
        if !group_hostile {
            if group.engage_on_sight && player.is_some() && player_sighting.can_reacquire(returning)
            {
                commands.trigger(RaiseAlarm(*group));
            } else if sighted.is_empty() && !ally_provoked {
                action.phase = HunterPhase::Waiting;
                action.last_seen = None;
                action.target = None;
                action.last_attacker = None;
                let home = action.home;
                if position.xz().distance(home.translation.xz()) > HOME_STOP_DISTANCE_M {
                    movement.homeward = Some(home.translation);
                } else {
                    pose.set_if_neq(pose.with_rotation(home.rotation));
                }
                continue;
            }
        }
        if let Some(chosen) = select_best_target(
            position,
            sighted.iter().copied(),
            action.target,
            action.last_attacker,
        ) {
            action.target = Some(chosen.entity);
            action.last_seen = Some(chosen.ground);
            action.phase = HunterPhase::Engaged;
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
                position,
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
            continue;
        }
        let tracked_sighting = tracked_target_sighting(
            &spatial,
            &crowd,
            position,
            action.home.translation,
            action.config.sight_m,
            action.config.leash_m,
            action.target,
            player,
            player_sighting,
            &allies,
        );
        search_hunter(
            entity,
            position,
            tracked_sighting,
            delta,
            &mut queue,
            layout,
            &crowd,
            &spatial,
            &mut action,
            &mut movement,
            path.as_deref_mut(),
        );
    }
}

/// Search toward the last seen position while sight is broken, or head
/// home when the search gives up, times out, or runs out of leash.
#[expect(
    clippy::too_many_arguments,
    reason = "one focused helper with explicit ECS dependencies"
)]
fn search_hunter(
    entity: Entity,
    position: Vec3,
    sighting: enemy::TargetSighting,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<WorldLayout>,
    crowd: &enemy::PursuitCrowd,
    spatial: &SpatialQuery,
    action: &mut ClanHunterAction,
    motion: &mut GroundMovement,
    path: Option<&mut enemy::ReturnPath>,
) {
    let was_searching = matches!(action.phase, HunterPhase::Searching { .. });
    let search = if sighting.has_sight {
        None
    } else {
        match action.phase {
            HunterPhase::Searching {
                last_seen,
                remaining,
            } => Some((last_seen, remaining)),
            HunterPhase::Engaged => action
                .last_seen
                .map(|last_seen| (last_seen, enemy::SEARCH_SECONDS)),
            _ => None,
        }
    };
    match enemy::step_search_or_head_home(
        entity,
        position,
        &mut action.home,
        action.config.leash_m,
        search,
        was_searching,
        delta,
        queue,
        layout,
        crowd,
        spatial,
        motion,
        None,
        path,
    ) {
        enemy::SearchOrHome::Searching { remaining, .. } => {
            action.phase = HunterPhase::Searching {
                last_seen: search
                    .expect("a searching outcome implies a search candidate")
                    .0,
                remaining,
            };
        }
        enemy::SearchOrHome::Home(disposition) => {
            action.last_seen = None;
            action.target = None;
            action.last_attacker = None;
            action.phase = match disposition {
                enemy::HomeDisposition::AtHome => HunterPhase::Waiting,
                enemy::HomeDisposition::Returning => HunterPhase::Returning,
            };
        }
    }
}

fn strike_hunters(
    items: Res<Items>,
    dialogue: Res<Dialogue>,
    time: Res<Time>,
    spatial: SpatialQuery,
    living: Query<(), (Or<(With<Player>, With<AlliedFighter>)>, Without<Dead>)>,
    mut hunters: Query<
        (
            Entity,
            &Transform,
            &Equipment,
            &MeleeDamageMultiplier,
            Option<&AttributeRanks>,
            &mut ClanHunterAction,
            &mut WeaponAttack,
        ),
        (With<ClanHunter>, Without<Dead>),
    >,
    mut hits: MessageWriter<Hit>,
) {
    for (entity, pose, equipment, melee, ranks, mut action, mut attack) in &mut hunters {
        let target = action.target.filter(|t| {
            !dialogue.is_open()
                && matches!(action.phase, HunterPhase::Engaged)
                && living.contains(*t)
        });
        let Some(target) = target else {
            attack.cancel();
            action.strike.ready = None;
            continue;
        };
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
            pose,
            target,
            &mut hits,
        );
    }
}

/// The firing position `preferred_range` from the target on the
/// Caster's own side, backing away when crowded.
fn firing_point(position: Vec3, target: Vec3, preferred_range: f32) -> Vec3 {
    let away = (position - target).with_y(0.0);
    let direction = if away.length_squared() >= DESTINATION_EPSILON_SQUARED {
        away.normalize()
    } else {
        Vec3::NEG_Z
    };
    Vec3::new(target.x, position.y, target.z) + direction * preferred_range
}

fn reset_caster_home(
    action: &mut ClanCasterAction,
    pose: &mut Transform,
    movement: &mut GroundMovement,
) {
    action.phase = CasterPhase::Waiting;
    action.last_seen = None;
    action.target = None;
    action.last_attacker = None;
    action.recovery = 0.0;
    if pose.translation.xz().distance(action.home.translation.xz()) > HOME_STOP_DISTANCE_M {
        movement.homeward = Some(action.home.translation);
    } else if pose.rotation != action.home.rotation {
        pose.rotation = action.home.rotation;
    }
}

/// True while at least one repeatable Clan hideout has not yet recorded its
/// one-time clear fact, keeping `sync_hideout_clears` idle once all are done.
fn any_hideout_clear_pending(journal: Option<Res<QuestJournal>>) -> bool {
    let Some(journal) = journal else {
        return false;
    };
    HIDEOUT_CLEAR_FACTS
        .iter()
        .any(|&(_, fact)| !journal.has_fact(fact))
}

/// Whether every placed member of `group` is resident and dead (or being
/// defeated this tick). An absent Area, unloading, a partial squad, or kills
/// spread across renewals never satisfy `seen == expected && alive == 0`.
pub(crate) fn is_defense_group_defeated(
    group: DefenseGroup,
    placements: &Placements,
    members: &Query<(Entity, &DefenseGroup, Has<Dead>), With<EncounterId>>,
    just_defeated: &[Entity],
) -> bool {
    let expected = placements
        .encounters()
        .filter(|entry| entry.defense_group() == Some(group))
        .count();
    if expected == 0 {
        return false;
    }
    let mut seen = 0usize;
    let mut alive = 0usize;
    for (entity, member_group, dead) in members {
        if *member_group != group {
            continue;
        }
        seen += 1;
        if !dead && !just_defeated.contains(&entity) {
            alive += 1;
        }
    }
    seen == expected && alive == 0
}

/// Record the one-time clear fact for each repeatable Clan hideout when its
/// complete resident squad has been defeated in the current renewal cycle.
fn sync_hideout_clears(
    journal: Res<QuestJournal>,
    placements: Res<Placements>,
    members: Query<(Entity, &DefenseGroup, Has<Dead>), With<EncounterId>>,
    mut defeats: MessageReader<ActorDefeated>,
    mut commands: Commands,
) {
    let just_defeated: Vec<Entity> = defeats.read().map(|event| event.0).collect();
    for &(group, fact) in &HIDEOUT_CLEAR_FACTS {
        if journal.has_fact(fact) {
            continue;
        }
        if is_defense_group_defeated(group, &placements, &members, &just_defeated) {
            commands.queue(move |world: &mut World| {
                world.resource_mut::<QuestJournal>().record_fact(fact);
            });
        }
    }
}

#[derive(Clone, Copy)]
struct CasterChoice {
    power: ContentId,
    cost: f64,
}

#[derive(Clone, Copy)]
struct CasterPulseChoice {
    power: ContentId,
    cost: f64,
    radius_m: f32,
}

#[derive(Clone, Copy)]
struct CasterChoices {
    heal: Option<CasterChoice>,
    ward: Option<CasterChoice>,
    pulse: Option<CasterPulseChoice>,
    projectile: Option<CasterChoice>,
    /// True when the caster carries a self-status buff or multiple projectiles,
    /// so it holds fire to save Uumma for its chosen Power instead of dropping
    /// into a loop of cheaper bolts. Default `[crystal_bolt, heal]` casters
    /// keep falling through to `crystal_bolt` unchanged.
    save_for_choice: bool,
}

/// Powers from `known` grouped by combat role, preferring the strongest heal,
/// pulse, or projectile and any inactive self-status buff that fits in `max_uumma`.
fn select_caster_choices(
    known: &KnownPowers,
    powers: &Powers,
    statuses: Option<&ActorStatuses>,
    max_uumma: f64,
) -> CasterChoices {
    let mut best_heal: Option<(u16, CasterChoice)> = None;
    let mut best_ward: Option<CasterChoice> = None;
    let mut best_pulse: Option<(u16, CasterPulseChoice)> = None;
    let mut best_projectile: Option<(u16, CasterChoice)> = None;
    let mut has_self_status = false;
    let mut projectile_count = 0usize;
    for &id in &known.known {
        let Ok(definition) = powers.get(id) else {
            continue;
        };
        let cost = f64::from(definition.cost);
        if cost > max_uumma {
            continue;
        }
        let choice = CasterChoice { power: id, cost };
        match definition.targeting {
            PowerTargeting::SelfHeal { strength } => {
                if best_heal.is_none_or(|(best, _)| strength > best) {
                    best_heal = Some((strength, choice));
                }
            }
            PowerTargeting::SelfStatus { status } => {
                has_self_status = true;
                let active = statuses.is_some_and(|active| {
                    active
                        .instances()
                        .iter()
                        .any(|instance| instance.key.effect_id == status)
                });
                if !active && best_ward.is_none() {
                    best_ward = Some(choice);
                }
            }
            PowerTargeting::OutwardPulse {
                damage, radius_m, ..
            } => {
                if best_pulse.is_none_or(|(best, _)| damage > best) {
                    best_pulse = Some((
                        damage,
                        CasterPulseChoice {
                            power: id,
                            cost,
                            radius_m,
                        },
                    ));
                }
            }
            PowerTargeting::Projectile { damage, .. } => {
                projectile_count += 1;
                if best_projectile.is_none_or(|(best, _)| damage > best) {
                    best_projectile = Some((damage, choice));
                }
            }
            PowerTargeting::SelfStamina { .. } => {}
        }
    }
    CasterChoices {
        heal: best_heal.map(|(_, choice)| choice),
        ward: best_ward,
        pulse: best_pulse.map(|(_, choice)| choice),
        projectile: best_projectile.map(|(_, choice)| choice),
        save_for_choice: has_self_status || projectile_count > 1,
    }
}

/// Decide which Power an engaged Caster commits to this tick, if any.
#[expect(
    clippy::too_many_arguments,
    reason = "one focused helper with explicit ECS dependencies"
)]
fn choose_caster_cast(
    spatial: &SpatialQuery,
    crowd: &enemy::PursuitCrowd,
    entity: Entity,
    position: Vec3,
    chosen: TargetCandidate,
    config: ClanCasterConfig,
    known: &KnownPowers,
    powers: &Powers,
    statuses: Option<&ActorStatuses>,
    health: &Health,
    uumma: &Uumma,
    movement: &GroundMovement,
) -> Option<(ContentId, Dir3, Quat)> {
    let choices = select_caster_choices(known, powers, statuses, uumma.maximum());
    let distance = (chosen.position - position).with_y(0.0).length();
    let heading = Dir3::new(chosen.position - position).unwrap_or(Dir3::NEG_Z);
    let facing = ground_heading(chosen.position - position);
    // Close-quarters rush: unleash an outward pulse (such as Frost Pulse)
    // when the target closes within its burst reach and line of sight is clear.
    if let Some(pulse) = choices.pulse
        && distance <= pulse.radius_m
        && uumma.current() >= pulse.cost
    {
        let filter = SpatialQueryFilter::from_excluded_entities([entity, chosen.entity]);
        if enemy::clear_path(spatial, &filter, position, chosen.position) {
            return Some((pulse.power, heading, facing));
        }
    }
    // Wounded with breathing room: mend instead of trading casts.
    // Higher-tier casters hold fire to save Uumma for the heal; default
    // `[crystal_bolt, heal]` casters keep falling through to bolt.
    if health.current() <= health.maximum() * f64::from(config.heal_below_health_fraction)
        && distance >= config.preferred_range_m - FIRING_ARRIVAL_TOLERANCE_M
        && let Some(heal) = choices.heal
    {
        if uumma.current() >= heal.cost {
            return Some((heal.power, heading, facing));
        }
        if choices.save_for_choice {
            return None;
        }
    }
    let point = firing_point(position, chosen.position, config.preferred_range_m);
    let crowded = distance < config.preferred_range_m - FIRING_ARRIVAL_TOLERANCE_M;
    let cornered = crowded && !movement.can_pass(spatial, &crowd.sight, position, point);
    let in_band =
        distance <= config.preferred_range_m + FIRING_ARRIVAL_TOLERANCE_M && (!crowded || cornered);
    if in_band && let Some(ward) = choices.ward {
        if uumma.current() >= ward.cost {
            return Some((ward.power, heading, facing));
        }
        if choices.save_for_choice {
            return None;
        }
    }
    if in_band
        && let Some(projectile) = choices.projectile
        && uumma.current() >= projectile.cost
    {
        let muzzle = power_release_point(position, heading);
        let filter = SpatialQueryFilter::from_excluded_entities([entity, chosen.entity]);
        if enemy::clear_path(spatial, &filter, muzzle, chosen.position) {
            return Some((projectile.power, heading, facing));
        }
    }
    None
}

#[expect(
    clippy::too_many_arguments,
    reason = "one focused system with explicit ECS dependencies"
)]
fn plan_casters(
    crowd: Res<enemy::PursuitCrowd>,
    time: Res<Time<Fixed>>,
    powers: Res<Powers>,
    hostility: Res<Hostility>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<WorldLayout>>,
    players: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    allies: Query<
        (Entity, &Transform, &AlliedFighter),
        (Without<Player>, Without<Enemy>, Without<Dead>),
    >,
    mut casters: Query<
        (
            Entity,
            &DefenseGroup,
            &mut ClanCasterAction,
            &mut Transform,
            &mut GroundMovement,
            &CastCycle,
            &KnownPowers,
            Option<&ActorStatuses>,
            &Health,
            &Uumma,
            Option<&mut enemy::ReturnPath>,
        ),
        (Without<Player>, Without<AlliedFighter>, Without<Dead>),
    >,
    mut commands: Commands,
    mut sighted: Local<Vec<TargetCandidate>>,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let player = players.single().ok();
    let shared_target_ground =
        player.map(|(_, pose)| enemy::target_ground(&crowd, &spatial, pose.translation));
    for (
        entity,
        group,
        mut action,
        mut pose,
        mut movement,
        cycle,
        known,
        statuses,
        health,
        uumma,
        mut path,
    ) in &mut casters
    {
        movement.destination = None;
        let position = pose.translation;
        let config = action.config;
        let casting = cycle.is_casting();
        if action.was_casting && !casting {
            action.recovery = config.recovery_seconds;
        }
        action.was_casting = casting;
        let returning = matches!(action.phase, CasterPhase::Returning);
        let player_sighting = enemy::sight_target(
            &spatial,
            &crowd.sight,
            position,
            player.map(|(_, p)| p.translation),
            action.home.translation,
            config.sight_m,
            config.leash_m,
        );
        let group_hostile = hostility.is_hostile(*group);
        let ally_provoked = gather_clan_targets(
            &spatial,
            &crowd,
            position,
            action.home.translation,
            config.sight_m,
            config.leash_m,
            *group,
            group_hostile,
            returning,
            action.last_attacker,
            player,
            shared_target_ground,
            player_sighting,
            &allies,
            &mut sighted,
        );
        if player.is_none() && sighted.is_empty() {
            reset_caster_home(&mut action, &mut pose, &mut movement);
            continue;
        }
        if !group_hostile {
            if group.engage_on_sight && player.is_some() && player_sighting.can_reacquire(returning)
            {
                commands.trigger(RaiseAlarm(*group));
            } else if sighted.is_empty() && !ally_provoked {
                reset_caster_home(&mut action, &mut pose, &mut movement);
                continue;
            }
        }
        if casting {
            // The heading locked at commitment stays the aim the windup
            // shows: the body holds its committed facing, never tracking.
            action.phase = CasterPhase::Engaged;
            continue;
        }
        if action.recovery > 0.0 {
            action.recovery = (action.recovery - delta).max(0.0);
            continue;
        }
        if let Some(chosen) = select_best_target(
            position,
            sighted.iter().copied(),
            action.target,
            action.last_attacker,
        ) {
            action.target = Some(chosen.entity);
            action.last_seen = Some(chosen.ground);
            action.phase = CasterPhase::Engaged;
            if let Some((power, heading, facing)) = choose_caster_cast(
                &spatial, &crowd, entity, position, chosen, config, known, &powers, statuses,
                health, uumma, &movement,
            ) {
                pose.rotation = facing;
                commands.trigger(RequestCast {
                    caster: entity,
                    power,
                    heading,
                });
                continue;
            }
            let point = firing_point(position, chosen.position, config.preferred_range_m);
            movement.destination = Some(enemy::pursue_destination(
                entity,
                position,
                point,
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
            continue;
        }
        let tracked_sighting = tracked_target_sighting(
            &spatial,
            &crowd,
            position,
            action.home.translation,
            config.sight_m,
            config.leash_m,
            action.target,
            player,
            player_sighting,
            &allies,
        );
        search_caster(
            entity,
            position,
            tracked_sighting,
            delta,
            &mut queue,
            layout,
            &crowd,
            &spatial,
            &mut action,
            &mut movement,
            path.as_deref_mut(),
        );
    }
}

/// Search toward the last seen position while sight is broken, or head
/// home when the search gives up, times out, or runs out of leash.
#[expect(
    clippy::too_many_arguments,
    reason = "one focused helper with explicit ECS dependencies"
)]
fn search_caster(
    entity: Entity,
    position: Vec3,
    sighting: enemy::TargetSighting,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<WorldLayout>,
    crowd: &enemy::PursuitCrowd,
    spatial: &SpatialQuery,
    action: &mut ClanCasterAction,
    motion: &mut GroundMovement,
    path: Option<&mut enemy::ReturnPath>,
) {
    let config = action.config;
    let was_searching = matches!(action.phase, CasterPhase::Searching { .. });
    let search = if sighting.has_sight {
        None
    } else {
        match action.phase {
            CasterPhase::Searching {
                last_seen,
                remaining,
            } => Some((last_seen, remaining)),
            CasterPhase::Engaged => action
                .last_seen
                .map(|last_seen| (last_seen, enemy::SEARCH_SECONDS)),
            _ => None,
        }
    };
    match enemy::step_search_or_head_home(
        entity,
        position,
        &mut action.home,
        config.leash_m,
        search,
        was_searching,
        delta,
        queue,
        layout,
        crowd,
        spatial,
        motion,
        None,
        path,
    ) {
        enemy::SearchOrHome::Searching { remaining, .. } => {
            action.phase = CasterPhase::Searching {
                last_seen: search
                    .expect("a searching outcome implies a search candidate")
                    .0,
                remaining,
            };
        }
        enemy::SearchOrHome::Home(disposition) => {
            action.last_seen = None;
            action.target = None;
            action.last_attacker = None;
            action.phase = match disposition {
                enemy::HomeDisposition::AtHome => CasterPhase::Waiting,
                enemy::HomeDisposition::Returning => CasterPhase::Returning,
            };
        }
    }
}

fn sync_gait(
    mut fighters: Query<(&GroundMovement, &mut NpcGait), Or<(With<ClanCaster>, With<ClanHunter>)>>,
) {
    for (movement, mut gait) in &mut fighters {
        gait.set_if_neq(gait_for(movement));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{CombatState, HealthRecovery},
        content::{
            CLAN_CASTER_POWERS, EnemyArchetype, test_enemies, test_items, test_placements,
            test_statuses,
        },
        controls::Keybinds,
        hostility::HostilityPlugin,
        player::Player,
        powers::{CastAim, PowersPlugin},
        ranged::RangedPlugin,
        statuses::StatusesPlugin,
        test_app::{STEP, spawn_static_floor, step_until},
    };

    use az::CheckedAs;
    use bevy::ecs::system::RunSystemOnce;
    use std::sync::{Arc, Mutex};

    const CRYSTAL_BOLT: ContentId = CLAN_CASTER_POWERS[0];
    const HEAL: ContentId = CLAN_CASTER_POWERS[1];

    fn ticks(seconds: f32) -> usize {
        (seconds / STEP.as_secs_f32())
            .ceil()
            .checked_as::<usize>()
            .expect("tick budget fits in usize")
    }

    fn clan_test_app() -> App {
        let mut app = crate::enemy::tests::test_app_builder();
        app.add_plugins((
            ClanPlugin,
            HostilityPlugin,
            PowersPlugin,
            RangedPlugin,
            StatusesPlugin,
        ))
        .add_message::<crate::save::RenewArea>()
        .insert_resource(test_enemies().clone())
        .insert_resource(test_placements().clone())
        .insert_resource(test_statuses().clone())
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Keybinds>()
        .insert_resource(Time::<Fixed>::from_duration(STEP));
        crate::test_app::finish_app(&mut app, 3);
        app
    }

    fn spawn_player(app: &mut App, position: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Player::default(),
                Health::new(500.0),
                StatusProfile::new(
                    ActorKind::Player,
                    [
                        ActorCapability::Movement,
                        ActorCapability::Casting,
                        ActorCapability::MeleeAttack,
                        ActorCapability::RangedAttack,
                    ],
                ),
                ActorStatuses::default(),
                RigidBody::Static,
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
                Transform::from_translation(position),
            ))
            .id()
    }

    fn spawn_clan_id(
        app: &mut App,
        definition_id: &str,
        home: Vec3,
        id: &str,
        class: EncounterClass,
        group: DefenseGroup,
    ) -> Entity {
        let enemies = test_enemies().clone();
        let items = test_items().clone();
        let spawned: Arc<Mutex<Option<Entity>>> = Arc::new(Mutex::new(None));
        let captured = Arc::clone(&spawned);
        let definition_id = ContentId::new(definition_id);
        let id = ContentId::new(id);
        app.world_mut()
            .run_system_once(move |mut commands: Commands| {
                let definition = enemies.get(definition_id).expect("shipped clan definition");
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

    fn spawn_clan(
        app: &mut App,
        archetype: EnemyArchetype,
        home: Vec3,
        id: &str,
        class: EncounterClass,
        group: DefenseGroup,
    ) -> Entity {
        spawn_clan_id(app, archetype.id().as_str(), home, id, class, group)
    }

    fn health_of(app: &App, actor: Entity) -> f64 {
        app.world().get::<Health>(actor).expect("health").current()
    }

    fn position_of(app: &App, actor: Entity) -> Vec3 {
        app.world()
            .get::<Transform>(actor)
            .expect("pose")
            .translation
    }

    fn hit(app: &mut App, source: Entity, target: Entity, damage: u16) {
        app.world_mut().write_message(Hit {
            source,
            target,
            damage,
            contact: None,
        });
        app.update();
    }

    /// A provoked mixed squad: the Hunter closes to melee while the
    /// Caster holds its casting range and commits aim-locked bolts.
    #[test]
    fn mixed_squad_hunter_closes_while_caster_holds_range_and_casts() {
        let config = test_enemies()
            .get(EnemyArchetype::ClanCaster.id())
            .expect("caster definition")
            .clan_caster_config();
        let mut app = clan_test_app();
        spawn_static_floor(&mut app);
        let player = spawn_player(
            &mut app,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, config.preferred_range_m * 0.5),
        );
        let caster_home = Vec3::new(0.0, PLAYER_GROUND_OFFSET, -config.preferred_range_m * 0.5);
        let hunter_home = caster_home + Vec3::new(-3.0, 0.0, 0.0);
        let caster = spawn_clan(
            &mut app,
            EnemyArchetype::ClanCaster,
            caster_home,
            "test_squad_caster",
            EncounterClass::Consequential,
            HUNTING_CAMP_GROUP,
        );
        let hunter = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            hunter_home,
            "test_squad_hunter",
            EncounterClass::Consequential,
            HUNTING_CAMP_GROUP,
        );

        // Unprovoked, the camp ignores the player entirely.
        for _ in 0..ticks(1.0) {
            app.update();
        }
        assert_eq!(
            health_of(&app, player),
            500.0,
            "no attacks before provocation"
        );
        assert!(
            position_of(&app, hunter).xz().distance(hunter_home.xz()) < 0.3,
            "hunter holds its post"
        );
        assert!(
            !app.world()
                .get::<CastCycle>(caster)
                .expect("caster cycle")
                .is_casting(),
            "caster does not cast unprovoked"
        );

        // One struck member provokes the whole camp.
        hit(&mut app, player, hunter, 1);
        assert!(
            app.world()
                .resource::<Hostility>()
                .is_hostile(HUNTING_CAMP_GROUP),
            "the camp answers together"
        );

        let start_health = health_of(&app, player);
        let mut saw_bolt_cast = false;
        let mut engaged = false;
        for _ in 0..ticks(30.0) {
            app.update();
            if let Some(CastCycle::Casting { power, aim, .. }) =
                app.world().get::<CastCycle>(caster)
                && *power == CRYSTAL_BOLT
                && matches!(aim, CastAim::Heading(_))
            {
                saw_bolt_cast = true;
            }
            engaged = *app.world().resource::<CombatState>() == CombatState::Engaged;
            if health_of(&app, player) < start_health
                && position_of(&app, hunter)
                    .xz()
                    .distance(position_of(&app, player).xz())
                    < 4.0
            {
                break;
            }
        }
        assert!(
            saw_bolt_cast,
            "caster commits aim-locked Crystal Bolt casts"
        );
        assert!(engaged, "the squad counts as engaged");
        assert!(
            health_of(&app, player) < start_health,
            "the squad wounds the player"
        );
        assert!(
            position_of(&app, hunter)
                .xz()
                .distance(position_of(&app, player).xz())
                < 4.0,
            "hunter closes to melee"
        );
        let caster_distance = position_of(&app, caster)
            .xz()
            .distance(position_of(&app, player).xz());
        assert!(
            caster_distance > config.preferred_range_m * 0.75,
            "caster holds casting range at {caster_distance} m"
        );
    }

    /// Aim-locked casts can be sidestepped; pressure pauses Uumma
    /// recovery; left alone at range, a wounded Caster heals.
    #[test]
    fn caster_aim_locks_pressure_starves_recovery_and_solitude_heals() {
        let enemies = test_enemies();
        let config = enemies
            .get(EnemyArchetype::ClanCaster.id())
            .expect("caster definition")
            .clan_caster_config();
        let bolt = crate::content::test_powers()
            .get(CRYSTAL_BOLT)
            .expect("shipped bolt")
            .clone();
        let mut app = clan_test_app();
        spawn_static_floor(&mut app);
        let caster_home = Vec3::new(0.0, PLAYER_GROUND_OFFSET, -config.preferred_range_m * 0.5);
        let player = spawn_player(
            &mut app,
            Vec3::new(0.0, PLAYER_GROUND_OFFSET, config.preferred_range_m * 0.5),
        );
        let caster = spawn_clan(
            &mut app,
            EnemyArchetype::ClanCaster,
            caster_home,
            "test_lone_caster",
            EncounterClass::Disposable,
            BASIN_PATROL_GROUP,
        );
        // The bolt commits to a heading locked at cast start.
        step_until(&mut app, ticks(bolt.cast_seconds() * 3.0 + 2.0), |world| {
            matches!(
                world.get::<CastCycle>(caster),
                Some(CastCycle::Casting { power, aim: CastAim::Heading(_), .. }) if *power == CRYSTAL_BOLT
            )
        });
        let CastCycle::Casting { aim, .. } = app.world().get::<CastCycle>(caster).expect("casting")
        else {
            unreachable!("the step condition left a bolt cast underway")
        };
        let CastAim::Heading(heading) = *aim else {
            unreachable!("a non-player cast locks its heading")
        };
        let toward_player = Dir3::new(position_of(&app, player) - position_of(&app, caster))
            .expect("player is away from the caster");
        assert!(
            heading.dot(*toward_player) > 0.9,
            "the locked heading starts on the player"
        );

        // Sidestepping out of the locked heading evades the shot.
        let start_health = health_of(&app, player);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation
            .x += 3.0;
        // Only the committed bolt's flight: its recovery pause keeps a
        // follow-up cast from releasing inside this window.
        let uumma_before = app
            .world()
            .get::<Uumma>(caster)
            .expect("caster uumma")
            .current();
        step_until(&mut app, ticks(bolt.cast_seconds() * 3.0 + 2.0), |world| {
            !world
                .get::<CastCycle>(caster)
                .expect("caster cycle")
                .is_casting()
                && world.get::<Uumma>(caster).expect("caster uumma").current() < uumma_before
        });
        for _ in 0..ticks(1.0) {
            app.update();
        }
        assert_eq!(
            health_of(&app, player),
            start_health,
            "the sidestepped bolt misses"
        );

        // Pressure pauses Uumma recovery for the shared post-hit wait.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = Vec3::new(20.0, PLAYER_GROUND_OFFSET, 20.0);
        hit(&mut app, player, caster, 1);
        let paused = app
            .world()
            .get::<Uumma>(caster)
            .expect("caster uumma")
            .current();
        let delay = app
            .world()
            .get::<HealthRecovery>(caster)
            .expect("caster recovery")
            .delay()
            .as_secs_f32();
        for _ in 0..ticks(delay * 0.8) {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Uumma>(caster)
                .expect("caster uumma")
                .current(),
            paused,
            "the hit restarted the recovery wait"
        );

        // Wounded and unpressured at casting range, the Caster heals.
        let maximum = app
            .world()
            .get::<Health>(caster)
            .expect("caster health")
            .maximum();
        app.world_mut()
            .get_mut::<Health>(caster)
            .expect("caster health")
            .set_current(maximum * f64::from(config.heal_below_health_fraction) * 0.6);
        let wounded = health_of(&app, caster);
        let uumma_maximum = app
            .world()
            .get::<Uumma>(caster)
            .expect("caster uumma")
            .maximum();
        app.world_mut()
            .get_mut::<Uumma>(caster)
            .expect("caster uumma")
            .set_current(uumma_maximum);
        let caster_pos = position_of(&app, caster);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation =
            caster_pos + Vec3::Z * (config.preferred_range_m - FIRING_ARRIVAL_TOLERANCE_M * 0.5);
        let mut saw_heal_cast = false;
        for _ in 0..ticks(15.0) {
            app.update();
            if let Some(CastCycle::Casting { power, .. }) = app.world().get::<CastCycle>(caster)
                && *power == HEAL
            {
                saw_heal_cast = true;
            }
            if health_of(&app, caster) > wounded {
                break;
            }
        }
        assert!(saw_heal_cast, "the wounded caster commits to Heal");
        assert!(
            health_of(&app, caster) > wounded,
            "Heal restores the caster"
        );
    }

    /// Striking one camp never provokes an unrelated camp.
    #[test]
    fn striking_one_camp_leaves_another_camp_unprovoked() {
        let mut app = clan_test_app();
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app, Vec3::new(3.0, PLAYER_GROUND_OFFSET, 3.0));
        let patrol_home = Vec3::new(-3.0, PLAYER_GROUND_OFFSET, -6.0);
        let camp_home = Vec3::new(6.0, PLAYER_GROUND_OFFSET, -6.0);
        let patrol = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            patrol_home,
            "test_patrol_hunter",
            EncounterClass::Disposable,
            BASIN_PATROL_GROUP,
        );
        let camp = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            camp_home,
            "test_camp_hunter",
            EncounterClass::Consequential,
            HUNTING_CAMP_GROUP,
        );
        let patrol_start = position_of(&app, patrol).xz();
        hit(&mut app, player, patrol, 1);
        for _ in 0..ticks(3.0) {
            app.update();
        }
        let hostility = app.world().resource::<Hostility>();
        assert!(
            hostility.is_hostile(BASIN_PATROL_GROUP),
            "the struck camp answers"
        );
        assert!(
            !hostility.is_hostile(HUNTING_CAMP_GROUP),
            "the other camp stays friendly"
        );
        assert!(
            position_of(&app, patrol)
                .xz()
                .distance_squared(patrol_start)
                > 4.0,
            "the struck camp's hunter closes on the player"
        );
        assert!(
            position_of(&app, camp).xz().distance(camp_home.xz()) < 0.3,
            "the unprovoked hunter holds its post"
        );
    }

    /// Camp placements spawn their fighters with the camp attached.
    #[test]
    fn clan_placements_spawn_through_the_camp_observer() {
        use crate::content::PlacedEncounter;
        use crate::world::SpawnAreaContent;

        let mut placements = test_placements().clone();
        placements.encounters_mut().push(PlacedEncounter {
            id: ContentId::new("test_spawn_camp_caster"),
            enemy: EnemyArchetype::ClanCaster.id(),
            area: AreaId::NivalisBasin,
            position_local: [0.0, PLAYER_GROUND_OFFSET, -12.0],
            yaw_degrees: 0.0,
            consequential: true,
            chamber: None,
            defense_group: Some(HUNTING_CAMP_GROUP.id),
            speaker: None,
        });
        placements.encounters_mut().push(PlacedEncounter {
            id: ContentId::new("test_spawn_patrol_hunter"),
            enemy: EnemyArchetype::ClanHunter.id(),
            area: AreaId::NivalisBasin,
            position_local: [-3.0, PLAYER_GROUND_OFFSET, -12.0],
            yaw_degrees: 0.0,
            consequential: false,
            chamber: None,
            defense_group: Some(BASIN_PATROL_GROUP.id),
            speaker: None,
        });
        let mut app = clan_test_app();
        app.world_mut().insert_resource(WorldLayout::Campaign);
        app.world_mut().insert_resource(placements);
        app.world_mut().trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: false,
        });
        app.update();

        let mut found = Vec::new();
        let world = app.world_mut();
        for (id, group, class) in world
            .query::<(&EncounterId, &DefenseGroup, &EncounterClass)>()
            .iter(world)
        {
            found.push((*id, *group, *class));
        }
        assert!(
            found.contains(&(
                EncounterId::Added(ContentId::new("test_spawn_camp_caster")),
                HUNTING_CAMP_GROUP,
                EncounterClass::Consequential,
            )),
            "the consequential camp caster spawns under its group: {found:?}"
        );
        assert!(
            found.contains(&(
                EncounterId::Added(ContentId::new("test_spawn_patrol_hunter")),
                BASIN_PATROL_GROUP,
                EncounterClass::Disposable,
            )),
            "the disposable patrol hunter spawns under its group: {found:?}"
        );
    }

    /// A patrol that sights the player engages without being struck;
    /// a story camp that opens with confrontation does not.
    #[test]
    fn patrol_engages_on_sight_while_the_story_camp_holds() {
        let mut app = clan_test_app();
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app, Vec3::new(0.0, PLAYER_GROUND_OFFSET, 0.0));
        let patrol = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(-6.0, PLAYER_GROUND_OFFSET, -6.0),
            "test_sight_patrol",
            EncounterClass::Disposable,
            BASIN_PATROL_GROUP,
        );
        let camp = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(6.0, PLAYER_GROUND_OFFSET, -6.0),
            "test_sight_camp",
            EncounterClass::Consequential,
            HUNTING_CAMP_GROUP,
        );
        let player_pos = position_of(&app, player);
        assert!(
            player_pos.xz().distance(Vec3::new(-6.0, 0.0, -6.0).xz())
                < test_enemies()
                    .get(EnemyArchetype::ClanHunter.id())
                    .expect("hunter definition")
                    .clan_hunter_config()
                    .sight_m,
            "the player starts inside patrol sight"
        );
        for _ in 0..ticks(1.0) {
            app.update();
        }
        let hostility = app.world().resource::<Hostility>();
        assert!(
            hostility.is_hostile(BASIN_PATROL_GROUP),
            "the patrol engages on sight"
        );
        assert!(
            !hostility.is_hostile(HUNTING_CAMP_GROUP),
            "the story camp waits for confrontation"
        );
        assert_eq!(
            app.world()
                .get::<ClanHunterAction>(patrol)
                .expect("patrol action")
                .phase,
            HunterPhase::Engaged
        );
        assert_eq!(
            app.world()
                .get::<ClanHunterAction>(camp)
                .expect("camp action")
                .phase,
            HunterPhase::Waiting
        );
    }

    /// Breaking sight past the leash sends the Hunter searching, then
    /// home: disengaged Hunters no longer block sleep.
    #[test]
    fn hunter_gives_up_and_returns_when_the_player_breaks_sight() {
        let mut app = clan_test_app();
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app, Vec3::new(-6.0, PLAYER_GROUND_OFFSET, 0.0));
        let hunter = spawn_clan(
            &mut app,
            EnemyArchetype::ClanHunter,
            Vec3::new(-6.0, PLAYER_GROUND_OFFSET, -6.0),
            "test_giveup_hunter",
            EncounterClass::Disposable,
            BASIN_PATROL_GROUP,
        );
        step_until(&mut app, ticks(5.0), |world| {
            world
                .get::<ClanHunterAction>(hunter)
                .is_some_and(|action| action.phase == HunterPhase::Engaged)
        });
        assert_eq!(
            *app.world().resource::<CombatState>(),
            CombatState::Engaged,
            "the pursuing hunter engages combat"
        );

        // Let the pursuit actually develop before breaking sight.
        let home = Vec3::new(-6.0, PLAYER_GROUND_OFFSET, -6.0);
        step_until(&mut app, ticks(10.0), |world| {
            world
                .get::<Transform>(hunter)
                .is_some_and(|pose| pose.translation.xz().distance(home.xz()) > 3.0)
        });
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = Vec3::new(9.0, PLAYER_GROUND_OFFSET, 9.0);
        step_until(&mut app, ticks(enemy::SEARCH_SECONDS + 10.0), |world| {
            world.get::<ClanHunterAction>(hunter).is_some_and(|action| {
                matches!(action.phase, HunterPhase::Waiting | HunterPhase::Returning)
            })
        });
        assert_eq!(
            *app.world().resource::<CombatState>(),
            CombatState::Clear,
            "a returning hunter no longer blocks sleep"
        );
    }

    /// Under sustained natural Uumma recovery (with no manual refills),
    /// the Overseer opens with Crystalline Ward, keeps casting Crystal Lance
    /// instead of dropping to plain Crystal Bolts, refreshes Ward when it
    /// expires, saves for Heal when wounded, and retreats instead of casting
    /// Ward at point-blank range when it has room to back off.
    #[test]
    fn overseer_sustains_ward_lance_and_heal_and_retreats_instead_of_point_blank_ward() {
        let ward_id = ContentId::new("crystalline_ward");
        let lance_id = ContentId::new("crystal_lance");
        let config = test_enemies()
            .get(ContentId::new("clan_overseer"))
            .expect("clan_overseer definition")
            .clan_caster_config();
        let powers = crate::content::test_powers();
        let ward_cost = f64::from(powers.get(ward_id).expect("crystalline_ward").cost);
        let lance_cost = f64::from(powers.get(lance_id).expect("crystal_lance").cost);
        let heal_cost = f64::from(powers.get(HEAL).expect("heal").cost);
        let bolt_cost = f64::from(powers.get(CRYSTAL_BOLT).expect("crystal_bolt").cost);
        assert!(bolt_cost < ward_cost && ward_cost < heal_cost && heal_cost < lance_cost);

        let mut app = clan_test_app();
        spawn_static_floor(&mut app);
        let caster_home = Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0);
        // Rush close enough to crowd the Overseer with open room behind it on the 20m floor.
        let player = spawn_player(&mut app, caster_home + Vec3::Z * 2.0);
        // Keep the target alive through 22s of sustained Crystal Lance volleys.
        app.world_mut()
            .entity_mut(player)
            .insert(Health::new(5000.0));
        let overseer = spawn_clan_id(
            &mut app,
            "clan_overseer",
            caster_home,
            "test_overseer",
            EncounterClass::Consequential,
            METHANE_MINE_GROUP,
        );
        let known = app
            .world()
            .get::<KnownPowers>(overseer)
            .expect("known powers");
        for power in [CRYSTAL_BOLT, lance_id, ward_id, HEAL] {
            assert!(known.knows(power), "overseer knows {power}");
        }

        // Crowded with room to retreat, the Overseer backs off instead of warding.
        let start_distance = position_of(&app, overseer)
            .xz()
            .distance(position_of(&app, player).xz());
        let mut cast_while_crowded = false;
        for _ in 0..ticks(0.6) {
            app.update();
            cast_while_crowded |= app
                .world()
                .get::<CastCycle>(overseer)
                .expect("overseer cycle")
                .is_casting();
        }
        assert!(
            !cast_while_crowded,
            "overseer must not stop to cast Ward at point-blank range when able to retreat"
        );
        assert!(
            position_of(&app, overseer)
                .xz()
                .distance(position_of(&app, player).xz())
                > start_distance + 1.0,
            "overseer retreats toward casting range"
        );

        // Place the player at preferred casting range and let sustained combat run
        // purely on natural Uumma recovery (no manual refills).
        let overseer_pos = position_of(&app, overseer);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = overseer_pos + Vec3::Z * config.preferred_range_m;
        let mut casts = Vec::new();
        let mut was_casting = false;
        let mut saw_in_bolt_only_band = false;
        let mut lance_after_low_uumma = false;
        for _ in 0..ticks(22.0) {
            app.update();
            let current_uumma = app
                .world()
                .get::<Uumma>(overseer)
                .expect("overseer uumma")
                .current();
            saw_in_bolt_only_band |= current_uumma >= bolt_cost && current_uumma < lance_cost;
            match app.world().get::<CastCycle>(overseer).expect("cycle") {
                CastCycle::Casting { power, .. } if !was_casting => {
                    casts.push(*power);
                    lance_after_low_uumma |= saw_in_bolt_only_band && *power == lance_id;
                    was_casting = true;
                }
                CastCycle::Idle => was_casting = false,
                CastCycle::Casting { .. } => {}
            }
        }
        let ward_casts = casts.iter().filter(|&&id| id == ward_id).count();
        let bolt_casts = casts.iter().filter(|&&id| id == CRYSTAL_BOLT).count();
        assert_eq!(casts.first().copied(), Some(ward_id), "opens with Ward");
        assert!(
            ward_casts >= 2,
            "refreshes Ward under natural recovery: {casts:?}"
        );
        assert!(
            saw_in_bolt_only_band,
            "pool naturally fell between Bolt and Lance costs during sustained fire"
        );
        assert!(
            lance_after_low_uumma,
            "saves Uumma past Bolt cost to keep casting Crystal Lance: {casts:?}"
        );
        assert_eq!(
            bolt_casts, 0,
            "never degrades into a Crystal Bolt loop: {casts:?}"
        );

        assert_overseer_saves_for_heal(&mut app, player, overseer, config);
    }

    fn assert_overseer_saves_for_heal(
        app: &mut App,
        player: Entity,
        overseer: Entity,
        config: ClanCasterConfig,
    ) {
        // Wait for any in-flight cast from the sustained window to end before
        // draining Uumma and wounding the Overseer.
        step_until(app, ticks(5.0), |world| {
            !world
                .get::<CastCycle>(overseer)
                .expect("overseer cycle")
                .is_casting()
        });
        let maximum_hp = app
            .world()
            .get::<Health>(overseer)
            .expect("overseer health")
            .maximum();
        let bolt_cost = f64::from(
            crate::content::test_powers()
                .get(CRYSTAL_BOLT)
                .expect("crystal_bolt")
                .cost,
        );
        app.world_mut()
            .get_mut::<Health>(overseer)
            .expect("overseer health")
            .set_current(maximum_hp * f64::from(config.heal_below_health_fraction) * 0.5);
        app.world_mut()
            .get_mut::<Uumma>(overseer)
            .expect("overseer uumma")
            .set_current(bolt_cost);
        // Apply a real hit so the shared post-hit pause holds natural HP regen
        // long enough for the wounded Overseer to save from Bolt cost to Heal cost.
        hit(app, player, overseer, 1);
        let overseer_pos = position_of(app, overseer);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = overseer_pos + Vec3::Z * config.preferred_range_m;
        let mut saw_early_cast = false;
        let mut saw_heal = false;
        for _ in 0..ticks(12.0) {
            app.update();
            if let CastCycle::Casting { power, aim, .. } =
                app.world().get::<CastCycle>(overseer).expect("cycle")
            {
                if *power == HEAL && *aim == CastAim::Caster {
                    saw_heal = true;
                    break;
                }
                saw_early_cast = true;
            }
        }
        assert!(
            !saw_early_cast,
            "wounded overseer saves past Bolt/Ward costs for Heal"
        );
        assert!(
            saw_heal,
            "wounded overseer casts Heal once natural recovery pays for it"
        );
    }

    #[test]
    fn shifting_an_origin_moves_fresh_and_renewed_camp_homes_with_one_offset() {
        use crate::content::PlacedEncounter;
        use crate::world::SpawnAreaContent;

        let id = ContentId::new("test_shifted_patrol_hunter");
        let local = Vec3::new(-3.0, 0.0, -12.0);
        let delta = Vec3::new(40.0, 3.0, -25.0);
        let mut placements = test_placements().clone();
        placements.encounters_mut().push(PlacedEncounter {
            id,
            enemy: EnemyArchetype::ClanHunter.id(),
            area: AreaId::NivalisBasin,
            position_local: local.to_array(),
            yaw_degrees: 0.0,
            consequential: false,
            chamber: None,
            defense_group: Some(BASIN_PATROL_GROUP.id),
            speaker: None,
        });
        let mut app = clan_test_app();
        let world = app.world_mut();
        world.insert_resource(WorldLayout::Campaign);
        world.insert_resource(placements);
        crate::content::shift_area_origin(
            &mut world.resource_mut::<Areas>(),
            AreaId::NivalisBasin,
            delta,
        );
        let find = |world: &mut World| {
            world
                .query::<(Entity, &EncounterId, &Transform)>()
                .iter(world)
                .find_map(|(entity, found, pose)| {
                    (*found == EncounterId::Added(id)).then_some((entity, pose.translation))
                })
                .expect("patrol hunter spawned")
        };
        let expected = local + delta + Vec3::Y * PLAYER_GROUND_OFFSET;

        world.trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: false,
        });
        world.flush();
        let (fresh, home) = find(world);
        assert_eq!(home, expected);

        world.write_message(crate::save::RenewArea(AreaId::NivalisBasin));
        world
            .run_system_once(renew_clan_encounters)
            .expect("renewal system");
        let (renewed, home) = find(world);
        assert_ne!(renewed, fresh);
        assert_eq!(home, expected);
    }

    /// The Ice Vault Caster fires Crystal Bolt at preferred range, unleashes
    /// Frost Pulse (damaging and slowing the player) when rushed into pulse
    /// reach, and casts Heal when wounded with breathing room.
    #[test]
    fn vault_caster_casts_bolt_frost_pulse_and_heal() {
        let frost_pulse = ContentId::new("frost_pulse");
        let slow_id = ContentId::new("frost_pulse_slow");
        let config = test_enemies()
            .get(ContentId::new("clan_vault_caster"))
            .expect("clan_vault_caster")
            .clan_caster_config();
        let mut app = clan_test_app();
        spawn_static_floor(&mut app);

        let caster_home = Vec3::new(0.0, PLAYER_GROUND_OFFSET, -6.0);
        let caster = spawn_clan_id(
            &mut app,
            "clan_vault_caster",
            caster_home,
            "test_vault_caster",
            EncounterClass::Disposable,
            ICE_VAULT_GROUP,
        );
        let player = spawn_player(&mut app, caster_home + Vec3::Z * config.preferred_range_m);

        // 1. At preferred range, the engage-on-sight Caster fires Crystal Bolt.
        step_until(&mut app, ticks(4.0), |world| {
            matches!(
                world.get::<CastCycle>(caster).expect("cycle"),
                CastCycle::Casting { power, .. } if *power == CRYSTAL_BOLT
            )
        });
        step_until(&mut app, ticks(4.0), |world| {
            !world.get::<CastCycle>(caster).expect("cycle").is_casting()
        });
        // Let the released Crystal Bolt resolve before sampling health for Frost Pulse,
        // so the pulse damage assertion cannot be confounded by the earlier bolt.
        step_until(&mut app, ticks(4.0), |world| {
            world
                .query_filtered::<Entity, With<crate::ranged::RangedShot>>()
                .iter(world)
                .next()
                .is_none()
        });

        // 2. Rush inside Frost Pulse reach: Caster casts Frost Pulse, damaging and slowing the player.
        let pulse_def = crate::content::test_powers()
            .get(frost_pulse)
            .expect("frost_pulse");
        let PowerTargeting::OutwardPulse { radius_m, .. } = pulse_def.targeting else {
            unreachable!("frost_pulse is an OutwardPulse")
        };
        let caster_pos = position_of(&app, caster);
        let player_hp_before = health_of(&app, player);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = caster_pos + Vec3::Z * (radius_m * 0.6);
        let pulse_cost = f64::from(pulse_def.cost);
        app.world_mut()
            .get_mut::<Uumma>(caster)
            .expect("caster uumma")
            .set_current(pulse_cost + 20.0);
        step_until(&mut app, ticks(4.0), |world| {
            matches!(
                world.get::<CastCycle>(caster).expect("cycle"),
                CastCycle::Casting { power, aim, .. }
                    if *power == frost_pulse && *aim == CastAim::Surroundings
            )
        });
        step_until(&mut app, ticks(4.0), |world| {
            !world.get::<CastCycle>(caster).expect("cycle").is_casting()
        });
        app.update();
        assert!(
            health_of(&app, player) < player_hp_before,
            "Frost Pulse damages the rushing player"
        );
        assert!(
            app.world()
                .get::<ActorStatuses>(player)
                .expect("player statuses")
                .instances()
                .iter()
                .any(|instance| instance.key.effect_id == slow_id),
            "Frost Pulse applies frost_pulse_slow to the player"
        );

        // 3. Wound the caster and back off to preferred range: it casts Heal.
        let caster_pos = position_of(&app, caster);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation = caster_pos + Vec3::Z * config.preferred_range_m;
        let max_hp = app
            .world()
            .get::<Health>(caster)
            .expect("caster health")
            .maximum();
        app.world_mut()
            .get_mut::<Health>(caster)
            .expect("caster health")
            .set_current(max_hp * f64::from(config.heal_below_health_fraction) * 0.5);
        let heal_cost = f64::from(crate::content::test_powers().get(HEAL).expect("heal").cost);
        app.world_mut()
            .get_mut::<Uumma>(caster)
            .expect("caster uumma")
            .set_current(heal_cost + 20.0);
        step_until(&mut app, ticks(4.0), |world| {
            matches!(
                world.get::<CastCycle>(caster).expect("cycle"),
                CastCycle::Casting { power, aim, .. }
                    if *power == HEAL && *aim == CastAim::Caster
            )
        });
    }
}
