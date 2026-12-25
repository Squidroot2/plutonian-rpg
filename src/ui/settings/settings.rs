use super::slider::{self, Slider, SliderTrack, SliderValues};
use crate::{
    audio_mix::{AudioCategory, CategorizedPlayback, EffectsVolume, MusicVolume},
    camera::{
        AntiAliasingPreference, BloomPreference, FollowCamera, MouseSensitivity, SsaoPreference,
        SsaoSupport, resolve_anti_aliasing,
    },
    config::{self, ConfigFile},
    controls::{Binding, Control, KeybindCategory, KeybindSlot, Keybinds},
    pause::PauseInputSystems,
    quest::AutoTrackNewQuests,
    quest::QuestJournal,
    ui,
    ui::menu_ui::{self, set_display},
    ui::title::TitleInput,
    ui::tutorial::{TutorialSystems, TutorialTips},
    world::DirectionalShadowPreference,
};
use az::CheckedAs;
use bevy::{
    audio::{GlobalVolume, Volume},
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    input::{InputSystems, mouse::AccumulatedMouseScroll},
    pbr::ScreenSpaceAmbientOcclusion,
    picking::hover::PickingInteraction,
    prelude::*,
    ui::{RelativeCursorPosition, UiSystems},
    window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode},
};
use strum::VariantArray;

pub(crate) const FULLSCREEN_MODE: WindowMode =
    WindowMode::BorderlessFullscreen(MonitorSelection::Primary);

#[derive(Resource, Clone, Copy, PartialEq)]
pub(super) struct MasterVolume(pub(super) f32);

#[derive(Resource, Clone, Copy, PartialEq, Eq)]
struct VsyncEnabled(bool);

/// Whether contextual tutorial popups are shown during play.
/// Synced onto [`TutorialTips`] at startup and whenever toggled via
/// `apply_tutorials`.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TutorialsEnabled(pub(crate) bool);

/// Whether SSAO can run on this device. A missing capability resource
/// (apps without the camera plugin) counts as unsupported, so the
/// Settings label never reports SSAO active when it cannot render.
fn ssao_supported(support: Option<&SsaoSupport>) -> bool {
    support.is_some_and(|support| support.0)
}

/// The window presentation mode for a VSync setting: on follows the
/// display refresh, off uncaps frame pacing.
pub(crate) fn vsync_present_mode(enabled: bool) -> PresentMode {
    if enabled {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}

pub(crate) struct SettingsPlugin {
    /// Use an isolated temporary config file instead of the player's real one.
    pub(crate) smoke: bool,
    /// Register render-pass GPU, entity-count, and sysinfo diagnostics and show them in the FPS overlay.
    pub(crate) diagnostics: bool,
    /// Override the directory containing `config.toml`, if any.
    pub(crate) directory: Option<std::path::PathBuf>,
    /// Force the starting VSync state instead of the config's, when set.
    /// The smoke benchmark runs uncapped intrinsically, so it forces off.
    pub(crate) vsync_override: Option<bool>,
}

#[derive(Resource, Clone, Copy, PartialEq, Eq)]
struct DiagnosticsEnabled(bool);

#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FpsPosition {
    #[default]
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
    Disabled,
}

impl FpsPosition {
    fn next(self) -> Self {
        match self {
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::BottomRight,
            Self::BottomRight => Self::BottomLeft,
            Self::BottomLeft => Self::Disabled,
            Self::Disabled => Self::TopLeft,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top left",
            Self::TopRight => "Top right",
            Self::BottomRight => "Bottom right",
            Self::BottomLeft => "Bottom left",
            Self::Disabled => "Off",
        }
    }
}

#[derive(Component)]
struct FpsCounter;

#[derive(Resource, Default)]
pub(crate) struct SettingsMenu {
    open: bool,
    page: Section,
    capture: Option<(Control, KeybindSlot)>,
    /// Whether the Restore defaults confirmation prompt is showing in
    /// place of the Keybinds list. The prompt changes no bindings until
    /// it is confirmed.
    confirming_reset: bool,
    notice: String,
}

impl SettingsMenu {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(crate) fn is_keybinds_open(&self) -> bool {
        self.open && self.page == Section::Keybinds
    }

    pub(super) fn active_section(&self) -> Section {
        if self.capture.is_some() {
            Section::Capture
        } else if self.confirming_reset {
            Section::ResetConfirm
        } else {
            self.page
        }
    }

    #[cfg(feature = "smoke")]
    pub(crate) fn rebind_capture(&self) -> Option<(Control, KeybindSlot)> {
        self.capture
    }

    pub(crate) fn open(&mut self) {
        *self = Self {
            open: true,
            ..default()
        };
    }
}

#[derive(Component)]
pub(crate) struct SettingsPanel;

#[derive(Component)]
struct SettingsTitle;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    Categories,
    Display,
    Gameplay,
    Sound,
    Controls,
    Keybinds,
    Capture,
    ResetConfirm,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Categories => "Settings",
            Self::Display => "Display",
            Self::Gameplay => "Gameplay",
            Self::Sound => "Sound",
            Self::Controls => "Controls",
            Self::Keybinds | Self::Capture | Self::ResetConfirm => "Keybinds",
        }
    }

    fn parent_action(self) -> Option<Action> {
        match self {
            Self::Display => Some(Action::OpenDisplay),
            Self::Gameplay => Some(Action::OpenGameplay),
            Self::Sound => Some(Action::OpenSound),
            Self::Controls => Some(Action::OpenControls),
            Self::Keybinds => Some(Action::Keybinds),
            Self::Categories | Self::Capture | Self::ResetConfirm => None,
        }
    }
}

#[derive(Component)]
pub(crate) struct KeybindsPane;

/// The row holding the scrolling pane beside its scrollbar, above the
/// always-visible footer buttons.
#[derive(Component)]
struct KeybindsListRow;

/// Vertical margin above the title and below the page body.
const SETTINGS_VERTICAL_MARGIN_PX: f32 = 12.0;
/// Gap between the keybind rows and their scrollbar.
const KEYBINDS_SCROLLBAR_GAP_PX: f32 = 8.0;

#[derive(Component)]
pub(crate) struct ActionLabel(pub(crate) Action);

#[derive(Component)]
struct CapturePrompt;

#[derive(Component)]
struct CaptureNotice;

#[derive(Component)]
struct AntiAliasingNotice;

#[derive(Component)]
struct SsaoNotice;

#[derive(Component)]
struct BloomNotice;

#[derive(Component)]
struct DirectionalShadowsNotice;

/// Explains a Music edit that cannot be heard yet.
#[derive(Component)]
struct SilentMusicNotice;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    OpenDisplay,
    OpenGameplay,
    OpenSound,
    OpenControls,
    ToggleDisplay,
    ToggleVsync,
    CycleAntiAliasing,
    CycleBloom,
    CycleDirectionalShadows,
    ToggleSsao,
    CycleFps,
    ToggleAutoTrack,
    ToggleTutorials,
    Keybinds,
    Rebind(Control, KeybindSlot),
    ResetBindings,
    CancelResetBindings,
    ConfirmResetBindings,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionTarget {
    Slider(Slider),
    Action(Action),
}

impl Default for SelectionTarget {
    fn default() -> Self {
        Self::Action(Action::OpenDisplay)
    }
}

/// Keyboard selection over the visible settings screen, mirroring the
/// pause and sleep menus. Kept separate from `SettingsMenu` so moving the
/// highlight does not mark the menu itself as changed (opening the menu
/// relies on change detection to swallow the key that opened it).
#[derive(Resource, Default)]
pub(super) struct SettingsSelection(pub(super) SelectionTarget);

fn page_targets(section: Section) -> Vec<SelectionTarget> {
    match section {
        Section::Categories => vec![
            SelectionTarget::Action(Action::OpenDisplay),
            SelectionTarget::Action(Action::OpenGameplay),
            SelectionTarget::Action(Action::OpenSound),
            SelectionTarget::Action(Action::OpenControls),
            SelectionTarget::Action(Action::Back),
        ],
        Section::Display => vec![
            SelectionTarget::Action(Action::ToggleDisplay),
            SelectionTarget::Action(Action::ToggleVsync),
            SelectionTarget::Action(Action::CycleAntiAliasing),
            SelectionTarget::Action(Action::CycleBloom),
            SelectionTarget::Action(Action::CycleDirectionalShadows),
            SelectionTarget::Action(Action::ToggleSsao),
            SelectionTarget::Action(Action::CycleFps),
            SelectionTarget::Action(Action::Back),
        ],
        Section::Gameplay => vec![
            SelectionTarget::Action(Action::ToggleAutoTrack),
            SelectionTarget::Action(Action::ToggleTutorials),
            SelectionTarget::Action(Action::Back),
        ],
        Section::Sound => vec![
            SelectionTarget::Slider(Slider::MasterVolume),
            SelectionTarget::Slider(Slider::MusicVolume),
            SelectionTarget::Slider(Slider::EffectsVolume),
            SelectionTarget::Action(Action::Back),
        ],
        Section::Controls => vec![
            SelectionTarget::Slider(Slider::MouseSensitivity),
            SelectionTarget::Action(Action::Keybinds),
            SelectionTarget::Action(Action::Back),
        ],
        Section::Keybinds => keybind_targets(),
        Section::Capture => Vec::new(),
        Section::ResetConfirm => vec![
            SelectionTarget::Action(Action::CancelResetBindings),
            SelectionTarget::Action(Action::ConfirmResetBindings),
        ],
    }
}

fn keybind_targets() -> Vec<SelectionTarget> {
    let mut targets = Vec::new();
    for category in [
        KeybindCategory::Gameplay,
        KeybindCategory::Menu,
        KeybindCategory::MenuShortcuts,
    ] {
        for control in Control::VARIANTS
            .iter()
            .filter(|control| control.keybind_category() == category)
        {
            targets.extend([
                SelectionTarget::Action(Action::Rebind(*control, KeybindSlot::Primary)),
                SelectionTarget::Action(Action::Rebind(*control, KeybindSlot::Secondary)),
            ]);
        }
    }
    targets.extend([
        SelectionTarget::Action(Action::ResetBindings),
        SelectionTarget::Action(Action::Back),
    ]);
    targets
}

fn adjacent_target(
    targets: &[SelectionTarget],
    current: SelectionTarget,
    direction: isize,
) -> SelectionTarget {
    let index = targets
        .iter()
        .position(|target| *target == current)
        .expect("settings selection belongs to the visible screen");
    let index = isize::try_from(index).expect("settings target count fits in isize");
    let length = isize::try_from(targets.len()).expect("settings target count fits in isize");
    let index = (index + direction).rem_euclid(length);
    targets[usize::try_from(index).expect("remainder is non-negative")]
}

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        // Load the persisted bindings once so every consumer reads the
        // configured bindings from the first frame.
        let path = config::select_config_file(self.smoke, self.directory.clone());
        let bindings = config::load_keybinds(path.as_deref());
        let master_volume = MasterVolume(config::load_master_volume(path.as_deref()));
        let music_volume = MusicVolume(config::load_music_volume(path.as_deref()));
        let effects_volume = EffectsVolume(config::load_effects_volume(path.as_deref()));
        let mouse_sensitivity = MouseSensitivity(config::load_mouse_sensitivity(path.as_deref()));
        let vsync_enabled = VsyncEnabled(
            self.vsync_override
                .unwrap_or_else(|| config::load_vsync(path.as_deref())),
        );
        let anti_aliasing = AntiAliasingPreference(config::load_anti_aliasing(path.as_deref()));
        let auto_track_new_quests =
            AutoTrackNewQuests(config::load_auto_track_new_quests(path.as_deref()));
        let tutorials_enabled = TutorialsEnabled(config::load_tutorials(path.as_deref()));
        let ssao_preference = SsaoPreference(config::load_ssao(path.as_deref()));
        let bloom_preference = BloomPreference(config::load_bloom(path.as_deref()));
        let directional_shadow_preference =
            DirectionalShadowPreference(config::load_directional_shadows(path.as_deref()));
        // The desktop app gets the scrollbar observers from `DefaultPlugins`;
        // headless apps using only this plugin register them here instead.
        // Those observers read `UiScale`, which only the UI plugin inserts,
        // so supply its default when this app has no UI plugin.
        if app.world().get_resource::<bevy::ui::UiScale>().is_none() {
            app.insert_resource(bevy::ui::UiScale::default());
        }
        if !app.is_plugin_added::<bevy::ui_widgets::ScrollbarPlugin>() {
            app.add_plugins(bevy::ui_widgets::ScrollbarPlugin);
        }
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .insert_resource(DiagnosticsEnabled(
                cfg!(feature = "diagnostics") && self.diagnostics,
            ))
            .insert_resource(FpsPosition::default())
            .insert_resource(SettingsMenu::default())
            .insert_resource(ConfigFile(path))
            .insert_resource(master_volume)
            .insert_resource(music_volume)
            .insert_resource(effects_volume)
            .insert_resource(mouse_sensitivity)
            .insert_resource(vsync_enabled)
            .insert_resource(anti_aliasing)
            .insert_resource(auto_track_new_quests)
            .insert_resource(tutorials_enabled)
            .insert_resource(ssao_preference)
            .insert_resource(bloom_preference)
            .insert_resource(directional_shadow_preference)
            .insert_resource(GlobalVolume::default())
            .insert_resource(bindings)
            .init_resource::<SettingsSelection>()
            .add_systems(Startup, setup)
            .add_systems(
                PreUpdate,
                navigate
                    .after(InputSystems)
                    .after(TitleInput)
                    .after(PauseInputSystems),
            )
            .add_systems(
                Update,
                (
                    refresh_panel,
                    refresh_labels,
                    refresh_button_colors,
                    refresh_fps,
                    apply_master_volume,
                    refresh_music_notice,
                    apply_vsync,
                    apply_auto_track,
                    apply_tutorials.before(TutorialSystems),
                    slider::refresh,
                ),
            )
            .add_systems(
                Update,
                (select_hovered_target, style_selected_target)
                    .chain()
                    .after(crate::interaction::InteractionSystems),
            )
            .add_systems(
                PostUpdate,
                (menu_ui::sync_scrollbars, scroll_keybinds)
                    .chain()
                    .after(UiSystems::Layout),
            );
        if let Some(mut tips) = app.world_mut().get_resource_mut::<TutorialTips>() {
            tips.set_enabled(tutorials_enabled.0);
        }
        #[cfg(feature = "diagnostics")]
        if self.diagnostics {
            if !app.is_plugin_added::<bevy::render::diagnostic::RenderDiagnosticsPlugin>() {
                app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
            }
            app.add_plugins((
                bevy::diagnostic::EntityCountDiagnosticsPlugin::default(),
                bevy::diagnostic::SystemInformationDiagnosticsPlugin,
            ));
        }
    }
}

#[cfg(feature = "smoke")]
pub(crate) fn hide_fps_for_capture(app: &mut App) {
    app.insert_resource(FpsPosition::Disabled);
}

fn apply_master_volume(volume: Res<MasterVolume>, mut global: ResMut<GlobalVolume>) {
    if volume.is_changed() {
        global.volume = Volume::Linear(volume.0);
    }
}

/// Show the saved-for-later explanation only while no Music sound exists.
/// Idle while Settings is closed, so play pays nothing for it.
fn refresh_music_notice(
    settings: Res<SettingsMenu>,
    sounds: Query<&CategorizedPlayback>,
    mut notices: Query<&mut Node, With<SilentMusicNotice>>,
) {
    if !settings.is_open() {
        return;
    }
    let silent = !sounds
        .iter()
        .any(|sound| sound.category == AudioCategory::Music);
    for mut node in &mut notices {
        set_display(&mut node, silent);
    }
}

fn apply_vsync(vsync: Res<VsyncEnabled>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    if vsync.is_changed()
        && let Ok(mut window) = windows.single_mut()
    {
        window.present_mode = vsync_present_mode(vsync.0);
    }
}

/// Mirror the preference onto the live journal. Setting it never
/// rewrites the current tracked list; only future activations read it.
/// The mutable journal access happens only when the journal's value
/// actually differs, so idle frames and unrelated settings activations
/// leave the journal's change tick untouched.
fn apply_auto_track(
    auto_track: Res<AutoTrackNewQuests>,
    mut journal: Option<ResMut<QuestJournal>>,
) {
    if !auto_track.is_changed() {
        return;
    }
    let differs = journal
        .as_deref()
        .is_some_and(|journal| journal.auto_track_enabled() != auto_track.0);
    if differs && let Some(journal) = journal.as_deref_mut() {
        journal.set_auto_track_enabled(auto_track.0);
    }
}

/// Mirror the preference onto the live tutorial tip manager. Turning it
/// off clears active and waiting tips at once; turning it back on leaves
/// cleared history empty so only currently relevant requests appear.
/// Mutable access happens only when the manager's value actually differs,
/// so idle frames and unrelated settings activations leave `TutorialTips`
/// untouched.
fn apply_tutorials(tutorials: Res<TutorialsEnabled>, mut tips: Option<ResMut<TutorialTips>>) {
    if !tutorials.is_changed() {
        return;
    }
    let differs = tips
        .as_deref()
        .is_some_and(|tips| tips.is_enabled() != tutorials.0);
    if differs && let Some(tips) = tips.as_deref_mut() {
        tips.set_enabled(tutorials.0);
    }
}

