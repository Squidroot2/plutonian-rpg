use crate::{
    GameState,
    combat::Dead,
    content::{Areas, ContentId, Skills},
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    interaction::{HATCH_INTERACTION_OFFSET, SkillInspect},
    loading::GameAssets,
    player::Player,
    quest::{QuestAction, QuestJournal},
    skills::HasSkill,
    world::{
        AreaId, AreaInstance, AreaMember, SessionEntity, SpawnAreaContent,
        transfer::{Arrival, Transfer},
    },
};
use avian3d::prelude::*;
use bevy::prelude::*;

pub const HATCH: Vec3 = Vec3::new(-3.0, 0.0, 1.0);
pub const ORIGIN: Vec3 = Vec3::new(0.0, -10.0, -8.0);
pub(crate) const GATE_LOCAL: Vec3 = Vec3::new(0.0, 1.85, -17.4);
pub(crate) const SWITCH_LOCAL: Vec3 = Vec3::new(9.9, 0.0, -10.75);
pub(crate) const LOG_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -27.3);
const EXIT_LOCAL: Vec3 = Vec3::new(-1.25, 0.0, -1.15);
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
    label: "Inspect hatch markings",
    requires: HasSkill {
        id: ContentId::new("gatherer"),
        minimum_rank: 1,
    },
    notice: NoticeId::OldRelayHatchMarkings,
};

/// Check every code-authored skill inspection against the Orbit catalog.
pub(crate) fn validate_skill_inspects(catalog: &Skills) -> Result<(), String> {
    HATCH_INSPECT.validate(catalog)
}

/// One shipped transition mouth: its catalog key and the Area its fixture
/// stands in. Spawning sites, interaction hooks and catalog validation all
/// read this table, so a key or owning Area cannot drift between the
/// fixture and its transition end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShippedMouth {
    pub key: &'static str,
    pub area: AreaId,
    /// The hook fixture for mouths with unique Rust behavior, if any.
    /// Ordinary mouths spawn a generic `PortalMouth` instead.
    pub hook: Option<DungeonTarget>,
}

impl ShippedMouth {
    pub const HATCH: Self = Self {
        key: "hatch",
        area: AreaId::NivalisBasin,
        hook: Some(DungeonTarget::Hatch),
    };
    pub const EXIT: Self = Self {
        key: "exit",
        area: AreaId::OldRelay,
        hook: None,
    };
    pub const WORM_NEST_ENTRANCE: Self = Self {
        key: "worm_nest_entrance",
        area: AreaId::NivalisBasin,
        hook: None,
    };
    pub const WORM_NEST_EXIT: Self = Self {
        key: "worm_nest_exit",
        area: AreaId::WormNest,
        hook: None,
    };
    pub const INN_CELLAR_ENTRANCE: Self = Self {
        key: "inn_cellar_entrance",
        area: AreaId::NivalisBasin,
        hook: Some(DungeonTarget::InnCellarEntrance),
    };
    pub const INN_CELLAR_EXIT: Self = Self {
        key: "inn_cellar_exit",
        area: AreaId::InnCellar,
        hook: None,
    };
    pub const CLARA_PASS_ENTRANCE: Self = Self {
        key: "clara_pass_entrance",
        area: AreaId::NivalisBasin,
        hook: None,
    };
    pub const CLARA_PASS_EXIT: Self = Self {
        key: "clara_pass_exit",
        area: AreaId::ClaraAbbey,
        hook: None,
    };
    pub const TRAPPER_PASS_ENTRANCE: Self = Self {
        key: "trapper_pass_entrance",
        area: AreaId::NivalisBasin,
        hook: None,
    };
    pub const TRAPPER_PASS_EXIT: Self = Self {
        key: "trapper_pass_exit",
        area: AreaId::TrapperRidge,
        hook: None,
    };

    /// Every shipped mouth, in catalog transition order.
    pub const ALL: [Self; 10] = [
        Self::HATCH,
        Self::EXIT,
        Self::WORM_NEST_ENTRANCE,
        Self::WORM_NEST_EXIT,
        Self::INN_CELLAR_ENTRANCE,
        Self::INN_CELLAR_EXIT,
        Self::CLARA_PASS_ENTRANCE,
        Self::CLARA_PASS_EXIT,
        Self::TRAPPER_PASS_ENTRANCE,
        Self::TRAPPER_PASS_EXIT,
    ];
}

/// Check every shipped mouth fixture against the Area catalog in both
/// directions, naming the Area and portal key on any mismatch: every
/// fixture must resolve to a transition end in its Area, and every
/// catalog transition end must have a fixture.
pub(crate) fn validate_transition_portals(
    areas: &Areas,
    fixtures: &[ShippedMouth],
) -> Result<(), String> {
    for fixture in fixtures {
        if areas.transition_from(fixture.area, fixture.key).is_none() {
            return Err(format!(
                "Portal {:?} in Area {} has no transition in the Area catalog",
                fixture.key, fixture.area
            ));
        }
    }
    for transition in &areas.transitions {
        for end in &transition.ends {
            if !fixtures
                .iter()
                .any(|fixture| fixture.area == end.area && fixture.key == end.portal)
            {
                return Err(format!(
                    "Transition {}: portal {:?} in Area {} has no fixture",
                    transition.id, end.portal, end.area
                ));
            }
        }
    }
    Ok(())
}

