#[cfg(any(test, feature = "headless"))]
pub(crate) use plutonian_game::broodmother;
#[cfg(feature = "smoke")]
pub(crate) use plutonian_game::config;
#[cfg(feature = "smoke")]
pub(crate) use plutonian_game::outward_pulse;
#[cfg(feature = "smoke")]
pub(crate) use plutonian_game::pause;
#[cfg(any(test, feature = "headless"))]
pub(crate) use plutonian_game::test_app;
/// Pure sustained-travel calculations shared by the balance simulator and live tuning trials.
pub use plutonian_game::travel;
pub(crate) use plutonian_game::{
    GameState, allied, appearance, attributes, audio_mix, blocking, camera, clan, clara_abbey,
    combat, combat_audio, combat_feedback, consumables, content, crafting, crossing, dialogue,
    dungeon, enemy, equipment, experience, footing_drill, guard, hostility, inn_cellar,
    interaction, inventory, lantern, loading, music, navigation, nemi, npc_flight, npc_route,
    paths, player, powers, practice_dummy, quest, ranged, save, simulation_level, skills, statuses,
    storage, trading, trapper_ridge, weapon, world, world_rules, worm, worm_nest,
};
#[cfg(any(test, feature = "smoke"))]
pub(crate) use plutonian_game::{
    cave, charger_roach, controls, player_menu, spitter_roach, terrain,
};
#[cfg(test)]
pub(crate) use plutonian_game::{centiworm, food, gullet_moth, hushcap, order, roach, sawjaw};
#[cfg(any(test, feature = "headless"))]
pub mod golden_capture;
#[cfg(test)]
mod headless;
#[cfg(any(test, feature = "headless"))]
mod headless_harness;
#[cfg(any(test, feature = "headless"))]
pub mod navmesh;
#[cfg(any(test, feature = "population", feature = "smoke"))]
mod population;
#[cfg(test)]
mod route_probe;
/// Runtime declarations shared with workspace tools.
pub mod runtime;
/// Desktop screenshots of scripted game scenes for documentation.
#[cfg(feature = "smoke")]
pub mod shots;
#[cfg(any(test, feature = "smoke", feature = "sim"))]
pub(crate) use plutonian_game::level;
/// Deterministic, headless balance tables built from the shipped catalogs:
/// combat, starting-background survivability, and experience/progression.
#[cfg(any(test, feature = "sim"))]
pub mod sim;
#[cfg(feature = "smoke")]
mod smoke;
#[cfg(test)]
use bevy::window::{PresentMode, PrimaryWindow};
use bevy::window::{WindowMode, WindowResizeConstraints};
use bevy::{asset::io::AssetSourceBuilder, prelude::*, render::RenderPlugin};
pub(crate) use plutonian_ui as ui;

/// Run the `plutonian-population` command line.
#[cfg(feature = "population")]
pub fn population_cli(args: impl IntoIterator<Item = String>) -> std::process::ExitCode {
    population::run_cli(args)
}

/// Run the `plutonian-navmesh` command line.
#[cfg(feature = "headless")]
pub fn navmesh_cli(args: impl IntoIterator<Item = String>) -> std::process::ExitCode {
    navmesh::run_cli(args)
}

/// Process options needed to construct the game application.
pub struct Options {
    pub arena: bool,
    pub world: bool,
    pub nemi: bool,
    pub quest_tracking: bool,
    pub drill: bool,
    /// Exercise the shared temporary status lifecycle and HUD on desktop.
    pub statuses: bool,
    /// Exercise the Music and Effects mix on desktop.
    pub audio: bool,
    /// Exercise the developer console's skill commands on desktop.
    pub console: bool,
    /// Run the real-time multi-phase walk benchmark across Nivalis and the northern trail.
    pub bench: bool,
    /// Run the real-time world loading, memory and residency benchmark.
    pub residency: bool,
    /// Run one actor population workload in real time and time its frames.
    pub population: bool,
    /// Skip screenshot captures during the selected smoke scenario.
    pub no_screenshots: bool,
    pub windowed: bool,
    /// Show frame-time, GPU-pass, entity-count, CPU, and memory metrics in the FPS overlay.
    pub diagnostics: bool,
    /// Optional absolute save directory supplied at launch.
    pub save_dir: Option<std::path::PathBuf>,
    /// Optional absolute config directory supplied at launch.
    pub config_dir: Option<std::path::PathBuf>,
}