fn setup(mut commands: Commands) {
    commands.spawn((
        FpsCounter,
        Text::new("FPS: --"),
        ui::text_style(15.0),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(4),
            ..default()
        },
        GlobalZIndex(100),
        Pickable::IGNORE,
    ));
    commands
        .spawn((
            SettingsPanel,
            Visibility::Hidden,
            GlobalZIndex(60),
            BackgroundColor(Color::srgb(0.018, 0.035, 0.055)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                padding: UiRect::vertical(px(SETTINGS_VERTICAL_MARGIN_PX)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(16),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn((
                SettingsTitle,
                Text::new("Settings"),
                ui::text_style(30.0),
                Pickable::IGNORE,
            ));
            spawn_button_section(
                panel,
                Section::Categories,
                &[
                    Action::OpenDisplay,
                    Action::OpenGameplay,
                    Action::OpenSound,
                    Action::OpenControls,
                    Action::Back,
                ],
            );
            spawn_display_section(panel);
            spawn_button_section(
                panel,
                Section::Gameplay,
                &[
                    Action::ToggleAutoTrack,
                    Action::ToggleTutorials,
                    Action::Back,
                ],
            );
            spawn_sound_section(panel);
            spawn_controls_section(panel);
            spawn_keybinds_section(panel);
            spawn_capture_section(panel);
            spawn_reset_confirm_section(panel);
        });
}

fn spawn_button_section(panel: &mut ChildSpawnerCommands, section: Section, actions: &[Action]) {
    panel
        .spawn((section, section_layout()))
        .with_children(|menu| {
            for &action in actions {
                spawn_button(menu, action, percent(100));
            }
        });
}

fn spawn_display_section(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((Section::Display, section_layout()))
        .with_children(|menu| {
            for action in [
                Action::ToggleDisplay,
                Action::ToggleVsync,
                Action::CycleAntiAliasing,
            ] {
                spawn_button(menu, action, percent(100));
            }
            spawn_notice(menu, AntiAliasingNotice, "");
            spawn_button(menu, Action::CycleBloom, percent(100));
            spawn_notice(menu, BloomNotice, "");
            spawn_button(menu, Action::CycleDirectionalShadows, percent(100));
            spawn_notice(menu, DirectionalShadowsNotice, "");
            spawn_button(menu, Action::ToggleSsao, percent(100));
            spawn_notice(menu, SsaoNotice, "");
            for action in [Action::CycleFps, Action::Back] {
                spawn_button(menu, action, percent(100));
            }
        });
}

/// A wrapped explanation under a row, hidden until its owner shows it.
/// Owners whose wording varies pass empty `text` and fill it in later.
fn spawn_notice(parent: &mut ChildSpawnerCommands, marker: impl Component, text: &str) {
    parent.spawn((
        marker,
        Text::new(text),
        TextFont {
            font_size: 13.0.into(),
            ..default()
        },
        TextColor(Color::srgb(0.95, 0.82, 0.45)),
        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
        Node {
            display: Display::None,
            width: percent(100),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn spawn_sound_section(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((Section::Sound, section_layout()))
        .with_children(|menu| {
            slider::spawn_row(menu, Slider::MasterVolume);
            slider::spawn_row(menu, Slider::MusicVolume);
            spawn_notice(
                menu,
                SilentMusicNotice,
                "No music is playing. Your Music level is saved for future playback.",
            );
            slider::spawn_row(menu, Slider::EffectsVolume);
            spawn_button(menu, Action::Back, percent(100));
        });
}

fn spawn_controls_section(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((Section::Controls, section_layout()))
        .with_children(|menu| {
            slider::spawn_row(menu, Slider::MouseSensitivity);
            for action in [Action::Keybinds, Action::Back] {
                spawn_button(menu, action, percent(100));
            }
        });
}

fn spawn_keybinds_section(panel: &mut ChildSpawnerCommands) {
    // The container grows to fill the panel below the title, so the whole
    // list fits on tall windows and scrolls beside its scrollbar on short
    // ones. The list row takes the shrink when the window is short; the
    // footer buttons below it never shrink or scroll away. The scrollbar
    // sits in the row instead of over the bindings.
    panel
        .spawn((
            Section::Keybinds,
            Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: px(0),
                ..section_layout()
            },
        ))
        .with_children(|menu| {
            menu.spawn((
                KeybindsListRow,
                // The row spans pane, gap and scrollbar, so wheel-over-row
                // scrolling can key off this cursor too.
                RelativeCursorPosition::default(),
                Node {
                    width: percent(100),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Stretch,
                    column_gap: px(KEYBINDS_SCROLLBAR_GAP_PX),
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_height: px(0),
                    ..default()
                },
            ))
            .with_children(|row| {
                let mut pane = row.spawn((
                    KeybindsPane,
                    ScrollPosition::default(),
                    RelativeCursorPosition::default(),
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(8),
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        min_width: px(0),
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                ));
                let pane_entity = pane.id();
                pane.with_children(|menu| {
                    for (category, header) in [
                        (KeybindCategory::Gameplay, "Gameplay"),
                        (KeybindCategory::Menu, "Menu"),
                        (KeybindCategory::MenuShortcuts, "Menu shortcuts"),
                    ] {
                        menu.spawn((Text::new(header), ui::text_style(20.0), Pickable::IGNORE));
                        menu.spawn(Node {
                            width: percent(100),
                            flex_direction: FlexDirection::Column,
                            flex_shrink: 0.0,
                            row_gap: px(4),
                            ..default()
                        })
                        .with_children(|table| {
                            for control in Control::VARIANTS
                                .iter()
                                .filter(|control| control.keybind_category() == category)
                            {
                                spawn_keybind_row(table, *control);
                            }
                        });
                    }
                });
                menu_ui::spawn_vertical_scrollbar(row, pane_entity);
            });
            spawn_footer_button(menu, Action::ResetBindings);
            spawn_footer_button(menu, Action::Back);
        });
}

/// A Keybinds footer button: full page width like the other pages'
/// buttons, but never shrunk by a short window, so both buttons stay
/// fully visible below the list at any scroll position.
fn spawn_footer_button(parent: &mut ChildSpawnerCommands, action: Action) {
    spawn_button_with_flex_shrink(parent, action, percent(100), 0.0);
}

fn spawn_capture_section(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((Section::Capture, section_layout()))
        .with_children(|menu| {
            menu.spawn((CapturePrompt, Text::default(), ui::text_style(18.0)));
            menu.spawn((
                CaptureNotice,
                Text::default(),
                TextFont {
                    font_size: 22.0.into(),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.22, 0.22)),
                TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                Node {
                    width: percent(100),
                    ..default()
                },
                Pickable::IGNORE,
            ));
            menu.spawn((
                Text::new("Delete to clear · Esc to cancel"),
                ui::text_style(16.0),
            ));
        });
}

/// The Restore defaults confirmation prompt, shown in place of the
/// Keybinds list under the same title, like the capture prompt. Cancel
/// comes first so a second Menu Action press cannot confirm by accident.
fn spawn_reset_confirm_section(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((Section::ResetConfirm, section_layout()))
        .with_children(|menu| {
            menu.spawn((
                Text::new(
                    "Restore all keybinds to their defaults? \
                     Your current bindings will be lost.",
                ),
                ui::text_style(18.0),
                TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                Node {
                    width: percent(100),
                    ..default()
                },
                Pickable::IGNORE,
            ));
            spawn_button(menu, Action::CancelResetBindings, percent(100));
            spawn_button(menu, Action::ConfirmResetBindings, percent(100));
        });
}

fn entity_section(
    mut entity: Entity,
    sections: &Query<&Section>,
    parents: &Query<&ChildOf>,
) -> Option<Section> {
    loop {
        if let Ok(&section) = sections.get(entity) {
            return Some(section);
        }
        entity = parents.get(entity).ok()?.parent();
    }
}

fn select_hovered_target(
    mut pointer: crate::ui::menu_ui::MenuPointer,
    settings: Res<SettingsMenu>,
    mut selection: ResMut<SettingsSelection>,
    actions: Query<(&Action, &ComputedNode)>,
    tracks: Query<(&Slider, &ComputedNode), With<SliderTrack>>,
    sections: Query<&Section>,
    parents: Query<&ChildOf>,
    drags: Query<&bevy::ui_widgets::ScrollbarDragState>,
) {
    let target = pointer.target(|entity| {
        if !settings.open || settings.capture.is_some() {
            return None;
        }
        let active = settings.active_section();
        if entity_section(entity, &sections, &parents) != Some(active) {
            return None;
        }
        let targets = page_targets(active);
        if let Ok((&action, node)) = actions.get(entity) {
            let target = SelectionTarget::Action(action);
            return (targets.contains(&target) && node.size != Vec2::ZERO).then_some(target);
        }
        let (&slider, node) = tracks.get(entity).ok()?;
        let target = SelectionTarget::Slider(slider);
        (targets.contains(&target) && node.size != Vec2::ZERO).then_some(target)
    });
    // Moves are consumed above either way. While the scrollbar thumb is
    // being dragged, a move drifting over the rows must not select them:
    // `scroll_keybinds` would then pull the list to the new selection and
    // fight the drag.
    let dragging = drags.iter().any(|drag| drag.dragging);
    if !dragging && let Some(target) = target {
        selection.0 = target;
    }
}

fn style_selected_target(
    selection: Res<SettingsSelection>,
    mut actions: Query<(&Action, &mut BorderColor), Without<SliderTrack>>,
    mut tracks: Query<(&Slider, &mut BorderColor), With<SliderTrack>>,
) {
    for (action, mut border) in &mut actions {
        border.set_if_neq(BorderColor::all(
            if selection.0 == SelectionTarget::Action(*action) {
                menu_ui::MENU_SELECTED_BORDER
            } else {
                menu_ui::MENU_IDLE_BORDER
            },
        ));
    }
    for (&slider, mut border) in &mut tracks {
        border.set_if_neq(BorderColor::all(
            if selection.0 == SelectionTarget::Slider(slider) {
                menu_ui::MENU_SELECTED_BORDER
            } else {
                menu_ui::MENU_IDLE_BORDER
            },
        ));
    }
}

fn section_layout() -> Node {
    Node {
        display: Display::None,
        width: px(560),
        max_width: percent(94),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(8),
        ..default()
    }
}

fn scroll_keybinds(
    settings: Res<SettingsMenu>,
    selection: Res<SettingsSelection>,
    wheel: Option<Res<AccumulatedMouseScroll>>,
    mut pane: Single<
        (
            Entity,
            &ComputedNode,
            &UiGlobalTransform,
            &RelativeCursorPosition,
            &mut ScrollPosition,
        ),
        With<KeybindsPane>,
    >,
    buttons: Query<(Entity, &Action, &ComputedNode, &UiGlobalTransform)>,
    rows: Query<&RelativeCursorPosition, With<KeybindsListRow>>,
    parents: Query<&ChildOf>,
    drags: Query<&bevy::ui_widgets::ScrollbarDragState>,
) {
    if !settings.is_open() || settings.active_section() != Section::Keybinds {
        return;
    }
    // The scrollbar drag owns the scroll position until it ends; bringing
    // the selected row into view meanwhile would make the list jump.
    if drags.iter().any(|drag| drag.dragging) {
        return;
    }
    let (pane_entity, list, list_transform, cursor, position) = &mut *pane;
    let wheel_delta = wheel.as_ref().map_or(0.0, |wheel| wheel.delta.y);
    if wheel_delta != 0.0 && cursor.cursor_over() {
        menu_ui::scroll_hovered(wheel_delta, cursor, list, position);
    } else if wheel_delta != 0.0
        && let Some(row_cursor) = rows.iter().find(|cursor| cursor.cursor_over())
    {
        // Over the scrollbar strip beside the pane (track or gap) the
        // wheel scrolls the same list instead of doing nothing.
        menu_ui::scroll_hovered(wheel_delta, row_cursor, list, position);
    } else if (settings.is_changed() || selection.is_changed())
        && let SelectionTarget::Action(selected) = selection.0
        // Only controls inside the scrolling list pull it along: the
        // footer buttons below the list are always visible, so selecting
        // one leaves the scroll position where it is.
        && let Some((_, _, row, row_transform)) = buttons.iter().find(|(entity, action, row, _)| {
            **action == selected
                && row.size() != Vec2::ZERO
                && parents
                    .iter_ancestors(*entity)
                    .any(|ancestor| ancestor == *pane_entity)
        })
    {
        menu_ui::scroll_row_into_view(list, list_transform, position, row, row_transform);
    }
}

fn spawn_keybind_row(parent: &mut ChildSpawnerCommands, control: Control) {
    parent
        .spawn(Node {
            width: percent(100),
            min_height: px(36),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Text::new(control.label()),
                ui::text_style(16.0),
                Pickable::IGNORE,
                Node {
                    width: percent(40),
                    ..default()
                },
            ));
            spawn_button(
                row,
                Action::Rebind(control, KeybindSlot::Primary),
                percent(28),
            );
            spawn_button(
                row,
                Action::Rebind(control, KeybindSlot::Secondary),
                percent(28),
            );
        });
}

fn spawn_button(parent: &mut ChildSpawnerCommands, action: Action, width: Val) -> Entity {
    spawn_button_with_flex_shrink(parent, action, width, 1.0)
}

fn spawn_button_with_flex_shrink(
    parent: &mut ChildSpawnerCommands,
    action: Action,
    width: Val,
    flex_shrink: f32,
) -> Entity {
    let mut button = parent.spawn((
        action,
        BackgroundColor(Color::srgb(0.05, 0.13, 0.17)),
        BorderColor::all(menu_ui::MENU_IDLE_BORDER),
        Node {
            width,
            min_height: px(36),
            flex_shrink,
            padding: UiRect::horizontal(px(4)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(3)),
            ..default()
        },
    ));
    button.observe(click).with_children(|button| {
        button.spawn((
            ActionLabel(action),
            Text::default(),
            ui::text_style(16.0),
            TextLayout::new(Justify::Center, LineBreak::WordBoundary),
            Pickable::IGNORE,
        ));
    });
    button.id()
}

/// The rendering preferences the shared activation path can change.
/// Grouped so activation systems stay within Bevy's parameter limit;
/// passing them as `ResMut` values keeps unrelated activations from
/// marking any of them changed.
#[derive(bevy::ecs::system::SystemParam)]
struct RenderingPreferences<'w> {
    vsync: ResMut<'w, VsyncEnabled>,
    anti_aliasing: ResMut<'w, AntiAliasingPreference>,
    bloom: ResMut<'w, BloomPreference>,
    directional_shadows: ResMut<'w, DirectionalShadowPreference>,
    ssao: ResMut<'w, SsaoPreference>,
    ssao_support: Option<Res<'w, SsaoSupport>>,
}

impl RenderingPreferences<'_> {
    fn ssao_is_supported(&self) -> bool {
        ssao_supported(self.ssao_support.as_deref())
    }
}

/// The rendering preferences `refresh_labels` reads, grouped so the
/// label system stays within Bevy's parameter limit.
#[derive(bevy::ecs::system::SystemParam)]
struct LabelRenderingPreferences<'w> {
    anti_aliasing: Res<'w, AntiAliasingPreference>,
    bloom: Res<'w, BloomPreference>,
    directional_shadows: Res<'w, DirectionalShadowPreference>,
    ssao: Res<'w, SsaoPreference>,
    ssao_support: Option<Res<'w, SsaoSupport>>,
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut settings: ResMut<SettingsMenu>,
    mut selection: ResMut<SettingsSelection>,
    mut bindings: ResMut<Keybinds>,
    mut fps: ResMut<FpsPosition>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut sliders: SliderValues,
    mut rendering: RenderingPreferences,
    ssao_cameras: Query<Has<ScreenSpaceAmbientOcclusion>, With<FollowCamera>>,
    mut auto_track: ResMut<AutoTrackNewQuests>,
    mut tutorials: ResMut<TutorialsEnabled>,
    config: Res<ConfigFile>,
    mut was_open: Local<bool>,
) {
    if !settings.is_open() {
        *was_open = false;
        // Closing Settings discards an open prompt rather than leaving
        // it armed for the next visit.
        if settings.confirming_reset {
            settings.confirming_reset = false;
        }
        return;
    }
    if !*was_open {
        // The menu just opened (possibly earlier in this same frame by the
        // title or pause menu): start on the visible screen's first row and
        // swallow the key that opened it so it cannot also activate a row.
        *was_open = true;
        let targets = page_targets(settings.active_section());
        if let Some(&first) = targets.first() {
            selection.0 = first;
        }
        return;
    }
    if settings.capture.is_some() {
        if keys.just_pressed(KeyCode::Escape) {
            if let Some((control, slot)) = settings.capture.take() {
                selection.0 = SelectionTarget::Action(Action::Rebind(control, slot));
            }
            settings.notice.clear();
            return;
        }
        let Some((control, slot)) = settings.capture else {
            unreachable!("capture was checked above");
        };
        // Keep the highlight on the row being rebound so navigation resumes
        // there when the capture ends.
        selection.0 = SelectionTarget::Action(Action::Rebind(control, slot));
        let binding = keys
            .get_just_pressed()
            .next()
            .copied()
            .map(Binding::Key)
            .or_else(|| {
                if control.accepts_mouse() {
                    mouse.get_just_pressed().next().copied().map(Binding::Mouse)
                } else {
                    None
                }
            });
        if let Some(binding) = binding {
            if matches!(binding, Binding::Key(KeyCode::Delete)) {
                bindings.clear_slot(control, slot);
                config.save(&bindings);
                settings.capture = None;
                settings.notice.clear();
            } else {
                match bindings.assign(control, slot, binding) {
                    Ok(()) => {
                        config.save(&bindings);
                        settings.capture = None;
                        settings.notice.clear();
                    }
                    Err(message) => settings.notice = message,
                }
            }
        }
        return;
    }
    // Esc closes only the confirmation prompt, returning to the list
    // with Restore defaults selected, like Esc cancelling a capture.
    // Other input falls through to the shared page navigation below,
    // which moves between and activates the prompt's two buttons.
    if settings.confirming_reset && keys.just_pressed(KeyCode::Escape) {
        settings.confirming_reset = false;
        selection.0 = SelectionTarget::Action(Action::ResetBindings);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        let ssao_active = ssao_cameras.iter().any(|has_ssao| has_ssao);
        let supported = rendering.ssao_is_supported();
        activate(
            Action::Back,
            &mut settings,
            &mut selection,
            &mut bindings,
            &mut fps,
            &mut windows,
            &config,
            &mut rendering.vsync,
            &mut rendering.anti_aliasing,
            &mut rendering.bloom,
            &mut rendering.directional_shadows,
            ssao_active,
            &mut rendering.ssao,
            supported,
            &mut auto_track,
            &mut tutorials,
        );
        if !settings.is_open() {
            *was_open = false;
        }
        return;
    }
    let targets = page_targets(settings.active_section());
    // A stale highlight (for example after a direct capture assignment in
    // tests) belongs to another screen: reset it to the first row.
    if !targets.contains(&selection.0) {
        selection.0 = targets[0];
    }
    let direction = menu_ui::menu_direction(&bindings, &keys);
    if direction != 0 {
        selection.0 = adjacent_target(&targets, selection.0, direction);
    }
    if let SelectionTarget::Slider(slider) = selection.0 {
        let direction = if bindings.just_pressed(Control::MenuLeft, &keys) {
            -1
        } else if bindings.just_pressed(Control::MenuRight, &keys) {
            1
        } else {
            0
        };
        if direction != 0 {
            sliders.step(slider, direction, &config);
        }
    }
    if bindings.just_pressed(Control::MenuAction, &keys)
        && let SelectionTarget::Action(action) = selection.0
    {
        let ssao_active = ssao_cameras.iter().any(|has_ssao| has_ssao);
        let supported = rendering.ssao_is_supported();
        activate(
            action,
            &mut settings,
            &mut selection,
            &mut bindings,
            &mut fps,
            &mut windows,
            &config,
            &mut rendering.vsync,
            &mut rendering.anti_aliasing,
            &mut rendering.bloom,
            &mut rendering.directional_shadows,
            ssao_active,
            &mut rendering.ssao,
            supported,
            &mut auto_track,
            &mut tutorials,
        );
        if !settings.is_open() {
            *was_open = false;
        }
    }
}

fn click(
    event: On<PointerClick>,
    actions: Query<&Action>,
    sections: Query<&Section>,
    parents: Query<&ChildOf>,
    mut settings: ResMut<SettingsMenu>,
    mut selection: ResMut<SettingsSelection>,
    mut bindings: ResMut<Keybinds>,
    mut fps: ResMut<FpsPosition>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut rendering: RenderingPreferences,
    ssao_cameras: Query<Has<ScreenSpaceAmbientOcclusion>, With<FollowCamera>>,
    mut auto_track: ResMut<AutoTrackNewQuests>,
    mut tutorials: ResMut<TutorialsEnabled>,
    config: Res<ConfigFile>,
) {
    let active = settings.active_section();
    if settings.is_open()
        && event.button == PointerButton::Primary
        && entity_section(event.entity, &sections, &parents) == Some(active)
        && let Ok(&action) = actions.get(event.entity)
        && page_targets(active).contains(&SelectionTarget::Action(action))
    {
        selection.0 = SelectionTarget::Action(action);
        let ssao_active = ssao_cameras.iter().any(|has_ssao| has_ssao);
        let supported = rendering.ssao_is_supported();
        activate(
            action,
            &mut settings,
            &mut selection,
            &mut bindings,
            &mut fps,
            &mut windows,
            &config,
            &mut rendering.vsync,
            &mut rendering.anti_aliasing,
            &mut rendering.bloom,
            &mut rendering.directional_shadows,
            ssao_active,
            &mut rendering.ssao,
            supported,
            &mut auto_track,
            &mut tutorials,
        );
    }
}

fn open_page(settings: &mut SettingsMenu, selection: &mut SettingsSelection, page: Section) {
    settings.page = page;
    if let Some(&first) = page_targets(page).first() {
        selection.0 = first;
    }
}

fn activate(
    action: Action,
    settings: &mut SettingsMenu,
    selection: &mut SettingsSelection,
    bindings: &mut Keybinds,
    fps: &mut FpsPosition,
    windows: &mut Query<&mut Window, With<PrimaryWindow>>,
    config: &ConfigFile,
    vsync: &mut VsyncEnabled,
    // Taken as `ResMut` values so passing them here does not deref
    // mutably: only the matching arm below marks its resource changed,
    // and unrelated activations cannot wake `apply_auto_track` or
    // `apply_tutorials`.
    anti_aliasing: &mut ResMut<AntiAliasingPreference>,
    bloom: &mut ResMut<BloomPreference>,
    directional_shadows: &mut ResMut<DirectionalShadowPreference>,
    ssao_active: bool,
    ssao: &mut ResMut<SsaoPreference>,
    ssao_is_supported: bool,
    auto_track: &mut ResMut<AutoTrackNewQuests>,
    tutorials: &mut ResMut<TutorialsEnabled>,
) {
    match action {
        Action::Back if settings.capture.take().is_some() => settings.notice.clear(),
        Action::Back if settings.confirming_reset => {
            settings.confirming_reset = false;
            selection.0 = SelectionTarget::Action(Action::ResetBindings);
        }
        Action::Back if settings.page == Section::Keybinds => {
            settings.page = Section::Controls;
            selection.0 = SelectionTarget::Action(Action::Keybinds);
        }
        Action::Back if let Some(restored) = settings.page.parent_action() => {
            settings.page = Section::Categories;
            selection.0 = SelectionTarget::Action(restored);
        }
        Action::Back => {
            settings.open = false;
            settings.confirming_reset = false;
        }
        Action::OpenDisplay => open_page(settings, selection, Section::Display),
        Action::OpenGameplay => open_page(settings, selection, Section::Gameplay),
        Action::OpenSound => open_page(settings, selection, Section::Sound),
        Action::OpenControls => open_page(settings, selection, Section::Controls),
        Action::Keybinds => open_page(settings, selection, Section::Keybinds),
        Action::CycleFps => *fps = fps.next(),
        Action::Rebind(control, slot) => {
            settings.capture = Some((control, slot));
            selection.0 = SelectionTarget::Action(Action::Rebind(control, slot));
            settings.notice.clear();
        }
        // Choosing Restore defaults only opens the prompt, with Cancel
        // selected, so no single press can lose every custom binding.
        Action::ResetBindings => {
            settings.confirming_reset = true;
            selection.0 = SelectionTarget::Action(Action::CancelResetBindings);
        }
        Action::CancelResetBindings => {
            settings.confirming_reset = false;
            selection.0 = SelectionTarget::Action(Action::ResetBindings);
        }
        Action::ConfirmResetBindings => {
            reset_bindings(bindings, config);
            settings.confirming_reset = false;
            selection.0 = SelectionTarget::Action(Action::ResetBindings);
        }
        Action::ToggleVsync => {
            vsync.0 = !vsync.0;
            config.save_vsync(vsync.0);
        }
        Action::CycleAntiAliasing => {
            let resolved = resolve_anti_aliasing(anti_aliasing.0, ssao_active);
            let next = resolved.effective.next(!ssao_active);
            anti_aliasing.0 = next;
            config.save_anti_aliasing(next);
        }
        Action::CycleBloom => {
            let next = bloom.0.next();
            bloom.0 = next;
            config.save_bloom(next);
        }
        Action::CycleDirectionalShadows => {
            let next = directional_shadows.0.next();
            directional_shadows.0 = next;
            config.save_directional_shadows(next);
        }
        // Unsupported hardware cannot run SSAO, so the toggle leaves the
        // persisted preference untouched, mirroring the console command;
        // the label and notice report the effect as unavailable.
        Action::ToggleSsao if ssao_is_supported => {
            ssao.0 = !ssao.0;
            config.save_ssao(ssao.0);
        }
        Action::ToggleSsao => {}
        Action::ToggleAutoTrack => {
            auto_track.0 = !auto_track.0;
            config.save_auto_track_new_quests(auto_track.0);
        }
        Action::ToggleTutorials => {
            tutorials.0 = !tutorials.0;
            config.save_tutorials(tutorials.0);
        }
        Action::ToggleDisplay => {
            if let Ok(mut window) = windows.single_mut() {
                window.mode = if window.mode == WindowMode::Windowed {
                    FULLSCREEN_MODE
                } else {
                    WindowMode::Windowed
                };
            }
        }
    }
}