/// Portal fixtures with unique Rust behavior. Ordinary mouths use
/// [`PortalMouth`] with a [`ShippedMouth`] key instead of a variant here.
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
            Self::Hatch => ShippedMouth::HATCH.key,
            Self::InnCellarEntrance => ShippedMouth::INN_CELLAR_ENTRANCE.key,
            Self::Switch => "switch",
            Self::SurveyLog => "survey_log",
        }
    }

    pub(crate) fn area(self) -> AreaId {
        match self {
            Self::Hatch | Self::InnCellarEntrance => AreaId::NivalisBasin,
            Self::Switch | Self::SurveyLog => AreaId::OldRelay,
        }
    }
}

/// An ordinary transition mouth with no unique Rust behavior: the
/// catalog key names its transition end, `notice` is shown when the
/// landing is obstructed, and `label` is the prompt the player reads.
/// Spawn one per catalog portal end from its [`ShippedMouth`] entry.
#[derive(Component, Clone, Copy, Debug)]
pub struct PortalMouth {
    pub key: ContentId,
    pub notice: NoticeId,
    pub label: &'static str,
}

impl PortalMouth {
    pub fn new(mouth: ShippedMouth, notice: NoticeId, label: &'static str) -> Self {
        Self {
            key: ContentId::new(mouth.key),
            notice,
            label,
        }
    }
}

#[derive(Event)]
pub struct UseDungeonTarget(pub Entity);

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
pub struct ArchiveGate;

pub struct DungeonPlugin;
impl Plugin for DungeonPlugin {
    fn build(&self, app: &mut App) {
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area == AreaId::NivalisBasin && assets.area_scenes(AreaId::NivalisBasin).is_some() {
        spawn_relay_fixtures(
            &mut commands,
            &mut meshes,
            &mut materials,
            progress.gate,
            event.area,
        );
    }
    if event.area != AreaId::OldRelay {
        return;
    }
    if assets.area_scenes(AreaId::OldRelay).is_none() {
        return;
    }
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
    requested: AreaId,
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

    for (hook, mouth, name, anchor) in [
        (
            true,
            PortalMouth::new(
                ShippedMouth::HATCH,
                NoticeId::OldRelayHatchObstructed,
                "Enter the Old Relay",
            ),
            "Old Relay hatch",
            HATCH,
        ),
        (
            false,
            PortalMouth::new(
                ShippedMouth::EXIT,
                NoticeId::OldRelayHatchObstructed,
                "Return to Nivalis",
            ),
            "Nivalis return hatch",
            ORIGIN + EXIT_LOCAL,
        ),
    ] {
        let area = if hook {
            AreaId::NivalisBasin
        } else {
            AreaId::OldRelay
        };
        if area != requested {
            continue;
        }
        let mut fixture = commands.spawn((
            SessionEntity,
            Name::new(name),
            Transform::from_translation(anchor),
            Visibility::default(),
        ));
        if hook {
            fixture.insert(DungeonTarget::Hatch);
            fixture.insert(HATCH_INSPECT);
        } else {
            fixture.insert(mouth);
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

    if requested == AreaId::NivalisBasin {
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
        let Some((end, area)) = area_catalog.transition_from(player.area, mouth.key.as_str())
        else {
            return;
        };
        transfer.request(Arrival {
            area,
            probe: Vec3::from_array(end.landing),
            yaw: Some(end.yaw),
            notice: mouth.notice,
            portal: mouth.key,
        });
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
    let Some((end, area)) = area_catalog.transition_from(player.area, target.key()) else {
        return;
    };
    transfer.request(Arrival {
        area,
        probe: Vec3::from_array(end.landing),
        yaw: Some(end.yaw),
        notice,
        portal: ContentId::new(target.key()),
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
    fn shipped_areas() -> Areas {
        ron::from_str(include_str!("../../../data/areas/catalog.area.ron"))
            .expect("shipped Area catalog parses")
    }

    #[test]
    fn misspelled_shipped_mouth_key_fails_validation_naming_area_and_key() {
        let mut areas = shipped_areas();
        let transition = areas
            .transitions
            .iter_mut()
            .find(|transition| transition.id.as_str() == "clara_pass")
            .expect("clara pass transition");
        let exit = transition
            .ends
            .iter_mut()
            .find(|end| end.portal == "clara_pass_exit")
            .expect("clara exit end");
        exit.portal = "clara_pass_exitt".to_owned();
        let error = validate_transition_portals(&areas, &ShippedMouth::ALL)
            .expect_err("a misspelled mouth key rejects the catalog");
        assert!(
            error.contains("clara_abbey") && error.contains("clara_pass_exit"),
            "{error}"
        );
    }

    #[test]
    fn transition_end_without_fixture_fails_validation_naming_area_and_key() {
        let areas = shipped_areas();
        let fixtures: Vec<ShippedMouth> = ShippedMouth::ALL
            .iter()
            .copied()
            .filter(|mouth| *mouth != ShippedMouth::CLARA_PASS_EXIT)
            .collect();
        let error = validate_transition_portals(&areas, &fixtures)
            .expect_err("a transition end with no fixture rejects the catalog");
        assert!(
            error.contains("clara_abbey") && error.contains("clara_pass_exit"),
            "{error}"
        );
    }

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
        assert_eq!(progress.read_log(), Some(NoticeId::OldRelaySurveyLog));
        assert_eq!(progress.read_log(), Some(NoticeId::OldRelaySurveyLog));
    }
}
