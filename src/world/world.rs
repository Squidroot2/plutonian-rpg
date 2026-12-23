use crate::{
    appearance::bind_actor_appearance,
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    content::{
        ActorCapability, ActorKind, BackgroundId, Backgrounds, Items, NpcAppearance, NpcId, Npcs,
        Powers, Recipes, Skills,
    },
    equipment::bind_equipment_attachments,
    experience::Experience,
    interaction::Target,
    inventory::ItemKind,
    loading::{GameAssets, PendingScene, scene_ready, spawn_static_scenes},
    nemi::{self, Nemi},
    player::{
        ActorVisual, CharacterProgress, PLAYER_COLLIDER_LENGTH, PLAYER_COLLIDER_RADIUS,
        PLAYER_GROUND_OFFSET, Player, SavedProgress, bind_actor_animation,
    },
    quest::Beacon,
    save::{CheckpointBed, CheckpointOrigin, RunSave, STARTING_TENT_BED, checkpoint_origin},
    skills::SkillRanks,
    statuses::{ActorStatuses, StatusProfile},
};
use avian3d::prelude::*;
use bevy::{gltf::Gltf, prelude::*};
#[cfg(feature = "smoke")]
use std::time::Instant;
use strum::VariantArray;

/// Selects the world content and spawn configuration for the session.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub enum WorldLayout {
    #[default]
    Campaign,
    SmokeArena,
}

impl WorldLayout {
    pub(crate) fn recovery_x(self) -> std::ops::RangeInclusive<f32> {
        const EAST_RECOVERY_X: f32 = 55.0;
        match self {
            Self::Campaign => crate::crossing::WEST_RECOVERY_X..=EAST_RECOVERY_X,
            Self::SmokeArena => -EAST_RECOVERY_X..=EAST_RECOVERY_X,
        }
    }

    pub(crate) fn recovery_max_z(self) -> f32 {
        const EDGE_MARGIN_M: f32 = 7.0;
        match self {
            Self::Campaign => {
                crate::cave::FAR_WALL_Z.max(crate::crossing::FLATS_FAR_WALL_Z) + EDGE_MARGIN_M
            }
            Self::SmokeArena => 35.0,
        }
    }

    pub fn start(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(4.0, 0.5, 8.0),
            Self::SmokeArena => Vec3::Y * PLAYER_GROUND_OFFSET,
        }
    }
    pub(crate) fn initial_spawn(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(9.7, 0.08, -2.72),
            Self::SmokeArena => self.start(),
        }
    }
    pub fn keeper(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(3.0, -0.95, -1.0),
            Self::SmokeArena => Vec3::new(-4.0, 0.0, 5.0),
        }
    }
    pub fn core(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(0.0, 2.3, -122.0),
            Self::SmokeArena => Vec3::new(-1.0, 0.445, 5.0),
        }
    }
    pub fn dummy(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(6.0, 2.0, 11.0),
            Self::SmokeArena => Vec3::new(6.0, 2.0, 4.0),
        }
    }
    pub(crate) fn beacon(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(0.0, 7.5, 5.0),
            Self::SmokeArena => Vec3::new(-4.0, 2.8, 5.0),
        }
    }
}

/// Identifies the part of the loaded world an actor or object occupies.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    VariantArray,
    bitcode::Encode,
    bitcode::Decode,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
pub(crate) enum Area {
    #[default]
    Surface,
    OldRelay,
    WormNest,
    InnCellar,
}

impl Area {
    /// Number of Areas, for per-Area tables indexed by `Area::VARIANTS` position.
    pub(crate) const COUNT: usize = Self::VARIANTS.len();

    /// Fallback HUD label when no named Region in this Area matches the player's position.
    pub(crate) const fn hud_label(self) -> &'static str {
        match self {
            Self::Surface => "SURFACE",
            Self::OldRelay => "THE OLD RELAY",
            Self::WormNest => "THE WORM NEST",
            Self::InnCellar => "THE INN CELLAR",
        }
    }
}

