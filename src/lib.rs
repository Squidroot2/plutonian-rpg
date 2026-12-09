/// Desktop screenshots of character poses, equipment, and standalone animated GLBs.
#[cfg(feature = "smoke")]
pub mod art_preview;
/// Headless validation rules for checked-in models.
pub mod asset_check;
mod attributes;
mod blocking;
mod broodmother;
mod camera;
mod cave;
mod centiworm;
mod combat;
mod combat_audio;
mod combat_feedback;
mod config;
mod content;
pub use content::validate_data_root;
mod controls;
mod crafting;
mod crossing;
mod dialogue;
mod dungeon;
mod enemy;
mod equipment;
mod experience;
mod food;
#[cfg(any(test, feature = "headless"))]
pub mod golden_capture;
mod guard;
mod gullet_moth;
#[cfg(test)]
mod headless;
#[cfg(any(test, feature = "headless"))]
mod headless_harness;
mod hushcap;
mod interaction;
mod inventory;
mod level;
mod level_up;
mod loading;
mod nemi;
mod player;
mod pool;
mod powers;
mod practice_dummy;
mod quest;
mod ranged;
mod roach;
#[cfg(test)]
mod route_probe;
mod save;
/// Inspect and create current-version saves.
pub mod save_inspector;
/// Desktop screenshots of scripted game scenes for documentation.
#[cfg(feature = "smoke")]
pub mod shots;
/// Deterministic, headless balance tables built from the shipped catalogs:
/// combat, starting-background survivability, and experience/progression.
pub mod sim;
#[cfg(feature = "smoke")]
mod smoke;
mod storage;
mod terrain;
#[cfg(test)]
pub(crate) mod test_app;
mod trading;
mod ui;
mod weapon;
mod world;
mod worm;
mod worm_nest;
use bevy::window::{PresentMode, WindowMode};
use bevy::{asset::io::AssetSourceBuilder, prelude::*, render::RenderPlugin};

#[derive(States, Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum GameState {
    #[default]
    Title,
    Boot,
    Loading,
    Playing,
    GameOver,
    Paused,
    Looting,
    Storage,
    Trading,
    Crafting,
    SleepMenu,
    Sleeping,
    Failed,
}

/// Process options needed to construct the game application.
pub struct Options {
    pub arena: bool,
    pub world: bool,
    pub nemi: bool,
    /// Run the real-time multi-phase walk benchmark across Nivalis and the northern trail.
    pub bench: bool,
    /// Skip screenshot captures during the selected smoke scenario.
    pub no_screenshots: bool,
    pub windowed: bool,
    /// Disable VSync (`PresentMode::AutoNoVsync`) for uncapped frame-time measurements.
    pub no_vsync: bool,
    /// Show entity-count, CPU, and memory diagnostics in the FPS overlay.
    pub diagnostics: bool,
    /// Optional absolute save directory supplied at launch.
    pub save_dir: Option<std::path::PathBuf>,
    /// Optional absolute config directory supplied at launch.
    pub config_dir: Option<std::path::PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            arena: false,
            world: false,
            nemi: false,
            bench: false,
            no_screenshots: false,
            windowed: false,
            no_vsync: false,
            diagnostics: cfg!(feature = "diagnostics"),
            save_dir: None,
            config_dir: None,
        }
    }
}

/// Construct and run the game with the selected process options.
pub fn run(options: Options) {
    let Options {
        arena,
        world,
        nemi,
        bench,
        windowed,
        no_vsync,
        diagnostics,
        save_dir,
        config_dir,
        ..
    } = options;
    let smoke = arena || world || nemi || bench;
    let mode = if windowed {
        WindowMode::Windowed
    } else {
        ui::settings::FULLSCREEN_MODE
    };
    let present_mode = if no_vsync {
        PresentMode::AutoNoVsync
    } else {
        PresentMode::AutoVsync
    };

    let mut app = App::new();
    app.register_asset_source("data", AssetSourceBuilder::platform_default("data", None));
    add_desktop_rendering(
        &mut app,
        Window {
            title: "The Plutonian".into(),
            resolution: (1280, 800).into(),
            mode,
            present_mode,
            ..default()
        },
        RenderPlugin {
            render_creation: bevy::render::settings::RenderCreation::Automatic(Box::new(
                bevy::render::settings::WgpuSettings {
                    // Smaller 4-32 MiB host / 8-64 MiB device allocator slabs avoid
                    // saturating 256 MiB non-ReBAR PCIe apertures and triggering
                    // multi-millisecond TTM eviction stalls in Vulkan queue_submit.
                    memory_hints: bevy::render::settings::MemoryHints::MemoryUsage,
                    ..default()
                },
            )),
            ..default()
        },
    );
    #[cfg(feature = "diagnostics")]
    app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    app.insert_state(GameState::Boot);
    add_game_plugins(
        &mut app,
        save::SavePlugin {
            smoke,
            directory: save_dir,
        },
        config_dir,
        CombatAudio::Enabled,
        diagnostics && !smoke,
    );
    #[cfg(feature = "smoke")]
    if smoke {
        app.add_plugins(smoke::SmokePlugin {
            arena,
            nemi,
            bench,
            no_screenshots: options.no_screenshots || bench,
        });
    }
    app.run();
}

