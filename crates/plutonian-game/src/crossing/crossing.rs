pub(crate) use super::overlook::in_valley;
use super::{caravan, village};
#[allow(
    unused_imports,
    reason = "Arrival variants are named by live-record tests and transfers in #537"
)]
pub(crate) use caravan::Arrival;
#[cfg(any(test, feature = "test-support"))]
pub use caravan::COURTYARD_AUDITOR_POST;
#[cfg(any(test, feature = "test-support"))]
pub use caravan::PET_CROWN_LEAN_RAD;
pub use caravan::TameVellik;
pub use caravan::spawn_stationed_speaker;
pub use caravan::{Caravan, WagonUnit};
pub(crate) use caravan::{CaravanBody, SavedCaravan, apply_saved_pose, settled_components};
pub(crate) use caravan::{OVERLOOK_LOCATION_ID, sync_crossing_discoveries};
pub use caravan::{VELLIK_COLLIDER_SIZE, VELLIK_LEGS, WAGON_WHEEL_PREFIX};
#[cfg(test)]
pub(crate) use caravan::{spawn_npc_placements, tovan_merchant};

use crate::{
    GameState,
    combat::Dead,
    content::NpcId,
    dialogue::NoticeId,
    enemy::GroundMovement,
    interaction::ReadableNotice,
    loading::{GameAssets, PendingScene, scene_ready, spawn_static_scenes},
    npc_route::{self, NpcRoute, RouteStop},
    quest::{QuestAction, QuestJournal, WAYSTONE_REPAIR},
    save::{CROSSING_INN_BED, CheckpointBed, ILO_CAMP_BED},
    world::{Area, SessionEntity, SpawnAreaContent},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

pub(crate) const FLATS_FAR_WALL_Z: f32 = 532.0;
pub(crate) const WEST_RECOVERY_X: f32 = -135.0;
/// Beyond the back wall of the deep Sawjaw roost.
pub(crate) const EAST_RECOVERY_X: f32 = 95.0;
pub const GATE_CENTER: Vec3 = Vec3::new(-30.0, 2.30, 27.2);
pub const GATE_SIZE: Vec3 = Vec3::new(10.05, 8.7, 1.1);
pub const FLATS_MODEL: &str = "models/listening_flats.glb";
pub const GATE_MODEL: &str = "models/nivalis_gate.glb";
pub const VELLIK_MODEL: &str = "models/vellik.glb";
pub const WAGON_MODEL: &str = "models/crossing_wagon.glb";
pub const GATE_ENTITY_NAME: &str = "Perimeter solid Gate leaf";

pub const INNKEEPER_POST: Vec3 = Vec3::new(-105.0, -1.46, 507.0);
pub(crate) const INN_BED: Vec3 = Vec3::new(-117.5, -0.87, 514.0);
pub const INN_AUDITOR_POST: Vec3 = Vec3::new(-109.0, -1.46, 514.0);
/// Ilo's standing post outside his camp tent in the first wide basin.
pub const ILO_POST: Vec3 = Vec3::new(-109.2, -1.46, 161.2);
pub(crate) const ILO_FACING: Vec3 = Vec3::new(0.45, 0.0, -0.89);
/// Seconds Ilo pauses at camp and at each nearby waystone on his rounds.
pub const ILO_ROUNDS_PAUSE_SECONDS: f32 = 20.0;
/// Road-side standing point beside the lit waystone north of Ilo's camp (`(-106.6, 132.5)`).
pub const ILO_NORTH_WAYSTONE_STOP: Vec2 = Vec2::new(-105.3, 132.5);
/// Road-side standing point beside `waystone_first_basin` south of Ilo's camp (`(-78.7, 179.3)`).
pub const ILO_SOUTH_WAYSTONE_STOP: Vec2 = Vec2::new(-79.4, 180.4);

/// Ilo's repeating route after the road is lit: camp, the north waystone,
/// and the first-basin waystone south of camp, staying well clear of the cave.
pub fn ilo_rounds() -> NpcRoute {
    NpcRoute::starting_at(
        Area::NivalisBasin,
        vec![
            RouteStop::new(ILO_POST.xz(), ILO_FACING, ILO_ROUNDS_PAUSE_SECONDS),
            RouteStop::new(
                ILO_NORTH_WAYSTONE_STOP,
                Vec3::NEG_X,
                ILO_ROUNDS_PAUSE_SECONDS,
            ),
            RouteStop::new(
                ILO_SOUTH_WAYSTONE_STOP,
                Vec3::new(0.7, 0.0, -1.1),
                ILO_ROUNDS_PAUSE_SECONDS,
            ),
        ],
        1,
    )
}
/// Interaction anchor on the aisle edge of the travelers' cot inside Ilo's tent.
pub(crate) const ILO_CAMP_BED_POS: Vec3 = Vec3::new(-112.45, -0.82, 165.4);
/// Interaction anchor for Ilo's count book on the stand inside his tent.
pub const ILO_COUNT_BOOK_POS: Vec3 = Vec3::new(-109.85, -0.62, 165.4);
/// Sealed cellar hatch floor center and interaction anchor inside the east storeroom.
pub const INN_CELLAR_HATCH: Vec3 = Vec3::new(-92.5, -1.46, 512.2);
/// Safe return landing north of the sealed cellar hatch, facing north (`yaw = 0.0`) into the storeroom.
/// Probes targeting this landing must start below the `Y = 2.54` storeroom ceiling (for example `+ 2.6 m`).
pub const INN_CELLAR_HATCH_RETURN: Vec3 = Vec3::new(-92.5, -1.46, 509.8);

// Matches the center opening in scripts/blender/crossing.py. The leaf
// shifts into the partition in one step, taking its collision with it.
const DOOR_SIZE: Vec3 = Vec3::new(2.4, 2.9, 0.16);
const DOOR_CENTER: Vec3 = Vec3::new(-109.0, -0.01, 510.0);

#[derive(Component)]
struct AuditorDoor;

#[derive(Component)]
pub struct InnAuditorStation;

const GATE_LIFT_M: f32 = 8.7;
const GATE_TRAVEL_SECONDS: f32 = 3.0;

pub(crate) struct CrossingAssets {
    pub(crate) terrain: (Handle<Gltf>, Handle<Gltf>),
    gate: Handle<Gltf>,
    pub(crate) vellik: Handle<Gltf>,
    pub(crate) wagon: Handle<Gltf>,
}

impl CrossingAssets {
    pub(crate) fn load(server: &AssetServer) -> Self {
        Self {
            terrain: (
                server.load(FLATS_MODEL),
                server.load("models/listening_flats_collision.glb"),
            ),
            gate: server.load(GATE_MODEL),
            vellik: server.load(VELLIK_MODEL),
            wagon: server.load(WAGON_MODEL),
        }
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle<Gltf>> + Clone {
        [
            &self.terrain.0,
            &self.terrain.1,
            &self.gate,
            &self.vellik,
            &self.wagon,
        ]
        .into_iter()
    }
}

#[derive(Component)]
pub struct CrossingGate {
    elapsed: f32,
}

impl CrossingGate {
    pub(crate) fn new(elapsed: f32) -> Self {
        Self {
            elapsed: elapsed.clamp(0.0, GATE_TRAVEL_SECONDS),
        }
    }

    pub(crate) fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Resume an in-progress lift at `elapsed`, moving the leaf (and its
    /// collider, which rides the entity transform) to match.
    pub fn restore(&mut self, elapsed: f32, transform: &mut Transform) {
        self.elapsed = elapsed.clamp(0.0, GATE_TRAVEL_SECONDS);
        transform.translation.y = self.height();
    }

    pub fn open(&self) -> bool {
        self.elapsed >= GATE_TRAVEL_SECONDS
    }

    fn height(&self) -> f32 {
        let t = self.elapsed / GATE_TRAVEL_SECONDS;
        GATE_CENTER.y + GATE_LIFT_M * t * t * (3.0 - 2.0 * t)
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CaravanArrivalSystems;

pub struct CrossingPlugin;

impl Plugin for CrossingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                caravan::resolve_innkeeper_corpse_loot
                    .run_if(in_state(GameState::Playing))
                    .in_set(crate::combat::CombatSystems::React)
                    .before(crate::save::BedSaveSet),
                caravan::withdraw_issued_cellar_key
                    .run_if(in_state(GameState::Playing))
                    .after(crate::interaction::InteractionSystems),
                caravan::record_inn_defeats
                    .run_if(in_state(GameState::Playing))
                    .in_set(crate::combat::CombatSystems::React),
            ),
        );
        app.add_systems(
            OnTransition {
                exited: GameState::Loading,
                entered: GameState::Playing,
            },
            caravan::sync_inn_defeats,
        );
        super::overlook::register(app);
        super::waystones::register(app);
        app.add_observer(spawn_crossing)
            .add_observer(caravan::spawn_stationed_speakers)
            .add_observer(caravan::spawn_npc_placements)
            .add_systems(
                crate::world::GroundArea,
                caravan::stage_caravan
                    .run_if(|scope: Res<crate::world::GroundingArea>| scope.rebuild_basin),
            )
            .add_systems(
                FixedUpdate,
                (
                    lift_gate,
                    caravan::stage_caravan,
                    caravan::move_caravan,
                    caravan::settle_villagers,
                    caravan::place_auditor,
                    sync_auditor_door,
                )
                    .chain()
                    .in_set(CaravanArrivalSystems)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_observer(
                crate::navigation::cancel_slot_on_remove::<village::Homebound>(
                    crate::navigation::PathSlot::Homebound,
                ),
            )
            .add_systems(FixedUpdate, village::movement_systems())
            .add_systems(
                FixedUpdate,
                sync_ilo_route
                    .before(npc_route::walk_routes)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                caravan::animate
                    .after(crate::player::advance_petting)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn spawn_crossing(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    journal: Res<QuestJournal>,
    live: Res<crate::save::LiveAreaRecords>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != crate::world::Area::NivalisBasin {
        return;
    }
    let Some(crossing) = &assets.crossing else {
        return;
    };
    spawn_static_scenes(
        &mut commands,
        &models,
        &crossing.terrain,
        ("Listening Flats", "Listening Flats collision"),
        Vec3::ZERO,
    );

    spawn_inn_fixtures(&mut commands, &mut meshes, &mut materials, &journal);
    spawn_ilo_camp_fixtures(&mut commands);

    let model = models
        .get(&crossing.gate)
        .expect("the validated gate model is loaded");
    let gate = CrossingGate::new(live.crossing_gate_elapsed().unwrap_or_else(|| {
        if journal.has_occurred(QuestAction::DefeatedFiveCavernHushcaps) {
            GATE_TRAVEL_SECONDS
        } else {
            0.0
        }
    }));
    commands
        .spawn((
            SessionEntity,
            Name::new(GATE_ENTITY_NAME),
            Transform::from_translation(GATE_CENTER.with_y(gate.height())),
            Visibility::default(),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(GATE_SIZE.x, GATE_SIZE.y, GATE_SIZE.z),
            gate,
        ))
        .with_children(|gate| {
            gate.spawn((PendingScene, WorldAssetRoot(model.scenes[0].clone())))
                .observe(scene_ready);
        });

    for (at, tint) in [
        (Vec3::new(-30.0, 4.2, 34.0), Color::srgb(0.65, 0.44, 0.28)),
        (Vec3::new(-58.0, 4.3, 58.0), Color::srgb(0.29, 0.61, 0.85)),
        (Vec3::new(-101.0, 5.2, 84.0), Color::srgb(0.35, 0.57, 0.82)),
        (Vec3::new(-116.0, 6.0, 76.0), Color::srgb(0.50, 0.57, 0.82)),
    ] {
        commands.spawn((
            SessionEntity,
            Name::new("Crossing waylight"),
            Transform::from_translation(at),
            PointLight {
                color: tint,
                range: 29.0,
                intensity: 62_000.0,
                ..default()
            },
        ));
    }
}

fn auditor_door_position(journal: &QuestJournal) -> Vec3 {
    if journal.has_occurred(QuestAction::AuditorAtInn) {
        DOOR_CENTER + Vec3::X * DOOR_SIZE.x
    } else {
        DOOR_CENTER
    }
}

fn sync_auditor_door(
    journal: Res<QuestJournal>,
    mut doors: Query<&mut Transform, With<AuditorDoor>>,
) {
    if journal.is_changed()
        && let Ok(mut door) = doors.single_mut()
        && door.translation != auditor_door_position(&journal)
    {
        door.translation = auditor_door_position(&journal);
    }
}

fn spawn_inn_fixtures(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    journal: &QuestJournal,
) {
    let alloy = materials.add(Color::linear_rgb(0.19, 0.15, 0.12));
    let facing = materials.add(Color::linear_rgb(0.15, 0.22, 0.29));
    commands
        .spawn((
            SessionEntity,
            AuditorDoor,
            Name::new("Auditor room door"),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(DOOR_SIZE.x, DOOR_SIZE.y, DOOR_SIZE.z),
            Mesh3d(meshes.add(Cuboid::from_size(DOOR_SIZE))),
            MeshMaterial3d(alloy),
            Transform::from_translation(auditor_door_position(journal)),
        ))
        .with_children(|door| {
            let panel = meshes.add(Cuboid::new(0.96, 2.44, 0.06));
            for x in [-0.55, 0.55] {
                door.spawn((
                    Mesh3d(panel.clone()),
                    MeshMaterial3d(facing.clone()),
                    Transform::from_xyz(x, 0.0, -0.09),
                ));
            }
        });
    commands.spawn((
        SessionEntity,
        CheckpointBed(CROSSING_INN_BED),
        Name::new("Inn bed"),
        Transform::from_translation(INN_BED),
    ));
    crate::inn_cellar::spawn_surface_entrance(commands);
    commands.spawn((
        SessionEntity,
        InnAuditorStation,
        Name::new("Inn auditor station"),
        Transform::from_translation(INN_AUDITOR_POST)
            .with_rotation(crate::terrain::ground_heading(Vec3::NEG_Z)),
    ));
    commands.spawn((
        SessionEntity,
        Name::new("Inn lamp"),
        Transform::from_xyz(-109.0, 1.8, 504.0),
        PointLight {
            color: Color::srgb(1.0, 0.57, 0.28),
            range: 9.5,
            intensity: 28_000.0,
            ..default()
        },
    ));
}

fn spawn_ilo_camp_fixtures(commands: &mut Commands) {
    commands.spawn((
        SessionEntity,
        CheckpointBed(ILO_CAMP_BED),
        Name::new("Travelers' cot"),
        Transform::from_translation(ILO_CAMP_BED_POS),
    ));
    commands.spawn((
        SessionEntity,
        Name::new("Ilo's count book"),
        ReadableNotice {
            area: Area::NivalisBasin,
            label: "Read the count book",
            notice: NoticeId::IloCountBook,
        },
        Transform::from_translation(ILO_COUNT_BOOK_POS),
    ));
}

fn lift_gate(
    time: Res<Time<Fixed>>,
    journal: Res<QuestJournal>,
    mut gates: Query<(&mut CrossingGate, &mut Transform)>,
) {
    if let Ok((mut gate, mut pose)) = gates.single_mut()
        && !gate.open()
        && journal.has_occurred(QuestAction::DefeatedFiveCavernHushcaps)
    {
        gate.elapsed = (gate.elapsed + time.delta_secs()).min(GATE_TRAVEL_SECONDS);
        pose.translation.y = gate.height();
    }
}

/// Start Ilo's rounds once the waystone repair quest completes, and clear his
/// route if he dies so a corpse never moves.
fn sync_ilo_route(
    journal: Res<QuestJournal>,
    added_speakers: Query<(), Added<NpcId>>,
    new_deaths: Query<(), (With<NpcId>, Added<Dead>)>,
    speakers: Query<(
        Entity,
        &NpcId,
        Has<NpcRoute>,
        Has<GroundMovement>,
        Has<Dead>,
    )>,
    mut commands: Commands,
) {
    if !journal.is_changed() && added_speakers.is_empty() && new_deaths.is_empty() {
        return;
    }
    let lit = journal.is_complete(WAYSTONE_REPAIR);
    for (entity, &id, has_route, has_movement, dead) in &speakers {
        if id != NpcId::Ilo {
            continue;
        }
        if dead {
            if has_route {
                commands
                    .entity(entity)
                    .remove::<NpcRoute>()
                    .queue(|mut entity: EntityWorldMut| {
                        if let Some(mut movement) = entity.get_mut::<GroundMovement>() {
                            movement.destination = None;
                            movement.face_target = None;
                            movement.moving = false;
                        }
                    });
            }
        } else if lit && !has_route {
            if !has_movement {
                commands.entity(entity).insert(village::travel());
            }
            commands.entity(entity).insert(ilo_rounds());
        }
    }
}