pub struct WorldPlugin;
/// A world-session root that is despawned when starting or restoring a run.
#[derive(Component)]
pub(crate) struct SessionEntity;

/// Identifies the active desktop smoke run, when one is in progress.
#[cfg(feature = "smoke")]
#[derive(Resource)]
pub(crate) struct SmokeRun(pub(crate) Instant);

pub(crate) const ARENA_BOULDER_SITES: [Vec3; 2] =
    [Vec3::new(2.5, 0.0, -2.0), Vec3::new(2.5, 0.0, 2.0)];

/// Loot placed around the smoke arena, as (item, x, z) triples.
pub(crate) const ARENA_LOOT: [(ItemKind, f32, f32); 14] = [
    (ItemKind::MethanePouch, -2.0, 0.0),
    (ItemKind::Scrap, -3.0, 1.3),
    (ItemKind::Battery, -4.0, 0.0),
    (ItemKind::Battery, -5.0, 1.3),
    (ItemKind::FieldSpear, 4.0, 0.0),
    (ItemKind::Trident, 7.5, 1.0),
    (ItemKind::Shortsword, 4.0, 2.5),
    (ItemKind::Shortsword, 7.5, 2.7),
    (ItemKind::FieldArmor, -3.0, -4.0),
    (ItemKind::FieldHelmet, 0.0, -4.0),
    (ItemKind::ReinforcedArmor, 3.0, -4.0),
    (ItemKind::ReinforcedHelmet, 6.0, -4.0),
    (
        ItemKind::LargeBoulder,
        ARENA_BOULDER_SITES[0].x,
        ARENA_BOULDER_SITES[0].z,
    ),
    (
        ItemKind::LargeBoulder,
        ARENA_BOULDER_SITES[1].x,
        ARENA_BOULDER_SITES[1].z,
    ),
];

pub(crate) const ARENA_WALL: Vec3 = Vec3::new(0.0, 1.0, 9.0);

/// Spawn the standalone arena floor and wall used by the smoke arena layout
/// when no outpost scene is loaded.
pub(crate) fn spawn_arena(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let floor = Vec3::new(28.0, 1.0, 28.0);
    commands.spawn((
        SessionEntity,
        Name::new("Smoke arena floor"),
        Mesh3d(meshes.add(Cuboid::from_size(floor))),
        MeshMaterial3d(materials.add(Color::srgb(0.16, 0.23, 0.32))),
        RigidBody::Static,
        Collider::cuboid(floor.x, floor.y, floor.z),
        Transform::from_xyz(0.0, -0.5, 0.0),
    ));
    let wall = Vec3::new(4.0, 2.0, 0.4);
    commands.spawn((
        SessionEntity,
        Name::new("Smoke arena wall"),
        Mesh3d(meshes.add(Cuboid::from_size(wall))),
        MeshMaterial3d(materials.add(Color::srgb(0.4, 0.24, 0.12))),
        RigidBody::Static,
        Collider::cuboid(wall.x, wall.y, wall.z),
        Transform::from_translation(ARENA_WALL),
    ));
}