/// Restore defaults and persist them, so a reset survives the next launch.
fn reset_bindings(bindings: &mut Keybinds, config: &ConfigFile) {
    *bindings = Keybinds::default();
    config.save(bindings);
}

fn refresh_panel(
    settings: Res<SettingsMenu>,
    mut panel: Query<&mut Visibility, With<SettingsPanel>>,
    mut title: Query<
        &mut Text,
        (
            With<SettingsTitle>,
            Without<CapturePrompt>,
            Without<CaptureNotice>,
        ),
    >,
    mut sections: Query<(&Section, &mut Node)>,
    mut prompt: Query<
        &mut Text,
        (
            With<CapturePrompt>,
            Without<SettingsTitle>,
            Without<CaptureNotice>,
        ),
    >,
    mut notice: Query<
        &mut Text,
        (
            With<CaptureNotice>,
            Without<SettingsTitle>,
            Without<CapturePrompt>,
        ),
    >,
) {
    if !settings.is_changed() {
        return;
    }
    if let Ok(mut visibility) = panel.single_mut() {
        visibility.set_if_neq(if settings.is_open() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let visible = settings.active_section();
    if let Ok(mut text) = title.single_mut() {
        text.set_if_neq(Text::new(visible.title()));
    }
    for (section, mut node) in &mut sections {
        set_display(&mut node, *section == visible);
    }
    if let Some((control, _)) = settings.capture
        && let Ok(mut text) = prompt.single_mut()
    {
        let input = if control.accepts_mouse() {
            "a key or mouse button"
        } else {
            "a key"
        };
        text.set_if_neq(Text::new(format!("Press {input} for {}.", control.label())));
    }
    if let Ok(mut text) = notice.single_mut() {
        text.set_if_neq(Text::new(&settings.notice));
    }
}

fn refresh_labels(
    settings: Res<SettingsMenu>,
    bindings: Res<Keybinds>,
    fps: Res<FpsPosition>,
    vsync: Res<VsyncEnabled>,
    rendering: LabelRenderingPreferences,
    ssao_cameras: Query<Has<ScreenSpaceAmbientOcclusion>, With<FollowCamera>>,
    auto_track: Res<AutoTrackNewQuests>,
    tutorials: Res<TutorialsEnabled>,
    windows: Query<Ref<Window>, With<PrimaryWindow>>,
    mut labels: Query<
        (&ActionLabel, &mut Text),
        (
            Without<AntiAliasingNotice>,
            Without<SsaoNotice>,
            Without<BloomNotice>,
            Without<DirectionalShadowsNotice>,
        ),
    >,
    mut aa_notice: Query<
        (&mut Node, &mut Text),
        (
            With<AntiAliasingNotice>,
            Without<SsaoNotice>,
            Without<BloomNotice>,
            Without<DirectionalShadowsNotice>,
        ),
    >,
    mut ssao_notice: Query<
        (&mut Node, &mut Text),
        (
            With<SsaoNotice>,
            Without<AntiAliasingNotice>,
            Without<BloomNotice>,
            Without<DirectionalShadowsNotice>,
        ),
    >,
    mut bloom_notice: Query<
        (&mut Node, &mut Text),
        (
            With<BloomNotice>,
            Without<AntiAliasingNotice>,
            Without<SsaoNotice>,
            Without<DirectionalShadowsNotice>,
        ),
    >,
    mut directional_shadows_notice: Query<
        (&mut Node, &mut Text),
        (
            With<DirectionalShadowsNotice>,
            Without<AntiAliasingNotice>,
            Without<SsaoNotice>,
            Without<BloomNotice>,
        ),
    >,
    mut last_ssao_active: Local<Option<bool>>,
) {
    let window = windows.single().ok();
    let ssao_active = ssao_cameras.iter().any(|has_ssao| has_ssao);
    let ssao_changed = *last_ssao_active != Some(ssao_active);
    let supported = ssao_supported(rendering.ssao_support.as_deref());
    let support_changed = rendering
        .ssao_support
        .as_ref()
        .is_some_and(|support| support.is_changed());
    if settings.is_open()
        && (settings.is_changed()
            || bindings.is_changed()
            || fps.is_changed()
            || vsync.is_changed()
            || rendering.anti_aliasing.is_changed()
            || rendering.bloom.is_changed()
            || rendering.directional_shadows.is_changed()
            || ssao_changed
            || rendering.ssao.is_changed()
            || support_changed
            || auto_track.is_changed()
            || tutorials.is_changed()
            || window.as_ref().is_some_and(|window| window.is_changed()))
    {
        *last_ssao_active = Some(ssao_active);
        let resolved = resolve_anti_aliasing(rendering.anti_aliasing.0, ssao_active);
        for (label, mut text) in &mut labels {
            let title = match label.0 {
                Action::OpenDisplay => "Display".into(),
                Action::OpenGameplay => "Gameplay".into(),
                Action::OpenSound => "Sound".into(),
                Action::OpenControls => "Controls".into(),
                Action::ToggleDisplay
                    if window
                        .as_ref()
                        .is_some_and(|window| window.mode == WindowMode::Windowed) =>
                {
                    "Display mode: Windowed".into()
                }
                Action::ToggleDisplay => "Display mode: Fullscreen".into(),
                Action::ToggleVsync => {
                    format!("VSync: {}", if vsync.0 { "On" } else { "Off" })
                }
                Action::CycleAntiAliasing if resolved.ssao_fallback => {
                    format!(
                        "Anti-aliasing: {} (SSAO fallback)",
                        resolved.effective.label()
                    )
                }
                Action::CycleAntiAliasing => {
                    format!("Anti-aliasing: {}", resolved.effective.label())
                }
                Action::CycleBloom => format!("Bloom: {}", rendering.bloom.0.label()),
                Action::CycleDirectionalShadows => format!(
                    "Directional shadows: {}",
                    rendering.directional_shadows.0.label()
                ),
                Action::ToggleSsao => {
                    let state = if !supported {
                        "Unavailable"
                    } else if rendering.ssao.0 {
                        "On"
                    } else {
                        "Off"
                    };
                    format!("Screen-space ambient occlusion (SSAO): {state}")
                }
                Action::CycleFps => format!("FPS counter: {}", fps.label()),
                Action::ToggleAutoTrack => format!(
                    "Auto-track new quests: {}",
                    if auto_track.0 { "On" } else { "Off" }
                ),
                Action::ToggleTutorials => {
                    format!("Tutorials: {}", if tutorials.0 { "On" } else { "Off" })
                }
                Action::Keybinds => "Keybinds".into(),
                Action::Rebind(control, KeybindSlot::Primary) => bindings
                    .get(control)
                    .map(|binding| binding.label())
                    .unwrap_or_else(|| "None".into()),
                Action::Rebind(control, KeybindSlot::Secondary) => bindings
                    .get_secondary(control)
                    .map(|binding| binding.label())
                    .unwrap_or_else(|| "None".into()),
                Action::ResetBindings | Action::ConfirmResetBindings => "Restore defaults".into(),
                Action::CancelResetBindings => "Cancel".into(),
                Action::Back => "Back (Esc)".into(),
            };
            text.set_if_neq(Text::new(title));
        }
        for (mut node, mut text) in &mut aa_notice {
            set_display(&mut node, resolved.ssao_fallback);
            if resolved.ssao_fallback {
                text.set_if_neq(Text::new(
                    "MSAA 4× is unavailable while SSAO is active; using SMAA until SSAO turns off or you select another mode.",
                ));
            }
        }
        for (mut node, mut text) in &mut ssao_notice {
            set_display(&mut node, !supported);
            if !supported {
                text.set_if_neq(Text::new(
                    "SSAO is unavailable on this GPU, so it stays off. It needs storage-texture support this device does not provide.",
                ));
            }
        }
        for (mut node, mut text) in &mut bloom_notice {
            set_display(&mut node, true);
            text.set_if_neq(Text::new(
                "Low reduces the resolution of the glow around bright objects.",
            ));
        }
        for (mut node, mut text) in &mut directional_shadows_notice {
            set_display(&mut node, true);
            text.set_if_neq(Text::new(
                "Low shortens the distance at which sunlight casts shadows.",
            ));
        }
    }
}

fn refresh_button_colors(
    mut buttons: Query<
        (&PickingInteraction, &mut BackgroundColor),
        (With<Action>, Changed<PickingInteraction>),
    >,
) {
    for (interaction, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(match interaction {
            PickingInteraction::None => Color::srgb(0.05, 0.13, 0.17),
            PickingInteraction::Hovered => Color::srgb(0.09, 0.22, 0.28),
            PickingInteraction::Pressed => Color::srgb(0.13, 0.30, 0.38),
        }));
    }
}

#[cfg(feature = "diagnostics")]
const MIB_PER_GIB: f64 = 1024.0;

#[derive(Clone, Copy, PartialEq, Eq)]
struct OverlayMetrics {
    fps: Option<u32>,
    #[cfg(feature = "diagnostics")]
    frame_tenths: Option<u32>,
    #[cfg(feature = "diagnostics")]
    gpu_tenths: Option<u32>,
    #[cfg(feature = "diagnostics")]
    entities: Option<u32>,
    #[cfg(feature = "diagnostics")]
    cpu_percent: Option<u32>,
    #[cfg(feature = "diagnostics")]
    mem_mib: Option<u32>,
}

fn smoothed_u32(
    diagnostics: &DiagnosticsStore,
    path: &bevy::diagnostic::DiagnosticPath,
    scale: f64,
    expect_msg: &'static str,
) -> Option<u32> {
    diagnostics
        .get(path)
        .and_then(|diagnostic| diagnostic.smoothed())
        .map(|value| value * scale)
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| value.round().checked_as::<u32>().expect(expect_msg))
}

#[cfg(feature = "diagnostics")]
fn top_level_gpu_tenths(diagnostics: &DiagnosticsStore) -> Option<u32> {
    let mut total_ms = 0.0;
    let mut found = false;
    for diagnostic in diagnostics.iter() {
        let path = diagnostic.path().as_str();
        if path.starts_with("render/")
            && path.ends_with("/elapsed_gpu")
            && path.matches('/').count() == 2
            && let Some(ms) = diagnostic.smoothed()
            && ms.is_finite()
            && ms >= 0.0
        {
            total_ms += ms;
            found = true;
        }
    }
    found.then(|| {
        (total_ms * 10.0)
            .round()
            .checked_as::<u32>()
            .expect("GPU pass frame time in tenths of ms is non-negative and fits in u32")
    })
}

fn read_overlay_metrics(
    diagnostics: &DiagnosticsStore,
    #[cfg_attr(
        not(feature = "diagnostics"),
        allow(
            unused_variables,
            reason = "extra diagnostics are only compiled with the diagnostics feature"
        )
    )]
    diagnostics_enabled: bool,
) -> OverlayMetrics {
    let fps = smoothed_u32(
        diagnostics,
        &FrameTimeDiagnosticsPlugin::FPS,
        1.0,
        "FPS is filtered finite and non-negative and frame rates fit in u32",
    );
    #[cfg(feature = "diagnostics")]
    if diagnostics_enabled {
        return OverlayMetrics {
            fps,
            frame_tenths: smoothed_u32(
                diagnostics,
                &FrameTimeDiagnosticsPlugin::FRAME_TIME,
                10.0,
                "frame time in tenths of ms is filtered finite and non-negative and fits in u32",
            ),
            gpu_tenths: top_level_gpu_tenths(diagnostics),
            entities: smoothed_u32(
                diagnostics,
                &bevy::diagnostic::EntityCountDiagnosticsPlugin::ENTITY_COUNT,
                1.0,
                "entity count is filtered finite and non-negative and fits in u32",
            ),
            cpu_percent: smoothed_u32(
                diagnostics,
                &bevy::diagnostic::SystemInformationDiagnosticsPlugin::PROCESS_CPU_USAGE,
                1.0,
                "CPU usage is filtered finite and non-negative and fits in u32",
            ),
            mem_mib: smoothed_u32(
                diagnostics,
                &bevy::diagnostic::SystemInformationDiagnosticsPlugin::PROCESS_MEM_USAGE,
                MIB_PER_GIB,
                "memory usage in MiB is filtered finite and non-negative and fits in u32",
            ),
        };
    }
    OverlayMetrics {
        fps,
        #[cfg(feature = "diagnostics")]
        frame_tenths: None,
        #[cfg(feature = "diagnostics")]
        gpu_tenths: None,
        #[cfg(feature = "diagnostics")]
        entities: None,
        #[cfg(feature = "diagnostics")]
        cpu_percent: None,
        #[cfg(feature = "diagnostics")]
        mem_mib: None,
    }
}

#[cfg(feature = "diagnostics")]
fn format_metric(label: &str, value: Option<u32>, suffix: &str) -> String {
    value.map_or_else(
        || format!("{label}: --"),
        |value| format!("{label}: {value}{suffix}"),
    )
}

#[cfg(feature = "diagnostics")]
fn format_tenths_metric(label: &str, tenths: Option<u32>, suffix: &str) -> String {
    tenths.map_or_else(
        || format!("{label}: --"),
        |tenths| format!("{label}: {}.{}{suffix}", tenths / 10, tenths % 10),
    )
}

fn format_overlay(
    metrics: OverlayMetrics,
    #[cfg_attr(
        not(feature = "diagnostics"),
        allow(
            unused_variables,
            reason = "extra diagnostics are only compiled with the diagnostics feature"
        )
    )]
    diagnostics_enabled: bool,
) -> String {
    let fps_line = metrics
        .fps
        .map_or_else(|| "FPS: --".into(), |fps| format!("FPS: {fps}"));
    #[cfg(feature = "diagnostics")]
    if diagnostics_enabled {
        return [
            fps_line,
            format_tenths_metric("Frame", metrics.frame_tenths, " ms"),
            format_tenths_metric("GPU", metrics.gpu_tenths, " ms"),
            format_metric("Entities", metrics.entities, ""),
            format_metric("CPU", metrics.cpu_percent, "%"),
            format_metric("Mem", metrics.mem_mib, " MiB"),
        ]
        .join("\n");
    }
    fps_line
}

