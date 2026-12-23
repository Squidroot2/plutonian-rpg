use crate::{
    GameState,
    combat::Dead,
    content::{ContentId, Skills},
    dialogue::{Dialogue, DialogueCatalog, DialogueRegistry, NoticeId},
    interaction::{HATCH_INTERACTION_OFFSET, SkillInspect},
    loading::{GameAssets, spawn_static_scenes},
    player::Player,
    quest::{QuestAction, QuestJournal},
    skills::HasSkill,
    world::{
        Area, AreaInstance, AreaMember, SessionEntity, SpawnAreaContent,
        transfer::{Arrival, Transfer},
    },
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};

pub(crate) const HATCH: Vec3 = Vec3::new(-3.0, 0.0, 1.0);
pub(crate) const ORIGIN: Vec3 = Vec3::new(0.0, -10.0, -8.0);
pub(crate) const GATE_LOCAL: Vec3 = Vec3::new(0.0, 1.85, -17.4);
pub(crate) const SWITCH_LOCAL: Vec3 = Vec3::new(9.9, 0.0, -10.75);
pub(crate) const LOG_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -27.3);
const EXIT_LOCAL: Vec3 = Vec3::new(-1.25, 0.0, -1.15);
const GATE_OPEN_SECONDS: f32 = 0.6;
const HATCH_GROUND_PROBE_HEIGHT: f32 = 3.0;
const HATCH_GROUND_PROBE_RANGE: f32 = 6.0;
const RELAY_LANDING_OFFSET: Vec3 = Vec3::new(0.0, 2.6, -2.65);
const SURFACE_LANDING_OFFSET: Vec3 = Vec3::new(0.0, 3.0, 2.1);
pub(crate) const LANDING_CAMERA_PITCH: f32 = 0.22;
const GATE_LIFT: f32 = 3.9;

// Match the Old Relay notice IDs in data/dialogue/catalog.dialogue.ron.
pub(crate) const HATCH_MARKINGS: NoticeId = NoticeId("old_relay.hatch_markings");
pub(crate) const SEALED_HATCH: NoticeId = NoticeId("old_relay.sealed_hatch");
pub(crate) const ARCHIVE_GATE_OPEN: NoticeId = NoticeId("old_relay.archive_gate_open");
pub(crate) const HATCH_OBSTRUCTED: NoticeId = NoticeId("old_relay.hatch_obstructed");
pub(crate) const ARCHIVE_LOG: NoticeId = NoticeId("old_relay.survey_log");
pub(crate) const RELAY_NOTICES: &[NoticeId] = &[
    HATCH_MARKINGS,
    SEALED_HATCH,
    ARCHIVE_GATE_OPEN,
    HATCH_OBSTRUCTED,
    ARCHIVE_LOG,
];

/// The optional inspection on the sealed hatch: a qualified explorer can
/// read the survey markings cut into its rim before using the hatch
/// itself. The clue names no reward and records no quest progress, and
/// the hatch's own inspect/enter route stays available afterwards.
pub(crate) const HATCH_INSPECT: SkillInspect = SkillInspect {
    area: Area::Surface,
    height: HATCH_INTERACTION_OFFSET,
    label: "Inspect hatch markings",
    requires: HasSkill {
        id: ContentId::new("gatherer"),
        minimum_rank: 1,
    },
    notice: HATCH_MARKINGS,
};