#[derive(Event)]
pub struct SpawnWorld;
impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        super::sky::install(app);
        super::sole_contact::install(app);
        app.init_resource::<WorldLayout>()
            .add_observer(spawn_world)
            .add_observer(spawn_surface)
            .add_plugins((super::AreaInstancesPlugin, super::transfer::TransferPlugin))
            .add_systems(Update, configure_scene_lighting)
            .add_systems(super::GroundArea, ground_spawned_models);
    }
}
fn spawn_world(
    _: On<SpawnWorld>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    layout: Res<WorldLayout>,
    run: Res<RunSave>,
    new_name: Res<crate::player::NewPlayerName>,
    new_background: Res<crate::player::NewBackground>,
    items: Res<Items>,
    powers: Res<Powers>,
    recipes: Res<Recipes>,
    skills: Res<Skills>,
    backgrounds: Res<Backgrounds>,
    mut orbit: ResMut<Orbit>,
) {
    if *layout == WorldLayout::Campaign {
        orbit.yaw = std::f32::consts::FRAC_PI_2;
    }
    let fresh = if *layout == WorldLayout::SmokeArena {
        SavedProgress::capture(
            &AttributeRanks::default().with_rank(AttributeId::Strength, 10),
            CharacterProgress::default(),
            &SkillRanks::default(),
        )
    } else {
        SavedProgress::default()
    };
    let checkpoint = run.checkpoint();
    let background = checkpoint
        .and_then(|save| save.background)
        .or(new_background.0);
    // A fresh outpost run with a chosen background spawns that background's
    // starting state; the arena keeps its fixed baseline either way.
    let starting = (checkpoint.is_none() && *layout == WorldLayout::Campaign)
        .then(|| {
            new_background
                .0
                .map(|id| backgrounds.starting_state(id, &items, &powers, &recipes))
        })
        .flatten();
    let fresh_start = starting.as_ref().map(|start| {
        SavedProgress::capture(
            &start.ranks,
            CharacterProgress::default(),
            &SkillRanks::default(),
        )
    });
    let progress = run.checkpoint().map_or_else(
        || fresh_start.as_ref().unwrap_or(&fresh),
        |save| &save.progression,
    );
    let experience = run
        .checkpoint()
        .map_or_else(Experience::default, |save| save.player_experience());
    let scrip = run.checkpoint().map_or_else(
        || {
            starting
                .as_ref()
                .map_or_else(crate::trading::Scrip::default, |start| start.scrip)
        },
        |save| save.player_scrip(),
    );
    let known_powers = run.checkpoint().map_or_else(
        || {
            starting
                .as_ref()
                .map_or_else(crate::powers::KnownPowers::default, |start| {
                    start.powers.clone()
                })
        },
        |save| save.player_powers(),
    );
    let discovered_locations = run
        .checkpoint()
        .map_or_else(crate::experience::DiscoveredLocations::default, |save| {
            save.discovered_locations.clone()
        });
    let known_recipes = run.checkpoint().map_or_else(
        || {
            starting
                .as_ref()
                .map_or_else(crate::crafting::KnownRecipes::default, |start| {
                    start.recipes.clone()
                })
        },
        |save| save.recipes.clone(),
    );
    // A checkpoint returns the player to its bed's Area and arrival pose;
    // a fresh run starts at the layout's starting point. The arena has no
    // checkpoint beds, so it keeps its fixed start either way.
    let origin = match (*layout, checkpoint) {
        (WorldLayout::Campaign, Some(save)) => checkpoint_origin(save.checkpoint_bed)
            .expect("validated checkpoint bed resolves to an origin"),
        _ => CheckpointOrigin {
            area: Area::Surface,
            arrival: layout.initial_spawn(),
        },
    };
    spawn_player(
        &mut commands,
        &gltfs,
        &assets,
        origin.area,
        origin.arrival,
        progress,
        &skills,
        checkpoint.map(|save| save.meal).unwrap_or_default(),
        experience,
        scrip,
        crate::player::PlayerName(
            run.checkpoint()
                .map_or_else(|| new_name.0.clone(), |save| save.player_name.clone()),
        ),
        run.checkpoint()
            .map(|save| save.player_loadout())
            .unwrap_or_else(|| {
                starting.as_ref().map_or_else(Default::default, |start| {
                    (start.inventory.clone(), start.equipment.clone())
                })
            }),
        known_powers,
        crate::inventory::EquippedConsumable::from_checkpoint(
            checkpoint.and_then(|save| save.equipped_consumable),
        ),
        known_recipes,
        discovered_locations,
        background,
    );
    commands.queue(move |world: &mut World| super::build_startup_area(world, origin.area));
}