fn add_desktop_rendering(app: &mut App, window: Window, render: RenderPlugin) {
    app.insert_resource(ClearColor(Color::srgb(0.008, 0.014, 0.027)))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.28, 0.38, 0.55),
            brightness: 80.0,
            ..default()
        })
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                })
                .set(render),
        )
        .add_systems(Startup, disable_gpu_clustering);
    if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
        render_app.add_systems(
            bevy::render::Render,
            reclaim_command_encoders
                .in_set(bevy::render::RenderSystems::Render)
                .before(bevy::render::renderer::render_system),
        );
    }
}

/// Wait for the prior frame's submission right before `render_system` so the wait overlaps
/// with `Main`, `Extract`, and `Prepare` under `PipelinedRenderingPlugin` and guarantees every
/// completed command encoder and staging buffer returns to `CommandAllocator` before the new
/// frame acquires encoders, bounding live Vulkan command pools to one frame.
fn reclaim_command_encoders(device: Res<bevy::render::renderer::RenderDevice>) {
    let _ = device.poll(bevy::render::render_resource::PollType::wait_indefinitely());
}

/// CPU clustering handles the game's low active light count without GPU clustering's
/// 5 render/compute passes, 64 MiB GTT allocation, or per-frame readback stalls.
fn disable_gpu_clustering(settings: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    if let Some(mut settings) = settings {
        settings.gpu_clustering = None;
    }
}

/// Register the game features in the same order for desktop and headless apps.
fn add_game_plugins(
    app: &mut App,
    save_plugin: save::SavePlugin,
    config_dir: Option<std::path::PathBuf>,
    combat_audio: CombatAudio,
    diagnostics: bool,
) {
    let settings_smoke = save_plugin.smoke;
    app.add_plugins(content::ContentPlugin)
        // All rigid bodies are static or kinematic with CustomPositionIntegration;
        // a single substep keeps ColliderTree and SpatialQuery working without 5 empty solver passes.
        .insert_resource(avian3d::prelude::SubstepCount(1))
        .add_plugins((
            avian3d::prelude::PhysicsPlugins::default(),
            loading::LoadingPlugin,
            world::WorldPlugin,
            dungeon::DungeonPlugin,
            player::PlayerPlugin,
            camera::FollowCameraPlugin,
            quest::QuestPlugin,
            dialogue::DialoguePlugin,
            inventory::InventoryPlugin,
            equipment::EquipmentPlugin,
            practice_dummy::PracticeDummyPlugin,
            weapon::WeaponPlugin,
            ranged::RangedPlugin,
            worm::WormPlugin,
            interaction::InteractionPlugin,
        ))
        .add_plugins(powers::PowersPlugin)
        .add_plugins(crafting::CraftingPlugin)
        .add_plugins(blocking::BlockingPlugin)
        .add_plugins((
            ui::inventory_ui::InventoryUiPlugin,
            ui::title::TitlePlugin,
            ui::GameUiPlugin,
            ui::quest_ui::QuestUiPlugin,
            ui::menu_ui::PlayerMenuPlugin,
            storage::StoragePlugin,
            ui::storage_ui::StorageUiPlugin,
            ui::trade_ui::TradeUiPlugin,
            ui::crafting_ui::CraftingUiPlugin,
            save_plugin,
        ))
        .add_plugins((
            combat::CombatPlugin,
            combat_feedback::CombatFeedbackPlugin,
            level_up::LevelUpPlugin,
            move |app: &mut App| {
                if matches!(combat_audio, CombatAudio::Enabled) {
                    app.add_plugins(combat_audio::CombatAudioPlugin);
                }
            },
            ui::settings::SettingsPlugin {
                smoke: settings_smoke,
                diagnostics,
                directory: config_dir,
            },
            enemy::EnemyPlugin,
            attributes::AttributesPlugin,
            experience::ExperiencePlugin,
            trading::TradingPlugin,
            nemi::NemiPlugin,
            guard::GuardPlugin,
            ui::loot_ui::LootUiPlugin,
            cave::CavePlugin,
            crossing::CrossingPlugin,
            worm_nest::WormNestPlugin,
        ));
}

#[derive(Clone, Copy)]
enum CombatAudio {
    Enabled,
    #[cfg(any(test, feature = "headless"))]
    Disabled,
}
