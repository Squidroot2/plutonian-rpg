use super::{
    Area, AreaInstance, AreaMember, AreaTerrain, WorldLayout, build_area, find_instance,
    remove_area,
};
use crate::{
    GameState,
    appearance::AppearanceModels,
    camera::Orbit,
    combat::{ActorDefeated, ConfirmedHit, Dead, Hit, PowerHit},
    content::NpcId,
    controls::{Control, Keybinds},
    dialogue::{Dialogue, DialogueCatalog, DialogueClick, NoticeId},
    dungeon::{DungeonTarget, LANDING_CAMERA_PITCH},
    interaction::{ActiveChest, ActiveRack, LootTarget, Nearby},
    loading::GameAssets,
    player::{Dodge, MovementInput, PLAYER_GROUND_OFFSET, Player},
    quest::{QuestAction, QuestJournal},
    save::{EncounterId, LiveAreaRecords, LiveRestoreMode, capture_area_records},
    statuses::{ActorStatuses, ConfirmedStatusEvent, StatusEventLog},
    weapon::WeaponAttack,
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, gltf::Gltf, prelude::*};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const FADE_SECONDS: f32 = 0.16;
const BUILD_TIMEOUT: Duration = Duration::from_secs(30);
const LANDING_RANGE_M: f32 = 6.0;
/// PreUpdate runs before Bevy applies state transitions. Close that input
/// window after a transfer has settled its departure frame in Last.
pub fn input_unlocked(next: Option<Res<NextState<GameState>>>) -> bool {
    !next.is_some_and(|next| matches!(*next, NextState::Pending(GameState::Transferring)))
}

/// Ordering set for Area transfer advancement in `Last`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TransferSystems;

/// Read-only progress of an active transfer for presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransferProgress {
    Fade { alpha: f32 },
    Building,
    Failed,
}

pub(crate) struct TransferPlugin;

impl Plugin for TransferPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Transfer>()
            .add_systems(
                Last,
                drive
                    .in_set(TransferSystems)
                    .run_if(|transfer: Res<Transfer>| transfer.busy()),
            )
            .add_systems(
                OnEnter(GameState::Loading),
                |mut transfer: ResMut<Transfer>| {
                    *transfer = Transfer::default();
                },
            );
    }
}

#[derive(Clone, Copy)]
pub struct Arrival {
    pub area: Area,
    pub probe: Vec3,
    pub yaw: Option<f32>,
    pub notice: NoticeId,
    pub portal: Option<DungeonTarget>,
}

#[derive(Clone, Copy)]
struct Departure {
    area: Area,
    pose: Transform,
}