fn spawn_surface(
    event: On<super::SpawnAreaContent>,
    mut commands: Commands,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    layout: Res<WorldLayout>,
    journal: Res<crate::quest::QuestJournal>,
    items: Res<Items>,
    npcs: Res<Npcs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if event.area != Area::Surface {
        return;
    }
    if let Some(outpost) = &assets.outpost {
        spawn_outpost(&mut commands, &gltfs, outpost);
        crate::crafting::stations::spawn(&mut commands, &mut meshes, &mut materials);
        crate::worm_nest::spawn_surface_entrance(&mut commands);
    } else {
        spawn_arena(&mut commands, &mut meshes, &mut materials);
    }
    spawn_nemi(&mut commands, &gltfs, &assets, *layout, &items, &npcs);
    if !journal.has_occurred(crate::quest::QuestAction::RecoveredCore) {
        spawn_core(&mut commands, &gltfs, &assets, *layout);
    }
    spawn_beacon(
        &mut commands,
        &mut meshes,
        &mut materials,
        *layout,
        journal.beacon_powered(),
    );
    spawn_lights(&mut commands, *layout);
    commands.trigger(crate::quest::SpawnBeaconLens(layout.beacon()));
}

fn spawn_outpost(
    commands: &mut Commands,
    gltfs: &Assets<Gltf>,
    outpost: &(Handle<Gltf>, Handle<Gltf>),
) {
    spawn_static_scenes(
        commands,
        gltfs,
        outpost,
        ("Outpost visuals", "Outpost collision"),
        Vec3::ZERO,
    );
    commands.spawn((
        SessionEntity,
        CheckpointBed(STARTING_TENT_BED),
        Name::new("Starting tent bed"),
        // The interaction point sits just above the mattress on its aisle side.
        Transform::from_xyz(9.45, -0.12, -4.40),
    ));
    spawn_outpost_lights(commands);
}

pub(crate) fn spawn_outpost_lights(commands: &mut Commands) {
    commands.spawn((
        SessionEntity,
        Name::new("Starting tent lantern"),
        PointLight {
            color: Color::srgb(1.0, 0.57, 0.28),
            intensity: 7_500.0,
            range: 6.0,
            ..default()
        },
        Transform::from_xyz(7.82, 0.32, -4.50),
    ));
    crate::crossing::village::light_homes(commands);
    for x in [-36.55, -23.45] {
        commands.spawn((
            SessionEntity,
            Name::new("Perimeter gate lamp"),
            PointLight {
                color: Color::srgb(1.0, 0.53, 0.22),
                intensity: 32_000.0,
                range: 16.0,
                ..default()
            },
            Transform::from_xyz(x, 3.6, 23.5),
        ));
    }
    commands.spawn((
        SessionEntity,
        Name::new("Perimeter gate skylight"),
        PointLight {
            color: Color::srgb(0.42, 0.60, 0.88),
            intensity: 55_000.0,
            range: 24.0,
            ..default()
        },
        Transform::from_xyz(-30.0, 7.0, 20.0),
    ));
}

