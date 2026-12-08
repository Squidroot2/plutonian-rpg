#[cfg(test)]
pub(crate) mod perimeter;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    content::{BackgroundId, Backgrounds, Items, NpcId, Npcs, Powers},
    equipment::bind_equipment_attachments,
    experience::Experience,
    interaction::Target,
    inventory::ItemKind,
    loading::{GameAssets, LoadStatus, PendingScene, scene_ready, spawn_static_scenes},
    nemi::{self, Nemi},
    player::{
        ActorVisual, CharacterProgress, PLAYER_COLLIDER_LENGTH, PLAYER_COLLIDER_RADIUS,
        PLAYER_GROUND_OFFSET, Player, SavedProgress, bind_actor_animation,
    },
    quest::Beacon,
    save::{Bed, RunSave},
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
            Self::Campaign => crate::cave::FAR_WALL_Z + EDGE_MARGIN_M,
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
    fn beacon(self) -> Vec3 {
        match self {
            Self::Campaign => Vec3::new(0.0, 7.5, 5.0),
            Self::SmokeArena => Vec3::new(-4.0, 2.8, 5.0),
        }
    }
}

/// Identifies the part of the loaded world an actor or object occupies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, VariantArray)]
pub(crate) enum Area {
    #[default]
    Surface,
    OldRelay,
    WormNest,
}

/// Tags rendered world hierarchies and area lights so inactive areas can be hidden.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AreaScope(pub(crate) Area);

impl Area {
    /// Fallback HUD label when no named Region in this Area matches the player's position.
    pub(crate) const fn hud_label(self) -> &'static str {
        match self {
            Self::Surface => "SURFACE",
            Self::OldRelay => "THE OLD RELAY",
            Self::WormNest => "THE WORM NEST",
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

/// The arena floor spawned in place of the outpost in the smoke arena layout.
#[derive(Component)]
pub(crate) struct ArenaFloor;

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
        ArenaFloor,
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
        app.init_resource::<WorldLayout>()
            .add_observer(spawn_world)
            .add_systems(
                OnEnter(crate::GameState::Playing),
                sync_area_visibility_on_enter,
            )
            .add_systems(
                Update,
                (
                    configure_sky_meshes,
                    sync_area_visibility.run_if(in_state(crate::GameState::Playing)),
                ),
            )
            .add_systems(OnExit(GameState::Loading), ground_spawned_models);
    }
}

fn sync_area_visibility_on_enter(
    player: Query<&crate::player::Player>,
    mut scoped: Query<(&AreaScope, &mut Visibility), Without<crate::combat::Dead>>,
    mut sun: Query<&mut DirectionalLight>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    apply_area_visibility(player.area, &mut scoped, &mut sun);
}

fn sync_area_visibility(
    player: Query<&crate::player::Player>,
    mut last_area: Local<Option<Area>>,
    mut scoped: ParamSet<(
        Query<(&AreaScope, &mut Visibility), Without<crate::combat::Dead>>,
        Query<(&AreaScope, &mut Visibility), (Added<AreaScope>, Without<crate::combat::Dead>)>,
    )>,
    mut sun: Query<&mut DirectionalLight>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let active_area = player.area;
    if *last_area != Some(active_area) {
        *last_area = Some(active_area);
        apply_area_visibility(active_area, &mut scoped.p0(), &mut sun);
    } else {
        for (scope, mut visibility) in &mut scoped.p1() {
            *visibility = area_visibility(scope.0, active_area);
        }
    }
}

fn apply_area_visibility(
    active_area: Area,
    scoped: &mut Query<(&AreaScope, &mut Visibility), Without<crate::combat::Dead>>,
    sun: &mut Query<&mut DirectionalLight>,
) {
    for (scope, mut visibility) in scoped {
        *visibility = area_visibility(scope.0, active_area);
    }
    for mut light in sun {
        light.shadow_maps_enabled = active_area == Area::Surface;
    }
}

