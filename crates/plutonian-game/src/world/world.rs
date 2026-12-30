use crate::{
    appearance::bind_actor_appearance,
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    config::DirectionalShadowQuality,
    content::{
        ActorCapability, ActorKind, Areas, BackgroundId, Backgrounds, Items, NpcId, Npcs, Powers,
        Recipes, Skills,
    },
    equipment::bind_equipment_attachments,
    experience::Experience,
    interaction::Target,
    inventory::ItemKind,
    loading::{GameAssets, PendingScene, scene_ready},
    nemi::{self, Nemi},
    player::{
        ActorVisual, CharacterProgress, PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET,
        PLUTONIAN_COLLIDER_RADIUS_M, Player, SavedProgress, bind_actor_animation,
    },
    quest::Beacon,
    save::{CheckpointOrigin, RunSave, STARTING_TENT_BED, checkpoint_origin},
    skills::SkillRanks,
    statuses::{ActorStatuses, StatusProfile},
};
use avian3d::prelude::*;
use bevy::{
    gltf::Gltf,
    light::{CascadeShadowConfig, CascadeShadowConfigBuilder},
    prelude::*,
};
use std::time::Instant;

/// Selects the world content and spawn configuration for the session.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorldLayout {
    #[default]
    Campaign,
    SmokeArena,
}

impl WorldLayout {
    pub fn start(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(4.0, 0.5, 8.0),
            Self::SmokeArena => Vec3::Y * PLAYER_GROUND_OFFSET,
        }
    }
    /// Loading and spawning must agree on the destination. The arena has no beds.
    pub(crate) fn session_origin(self, areas: &Areas, run: &RunSave) -> CheckpointOrigin {
        match self {
            Self::Campaign => {
                let bed = run
                    .checkpoint()
                    .map_or(STARTING_TENT_BED, |save| save.player.checkpoint_bed);
                checkpoint_origin(areas, bed)
                    .expect("the tent bed is required and saved beds are validated")
            }
            Self::SmokeArena => CheckpointOrigin {
                area: AreaId::default(),
                arrival: self.start(),
            },
        }
    }

    /// Where a new session puts the player.
    pub fn initial_spawn(self, areas: &Areas) -> Vec3 {
        self.session_origin(areas, &RunSave::default()).arrival
    }
    pub fn keeper(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(3.0, -0.95, -2.2),
            Self::SmokeArena => Vec3::new(-4.0, 0.0, 5.0),
        }
    }
    pub fn core(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(146.0, 18.5, -229.0),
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
/// The Area catalog decides which Areas exist; this re-export keeps the
/// world module's vocabulary (`crate::world::AreaId`).
pub use crate::content::AreaId;

pub struct WorldPlugin;
/// A world-session root that is despawned when starting or restoring a run.
#[derive(Component)]
pub struct SessionEntity;

/// Identifies the active desktop smoke run, when one is in progress.
#[derive(Resource)]
pub struct SmokeRun(pub Instant);

pub const ARENA_BOULDER_SITES: [Vec3; 2] = [Vec3::new(2.5, 0.0, -2.0), Vec3::new(2.5, 0.0, 2.0)];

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

pub const ARENA_WALL: Vec3 = Vec3::new(0.0, 1.0, 9.0);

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
        super::AreaTerrain,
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
        super::AreaTerrain,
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
        super::lighting::install(app);
        super::sole_contact::install(app);
        super::ambient::install(app);
        app.init_resource::<WorldLayout>()
            .add_observer(spawn_world)
            .add_observer(spawn_checkpoint_beds)
            .add_observer(spawn_surface)
            .add_observer(super::area_point_lights::spawn_area_point_lights)
            .add_plugins((
                super::AreaInstancesPlugin,
                super::transfer::TransferPlugin,
                crate::navigation::NavigationPlugin,
            ))
            .init_resource::<DirectionalShadowPreference>()
            .add_systems(
                Update,
                (
                    configure_scene_lighting,
                    super::filter_relief_maps,
                    apply_directional_shadows,
                ),
            )
            .add_systems(super::GroundArea, ground_spawned_models);
    }
}