fn spawn_player(
    commands: &mut Commands,
    gltfs: &Assets<Gltf>,
    assets: &GameAssets,
    area: Area,
    arrival: Vec3,
    progress: &SavedProgress,
    skills: &Skills,
    meal: crate::food::Meal,
    experience: Experience,
    scrip: crate::trading::Scrip,
    player_name: crate::player::PlayerName,
    loadout: (crate::inventory::Inventory, crate::equipment::Equipment),
    known_powers: crate::powers::KnownPowers,
    equipped_consumable: crate::inventory::EquippedConsumable,
    known_recipes: crate::crafting::KnownRecipes,
    discovered_locations: crate::experience::DiscoveredLocations,
    background: Option<BackgroundId>,
) {
    let character = gltfs
        .get(&assets.character)
        .expect("the validated character glTF must remain loaded when spawning the world")
        .scenes[0]
        .clone();
    // An interior arrival seeds the fall-recovery pose the way a transfer
    // landing does; grounding adjusts the height once the Area is ready.
    let mut player_state = Player::default();
    player_state.area = area;
    if area != Area::Surface {
        player_state.interior_ground = Some(Transform::from_translation(arrival));
    }
    // An empty-handed player starts holstered and draws fists with the
    // Holster binding; an armed loadout keeps the drawn spawn stance.
    // Stance stays transient and is never saved.
    let start_holstered = crate::weapon::hands_empty(&loadout.1);
    let mut player = commands.spawn((
        SessionEntity,
        Name::new("Player"),
        player_state,
        player_name,
        Visibility::default(),
        RigidBody::Kinematic,
        CustomPositionIntegration,
        Collider::capsule(PLAYER_COLLIDER_RADIUS, PLAYER_COLLIDER_LENGTH),
        Transform::from_translation(arrival),
        progress.player_components(meal, skills),
        experience,
        scrip,
        loadout,
        (known_powers, equipped_consumable, known_recipes),
        discovered_locations,
    ));
    player.insert((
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
    ));
    if start_holstered {
        player.insert(crate::weapon::WeaponStance::Holstered);
    }
    if let Some(id) = background {
        player.insert(id);
    }
    // The player is the neutral reference every profile is measured
    // against: native scale and the original materials, bound through the
    // same appearance path as the NPCs.
    let appearance = NpcAppearance::default();
    player.with_children(|parent| {
        parent
            .spawn((
                ActorVisual::Player,
                PendingScene,
                WorldAssetRoot(character),
                Transform::from_xyz(0.0, -0.9, 0.0).with_scale(Vec3::splat(appearance.scale())),
                appearance,
            ))
            .observe(scene_ready)
            .observe(super::sole_contact::bind)
            .observe(bind_actor_animation)
            .observe(bind_equipment_attachments)
            .observe(bind_actor_appearance);
    });
}

fn spawn_nemi(
    commands: &mut Commands,
    gltfs: &Assets<Gltf>,
    assets: &GameAssets,
    layout: WorldLayout,
    items: &Items,
    npcs: &Npcs,
) {
    let character = gltfs
        .get(&assets.character)
        .expect("the validated character rig must remain loaded")
        .scenes[0]
        .clone();
    let (ranks, inventory, equipment) = npcs.loadout(NpcId::Nemi, items);
    let appearance = npcs.appearance(NpcId::Nemi);
    commands
        .spawn((
            SessionEntity,
            Name::new("Keeper Nemi"),
            nemi::speaker(),
            Nemi,
            NpcId::Nemi,
            ranks.actor_components(),
            (
                inventory,
                equipment,
                crate::weapon::WeaponStance::Holstered,
                crate::weapon::WeaponAttack::default(),
                crate::player::NpcGait::default(),
            ),
            Transform::from_translation(layout.keeper() + Vec3::Y * nemi::GROUND_OFFSET)
                .with_rotation(Quat::from_rotation_y(0.5)),
            Visibility::default(),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::capsule(0.38, 1.3),
            StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
            ActorStatuses::default(),
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    ActorVisual::Npc,
                    PendingScene,
                    WorldAssetRoot(character),
                    // Scale lives on the visual child only, so the actor's
                    // collider and restored poses never change size.
                    Transform::from_xyz(0.0, -0.9, 0.0).with_scale(Vec3::splat(appearance.scale())),
                    appearance,
                ))
                .observe(scene_ready)
                .observe(bind_actor_animation)
                .observe(bind_equipment_attachments)
                .observe(bind_actor_appearance);
        });
}

fn spawn_core(
    commands: &mut Commands,
    gltfs: &Assets<Gltf>,
    assets: &GameAssets,
    layout: WorldLayout,
) {
    commands
        .spawn((
            SessionEntity,
            Name::new("Power core"),
            Target::Core,
            PendingScene,
            WorldAssetRoot(
                gltfs
                    .get(&assets.core)
                    .expect(
                        "the validated beacon core glTF must remain loaded when spawning the world",
                    )
                    .scenes[0]
                    .clone(),
            ),
            Transform::from_translation(layout.core()),
        ))
        .observe(scene_ready);
}

