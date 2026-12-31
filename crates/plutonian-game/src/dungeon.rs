use crate::{
    GameState,
    combat::Dead,
    content::{
        Areas, ContentId, ItemKind, MouthGate, MouthGateKind, MouthObstruction, MouthVisual,
        RELAY_ENTRANCE, ResolvedTransition,
    },
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    interaction::{HATCH_INTERACTION_OFFSET, SkillInspect},
    inventory::Inventory,
    loading::GameAssets,
    player::Player,
    quest::{QuestAction, QuestJournal},
    world::{
        AreaId, AreaInstance, AreaMember, SessionEntity, SpawnAreaContent, WorldLayout,
        transfer::{Arrival, Transfer},
    },
};
use avian3d::prelude::*;
use bevy::prelude::*;
use plutonian_content::HATCH_INSPECT_REQUIREMENT;

pub const HATCH: Vec3 = Vec3::new(-3.0, 0.0, 1.0);
pub const UPPER_FLOOR_Y_LOCAL: f32 = 0.0;
pub const LOWER_FLOOR_Y_LOCAL: f32 = -3.4;
pub const GATE_LOCAL: Vec3 = Vec3::new(0.0, 0.05, -37.0);
pub const SERVICE_GATE_LOCAL: Vec3 = Vec3::new(14.5, 0.05, -30.2);
pub(crate) const SWITCH_LOCAL: Vec3 = Vec3::new(28.9, -1.8, -30.0);
pub(crate) const LOG_LOCAL: Vec3 = Vec3::new(0.0, -1.2, -60.0);
const GATE_OPEN_SECONDS: f32 = 0.6;
const HATCH_GROUND_PROBE_HEIGHT: f32 = 3.0;
const HATCH_GROUND_PROBE_RANGE: f32 = 6.0;
pub const RELAY_LANDING_OFFSET: Vec3 = Vec3::new(0.0, 2.6, -2.65);
pub const LANDING_CAMERA_PITCH: f32 = 0.22;
const GATE_LIFT: f32 = 3.9;

const RELAY_NOTES: [(&str, &str, NoticeId, Vec3); 4] = [
    (
        "Airlock duty slate",
        "Read the airlock duty slate",
        NoticeId::OldRelayAirlockSlate,
        Vec3::new(-3.1, 0.95, -6.4),
    ),
    (
        "Crew watch ledger",
        "Read the crew watch ledger",
        NoticeId::OldRelayWatchLedger,
        Vec3::new(-16.1, -0.85, -23.3),
    ),
    (
        "Substation maintenance log",
        "Read the maintenance log",
        NoticeId::OldRelayMaintenanceLog,
        Vec3::new(20.2, -0.85, -33.8),
    ),
    (
        "Archive calibration note",
        "Read the calibration note",
        NoticeId::OldRelayCalibrationNote,
        Vec3::new(-10.4, -0.85, -59.0),
    ),
];

/// The optional inspection on the sealed hatch: a qualified explorer can
/// read the survey markings cut into its rim before using the hatch
/// itself. The clue names no reward and records no quest progress, and
/// the hatch's own inspect/enter route stays available afterwards.
pub const HATCH_INSPECT: SkillInspect = SkillInspect {
    area: AreaId::NivalisBasin,
    height: HATCH_INTERACTION_OFFSET,
    label: HATCH_INSPECT_REQUIREMENT.label,
    requires: HATCH_INSPECT_REQUIREMENT.requires,
    notice: NoticeId::OldRelayHatchMarkings,
};

/// Map an authored obstruction selector exhaustively to its dialogue notice.
pub const fn obstruction_notice(obstruction: MouthObstruction) -> NoticeId {
    match obstruction {
        MouthObstruction::Passage => NoticeId::PassageObstructed,
        MouthObstruction::OldRelayHatch => NoticeId::OldRelayHatchObstructed,
        MouthObstruction::WormNestBurrow => NoticeId::WormNestBurrowObstructed,
        MouthObstruction::InnCellarHatch => NoticeId::InnCellarHatchObstructed,
        MouthObstruction::ClaraPass => NoticeId::ClaraPassObstructed,
        MouthObstruction::TrapperPass => NoticeId::TrapperPassObstructed,
    }
}

