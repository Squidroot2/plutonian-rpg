pub(crate) use super::overlook::in_valley;
use super::{caravan, village};
#[cfg(test)]
pub(crate) use caravan::COURTYARD_AUDITOR_POST;
#[cfg(test)]
pub(crate) use caravan::PET_CROWN_LEAN_RAD;
#[cfg(test)]
pub(crate) use caravan::tovan_merchant;
#[allow(
    unused_imports,
    reason = "Arrival variants are named by live-record tests and transfers in #537"
)]
pub(crate) use caravan::{
    Arrival, Caravan, CaravanBody, SavedCaravan, WagonUnit, apply_saved_pose, settled_components,
};
pub(crate) use caravan::{
    OVERLOOK_LOCATION_ID, TameVellik, VELLIK_COLLIDER_SIZE, VELLIK_LEGS, WAGON_WHEEL_PREFIX,
    sync_crossing_discoveries,
};
#[cfg(test)]
pub(crate) use caravan::{
    accept_infestation, ask_about_infestation, handover_cellar_key, register_topics,
    report_infestation,
};

use crate::{
    GameState,
    dialogue::DialogueRegistry,
    loading::{GameAssets, PendingScene, scene_ready, spawn_static_scenes},
    quest::{QuestAction, QuestJournal},
    save::{CROSSING_INN_BED, CheckpointBed},
    world::{SessionEntity, SpawnAreaContent},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

pub(crate) const FLATS_FAR_WALL_Z: f32 = 532.0;
pub(crate) const WEST_RECOVERY_X: f32 = -135.0;
pub(crate) const GATE_CENTER: Vec3 = Vec3::new(-30.0, 2.30, 27.2);
pub(crate) const GATE_SIZE: Vec3 = Vec3::new(10.05, 8.7, 1.1);
pub(crate) const FLATS_MODEL: &str = "models/listening_flats.glb";
pub(crate) const GATE_MODEL: &str = "models/nivalis_gate.glb";
pub(crate) const VELLIK_MODEL: &str = "models/vellik.glb";
pub(crate) const WAGON_MODEL: &str = "models/crossing_wagon.glb";
pub(crate) const GATE_ENTITY_NAME: &str = "Perimeter solid Gate leaf";

pub(crate) const INNKEEPER_POST: Vec3 = Vec3::new(-105.0, -1.46, 507.0);
pub(crate) const INN_BED: Vec3 = Vec3::new(-117.5, -0.87, 514.0);
pub(crate) const INN_AUDITOR_POST: Vec3 = Vec3::new(-109.0, -1.46, 514.0);
/// Sealed cellar hatch floor center and interaction anchor inside the east storeroom.
pub(crate) const INN_CELLAR_HATCH: Vec3 = Vec3::new(-92.5, -1.46, 512.2);
/// Safe return landing north of the sealed cellar hatch, facing north (`yaw = 0.0`) into the storeroom.
/// Probes targeting this landing must start below the `Y = 2.54` storeroom ceiling (for example `+ 2.6 m`).
pub(crate) const INN_CELLAR_HATCH_RETURN: Vec3 = Vec3::new(-92.5, -1.46, 509.8);

// Matches the center opening in scripts/blender/crossing.py. The leaf
// shifts into the partition in one step, taking its collision with it.
const DOOR_SIZE: Vec3 = Vec3::new(2.4, 2.9, 0.16);
const DOOR_CENTER: Vec3 = Vec3::new(-109.0, -0.01, 510.0);

#[derive(Component)]
struct AuditorDoor;

#[derive(Component)]
pub(crate) struct InnAuditorStation;

const GATE_LIFT_M: f32 = 8.7;
const GATE_TRAVEL_SECONDS: f32 = 3.0;

pub(crate) struct CrossingAssets {
    terrain: (Handle<Gltf>, Handle<Gltf>),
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
pub(crate) struct CrossingGate {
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
    pub(crate) fn restore(&mut self, elapsed: f32, transform: &mut Transform) {
        self.elapsed = elapsed.clamp(0.0, GATE_TRAVEL_SECONDS);
        transform.translation.y = self.height();
    }

    pub(crate) fn open(&self) -> bool {
        self.elapsed >= GATE_TRAVEL_SECONDS
    }

    fn height(&self) -> f32 {
        let t = self.elapsed / GATE_TRAVEL_SECONDS;
        GATE_CENTER.y + GATE_LIFT_M * t * t * (3.0 - 2.0 * t)
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CaravanArrivalSystems;

pub(crate) struct CrossingPlugin;

impl Plugin for CrossingPlugin {
    fn build(&self, app: &mut App) {
        caravan::register_topics(&mut app.world_mut().resource_mut::<DialogueRegistry>());

        app.add_systems(
            Update,
            (
                caravan::resolve_innkeeper_corpse_loot
                    .run_if(in_state(GameState::Playing))
                    .after(crate::combat::CombatSystems::Resolve)
                    .before(crate::save::BedSaveSet),
                caravan::withdraw_issued_cellar_key
                    .run_if(in_state(GameState::Playing))
                    .after(crate::interaction::InteractionSystems),
                caravan::record_inn_defeats
                    .run_if(in_state(GameState::Playing))
                    .after(crate::combat::CombatSystems::Resolve)
                    .before(crate::experience::ExperienceUpdates),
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
        app.add_observer(spawn_crossing)
            .add_observer(caravan::spawn_stationed_speakers)
            .add_systems(
                crate::world::GroundArea,
                caravan::stage_caravan
                    .run_if(|scope: Res<crate::world::GroundingArea>| scope.rebuild_surface),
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
            .add_systems(FixedUpdate, village::movement_systems())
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
    if event.area != crate::world::Area::Surface {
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
            range: 12.0,
            intensity: 28_000.0,
            ..default()
        },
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