fn spawn_beacon(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    layout: WorldLayout,
    powered: bool,
) {
    commands.spawn((
        SessionEntity,
        Beacon,
        PointLight {
            color: Color::srgb(0.2, 0.85, 1.0),
            intensity: crate::quest::beacon_intensity(powered),
            range: 45.0,
            ..default()
        },
        Transform::from_translation(layout.beacon()),
    ));
    let socket_offset = if layout == WorldLayout::Campaign {
        3.0
    } else {
        -2.0
    };
    commands
        .spawn((
            SessionEntity,
            Name::new("Beacon core socket"),
            Target::BeaconSocket,
            Transform::from_translation(layout.beacon().with_y(0.5) + Vec3::Z * socket_offset),
            Mesh3d(meshes.add(Cuboid::new(0.65, 0.60, 0.50))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(0.14, 0.22, 0.27),
                metallic: 0.7,
                ..default()
            })),
        ))
        .with_child((
            Mesh3d(meshes.add(Torus::new(0.12, 0.20))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(0.18, 0.62, 0.68),
                emissive: LinearRgba::rgb(0.02, 0.30, 0.38),
                ..default()
            })),
            Transform::from_xyz(0.0, 0.31, 0.0),
        ));
}

pub(crate) fn spawn_lights(commands: &mut Commands, layout: WorldLayout) {
    commands.spawn((
        SessionEntity,
        DirectionalLight {
            illuminance: 560.0,
            color: Color::srgb(0.82, 0.89, 0.95),
            shadow_maps_enabled: true,
            contact_shadows_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.64, 0.74, 0.0)),
    ));
    // Grazing light from the aurora separates profiles inside the key light's
    // shadow. Only the key needs a cascade of shadow maps.
    commands.spawn((
        SessionEntity,
        Name::new("Aurora fill"),
        DirectionalLight {
            illuminance: 145.0,
            color: Color::srgb(0.56, 0.83, 0.80),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-0.85, 0.18, -0.52).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    for (position, color, intensity, range) in [
        (
            Vec3::new(-7.0, 3.0, 2.0),
            Color::srgb(1.0, 0.63, 0.33),
            52000.0,
            13.0,
        ),
        (
            if layout == WorldLayout::Campaign {
                Vec3::new(4.5, 3.0, -1.5)
            } else {
                Vec3::new(8.0, 3.0, -2.0)
            },
            Color::srgb(1.0, 0.63, 0.33),
            52000.0,
            13.0,
        ),
        (
            Vec3::new(0.0, 4.5, -117.0),
            Color::srgb(0.15, 0.8, 1.0),
            40000.0,
            20.0,
        ),
    ] {
        if layout == WorldLayout::SmokeArena && position.z < -20.0 {
            continue;
        }
        commands.spawn((
            SessionEntity,
            PointLight {
                color,
                intensity,
                range,
                ..default()
            },
            Transform::from_translation(position),
        ));
    }
}

/// A fixture's origin is the center of its luminous glass. Keep the spill
/// local to each landmark so the route between them still falls into shadow.
fn fixture_light(name: &str) -> Option<PointLight> {
    // Blender numbers repeated objects with a .001 suffix.
    let base = name.split('.').next()?;
    let cyan = Color::srgb(0.36, 0.93, 0.88);
    let amber = Color::srgb(1.0, 0.57, 0.24);
    let (color, intensity, range) = match base {
        "Waystone lamp" => (cyan, 85_000.0, 7.0),
        "Crossing waystone glass" => (cyan, 26_000.0, 5.0),
        "Cave spar glow" => (cyan, 54_000.0, 9.0),
        "Roost glow" => (Color::srgb(0.56, 0.74, 1.0), 65_000.0, 10.0),
        "Overlook marker" | "Cairn lamp" => (cyan, 48_000.0, 6.0),
        "Inn hall lamp" => (amber, 40_000.0, 8.0),
        "Guest light strip"
        | "Survey light strip"
        | "Keeper light strip"
        | "Storeroom light strip" => (amber, 36_000.0, 5.0),
        "Inn door lamp" => (amber, 38_000.0, 6.0),
        "Training trim watch lamp" => (amber, 24_000.0, 6.0),
        hatch if hatch.starts_with("Village trim ") && hatch.ends_with(" hatch tracer") => {
            (amber, 31_000.0, 5.0)
        }
        _ => return None,
    };
    Some(PointLight {
        color,
        intensity,
        range,
        shadow_maps_enabled: false,
        ..default()
    })
}

/// Bind lights to the imported nodes so they follow placement edits and
/// despawn with their area. Both Charon and the panorama bypass terrain fog.
pub(crate) fn configure_scene_lighting(
    mut commands: Commands,
    meshes: Query<(Entity, &MeshMaterial3d<StandardMaterial>, &ChildOf), Added<Mesh3d>>,
    names: Query<&Name>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, material, parent) in &meshes {
        let Ok(name) = names.get(parent.parent()) else {
            continue;
        };
        if let Some(light) = fixture_light(name.as_str()) {
            commands.entity(parent.parent()).insert(light);
            continue;
        }
        let unlit = match name.as_str() {
            "Charon" => false,
            "Polar night" => true,
            _ => continue,
        };
        commands.entity(entity).insert(bevy::light::NotShadowCaster);
        if let Some(mut material) = materials.get_mut(material) {
            material.fog_enabled = false;
            material.unlit = unlit;
        }
    }
}