/// Spawn checkpoint beds from the catalog for the Area currently being built.
///
/// Beds are world content, not pickup seeds, so restoring an absent Area still
/// creates them. `SessionEntity` lets the active `BuildingArea` observer attach
/// its `AreaMember` relationship and remove the bed with that build.
fn spawn_checkpoint_beds(
    event: On<super::SpawnAreaContent>,
    areas: Res<Areas>,
    layout: Res<WorldLayout>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let Some(definition) = areas.get(event.area) else {
        return;
    };
    for bed in &definition.beds {
        let Some(resolved) = areas.bed(bed.id) else {
            continue;
        };
        if resolved.area != event.area {
            continue;
        }
        commands.spawn((
            SessionEntity,
            crate::save::CheckpointBed(bed.id),
            Name::new(resolved.name.to_owned()),
            Transform::from_translation(Vec3::from_array(resolved.anchor)),
        ));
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
    new_appearance: Res<crate::player::NewAppearance>,
    (items, areas): (Res<Items>, Res<Areas>),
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
        .and_then(|save| save.player.background)
        .or(new_background.0);
    // A fresh outpost run with a chosen background spawns that background's
    // starting state; the arena keeps its fixed baseline either way.
    let starting = (checkpoint.is_none() && *layout == WorldLayout::Campaign)
        .then(|| {
            new_background.0.map(|id| {
                crate::content::build_starting_state(&backgrounds, id, &items, &powers, &recipes)
            })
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
        |save| &save.player.progression,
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
            save.player.discovered_locations.clone()
        });
    let mut visited_areas = run
        .checkpoint()
        .map_or_else(crate::experience::VisitedAreas::default, |save| {
            save.player.visited_areas.clone()
        });
    let known_recipes = run.checkpoint().map_or_else(
        || {
            starting
                .as_ref()
                .map_or_else(crate::crafting::KnownRecipes::default, |start| {
                    start.recipes.clone()
                })
        },
        |save| save.player.recipes.clone(),
    );
    let origin = layout.session_origin(&areas, &run);
    visited_areas.enter(origin.area);
    spawn_player(
        &mut commands,
        &gltfs,
        &assets,
        origin.area,
        origin.arrival,
        progress,
        &skills,
        checkpoint.map(|save| save.player.meal).unwrap_or_default(),
        experience,
        scrip,
        crate::player::PlayerName(run.checkpoint().map_or_else(
            || new_name.0.clone(),
            |save| save.player.player_name.clone(),
        )),
        run.checkpoint()
            .map(|save| save.player_loadout())
            .unwrap_or_else(|| {
                starting.as_ref().map_or_else(Default::default, |start| {
                    (start.inventory.clone(), start.equipment.clone())
                })
            }),
        (
            known_powers,
            crate::inventory::EquippedConsumable::from_checkpoint(
                checkpoint.and_then(|save| save.gear.equipped_consumable),
            ),
            known_recipes,
            checkpoint.map(|save| save.gear.lantern).unwrap_or_default(),
        ),
        (discovered_locations, visited_areas),
        background,
        checkpoint
            .map(|save| save.player.order_rank)
            .unwrap_or_default(),
        checkpoint.map_or_else(
            || new_appearance.0.clone(),
            |save| save.player.appearance.clone(),
        ),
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
    if event.area != AreaId::NivalisBasin {
        return;
    }
    if assets.area_scenes(AreaId::NivalisBasin).is_some() {
        spawn_outpost_lights(&mut commands);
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
    if *layout == WorldLayout::Campaign {
        spawn_surface_point_lights(&mut commands, *layout);
    } else {
        spawn_lights(&mut commands, *layout);
    }
    commands.trigger(crate::quest::SpawnBeaconLens(layout.beacon()));
}

pub fn spawn_outpost_lights(commands: &mut Commands) {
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
    area: AreaId,
    arrival: Vec3,
    progress: &SavedProgress,
    skills: &Skills,
    meal: crate::food::Meal,
    experience: Experience,
    scrip: crate::trading::Scrip,
    player_name: crate::player::PlayerName,
    loadout: (crate::inventory::Inventory, crate::equipment::Equipment),
    (known_powers, equipped_consumable, known_recipes, lantern): (
        crate::powers::KnownPowers,
        crate::inventory::EquippedConsumable,
        crate::crafting::KnownRecipes,
        crate::lantern::LanternState,
    ),
    exploration: (
        crate::experience::DiscoveredLocations,
        crate::experience::VisitedAreas,
    ),
    background: Option<BackgroundId>,
    order_rank: crate::order::OrderRank,
    look: crate::player::PlayerAppearance,
) {
    let character = gltfs
        .get(&assets.character)
        .expect("the validated character glTF must remain loaded when spawning the world")
        .scenes[0]
        .clone();
    // An arrival away from the starting Area seeds the fall-recovery pose the way a transfer
    // landing does; grounding adjusts the height once the Area is ready.
    let mut player_state = Player::default();
    player_state.area = area;
    player_state.area_entry_pose = Some(Transform::from_translation(arrival));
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
        Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
        Transform::from_translation(arrival),
        progress.player_components(meal, skills),
        experience,
        scrip,
        loadout,
        (known_powers, equipped_consumable, known_recipes, lantern),
        exploration,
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
    // Bound through the same appearance path as the NPCs. As with them,
    // scale lives on the visual child only.
    let appearance = look.profile().clone();
    player.insert((look, order_rank));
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
            .observe(crate::lantern::bind_lantern_attachment)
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
    let mut keeper = commands.spawn((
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
        Transform::from_translation(layout.keeper()).with_rotation(Quat::from_rotation_y(0.5)),
        Visibility::default(),
        RigidBody::Kinematic,
        CustomPositionIntegration,
        nemi::collider(),
        StatusProfile::new(ActorKind::Npc, [ActorCapability::Movement]),
        ActorStatuses::default(),
    ));
    npcs.hit_behaviors(NpcId::Nemi).insert_into(&mut keeper);
    keeper.with_children(|parent| {
        parent
            .spawn((
                ActorVisual::Npc,
                PendingScene,
                WorldAssetRoot(character),
                // Scale lives on the visual child only, so the actor's
                // collider and restored poses never change size.
                Transform::default().with_scale(Vec3::splat(appearance.scale())),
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

/// Marks the open-sky key light whose shadow configuration follows
/// [`DirectionalShadowPreference`]. The aurora fill, local lights, and
/// interior lights carry no marker and are never retuned by the preference.
#[derive(Component)]
pub struct SurfaceKeyLight;

/// Saved player directional shadow quality.
/// `SettingsPlugin` loads this from `config.toml` and updates it when changed;
/// [`apply_directional_shadows`] mirrors it onto the [`SurfaceKeyLight`].
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectionalShadowPreference(pub DirectionalShadowQuality);

/// Cascade count for the Low directional shadow quality: one fewer cascade
/// than the default configuration, over a shorter maximum distance.
pub const LOW_SHADOW_CASCADES: usize = 3;

/// Maximum shadow distance in metres for the Low directional shadow quality.
pub const LOW_SHADOW_MAX_DISTANCE_M: f32 = 90.0;

/// Whether the quality runs shadow maps and contact shadows on the key light.
/// Off disables both while keeping the light's illumination;
/// Low and High keep both.
pub const fn directional_shadow_flags(quality: DirectionalShadowQuality) -> (bool, bool) {
    match quality {
        DirectionalShadowQuality::Off => (false, false),
        DirectionalShadowQuality::Low | DirectionalShadowQuality::High => (true, true),
    }
}

/// The cascade configuration a quality selects: the renderer's default
/// cascades for Off (unused while maps are off) and High, and three
/// cascades over [`LOW_SHADOW_MAX_DISTANCE_M`] for Low.
pub fn cascade_for_quality(quality: DirectionalShadowQuality) -> CascadeShadowConfig {
    match quality {
        DirectionalShadowQuality::Low => CascadeShadowConfigBuilder {
            num_cascades: LOW_SHADOW_CASCADES,
            maximum_distance: LOW_SHADOW_MAX_DISTANCE_M,
            ..default()
        }
        .into(),
        DirectionalShadowQuality::Off | DirectionalShadowQuality::High => {
            CascadeShadowConfig::default()
        }
    }
}

/// Field-wise equality for [`CascadeShadowConfig`], which derives no `PartialEq`.
pub fn cascade_eq(left: &CascadeShadowConfig, right: &CascadeShadowConfig) -> bool {
    left.bounds == right.bounds
        && left.overlap_proportion == right.overlap_proportion
        && left.minimum_distance == right.minimum_distance
}

/// Applies or removes shadow maps and contact shadows on the surface key
/// light only, from [`DirectionalShadowPreference`], and retunes its
/// cascades. Runs every frame but writes only when the light differs from
/// the saved quality, so a light spawned at the High defaults is corrected
/// on its first frame, a preference changed indoors takes effect when the
/// surface light next spawns, and idle frames write nothing. The desired
/// cascades allocate, so they are cached and rebuilt only when the quality
/// changes. The aurora fill and every unmarked light are never touched.
pub fn apply_directional_shadows(
    mut commands: Commands,
    preference: Option<Res<DirectionalShadowPreference>>,
    lights: Query<(Entity, &DirectionalLight, &CascadeShadowConfig), With<SurfaceKeyLight>>,
    mut cached_cascade: Local<Option<(DirectionalShadowQuality, CascadeShadowConfig)>>,
) {
    let quality = preference.map_or(DirectionalShadowQuality::default(), |preference| {
        preference.0
    });
    let (shadow_maps_enabled, contact_shadows_enabled) = directional_shadow_flags(quality);
    let (cached_quality, desired_cascade) =
        cached_cascade.get_or_insert_with(|| (quality, cascade_for_quality(quality)));
    if *cached_quality != quality {
        *cached_quality = quality;
        *desired_cascade = cascade_for_quality(quality);
    }
    for (entity, light, cascade) in &lights {
        let mut key_light = commands.entity(entity);
        if light.shadow_maps_enabled != shadow_maps_enabled
            || light.contact_shadows_enabled != contact_shadows_enabled
        {
            key_light.insert(DirectionalLight {
                shadow_maps_enabled,
                contact_shadows_enabled,
                ..*light
            });
        }
        if !cascade_eq(cascade, desired_cascade) {
            key_light.insert(desired_cascade.clone());
        }
    }
}

/// The key light and the aurora fill, shared by every Area under open sky.
pub(crate) fn spawn_sky_lights(commands: &mut Commands) {
    // The key light spawns at the High defaults; the directional-shadows
    // preference is applied on the next frame by `apply_directional_shadows`,
    // which keeps this spawn helper shared with the art preview unchanged.
    commands.spawn((
        SessionEntity,
        SurfaceKeyLight,
        DirectionalLight {
            illuminance: 560.0,
            color: Color::srgb(0.82, 0.89, 0.95),
            shadow_maps_enabled: true,
            contact_shadows_enabled: true,
            ..default()
        },
        CascadeShadowConfig::default(),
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
}

/// Spawn the standalone directional sky pair and Nivalis surface point lights.
/// Campaign outdoor Areas receive their directional pair from
/// [`sky::spawn_outdoor_sky`] instead.
pub fn spawn_lights(commands: &mut Commands, layout: WorldLayout) {
    spawn_sky_lights(commands);
    spawn_surface_point_lights(commands, layout);
}

/// Spawn Nivalis Basin's static courtyard point lights.
pub fn spawn_surface_point_lights(commands: &mut Commands, layout: WorldLayout) {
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

/// Marks a fixture parent node that already has its runtime light attached so
/// multi-primitive glTF nodes never spawn duplicate lights.
#[derive(Component)]
pub struct FixtureLightBound;

/// Runtime light attachment derived from an imported fixture node and its mesh bounds.
pub(crate) enum FixtureLightSpec {
    Point(PointLight),
    Rect {
        light: bevy::light::RectLight,
        local_offset: Vec3,
        rotation: Quat,
    },
}

/// A fixture's origin is the center of its luminous glass. Keep the spill
/// local to each landmark so the route between them still falls into shadow.
/// Broad Crossing Inn windows and ceiling strips use one-sided [`bevy::light::RectLight`]
/// emitters sized from the imported mesh bounds so light stays on the emitting side.
fn fixture_spec(
    name: &str,
    mesh_size: Vec3,
) -> Option<(
    FixtureLightSpec,
    Option<super::lighting::InnFixtureProximity>,
)> {
    use super::lighting::InnFixtureProximity;
    // Blender numbers repeated objects with a .001 suffix.
    let base = name.split('.').next()?;
    let half = mesh_size * 0.5;
    let cyan = Color::srgb(0.36, 0.93, 0.88);
    let amber = Color::srgb(1.0, 0.57, 0.24);
    let violet = Color::srgb(0.56, 0.44, 1.0);
    let ember = Color::srgb(1.0, 0.30, 0.12);
    let spec = match base {
        "Inn amber pane" => (
            FixtureLightSpec::Rect {
                light: bevy::light::RectLight {
                    color: Color::srgb(1.0, 0.56, 0.20),
                    intensity: 18_000.0,
                    range: 14.0,
                    width: mesh_size.x.max(0.1),
                    height: mesh_size.y.max(0.1),
                },
                local_offset: Vec3::new(0.0, 0.0, -(half.z + 0.03)),
                rotation: Quat::IDENTITY,
            },
            Some(InnFixtureProximity::Exterior),
        ),
        "Storeroom amber pane" => (
            FixtureLightSpec::Rect {
                light: bevy::light::RectLight {
                    color: Color::srgb(1.0, 0.56, 0.20),
                    intensity: 20_000.0,
                    range: 12.0,
                    width: mesh_size.x.max(0.1),
                    height: mesh_size.y.max(0.1),
                },
                local_offset: Vec3::new(0.0, 0.0, -(half.z + 0.03)),
                rotation: Quat::IDENTITY,
            },
            Some(InnFixtureProximity::Exterior),
        ),
        "Inn hall lamp" => {
            // Bedroom ceiling strips are narrower (1.2 m); tighten range to keep
            // adjacent bedrooms distinct without bleeding across thin partitions.
            let (intensity, range) = if mesh_size.x <= 1.25 {
                (14_000.0, 6.4)
            } else {
                (18_000.0, 7.6)
            };
            (
                FixtureLightSpec::Rect {
                    light: bevy::light::RectLight {
                        color: amber,
                        intensity,
                        range,
                        width: mesh_size.x.max(0.1),
                        height: mesh_size.z.max(0.1),
                    },
                    local_offset: Vec3::new(0.0, -(half.y + 0.03), 0.0),
                    rotation: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                },
                Some(InnFixtureProximity::Interior),
            )
        }
        "Inn door lamp" => (
            FixtureLightSpec::Rect {
                light: bevy::light::RectLight {
                    color: Color::srgb(1.0, 0.56, 0.22),
                    intensity: 42_000.0,
                    range: 12.0,
                    width: mesh_size.x.max(0.1),
                    height: mesh_size.y.max(0.1),
                },
                local_offset: Vec3::new(0.0, -(half.y + 0.03), -(half.z + 0.04)),
                rotation: Quat::from_rotation_x(-0.85),
            },
            Some(InnFixtureProximity::Exterior),
        ),
        "Guest light strip"
        | "Survey light strip"
        | "Keeper light strip"
        | "Storeroom light strip" => (
            FixtureLightSpec::Point(PointLight {
                color: amber,
                intensity: 24_000.0,
                range: 4.5,
                radius: 0.32,
                shadow_maps_enabled: false,
                ..default()
            }),
            Some(InnFixtureProximity::Interior),
        ),
        _ => {
            let (color, intensity, range) = match base {
                "Waystone lamp" => (cyan, 85_000.0, 7.0),
                "Crossing waystone glass" => (cyan, 26_000.0, 5.0),
                "Cave spar glow" => (cyan, 54_000.0, 9.0),
                "Gallery spar glow" => (cyan, 8_000.0, 5.0),
                "Overlook marker" | "Cairn lamp" => (cyan, 48_000.0, 6.0),
                "Training trim watch lamp" => (amber, 24_000.0, 6.0),
                "Abbey cairn ember" => (amber, 22_000.0, 7.0),
                "Fellow cairn chip" => (cyan, 9_000.0, 5.0),
                "Abbey lamp" => (amber, 52_000.0, 10.5),
                "Abbey spire lamp" => (amber, 60_000.0, 14.0),
                "Clan focus shard" => (violet, 12_000.0, 7.0),
                "Trapper camp lamp" => (amber, 58_000.0, 13.0),
                "Burrow pitch glow" => (ember, 30_000.0, 9.0),
                "Snare rig core" => (violet, 130_000.0, 22.0),
                "Snare rig embers" => (ember, 16_000.0, 7.0),
                "Ilo tent lamp" => (amber, 42_000.0, 16.0),
                hatch if hatch.starts_with("Village trim ") && hatch.ends_with(" hatch tracer") => {
                    (amber, 31_000.0, 5.0)
                }
                _ => return None,
            };
            (
                FixtureLightSpec::Point(PointLight {
                    color,
                    intensity,
                    range,
                    shadow_maps_enabled: false,
                    ..default()
                }),
                None,
            )
        }
    };
    Some(spec)
}

/// The light of a working roadside waystone, shared with repaired ones.
pub(crate) fn crossing_waystone_light() -> PointLight {
    fixture_spec("Crossing waystone glass", Vec3::ONE)
        .and_then(|(spec, _)| match spec {
            FixtureLightSpec::Point(light) => Some(light),
            FixtureLightSpec::Rect { .. } => None,
        })
        .expect("roadside waystones are point light fixtures")
}

/// Bind lights to the imported nodes so they follow placement edits and
/// despawn with their area. Both Charon and the panorama bypass terrain fog.
pub fn configure_scene_lighting(
    mut commands: Commands,
    meshes: Query<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>, &ChildOf), Added<Mesh3d>>,
    bound: Query<(), With<FixtureLightBound>>,
    owners: Query<&super::AreaMember>,
    names: Query<&Name>,
    mesh_assets: Res<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    use bevy::camera::primitives::MeshAabb;

    let mut newly_bound = bevy::ecs::entity::EntityHashSet::default();
    for (entity, mesh, material, parent) in &meshes {
        let parent_entity = parent.parent();
        let Ok(name) = names.get(parent_entity) else {
            continue;
        };
        let mesh_size = mesh_assets
            .get(&mesh.0)
            .and_then(MeshAabb::get_aabb)
            .map_or(Vec3::ONE, |aabb| Vec3::from(aabb.half_extents) * 2.0);
        if let Some((spec, proximity)) = fixture_spec(name.as_str(), mesh_size) {
            if bound.contains(parent_entity) || !newly_bound.insert(parent_entity) {
                continue;
            }
            let mut fixture = commands.entity(parent_entity);
            fixture.insert(FixtureLightBound);
            if let Some(proximity) = proximity {
                fixture.insert(proximity);
            }
            if name.as_str().split('.').next() == Some("Inn door lamp") {
                fixture.insert(super::lighting::InnDoorway);
            }
            match spec {
                FixtureLightSpec::Point(light) => {
                    fixture.insert(light);
                }
                FixtureLightSpec::Rect {
                    light,
                    local_offset,
                    rotation,
                } => {
                    let owner = owners.get(parent_entity).copied().ok();
                    let mut emitter = commands.spawn((
                        ChildOf(parent_entity),
                        light,
                        Transform::from_translation(local_offset).with_rotation(rotation),
                        Visibility::default(),
                    ));
                    if let Some(owner) = owner {
                        emitter.insert(owner);
                    }
                }
            }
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
            Has<Player>,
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
    for (entity, mut transform, target, is_player, owner) in &mut actors {
        if !owner.map_or(scope.player, |owner| scope.owns(owner)) {
            continue;
        }
        // The new-game position is inside the shelter, below its roof.
        let origin = if target.is_none() && is_player && *layout == WorldLayout::Campaign {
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
                Some(Target::Core) => 0.445,
                Some(Target::BeaconSocket) => 0.30,
                // The player's origin sits above the floor; feet-origin
                // actors (Nemi, the villagers) rest on the support.
                None if is_player => PLAYER_GROUND_OFFSET,
                None => 0.0,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{AreaMember, lighting::InnFixtureProximity};
    use bevy::light::RectLight;

    #[test]
    fn catalog_beds_spawn_for_campaign_even_without_pickup_seeds() {
        let id = crate::content::ContentId::new("test_catalog_bed");
        let mut areas = crate::content::test_areas();
        let definition = areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::NivalisBasin)
            .expect("Nivalis Basin definition");
        definition.beds.push(crate::content::BedDefinition {
            id,
            name: "Test catalog bed".to_owned(),
            anchor_local: [2.0, 3.0, 4.0],
            arrival_offset: [1.0, 0.0, 0.0],
        });
        let expected = areas.bed(id).expect("test bed resolves");
        let expected_name = expected.name.to_owned();
        let expected_anchor = expected.anchor;

        let mut app = App::new();
        app.insert_resource(areas)
            .insert_resource(WorldLayout::Campaign)
            .add_observer(spawn_checkpoint_beds);
        app.world_mut().trigger(crate::world::SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: false,
        });
        app.world_mut().flush();

        let mut query = app
            .world_mut()
            .query::<(Entity, &crate::save::CheckpointBed, &Name, &Transform)>();
        let spawned: Vec<_> = query
            .iter(app.world())
            .filter(|(_, checkpoint, _, _)| checkpoint.0 == id)
            .collect();
        assert_eq!(spawned.len(), 1);
        let (entity, _, name, transform) = spawned[0];
        assert_eq!(name.as_str(), expected_name);
        assert_eq!(transform.translation, Vec3::from_array(expected_anchor));
        assert!(app.world().get::<SessionEntity>(entity).is_some());
    }

    #[test]
    fn smoke_arena_does_not_spawn_campaign_beds() {
        let mut app = App::new();
        app.insert_resource(crate::content::test_areas())
            .insert_resource(WorldLayout::SmokeArena)
            .add_observer(spawn_checkpoint_beds);
        app.world_mut().trigger(crate::world::SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: true,
        });
        app.world_mut().flush();

        assert_eq!(
            app.world_mut()
                .query::<&crate::save::CheckpointBed>()
                .iter(app.world())
                .count(),
            0
        );
    }

    fn bind_test_fixture(
        app: &mut App,
        name: &str,
        size: Vec3,
        primitives: usize,
        owner: Option<AreaMember>,
    ) -> Entity {
        let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
        let mesh = meshes.add(Cuboid::from_size(size));
        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let mat = materials.add(StandardMaterial::default());
        let mut root = app.world_mut().spawn((Name::new(name.to_owned()),));
        if let Some(owner) = owner {
            root.insert(owner);
        }
        let parent = root.id();
        for _ in 0..primitives {
            app.world_mut().spawn((
                ChildOf(parent),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
            ));
        }
        app.update();
        parent
    }

    #[test]
    fn spawn_lights_marks_only_the_key_light_at_the_high_defaults() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Startup, |mut commands: Commands| {
                spawn_lights(&mut commands, WorldLayout::Campaign)
            });
        app.update();

        let mut marked = app
            .world_mut()
            .query_filtered::<(Entity, &DirectionalLight, &CascadeShadowConfig), With<SurfaceKeyLight>>();
        let mut marked_iter = marked.iter(app.world());
        let (key_entity, key_light, key_cascade) = marked_iter
            .next()
            .expect("spawn_lights marks exactly the surface key light");
        assert!(marked_iter.next().is_none(), "only one key light spawns");
        assert!(
            key_light.shadow_maps_enabled && key_light.contact_shadows_enabled,
            "the key light spawns at the High shadow defaults"
        );
        assert!(
            cascade_eq(key_cascade, &CascadeShadowConfig::default()),
            "the key light spawns with the default cascades"
        );

        // The aurora fill is a separate, unmarked light without shadow maps.
        let mut fills = app
            .world_mut()
            .query::<(Entity, &Name, &DirectionalLight)>();
        let (fill_entity, _, fill_light) = fills
            .iter(app.world())
            .find(|(_, name, _)| name.as_str() == "Aurora fill")
            .expect("spawn_lights spawns the aurora fill");
        assert!(
            !app.world()
                .entity(fill_entity)
                .contains::<SurfaceKeyLight>(),
            "the fill carries no key-light marker"
        );
        assert!(
            !fill_light.shadow_maps_enabled,
            "the fill casts no shadow maps"
        );
        assert_ne!(
            fill_entity, key_entity,
            "the fill is not the marked key light"
        );
    }

    #[test]
    fn configure_scene_lighting_binds_rect_and_point_lights_without_duplicates() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, configure_scene_lighting);
        let area_instance = app.world_mut().spawn_empty().id();
        let owner = AreaMember(area_instance);

        let pane = bind_test_fixture(
            &mut app,
            "Inn amber pane.001",
            Vec3::new(4.0, 0.23, 0.10),
            2,
            Some(owner),
        );
        let storeroom = bind_test_fixture(
            &mut app,
            "Storeroom amber pane",
            Vec3::new(3.6, 0.22, 0.08),
            1,
            Some(owner),
        );
        let hall_lamp = bind_test_fixture(
            &mut app,
            "Inn hall lamp",
            Vec3::new(1.6, 0.28, 0.60),
            2,
            Some(owner),
        );
        let bed_lamp = bind_test_fixture(
            &mut app,
            "Inn hall lamp.002",
            Vec3::new(1.2, 0.28, 0.60),
            1,
            Some(owner),
        );
        let door_lamp = bind_test_fixture(
            &mut app,
            "Inn door lamp",
            Vec3::new(1.8, 0.22, 0.20),
            1,
            Some(owner),
        );
        let guest_strip = bind_test_fixture(
            &mut app,
            "Guest light strip",
            Vec3::new(1.65, 0.09, 0.06),
            2,
            Some(owner),
        );
        let waystone = bind_test_fixture(
            &mut app,
            "Waystone lamp.001",
            Vec3::new(0.3, 0.4, 0.3),
            1,
            Some(owner),
        );
        let watch_lamp = bind_test_fixture(
            &mut app,
            "Training trim watch lamp",
            Vec3::new(0.2, 0.2, 0.2),
            1,
            Some(owner),
        );
        let sky = bind_test_fixture(&mut app, "Polar night", Vec3::ONE, 1, None);
        let charon = bind_test_fixture(&mut app, "Charon", Vec3::ONE, 1, None);

        let world = app.world_mut();
        let rect_children = |parent: Entity,
                             world: &mut World|
         -> Vec<(RectLight, Transform, Option<AreaMember>)> {
            world
                .query::<(&ChildOf, &RectLight, &Transform, Option<&AreaMember>)>()
                .iter(world)
                .filter_map(|(c, r, t, o)| (c.parent() == parent).then_some((*r, *t, o.copied())))
                .collect()
        };

        for (entity, expected_w, expected_h, expected_proximity) in [
            (pane, 4.0, 0.23, InnFixtureProximity::Exterior),
            (storeroom, 3.6, 0.22, InnFixtureProximity::Exterior),
            (hall_lamp, 1.6, 0.60, InnFixtureProximity::Interior),
            (bed_lamp, 1.2, 0.60, InnFixtureProximity::Interior),
            (door_lamp, 1.8, 0.22, InnFixtureProximity::Exterior),
        ] {
            let rects = rect_children(entity, world);
            assert_eq!(rects.len(), 1, "exactly one RectLight per fixture parent");
            assert!((rects[0].0.width - expected_w).abs() < 0.01);
            assert!((rects[0].0.height - expected_h).abs() < 0.01);
            assert_eq!(rects[0].2, Some(owner));
            assert_eq!(
                world.get::<InnFixtureProximity>(entity),
                Some(&expected_proximity)
            );
            assert!(world.get::<PointLight>(entity).is_none());
            assert!(world.get::<FixtureLightBound>(entity).is_some());
        }
        let hall_range = rect_children(hall_lamp, world)[0].0.range;
        let bed_range = rect_children(bed_lamp, world)[0].0.range;
        assert!(
            bed_range < hall_range,
            "bedroom strip keeps a tighter range than hall strips"
        );

        // Pane emitters face outward (-Z) with an offset outside the glass surface.
        let pane_pose = rect_children(pane, world)[0].1;
        assert!(pane_pose.translation.z < -0.05);
        assert!(pane_pose.forward().dot(Vec3::NEG_Z) > 0.99);

        for point_fixture in [guest_strip, waystone, watch_lamp] {
            assert!(world.get::<PointLight>(point_fixture).is_some());
            assert!(rect_children(point_fixture, world).is_empty());
        }
        assert_eq!(
            world.get::<InnFixtureProximity>(guest_strip),
            Some(&InnFixtureProximity::Interior)
        );
        assert!(
            world
                .get::<crate::world::lighting::InnDoorway>(door_lamp)
                .is_some()
        );
        assert!(
            world
                .get::<crate::world::lighting::InnDoorway>(pane)
                .is_none()
        );
        assert!(world.get::<InnFixtureProximity>(waystone).is_none());

        for (sky_root, expect_unlit) in [(sky, true), (charon, false)] {
            let mut children = world.query::<(
                &ChildOf,
                &MeshMaterial3d<StandardMaterial>,
                Has<bevy::light::NotShadowCaster>,
            )>();
            let (_, mat_handle, no_shadow) = children
                .iter(world)
                .find(|(c, _, _)| c.parent() == sky_root)
                .expect("sky/charon child mesh");
            assert!(no_shadow);
            let mat = world
                .resource::<Assets<StandardMaterial>>()
                .get(mat_handle)
                .expect("sky/charon material");
            assert!(!mat.fog_enabled);
            assert_eq!(mat.unlit, expect_unlit);
        }
    }
}
