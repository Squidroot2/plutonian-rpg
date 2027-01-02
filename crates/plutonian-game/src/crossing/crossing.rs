pub(crate) use super::overlook::in_valley_local;
use super::{caravan, village};
#[allow(
    unused_imports,
    reason = "Arrival variants are named by live-record tests and transfers in #537"
)]
pub(crate) use caravan::Arrival;
pub(crate) use caravan::OVERLOOK_LOCATION_ID;
#[cfg(any(test, feature = "test-support"))]
pub use caravan::PET_CROWN_LEAN_RAD;
pub use caravan::TameVellik;
pub use caravan::spawn_stationed_speaker;
pub use caravan::{Caravan, WagonUnit};
pub(crate) use caravan::{CaravanBody, SavedCaravan, apply_saved_pose, settled_components};
#[cfg(test)]
pub(crate) use caravan::{spawn_npc_placements, tovan_merchant};
pub use plutonian_asset_contracts::crossing::{
    FLATS_COLLISION_MODEL, FLATS_MODEL, GATE_ENTITY_NAME, GATE_MODEL, GATE_SIZE,
    VELLIK_COLLIDER_SIZE, VELLIK_LEGS, VELLIK_MODEL, WAGON_MODEL, WAGON_WHEEL_PREFIX,
};

use crate::{
    GameState,
    content::{Areas, WorldRules, world_point},
    loading::{GameAssets, PendingScene, scene_ready, spawn_static_scenes},
    quest::QuestJournal,
    world::{AreaId, SessionEntity, SpawnAreaContent},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

/// Nivalis-Basin-local closed gate center, beyond the back wall of the deep Sawjaw roost.
const GATE_CENTER_LOCAL: Vec3 = Vec3::new(-30.0, 2.30, 27.2);

const INN_AUDITOR_POST_LOCAL: Vec3 = Vec3::new(-109.0, -1.46, 514.0);
/// The auditor's standing post in Nivalis on the meeting day, facing Nemi
/// at conversational distance (feet origin, grounded by probe).
pub(super) const COURTYARD_AUDITOR_POST_LOCAL: Vec3 = Vec3::new(3.86, 0.0, 0.58);
/// Staging point outside the playable surface that holds a saveable actor
/// until it is placed; resolved with the Basin so it stays offstage
/// relative to the shifted terrain.
const OFFSTAGE_LOCAL: Vec3 = Vec3::new(-145.0, 0.0, 70.0);
// Matches the center opening in scripts/blender/crossing.py. The leaf
// shifts into the partition in one step, taking its collision with it.
const DOOR_SIZE: Vec3 = Vec3::new(2.4, 2.9, 0.16);
const DOOR_CENTER_LOCAL: Vec3 = Vec3::new(-109.0, -0.01, 510.0);

/// Resolve a Nivalis-Basin-local Crossing site to world space.
pub(super) fn basin_point(areas: &Areas, local: Vec3) -> Vec3 {
    world_point(areas, AreaId::NivalisBasin, local)
}

/// World-space center of the closed Crossing gate.
pub fn gate_center(areas: &Areas) -> Vec3 {
    basin_point(areas, GATE_CENTER_LOCAL)
}

/// World-space post where the auditor stands at the inn. The
/// `InnAuditorStation` entity is spawned at this same post.
pub fn inn_auditor_post(areas: &Areas) -> Vec3 {
    basin_point(areas, INN_AUDITOR_POST_LOCAL)
}

/// World-space post where the auditor stands in the courtyard on the
/// meeting day.
pub fn courtyard_auditor_post(areas: &Areas) -> Vec3 {
    basin_point(areas, COURTYARD_AUDITOR_POST_LOCAL)
}

/// World-space staging point outside the playable surface.
pub fn offstage_post(areas: &Areas) -> Vec3 {
    basin_point(areas, OFFSTAGE_LOCAL)
}

/// The inn cellar hatch anchor in world space, resolved live from the
/// `inn_cellar_entrance` mouth in Nivalis Basin.
pub fn inn_cellar_hatch_anchor(areas: &Areas) -> Vec3 {
    areas
        .transition_ends_in(AreaId::NivalisBasin)
        .find(|(end, _)| end.portal.as_str() == "inn_cellar_entrance")
        .map(|(_, anchor)| Vec3::from_array(anchor))
        .unwrap_or_else(|| panic!("the Basin must have an inn_cellar_entrance mouth"))
}

/// The downward probe origin for the return from the inn cellar to
/// Nivalis Basin, resolved live from the cellar exit route. The probe
/// starts above the storeroom floor; it is not itself a floor position.
pub fn inn_cellar_return_probe(areas: &Areas) -> Vec3 {
    areas
        .transition_from(AreaId::InnCellar, "inn_cellar_exit")
        .map(|route| Vec3::from_array(route.landing_world))
        .unwrap_or_else(|| panic!("the inn cellar exit must resolve a return route"))
}

/// The auditor-room door, holding the world position it was built closed at.
#[derive(Component)]
pub(crate) struct AuditorDoor {
    closed: Vec3,
}

impl AuditorDoor {
    pub(crate) fn new(areas: &Areas) -> Self {
        Self {
            closed: basin_point(areas, DOOR_CENTER_LOCAL),
        }
    }

    pub(crate) fn closed_position(&self) -> Vec3 {
        self.closed
    }

    /// The shifted position the door takes while it stands open.
    pub(crate) fn open_position(&self) -> Vec3 {
        self.closed + Vec3::X * DOOR_SIZE.x
    }
}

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
            terrain: (server.load(FLATS_MODEL), server.load(FLATS_COLLISION_MODEL)),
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
    closed_y: f32,
    elapsed: f32,
}