// Resolve support against the loaded collision scene once, before play starts.
// Running this on resume would incorrectly teleport a player paused mid-jump.
fn ground_spawned_models(
    spatial: SpatialQuery,
    scope: Res<super::GroundingArea>,
    colliders: Query<(Entity, Option<&super::AreaMember>), With<Collider>>,
    layout: Res<WorldLayout>,
    mut actors: Query<
        (
            Entity,
            &mut Transform,
            Option<&Target>,
            Has<Nemi>,
            Option<&super::AreaMember>,
        ),
        (
            Or<(With<Player>, With<Target>, With<Nemi>)>,
            Without<Beacon>,
        ),
    >,
    mut beacons: Query<(&mut Transform, &super::AreaMember), With<Beacon>>,
    nodes: Query<(&Name, &GlobalTransform, &super::AreaMember)>,
) {
    for (entity, mut transform, target, is_nemi, owner) in &mut actors {
        if !owner.map_or(scope.player, |owner| scope.owns(owner)) {
            continue;
        }
        // The new-game position is inside the shelter, below its roof.
        let origin = if target.is_none() && !is_nemi && *layout == WorldLayout::Campaign {
            transform.translation
        } else {
            transform.translation + Vec3::Y * 3.0
        };
        if let Some(hit) = spatial.cast_ray(
            origin,
            Dir3::NEG_Y,
            20.0,
            true,
            &SpatialQueryFilter::from_excluded_entities(
                [entity]
                    .into_iter()
                    .chain(scope.exclude_other_colliders(colliders.iter())),
            ),
        ) {
            let support = origin.y - hit.distance;
            let offset = match target {
                None if is_nemi => nemi::GROUND_OFFSET,
                Some(Target::Core) => 0.445,
                Some(Target::BeaconSocket) => 0.30,
                None => PLAYER_GROUND_OFFSET,
            };
            transform.translation.y = support + offset;
        }
    }
    if let Some((_, spindle, _)) = nodes
        .iter()
        .find(|(name, _, owner)| scope.owns(owner) && name.as_str() == "Beacon spindle")
    {
        for (mut transform, owner) in &mut beacons {
            if scope.owns(owner) {
                transform.translation = spindle.translation() + Vec3::Y * 3.5;
            }
        }
    }
}