/// Check every code-authored skill inspection against the Orbit catalog.
pub(crate) fn validate_skill_inspects(catalog: &Skills) -> Result<(), String> {
    HATCH_INSPECT.validate(catalog)
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DungeonTarget {
    Hatch,
    Exit,
    Switch,
    SurveyLog,
    WormNestEntrance,
    WormNestExit,
    InnCellarEntrance,
    InnCellarExit,
}
impl DungeonTarget {
    pub(crate) fn area(self) -> Area {
        match self {
            Self::Hatch | Self::WormNestEntrance | Self::InnCellarEntrance => Area::Surface,
            Self::Exit | Self::Switch | Self::SurveyLog => Area::OldRelay,
            Self::WormNestExit => Area::WormNest,
            Self::InnCellarExit => Area::InnCellar,
        }
    }
}

#[derive(Event)]
pub(crate) struct UseDungeonTarget(pub Entity);

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
enum GateState {
    #[default]
    Closed,
    Opening(f32),
    Open,
}

impl GateState {
    fn height(self) -> f32 {
        let t = match self {
            Self::Closed => 0.0,
            Self::Opening(elapsed) => elapsed / GATE_OPEN_SECONDS,
            Self::Open => 1.0,
        };
        ORIGIN.y + GATE_LOCAL.y + GATE_LIFT * t * t * (3.0 - 2.0 * t)
    }
}

#[derive(
    Resource,
    Clone,
    Copy,
    Default,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct DungeonProgress {
    gate: GateState,
}

impl DungeonProgress {
    pub(crate) fn is_valid(&self) -> bool {
        match self.gate {
            GateState::Opening(elapsed) => (0.0..GATE_OPEN_SECONDS).contains(&elapsed),
            _ => true,
        }
    }

    pub(crate) fn gate_open(&self) -> bool {
        self.gate == GateState::Open
    }

    fn activate_switch(&mut self) {
        if self.gate == GateState::Closed {
            self.gate = GateState::Opening(0.0);
        }
    }

    fn read_log(&self) -> Option<NoticeId> {
        self.gate_open().then_some(ARCHIVE_LOG)
    }
}

#[derive(Component)]
pub(crate) struct ArchiveGate;

pub(crate) struct DungeonPlugin;
impl Plugin for DungeonPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DialogueRegistry>()
            .world_mut()
            .resource_mut::<DialogueRegistry>()
            .require_notices(RELAY_NOTICES);
        app.init_resource::<DungeonProgress>()
            .add_observer(spawn_relay)
            .add_observer(use_target)
            .add_systems(crate::world::GroundArea, ground_surface_targets)
            .add_systems(
                FixedUpdate,
                raise_gate
                    .before(crate::player::movement)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn spawn_relay(
    event: On<SpawnAreaContent>,
    progress: Res<DungeonProgress>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area == Area::Surface && assets.relay.is_some() {
        spawn_relay_fixtures(
            &mut commands,
            &mut meshes,
            &mut materials,
            progress.gate,
            event.area,
        );
    }
    if event.area != Area::OldRelay {
        return;
    }
    let Some(relay) = &assets.relay else {
        return;
    };
    spawn_static_scenes(
        &mut commands,
        &models,
        relay,
        ("Old Relay visuals", "Old Relay collision"),
        ORIGIN,
    );
    spawn_relay_fixtures(
        &mut commands,
        &mut meshes,
        &mut materials,
        progress.gate,
        event.area,
    );
    spawn_relay_lights(&mut commands);
}

fn spawn_relay_fixtures(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    gate: GateState,
    requested: Area,
) {
    let alloy = materials.add(StandardMaterial {
        base_color: Color::srgb(0.14, 0.23, 0.28),
        metallic: 0.65,
        perceptual_roughness: 0.38,
        ..default()
    });
    let cyan = materials.add(StandardMaterial {
        base_color: Color::srgb(0.17, 0.74, 0.86),
        emissive: LinearRgba::rgb(0.13, 1.2, 1.65),
        ..default()
    });
    let amber = materials.add(StandardMaterial {
        base_color: Color::srgb(0.99, 0.49, 0.19),
        emissive: LinearRgba::rgb(1.6, 0.48, 0.10),
        ..default()
    });

    for (target, name, anchor) in [
        (DungeonTarget::Hatch, "Old Relay hatch", HATCH),
        (
            DungeonTarget::Exit,
            "Nivalis return hatch",
            ORIGIN + EXIT_LOCAL,
        ),
    ] {
        let area = if target == DungeonTarget::Hatch {
            Area::Surface
        } else {
            Area::OldRelay
        };
        if area != requested {
            continue;
        }
        let mut fixture = commands.spawn((
            SessionEntity,
            target,
            Name::new(name),
            Transform::from_translation(anchor),
            Visibility::default(),
        ));
        if target == DungeonTarget::Hatch {
            fixture.insert(HATCH_INSPECT);
        }
        fixture.with_children(|hatch| {
            let lid = meshes.add(Cylinder::new(1.02, 0.14));
            hatch.spawn((
                Mesh3d(lid),
                MeshMaterial3d(alloy.clone()),
                Transform::from_xyz(0.0, 0.07, 0.0),
            ));
            hatch.spawn((
                Mesh3d(meshes.add(Torus::new(0.82, 0.9))),
                MeshMaterial3d(cyan.clone()),
                Transform::from_xyz(0.0, 0.14, 0.0),
            ));
            hatch.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.22, 0.12, 0.78))),
                MeshMaterial3d(alloy.clone()),
                Transform::from_xyz(0.0, 0.15, 0.0),
            ));
        });
    }

    if requested == Area::Surface {
        return;
    }
    let gate_size = Vec3::new(3.77, 3.7, 0.33);
    commands
        .spawn((
            SessionEntity,
            ArchiveGate,
            Name::new("Archive gate"),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(gate_size.x, gate_size.y, gate_size.z),
            Mesh3d(meshes.add(Cuboid::from_size(gate_size))),
            MeshMaterial3d(alloy.clone()),
            Transform::from_translation((ORIGIN + GATE_LOCAL).with_y(gate.height())),
        ))
        .with_children(|gate| {
            let inset = meshes.add(Cuboid::new(0.10, 2.75, 0.06));
            for x in [-1.25, -0.63, 0.0, 0.63, 1.25] {
                gate.spawn((
                    Mesh3d(inset.clone()),
                    MeshMaterial3d(cyan.clone()),
                    Transform::from_xyz(x, 0.0, 0.18),
                ));
            }
        });

    commands.spawn((
        SessionEntity,
        DungeonTarget::Switch,
        Name::new("Maintenance switch"),
        Mesh3d(meshes.add(Cuboid::new(0.29, 0.23, 0.28))),
        MeshMaterial3d(amber),
        Transform::from_translation(ORIGIN + SWITCH_LOCAL + Vec3::Y * 0.98),
    ));
    commands.spawn((
        SessionEntity,
        DungeonTarget::SurveyLog,
        Name::new("Survey log"),
        Mesh3d(meshes.add(Cuboid::new(0.74, 0.10, 0.46))),
        MeshMaterial3d(cyan),
        Transform::from_translation(ORIGIN + LOG_LOCAL + Vec3::Y * 1.14)
            .with_rotation(Quat::from_rotation_x(0.16)),
    ));
}