impl CrossingGate {
    pub(crate) fn new(closed_y: f32, elapsed: f32) -> Self {
        Self {
            closed_y,
            elapsed: elapsed.clamp(0.0, GATE_TRAVEL_SECONDS),
        }
    }

    pub fn elapsed(&self) -> f32 {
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
        self.closed_y + GATE_LIFT_M * t * t * (3.0 - 2.0 * t)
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
                caravan::resolve_holder_corpse_loot
                    .run_if(in_state(GameState::Playing))
                    .in_set(crate::combat::CombatSystems::React)
                    .before(crate::save::BedSaveSet),
                caravan::withdraw_issued_unique_items
                    .run_if(in_state(GameState::Playing))
                    .after(crate::interaction::InteractionSystems),
            ),
        );
        super::overlook::register(app);
        super::waystones::register(app);
        app.add_observer(spawn_crossing)
            .add_observer(caravan::spawn_auditor)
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
    areas: Res<Areas>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != crate::world::AreaId::NivalisBasin {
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
        basin_point(&areas, Vec3::ZERO),
    );

    spawn_inn_fixtures(&mut commands, &areas, &mut meshes, &mut materials);

    let model = models
        .get(&crossing.gate)
        .expect("the validated gate model is loaded");
    let closed = gate_center(&areas);
    let elapsed = live.crossing_gate_elapsed().unwrap_or_else(|| {
        if journal.defeat_satisfied(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        ) {
            GATE_TRAVEL_SECONDS
        } else {
            0.0
        }
    });
    let gate = CrossingGate::new(closed.y, elapsed);
    commands
        .spawn((
            SessionEntity,
            Name::new(GATE_ENTITY_NAME),
            Transform::from_translation(closed.with_y(gate.height())),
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
}

/// Crossing's own world-rule reconciler for the auditor-room door.
///
/// Runs in the caravan arrival chain after `place_auditor`, the system
/// that records `AuditorAtInn`, so the door reaches its desired position
/// on the same fixed tick the fact lands. With no door assignment in the
/// catalog the desired state is the neutral closed position spawns use.
pub(crate) fn sync_auditor_door(
    journal: Res<QuestJournal>,
    rules: Option<Res<WorldRules>>,
    added_doors: Query<(), Added<AuditorDoor>>,
    mut doors: Query<(&AuditorDoor, &mut Transform)>,
) {
    let Some(rules) = rules else {
        return;
    };
    if !journal.is_changed() && !rules.is_changed() && added_doors.is_empty() {
        return;
    }
    let open = rules
        .auditor_door_rule()
        .is_some_and(|rule| crate::quest::predicate::holds(rule.when(), &journal));
    for (door, mut pose) in &mut doors {
        let desired = if open {
            door.open_position()
        } else {
            door.closed_position()
        };
        if pose.translation != desired {
            pose.translation = desired;
        }
    }
}

fn spawn_inn_fixtures(
    commands: &mut Commands,
    areas: &Areas,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let alloy = materials.add(Color::linear_rgb(0.19, 0.15, 0.12));
    let facing = materials.add(Color::linear_rgb(0.15, 0.22, 0.29));
    let auditor_door = AuditorDoor::new(areas);
    let closed = auditor_door.closed_position();
    commands
        .spawn((
            SessionEntity,
            auditor_door,
            Name::new("Auditor room door"),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(DOOR_SIZE.x, DOOR_SIZE.y, DOOR_SIZE.z),
            Mesh3d(meshes.add(Cuboid::from_size(DOOR_SIZE))),
            MeshMaterial3d(alloy),
            Transform::from_translation(closed),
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
        InnAuditorStation,
        Name::new("Inn auditor station"),
        Transform::from_translation(inn_auditor_post(areas))
            .with_rotation(crate::terrain::ground_heading(Vec3::NEG_Z)),
    ));
}

fn lift_gate(
    time: Res<Time<Fixed>>,
    journal: Res<QuestJournal>,
    mut gates: Query<(&mut CrossingGate, &mut Transform)>,
) {
    if let Ok((mut gate, mut pose)) = gates.single_mut()
        && !gate.open()
        && journal.defeat_satisfied(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
    {
        gate.elapsed = (gate.elapsed + time.delta_secs()).min(GATE_TRAVEL_SECONDS);
        pose.translation.y = gate.height();
    }
}