fn refresh_fps(
    diagnostics: Res<DiagnosticsStore>,
    diagnostics_enabled: Res<DiagnosticsEnabled>,
    position: Res<FpsPosition>,
    mut counter: Query<(&mut Text, &mut Node, &mut Visibility), With<FpsCounter>>,
    mut last_metrics: Local<Option<OverlayMetrics>>,
) {
    let Ok((mut text, mut node, mut visibility)) = counter.single_mut() else {
        return;
    };
    if position.is_changed() {
        let left = matches!(*position, FpsPosition::TopLeft | FpsPosition::BottomLeft);
        let top = matches!(*position, FpsPosition::TopLeft | FpsPosition::TopRight);
        node.left = if left { px(12) } else { Val::Auto };
        node.right = if left { Val::Auto } else { px(12) };
        node.top = if top { px(4) } else { Val::Auto };
        node.bottom = if top { Val::Auto } else { px(4) };
    }
    let hidden = *position == FpsPosition::Disabled;
    visibility.set_if_neq(if hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    if hidden {
        return;
    }
    let metrics = read_overlay_metrics(&diagnostics, diagnostics_enabled.0);
    if *last_metrics != Some(metrics) {
        **text = format_overlay(metrics, diagnostics_enabled.0);
        *last_metrics = Some(metrics);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GameState, ui::title::TitlePlugin};
    use bevy::{asset::AssetPlugin, state::app::StatesPlugin};

    /// Settings under test use an isolated temporary config file so
    /// rebinding never touches the player's real configuration.
    fn test_plugin() -> SettingsPlugin {
        SettingsPlugin {
            smoke: true,
            diagnostics: false,
            directory: None,
            vsync_override: None,
        }
    }

    /// The canonical Sound page scenario: every level edits on its own
    /// from Title and Pause, by rebound keys, clicks and drags.
    #[test]
    fn volume_sliders_edit_independently_from_title_and_pause_and_survive_relaunch() {
        const SLIDERS: [Slider; 3] = [
            Slider::MasterVolume,
            Slider::MusicVolume,
            Slider::EffectsVolume,
        ];
        let dir = IsolatedConfigDir::new("volume_sliders");
        let levels = |app: &App| {
            [
                app.world().resource::<MasterVolume>().0,
                app.world().resource::<MusicVolume>().0,
                app.world().resource::<EffectsVolume>().0,
            ]
        };
        let saved = || {
            [
                config::load_master_volume(Some(&dir.file())),
                config::load_music_volume(Some(&dir.file())),
                config::load_effects_volume(Some(&dir.file())),
            ]
        };
        let selected = |app: &App| app.world().resource::<SettingsSelection>().0;

        // Title: rebound keys move between rows and step only the focused one.
        let mut title_app = title_settings_app(&dir);
        for (control, key) in [
            (Control::MenuDown, KeyCode::Numpad2),
            (Control::MenuLeft, KeyCode::Numpad4),
            (Control::MenuRight, KeyCode::Numpad6),
        ] {
            title_app
                .world_mut()
                .resource_mut::<Keybinds>()
                .assign(control, KeybindSlot::Primary, Binding::Key(key))
                .expect("an unused key");
        }
        click_settings_action(&mut title_app, Action::OpenSound, PointerButton::Primary);
        let full = levels(&title_app);
        press_key(&mut title_app, KeyCode::Numpad6);
        assert_eq!(levels(&title_app), full, "full volume is the upper bound");
        for (index, slider) in SLIDERS.into_iter().enumerate() {
            if index > 0 {
                press_key(&mut title_app, KeyCode::Numpad2);
            }
            assert_eq!(selected(&title_app), SelectionTarget::Slider(slider));
            let mut expected = levels(&title_app);
            // A different step count per row, so a crossed wire shows.
            for _ in 0..=index {
                press_key(&mut title_app, KeyCode::Numpad4);
            }
            expected[index] = levels(&title_app)[index];
            assert!(expected[index] < full[index], "{slider:?}");
            assert_eq!(levels(&title_app), expected, "{slider:?}");
            assert_eq!(saved(), expected, "{slider:?}");
            assert_eq!(selected(&title_app), SelectionTarget::Slider(slider));
        }

        // The Music explanation shows only while no Music sound exists.
        let notice_shown = |app: &mut App| {
            app.world_mut()
                .query_filtered::<&Node, With<SilentMusicNotice>>()
                .single(app.world())
                .expect("music notice")
                .display
                != Display::None
        };
        assert!(notice_shown(&mut title_app));
        title_app.world_mut().spawn(crate::audio_mix::categorized(
            AudioCategory::Music,
            PlaybackSettings::LOOP,
            1.0,
        ));
        title_app.update();
        assert!(!notice_shown(&mut title_app));

        // Pause: the title choices load, and pointers edit one level each.
        let mut app = tutorial_settings_app(Some(dir.0.clone()), GameState::Paused);
        assert_eq!(levels(&app), levels(&title_app), "the title choices load");
        open_paused_settings(&mut app);
        let tracks = SLIDERS.map(|slider| {
            let track = slider_track(&mut app, slider);
            let mut entity = app.world_mut().entity_mut(track);
            entity.get_mut::<ComputedNode>().expect("track layout").size = Vec2::new(100.0, 12.0);
            *entity
                .get_mut::<UiGlobalTransform>()
                .expect("track transform") = UiGlobalTransform::from_xy(100.0, 0.0);
            track
        });
        let click_at = |track: Entity, x: f32| {
            let mut click = crate::interaction::pointer_click(track);
            click.pointer.position = Vec2::new(x, 0.0);
            click
        };
        let drag_at = |track: Entity, x: f32| PointerDrag {
            entity: track,
            pointer: click_at(track, x).pointer,
            button: PointerButton::Primary,
            distance: Vec2::ZERO,
            delta: Vec2::ZERO,
        };
        let drag_end = |track: Entity| PointerDragEnd {
            entity: track,
            pointer: click_at(track, 0.0).pointer,
            button: PointerButton::Primary,
            distance: Vec2::ZERO,
        };

        let loaded = levels(&app);
        for track in tracks {
            app.world_mut().trigger(click_at(track, 70.0));
            app.world_mut().trigger(drag_at(track, 60.0));
        }
        app.update();
        assert_eq!(levels(&app), loaded, "hidden pages ignore the pointer");
        assert_eq!(saved(), loaded);

        click_settings_action(&mut app, Action::OpenSound, PointerButton::Primary);
        for (index, (slider, track)) in SLIDERS.into_iter().zip(tracks).enumerate() {
            let mut expected = levels(&app);
            let mut secondary = click_at(track, 70.0);
            secondary.button = PointerButton::Secondary;
            app.world_mut().trigger(secondary);
            app.update();
            assert_eq!(levels(&app), expected, "{slider:?}");

            app.world_mut().trigger(click_at(track, 70.0));
            app.update();
            expected[index] = 0.2;
            assert_eq!(levels(&app), expected, "{slider:?}");
            assert_eq!(saved(), expected, "{slider:?}");
            assert_eq!(selected(&app), SelectionTarget::Slider(slider));

            // A drag applies live and saves on release.
            let before_release = saved();
            app.world_mut().trigger(drag_at(track, 110.0));
            app.update();
            expected[index] = 0.6;
            assert_eq!(levels(&app), expected, "{slider:?}");
            assert_eq!(saved(), before_release, "{slider:?}");
            app.world_mut().trigger(drag_end(track));
            app.update();
            assert_eq!(saved(), expected, "{slider:?}");
        }

        // Past either end clamps, and a release after Settings closed
        // still saves.
        let track = tracks[1];
        app.world_mut().trigger(drag_at(track, 500.0));
        app.update();
        assert_eq!(levels(&app)[1], 1.0);
        app.world_mut().trigger(drag_at(track, -500.0));
        app.update();
        assert_eq!(levels(&app)[1], 0.0);
        press_key(&mut app, KeyCode::Escape);
        assert_eq!(selected(&app), SelectionTarget::Action(Action::OpenSound));
        press_key(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<SettingsMenu>().is_open());
        app.world_mut().trigger(drag_end(track));
        app.update();
        assert_eq!(saved(), levels(&app));

        let relaunched = tutorial_settings_app(Some(dir.0.clone()), GameState::Paused);
        assert_eq!(levels(&relaunched), levels(&app));
    }

    #[test]
    fn mouse_sensitivity_edits_from_title_and_pause_apply_and_survive_relaunch() {
        let dir = IsolatedConfigDir::new("mouse_sensitivity");
        let sensitivity = |app: &App| app.world().resource::<MouseSensitivity>().0;
        let saved = || config::load_mouse_sensitivity(Some(&dir.file()));

        // Title: a rebound Menu Right steps the slider, and Keybinds returns
        // to its own row.
        let mut title_app = title_settings_app(&dir);
        title_app
            .world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::MenuRight,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyT),
            )
            .expect("an unused key");
        click_settings_action(&mut title_app, Action::OpenControls, PointerButton::Primary);
        let unity = sensitivity(&title_app);
        assert_eq!(unity, config::DEFAULT_MOUSE_SENSITIVITY);
        press_key(&mut title_app, KeyCode::KeyT);
        let stepped = sensitivity(&title_app);
        assert!(stepped > unity);
        assert_eq!(saved(), stepped);
        press_key(&mut title_app, KeyCode::KeyS);
        press_key(&mut title_app, KeyCode::Enter);
        assert!(
            title_app
                .world()
                .resource::<SettingsMenu>()
                .is_keybinds_open()
        );
        press_key(&mut title_app, KeyCode::Escape);
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Keybinds)
        );

        // Pause: click and drag the same slider; a drag saves on release.
        let mut app = tutorial_settings_app(Some(dir.0.clone()), GameState::Paused);
        assert_eq!(sensitivity(&app), stepped, "the title choice loads");
        open_paused_settings(&mut app);
        let track = slider_track(&mut app, Slider::MouseSensitivity);
        let mut entity = app.world_mut().entity_mut(track);
        // A 2x display: layout is twice the pointer's logical coordinates,
        // leaving a track 100 wide centered on 100.
        let mut layout = entity.get_mut::<ComputedNode>().expect("track layout");
        layout.size = Vec2::new(200.0, 24.0);
        layout.inverse_scale_factor = 0.5;
        *entity
            .get_mut::<UiGlobalTransform>()
            .expect("track transform") = UiGlobalTransform::from_xy(200.0, 0.0);
        let click_at = |x: f32| {
            let mut click = crate::interaction::pointer_click(track);
            click.pointer.position = Vec2::new(x, 0.0);
            click
        };
        app.world_mut().trigger(click_at(150.0));
        app.update();
        assert_eq!(
            sensitivity(&app),
            stepped,
            "hidden pages ignore the pointer"
        );
        click_settings_action(&mut app, Action::OpenControls, PointerButton::Primary);
        app.world_mut().trigger(click_at(150.0));
        app.update();
        assert_eq!(sensitivity(&app), config::MAX_MOUSE_SENSITIVITY);
        assert_eq!(saved(), config::MAX_MOUSE_SENSITIVITY);
        let pointer = click_at(50.0).pointer;
        app.world_mut().trigger(PointerDrag {
            entity: track,
            pointer: pointer.clone(),
            button: PointerButton::Primary,
            distance: Vec2::ZERO,
            delta: Vec2::ZERO,
        });
        app.update();
        assert_eq!(sensitivity(&app), config::MIN_MOUSE_SENSITIVITY);
        assert_eq!(saved(), config::MAX_MOUSE_SENSITIVITY);
        app.world_mut().trigger(PointerDragEnd {
            entity: track,
            pointer,
            button: PointerButton::Primary,
            distance: Vec2::ZERO,
        });
        app.update();
        assert_eq!(saved(), config::MIN_MOUSE_SENSITIVITY);
    }

    /// A title-screen app with Settings already open on its category list.
    fn title_settings_app(dir: &IsolatedConfigDir) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((
                TitlePlugin,
                SettingsPlugin {
                    smoke: false,
                    diagnostics: false,
                    directory: Some(dir.0.clone()),
                    vsync_override: None,
                },
            ));
        app.update();
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        app
    }

    fn slider_track(app: &mut App, slider: Slider) -> Entity {
        app.world_mut()
            .query_filtered::<(Entity, &Slider), With<SliderTrack>>()
            .iter(app.world())
            .find_map(|(entity, found)| (*found == slider).then_some(entity))
            .expect("slider track")
    }

    #[test]
    fn settings_reflow_keeps_keyboard_focus_until_the_pointer_moves() {
        let mut app = tutorial_settings_app(None, GameState::Playing);
        open_paused_settings(&mut app);
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Display
        );
        let display = action_button_entity(&mut app, Action::ToggleDisplay);
        press_key(&mut app, KeyCode::ArrowDown);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        let keyboard_target = app.world().resource::<SettingsSelection>().0;
        assert_ne!(
            keyboard_target,
            SelectionTarget::Action(Action::ToggleDisplay)
        );

        let mut button = app.world_mut().entity_mut(display);
        button
            .get_mut::<ComputedNode>()
            .expect("display layout")
            .size = Vec2::new(180., 34.);
        button.insert(PickingInteraction::Hovered);
        app.update();
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            keyboard_target
        );

        menu_ui::move_pointer(&mut app, display);
        app.update();
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ToggleDisplay)
        );

        // Backing out restores focus to Display even with the pointer resting
        // on the hidden Display button; moving to Sound then isolates hover.
        press_key(&mut app, KeyCode::Escape);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Categories
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenDisplay)
        );
        let open_sound = action_button_entity(&mut app, Action::OpenSound);
        app.world_mut()
            .entity_mut(open_sound)
            .get_mut::<ComputedNode>()
            .expect("sound category layout")
            .size = Vec2::new(180., 34.);
        menu_ui::move_pointer(&mut app, open_sound);
        app.update();
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenSound)
        );
        press_key(&mut app, KeyCode::Enter);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        assert_eq!(app.world().resource::<SettingsMenu>().page, Section::Sound);
        // Hovering a hidden Display button must not steal Sound selection.
        menu_ui::move_pointer(&mut app, display);
        app.update();
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Slider(Slider::MasterVolume)
        );

        // Regression for the topmost-hit mechanism: the volume fill covers
        // the filled part of the track and PointerMove lookup only matches
        // action/track entities, so the fill must be unpickable or moving
        // over the filled bar never selects Volume. Pin the mechanism and
        // the resulting hover selection on the track picking now reports.
        let fill = {
            let world = app.world_mut();
            let mut query = world.query_filtered::<(Entity, &Slider), With<slider::SliderFill>>();
            query
                .iter(world)
                .find_map(|(entity, slider)| (*slider == Slider::MasterVolume).then_some(entity))
                .expect("volume fill")
        };
        assert_eq!(
            *app.world().get::<Pickable>(fill).expect("fill pickable"),
            Pickable::IGNORE
        );
        let track = slider_track(&mut app, Slider::MasterVolume);
        app.world_mut()
            .entity_mut(track)
            .get_mut::<ComputedNode>()
            .expect("track layout")
            .size = Vec2::new(240., 12.);
        menu_ui::move_pointer(&mut app, track);
        app.update();
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Slider(Slider::MasterVolume)
        );
    }

    #[test]
    fn keybinds_scroll_uses_current_layout_for_keyboard_focus_and_mouse_wheel() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<bevy::ui::UiScale>()
            .insert_resource(KeybindsLayout {
                pane_size: Vec2::new(100.0, 100.0),
                content_size: Vec2::new(100.0, 260.0),
            });
        {
            let mut settings = app.world_mut().resource_mut::<SettingsMenu>();
            settings.open();
            settings.page = Section::Keybinds;
        }
        app.update();

        // Supply layout on the navigation frame, with buttons on other pages still hidden.
        app.add_systems(PostUpdate, layout_keybinds_pane.in_set(UiSystems::Layout));
        let targets = keybind_targets();
        let first_binding = targets[0];
        let last_binding = last_keybind_target();
        // Menu Up wraps from the first binding through the footer buttons
        // to the last binding, far below the pane: passing the footer
        // buttons moves nothing, and the last binding scrolls into view.
        press_key(&mut app, KeyCode::KeyW);
        press_key(&mut app, KeyCode::KeyW);
        press_key(&mut app, KeyCode::KeyW);
        assert_eq!(app.world().resource::<SettingsSelection>().0, last_binding);
        let pane = app
            .world_mut()
            .query_filtered::<Entity, With<KeybindsPane>>()
            .single(app.world())
            .expect("the keybinds pane");
        let scroll_y = |app: &App| {
            app.world()
                .get::<ScrollPosition>(pane)
                .expect("the keybinds pane scrolls")
                .0
                .y
        };
        let focused_scroll = scroll_y(&app);
        assert!(
            focused_scroll > 0.0,
            "focusing the last binding scrolls the pane to it"
        );

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::Y;
        app.update();
        assert_eq!(scroll_y(&app), focused_scroll);
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(pane)
            .expect("the keybinds pane tracks its cursor")
            .cursor_over = true;
        app.update();
        let partway_scroll = scroll_y(&app);
        assert!(partway_scroll < focused_scroll);
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::ZERO;

        // Selecting either footer button leaves the list where it is;
        // selecting the first binding again scrolls it back into view.
        press_key(&mut app, KeyCode::KeyS);
        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Back)
        );
        assert_eq!(
            scroll_y(&app),
            partway_scroll,
            "selecting Back leaves the list where it is"
        );
        press_key(&mut app, KeyCode::KeyW);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ResetBindings)
        );
        assert_eq!(
            scroll_y(&app),
            partway_scroll,
            "selecting Restore defaults leaves the list where it is"
        );
        press_key(&mut app, KeyCode::KeyS);
        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            first_binding,
            "Menu Down from Back wraps to the first binding"
        );
        assert!(
            scroll_y(&app) < partway_scroll,
            "selecting the first binding scrolls it into view"
        );
        // Park the last navigation key so the phases below start still.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();

        verify_keybinds_wheel_stops_at_the_end(&mut app, pane);
        verify_keybinds_scrollbar_hides_when_the_list_fits(&mut app, pane);
        verify_keybinds_scrollbar_drag(&mut app, pane);
        verify_keybinds_footer_buttons_answer_pointer(&mut app, pane);
    }

    #[derive(Resource, Clone, Copy)]
    struct KeybindsLayout {
        pane_size: Vec2,
        content_size: Vec2,
    }

    /// The last binding in keyboard order, before the footer buttons.
    fn last_keybind_target() -> SelectionTarget {
        keybind_targets()
            .iter()
            .rev()
            .find_map(|target| match target {
                SelectionTarget::Action(Action::Rebind(control, slot)) => {
                    Some(SelectionTarget::Action(Action::Rebind(*control, *slot)))
                }
                SelectionTarget::Action(_) | SelectionTarget::Slider(_) => None,
            })
            .expect("the keybinds page has bindings")
    }

    fn keybinds_scroll_y(app: &App, pane: Entity) -> f32 {
        app.world()
            .get::<ScrollPosition>(pane)
            .expect("the keybinds pane scrolls")
            .0
            .y
    }

    fn set_keybinds_wheel(app: &mut App, delta_y: f32) {
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, delta_y);
    }

    fn set_keybinds_row_cursor(app: &mut App, cursor_over: bool) {
        let world = app.world_mut();
        let mut rows = world.query_filtered::<&mut RelativeCursorPosition, With<KeybindsListRow>>();
        for mut cursor in rows.iter_mut(world) {
            cursor.cursor_over = cursor_over;
        }
    }

    fn keybinds_scrollbar_track(app: &mut App) -> Entity {
        app.world_mut()
            .query_filtered::<Entity, With<bevy::ui_widgets::Scrollbar>>()
            .single(app.world())
            .expect("the keybinds scrollbar track")
    }

    /// Regression for wheel overshoot past the end: the stored position
    /// must stop at the real range, so one notch back up moves at once
    /// instead of paying back dead travel.
    fn verify_keybinds_wheel_stops_at_the_end(app: &mut App, pane: Entity) {
        set_keybinds_wheel(app, -100.0);
        app.update();
        let at_end = keybinds_scroll_y(app, pane);
        let node = app
            .world()
            .get::<ComputedNode>(pane)
            .expect("the keybinds pane layout");
        let range = node.content_size().y - node.size().y;
        assert!(
            at_end > 0.0 && at_end <= range,
            "wheel past the end stops at the real range, got {at_end} of {range}"
        );
        set_keybinds_wheel(app, 1.0);
        app.update();
        assert!(
            keybinds_scroll_y(app, pane) < at_end,
            "one notch back from the end moves the list straight away"
        );

        // The wheel over the scrollbar strip beside the pane (track or
        // gap, i.e. the row but not the pane itself) scrolls it too.
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(pane)
            .expect("the keybinds pane tracks its cursor")
            .cursor_over = false;
        set_keybinds_row_cursor(app, true);
        let before_row_wheel = keybinds_scroll_y(app, pane);
        set_keybinds_wheel(app, -1.0);
        app.update();
        let after_row_wheel = keybinds_scroll_y(app, pane);
        assert!(
            after_row_wheel > before_row_wheel,
            "wheel over the scrollbar strip scrolls the list down"
        );
        set_keybinds_wheel(app, 1.0);
        app.update();
        assert!(
            keybinds_scroll_y(app, pane) < after_row_wheel,
            "wheel over the scrollbar strip scrolls the list back up"
        );
        app.world_mut()
            .get_mut::<RelativeCursorPosition>(pane)
            .expect("the keybinds pane tracks its cursor")
            .cursor_over = true;
        set_keybinds_row_cursor(app, false);
    }

    /// The scrollbar shows only while the content overflows the pane,
    /// including when a resize changes which side of that line it is on.
    fn verify_keybinds_scrollbar_hides_when_the_list_fits(app: &mut App, pane: Entity) {
        set_keybinds_wheel(app, 0.0);
        let track = keybinds_scrollbar_track(app);
        let display = |app: &App| {
            app.world()
                .get::<Node>(track)
                .expect("the scrollbar track node")
                .display
        };
        assert_eq!(display(app), Display::Flex, "overflowing list shows it");
        app.world_mut().resource_mut::<KeybindsLayout>().pane_size = Vec2::new(100.0, 300.0);
        app.update();
        assert_eq!(
            display(app),
            Display::None,
            "a taller pane that fits the list hides it"
        );
        assert_eq!(
            keybinds_scroll_y(app, pane),
            0.0,
            "fitting content leaves no stored scroll travel"
        );
        app.world_mut().resource_mut::<KeybindsLayout>().pane_size = Vec2::new(100.0, 100.0);
        app.update();
        assert_eq!(
            display(app),
            Display::Flex,
            "shrinking back to overflow shows it again"
        );
    }

    /// Track paging and thumb dragging scroll the list without changing
    /// the keyboard selection, even when the drag drifts over the rows;
    /// keyboard navigation scrolls its row into view again after a drag.
    fn verify_keybinds_scrollbar_drag(app: &mut App, pane: Entity) {
        set_keybinds_wheel(app, 0.0);
        let track = keybinds_scrollbar_track(app);
        let thumb = app
            .world_mut()
            .query_filtered::<Entity, With<bevy::ui_widgets::ScrollbarThumb>>()
            .single(app.world())
            .expect("the keybinds scrollbar thumb");
        let selected = |app: &App| app.world().resource::<SettingsSelection>().0;
        let before = selected(app);

        *app.world_mut()
            .entity_mut(track)
            .get_mut::<UiGlobalTransform>()
            .expect("track transform") = UiGlobalTransform::from_xy(0.0, 50.0);
        let mut press = crate::interaction::pointer_click(track);
        press.pointer.position = Vec2::new(0.0, 95.0);
        app.world_mut().trigger(PointerPress {
            entity: track,
            pointer: press.pointer.clone(),
            button: PointerButton::Primary,
            hit: press.hit.clone(),
            count: 1,
        });
        app.update();
        assert_eq!(selected(app), before, "paging the track keeps selection");
        let paged = keybinds_scroll_y(app, pane);
        assert!(paged > 0.0, "clicking below the thumb pages down");

        let click = crate::interaction::pointer_click(thumb);
        app.world_mut().trigger(PointerDragStart {
            entity: thumb,
            pointer: click.pointer.clone(),
            button: PointerButton::Primary,
            hit: click.hit.clone(),
        });
        let first_row =
            action_button_entity(app, Action::Rebind(Control::Forward, KeybindSlot::Primary));
        app.world_mut()
            .entity_mut(first_row)
            .get_mut::<ComputedNode>()
            .expect("first row layout")
            .size = Vec2::splat(20.0);
        menu_ui::move_pointer(app, first_row);
        app.world_mut().trigger(PointerDrag {
            entity: thumb,
            pointer: click.pointer.clone(),
            button: PointerButton::Primary,
            distance: Vec2::new(0.0, 10.0),
            delta: Vec2::new(0.0, 10.0),
        });
        app.update();
        assert_eq!(
            selected(app),
            before,
            "a thumb drag over the rows must not select them"
        );
        let dragged = keybinds_scroll_y(app, pane);
        assert!(
            dragged > paged,
            "dragging the thumb scrolls from where paging left it"
        );
        app.world_mut().trigger(PointerDragEnd {
            entity: thumb,
            pointer: click.pointer,
            button: PointerButton::Primary,
            distance: Vec2::new(0.0, 10.0),
        });
        app.update();
        assert!(
            !app.world()
                .get::<bevy::ui_widgets::ScrollbarDragState>(thumb)
                .expect("thumb drag state")
                .dragging,
            "releasing the thumb ends the drag"
        );

        // Menu Up wraps from the first binding through both footer
        // buttons to the last binding, which the layout helper places
        // below the dragged viewport: keyboard navigation resumes and
        // scrolls its row into view again.
        press_key(app, KeyCode::KeyW);
        press_key(app, KeyCode::KeyW);
        press_key(app, KeyCode::KeyW);
        assert_eq!(
            selected(app),
            last_keybind_target(),
            "keyboard navigation resumes after the drag"
        );
        let after_key = keybinds_scroll_y(app, pane);
        assert!(
            after_key > dragged,
            "the newly selected binding scrolls into view after a drag"
        );
    }

    /// The Keybinds page's own button for `action`, found by walking up
    /// to its section: other pages have buttons with the same actions.
    fn keybinds_footer_button(app: &mut App, action: Action) -> Entity {
        let candidates: Vec<Entity> = {
            let world = app.world_mut();
            let mut buttons = world.query::<(Entity, &Action)>();
            buttons
                .iter(world)
                .filter_map(|(entity, found)| (*found == action).then_some(entity))
                .collect()
        };
        candidates
            .into_iter()
            .find(|&entity| on_keybinds_page(app.world(), entity))
            .expect("the keybinds footer button")
    }

    fn on_keybinds_page(world: &World, mut entity: Entity) -> bool {
        loop {
            if let Some(&section) = world.get::<Section>(entity) {
                return section == Section::Keybinds;
            }
            let Some(parent) = world.get::<ChildOf>(entity) else {
                return false;
            };
            entity = parent.parent();
        }
    }

    /// Hovering and clicking the footer buttons below the list still
    /// selects and activates them, without moving the list.
    fn verify_keybinds_footer_buttons_answer_pointer(app: &mut App, pane: Entity) {
        let selected = |app: &App| app.world().resource::<SettingsSelection>().0;
        let reset = keybinds_footer_button(app, Action::ResetBindings);
        let back = keybinds_footer_button(app, Action::Back);
        for button in [reset, back] {
            app.world_mut()
                .entity_mut(button)
                .get_mut::<ComputedNode>()
                .expect("footer button layout")
                .size = Vec2::splat(20.0);
        }
        // Settle the drag's stored position into the real range and park
        // the last navigation key before measuring.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        let scrolled = keybinds_scroll_y(app, pane);
        menu_ui::move_pointer(app, back);
        app.update();
        assert_eq!(
            selected(app),
            SelectionTarget::Action(Action::Back),
            "hovering Back in its new position selects it"
        );
        assert_eq!(
            keybinds_scroll_y(app, pane),
            scrolled,
            "hovering Back leaves the list where it is"
        );
        menu_ui::move_pointer(app, reset);
        app.update();
        assert_eq!(
            selected(app),
            SelectionTarget::Action(Action::ResetBindings),
            "hovering Restore defaults in its new position selects it"
        );
        assert_eq!(
            keybinds_scroll_y(app, pane),
            scrolled,
            "hovering Restore defaults leaves the list where it is"
        );

        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::Jump,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyT),
            )
            .expect("an unused key");
        let click = |app: &mut App, entity: Entity| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
            app.world_mut().trigger(PointerClick {
                button: PointerButton::Primary,
                ..crate::interaction::pointer_click(entity)
            });
            app.update();
        };
        let custom = *app.world().resource::<Keybinds>();
        click(app, reset);
        assert!(
            app.world().resource::<SettingsMenu>().confirming_reset,
            "clicking Restore defaults opens its confirmation prompt"
        );
        assert_eq!(
            selected(app),
            SelectionTarget::Action(Action::CancelResetBindings),
            "the prompt opens with Cancel selected"
        );
        assert_eq!(
            *app.world().resource::<Keybinds>(),
            custom,
            "opening the prompt changes no binding"
        );
        assert_eq!(
            keybinds_scroll_y(app, pane),
            scrolled,
            "opening the prompt leaves the list where it is"
        );
        let confirm = action_button_entity(app, Action::ConfirmResetBindings);
        click(app, confirm);
        assert_eq!(
            *app.world().resource::<Keybinds>(),
            Keybinds::default(),
            "confirming in the prompt resets every binding"
        );
        assert!(
            !app.world().resource::<SettingsMenu>().confirming_reset,
            "confirming closes the prompt"
        );
        assert_eq!(
            selected(app),
            SelectionTarget::Action(Action::ResetBindings),
            "confirming restores Restore defaults selection"
        );
        assert!(
            app.world().resource::<SettingsMenu>().is_keybinds_open(),
            "Restore defaults stays on the Keybinds page"
        );
        assert_eq!(
            keybinds_scroll_y(app, pane),
            scrolled,
            "confirming Restore defaults leaves the list where it is"
        );

        click(app, back);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Controls,
            "clicking Back returns to Controls"
        );
        assert_eq!(
            selected(app),
            SelectionTarget::Action(Action::Keybinds),
            "Back restores Keybinds selection on Controls"
        );
    }

    fn layout_keybinds_pane(
        layout: Res<KeybindsLayout>,
        mut pane: Single<(Entity, &mut ComputedNode, &ScrollPosition), With<KeybindsPane>>,
        mut tracks: Query<
            &mut ComputedNode,
            (With<bevy::ui_widgets::Scrollbar>, Without<KeybindsPane>),
        >,
        mut buttons: Query<
            (&Action, &mut ComputedNode, &mut UiGlobalTransform),
            (Without<KeybindsPane>, Without<bevy::ui_widgets::Scrollbar>),
        >,
    ) {
        pane.1.size = layout.pane_size;
        pane.1.content_size = layout.content_size;
        pane.1.inverse_scale_factor = 1.0;
        // Real layout mirrors the stored scroll position into the computed
        // node; `scroll_row_into_view` reads it from there.
        pane.1.scroll_position = pane.2.0;
        if let Ok(mut track) = tracks.single_mut() {
            track.size = Vec2::new(menu_ui::SCROLLBAR_WIDTH_PX, layout.pane_size.y);
            track.inverse_scale_factor = 1.0;
        }
        // Only the first and last bindings get a laid-out position, above
        // and below the pane (its centre is at y 0 here); every other
        // button keeps whatever size a test phase gave it.
        let targets = keybind_targets();
        let first_binding = targets.first().and_then(|target| match target {
            SelectionTarget::Action(action) => Some(*action),
            SelectionTarget::Slider(_) => None,
        });
        let last_binding = match last_keybind_target() {
            SelectionTarget::Action(action) => Some(action),
            SelectionTarget::Slider(_) => None,
        };
        for (action, mut node, mut transform) in &mut buttons {
            if Some(*action) == last_binding {
                node.size = Vec2::splat(20.0);
                *transform = UiGlobalTransform::from_xy(0.0, 150.0);
            } else if Some(*action) == first_binding {
                node.size = Vec2::splat(20.0);
                *transform = UiGlobalTransform::from_xy(0.0, -60.0);
            }
        }
    }

    fn settings_title_text(app: &mut App) -> String {
        app.world_mut()
            .query_filtered::<&Text, With<SettingsTitle>>()
            .single(app.world())
            .expect("settings title text")
            .0
            .clone()
    }

    fn verify_settings_categories_round_trip(app: &mut App) {
        let press = |app: &mut App, key| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(key);
            app.update();
        };

        // Display -> Back restores Display.
        press(app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Display
        );
        assert_eq!(settings_title_text(app), "Display");
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ToggleDisplay)
        );
        press(app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenDisplay)
        );

        // Gameplay -> Back restores Gameplay.
        press(app, KeyCode::KeyS);
        press(app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Gameplay
        );
        assert_eq!(settings_title_text(app), "Gameplay");
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ToggleAutoTrack)
        );
        press(app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenGameplay)
        );

        // Sound starts on Master volume, supports keyboard adjustment, and restores Sound.
        press(app, KeyCode::KeyS);
        press(app, KeyCode::Enter);
        assert_eq!(app.world().resource::<SettingsMenu>().page, Section::Sound);
        assert_eq!(settings_title_text(app), "Sound");
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Slider(Slider::MasterVolume)
        );
        let before_volume = app.world().resource::<MasterVolume>().0;
        press(app, KeyCode::KeyA);
        let after_volume = app.world().resource::<MasterVolume>().0;
        assert!(after_volume < before_volume);
        let path = app
            .world()
            .resource::<ConfigFile>()
            .0
            .clone()
            .expect("test config file");
        assert_eq!(config::load_master_volume(Some(&path)), after_volume);
        press(app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenSound)
        );
    }

    #[test]
    fn settings_keyboard_navigation_uses_rebound_keys_and_capture_owns_input() {
        // Wrap-around at both ends of every page's target list.
        for section in [
            Section::Categories,
            Section::Display,
            Section::Gameplay,
            Section::Sound,
            Section::Controls,
            Section::Keybinds,
        ] {
            let targets = page_targets(section);
            assert_eq!(
                adjacent_target(&targets, targets[0], -1),
                SelectionTarget::Action(Action::Back),
                "wrapping up from first target on {section:?} lands on Back"
            );
            assert_eq!(
                adjacent_target(&targets, targets[targets.len() - 1], 1),
                targets[0],
                "wrapping down from Back on {section:?} lands on first target"
            );
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>();
        app.update();
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Categories
        );
        assert_eq!(settings_title_text(&mut app), "Settings");
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenDisplay)
        );
        verify_settings_categories_round_trip(&mut app);

        let press = |app: &mut App, key| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(key);
            app.update();
        };

        // Controls -> Keybinds -> Back restores Keybinds -> Back restores Controls.
        press(&mut app, KeyCode::KeyS);
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Controls
        );
        assert_eq!(settings_title_text(&mut app), "Controls");
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Slider(Slider::MouseSensitivity)
        );
        press(&mut app, KeyCode::KeyS);
        press(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SettingsMenu>().is_keybinds_open());
        assert_eq!(settings_title_text(&mut app), "Keybinds");
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Rebind(Control::Forward, KeybindSlot::Primary))
        );

        // Rebind MenuDown from the keyboard.
        app.world_mut().resource_mut::<SettingsSelection>().0 =
            SelectionTarget::Action(Action::Rebind(Control::MenuDown, KeybindSlot::Primary));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::KeyJ);
        assert_eq!(app.world().resource::<SettingsMenu>().capture, None);
        assert_eq!(
            app.world().resource::<Keybinds>().get(Control::MenuDown),
            Some(Binding::Key(KeyCode::KeyJ))
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Rebind(Control::MenuDown, KeybindSlot::Primary))
        );

        // A second capture consumes the rebound navigation key rather than
        // moving the selection while capture is active.
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::KeyJ);
        assert_eq!(app.world().resource::<SettingsMenu>().capture, None);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Rebind(Control::MenuDown, KeybindSlot::Primary))
        );

        // Esc during capture cancels only capture and keeps focus on the row.
        press(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SettingsMenu>().capture.is_some());
        press(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<SettingsMenu>().capture, None);
        assert!(app.world().resource::<SettingsMenu>().is_keybinds_open());
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Rebind(Control::MenuDown, KeybindSlot::Primary))
        );

        // After capture ends, the rebound MenuDown key resumes navigation and
        // wraps within Keybinds; Back restores Keybinds focus in Controls.
        press(&mut app, KeyCode::KeyJ);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Rebind(Control::MenuDown, KeybindSlot::Secondary))
        );
        press(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Controls
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::Keybinds)
        );
        press(&mut app, KeyCode::Escape);
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Categories
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenControls)
        );

        // Reopening resets to the category list with focus on Display.
        press(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<SettingsMenu>().is_open());
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        assert_eq!(
            app.world().resource::<SettingsMenu>().page,
            Section::Categories
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenDisplay)
        );
    }

    #[test]
    fn vsync_override_forces_the_starting_state() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: true,
                diagnostics: false,
                directory: None,
                vsync_override: Some(false),
            },
        ))
        .insert_state(GameState::Paused)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>();
        assert!(!app.world().resource::<VsyncEnabled>().0);
        app.update();
        assert!(!app.world().resource::<VsyncEnabled>().0);
    }

    #[test]
    fn toggling_vsync_applies_live_and_persists_across_relaunch() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>();
        let window = app
            .world_mut()
            .spawn((
                Window {
                    present_mode: PresentMode::AutoVsync,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        assert!(app.world().resource::<VsyncEnabled>().0);
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        press_key(&mut app, KeyCode::Enter);
        app.world_mut().resource_mut::<SettingsSelection>().0 =
            SelectionTarget::Action(Action::ToggleVsync);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(!app.world().resource::<VsyncEnabled>().0);
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .expect("the primary window")
                .present_mode,
            PresentMode::AutoNoVsync
        );
        let path = app
            .world()
            .resource::<ConfigFile>()
            .0
            .clone()
            .expect("test config file");
        assert!(!config::load_vsync(Some(&path)));

        // Relaunching with the same directory picks the setting back up.
        let mut relaunched = App::new();
        relaunched.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: path.parent().map(|dir| dir.to_path_buf()),
                vsync_override: None,
            },
        ));
        assert!(!relaunched.world().resource::<VsyncEnabled>().0);

        // Toggling again turns VSync back on, live and on disk.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<VsyncEnabled>().0);
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .expect("the primary window")
                .present_mode,
            PresentMode::AutoVsync
        );
        assert!(config::load_vsync(Some(&path)));
    }

    #[test]
    fn toggling_auto_track_applies_to_journal_without_rewriting_tracking_and_persists() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(crate::quest::test_journal());
        app.update();
        assert!(app.world().resource::<AutoTrackNewQuests>().0);
        assert!(app.world().resource::<QuestJournal>().auto_track_enabled());
        let tracked = |app: &App| -> Vec<String> {
            app.world()
                .resource::<QuestJournal>()
                .tracked_quests()
                .to_vec()
        };
        assert_eq!(tracked(&app), [crate::quest::LAST_LIGHT.to_owned()]);

        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        // Open Gameplay from the centered Settings list; focus lands on Auto-track.
        press_key(&mut app, KeyCode::KeyS);
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ToggleAutoTrack)
        );
        press_key(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<AutoTrackNewQuests>().0);
        assert!(!app.world().resource::<QuestJournal>().auto_track_enabled());
        assert_eq!(
            tracked(&app),
            [crate::quest::LAST_LIGHT.to_owned()],
            "toggling off never rewrites current tracking"
        );
        let path = app
            .world()
            .resource::<ConfigFile>()
            .0
            .clone()
            .expect("test config file");
        assert!(!config::load_auto_track_new_quests(Some(&path)));

        // While off, a new quest starts untracked but can be checked
        // manually, and unchecking a quest sticks for now.
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal.record(crate::quest::QuestAction::DiscoveredWormNest);
        assert!(journal.status("worm_nest").is_some());
        assert!(!journal.is_tracked("worm_nest"));
        assert!(journal.track_quest("worm_nest"));
        assert!(journal.untrack_quest(crate::quest::LAST_LIGHT));
        let revision = journal.revision();

        // Enabling reaches future activations only.
        press_key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<AutoTrackNewQuests>().0);
        let journal = app.world().resource::<QuestJournal>();
        assert!(journal.auto_track_enabled());
        assert_eq!(
            journal.revision(),
            revision,
            "the preference alone must not notify revision consumers"
        );
        assert_eq!(
            tracked(&app),
            ["worm_nest".to_owned()],
            "enabling rewrites nothing that is already tracked or untracked"
        );
        assert!(!journal.is_tracked(crate::quest::LAST_LIGHT));

        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal.record(crate::quest::QuestAction::DiscoveredOverlook);
        assert!(
            journal.is_tracked("auditor_meeting"),
            "only subsequent starts auto-track"
        );
        assert!(!journal.is_tracked(crate::quest::LAST_LIGHT));

        // Turning it off again persists across a relaunch.
        press_key(&mut app, KeyCode::Enter);
        assert!(!config::load_auto_track_new_quests(Some(&path)));
        let mut relaunched = App::new();
        relaunched.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: path.parent().map(|dir| dir.to_path_buf()),
                vsync_override: None,
            },
        ));
        assert!(!relaunched.world().resource::<AutoTrackNewQuests>().0);
    }

    #[test]
    fn auto_track_toggles_from_title_settings_and_persists() {
        // The title-screen entry point shares the same Settings panel.
        let mut title_app = App::new();
        title_app
            .add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((TitlePlugin, test_plugin()));
        let _window = title_app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let press = |app: &mut App, keys: &[KeyCode]| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            for &key in keys {
                input.press(key);
            }
            app.update();
        };
        title_app.update();
        assert!(title_app.world().resource::<AutoTrackNewQuests>().0);
        press(&mut title_app, &[KeyCode::KeyS, KeyCode::Enter]);
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut title_app, KeyCode::KeyS);
        press_key(&mut title_app, KeyCode::Enter);
        press_key(&mut title_app, KeyCode::Enter);
        assert!(!title_app.world().resource::<AutoTrackNewQuests>().0);
        let path = title_app
            .world()
            .resource::<ConfigFile>()
            .0
            .clone()
            .expect("test config file");
        assert!(!config::load_auto_track_new_quests(Some(&path)));
        press_key(&mut title_app, KeyCode::Escape);
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut title_app, KeyCode::Escape);
        assert!(!title_app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            *title_app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
    }

    #[test]
    fn title_settings_open_without_toggling_and_return_to_title() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((TitlePlugin, test_plugin()));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let mode = |app: &App| {
            app.world()
                .get::<Window>(window)
                .expect("the primary window must exist")
                .mode
        };
        let open = |app: &App| app.world().resource::<SettingsMenu>().is_open();
        let press = |app: &mut App, keys: &[KeyCode]| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            for &key in keys {
                input.press(key);
            }
            app.update();
        };

        app.update();
        press(&mut app, &[KeyCode::KeyS, KeyCode::Enter]);
        assert!(open(&app));
        assert_eq!(mode(&app), WindowMode::Windowed);
        press(&mut app, &[KeyCode::Escape]);
        assert!(!open(&app));
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
    }

    #[test]
    fn escape_from_paused_settings_returns_to_pause() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<crate::dialogue::Dialogue>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(PreUpdate, ui::pause.in_set(PauseInputSystems));
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );
    }

    #[test]
    fn delete_clears_primary_capture_and_persists_without_promotion() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>();
        {
            let mut menu = app.world_mut().resource_mut::<SettingsMenu>();
            menu.open();
            menu.page = Section::Keybinds;
            menu.capture = Some((Control::MenuUp, KeybindSlot::Primary));
            menu.notice = "old notice".into();
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Delete);
        app.update();
        let bindings = app.world().resource::<Keybinds>();
        assert_eq!(bindings.get(Control::MenuUp), None);
        assert_eq!(
            bindings.get_secondary(Control::MenuUp),
            Some(Binding::Key(KeyCode::ArrowUp))
        );
        let menu = app.world().resource::<SettingsMenu>();
        assert_eq!(menu.capture, None);
        assert!(menu.notice.is_empty());
        let path = app
            .world()
            .resource::<ConfigFile>()
            .0
            .as_deref()
            .expect("test config file");
        assert_eq!(config::load_keybinds(Some(path)), *bindings);
    }

    #[test]
    fn gameplay_mouse_capture_ignores_opening_click_and_persists() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>();
        app.update();
        let path = app
            .world()
            .resource::<ConfigFile>()
            .0
            .clone()
            .expect("test config file");
        {
            let mut menu = app.world_mut().resource_mut::<SettingsMenu>();
            menu.open();
            menu.page = Section::Keybinds;
            menu.capture = Some((Control::Forward, KeybindSlot::Secondary));
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Middle);
        app.update();
        assert!(app.world().resource::<SettingsMenu>().capture.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Middle);
        app.update();
        assert_eq!(
            app.world()
                .resource::<Keybinds>()
                .get_secondary(Control::Forward),
            Some(Binding::Mouse(MouseButton::Middle))
        );
        assert_eq!(
            config::load_keybinds(Some(&path)).get_secondary(Control::Forward),
            Some(Binding::Mouse(MouseButton::Middle))
        );
    }

    #[test]
    fn rebind_persists_to_the_config_file() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>();
        app.update();
        let config = app.world().resource::<ConfigFile>().clone();
        let path = config.0.clone().expect("test config file");

        // Rebind through the capture flow, as a player would in settings.
        let world = app.world_mut();
        let mut menu = world.resource_mut::<SettingsMenu>();
        menu.open();
        menu.page = Section::Keybinds;
        menu.capture = Some((Control::Holster, KeybindSlot::Primary));
        app.update();

        // A duplicate key is rejected and capture stays active.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.update();
        let menu = app.world().resource::<SettingsMenu>();
        assert_eq!(menu.capture, Some((Control::Holster, KeybindSlot::Primary)));
        assert!(menu.notice.contains("Move forward"));

        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyT);
        app.update();
        assert!(matches!(
            app.world().resource::<Keybinds>().get(Control::Holster),
            Some(Binding::Key(KeyCode::KeyT))
        ));
        // The write is synchronous: it is on disk before the next frame,
        // so a forced kill right after the rebind cannot lose it.
        let reloaded = config::load_keybinds(Some(&path));
        assert_eq!(
            reloaded.get(Control::Holster),
            Some(Binding::Key(KeyCode::KeyT))
        );

        // Relaunching with the same directory picks the binding back up.
        let mut relaunched = App::new();
        relaunched.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: path.parent().map(|dir| dir.to_path_buf()),
                vsync_override: None,
            },
        ));
        assert_eq!(
            relaunched
                .world()
                .resource::<Keybinds>()
                .get(Control::Holster),
            Some(Binding::Key(KeyCode::KeyT))
        );
    }

    /// Rebinds two controls away from their defaults and saves the file,
    /// as a player who already customized their bindings would have.
    fn customize_keybinds(app: &mut App) {
        let config = app.world().resource::<ConfigFile>().clone();
        let mut bindings = app.world_mut().resource_mut::<Keybinds>();
        bindings
            .assign(
                Control::Jump,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyT),
            )
            .expect("an unused key");
        bindings
            .assign(
                Control::Holster,
                KeybindSlot::Primary,
                Binding::Key(KeyCode::KeyY),
            )
            .expect("an unused key");
        config.save(&bindings);
    }

    fn assert_bindings_unchanged(app: &App, dir: &IsolatedConfigDir, custom: &Keybinds) {
        assert_eq!(
            *app.world().resource::<Keybinds>(),
            *custom,
            "live bindings unchanged"
        );
        assert_eq!(
            config::load_keybinds(Some(&dir.file())),
            *custom,
            "saved bindings unchanged"
        );
    }

    /// The prompt is open with Cancel selected, nothing has changed,
    /// and Keybinds is still the open page behind it.
    fn assert_reset_prompt_open(app: &App, dir: &IsolatedConfigDir, custom: &Keybinds) {
        assert!(
            app.world().resource::<SettingsMenu>().confirming_reset,
            "the confirmation prompt is open"
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::CancelResetBindings),
            "Cancel is selected when the prompt opens"
        );
        assert_bindings_unchanged(app, dir, custom);
        assert!(
            app.world().resource::<SettingsMenu>().is_keybinds_open(),
            "Keybinds is still the open page"
        );
    }

    /// The prompt is closed, selection is back on Restore defaults
    /// below the list, and bindings match `expected` live and on disk.
    fn assert_reset_prompt_closed(app: &App, dir: &IsolatedConfigDir, expected: &Keybinds) {
        assert!(
            !app.world().resource::<SettingsMenu>().confirming_reset,
            "the confirmation prompt is closed"
        );
        assert_eq!(
            app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ResetBindings),
            "selection is back on Restore defaults"
        );
        assert_bindings_unchanged(app, dir, expected);
        assert!(
            app.world().resource::<SettingsMenu>().is_keybinds_open(),
            "Keybinds is still the open page"
        );
    }

    /// Choosing Restore defaults asks first: Cancel or Esc leaves every
    /// binding untouched, confirming resets them live and on disk, by
    /// keyboard and by mouse, through the menu a player uses.
    #[test]
    fn restore_defaults_asks_for_confirmation_before_resetting_bindings() {
        let dir = IsolatedConfigDir::new("restore_defaults_confirm");
        let mut app = title_settings_app(&dir);
        let bindings = |app: &App| *app.world().resource::<Keybinds>();
        let selected = |app: &App| app.world().resource::<SettingsSelection>().0;
        let prompt_open = |app: &App| app.world().resource::<SettingsMenu>().confirming_reset;

        customize_keybinds(&mut app);
        let custom = bindings(&app);
        assert_bindings_unchanged(&app, &dir, &custom);
        {
            let mut menu = app.world_mut().resource_mut::<SettingsMenu>();
            menu.page = Section::Keybinds;
        }
        app.world_mut().resource_mut::<SettingsSelection>().0 =
            SelectionTarget::Action(Action::ResetBindings);
        app.update();

        // Keyboard: a second Menu Action activates the pre-selected
        // Cancel, so pressing Menu Action twice changes nothing.
        press_key(&mut app, KeyCode::Enter);
        assert_reset_prompt_open(&app, &dir, &custom);
        press_key(&mut app, KeyCode::Enter);
        assert_reset_prompt_closed(&app, &dir, &custom);

        // Keyboard: Menu Down and Menu Up move only between the prompt
        // buttons, and Esc closes only the prompt.
        press_key(&mut app, KeyCode::Enter);
        assert_reset_prompt_open(&app, &dir, &custom);
        press_key(&mut app, KeyCode::KeyS);
        assert_eq!(
            selected(&app),
            SelectionTarget::Action(Action::ConfirmResetBindings),
            "Menu Down reaches Restore defaults in the prompt"
        );
        assert_bindings_unchanged(&app, &dir, &custom);
        press_key(&mut app, KeyCode::KeyW);
        assert_eq!(
            selected(&app),
            SelectionTarget::Action(Action::CancelResetBindings),
            "Menu Up returns to Cancel in the prompt"
        );
        press_key(&mut app, KeyCode::Escape);
        assert_reset_prompt_closed(&app, &dir, &custom);

        // Closing Settings discards an open prompt instead of leaving
        // it armed for the next visit.
        press_key(&mut app, KeyCode::Enter);
        assert_reset_prompt_open(&app, &dir, &custom);
        app.world_mut().resource_mut::<SettingsMenu>().open = false;
        app.update();
        assert!(
            !prompt_open(&app),
            "closing Settings discards the open prompt"
        );
        assert_bindings_unchanged(&app, &dir, &custom);
        app.world_mut().resource_mut::<SettingsMenu>().open();
        {
            let mut menu = app.world_mut().resource_mut::<SettingsMenu>();
            menu.page = Section::Keybinds;
        }
        app.world_mut().resource_mut::<SettingsSelection>().0 =
            SelectionTarget::Action(Action::ResetBindings);
        app.update();

        // Mouse: the prompt opens with Cancel selected, the list behind
        // it cannot be hovered or clicked, and Cancel returns unchanged.
        click_settings_action(&mut app, Action::ResetBindings, PointerButton::Primary);
        assert_reset_prompt_open(&app, &dir, &custom);
        let back = keybinds_footer_button(&mut app, Action::Back);
        app.world_mut()
            .entity_mut(back)
            .get_mut::<ComputedNode>()
            .expect("footer button layout")
            .size = Vec2::splat(20.0);
        menu_ui::move_pointer(&mut app, back);
        app.update();
        assert_eq!(
            selected(&app),
            SelectionTarget::Action(Action::CancelResetBindings),
            "hovering the list behind the prompt selects nothing"
        );
        click_settings_action(
            &mut app,
            Action::Rebind(Control::Jump, KeybindSlot::Primary),
            PointerButton::Primary,
        );
        assert_reset_prompt_open(&app, &dir, &custom);
        assert_eq!(
            app.world().resource::<SettingsMenu>().capture,
            None,
            "clicking a binding behind the prompt starts no capture"
        );
        click_settings_action(
            &mut app,
            Action::CancelResetBindings,
            PointerButton::Primary,
        );
        assert_reset_prompt_closed(&app, &dir, &custom);

        // Keyboard confirm: navigation alone changes nothing, Menu
        // Action on Restore defaults resets live and saved bindings.
        press_key(&mut app, KeyCode::Enter);
        assert_reset_prompt_open(&app, &dir, &custom);
        press_key(&mut app, KeyCode::KeyS);
        assert_bindings_unchanged(&app, &dir, &custom);
        press_key(&mut app, KeyCode::Enter);
        assert_reset_prompt_closed(&app, &dir, &Keybinds::default());

        // Mouse confirm: customize again, then confirm with a click and
        // find the defaults still there after a relaunch.
        customize_keybinds(&mut app);
        let custom = bindings(&app);
        click_settings_action(&mut app, Action::ResetBindings, PointerButton::Primary);
        assert_reset_prompt_open(&app, &dir, &custom);
        click_settings_action(
            &mut app,
            Action::ConfirmResetBindings,
            PointerButton::Primary,
        );
        assert_reset_prompt_closed(&app, &dir, &Keybinds::default());
        let relaunched = title_settings_app(&dir);
        assert_eq!(
            bindings(&relaunched),
            Keybinds::default(),
            "the confirmed reset survives a relaunch"
        );
    }

    fn press_key(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        app.update();
    }

    fn start_capture(app: &mut App, control: Control, slot: KeybindSlot) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().resource_mut::<SettingsMenu>().capture = Some((control, slot));
        app.update();
        assert_eq!(
            app.world().resource::<SettingsMenu>().capture,
            Some((control, slot))
        );
    }

    #[test]
    fn menu_navigation_rebinds_independently_of_gameplay_controls() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, test_plugin()))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>();
        let mut menu = app.world_mut().resource_mut::<SettingsMenu>();
        menu.open();
        menu.page = Section::Keybinds;
        menu.capture = Some((Control::MenuUp, KeybindSlot::Primary));
        app.update();

        press_key(&mut app, KeyCode::KeyZ);
        let bindings = app.world().resource::<Keybinds>();
        assert_eq!(
            bindings
                .get(Control::MenuUp)
                .expect("default binding")
                .label(),
            "Z"
        );
        assert_eq!(
            bindings
                .get(Control::Right)
                .expect("default binding")
                .label(),
            "D"
        );

        start_capture(&mut app, Control::MenuDown, KeybindSlot::Primary);
        // Duplicate keys are rejected: capture stays active.
        press_key(&mut app, KeyCode::KeyD);
        assert_eq!(
            app.world().resource::<SettingsMenu>().capture,
            Some((Control::MenuDown, KeybindSlot::Primary))
        );
        press_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world().resource::<SettingsMenu>().capture,
            Some((Control::MenuDown, KeybindSlot::Primary))
        );

        start_capture(&mut app, Control::MenuDown, KeybindSlot::Secondary);
        press_key(&mut app, KeyCode::Delete);
        assert_eq!(
            app.world()
                .resource::<Keybinds>()
                .get_secondary(Control::MenuDown),
            None
        );
        assert_eq!(app.world().resource::<SettingsMenu>().capture, None);

        start_capture(&mut app, Control::MenuDown, KeybindSlot::Primary);
        press_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            app.world()
                .resource::<Keybinds>()
                .get(Control::MenuDown)
                .expect("rebound key")
                .label(),
            "ArrowDown"
        );
        assert_eq!(app.world().resource::<SettingsMenu>().capture, None);
    }

    fn overlay_app(diagnostics: bool) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: true,
                diagnostics,
                directory: None,
                vsync_override: None,
            },
        ))
        .insert_state(GameState::Playing)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>();
        app.update();
        app
    }

    fn overlay_text_and_visibility(app: &mut App) -> (String, Visibility) {
        let mut query = app
            .world_mut()
            .query_filtered::<(&Text, &Visibility), With<FpsCounter>>();
        let (text, visibility) = query.single(app.world()).expect("single FpsCounter");
        (text.0.clone(), *visibility)
    }

    fn record_diagnostic(app: &mut App, path: &bevy::diagnostic::DiagnosticPath, value: f64) {
        let mut store = app.world_mut().resource_mut::<DiagnosticsStore>();
        if let Some(diagnostic) = store.get_mut(path) {
            diagnostic.add_measurement(bevy::diagnostic::DiagnosticMeasurement {
                time: std::time::Instant::now(),
                value,
            });
        } else {
            let mut diagnostic = bevy::diagnostic::Diagnostic::new(path.clone());
            diagnostic.add_measurement(bevy::diagnostic::DiagnosticMeasurement {
                time: std::time::Instant::now(),
                value,
            });
            store.add(diagnostic);
        }
    }

    #[test]
    fn fps_overlay_renders_only_fps_when_diagnostics_off() {
        let mut app = overlay_app(false);
        let (text, visibility) = overlay_text_and_visibility(&mut app);
        assert_eq!(visibility, Visibility::Inherited);
        assert_eq!(text, "FPS: --");

        record_diagnostic(&mut app, &FrameTimeDiagnosticsPlugin::FPS, 60.0);
        app.update();
        let (text, _) = overlay_text_and_visibility(&mut app);
        assert_eq!(text, "FPS: 60");
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn fps_overlay_renders_diagnostic_lines_and_updates() {
        let mut app = overlay_app(true);
        let (text, visibility) = overlay_text_and_visibility(&mut app);
        assert_eq!(visibility, Visibility::Inherited);
        assert!(text.contains("FPS: "), "expected FPS line, got: {text}");
        assert!(
            text.contains("\nFrame: "),
            "expected Frame line, got: {text}"
        );
        assert!(text.contains("\nGPU: "), "expected GPU line, got: {text}");
        assert!(
            text.contains("\nEntities: "),
            "expected Entities line, got: {text}"
        );
        assert!(text.contains("\nCPU: "), "expected CPU line, got: {text}");
        assert!(text.contains("\nMem: "), "expected Mem line, got: {text}");

        let gpu_pass =
            bevy::diagnostic::DiagnosticPath::const_new("render/main_opaque_pass_3d/elapsed_gpu");
        record_diagnostic(&mut app, &FrameTimeDiagnosticsPlugin::FPS, 59.6);
        record_diagnostic(&mut app, &FrameTimeDiagnosticsPlugin::FRAME_TIME, 16.68);
        record_diagnostic(&mut app, &gpu_pass, 2.36);
        record_diagnostic(
            &mut app,
            &bevy::diagnostic::EntityCountDiagnosticsPlugin::ENTITY_COUNT,
            42.0,
        );
        record_diagnostic(
            &mut app,
            &bevy::diagnostic::SystemInformationDiagnosticsPlugin::PROCESS_CPU_USAGE,
            12.4,
        );
        record_diagnostic(
            &mut app,
            &bevy::diagnostic::SystemInformationDiagnosticsPlugin::PROCESS_MEM_USAGE,
            0.5,
        );
        app.update();

        let (updated, _) = overlay_text_and_visibility(&mut app);
        assert!(updated.starts_with("FPS: 60\n"), "got: {updated}");
        assert!(!updated.contains("\nFrame: --"), "got: {updated}");
        assert!(!updated.contains("\nGPU: --"), "got: {updated}");
        assert!(!updated.contains("\nEntities: --"), "got: {updated}");
        assert!(!updated.contains("\nCPU: --"), "got: {updated}");
        assert!(!updated.contains("\nMem: --"), "got: {updated}");
    }

    #[test]
    fn fps_overlay_hidden_state_suppresses_all_lines() {
        let mut app = overlay_app(cfg!(feature = "diagnostics"));
        app.world_mut().insert_resource(FpsPosition::Disabled);
        record_diagnostic(&mut app, &FrameTimeDiagnosticsPlugin::FPS, 75.0);
        app.update();

        let (text, visibility) = overlay_text_and_visibility(&mut app);
        assert_eq!(visibility, Visibility::Hidden);
        assert!(
            !text.contains("FPS: 75"),
            "hidden overlay should not update text, got: {text}"
        );
    }

    #[test]
    fn fps_overlay_remains_visible_on_name_entry_and_game_over() {
        let mut name_entry_app = overlay_app(cfg!(feature = "diagnostics"));
        let mut name_entry = crate::ui::title::NameEntry::default();
        name_entry.reopen();
        name_entry_app.world_mut().insert_resource(name_entry);
        name_entry_app.update();
        let (_, visibility) = overlay_text_and_visibility(&mut name_entry_app);
        assert_eq!(visibility, Visibility::Inherited);

        let mut game_over_app = overlay_app(cfg!(feature = "diagnostics"));
        game_over_app
            .world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::GameOver);
        game_over_app.update();
        assert_eq!(
            *game_over_app.world().resource::<State<GameState>>().get(),
            GameState::GameOver
        );
        let (_, visibility) = overlay_text_and_visibility(&mut game_over_app);
        assert_eq!(visibility, Visibility::Inherited);
    }

    struct IsolatedConfigDir(std::path::PathBuf);

    impl IsolatedConfigDir {
        fn new(label: &str) -> Self {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            let dir = std::env::temp_dir().join(format!(
                "plutonian-settings-{label}-{}-{}",
                std::process::id(),
                now.as_nanos()
            ));
            std::fs::create_dir_all(&dir).expect("create isolated settings config directory");
            Self(dir)
        }

        fn file(&self) -> std::path::PathBuf {
            self.0.join(config::CONFIG_FILE_NAME)
        }
    }

    impl Drop for IsolatedConfigDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn action_label_text(app: &mut App, action: Action) -> String {
        app.world_mut()
            .query::<(&ActionLabel, &Text)>()
            .iter(app.world())
            .find_map(|(label, text)| (label.0 == action).then(|| text.0.clone()))
            .expect("settings label for action")
    }

    fn action_button_entity(app: &mut App, action: Action) -> Entity {
        app.world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find_map(|(entity, button)| (*button == action).then_some(entity))
            .expect("settings button for action")
    }

    fn click_settings_action(app: &mut App, action: Action, button: PointerButton) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        let target = action_button_entity(app, action);
        app.world_mut().trigger(PointerClick {
            button,
            ..crate::interaction::pointer_click(target)
        });
        app.update();
    }

    fn open_paused_settings(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.update();
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
    }

    fn resume_playing_from_settings(app: &mut App) {
        while app.world().resource::<SettingsMenu>().is_open() {
            press_key(app, KeyCode::Escape);
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
    }

    fn tutorial_settings_app(directory: Option<std::path::PathBuf>, state: GameState) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            crate::ui::tutorial::TutorialPlugin,
            SettingsPlugin {
                smoke: directory.is_none(),
                diagnostics: false,
                directory,
                vsync_override: None,
            },
        ))
        .insert_state(state)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<crate::player_menu::PlayerMenu>()
        .init_resource::<crate::dialogue::Dialogue>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(20),
        ));
        app.update();
        app
    }

    fn sample_tip(name: &'static str) -> crate::ui::tutorial::TipRequest {
        use crate::content::ContentId;
        use crate::ui::tutorial::{TipId, TipPriority, TipRequest};
        TipRequest {
            id: TipId::new(ContentId::new("move_drill"), ContentId::new(name)),
            priority: TipPriority::Normal,
            controls: &[Control::Jump],
            objective: None,
        }
    }

    #[test]
    fn tutorials_defaults_existing_config_and_relaunch_with_isolated_config() {
        // Fresh installation defaults Tutorials to on.
        let fresh_dir = IsolatedConfigDir::new("fresh");
        let fresh = tutorial_settings_app(Some(fresh_dir.0.clone()), GameState::Playing);
        assert!(fresh.world().resource::<TutorialsEnabled>().0);
        assert!(fresh.world().resource::<TutorialTips>().is_enabled());

        // Existing config missing `tutorials` defaults on while keeping its
        // recorded settings intact.
        let legacy_dir = IsolatedConfigDir::new("legacy");
        std::fs::write(
            legacy_dir.file(),
            "vsync = false\nauto_track_new_quests = false\n[keybinds]\njump = \"KeyJ\"\n",
        )
        .expect("write existing config without tutorials");
        let legacy = tutorial_settings_app(Some(legacy_dir.0.clone()), GameState::Playing);
        assert!(legacy.world().resource::<TutorialsEnabled>().0);
        assert!(legacy.world().resource::<TutorialTips>().is_enabled());
        assert!(!legacy.world().resource::<VsyncEnabled>().0);
        assert!(!legacy.world().resource::<AutoTrackNewQuests>().0);
        assert_eq!(
            legacy.world().resource::<Keybinds>().get(Control::Jump),
            Some(Binding::Key(KeyCode::KeyJ))
        );

        // Existing config with `tutorials = false` starts disabled regardless
        // of plugin registration order, rejects requests, and survives
        // relaunch and session replacement across characters.
        let disabled_dir = IsolatedConfigDir::new("disabled");
        std::fs::write(disabled_dir.file(), "tutorials = false\n")
            .expect("write disabled tutorials config");
        let mut settings_first = App::new();
        settings_first.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(disabled_dir.0.clone()),
                vsync_override: None,
            },
            crate::ui::tutorial::TutorialPlugin,
        ));
        assert!(!settings_first.world().resource::<TutorialsEnabled>().0);
        assert!(
            !settings_first
                .world()
                .resource::<TutorialTips>()
                .is_enabled()
        );

        let mut relaunched =
            tutorial_settings_app(Some(disabled_dir.0.clone()), GameState::Playing);
        assert!(!relaunched.world().resource::<TutorialsEnabled>().0);
        assert!(!relaunched.world().resource::<TutorialTips>().is_enabled());
        assert!(
            !relaunched
                .world_mut()
                .resource_mut::<TutorialTips>()
                .request(sample_tip("narrow_jump")),
            "disabled config must suppress tips immediately after relaunch"
        );
        relaunched
            .world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        relaunched.update();
        relaunched.update();
        relaunched
            .world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        relaunched.update();
        relaunched.update();
        assert!(!relaunched.world().resource::<TutorialsEnabled>().0);
        assert!(
            !relaunched.world().resource::<TutorialTips>().is_enabled(),
            "preference persists across characters and session replacement"
        );
    }

    #[test]
    fn tutorials_toggles_via_keyboard_and_pointer_from_title_and_pause_menus() {
        let dir = IsolatedConfigDir::new("menus");

        // Title menu -> Settings: keyboard off, secondary click ignored, primary click on.
        let mut title_app = App::new();
        title_app
            .add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((
                TitlePlugin,
                crate::ui::tutorial::TutorialPlugin,
                SettingsPlugin {
                    smoke: false,
                    diagnostics: false,
                    directory: Some(dir.0.clone()),
                    vsync_override: None,
                },
            ));
        title_app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow));
        title_app.update();
        {
            let mut input = title_app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.press(KeyCode::KeyS);
            input.press(KeyCode::Enter);
        }
        title_app.update();
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            action_label_text(&mut title_app, Action::ToggleTutorials),
            "Tutorials: On"
        );

        press_key(&mut title_app, KeyCode::KeyS);
        press_key(&mut title_app, KeyCode::Enter);
        press_key(&mut title_app, KeyCode::KeyS);
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ToggleTutorials)
        );
        press_key(&mut title_app, KeyCode::Enter);
        assert!(!title_app.world().resource::<TutorialsEnabled>().0);
        assert!(!title_app.world().resource::<TutorialTips>().is_enabled());
        assert_eq!(
            action_label_text(&mut title_app, Action::ToggleTutorials),
            "Tutorials: Off"
        );
        assert!(!config::load_tutorials(Some(&dir.file())));

        click_settings_action(
            &mut title_app,
            Action::ToggleTutorials,
            PointerButton::Secondary,
        );
        assert!(
            !title_app.world().resource::<TutorialsEnabled>().0,
            "secondary click must not toggle Tutorials"
        );
        click_settings_action(
            &mut title_app,
            Action::ToggleTutorials,
            PointerButton::Primary,
        );
        assert!(title_app.world().resource::<TutorialsEnabled>().0);
        assert!(title_app.world().resource::<TutorialTips>().is_enabled());
        assert_eq!(
            action_label_text(&mut title_app, Action::ToggleTutorials),
            "Tutorials: On"
        );
        assert!(config::load_tutorials(Some(&dir.file())));
        press_key(&mut title_app, KeyCode::Escape);
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut title_app, KeyCode::Escape);
        assert!(!title_app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            *title_app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );

        // Pause menu -> Settings: keyboard off, pointer on, Escape returns to Paused.
        let mut pause_app = tutorial_settings_app(Some(dir.0.clone()), GameState::Paused);
        pause_app.add_systems(PreUpdate, ui::pause.in_set(PauseInputSystems));
        pause_app.world_mut().resource_mut::<SettingsMenu>().open();
        pause_app.update();
        assert_eq!(
            action_label_text(&mut pause_app, Action::ToggleTutorials),
            "Tutorials: On"
        );
        press_key(&mut pause_app, KeyCode::KeyS);
        press_key(&mut pause_app, KeyCode::Enter);
        press_key(&mut pause_app, KeyCode::KeyS);
        press_key(&mut pause_app, KeyCode::Enter);
        assert!(!pause_app.world().resource::<TutorialsEnabled>().0);
        assert!(!pause_app.world().resource::<TutorialTips>().is_enabled());
        assert_eq!(
            action_label_text(&mut pause_app, Action::ToggleTutorials),
            "Tutorials: Off"
        );
        assert!(!config::load_tutorials(Some(&dir.file())));

        click_settings_action(
            &mut pause_app,
            Action::ToggleTutorials,
            PointerButton::Primary,
        );
        assert!(pause_app.world().resource::<TutorialsEnabled>().0);
        assert!(pause_app.world().resource::<TutorialTips>().is_enabled());
        assert_eq!(
            action_label_text(&mut pause_app, Action::ToggleTutorials),
            "Tutorials: On"
        );
        assert!(config::load_tutorials(Some(&dir.file())));
        press_key(&mut pause_app, KeyCode::Escape);
        assert!(pause_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut pause_app, KeyCode::Escape);
        assert!(!pause_app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            *pause_app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );
    }

    #[test]
    fn disabling_tutorials_mid_lesson_clears_help_and_reenabling_only_shows_current_help() {
        let dir = IsolatedConfigDir::new("mid_lesson");
        let mut app = tutorial_settings_app(Some(dir.0.clone()), GameState::Playing);
        let first_lesson = sample_tip("narrow_jump");
        let waiting_lesson = sample_tip("wide_jump");
        let current_lesson = sample_tip("dodge");

        assert!(
            app.world_mut()
                .resource_mut::<TutorialTips>()
                .request(first_lesson)
        );
        assert!(
            app.world_mut()
                .resource_mut::<TutorialTips>()
                .request(waiting_lesson)
        );
        app.update();
        assert!(
            crate::ui::tutorial_popup::displayed_popup(app.world_mut()).is_some(),
            "unfinished lesson popup shows while Tutorials is on"
        );

        // Pause, open Settings -> Gameplay, and disable Tutorials mid-lesson.
        open_paused_settings(&mut app);
        click_settings_action(&mut app, Action::OpenGameplay, PointerButton::Primary);
        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        assert!(!app.world().resource::<TutorialsEnabled>().0);
        assert!(!app.world().resource::<TutorialTips>().is_enabled());
        assert!(!config::load_tutorials(Some(&dir.file())));

        // Return to play: cleared tips stay gone and new requests are ignored.
        resume_playing_from_settings(&mut app);
        assert_eq!(
            crate::ui::tutorial_popup::displayed_popup(app.world_mut()),
            None
        );
        assert!(
            !app.world_mut()
                .resource_mut::<TutorialTips>()
                .request(current_lesson),
            "requests stay suppressed while Tutorials is off"
        );
        app.update();
        assert_eq!(
            crate::ui::tutorial_popup::displayed_popup(app.world_mut()),
            None
        );

        // Re-enable from pause Settings and return to play: cleared lessons
        // do not resurrect, and only a fresh current request appears.
        open_paused_settings(&mut app);
        click_settings_action(&mut app, Action::OpenGameplay, PointerButton::Primary);
        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        assert!(app.world().resource::<TutorialsEnabled>().0);
        assert!(config::load_tutorials(Some(&dir.file())));
        resume_playing_from_settings(&mut app);
        assert_eq!(
            crate::ui::tutorial_popup::displayed_popup(app.world_mut()),
            None,
            "re-enabling must not resurrect previously cleared lessons"
        );
        assert!(
            app.world_mut()
                .resource_mut::<TutorialTips>()
                .request(current_lesson)
        );
        app.update();
        assert_eq!(
            app.world()
                .resource::<TutorialTips>()
                .visible_tip()
                .map(|tip| tip.id),
            Some(current_lesson.id)
        );
        assert!(crate::ui::tutorial_popup::displayed_popup(app.world_mut()).is_some());

        // Disabling and immediately re-enabling before resuming still clears
        // the interrupted lesson rather than resurrecting it.
        open_paused_settings(&mut app);
        click_settings_action(&mut app, Action::OpenGameplay, PointerButton::Primary);
        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        resume_playing_from_settings(&mut app);
        assert_eq!(
            crate::ui::tutorial_popup::displayed_popup(app.world_mut()),
            None
        );

        // Persist off and verify a fresh launch respects the isolated config.
        open_paused_settings(&mut app);
        click_settings_action(&mut app, Action::OpenGameplay, PointerButton::Primary);
        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        let relaunched = tutorial_settings_app(Some(dir.0.clone()), GameState::Playing);
        assert!(!relaunched.world().resource::<TutorialsEnabled>().0);
        assert!(!relaunched.world().resource::<TutorialTips>().is_enabled());
    }

    #[test]
    fn tutorials_and_auto_track_are_independent_and_leave_journal_and_rewards_untouched() {
        use crate::quest::{LAST_LIGHT, QuestAction, QuestStatus};

        let dir = IsolatedConfigDir::new("independence");
        let mut app = tutorial_settings_app(Some(dir.0.clone()), GameState::Playing);
        app.insert_resource(crate::quest::test_journal());
        app.update();

        let lesson = sample_tip("sprint");
        assert!(
            app.world_mut()
                .resource_mut::<TutorialTips>()
                .request(lesson)
        );
        app.update();
        assert_eq!(
            app.world()
                .resource::<TutorialTips>()
                .visible_tip()
                .map(|tip| tip.id),
            Some(lesson.id)
        );

        // Open Settings -> Gameplay while paused; snapshot journal, rewards, and unrelated settings.
        open_paused_settings(&mut app);
        click_settings_action(&mut app, Action::OpenGameplay, PointerButton::Primary);

        let before_revision = app.world().resource::<QuestJournal>().revision();
        let before_tracked = app
            .world()
            .resource::<QuestJournal>()
            .tracked_quests()
            .to_vec();
        let before_bindings = *app.world().resource::<Keybinds>();
        let before_volume = app.world().resource::<MasterVolume>().0;
        let before_vsync = app.world().resource::<VsyncEnabled>().0;
        let before_fps = *app.world().resource::<FpsPosition>();

        // Toggling Auto-track off and back on must leave Tutorials and the
        // paused lesson intact.
        let before_tutorials_tick = app
            .world()
            .get_resource_ref::<TutorialsEnabled>()
            .expect("tutorials resource")
            .last_changed();
        click_settings_action(&mut app, Action::ToggleAutoTrack, PointerButton::Primary);
        assert!(!app.world().resource::<AutoTrackNewQuests>().0);
        assert!(app.world().resource::<TutorialsEnabled>().0);
        assert_eq!(
            app.world()
                .get_resource_ref::<TutorialsEnabled>()
                .expect("tutorials resource")
                .last_changed(),
            before_tutorials_tick,
            "toggling Auto-track must not mark Tutorials changed"
        );
        assert!(config::load_tutorials(Some(&dir.file())));
        assert!(!config::load_auto_track_new_quests(Some(&dir.file())));
        click_settings_action(&mut app, Action::ToggleAutoTrack, PointerButton::Primary);
        assert!(app.world().resource::<AutoTrackNewQuests>().0);

        // Resuming proves the lesson survived Auto-track toggles untouched.
        resume_playing_from_settings(&mut app);
        assert_eq!(
            app.world()
                .resource::<TutorialTips>()
                .visible_tip()
                .map(|tip| tip.id),
            Some(lesson.id),
            "toggling Auto-track must not clear an active tutorial lesson"
        );

        // Now toggle Tutorials off and verify journal, Auto-track, and other
        // settings stay completely untouched.
        open_paused_settings(&mut app);
        click_settings_action(&mut app, Action::OpenGameplay, PointerButton::Primary);
        let journal_tick_before_tutorials = app
            .world()
            .get_resource_ref::<QuestJournal>()
            .expect("live journal")
            .last_changed();
        let auto_track_tick_before_tutorials = app
            .world()
            .get_resource_ref::<AutoTrackNewQuests>()
            .expect("auto-track resource")
            .last_changed();

        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        assert!(!app.world().resource::<TutorialsEnabled>().0);
        assert!(app.world().resource::<AutoTrackNewQuests>().0);
        assert_eq!(
            app.world()
                .get_resource_ref::<AutoTrackNewQuests>()
                .expect("auto-track resource")
                .last_changed(),
            auto_track_tick_before_tutorials,
            "toggling Tutorials must not mark Auto-track changed"
        );
        assert_eq!(
            app.world()
                .get_resource_ref::<QuestJournal>()
                .expect("live journal")
                .last_changed(),
            journal_tick_before_tutorials,
            "toggling Tutorials must not touch the live journal's change tick"
        );
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.revision(), before_revision);
        assert_eq!(journal.tracked_quests(), before_tracked.as_slice());
        assert!(journal.auto_track_enabled());
        assert_eq!(*app.world().resource::<Keybinds>(), before_bindings);
        assert_eq!(app.world().resource::<MasterVolume>().0, before_volume);
        assert_eq!(app.world().resource::<VsyncEnabled>().0, before_vsync);
        assert!(*app.world().resource::<FpsPosition>() == before_fps);

        // Progressing and completing quests while Tutorials is off still
        // advances the journal, auto-tracks new quests, and awards XP.
        let mut expected_journal = crate::quest::test_journal();
        for action in [
            QuestAction::TalkedToNemi,
            QuestAction::RecoveredCore,
            QuestAction::ReturnedCore,
            QuestAction::DiscoveredWormNest,
        ] {
            expected_journal.record(action);
            app.world_mut()
                .resource_mut::<QuestJournal>()
                .record(action);
        }
        let expected_xp = expected_journal.pending_completion_xp();
        assert!(expected_xp > 0);
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Completed));
        assert_eq!(journal.pending_completion_xp(), expected_xp);
        assert!(
            journal.is_tracked("worm_nest"),
            "Auto-track still tracks new quests while Tutorials is off"
        );

        // Toggling Tutorials back on preserves completed quests and queued XP.
        click_settings_action(&mut app, Action::ToggleTutorials, PointerButton::Primary);
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(LAST_LIGHT), Some(QuestStatus::Completed));
        assert_eq!(journal.pending_completion_xp(), expected_xp);
        assert!(journal.is_tracked("worm_nest"));
        assert!(config::load_tutorials(Some(&dir.file())));
        assert!(config::load_auto_track_new_quests(Some(&dir.file())));
    }

    fn aa_notice_visible(app: &mut App) -> bool {
        let mut query = app
            .world_mut()
            .query_filtered::<&Node, With<AntiAliasingNotice>>();
        let node = query
            .single(app.world())
            .expect("AntiAliasingNotice is spawned in Display settings");
        node.display != Display::None
    }

    fn directional_shadows_notice_visible(app: &mut App) -> bool {
        let mut query = app
            .world_mut()
            .query_filtered::<&Node, With<DirectionalShadowsNotice>>();
        let node = query
            .single(app.world())
            .expect("DirectionalShadowsNotice is spawned in Display settings");
        node.display != Display::None
    }

    fn bloom_notice_visible(app: &mut App) -> bool {
        let mut query = app.world_mut().query_filtered::<&Node, With<BloomNotice>>();
        let node = query
            .single(app.world())
            .expect("BloomNotice is spawned in Display settings");
        node.display != Display::None
    }

    #[test]
    fn bloom_settings_work_from_title_and_pause_and_reload() {
        use crate::camera::BloomPreference;
        use crate::config::BloomQuality;

        let dir = IsolatedConfigDir::new("bloom_quality");
        // Title -> Settings -> Display: the default is High, keyboard
        // cycling persists, and the Low trade-off is explained.
        let mut title_app = App::new();
        title_app
            .add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((
                TitlePlugin,
                SettingsPlugin {
                    smoke: false,
                    diagnostics: false,
                    directory: Some(dir.0.clone()),
                    vsync_override: None,
                },
            ));
        title_app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow));
        title_app.update();
        {
            let mut input = title_app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.press(KeyCode::KeyS);
            input.press(KeyCode::Enter);
        }
        title_app.update();
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut title_app, KeyCode::Enter);
        assert_eq!(
            title_app.world().resource::<SettingsMenu>().page,
            Section::Display
        );
        assert_eq!(
            title_app.world().resource::<BloomPreference>().0,
            BloomQuality::High,
            "a missing bloom key keeps the current world appearance"
        );
        assert!(
            action_label_text(&mut title_app, Action::CycleBloom)
                .contains(BloomQuality::High.label())
        );
        assert!(
            bloom_notice_visible(&mut title_app),
            "Display explains the Low trade-off"
        );
        for _ in 0..3 {
            press_key(&mut title_app, KeyCode::KeyS);
        }
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::CycleBloom)
        );
        press_key(&mut title_app, KeyCode::Enter);
        assert_eq!(
            title_app.world().resource::<BloomPreference>().0,
            BloomQuality::Off
        );
        assert_eq!(config::load_bloom(Some(&dir.file())), BloomQuality::Off);
        assert!(
            action_label_text(&mut title_app, Action::CycleBloom)
                .contains(BloomQuality::Off.label())
        );

        // Pointer activation shares the cycle; a secondary click is ignored.
        click_settings_action(&mut title_app, Action::CycleBloom, PointerButton::Secondary);
        assert_eq!(
            title_app.world().resource::<BloomPreference>().0,
            BloomQuality::Off
        );
        click_settings_action(&mut title_app, Action::CycleBloom, PointerButton::Primary);
        assert_eq!(
            title_app.world().resource::<BloomPreference>().0,
            BloomQuality::Low
        );
        assert_eq!(config::load_bloom(Some(&dir.file())), BloomQuality::Low);

        verify_bloom_in_pause_settings(&dir);
    }

    fn verify_bloom_in_pause_settings(dir: &IsolatedConfigDir) {
        use bevy::anti_alias::smaa::Smaa;
        use bevy::post_process::bloom::Bloom;

        use crate::camera::{BloomPreference, GAMEPLAY_BLOOM, LOW_BLOOM_MAX_MIP_DIMENSION};
        use crate::config::BloomQuality;

        let bloom_fields = |app: &App, cam: Entity| {
            app.world()
                .get::<Bloom>(cam)
                .map(|bloom| (bloom.intensity, bloom.max_mip_dimension))
        };

        // Pause -> Settings with FollowCamera: the choice saved from
        // Title loads as Low and applies live to the camera.
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            })
            .add_systems(
                PostUpdate,
                (
                    crate::camera::apply_bloom,
                    crate::camera::apply_anti_aliasing,
                )
                    .chain(),
            );
        let cam = app
            .world_mut()
            .spawn((FollowCamera, crate::camera::world_camera()))
            .id();
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        assert_eq!(
            app.world().resource::<BloomPreference>().0,
            BloomQuality::Low
        );
        assert_eq!(
            bloom_fields(&app, cam),
            Some((GAMEPLAY_BLOOM.intensity, LOW_BLOOM_MAX_MIP_DIMENSION)),
            "Low keeps the tuned intensity at the reduced mip limit"
        );
        assert!(
            action_label_text(&mut app, Action::CycleBloom).contains(BloomQuality::Low.label()),
            "the label shows the chosen quality in Paused"
        );

        // Keyboard cycling resumes on Display and reaches High live.
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::Enter);
        for _ in 0..3 {
            press_key(&mut app, KeyCode::KeyS);
        }
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<BloomPreference>().0,
            BloomQuality::High
        );
        assert_eq!(
            bloom_fields(&app, cam),
            Some((GAMEPLAY_BLOOM.intensity, GAMEPLAY_BLOOM.max_mip_dimension)),
            "High restores the original appearance"
        );

        // Pointer cycling to Off removes bloom; changing anti-aliasing
        // with bloom disabled leaves bloom off and persists both choices.
        click_settings_action(&mut app, Action::CycleBloom, PointerButton::Primary);
        assert_eq!(
            app.world().resource::<BloomPreference>().0,
            BloomQuality::Off
        );
        assert!(app.world().get::<Bloom>(cam).is_none());
        click_settings_action(&mut app, Action::CycleAntiAliasing, PointerButton::Primary);
        assert!(app.world().get::<Smaa>(cam).is_some());
        assert!(
            app.world().get::<Bloom>(cam).is_none(),
            "changing anti-aliasing must not re-enable Off bloom"
        );
        assert_eq!(config::load_bloom(Some(&dir.file())), BloomQuality::Off);

        // Relaunch: Off loads, the label reports it, rendering stays
        // bloom-free, and pointer cycling returns to High.
        let mut relaunched = App::new();
        relaunched
            .add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            })
            .add_systems(
                PostUpdate,
                (
                    crate::camera::apply_bloom,
                    crate::camera::apply_anti_aliasing,
                )
                    .chain(),
            );
        let cam = relaunched
            .world_mut()
            .spawn((FollowCamera, crate::camera::world_camera()))
            .id();
        relaunched.world_mut().resource_mut::<SettingsMenu>().open();
        relaunched.update();
        assert_eq!(
            relaunched.world().resource::<BloomPreference>().0,
            BloomQuality::Off,
            "Off survives a relaunch"
        );
        assert!(relaunched.world().get::<Bloom>(cam).is_none());
        press_key(&mut relaunched, KeyCode::Enter);
        press_key(&mut relaunched, KeyCode::Enter);
        assert!(
            action_label_text(&mut relaunched, Action::CycleBloom)
                .contains(BloomQuality::Off.label())
        );
        click_settings_action(&mut relaunched, Action::CycleBloom, PointerButton::Primary);
        click_settings_action(&mut relaunched, Action::CycleBloom, PointerButton::Primary);
        assert_eq!(
            relaunched.world().resource::<BloomPreference>().0,
            BloomQuality::High
        );
        assert_eq!(
            bloom_fields(&relaunched, cam),
            Some((GAMEPLAY_BLOOM.intensity, GAMEPLAY_BLOOM.max_mip_dimension))
        );
        assert_eq!(config::load_bloom(Some(&dir.file())), BloomQuality::High);
    }

    #[test]
    fn directional_shadows_work_from_title_and_pause_and_reload() {
        use crate::config::DirectionalShadowQuality;
        use crate::world::DirectionalShadowPreference;

        let dir = IsolatedConfigDir::new("directional_shadows");
        // Title -> Settings -> Display: the default is High, keyboard
        // cycling persists, and the Low trade-off is explained.
        let mut title_app = App::new();
        title_app
            .add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((
                TitlePlugin,
                SettingsPlugin {
                    smoke: false,
                    diagnostics: false,
                    directory: Some(dir.0.clone()),
                    vsync_override: None,
                },
            ));
        title_app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow));
        title_app.update();
        {
            let mut input = title_app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.press(KeyCode::KeyS);
            input.press(KeyCode::Enter);
        }
        title_app.update();
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut title_app, KeyCode::Enter);
        assert_eq!(
            title_app.world().resource::<SettingsMenu>().page,
            Section::Display
        );
        assert_eq!(
            title_app
                .world()
                .resource::<DirectionalShadowPreference>()
                .0,
            DirectionalShadowQuality::High,
            "a missing directional_shadows key keeps the current cascade configuration"
        );
        assert!(
            action_label_text(&mut title_app, Action::CycleDirectionalShadows)
                .contains(DirectionalShadowQuality::High.label())
        );
        assert!(
            directional_shadows_notice_visible(&mut title_app),
            "Display explains the Low trade-off"
        );
        for _ in 0..4 {
            press_key(&mut title_app, KeyCode::KeyS);
        }
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::CycleDirectionalShadows)
        );
        press_key(&mut title_app, KeyCode::Enter);
        assert_eq!(
            title_app
                .world()
                .resource::<DirectionalShadowPreference>()
                .0,
            DirectionalShadowQuality::Off
        );
        assert_eq!(
            config::load_directional_shadows(Some(&dir.file())),
            DirectionalShadowQuality::Off
        );
        assert!(
            action_label_text(&mut title_app, Action::CycleDirectionalShadows)
                .contains(DirectionalShadowQuality::Off.label())
        );

        // Pointer activation shares the cycle; a secondary click is ignored.
        click_settings_action(
            &mut title_app,
            Action::CycleDirectionalShadows,
            PointerButton::Secondary,
        );
        assert_eq!(
            title_app
                .world()
                .resource::<DirectionalShadowPreference>()
                .0,
            DirectionalShadowQuality::Off
        );
        click_settings_action(
            &mut title_app,
            Action::CycleDirectionalShadows,
            PointerButton::Primary,
        );
        assert_eq!(
            title_app
                .world()
                .resource::<DirectionalShadowPreference>()
                .0,
            DirectionalShadowQuality::Low
        );
        assert_eq!(
            config::load_directional_shadows(Some(&dir.file())),
            DirectionalShadowQuality::Low
        );

        verify_directional_shadows_in_pause_settings(&dir);
    }

    fn key_light_fields(
        app: &App,
        key: Entity,
    ) -> (bool, bool, f32, bevy::light::CascadeShadowConfig) {
        let light = app
            .world()
            .get::<DirectionalLight>(key)
            .expect("key light carries a DirectionalLight");
        let cascade = app
            .world()
            .get::<bevy::light::CascadeShadowConfig>(key)
            .expect("key light carries a CascadeShadowConfig");
        (
            light.shadow_maps_enabled,
            light.contact_shadows_enabled,
            light.illuminance,
            cascade.clone(),
        )
    }

    fn directional_fields(app: &App, entity: Entity) -> (bool, bool, f32) {
        let light = app
            .world()
            .get::<DirectionalLight>(entity)
            .expect("entity carries a DirectionalLight");
        (
            light.shadow_maps_enabled,
            light.contact_shadows_enabled,
            light.illuminance,
        )
    }

    fn point_light_fields(app: &App, entity: Entity) -> (f32, f32) {
        let light = app
            .world()
            .get::<PointLight>(entity)
            .expect("entity carries a PointLight");
        (light.intensity, light.range)
    }

    fn assert_directional_quality(
        app: &App,
        key: Entity,
        quality: crate::config::DirectionalShadowQuality,
        illuminance: f32,
    ) {
        use crate::world::{cascade_eq, cascade_for_quality, directional_shadow_flags};

        let (maps, contact, actual_illuminance, cascade) = key_light_fields(app, key);
        assert_eq!(
            (maps, contact),
            directional_shadow_flags(quality),
            "shadow flags follow the {quality:?} preset"
        );
        assert_eq!(
            actual_illuminance, illuminance,
            "changing shadow quality keeps the key light's illumination"
        );
        assert!(
            cascade_eq(&cascade, &cascade_for_quality(quality)),
            "cascades follow the {quality:?} preset"
        );
    }

    /// A paused app with Settings open on the isolated config, a key light
    /// as `spawn_lights` spawns it (the High defaults), the shadowless
    /// aurora fill, and an interior point light, plus the fill and interior
    /// fields captured before any preference change.
    fn directional_pause_fixture(
        dir: &IsolatedConfigDir,
    ) -> (
        App,
        Entity,
        Entity,
        Entity,
        f32,
        (bool, bool, f32),
        (f32, f32),
    ) {
        use bevy::light::CascadeShadowConfig;

        use crate::world::SurfaceKeyLight;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            })
            .add_systems(Update, crate::world::apply_directional_shadows);
        let key = app
            .world_mut()
            .spawn((
                SurfaceKeyLight,
                DirectionalLight {
                    illuminance: 560.0,
                    shadow_maps_enabled: true,
                    contact_shadows_enabled: true,
                    ..default()
                },
                CascadeShadowConfig::default(),
            ))
            .id();
        let fill = app
            .world_mut()
            .spawn((
                Name::new("Aurora fill"),
                DirectionalLight {
                    illuminance: 145.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
            ))
            .id();
        let interior = app
            .world_mut()
            .spawn((
                Name::new("Interior"),
                PointLight {
                    intensity: 40_000.0,
                    range: 20.0,
                    ..default()
                },
            ))
            .id();
        let key_illuminance = key_light_fields(&app, key).2;
        let fill_fields = directional_fields(&app, fill);
        let interior_fields = point_light_fields(&app, interior);
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        (
            app,
            key,
            fill,
            interior,
            key_illuminance,
            fill_fields,
            interior_fields,
        )
    }

    fn verify_directional_shadows_in_pause_settings(dir: &IsolatedConfigDir) {
        use bevy::light::CascadeShadowConfig;

        use crate::config::DirectionalShadowQuality;
        use crate::world::{
            DirectionalShadowPreference, LOW_SHADOW_CASCADES, LOW_SHADOW_MAX_DISTANCE_M, cascade_eq,
        };

        let (mut app, key, fill, interior, key_illuminance, fill_fields, interior_fields) =
            directional_pause_fixture(dir);
        // The choice saved from Title loads as Low and applies live to the
        // key light only: three cascades over the Low distance, contact
        // shadows retained, fill and interior lights untouched.
        assert_eq!(
            app.world().resource::<DirectionalShadowPreference>().0,
            DirectionalShadowQuality::Low
        );
        assert_directional_quality(&app, key, DirectionalShadowQuality::Low, key_illuminance);
        let low_cascade = key_light_fields(&app, key).3;
        assert_eq!(low_cascade.bounds.len(), LOW_SHADOW_CASCADES);
        assert!(
            (low_cascade
                .bounds
                .last()
                .copied()
                .expect("Low has a far bound")
                - LOW_SHADOW_MAX_DISTANCE_M)
                .abs()
                < 0.01,
            "Low cascades reach the Low maximum distance"
        );
        assert!(
            action_label_text(&mut app, Action::CycleDirectionalShadows)
                .contains(DirectionalShadowQuality::Low.label()),
            "the label shows the chosen quality in Paused"
        );
        assert_eq!(
            directional_fields(&app, fill),
            fill_fields,
            "applying Low leaves the aurora fill unchanged"
        );

        // Keyboard cycling resumes on Display and reaches High live,
        // restoring the default cascades.
        press_key(&mut app, KeyCode::Enter);
        press_key(&mut app, KeyCode::Enter);
        for _ in 0..4 {
            press_key(&mut app, KeyCode::KeyS);
        }
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<DirectionalShadowPreference>().0,
            DirectionalShadowQuality::High
        );
        assert_directional_quality(&app, key, DirectionalShadowQuality::High, key_illuminance);
        assert!(
            cascade_eq(
                &key_light_fields(&app, key).3,
                &CascadeShadowConfig::default()
            ),
            "High restores the default cascades"
        );

        // Pointer cycling to Off disables both shadow maps and contact
        // shadows while keeping the illumination.
        click_settings_action(
            &mut app,
            Action::CycleDirectionalShadows,
            PointerButton::Primary,
        );
        assert_eq!(
            app.world().resource::<DirectionalShadowPreference>().0,
            DirectionalShadowQuality::Off
        );
        assert_directional_quality(&app, key, DirectionalShadowQuality::Off, key_illuminance);

        verify_directional_shadows_indoors(
            &mut app,
            dir,
            key,
            fill,
            interior,
            key_illuminance,
            interior_fields,
        );
        verify_directional_shadows_relaunch(dir, key_illuminance);
    }

    fn verify_directional_shadows_indoors(
        app: &mut App,
        dir: &IsolatedConfigDir,
        key: Entity,
        fill: Entity,
        interior: Entity,
        key_illuminance: f32,
        interior_fields: (f32, f32),
    ) {
        use crate::config::DirectionalShadowQuality;
        use crate::world::{DirectionalShadowPreference, SurfaceKeyLight, cascade_for_quality};

        // Indoors there is no key light: cycling to High persists, and the
        // interior light is untouched throughout.
        app.world_mut().despawn(key);
        app.world_mut().despawn(fill);
        click_settings_action(app, Action::CycleDirectionalShadows, PointerButton::Primary);
        click_settings_action(app, Action::CycleDirectionalShadows, PointerButton::Primary);
        assert_eq!(
            app.world().resource::<DirectionalShadowPreference>().0,
            DirectionalShadowQuality::High
        );
        assert_eq!(
            config::load_directional_shadows(Some(&dir.file())),
            DirectionalShadowQuality::High
        );
        assert_eq!(
            point_light_fields(app, interior),
            interior_fields,
            "changing shadows indoors leaves interior lighting unchanged"
        );

        // Returning to the surface spawns a fresh key light; the saved High
        // choice replaces its stale Low configuration on the next frame.
        let key = app
            .world_mut()
            .spawn((
                SurfaceKeyLight,
                DirectionalLight {
                    illuminance: key_illuminance,
                    shadow_maps_enabled: true,
                    contact_shadows_enabled: true,
                    ..default()
                },
                cascade_for_quality(DirectionalShadowQuality::Low),
            ))
            .id();
        app.update();
        assert_directional_quality(app, key, DirectionalShadowQuality::High, key_illuminance);
    }

    fn verify_directional_shadows_relaunch(dir: &IsolatedConfigDir, key_illuminance: f32) {
        use crate::config::DirectionalShadowQuality;
        use crate::world::{DirectionalShadowPreference, SurfaceKeyLight, cascade_for_quality};

        // Relaunch: High loads from the same isolated config and corrects a
        // stale spawn, with the label reporting the restored choice.
        let mut relaunched = App::new();
        relaunched
            .add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            })
            .add_systems(Update, crate::world::apply_directional_shadows);
        let key = relaunched
            .world_mut()
            .spawn((
                SurfaceKeyLight,
                DirectionalLight {
                    illuminance: key_illuminance,
                    shadow_maps_enabled: true,
                    contact_shadows_enabled: true,
                    ..default()
                },
                cascade_for_quality(DirectionalShadowQuality::Low),
            ))
            .id();
        relaunched.world_mut().resource_mut::<SettingsMenu>().open();
        relaunched.update();
        assert_eq!(
            relaunched
                .world()
                .resource::<DirectionalShadowPreference>()
                .0,
            DirectionalShadowQuality::High,
            "High survives a relaunch with the same isolated config"
        );
        assert_directional_quality(
            &relaunched,
            key,
            DirectionalShadowQuality::High,
            key_illuminance,
        );
        assert!(
            action_label_text(&mut relaunched, Action::CycleDirectionalShadows)
                .contains(DirectionalShadowQuality::High.label())
        );
    }

    #[test]
    fn anti_aliasing_settings_work_from_title_and_pause_and_handle_ssao_fallback() {
        use crate::config::AntiAliasing;

        let dir = IsolatedConfigDir::new("anti_aliasing");
        // Title -> Settings: keyboard and pointer cycling, persistence, Escape back.
        let mut title_app = App::new();
        title_app
            .add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .add_plugins((
                TitlePlugin,
                SettingsPlugin {
                    smoke: false,
                    diagnostics: false,
                    directory: Some(dir.0.clone()),
                    vsync_override: None,
                },
            ));
        title_app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow));
        title_app.update();
        {
            let mut input = title_app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.press(KeyCode::KeyS);
            input.press(KeyCode::Enter);
        }
        title_app.update();
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            title_app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Msaa4
        );
        assert!(
            action_label_text(&mut title_app, Action::CycleAntiAliasing)
                .contains(AntiAliasing::Msaa4.label())
        );
        assert!(!aa_notice_visible(&mut title_app));

        press_key(&mut title_app, KeyCode::Enter);
        for _ in 0..2 {
            press_key(&mut title_app, KeyCode::KeyS);
        }
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::CycleAntiAliasing)
        );
        press_key(&mut title_app, KeyCode::Enter);
        assert_eq!(
            title_app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Smaa
        );
        assert_eq!(
            config::load_anti_aliasing(Some(&dir.file())),
            AntiAliasing::Smaa
        );
        click_settings_action(
            &mut title_app,
            Action::CycleAntiAliasing,
            PointerButton::Secondary,
        );
        assert_eq!(
            title_app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Smaa
        );
        click_settings_action(
            &mut title_app,
            Action::CycleAntiAliasing,
            PointerButton::Primary,
        );
        assert_eq!(
            title_app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Taa
        );
        assert_eq!(
            config::load_anti_aliasing(Some(&dir.file())),
            AntiAliasing::Taa
        );

        // Pause -> Settings with FollowCamera: relaunch loads TAA, applies live,
        // and exercises SSAO fallback, restoration, and explicit override.
        verify_ssao_fallback_in_pause_settings(&dir);
    }

    fn verify_ssao_fallback_in_pause_settings(dir: &IsolatedConfigDir) {
        use crate::config::AntiAliasing;
        use bevy::anti_alias::{smaa::Smaa, taa::TemporalAntiAliasing};

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            })
            .add_systems(PostUpdate, crate::camera::apply_anti_aliasing);
        let cam = app
            .world_mut()
            .spawn((FollowCamera, crate::camera::world_camera()))
            .id();
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        press_key(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Taa
        );
        assert!(app.world().get::<TemporalAntiAliasing>(cam).is_some());
        assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Off));

        // Cycle TAA -> Off -> MSAA 4x.
        click_settings_action(&mut app, Action::CycleAntiAliasing, PointerButton::Primary);
        assert_eq!(
            app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Off
        );
        assert!(app.world().get::<TemporalAntiAliasing>(cam).is_none());
        click_settings_action(&mut app, Action::CycleAntiAliasing, PointerButton::Primary);
        assert_eq!(
            app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Msaa4
        );
        assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Sample4));

        // Activate SSAO on FollowCamera: MSAA 4x falls back to SMAA without changing saved config.
        app.world_mut()
            .entity_mut(cam)
            .insert(ScreenSpaceAmbientOcclusion::default());
        app.update();
        assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Off));
        assert!(app.world().get::<Smaa>(cam).is_some());
        assert!(
            action_label_text(&mut app, Action::CycleAntiAliasing)
                .contains(AntiAliasing::Smaa.label())
        );
        assert!(aa_notice_visible(&mut app));
        assert_eq!(
            config::load_anti_aliasing(Some(&dir.file())),
            AntiAliasing::Msaa4
        );

        // Removing SSAO restores MSAA 4x automatically.
        app.world_mut()
            .entity_mut(cam)
            .remove::<ScreenSpaceAmbientOcclusion>();
        app.update();
        assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Sample4));
        assert!(app.world().get::<Smaa>(cam).is_none());
        assert!(
            action_label_text(&mut app, Action::CycleAntiAliasing)
                .contains(AntiAliasing::Msaa4.label())
        );
        assert!(!aa_notice_visible(&mut app));

        // Re-enable SSAO and explicitly cycle while conflicted: skips MSAA 4x
        // (SMAA fallback -> TAA -> Off -> SMAA -> TAA) and preserves explicit TAA when SSAO turns off.
        app.world_mut()
            .entity_mut(cam)
            .insert(ScreenSpaceAmbientOcclusion::default());
        app.update();
        for expected in [
            AntiAliasing::Taa,
            AntiAliasing::Off,
            AntiAliasing::Smaa,
            AntiAliasing::Taa,
        ] {
            click_settings_action(&mut app, Action::CycleAntiAliasing, PointerButton::Primary);
            assert_eq!(app.world().resource::<AntiAliasingPreference>().0, expected);
            assert!(!aa_notice_visible(&mut app));
        }
        app.world_mut()
            .entity_mut(cam)
            .remove::<ScreenSpaceAmbientOcclusion>();
        app.update();
        assert_eq!(
            app.world().resource::<AntiAliasingPreference>().0,
            AntiAliasing::Taa
        );
        assert!(app.world().get::<TemporalAntiAliasing>(cam).is_some());
    }

    fn ssao_notice_visible(app: &mut App) -> bool {
        let mut query = app.world_mut().query_filtered::<&Node, With<SsaoNotice>>();
        let node = query
            .single(app.world())
            .expect("SsaoNotice is spawned in Display settings");
        node.display != Display::None
    }

    #[test]
    fn ssao_setting_works_from_title_and_pause_and_reports_unavailable_hardware() {
        use crate::camera::SsaoSupport;

        let dir = IsolatedConfigDir::new("ssao_settings");
        // Title -> Settings -> Display: a missing key uses the renderer
        // default, keyboard toggling persists, and Back restores focus.
        let mut title_app = App::new();
        title_app
            .add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .insert_state(GameState::Title)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::save::SaveSlot>()
            .init_resource::<crate::save::RunSave>()
            .insert_resource(SsaoSupport(true))
            .add_plugins((
                TitlePlugin,
                SettingsPlugin {
                    smoke: false,
                    diagnostics: false,
                    directory: Some(dir.0.clone()),
                    vsync_override: None,
                },
            ));
        title_app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow));
        title_app.update();
        assert!(
            title_app.world().resource::<SsaoPreference>().0,
            "a missing ssao key uses the renderer default"
        );
        {
            let mut input = title_app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.press(KeyCode::KeyS);
            input.press(KeyCode::Enter);
        }
        title_app.update();
        assert!(title_app.world().resource::<SettingsMenu>().is_open());
        press_key(&mut title_app, KeyCode::Enter);
        assert_eq!(
            title_app.world().resource::<SettingsMenu>().page,
            Section::Display
        );
        assert!(
            action_label_text(&mut title_app, Action::ToggleSsao).contains(": On"),
            "supported hardware reports the default state as on"
        );
        assert!(
            !ssao_notice_visible(&mut title_app),
            "supported hardware shows no SSAO notice"
        );
        for _ in 0..5 {
            press_key(&mut title_app, KeyCode::KeyS);
        }
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::ToggleSsao)
        );
        press_key(&mut title_app, KeyCode::Enter);
        assert!(!title_app.world().resource::<SsaoPreference>().0);
        assert!(!config::load_ssao(Some(&dir.file())));
        assert!(action_label_text(&mut title_app, Action::ToggleSsao).contains(": Off"));
        press_key(&mut title_app, KeyCode::Escape);
        assert_eq!(
            title_app.world().resource::<SettingsSelection>().0,
            SelectionTarget::Action(Action::OpenDisplay),
            "Back from Display restores focus to Display"
        );
        press_key(&mut title_app, KeyCode::Escape);
        assert!(!title_app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            *title_app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );

        verify_ssao_setting_in_pause_settings(&dir);
    }

    fn verify_ssao_setting_in_pause_settings(dir: &IsolatedConfigDir) {
        use crate::camera::{GAMEPLAY_SSAO, SsaoSupport};
        use bevy::anti_alias::smaa::Smaa;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(SsaoSupport(true))
            .add_plugins(SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            })
            .add_systems(
                PostUpdate,
                (
                    crate::camera::apply_ssao,
                    ApplyDeferred,
                    crate::camera::apply_anti_aliasing,
                )
                    .chain(),
            );
        let cam = app
            .world_mut()
            .spawn((FollowCamera, crate::camera::world_camera()))
            .id();
        app.world_mut().resource_mut::<SettingsMenu>().open();
        app.update();
        // The choice saved from Title loads here and applies to the camera.
        assert!(!app.world().resource::<SsaoPreference>().0);
        assert!(
            app.world()
                .get::<ScreenSpaceAmbientOcclusion>(cam)
                .is_none()
        );
        assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Sample4));
        press_key(&mut app, KeyCode::Enter);
        assert!(action_label_text(&mut app, Action::ToggleSsao).contains(": Off"));

        // Repeated pointer and keyboard toggles attach and remove SSAO,
        // restore the saved MSAA 4x each time they turn it off, and leave
        // the other camera effects in place.
        for _ in 0..2 {
            click_settings_action(&mut app, Action::ToggleSsao, PointerButton::Secondary);
            assert!(
                !app.world().resource::<SsaoPreference>().0,
                "secondary click must not toggle SSAO"
            );
            click_settings_action(&mut app, Action::ToggleSsao, PointerButton::Primary);
            assert!(app.world().resource::<SsaoPreference>().0);
            assert!(config::load_ssao(Some(&dir.file())));
            assert_eq!(
                app.world().get::<ScreenSpaceAmbientOcclusion>(cam),
                Some(&GAMEPLAY_SSAO)
            );
            assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Off));
            assert!(app.world().get::<Smaa>(cam).is_some());
            assert!(
                app.world().get::<bevy::pbr::ContactShadows>(cam).is_some(),
                "other camera effects survive toggling SSAO on"
            );
            assert!(action_label_text(&mut app, Action::ToggleSsao).contains(": On"));
            press_key(&mut app, KeyCode::Enter);
            assert!(!app.world().resource::<SsaoPreference>().0);
            assert!(!config::load_ssao(Some(&dir.file())));
            assert!(
                app.world()
                    .get::<ScreenSpaceAmbientOcclusion>(cam)
                    .is_none()
            );
            assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Sample4));
            assert!(app.world().get::<Smaa>(cam).is_none());
            assert!(
                app.world().get::<bevy::pbr::ContactShadows>(cam).is_some(),
                "other camera effects survive toggling SSAO off"
            );
        }

        // Unsupported hardware reports unavailable, never active, removes
        // the effect, and ignores toggles without rewriting the preference.
        click_settings_action(&mut app, Action::ToggleSsao, PointerButton::Primary);
        assert!(app.world().resource::<SsaoPreference>().0);
        app.world_mut().resource_mut::<SsaoSupport>().0 = false;
        app.update();
        let label = action_label_text(&mut app, Action::ToggleSsao);
        assert!(label.contains("Unavailable"), "{label}");
        assert!(!label.contains(": On"), "{label}");
        assert!(
            ssao_notice_visible(&mut app),
            "unsupported hardware shows the SSAO notice"
        );
        assert!(
            app.world()
                .get::<ScreenSpaceAmbientOcclusion>(cam)
                .is_none()
        );
        assert_eq!(app.world().get::<Msaa>(cam), Some(&Msaa::Sample4));
        click_settings_action(&mut app, Action::ToggleSsao, PointerButton::Primary);
        assert!(
            app.world().resource::<SsaoPreference>().0,
            "toggling while unavailable leaves the preference unchanged"
        );
        assert!(config::load_ssao(Some(&dir.file())));
        app.world_mut().resource_mut::<SsaoSupport>().0 = true;
        app.update();
        assert!(
            action_label_text(&mut app, Action::ToggleSsao).contains(": On"),
            "restoring support reports the untouched preference again"
        );
        assert!(
            !ssao_notice_visible(&mut app),
            "restoring support hides the SSAO notice again"
        );
        assert_eq!(
            app.world().get::<ScreenSpaceAmbientOcclusion>(cam),
            Some(&GAMEPLAY_SSAO)
        );
        click_settings_action(&mut app, Action::ToggleSsao, PointerButton::Primary);
        assert!(!app.world().resource::<SsaoPreference>().0);

        // Loading and Area-transfer states keep the effective choice.
        for next in [GameState::Loading, GameState::Transferring] {
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(next);
            app.update();
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            app.update();
            assert!(!app.world().resource::<SsaoPreference>().0);
            assert!(
                app.world()
                    .get::<ScreenSpaceAmbientOcclusion>(cam)
                    .is_none()
            );
        }

        // Relaunching with the same isolated config picks the choice up.
        let mut relaunched = App::new();
        relaunched.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            SettingsPlugin {
                smoke: false,
                diagnostics: false,
                directory: Some(dir.0.clone()),
                vsync_override: None,
            },
        ));
        assert!(!relaunched.world().resource::<SsaoPreference>().0);
    }
}