fn spawn_relay_lights(commands: &mut Commands) {
    let cyan = Color::srgb(0.24, 0.88, 1.0);
    let warm = Color::srgb(1.0, 0.56, 0.24);
    for (offset, tint, intensity, range) in [
        (Vec3::new(0.0, 3.35, -3.0), cyan, 30_000.0, 8.5),
        (Vec3::new(-3.9, 3.5, -9.0), cyan, 52_000.0, 10.5),
        (Vec3::new(4.3, 3.3, -11.0), warm, 38_000.0, 9.0),
        (Vec3::new(9.4, 3.3, -10.5), warm, 52_000.0, 8.5),
        (Vec3::new(0.0, 3.6, -18.0), cyan, 26_000.0, 7.5),
        (Vec3::new(2.2, 3.4, -23.0), cyan, 46_000.0, 9.5),
        (Vec3::new(-2.5, 3.5, -26.5), cyan, 52_000.0, 9.0),
    ] {
        commands.spawn((
            SessionEntity,
            PointLight {
                color: tint,
                intensity,
                range,
                radius: 0.45,
                ..default()
            },
            Transform::from_translation(ORIGIN + offset),
        ));
    }
}

fn ground_surface_targets(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    mut targets: Query<(&crate::world::AreaMember, &DungeonTarget, &mut Transform)>,
) {
    let filter =
        SpatialQueryFilter::from_excluded_entities(scope.exclude_other_colliders(colliders.iter()));
    for (owner, &target, mut transform) in &mut targets {
        if !scope.owns(owner) {
            continue;
        }
        if !matches!(
            target,
            DungeonTarget::Hatch
                | DungeonTarget::WormNestEntrance
                | DungeonTarget::InnCellarEntrance
        ) {
            continue;
        }
        let origin = transform.translation + Vec3::Y * HATCH_GROUND_PROBE_HEIGHT;
        if let Some(hit) =
            spatial.cast_ray(origin, Dir3::NEG_Y, HATCH_GROUND_PROBE_RANGE, true, &filter)
        {
            transform.translation.y = origin.y - hit.distance;
        }
    }
}