#[derive(Resource, Default)]
pub enum Transfer {
    #[default]
    Idle,
    Requested(Arrival),
    InProgress(Transaction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum StatusActorKey {
    Player,
    Encounter(EncounterId),
    Npc(NpcId),
}

/// Post-cancellation status snapshot held only inside an active transfer
/// [`Transaction`] for rollback; never persisted in `LiveAreaRecords`.
struct RollbackStatuses {
    actors: Vec<(StatusActorKey, ActorStatuses)>,
    source_entities: BTreeMap<Entity, StatusActorKey>,
}

impl RollbackStatuses {
    fn capture(world: &mut World, source: Entity) -> Self {
        let mut actors = Vec::new();
        let mut source_entities = BTreeMap::new();
        let mut query = world.query::<(
            Entity,
            Option<&Player>,
            Option<&EncounterId>,
            Option<&NpcId>,
            Option<&AreaMember>,
            Option<&ActorStatuses>,
            Has<Dead>,
        )>();
        for (entity, player, encounter, npc, owner, statuses, dead) in query.iter(world) {
            let is_player = player.is_some();
            if !is_player && owner.is_none_or(|member| member.0 != source) {
                continue;
            }
            let key = match (is_player, encounter, npc) {
                (true, _, _) => StatusActorKey::Player,
                (false, Some(&id), _) => StatusActorKey::Encounter(id),
                (false, None, Some(&id)) => StatusActorKey::Npc(id),
                _ => continue,
            };
            source_entities.insert(entity, key);
            if !dead
                && let Some(statuses) = statuses
                && !statuses.is_empty()
            {
                actors.push((key, statuses.clone()));
            }
        }
        Self {
            actors,
            source_entities,
        }
    }

    fn restore(&self, world: &mut World, area_instance: Entity) {
        if self.actors.is_empty() {
            return;
        }
        let mut current_entities = BTreeMap::new();
        let mut living = std::collections::BTreeSet::new();
        let mut query = world.query::<(
            Entity,
            Option<&Player>,
            Option<&EncounterId>,
            Option<&NpcId>,
            Option<&AreaMember>,
            Has<Dead>,
        )>();
        for (entity, player, encounter, npc, owner, dead) in query.iter(world) {
            let is_player = player.is_some();
            if !is_player && owner.is_none_or(|member| member.0 != area_instance) {
                continue;
            }
            let key = match (is_player, encounter, npc) {
                (true, _, _) => StatusActorKey::Player,
                (false, Some(&id), _) => StatusActorKey::Encounter(id),
                (false, None, Some(&id)) => StatusActorKey::Npc(id),
                _ => continue,
            };
            current_entities.insert(key, entity);
            if !dead {
                living.insert(entity);
            }
        }
        for (actor_key, snapshot) in &self.actors {
            let Some(&target) = current_entities.get(actor_key) else {
                continue;
            };
            if !living.contains(&target) {
                continue;
            }
            let mut restored = snapshot.clone();
            restored.remap_source_actors(|old_source| {
                self.source_entities
                    .get(&old_source)
                    .and_then(|key| current_entities.get(key).copied())
                    .unwrap_or(old_source)
            });
            if let Some(mut statuses) = world.get_mut::<ActorStatuses>(target) {
                *statuses = restored;
            }
        }
    }
}

pub struct Transaction {
    arrival: Arrival,
    departure: Departure,
    rollback_statuses: RollbackStatuses,
    started: Instant,
    phase: Phase,
}

enum Phase {
    FadeOut(f32),
    Preparing,
    Build {
        instance: Entity,
        deadline: Instant,
        recovery: bool,
    },
    Failed,
    FadeIn(f32),
}

impl Transfer {
    pub fn request(&mut self, arrival: Arrival) {
        if matches!(self, Self::Idle) {
            *self = Self::Requested(arrival);
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub fn revealing(&self) -> bool {
        matches!(self, Self::InProgress(transaction) if matches!(transaction.phase, Phase::FadeIn(_)))
    }

    pub fn progress(&self) -> Option<TransferProgress> {
        match self {
            Self::Idle | Self::Requested(_) => None,
            Self::InProgress(transaction) => Some(match transaction.phase {
                Phase::FadeOut(elapsed) => TransferProgress::Fade {
                    alpha: (elapsed / FADE_SECONDS).clamp(0.0, 1.0),
                },
                Phase::Preparing | Phase::Build { .. } => TransferProgress::Building,
                Phase::Failed => TransferProgress::Failed,
                Phase::FadeIn(elapsed) => TransferProgress::Fade {
                    alpha: (1.0 - elapsed / FADE_SECONDS).clamp(0.0, 1.0),
                },
            }),
        }
    }

    /// Recover a fall in the starting Area: outside the Clara pass for
    /// the high ice, whose way back is a long road, and at the start otherwise.
    pub(crate) fn request_fall(&mut self, layout: WorldLayout, area: Area) {
        self.request(Arrival {
            area: Area::default(),
            probe: if area == Area::ClaraAbbey {
                crate::clara_abbey::surface_return_probe()
            } else {
                layout.start()
            },
            yaw: None,
            notice: NoticeId::AreaFallRecoveryUnavailable,
            portal: None,
        });
    }
}

fn drive(world: &mut World) {
    let mut transfer = std::mem::take(&mut *world.resource_mut::<Transfer>());
    match &mut transfer {
        Transfer::Idle => {}
        Transfer::Requested(arrival) => {
            transfer = begin(world, *arrival).map_or(Transfer::Idle, Transfer::InProgress);
        }
        Transfer::InProgress(transaction) => {
            if *world.resource::<State<GameState>>().get() == GameState::Transferring {
                if transaction.advance(world) {
                    transfer = Transfer::Idle;
                }
            }
        }
    }
    *world.resource_mut::<Transfer>() = transfer;
}

fn begin(world: &mut World, arrival: Arrival) -> Option<Transaction> {
    if *world.resource::<State<GameState>>().get() != GameState::Playing
        || matches!(
            *world.resource::<NextState<GameState>>(),
            NextState::Pending(_)
        )
    {
        return None;
    }
    let (entity, player, pose) = world
        .query_filtered::<(Entity, &Player, &Transform), Without<Dead>>()
        .single(world)
        .ok()?;
    let departure = Departure {
        area: player.area,
        pose: if arrival.portal.is_none() {
            player
                .fall_recovery_ground
                .expect("entry away from the starting Area seeds a grounded recovery pose")
        } else {
            *pose
        },
    };
    let source = find_instance(world, departure.area)?;
    if departure.area == arrival.area || !world.get::<AreaInstance>(source)?.ready() {
        return None;
    }
    let server = world.resource::<AssetServer>().clone();
    let mut assets = world.resource_mut::<GameAssets>();
    assets.retain_areas(&[departure.area, arrival.area]);
    assets.request_area(arrival.area, &server);
    clear_transients(world, entity);
    let rollback_statuses = RollbackStatuses::capture(world, source);
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Transferring);
    Some(Transaction {
        arrival,
        departure,
        rollback_statuses,
        started: Instant::now(),
        phase: Phase::FadeOut(0.0),
    })
}

fn clear_transients(world: &mut World, entity: Entity) {
    world.resource_mut::<Dialogue>().clear();
    world.insert_resource(DialogueClick::default());
    world.insert_resource(crate::camera::ConversationFraming::default());
    world.insert_resource(Nearby::default());
    world.insert_resource(LootTarget::default());
    world.insert_resource(ActiveChest::default());
    world.insert_resource(ActiveRack::default());
    world.insert_resource(crate::crafting::ActiveCraftingStation::default());
    world.insert_resource(crate::trading::ActiveMerchant::default());
    world.insert_resource(MovementInput::default());
    world.resource_mut::<Messages<Hit>>().clear();
    world.resource_mut::<Messages<PowerHit>>().clear();
    world.resource_mut::<Messages<ConfirmedHit>>().clear();
    world.resource_mut::<Messages<ActorDefeated>>().clear();
    world
        .resource_mut::<Messages<ConfirmedStatusEvent>>()
        .clear();
    let mut player = world.entity_mut(entity);
    player.remove::<crate::ranged::Aiming>();
    player
        .get_mut::<Dodge>()
        .expect("player can dodge")
        .cancel_motion();
    player
        .get_mut::<WeaponAttack>()
        .expect("player can attack")
        .cancel();
    player
        .get_mut::<crate::ranged::RangedCycle>()
        .expect("player has weapon handling")
        .cancel();
    let reserved_status_uses = player
        .get_mut::<crate::powers::CastCycle>()
        .expect("player can cast")
        .take_status_uses();
    if let Some(mut statuses) = player.get_mut::<crate::statuses::ActorStatuses>() {
        statuses.release_reservations(&reserved_status_uses);
    }
    player
        .get_mut::<crate::consumables::DrinkCycle>()
        .expect("player can drink")
        .cancel();
}

impl Transaction {
    fn advance(&mut self, world: &mut World) -> bool {
        let delta = world.resource::<Time<Real>>().delta_secs();
        match self.phase {
            Phase::FadeOut(elapsed) if elapsed + delta < FADE_SECONDS => {
                self.phase = Phase::FadeOut(elapsed + delta);
            }
            Phase::FadeOut(_) | Phase::Preparing => self.prepare(world),
            Phase::Build {
                instance,
                deadline,
                recovery,
            } => {
                self.finish_build(world, instance, deadline, recovery);
            }
            Phase::Failed => self.failure_input(world),
            Phase::FadeIn(elapsed) if elapsed + delta < FADE_SECONDS => {
                self.phase = Phase::FadeIn(elapsed + delta);
            }
            Phase::FadeIn(_) => {
                world
                    .resource_mut::<NextState<GameState>>()
                    .set(GameState::Playing);
                return true;
            }
        }
        false
    }

    fn prepare(&mut self, world: &mut World) {
        match assets_ready(world, self.arrival.area) {
            Ok(true) => {}
            Ok(false) if self.started.elapsed() < BUILD_TIMEOUT => {
                self.phase = Phase::Preparing;
                return;
            }
            result => {
                let reason = result.err().unwrap_or_else(|| "timed out".into());
                warn!(
                    "Could not prepare {:?} transfer assets: {reason}",
                    self.arrival.area
                );
                self.report_failure(world);
                return;
            }
        }
        let source = find_instance(world, self.departure.area)
            .expect("the source remains resident until destination preparation succeeds");
        capture_area_records(world, self.departure.area);
        remove_area(world, source);
        self.build(world, self.arrival.area, false);
    }

    fn build(&mut self, world: &mut World, area: Area, recovery: bool) {
        let mode = if recovery {
            LiveRestoreMode::Recovery
        } else {
            LiveRestoreMode::Reentry
        };
        self.phase = if matches!(assets_ready(world, area), Ok(true))
            && let Some(instance) = build_area(world, area, mode)
        {
            Phase::Build {
                instance,
                deadline: Instant::now() + BUILD_TIMEOUT,
                recovery,
            }
        } else {
            Phase::Failed
        };
    }

    fn finish_build(
        &mut self,
        world: &mut World,
        instance: Entity,
        deadline: Instant,
        recovery: bool,
    ) {
        let area = if recovery {
            self.departure.area
        } else {
            self.arrival.area
        };
        let navigation_failed = world
            .get::<AreaInstance>(instance)
            .is_some_and(|built| built.navigation_error().is_some());
        if world
            .get::<AreaInstance>(instance)
            .is_some_and(AreaInstance::ready)
        {
            if recovery {
                self.report_failure(world);
                return;
            }
            if let Some(position) = probe_landing(world, instance, self.arrival.probe) {
                commit(world, self.arrival, position);
                info!(
                    "AREA TRANSFER {:?} -> {:?}: {:.1} ms to commit",
                    self.departure.area,
                    area,
                    self.started.elapsed().as_secs_f64() * 1000.0
                );
                self.phase = Phase::FadeIn(0.0);
                return;
            }
        } else if !navigation_failed && Instant::now() < deadline {
            return;
        }
        warn!("Could not finish building or find a clear landing in {area:?}");
        remove_area(world, instance);
        world
            .resource_mut::<LiveAreaRecords>()
            .set_absent(area, true);
        if recovery {
            self.phase = Phase::Failed;
        } else {
            self.build(world, self.departure.area, true);
        }
    }

    fn report_failure(&mut self, world: &mut World) {
        world
            .resource_mut::<GameAssets>()
            .retain_areas(&[self.departure.area]);
        let mut players = world.query::<(&mut Player, &mut Dodge, &mut Transform)>();
        let (mut player, mut dodge, mut pose) = players
            .single_mut(world)
            .expect("departure keeps the player resident");
        if self.arrival.portal.is_none() {
            player.respawn(&mut dodge, &mut pose, self.departure.pose.translation);
            player.area = self.departure.area;
            player.fall_recovery_ground = Some(self.departure.pose);
            player.grounded = true;
        }
        *pose = self.departure.pose;
        if let Some(source) = find_instance(world, self.departure.area) {
            self.rollback_statuses.restore(world, source);
        }
        crate::camera::reset_temporal_history_in_world(world);
        world.resource_scope(|world, catalog: Mut<DialogueCatalog>| {
            world
                .resource_mut::<Dialogue>()
                .show_notice(&catalog, self.arrival.notice);
        });
        self.phase = Phase::FadeIn(0.0);
    }

    fn failure_input(&mut self, world: &mut World) {
        let keys = world.resource::<ButtonInput<KeyCode>>();
        let bindings = world.resource::<Keybinds>();
        if keys.just_pressed(KeyCode::Escape) {
            world
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Loading);
        } else if bindings.just_pressed(Control::MenuAction, keys) {
            self.build(world, self.departure.area, true);
        }
    }
}

pub fn assets_ready(world: &World, area: Area) -> Result<bool, String> {
    world.resource::<GameAssets>().area_assets_ready(
        area,
        world.resource::<AppearanceModels>(),
        world.resource::<AssetServer>(),
        world.resource::<Assets<Gltf>>(),
    )
}

fn probe_landing(world: &mut World, instance: Entity, probe: Vec3) -> Option<Vec3> {
    world
        .run_system_once(
            move |player: Single<(Entity, &Collider), With<Player>>,
                  colliders: Query<
                (Entity, Option<&AreaMember>, Option<&ColliderOf>),
                With<Collider>,
            >,
                  terrain: Query<(), With<AreaTerrain>>,
                  spatial: SpatialQuery| {
                let (entity, capsule) = *player;
                let owner = AreaMember(instance);
                let terrain_filter = SpatialQueryFilter::from_excluded_entities(
                    colliders.iter().filter_map(|(candidate, member, body)| {
                        let support = member == Some(&owner)
                            && terrain.contains(body.map_or(candidate, |body| body.body));
                        (!support).then_some(candidate)
                    }),
                );
                let height = crate::terrain::walkable_height(
                    &spatial,
                    &terrain_filter,
                    probe,
                    LANDING_RANGE_M,
                    PLAYER_GROUND_OFFSET,
                )?;
                let position = probe.with_y(height);
                let clearance = SpatialQueryFilter::from_excluded_entities([entity]);
                spatial
                    .shape_intersections(capsule, position, Quat::IDENTITY, &clearance)
                    .is_empty()
                    .then_some(position)
            },
        )
        .expect("a landing probe needs the resident player and physics")
}

fn commit(world: &mut World, arrival: Arrival, position: Vec3) {
    let mut players = world.query::<(&mut Player, &mut Dodge, &mut Transform)>();
    let (mut player, mut dodge, mut pose) = players
        .single_mut(world)
        .expect("transfer keeps the player resident");
    player.respawn(&mut dodge, &mut pose, position);
    player.area = arrival.area;
    player.grounded = true;
    if !arrival.area.recovers_at_start() {
        player.fall_recovery_ground = Some(*pose);
    }
    discard_outgoing_statuses(world);
    if let Some(yaw) = arrival.yaw {
        let mut orbit = world.resource_mut::<Orbit>();
        orbit.yaw = yaw;
        orbit.pitch = LANDING_CAMERA_PITCH;
    }
    crate::camera::reset_temporal_history_in_world(world);
    let mut journal = world.resource_mut::<QuestJournal>();
    match arrival.portal {
        Some(DungeonTarget::Hatch) => journal.record(QuestAction::EnteredRelay),
        Some(DungeonTarget::Exit) => journal.offer_cavern_report(),
        Some(DungeonTarget::WormNestEntrance) => journal.record(QuestAction::EnteredWormNest),
        // The inn cellar records no entry action and discovers nothing:
        // the crossing inn remains the single Nivalis Basin discovery.
        Some(DungeonTarget::InnCellarEntrance | DungeonTarget::InnCellarExit) => {}
        _ => {}
    }
}

fn discard_outgoing_statuses(world: &mut World) {
    let mut players = world.query_filtered::<&mut ActorStatuses, With<Player>>();
    if let Ok(mut statuses) = players.single_mut(world) {
        statuses.clear();
    }
    if let Some(mut event_log) = world.get_resource_mut::<StatusEventLog>() {
        event_log.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        consumables::DrinkCycle,
        content::{ContentId, test_statuses},
        powers::{CastAim, CastCycle},
        ranged::RangedCycle,
        statuses::{ActorStatuses, StatusInstanceId, StatusSourceKey},
    };

    #[test]
    fn transfer_cancellation_releases_only_the_live_reserved_status_uses() {
        let mut app = App::new();
        app.init_resource::<Dialogue>()
            .insert_resource(DialogueClick::default())
            .init_resource::<Nearby>()
            .init_resource::<ActiveChest>()
            .init_resource::<ActiveRack>()
            .init_resource::<crate::crafting::ActiveCraftingStation>()
            .init_resource::<crate::trading::ActiveMerchant>()
            .init_resource::<MovementInput>()
            .add_message::<Hit>()
            .add_message::<PowerHit>()
            .add_message::<ConfirmedHit>()
            .add_message::<ActorDefeated>()
            .add_message::<ConfirmedStatusEvent>();
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Dodge::default(),
                WeaponAttack::default(),
                RangedCycle::default(),
                DrinkCycle::default(),
                ActorStatuses::default(),
            ))
            .id();

        let catalog = test_statuses();
        let discount = catalog
            .get(ContentId::new("next_cast_discount"))
            .expect("shipped discount");
        let group = catalog.group(discount.group).expect("discount group");
        let instance = app
            .world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("player statuses")
            .admit(
                discount,
                group,
                StatusSourceKey {
                    effect_id: discount.id,
                    grant_id: ContentId::new("test_grant"),
                    source_actor: player,
                },
            )
            .expect("test grant admitted");
        assert!(
            app.world_mut()
                .get_mut::<ActorStatuses>(player)
                .expect("player statuses")
                .reserve_use(instance)
        );
        app.world_mut()
            .entity_mut(player)
            .insert(CastCycle::Casting {
                power: ContentId::new("heal"),
                aim: CastAim::Caster,
                elapsed: 0.0,
                duration: 1.0,
                cost: 30.0,
                // A stale ID stands in for a use that expired mid-cast: the
                // transfer release must leave live state untouched by it.
                status_uses: vec![StatusInstanceId(999), instance],
            });

        clear_transients(app.world_mut(), player);

        assert!(matches!(
            app.world().get::<CastCycle>(player),
            Some(CastCycle::Idle)
        ));
        let statuses = app
            .world()
            .get::<ActorStatuses>(player)
            .expect("player statuses");
        let live = statuses.instance(instance).expect("discount live");
        assert_eq!(live.remaining_uses, discount.uses, "nothing was spent");
        assert_eq!(
            live.reserved_uses, 0,
            "transfer cancellation releases the hold"
        );
    }
}
