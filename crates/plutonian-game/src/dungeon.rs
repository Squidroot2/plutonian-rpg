use crate::{
    GameState,
    combat::Dead,
    content::{
        Areas, ContentId, MouthHook, MouthInteraction, MouthObstruction, MouthVisual,
        ResolvedTransition,
    },
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    interaction::{HATCH_INTERACTION_OFFSET, SkillInspect},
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
pub(crate) const GATE_LOCAL: Vec3 = Vec3::new(0.0, 1.85, -17.4);
pub(crate) const SWITCH_LOCAL: Vec3 = Vec3::new(9.9, 0.0, -10.75);
pub(crate) const LOG_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -27.3);
const GATE_OPEN_SECONDS: f32 = 0.6;
const HATCH_GROUND_PROBE_HEIGHT: f32 = 3.0;
const HATCH_GROUND_PROBE_RANGE: f32 = 6.0;
pub const RELAY_LANDING_OFFSET: Vec3 = Vec3::new(0.0, 2.6, -2.65);
pub const LANDING_CAMERA_PITCH: f32 = 0.22;
const GATE_LIFT: f32 = 3.9;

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

/// Portal fixtures with unique Rust behavior. Ordinary mouths use
/// [`PortalMouth`] spawned from the Area catalog's transition ends.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonTarget {
    Hatch,
    InnCellarEntrance,
    Switch,
    SurveyLog,
}
impl DungeonTarget {
    /// The portal key the Area catalog's transitions name this mouth by.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Hatch => match MouthHook::RelayHatch.required_binding().source_portal {
                id if id == ContentId::new("hatch") => "hatch",
                _ => unreachable!("RelayHatch hook portal is validated at compile time"),
            },
            Self::InnCellarEntrance => {
                match MouthHook::InnCellarEntrance
                    .required_binding()
                    .source_portal
                {
                    id if id == ContentId::new("inn_cellar_entrance") => "inn_cellar_entrance",
                    _ => unreachable!("InnCellarEntrance hook portal is validated at compile time"),
                }
            }
            Self::Switch => "switch",
            Self::SurveyLog => "survey_log",
        }
    }

    pub(crate) fn area(self) -> AreaId {
        match self {
            Self::Hatch => MouthHook::RelayHatch.required_binding().source_area,
            Self::InnCellarEntrance => MouthHook::InnCellarEntrance.required_binding().source_area,
            Self::Switch | Self::SurveyLog => AreaId::OldRelay,
        }
    }
}

/// An ordinary transition mouth with no unique Rust behavior: the
/// catalog key names its transition end, `notice` is shown when the
/// landing is obstructed, and `label` is the prompt the player reads.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct PortalMouth {
    pub key: ContentId,
    pub notice: NoticeId,
    pub label: String,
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
        match &end.mouth.interaction {
            MouthInteraction::Ordinary {
                label,
                obstruction,
                visual,
            } => {
                root.insert(PortalMouth {
                    key: end.portal,
                    notice: obstruction_notice(*obstruction),
                    label: label.clone(),
                });
                if *visual == MouthVisual::RelayHatch {
                    let (alloy, cyan) = hatch_materials
                        .get_or_insert_with(|| relay_hatch_materials(&mut materials));
                    root.insert(Visibility::default());
                    spawn_relay_hatch_children(&mut root, &mut meshes, alloy, cyan);
                }
            }
            MouthInteraction::Hook(MouthHook::RelayHatch) => {
                let (alloy, cyan) =
                    hatch_materials.get_or_insert_with(|| relay_hatch_materials(&mut materials));
                root.insert((DungeonTarget::Hatch, HATCH_INSPECT, Visibility::default()));
                spawn_relay_hatch_children(&mut root, &mut meshes, alloy, cyan);
            }
            MouthInteraction::Hook(MouthHook::InnCellarEntrance) => {
                root.insert(DungeonTarget::InnCellarEntrance);
            }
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
    spawn_relay_lights(&mut commands, &areas);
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

    let gate_size = Vec3::new(3.77, 3.7, 0.33);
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

fn spawn_relay_lights(commands: &mut Commands, areas: &Areas) {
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
            Transform::from_translation(crate::content::world_point(
                areas,
                AreaId::OldRelay,
                offset,
            )),
        ));
    }
}