/// Interior fixtures of the Old Relay. Ways between Areas are
/// [`PortalMouth`]s instead.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonTarget {
    Switch,
    SurveyLog,
}

/// A transition mouth spawned from the Area catalog: `key` names its
/// transition end within the owning Area, `notice` is shown when the
/// landing is obstructed, `label` is the prompt the player reads, and
/// `gate` restricts who may pass.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct PortalMouth {
    pub key: ContentId,
    pub notice: NoticeId,
    pub label: String,
    pub gate: Option<MouthGate>,
}

impl PortalMouth {
    /// The gate currently refusing passage, if any. The prompt and the use
    /// both ask afresh, so neither acts on a stale answer.
    pub fn blocking_gate(
        &self,
        journal: &QuestJournal,
        backpack: &Inventory,
    ) -> Option<&MouthGate> {
        self.gate.as_ref().filter(|gate| {
            !match gate.kind {
                MouthGateKind::BeaconPowered => journal.beacon_powered(),
                // Possession alone, however the key was issued: no quest
                // state is consulted.
                MouthGateKind::CellarKeyHeld => backpack.count(ItemKind::CellarKey) > 0,
            }
        })
    }
}

#[derive(Event)]
pub struct UseDungeonTarget(pub Entity);

fn request_route(
    transfer: &mut Transfer,
    areas: &Areas,
    route: ResolvedTransition<'_>,
    notice: NoticeId,
) {
    transfer.request(Arrival {
        area: route.destination,
        probe: Vec3::from_array(route.landing_world),
        yaw: Some(route.yaw),
        notice,
        effect: areas.story_effect_for(&route),
    });
}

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
    fn lift(self) -> f32 {
        let t = match self {
            Self::Closed => 0.0,
            Self::Opening(elapsed) => elapsed / GATE_OPEN_SECONDS,
            Self::Open => 1.0,
        };
        GATE_LIFT * t * t * (3.0 - 2.0 * t)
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
pub struct DungeonProgress {
    gate: GateState,
}

impl DungeonProgress {
    pub(crate) fn is_valid(&self) -> bool {
        match self.gate {
            GateState::Opening(elapsed) => (0.0..GATE_OPEN_SECONDS).contains(&elapsed),
            _ => true,
        }
    }

    pub fn gate_open(&self) -> bool {
        self.gate == GateState::Open
    }

    fn activate_switch(&mut self) {
        if self.gate == GateState::Closed {
            self.gate = GateState::Opening(0.0);
        }
    }

    fn read_log(&self) -> Option<NoticeId> {
        self.gate_open().then_some(NoticeId::OldRelaySurveyLog)
    }
}

#[derive(Component)]
pub struct ArchiveGate {
    closed: Vec3,
}

impl ArchiveGate {
    fn new(closed: Vec3) -> Self {
        Self { closed }
    }

    fn height(&self, gate: GateState) -> f32 {
        self.closed.y + gate.lift()
    }
}

/// Secondary shortcut gate blocking the North Service Return corridor until
/// the maintenance switch lifts both Relay interlocks together.
#[derive(Component)]
pub struct ServiceGate {
    closed: Vec3,
}

impl ServiceGate {
    fn new(closed: Vec3) -> Self {
        Self { closed }
    }

    fn height(&self, gate: GateState) -> f32 {
        self.closed.y + gate.lift()
    }
}

pub struct DungeonPlugin;
impl Plugin for DungeonPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DungeonProgress>()
            .add_observer(spawn_transition_mouths)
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

fn relay_hatch_materials(
    materials: &mut Assets<StandardMaterial>,
) -> (Handle<StandardMaterial>, Handle<StandardMaterial>) {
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
    (alloy, cyan)
}

fn spawn_relay_hatch_children(
    root: &mut EntityCommands<'_>,
    meshes: &mut Assets<Mesh>,
    alloy: &Handle<StandardMaterial>,
    cyan: &Handle<StandardMaterial>,
) {
    root.with_children(|hatch| {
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

fn spawn_transition_mouths(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    assets: Res<GameAssets>,
    areas: Res<Areas>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign || assets.area_scenes(event.area).is_none() {
        return;
    }
    let mut hatch_materials = None;
    for (end, anchor) in areas.transition_ends_in(event.area) {
        let mut root = commands.spawn((
            SessionEntity,
            Name::new(end.mouth.name.clone()),
            Transform::from_translation(Vec3::from_array(anchor)),
        ));
        root.insert(PortalMouth {
            key: end.portal,
            notice: obstruction_notice(end.mouth.obstruction),
            label: end.mouth.label.clone(),
            gate: end.mouth.gate.clone(),
        });
        if end.area == RELAY_ENTRANCE.source_area && end.portal == RELAY_ENTRANCE.source_portal {
            root.insert(HATCH_INSPECT);
        }
        if end.mouth.visual == MouthVisual::Hatch {
            let (alloy, cyan) =
                hatch_materials.get_or_insert_with(|| relay_hatch_materials(&mut materials));
            root.insert(Visibility::default());
            spawn_relay_hatch_children(&mut root, &mut meshes, alloy, cyan);
        }
    }
}

fn spawn_relay(
    event: On<SpawnAreaContent>,
    progress: Res<DungeonProgress>,
    assets: Res<GameAssets>,
    areas: Res<Areas>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != AreaId::OldRelay || assets.area_scenes(AreaId::OldRelay).is_none() {
        return;
    }
    spawn_relay_fixtures(
        &mut commands,
        &mut meshes,
        &mut materials,
        &areas,
        progress.gate,
    );
}

fn spawn_relay_fixtures(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    areas: &Areas,
    gate: GateState,
) {
    let (alloy, cyan) = relay_hatch_materials(materials);
    let amber = materials.add(StandardMaterial {
        base_color: Color::srgb(0.99, 0.49, 0.19),
        emissive: LinearRgba::rgb(1.6, 0.48, 0.10),
        ..default()
    });

    spawn_relay_gates(commands, meshes, areas, gate, &alloy, &cyan, &amber);
    spawn_relay_notes(commands, areas);

    commands.spawn((
        SessionEntity,
        DungeonTarget::Switch,
        Name::new("Maintenance switch"),
        Mesh3d(meshes.add(Cuboid::new(0.29, 0.23, 0.28))),
        MeshMaterial3d(amber),
        Transform::from_translation(crate::content::world_point(
            areas,
            AreaId::OldRelay,
            SWITCH_LOCAL + Vec3::Y * 0.98,
        )),
    ));
    commands.spawn((
        SessionEntity,
        DungeonTarget::SurveyLog,
        Name::new("Survey log"),
        Mesh3d(meshes.add(Cuboid::new(0.74, 0.10, 0.46))),
        MeshMaterial3d(cyan),
        Transform::from_translation(crate::content::world_point(
            areas,
            AreaId::OldRelay,
            LOG_LOCAL + Vec3::Y * 1.14,
        ))
        .with_rotation(Quat::from_rotation_x(0.16)),
    ));
}

fn spawn_relay_gates(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    areas: &Areas,
    gate: GateState,
    alloy: &Handle<StandardMaterial>,
    cyan: &Handle<StandardMaterial>,
    amber: &Handle<StandardMaterial>,
) {
    let gate_size = Vec3::new(4.70, 3.7, 0.36);
    let closed = crate::content::world_point(areas, AreaId::OldRelay, GATE_LOCAL);
    let archive_gate = ArchiveGate::new(closed);
    commands
        .spawn((
            SessionEntity,
            Name::new("Archive gate"),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(gate_size.x, gate_size.y, gate_size.z),
            Mesh3d(meshes.add(Cuboid::from_size(gate_size))),
            MeshMaterial3d(alloy.clone()),
            Transform::from_translation(Vec3::new(closed.x, archive_gate.height(gate), closed.z)),
            archive_gate,
        ))
        .with_children(|root| {
            let inset = meshes.add(Cuboid::new(0.10, 2.75, 0.06));
            for x in [-1.65, -0.825, 0.0, 0.825, 1.65] {
                root.spawn((
                    Mesh3d(inset.clone()),
                    MeshMaterial3d(cyan.clone()),
                    Transform::from_xyz(x, 0.0, 0.19),
                ));
            }
        });

    let service_size = Vec3::new(3.92, 3.7, 0.34);
    let service_closed = crate::content::world_point(areas, AreaId::OldRelay, SERVICE_GATE_LOCAL);
    let service_gate = ServiceGate::new(service_closed);
    commands
        .spawn((
            SessionEntity,
            Name::new("Service interlock gate"),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::cuboid(service_size.x, service_size.y, service_size.z),
            Mesh3d(meshes.add(Cuboid::from_size(service_size))),
            MeshMaterial3d(alloy.clone()),
            Transform::from_translation(Vec3::new(
                service_closed.x,
                service_gate.height(gate),
                service_closed.z,
            ))
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
            service_gate,
        ))
        .with_children(|root| {
            let inset = meshes.add(Cuboid::new(0.10, 2.75, 0.06));
            for z in [-0.18, 0.18] {
                for x in [-1.35, -0.45, 0.45, 1.35] {
                    root.spawn((
                        Mesh3d(inset.clone()),
                        MeshMaterial3d(amber.clone()),
                        Transform::from_xyz(x, 0.0, z),
                    ));
                }
            }
        });
}

fn spawn_relay_notes(commands: &mut Commands, areas: &Areas) {
    for (name, label, notice, local) in RELAY_NOTES {
        commands.spawn((
            SessionEntity,
            Name::new(name),
            crate::interaction::ReadableNotice {
                area: AreaId::OldRelay,
                label,
                notice,
            },
            Transform::from_translation(crate::content::world_point(
                areas,
                AreaId::OldRelay,
                local,
            )),
        ));
    }
}

fn ground_surface_targets(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    // Surface mouths ground to the terrain under them; interior fixtures
    // (`DungeonTarget`) keep their authored heights.
    mut mouths: Query<(&crate::world::AreaMember, &mut Transform), With<PortalMouth>>,
) {
    let filter =
        SpatialQueryFilter::from_excluded_entities(scope.exclude_other_colliders(colliders.iter()));
    for (owner, mut transform) in &mut mouths {
        if !scope.owns(owner) {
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
    player: Query<(&Player, &Inventory), Without<Dead>>,
    targets: Query<(Option<&DungeonTarget>, Option<&PortalMouth>, &AreaMember)>,
    instances: Query<&AreaInstance>,
    area_catalog: Res<Areas>,
    mut transfer: ResMut<Transfer>,
) {
    if *state.get() != GameState::Playing || transfer.busy() {
        return;
    }
    let (Ok((player, inventory)), Ok((target, mouth, owner))) =
        (player.single(), targets.get(event.0))
    else {
        return;
    };
    if !instances
        .get(owner.0)
        .is_ok_and(|area| area.area == player.area && area.ready())
    {
        return;
    }
    if let Some(mouth) = mouth {
        if let Some(gate) = mouth.blocking_gate(&quest, inventory) {
            let notice = match gate.kind {
                MouthGateKind::BeaconPowered => {
                    quest.record(QuestAction::InspectedSealedHatch);
                    NoticeId::OldRelaySealedHatch
                }
                MouthGateKind::CellarKeyHeld => NoticeId::InnCellarLockedHatch,
            };
            dialogue.show_notice(&catalog, notice);
        } else if let Some(route) = area_catalog.transition_from(player.area, mouth.key.as_str()) {
            request_route(&mut transfer, &area_catalog, route, mouth.notice);
        }
        return;
    }
    let Some(target) = target else {
        return;
    };
    match *target {
        DungeonTarget::Switch => {
            if progress.gate_open() {
                dialogue.show_notice(&catalog, NoticeId::OldRelayArchiveGateOpen);
            } else {
                progress.activate_switch();
            }
        }
        DungeonTarget::SurveyLog => {
            if let Some(notice) = progress.read_log() {
                dialogue.show_notice(&catalog, notice);
                quest.record(QuestAction::ReadSurveyLog);
            }
        }
    }
}

fn raise_gate(
    time: Res<Time<Fixed>>,
    mut progress: ResMut<DungeonProgress>,
    mut gate: Query<(&ArchiveGate, &mut Transform), Without<ServiceGate>>,
    mut service_gate: Query<(&ServiceGate, &mut Transform), Without<ArchiveGate>>,
    mut quest: ResMut<QuestJournal>,
) {
    let GateState::Opening(elapsed) = progress.gate else {
        return;
    };
    let Ok((anchor, mut transform)) = gate.single_mut() else {
        return;
    };
    let elapsed = (elapsed + time.delta_secs()).min(GATE_OPEN_SECONDS);
    progress.gate = if elapsed >= GATE_OPEN_SECONDS {
        quest.record(QuestAction::OpenedArchiveGate);
        GateState::Open
    } else {
        GateState::Opening(elapsed)
    };
    transform.translation.y = anchor.height(progress.gate);
    if let Ok((service_anchor, mut service_transform)) = service_gate.single_mut() {
        service_transform.translation.y = service_anchor.height(progress.gate);
    }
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
        let closed = crate::content::world_point(
            &crate::content::test_areas(),
            AreaId::OldRelay,
            GATE_LOCAL,
        );
        let service_closed = crate::content::world_point(
            &crate::content::test_areas(),
            AreaId::OldRelay,
            SERVICE_GATE_LOCAL,
        );
        let gate = world
            .spawn((
                ArchiveGate::new(closed),
                Transform::from_translation(closed),
            ))
            .id();
        let service_gate = world
            .spawn((
                ServiceGate::new(service_closed),
                Transform::from_translation(service_closed),
            ))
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
        let service_opened = world
            .get::<Transform>(service_gate)
            .expect("the service gate fixture must have a transform")
            .translation;
        assert!((opened.y - closed.y - GATE_LIFT).abs() < 0.001);
        assert!((service_opened.y - service_closed.y - GATE_LIFT).abs() < 0.001);
        let progress = world.resource::<DungeonProgress>();
        assert!(progress.gate_open());
        assert_eq!(progress.read_log(), Some(NoticeId::OldRelaySurveyLog));
        assert_eq!(progress.read_log(), Some(NoticeId::OldRelaySurveyLog));
    }

    #[test]
    fn obstruction_notices_resolve_exhaustively_and_passage_loads() {
        let catalog = crate::dialogue::test_catalog();
        for (obstruction, expected) in [
            (MouthObstruction::Passage, NoticeId::PassageObstructed),
            (
                MouthObstruction::OldRelayHatch,
                NoticeId::OldRelayHatchObstructed,
            ),
            (
                MouthObstruction::WormNestBurrow,
                NoticeId::WormNestBurrowObstructed,
            ),
            (
                MouthObstruction::InnCellarHatch,
                NoticeId::InnCellarHatchObstructed,
            ),
            (MouthObstruction::ClaraPass, NoticeId::ClaraPassObstructed),
            (
                MouthObstruction::TrapperPass,
                NoticeId::TrapperPassObstructed,
            ),
        ] {
            assert_eq!(obstruction_notice(obstruction), expected);
            assert!(!catalog.notice_text(expected).trim().is_empty());
        }
    }

    #[test]
    fn campaign_observer_spawns_one_root_per_end_without_backdrop_or_pickups() {
        let areas = crate::content::test_areas();
        let mut assets = GameAssets::test_stub(crate::content::test_items(), Handle::default());
        assets.set_test_scenes(AreaId::NivalisBasin, vec![]);
        assets.set_test_scenes(AreaId::OldRelay, vec![]);
        assets.set_test_scenes(AreaId::ClaraAbbey, vec![]);

        let mut app = App::new();
        app.insert_resource(areas.clone())
            .insert_resource(assets)
            .insert_resource(WorldLayout::Campaign)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_observer(spawn_transition_mouths);

        for area in [AreaId::NivalisBasin, AreaId::OldRelay, AreaId::ClaraAbbey] {
            app.world_mut().trigger(SpawnAreaContent {
                area,
                seed_pickups: false,
            });
            app.world_mut().flush();
        }
        let world = app.world_mut();
        let expected_total: usize = [AreaId::NivalisBasin, AreaId::OldRelay, AreaId::ClaraAbbey]
            .into_iter()
            .map(|area| areas.transition_ends_in(area).count())
            .sum();
        let roots = world
            .query_filtered::<(), (With<SessionEntity>, With<PortalMouth>)>()
            .iter(world)
            .count();
        assert_eq!(roots, expected_total);
        // Both Relay hatches have lid, ring, and handle.
        for (area, key) in [(AreaId::NivalisBasin, "hatch"), (AreaId::OldRelay, "exit")] {
            let end = areas
                .transition_ends_in(area)
                .find(|(end, _)| end.portal.as_str() == key)
                .expect("shipped Relay end")
                .0;
            let hatch = mouth_root(world, &end.mouth.name);
            assert_eq!(world.get::<Children>(hatch).map_or(0, Children::len), 3);
        }

        // SmokeArena never spawns campaign transition mouths.
        let mut smoke = App::new();
        smoke
            .insert_resource(areas)
            .insert_resource(GameAssets::test_stub(
                crate::content::test_items(),
                Handle::default(),
            ))
            .insert_resource(WorldLayout::SmokeArena)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_observer(spawn_transition_mouths);
        smoke.world_mut().trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: true,
        });
        smoke.world_mut().flush();
        assert_eq!(
            smoke
                .world_mut()
                .query::<&PortalMouth>()
                .iter(smoke.world())
                .count(),
            0
        );
    }

    fn mouth_root(world: &mut World, name: &str) -> Entity {
        world
            .query_filtered::<(Entity, &Name), With<PortalMouth>>()
            .iter(world)
            .find_map(|(entity, root)| (root.as_str() == name).then_some(entity))
            .unwrap_or_else(|| panic!("mouth {name:?} spawns"))
    }

    #[test]
    fn appearance_grants_neither_permission_nor_inspection() {
        let mut areas = crate::content::test_areas();
        let mut names = Vec::new();
        for (key, visual) in [
            ("hatch", MouthVisual::Scene),
            ("worm_nest_entrance", MouthVisual::Hatch),
        ] {
            let end = areas
                .transitions
                .iter_mut()
                .flat_map(|transition| &mut transition.ends)
                .find(|end| end.area == AreaId::NivalisBasin && end.portal.as_str() == key)
                .expect("shipped surface end");
            end.mouth.visual = visual;
            names.push(end.mouth.name.clone());
        }
        areas.validate().expect("either visual is legal");

        let mut assets = GameAssets::test_stub(crate::content::test_items(), Handle::default());
        assets.set_test_scenes(AreaId::NivalisBasin, vec![]);
        let mut app = App::new();
        app.insert_resource(areas)
            .insert_resource(assets)
            .insert_resource(WorldLayout::Campaign)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_observer(spawn_transition_mouths);
        app.world_mut().trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: false,
        });
        app.world_mut().flush();
        let world = app.world_mut();

        let relay = mouth_root(world, &names[0]);
        assert!(world.get::<Children>(relay).is_none());
        assert!(world.get::<SkillInspect>(relay).is_some());
        assert_eq!(
            world
                .get::<PortalMouth>(relay)
                .and_then(|mouth| mouth.gate.as_ref())
                .map(|gate| gate.kind),
            Some(MouthGateKind::BeaconPowered)
        );

        let unrelated = mouth_root(world, &names[1]);
        assert!(world.get::<Children>(unrelated).is_some());
        assert!(world.get::<SkillInspect>(unrelated).is_none());
        assert!(
            world
                .get::<PortalMouth>(unrelated)
                .is_some_and(|mouth| mouth.gate.is_none())
        );
    }
}