#[allow(
    clippy::derivable_impls,
    reason = "diagnostics defaults to the diagnostics feature's value, not the bool default"
)]
impl Default for Options {
    fn default() -> Self {
        Self {
            arena: false,
            world: false,
            nemi: false,
            quest_tracking: false,
            drill: false,
            statuses: false,
            audio: false,
            console: false,
            bench: false,
            residency: false,
            population: false,
            no_screenshots: false,
            windowed: false,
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
        quest_tracking,
        drill,
        statuses,
        audio,
        console,
        bench,
        residency,
        population,
        windowed,
        diagnostics,
        save_dir,
        config_dir,
        ..
    } = options;
    let smoke = arena
        || world
        || nemi
        || quest_tracking
        || drill
        || statuses
        || audio
        || console
        || bench
        || residency
        || population;
    // Benchmarks measure uncapped frames in real time.
    let uncapped = bench || residency || population;
    // Every run of a benchmark that compares frame times draws the same number of pixels.
    let fixed_size = residency || population;
    let settings = ui::settings::SettingsPlugin::load(
        smoke,
        config_dir,
        diagnostics,
        uncapped.then_some(false),
    );
    let mode = if windowed {
        WindowMode::Windowed
    } else {
        ui::settings::FULLSCREEN_MODE
    };
    let present_mode = settings.initial_present_mode();

    let mut app = App::new();
    add_desktop_rendering(
        &mut app,
        Window {
            title: "The Plutonian".into(),
            resolution: (1280, 800).into(),
            mode,
            present_mode,
            // A fixed size makes tiling window managers float the window.
            resizable: !fixed_size,
            resize_constraints: if fixed_size {
                WindowResizeConstraints {
                    min_width: 1280.0,
                    min_height: 800.0,
                    max_width: 1280.0,
                    max_height: 800.0,
                }
            } else {
                default()
            },
            ..default()
        },
        RenderPlugin::default(),
    );
    #[cfg(feature = "diagnostics")]
    app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    app.add_plugins(ui::console::DeveloperConsole);
    app.insert_state(GameState::Boot);
    add_game_plugins(
        &mut app,
        save::SavePlugin {
            smoke,
            directory: save_dir,
        },
        settings,
        CombatAudio::Enabled,
    );
    #[cfg(feature = "smoke")]
    if residency {
        app.add_plugins(smoke::ResidencyPlugin);
    } else if population {
        app.add_plugins(smoke::PopulationSmokePlugin);
    } else if smoke {
        app.add_plugins(smoke::SmokePlugin {
            arena,
            world,
            nemi,
            quest_tracking,
            drill,
            statuses,
            audio,
            console,
            bench,
            no_screenshots: options.no_screenshots || bench,
        });
    }
    app.run();
}

pub fn add_desktop_rendering(app: &mut App, window: Window, render: RenderPlugin) {
    let (assets, data) = paths::desktop_roots();
    app.register_asset_source("data", AssetSourceBuilder::platform_default(data, None));
    app.insert_resource(ClearColor(Color::srgb(0.008, 0.014, 0.027)))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.70, 0.68, 0.78),
            brightness: 104.0,
            ..default()
        })
        .add_plugins(
            DefaultPlugins
                .set(AssetPlugin {
                    file_path: assets.into(),
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                })
                .set(render),
        );
}

/// Register the game features in the same order for desktop and headless apps.
fn add_game_plugins(
    app: &mut App,
    save_plugin: save::SavePlugin,
    settings: ui::settings::SettingsPlugin,
    combat_audio: CombatAudio,
) {
    let smoke = save_plugin.smoke;
    app.add_plugins(content::ContentPlugin)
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
        .add_plugins(world_rules::WorldRulesPlugin)
        .add_plugins(footing_drill::FootingDrillPlugin)
        .add_plugins(powers::PowersPlugin)
        .add_plugins(consumables::ConsumablesPlugin)
        .add_plugins(crafting::CraftingPlugin)
        .add_plugins(blocking::BlockingPlugin)
        .add_plugins((
            ui::inventory_ui::InventoryUiPlugin,
            ui::title::TitlePlugin {
                game_version: env!("CARGO_PKG_VERSION"),
            },
            audio_mix::AudioMixPlugin,
            music::MusicPlugin,
            ui::GameUiPlugin,
            ui::quest_ui::QuestUiPlugin,
            ui::menu_ui::PlayerMenuPlugin,
            ui::character_ui::CharacterUiPlugin,
            storage::StoragePlugin,
            ui::storage_ui::StorageUiPlugin,
            ui::trade_ui::TradeUiPlugin,
            ui::crafting_ui::CraftingUiPlugin,
            save_plugin,
        ))
        .add_plugins((
            combat::CombatPlugin,
            combat_feedback::CombatFeedbackPlugin,
            ui::level_up::LevelUpPlugin,
            move |app: &mut App| {
                if matches!(combat_audio, CombatAudio::Enabled) {
                    app.add_plugins(combat_audio::CombatAudioPlugin);
                }
            },
            settings,
            enemy::EnemyPlugin,
            attributes::AttributesPlugin,
            experience::ExperiencePlugin,
            trading::TradingPlugin,
            nemi::NemiPlugin,
            guard::GuardPlugin,
            ui::loot_ui::LootUiPlugin,
            crossing::CrossingPlugin,
            worm_nest::WormNestPlugin,
        ))
        .add_plugins(statuses::StatusesPlugin)
        .add_plugins(hostility::HostilityPlugin)
        .add_plugins(clan::ClanPlugin)
        .add_plugins(allied::AlliedPlugin)
        .add_plugins(skills::SkillsPlugin)
        .add_plugins(appearance::AppearancePlugin)
        .add_plugins((
            inn_cellar::InnCellarPlugin,
            clara_abbey::ClaraAbbeyPlugin,
            trapper_ridge::TrapperRidgePlugin,
        ))
        .add_plugins(npc_flight::NpcFlightPlugin)
        .add_plugins(npc_route::NpcRoutePlugin)
        .add_plugins(simulation_level::SimulationLevelPlugin)
        .add_plugins(lantern::LanternPlugin);
    if !smoke {
        app.insert_resource(navigation::NavigationMeshes::with_stores(
            Some(navigation::shipped_dir()),
            navigation::player_cache_dir(),
        ));
    }
}