fn use_target(
    event: On<UseDungeonTarget>,
    state: Res<State<GameState>>,
    mut quest: ResMut<QuestJournal>,
    mut progress: ResMut<DungeonProgress>,
    mut dialogue: ResMut<Dialogue>,
    catalog: Res<DialogueCatalog>,
    player: Query<(&Player, &crate::inventory::Inventory), Without<Dead>>,
    targets: Query<(&DungeonTarget, &AreaMember)>,
    areas: Query<&AreaInstance>,
    mut transfer: ResMut<Transfer>,
) {
    if *state.get() != GameState::Playing || transfer.busy() {
        return;
    }
    let (Ok((player, inventory)), Ok((&target, owner))) = (player.single(), targets.get(event.0))
    else {
        return;
    };
    if player.area != target.area()
        || !areas
            .get(owner.0)
            .is_ok_and(|area| area.area == player.area && area.ready())
    {
        return;
    }
    let (area, probe, yaw, notice) = match target {
        DungeonTarget::Hatch if !quest.beacon_powered() => {
            quest.record(QuestAction::InspectedSealedHatch);
            dialogue.show_notice(&catalog, SEALED_HATCH);
            return;
        }
        DungeonTarget::Hatch => (
            Area::OldRelay,
            ORIGIN + RELAY_LANDING_OFFSET,
            0.0,
            HATCH_OBSTRUCTED,
        ),
        DungeonTarget::Exit => (
            Area::Surface,
            HATCH + SURFACE_LANDING_OFFSET,
            std::f32::consts::PI,
            HATCH_OBSTRUCTED,
        ),
        DungeonTarget::WormNestEntrance => (
            Area::WormNest,
            crate::worm_nest::interior_landing_probe(),
            0.0,
            crate::worm_nest::BURROW_OBSTRUCTED,
        ),
        DungeonTarget::WormNestExit => (
            Area::Surface,
            crate::worm_nest::surface_return_probe(),
            -std::f32::consts::FRAC_PI_2,
            crate::worm_nest::BURROW_OBSTRUCTED,
        ),
        // The hatch gate is key possession alone: either issuance path
        // (keeper handover or corpse loot) leaves the single key in the
        // bag, and no quest state is consulted, so the hatch opens even
        // when the cellar job was never accepted or has failed.
        DungeonTarget::InnCellarEntrance
            if inventory.count(crate::content::ItemKind::CellarKey) == 0 =>
        {
            dialogue.show_notice(&catalog, crate::inn_cellar::LOCKED_HATCH);
            return;
        }
        DungeonTarget::InnCellarEntrance => (
            Area::InnCellar,
            crate::inn_cellar::interior_landing_probe(),
            0.0,
            crate::inn_cellar::HATCH_OBSTRUCTED,
        ),
        DungeonTarget::InnCellarExit => (
            Area::Surface,
            crate::inn_cellar::surface_return_probe(),
            0.0,
            crate::inn_cellar::HATCH_OBSTRUCTED,
        ),
        DungeonTarget::Switch => {
            if progress.gate_open() {
                dialogue.show_notice(&catalog, ARCHIVE_GATE_OPEN);
            } else {
                progress.activate_switch();
            }
            return;
        }
        DungeonTarget::SurveyLog => {
            if let Some(notice) = progress.read_log() {
                dialogue.show_notice(&catalog, notice);
                quest.record(QuestAction::ReadSurveyLog);
            }
            return;
        }
    };
    transfer.request(Arrival {
        area,
        probe,
        yaw: Some(yaw),
        notice,
        portal: Some(target),
    });
}

fn raise_gate(
    time: Res<Time<Fixed>>,
    mut progress: ResMut<DungeonProgress>,
    mut gate: Query<&mut Transform, With<ArchiveGate>>,
    mut quest: ResMut<QuestJournal>,
) {
    let GateState::Opening(elapsed) = progress.gate else {
        return;
    };
    let Ok(mut transform) = gate.single_mut() else {
        return;
    };
    let elapsed = (elapsed + time.delta_secs()).min(GATE_OPEN_SECONDS);
    progress.gate = if elapsed >= GATE_OPEN_SECONDS {
        quest.record(QuestAction::OpenedArchiveGate);
        GateState::Open
    } else {
        GateState::Opening(elapsed)
    };
    transform.translation.y = progress.gate.height();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    #[test]
    fn gate_latches_and_the_discovery_can_be_reread() {
        let mut world = World::new();
        world.init_resource::<Time<Fixed>>();
        world.init_resource::<DungeonProgress>();
        world.insert_resource(crate::quest::test_journal());
        let closed = ORIGIN + GATE_LOCAL;
        let gate = world
            .spawn((ArchiveGate, Transform::from_translation(closed)))
            .id();
        let mut progress = world.resource_mut::<DungeonProgress>();
        assert!(progress.read_log().is_none());
        progress.activate_switch();

        for _ in 0..2 {
            world
                .resource_mut::<Time<Fixed>>()
                .advance_by(Duration::from_millis(300));
            world
                .run_system_once(raise_gate)
                .expect("gate test must advance the fixed gate system");
            world.resource_mut::<DungeonProgress>().activate_switch();
        }
        let opened = world
            .get::<Transform>(gate)
            .expect("the gate fixture must have a transform")
            .translation;
        assert!((opened.y - closed.y - GATE_LIFT).abs() < 0.001);
        let progress = world.resource::<DungeonProgress>();
        assert!(progress.gate_open());
        assert_eq!(progress.read_log(), Some(ARCHIVE_LOG));
        assert_eq!(progress.read_log(), Some(ARCHIVE_LOG));
    }
}