fn ground_surface_targets(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    mut targets: Query<(
        &crate::world::AreaMember,
        Option<&DungeonTarget>,
        Option<&PortalMouth>,
        &mut Transform,
    )>,
) {
    let filter =
        SpatialQueryFilter::from_excluded_entities(scope.exclude_other_colliders(colliders.iter()));
    for (owner, target, mouth, mut transform) in &mut targets {
        if !scope.owns(owner) {
            continue;
        }
        // Surface mouths ground to the terrain under them; interior
        // fixtures (`Switch`, `SurveyLog`) keep their authored heights.
        let grounded_mouth = mouth.is_some()
            || matches!(
                target,
                Some(DungeonTarget::Hatch | DungeonTarget::InnCellarEntrance)
            );
        if !grounded_mouth {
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
    // Hook fixtures (`DungeonTarget`) stand in a fixed Area; ordinary
    // mouths (`PortalMouth`) belong to the Area instance that owns them.
    if target.is_some_and(|target| player.area != target.area())
        || !instances
            .get(owner.0)
            .is_ok_and(|area| area.area == player.area && area.ready())
    {
        return;
    }
    // Prerequisites and obstructed-landing notices are unique behavior
    // and stay in Rust; the destination, landing probe and arrival
    // heading come from the Area catalog's transition record.
    let Some(target) = target else {
        let Some(mouth) = mouth else {
            return;
        };
        let Some(route) = area_catalog.transition_from(player.area, mouth.key.as_str()) else {
            return;
        };
        request_route(&mut transfer, &area_catalog, route, mouth.notice);
        return;
    };
    let target = *target;
    let notice = match target {
        DungeonTarget::Hatch if !quest.beacon_powered() => {
            quest.record(QuestAction::InspectedSealedHatch);
            dialogue.show_notice(&catalog, NoticeId::OldRelaySealedHatch);
            return;
        }
        DungeonTarget::Hatch => NoticeId::OldRelayHatchObstructed,
        // The hatch gate is key possession alone: either issuance path
        // (keeper handover or corpse loot) leaves the single key in the
        // bag, and no quest state is consulted, so the hatch opens even
        // when the cellar job was never accepted or has failed.
        DungeonTarget::InnCellarEntrance
            if inventory.count(crate::content::ItemKind::CellarKey) == 0 =>
        {
            dialogue.show_notice(&catalog, crate::dialogue::NoticeId::InnCellarLockedHatch);
            return;
        }
        DungeonTarget::InnCellarEntrance => crate::dialogue::NoticeId::InnCellarHatchObstructed,
        DungeonTarget::Switch => {
            if progress.gate_open() {
                dialogue.show_notice(&catalog, NoticeId::OldRelayArchiveGateOpen);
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
    let Some(route) = area_catalog.transition_from(player.area, target.key()) else {
        return;
    };
    request_route(&mut transfer, &area_catalog, route, notice);
}

fn raise_gate(
    time: Res<Time<Fixed>>,
    mut progress: ResMut<DungeonProgress>,
    mut gate: Query<(&ArchiveGate, &mut Transform)>,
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
        let gate = world
            .spawn((
                ArchiveGate::new(closed),
                Transform::from_translation(closed),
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
        assert!((opened.y - closed.y - GATE_LIFT).abs() < 0.001);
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
        assert_eq!(
            catalog.notice_text(NoticeId::PassageObstructed),
            "The way through is blocked."
        );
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
        let roots: Vec<Entity> = world
            .query_filtered::<Entity, (
                With<SessionEntity>,
                Or<(With<PortalMouth>, With<DungeonTarget>)>,
            )>()
            .iter(world)
            .collect();
        assert_eq!(roots.len(), expected_total);
        // Both Relay hatches (surface hook + interior ordinary) have lid, ring, and handle.
        let surface_hatch = world
            .query::<(Entity, &DungeonTarget)>()
            .iter(world)
            .find_map(|(e, t)| (*t == DungeonTarget::Hatch).then_some(e))
            .expect("surface hatch spawns");
        let return_hatch = world
            .query::<(Entity, &PortalMouth)>()
            .iter(world)
            .find_map(|(e, m)| (m.key.as_str() == "exit").then_some(e))
            .expect("return hatch spawns");
        assert_eq!(
            world
                .get::<Children>(surface_hatch)
                .map_or(0, Children::len),
            3
        );
        assert_eq!(
            world.get::<Children>(return_hatch).map_or(0, Children::len),
            3
        );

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
}
