//! Shared headless `App` skeleton and world-spawn helpers for `Player` + `PhysicsPlugins`
//! unit tests.
//!
//! This is intentionally distinct from [`crate::headless`]: `headless` boots the full game
//! via `add_game_plugins` for multi-system scenario chains, whereas this module supports
//! per-module unit tests composing a few feature plugins around a single player.

use std::time::Duration;

#[cfg(any(test, feature = "test-support"))]
use avian3d::prelude::*;
use bevy::{
    asset::{AssetPlugin, io::AssetSourceBuilder},
    gltf::GltfPlugin,
    image::ImagePlugin,
    mesh::MeshPlugin,
    prelude::*,
    time::TimeUpdateStrategy,
    transform::TransformPlugin,
    world_serialization::WorldSerializationPlugin,
};
#[cfg(any(test, feature = "test-support"))]
use bevy::{state::app::StatesPlugin, window::PrimaryWindow};

#[cfg(any(test, feature = "test-support"))]
use crate::{
    GameState,
    combat::{ActorDefeated, ConfirmedHit, ConsumableHit, Hit, PowerHit},
    content::{ActorCapability, ActorKind, test_items, test_placements, test_powers},
    inventory::InventoryNotice,
    player::{PLAYER_COLLIDER_LENGTH, PLUTONIAN_COLLIDER_RADIUS_M, Player},
    save::RunSave,
    statuses::{ActorStatuses, StatusProfile},
};

pub const STEP: Duration = Duration::from_millis(20);

/// Minimal headless `App` wired to the desktop `assets/` and `data/` roots,
/// without registering the full game plugins.
pub fn app() -> App {
    app_with_data(crate::paths::desktop_roots().1)
}

/// [`app`] reading its `data://` source from `data`, for loading failures.
pub fn app_with_data(data: &str) -> App {
    let mut app = App::new();
    let assets = crate::paths::desktop_roots().0;
    app.register_asset_source("data", AssetSourceBuilder::platform_default(data, None));
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin {
            file_path: assets.into(),
            ..default()
        },
        ImagePlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        GltfPlugin::default(),
        bevy::input::InputPlugin,
        bevy::animation::AnimationPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
    app
}

/// Advance `app` up to `budget` frames until `condition` holds, panicking otherwise.
pub fn step_until(app: &mut App, budget: usize, mut condition: impl FnMut(&mut World) -> bool) {
    for _ in 0..budget {
        app.update();
        if condition(app.world_mut()) {
            return;
        }
        std::thread::yield_now();
    }
    panic!("condition did not hold within {budget} steps");
}

/// Build the staged headless `App` skeleton shared by `Player` + `PhysicsPlugins` unit tests.
///
/// The caller adds its own feature plugins, resources, systems, and optional world spawns
/// ([`spawn_primary_window`], [`spawn_static_floor`], [`spawn_player`]), then calls
/// [`finish_app`] once composition is complete.
///
/// `InventoryNotice` and `Assets<StandardMaterial>` are registered up front because
/// `RangedPlugin` and `PhysicsPlugins` systems/observers require them during `finish`/`cleanup`
/// and updates in headless apps without `RenderPlugin` or UI plugins; omitting them causes an
/// immediate missing-resource panic. `AudioSource` assets are likewise registered so weapon and
/// combat audio handles resolve without `AudioPlugin`.
///
/// `Image` assets are registered up front so UI plugins that load `ImageNode` sprites through
/// `AssetServer` do not add defensive `init_asset::<Image>()` calls of their own.
/// Production apps own `Assets<Image>` via `DefaultPlugins` or `ImagePlugin`.
#[cfg(any(test, feature = "test-support"))]
pub fn base_app(step: Duration) -> App {
    let mut app = App::new();
    app.insert_resource(test_items().clone());
    app.insert_resource(test_powers().clone());
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
        PhysicsPlugins::default(),
    ))
    .init_asset::<AudioSource>()
    .init_asset::<Image>()
    .init_resource::<Assets<StandardMaterial>>()
    .init_resource::<InventoryNotice>()
    .insert_state(GameState::Playing)
    .insert_resource(TimeUpdateStrategy::ManualDuration(step));
    app
}

/// Insert the resources `crate::save::reset_session` reads unconditionally,
/// so a test app can replace the session by calling it on the world directly:
/// a checkpoint-less `RunSave` (the new-game branch needs `Placements` and
/// `Items` for the starter stock) and the combat `Messages` it clears.
/// The caller adds its own feature plugins; UI-owned state resets through
/// the plugins' `SessionReset` observers when those plugins are present.
#[cfg(any(test, feature = "test-support"))]
pub fn add_session_reset_resources(app: &mut App) {
    app.insert_resource(test_items().clone())
        .insert_resource(crate::content::test_areas())
        .insert_resource(crate::content::test_shops().clone())
        .insert_resource(test_placements().clone())
        .insert_resource(crate::content::test_npcs())
        .init_resource::<RunSave>()
        .init_resource::<Messages<Hit>>()
        .init_resource::<Messages<PowerHit>>()
        .init_resource::<Messages<ConsumableHit>>()
        .init_resource::<Messages<ConfirmedHit>>()
        .init_resource::<Messages<ActorDefeated>>();
}

/// Finalize plugin/schedule setup (`finish` + `cleanup`) and run `warmup_updates` ticks.
///
/// Call this only after all feature plugins, resources, systems, and initial entities have
/// been added to `app`.
#[cfg(any(test, feature = "test-support"))]
pub fn finish_app(app: &mut App, warmup_updates: usize) {
    app.finish();
    app.cleanup();
    for _ in 0..warmup_updates {
        app.update();
    }
}

/// Spawn a focused primary window for input systems that gate on window focus.
#[cfg(any(test, feature = "test-support"))]
pub fn spawn_primary_window(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ))
        .id()
}

/// Spawn a static 20m x 0.2m x 20m floor slab with its top surface at `y = 0.0`.
#[cfg(any(test, feature = "test-support"))]
pub fn spawn_static_floor(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(20.0, 0.2, 20.0),
            Transform::from_xyz(0.0, -0.1, 0.0),
        ))
        .id()
}

/// Spawn a kinematic `Player` with `CustomPositionIntegration` and the standard capsule
/// collider resting on the `y = 0.0` floor (`y = 0.905`).
#[cfg(any(test, feature = "test-support"))]
pub fn spawn_player(app: &mut App) -> Entity {
    let mut player = Player::default();
    player.area_entry_pose = Some(Transform::from_xyz(0.0, 0.905, 0.0));
    app.world_mut()
        .spawn((
            player,
            RigidBody::Kinematic,
            CustomPositionIntegration,
            Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
            Transform::from_xyz(0.0, 0.905, 0.0),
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
        ))
        .id()
}

/// Spawn a workshop fixture with the same Area ownership as an authored station.
#[cfg(any(test, feature = "test-support"))]
pub fn spawn_crafting_station(
    world: &mut World,
    kind: crate::content::RecipeStation,
    area: crate::world::AreaId,
    position: Vec3,
) -> Entity {
    use crate::world::{AreaInstance, AreaMember};
    let owner = world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
        .unwrap_or_else(|| {
            let mut instance = AreaInstance::awaiting_navigation(area);
            instance.navigation = crate::navigation::NavigationReadiness::Ready;
            world.spawn(instance).id()
        });
    world
        .spawn((
            kind,
            Transform::from_translation(position),
            AreaMember(owner),
        ))
        .id()
}