#[derive(Clone, Copy)]
enum CombatAudio {
    Enabled,
    #[cfg(any(test, feature = "headless"))]
    Disabled,
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::config::CONFIG_FILE_NAME;
    use std::fs;

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            let dir = std::env::temp_dir().join(format!(
                "plutonian-lib-test-{}-{}",
                std::process::id(),
                now.as_nanos()
            ));
            fs::create_dir_all(&dir).expect("create the test config directory");
            Self(dir)
        }

        fn write_config(&self, text: &str) {
            fs::write(self.0.join(CONFIG_FILE_NAME), text).expect("write the test config");
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn initial_present_mode_benchmark_and_smoke_isolation_win_over_the_config() {
        let dir = TestDirectory::new();
        dir.write_config("vsync = true\n");
        assert_eq!(
            ui::settings::SettingsPlugin::load(
                true,
                Some(dir.path().to_path_buf()),
                false,
                Some(false),
            )
            .initial_present_mode(),
            PresentMode::AutoNoVsync,
            "the benchmark runs uncapped whatever the config says"
        );
        dir.write_config("vsync = false\n");
        assert_eq!(
            ui::settings::SettingsPlugin::load(true, Some(dir.path().to_path_buf()), false, None,)
                .initial_present_mode(),
            PresentMode::AutoVsync,
            "smoke runs load their isolated config, never the supplied directory"
        );
    }

    #[test]
    fn initial_present_mode_keeps_prepared_settings_in_sync() {
        use crate::controls::{Binding, Control, KeybindSlot, Keybinds};

        let dir = TestDirectory::new();
        let file = plutonian_game::config::ConfigFile(Some(dir.path().join(CONFIG_FILE_NAME)));
        file.save_vsync(true);
        let mut original_bindings = Keybinds::default();
        original_bindings
            .assign(
                Control::Forward,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::F12),
            )
            .expect("an unused initial binding");
        file.save(&original_bindings);
        let original_document =
            fs::read(file.0.as_ref().expect("configured file")).expect("read initial config");

        let launch = |settings: ui::settings::SettingsPlugin, present_mode: PresentMode| {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin, settings))
                .insert_state(GameState::Paused)
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>();
            let window = app
                .world_mut()
                .spawn((
                    Window {
                        present_mode,
                        ..default()
                    },
                    PrimaryWindow,
                ))
                .id();
            let bindings = *app.world().resource::<Keybinds>();
            app.update();
            let applied_present_mode = app
                .world()
                .get::<Window>(window)
                .expect("the primary window")
                .present_mode;
            (applied_present_mode, bindings)
        };

        let prepared =
            ui::settings::SettingsPlugin::load(false, Some(dir.path().to_path_buf()), false, None);
        let window_mode = prepared.initial_present_mode();
        assert_eq!(window_mode, PresentMode::AutoVsync);
        assert_eq!(
            fs::read(file.0.as_ref().expect("configured file")).expect("config after startup"),
            original_document,
            "preparing the startup snapshot leaves the config untouched"
        );

        // The window has chosen its mode, but SettingsPlugin has not yet been
        // installed. The prepared values must survive edits in this interval.
        file.save_vsync(false);
        let mut updated_bindings = Keybinds::default();
        updated_bindings
            .assign(
                Control::Forward,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::F11),
            )
            .expect("an unused updated binding");
        file.save(&updated_bindings);
        let document_before_plugin =
            fs::read(file.0.as_ref().expect("configured file")).expect("read updated config");

        let (first_frame_mode, bindings) = launch(prepared, window_mode);
        assert_eq!(first_frame_mode, window_mode);
        assert_eq!(
            bindings.get(Control::Forward),
            Some(Binding::Key(KeyCode::F12))
        );
        assert_eq!(
            fs::read(file.0.as_ref().expect("configured file")).expect("config after plugin"),
            document_before_plugin,
            "ordinary startup leaves the config untouched"
        );

        let fresh =
            ui::settings::SettingsPlugin::load(false, Some(dir.path().to_path_buf()), false, None);
        let window_mode = fresh.initial_present_mode();
        let (first_frame_mode, bindings) = launch(fresh, window_mode);
        assert_eq!(window_mode, PresentMode::AutoNoVsync);
        assert_eq!(first_frame_mode, window_mode);
        assert_eq!(
            bindings.get(Control::Forward),
            Some(Binding::Key(KeyCode::F11))
        );
    }
}