fn area_visibility(scope: Area, active_area: Area) -> Visibility {
    if scope == active_area {
        Visibility::Inherited
    } else {
        Visibility::Hidden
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
    npcs: Res<Npcs>,
    powers: Res<Powers>,
    backgrounds: Res<Backgrounds>,
    mut orbit: ResMut<Orbit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if let Some(outpost) = &assets.outpost {
        orbit.yaw = std::f32::consts::FRAC_PI_2;
        spawn_outpost(&mut commands, &gltfs, outpost);
        crate::crafting::stations::spawn(&mut commands, &mut meshes, &mut materials);
    } else {
        spawn_arena(&mut commands, &mut meshes, &mut materials);
    }
    let fresh = if *layout == WorldLayout::SmokeArena {
        SavedProgress::capture(
            &AttributeRanks::default().with_rank(AttributeId::Strength, 10),
            CharacterProgress::default(),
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
                .map(|id| backgrounds.starting_state(id, &items, &powers))
        })
        .flatten();
    let fresh_start = starting
        .as_ref()
        .map(|start| SavedProgress::capture(&start.ranks, CharacterProgress::default()));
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
    let known_recipes = run
        .checkpoint()
        .map_or_else(crate::crafting::KnownRecipes::default, |save| {
            save.recipes.clone()
        });
    spawn_actors(
        (&items, &npcs),
        &mut commands,
        &gltfs,
        &assets,
        *layout,
        progress,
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
        known_recipes,
        discovered_locations,
        background,
    );
    spawn_core(&mut commands, &gltfs, &assets, *layout);
    spawn_beacon(&mut commands, &mut meshes, &mut materials, *layout);
    spawn_lights(&mut commands, *layout);
    commands.trigger(crate::quest::SpawnBeaconLens(layout.beacon()));
}

fn spawn_outpost(
    commands: &mut Commands,
    gltfs: &Assets<Gltf>,
    outpost: &(Handle<Gltf>, Handle<Gltf>),
) {
    let collision = spawn_static_scenes(
        commands,
        gltfs,
        outpost,
        ("Outpost visuals", "Outpost collision"),
        Vec3::ZERO,
        Area::Surface,
    );
    commands.entity(collision).observe(
        |_: On<ColliderConstructorHierarchyReady>, mut status: ResMut<LoadStatus>| {
            status.collision_ready = true;
            info!("Collision hierarchy ready");
        },
    );
    commands.spawn((
        SessionEntity,
        Bed,
        Name::new("Starting tent bed"),
        // The interaction point sits just above the mattress on its aisle side.
        Transform::from_xyz(9.45, -0.12, -4.40),
    ));
    spawn_outpost_lights(commands);
}

pub(crate) fn spawn_outpost_lights(commands: &mut Commands) {
    commands.spawn((
        SessionEntity,
        AreaScope(Area::Surface),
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
            AreaScope(Area::Surface),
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
        AreaScope(Area::Surface),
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

fn spawn_actors(
    (items, npcs): (&Items, &Npcs),
    commands: &mut Commands,
    gltfs: &Assets<Gltf>,
    assets: &GameAssets,
    layout: WorldLayout,
    progress: &SavedProgress,
    meal: crate::food::Meal,
    experience: Experience,
    scrip: crate::trading::Scrip,
    player_name: crate::player::PlayerName,
    loadout: (crate::inventory::Inventory, crate::equipment::Equipment),
    known_powers: crate::powers::KnownPowers,
    known_recipes: crate::crafting::KnownRecipes,
    discovered_locations: crate::experience::DiscoveredLocations,
    background: Option<BackgroundId>,
) {
    let character = gltfs
        .get(&assets.character)
        .expect("the validated character glTF must remain loaded when spawning the world")
        .scenes[0]
        .clone();
    let mut player = commands.spawn((
        SessionEntity,
        Name::new("Player"),
        Player::default(),
        player_name,
        Visibility::default(),
        RigidBody::Kinematic,
        CustomPositionIntegration,
        Collider::capsule(PLAYER_COLLIDER_RADIUS, PLAYER_COLLIDER_LENGTH),
        Transform::from_translation(layout.initial_spawn()),
        progress.player_components(meal),
        experience,
        scrip,
        loadout,
        (known_powers, known_recipes),
        discovered_locations,
    ));
    if let Some(id) = background {
        player.insert(id);
    }
    player.with_children(|parent| {
        parent
            .spawn((
                ActorVisual::Player,
                PendingScene,
                WorldAssetRoot(character.clone()),
                Transform::from_xyz(0.0, -0.9, 0.0),
            ))
            .observe(scene_ready)
            .observe(bind_actor_animation)
            .observe(bind_equipment_attachments);
    });
    let (ranks, inventory, equipment) = npcs.loadout(NpcId::Nemi, items);
    commands
        .spawn((
            SessionEntity,
            AreaScope(Area::Surface),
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
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    ActorVisual::Npc,
                    PendingScene,
                    WorldAssetRoot(character),
                    Transform::from_xyz(0.0, -0.9, 0.0).with_scale(Vec3::splat(1.12)),
                ))
                .observe(scene_ready)
                .observe(bind_actor_animation)
                .observe(bind_equipment_attachments);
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
            AreaScope(Area::Surface),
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
) {
    commands.spawn((
        SessionEntity,
        AreaScope(Area::Surface),
        Beacon,
        PointLight {
            color: Color::srgb(0.2, 0.85, 1.0),
            intensity: 0.0,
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
            AreaScope(Area::Surface),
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
            illuminance: 1800.0,
            color: Color::srgb(0.45, 0.64, 0.9),
            shadow_maps_enabled: true,
            ..default()
        },
        bevy::light::CascadeShadowConfigBuilder {
            num_cascades: 3,
            first_cascade_far_bound: 14.0,
            maximum_distance: 90.0,
            ..default()
        }
        .build(),
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.65, -0.5, 0.0)),
    ));
    for (position, color, intensity, range) in [
        (
            Vec3::new(-7.0, 3.0, 2.0),
            Color::srgb(1.0, 0.45, 0.15),
            60000.0,
            20.0,
        ),
        (
            if layout == WorldLayout::Campaign {
                Vec3::new(4.5, 3.0, -1.5)
            } else {
                Vec3::new(8.0, 3.0, -2.0)
            },
            Color::srgb(1.0, 0.45, 0.15),
            60000.0,
            20.0,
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
            AreaScope(Area::Surface),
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

/// Charon stays visible beyond the terrain fog, including from the Flats overlook.
pub(crate) fn configure_sky_meshes(
    mut commands: Commands,
    meshes: Query<
        (
            Entity,
            &Name,
            &MeshMaterial3d<StandardMaterial>,
            Option<&ChildOf>,
        ),
        Added<Mesh3d>,
    >,
    names: Query<&Name>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, name, material, parent) in &meshes {
        let charon = parent
            .and_then(|parent| names.get(parent.parent()).ok())
            .is_some_and(|name| name.as_str() == "Charon");
        if charon || name.as_str().starts_with("Distant star field.") {
            commands.entity(entity).insert(bevy::light::NotShadowCaster);
        }
        if charon
            && let Some(mut material) = materials.get_mut(material)
            && material.fog_enabled
        {
            material.fog_enabled = false;
        }
    }
}

// Resolve support against the loaded collision scene once, before play starts.
// Running this on resume would incorrectly teleport a player paused mid-jump.
fn ground_spawned_models(
    spatial: SpatialQuery,
    layout: Res<WorldLayout>,
    mut actors: Query<
        (Entity, &mut Transform, Option<&Target>, Has<Nemi>),
        (
            Or<(With<Player>, With<Target>, With<Nemi>)>,
            Without<Beacon>,
        ),
    >,
    mut beacons: Query<&mut Transform, With<Beacon>>,
    nodes: Query<(&Name, &GlobalTransform)>,
) {
    for (entity, mut transform, target, is_nemi) in &mut actors {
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
            &SpatialQueryFilter::from_excluded_entities([entity]),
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
    if let Some((_, spindle)) = nodes
        .iter()
        .find(|(name, _)| name.as_str() == "Beacon spindle")
    {
        for mut transform in &mut beacons {
            transform.translation = spindle.translation() + Vec3::Y * 3.5;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Dead;
    use crate::player::Player;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn sync_area_visibility_toggles_scopes_sun_shadows_and_preserves_dead_corpses() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .add_systems(OnEnter(GameState::Playing), sync_area_visibility_on_enter)
            .add_systems(
                Update,
                sync_area_visibility.run_if(in_state(GameState::Playing)),
            );

        let player = app.world_mut().spawn(Player::default()).id();
        let sun = app.world_mut().spawn(DirectionalLight::default()).id();
        let surface_prop = app
            .world_mut()
            .spawn((AreaScope(Area::Surface), Visibility::default()))
            .id();
        let relay_prop = app
            .world_mut()
            .spawn((AreaScope(Area::OldRelay), Visibility::default()))
            .id();
        let nest_prop = app
            .world_mut()
            .spawn((AreaScope(Area::WormNest), Visibility::default()))
            .id();
        let dead_corpse = app
            .world_mut()
            .spawn((AreaScope(Area::Surface), Dead, Visibility::Hidden))
            .id();

        app.update();
        assert_eq!(
            app.world().get::<Visibility>(surface_prop),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(relay_prop),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(nest_prop),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(dead_corpse),
            Some(&Visibility::Hidden)
        );
        assert!(
            app.world()
                .get::<DirectionalLight>(sun)
                .expect("directional light")
                .shadow_maps_enabled
        );

        let late_relay_prop = app
            .world_mut()
            .spawn((AreaScope(Area::OldRelay), Visibility::default()))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(late_relay_prop),
            Some(&Visibility::Hidden)
        );

        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = Area::OldRelay;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(surface_prop),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(relay_prop),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(late_relay_prop),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(nest_prop),
            Some(&Visibility::Hidden)
        );
        assert!(
            !app.world()
                .get::<DirectionalLight>(sun)
                .expect("directional light")
                .shadow_maps_enabled
        );

        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = Area::Surface;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(surface_prop),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(relay_prop),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(dead_corpse),
            Some(&Visibility::Hidden)
        );
        assert!(
            app.world()
                .get::<DirectionalLight>(sun)
                .expect("directional light")
                .shadow_maps_enabled
        );

        // Reloading a save back into an interior area must disable shadows on a fresh sun light
        // even when `Update`'s cached `Local` already recorded that interior area.
        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = Area::OldRelay;
        app.update();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        app.update();
        app.world_mut().entity_mut(sun).despawn();
        let reloaded_sun = app.world_mut().spawn(DirectionalLight::default()).id();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        assert!(
            !app.world()
                .get::<DirectionalLight>(reloaded_sun)
                .expect("reloaded directional light")
                .shadow_maps_enabled
        );
    }
}
