use super::{
    consumable_hud, death_screen, dialogue_ui,
    menu_input::{
        HostMenu, MenuOwner, MenuShortcuts, PlayerMenuAdapter, closes_interaction, host_owner,
        playing_owner,
    },
    menu_ui, power_hud, quest_hud, ranged_hud, sleep, title,
};
use strum::VariantArray;

use crate::{settings::SettingsMenu, title::picker::SavePicker};
use az::CheckedAs;
use bevy::{
    app::AppExit,
    asset::{AssetId, uuid_handle},
    prelude::*,
};
use plutonian_game::{
    GameState,
    attributes::MovementCosts,
    camera::orbit_forward,
    combat::{Health, Uumma},
    content::{Items, Locations, RegionCache},
    controls::{Control, Keybinds},
    crossing::WaystoneState,
    dialogue::{Dialogue, DialogueCatalog, Speaker},
    dungeon::{DungeonProgress, DungeonTarget},
    experience::{ExperienceNotice, ExperienceUpdates},
    interaction::{
        InteractionSystems, InteractionTarget, Nearby, ReadableNotice, SkillInspect, Target,
    },
    loading::LoadStatus,
    pause::PauseInputSystems,
    player::{Player, Stamina},
    player_menu::PlayerMenu,
    quest::QuestJournal,
    save::{SaveNotice, SaveSlot},
    world::{AreaId, WorldLayout},
};

pub struct GameUiPlugin;
#[derive(Component)]
pub struct RegionText;
#[derive(Component)]
pub struct HealthBar;
#[derive(Component)]
pub struct HealthBarFill;
#[derive(Component)]
pub(crate) struct StaminaBar;
#[derive(Component)]
pub(crate) struct StaminaBarFill;

#[derive(Clone, Copy, PartialEq, Eq, Debug, VariantArray)]
pub(crate) enum StaminaThreshold {
    Jump,
    Dodge,
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct StaminaThresholdMarker(pub(crate) StaminaThreshold);

#[derive(Component)]
pub(super) struct StatusBar {
    pub(super) kind: StatusBarKind,
    track: Entity,
    pub(super) fill: Entity,
    opacity: f32,
}

#[derive(Component)]
pub(super) struct StatusBarTrack;

#[derive(Clone, Copy)]
pub(super) enum StatusBarKind {
    Health,
    Stamina,
    Uumma,
}

impl StatusBarKind {
    fn fill_color(self) -> Color {
        match self {
            Self::Health => Color::srgb(0.94, 0.32, 0.35),
            Self::Stamina => Color::srgb(0.36, 0.78, 0.43),
            Self::Uumma => Color::srgb(1.0, 1.0, 1.0),
        }
    }
}

const BAR_FADE_SECONDS: f32 = 0.65;
pub(crate) const BAR_TRACK_COLOR: Color = Color::srgb(0.045, 0.065, 0.09);
const BAR_BORDER_COLOR: Color = Color::srgb(0.30, 0.38, 0.44);
const STAMINA_MARKER_WIDTH_PX: f32 = 2.0;
const STAMINA_MARKER_AFFORDABLE_COLOR: Color = Color::srgba(0.95, 0.98, 1.0, 0.55);
const STAMINA_MARKER_JUMP_LOW_COLOR: Color = Color::srgb(0.98, 0.78, 0.25);
const STAMINA_MARKER_DODGE_LOW_COLOR: Color = Color::srgb(0.96, 0.42, 0.30);
pub(crate) const STATUS_BAR_TRACK_WIDTH_PX: f32 = 368.0;
const STATUS_BAR_HEIGHT_PX: f32 = 10.0;
const STATUS_BAR_GAP_PX: f32 = 4.0;
pub(crate) const STATUS_BAR_BOTTOM_PX: f32 = 10.0;
const HEALTH_BAR_BOTTOM_PX: f32 = STATUS_BAR_BOTTOM_PX + STATUS_BAR_HEIGHT_PX + STATUS_BAR_GAP_PX;
const UUMMA_BAR_BOTTOM_PX: f32 = HEALTH_BAR_BOTTOM_PX + STATUS_BAR_HEIGHT_PX + STATUS_BAR_GAP_PX;
/// Vertical span of the three stacked pool bars (Stamina, Health, Uumma).
pub(crate) const STATUS_BAR_STACK_HEIGHT_PX: f32 =
    UUMMA_BAR_BOTTOM_PX + STATUS_BAR_HEIGHT_PX - STATUS_BAR_BOTTOM_PX;
pub(crate) const HUD_SLOT_BG_ALPHA: f32 = 0.90;
/// Border for a flank HUD slot whose action can currently be taken.
pub(crate) const HUD_SLOT_BORDER: Color = Color::srgb(0.36, 0.78, 0.88);
/// Greyed-out treatment shared by flank HUD slots whose action cannot
/// currently be taken, so both flank icons speak the same language.
pub(crate) const HUD_SLOT_UNAVAILABLE_BG_ALPHA: f32 = 0.65;
pub(crate) const HUD_SLOT_UNAVAILABLE_BORDER: Color = Color::srgb(0.34, 0.38, 0.42);
pub(crate) const HUD_SLOT_UNAVAILABLE_GLYPH_TINT: Color = Color::srgba(0.42, 0.44, 0.48, 0.45);

/// Spawn a full-width absolute bottom HUD row aligned with the stacked pool bars.
pub(crate) fn spawn_bottom_hud_row(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                bottom: px(STATUS_BAR_BOTTOM_PX),
                height: px(STATUS_BAR_STACK_HEIGHT_PX),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id()
}

/// Flexible spacer for either side of a bottom HUD row.
pub(crate) fn bottom_hud_side_spacer() -> Node {
    Node {
        flex_basis: px(0),
        flex_grow: 1.0,
        min_width: px(0),
        ..default()
    }
}

/// Fixed-width center spacer matching the centered pool-bar tracks.
pub(crate) fn bottom_hud_track_spacer() -> Node {
    Node {
        width: px(STATUS_BAR_TRACK_WIDTH_PX),
        flex_shrink: 0.0,
        ..default()
    }
}

/// Framed HUD icon slot node sized to the pool-bar stack height.
pub(crate) fn hud_slot_node(width: f32, display: Display) -> Node {
    Node {
        display,
        width: px(width),
        height: px(STATUS_BAR_STACK_HEIGHT_PX),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(2)),
        overflow: Overflow::clip(),
        ..default()
    }
}

/// Stretched glyph image filling its parent HUD icon slot.
pub(crate) fn hud_slot_glyph(image: Handle<Image>) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        ImageNode::new(image).with_mode(NodeImageMode::Stretch),
        Pickable::IGNORE,
    )
}
#[derive(Component)]
pub struct StatusText;
#[derive(Component)]
struct ExperienceText;
#[derive(Component)]
pub struct PausePanel;
#[derive(Component)]
struct PauseConfirmPanel;
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, VariantArray)]
pub enum Action {
    #[default]
    Resume,
    Load,
    Settings,
    QuitToTitle,
    Quit,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, VariantArray)]
enum ConfirmChoice {
    Confirm,
    #[default]
    Cancel,
}

impl ConfirmChoice {
    fn label(self) -> &'static str {
        match self {
            Self::Confirm => "Confirm",
            Self::Cancel => "Cancel",
        }
    }
}

#[derive(Resource, Default)]
struct PauseSelection(Action);

/// State for the pause menu's unsaved-progress confirmation modal.
#[derive(Resource, Default)]
pub(crate) struct PauseConfirm {
    pending: Option<Action>,
    selection: ConfirmChoice,
}

impl PauseConfirm {
    fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    fn open(&mut self, action: Action) {
        self.pending = Some(action);
        self.selection = ConfirmChoice::Cancel;
    }

    fn close(&mut self) {
        self.pending = None;
        self.selection = ConfirmChoice::Cancel;
    }
}

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        // Font constraint: neither Exo 2 (the default font below) nor
        // Michroma (the title font) contains arrow glyphs or other
        // symbol/dingbat ranges, so UI text in those faces must stick to
        // Latin letters, digits, and common punctuation. The punctuation
        // verified present in Exo 2 is the em dash, en dash, middle dot,
        // bullet, › (U+203A), and the curly apostrophe. IBM Plex Mono (the
        // monospace face below, #494) does cover the Arrows block and the
        // punctuation above. A future UI string that needs a new
        // non-ASCII character should be checked against its font's
        // character map before it ships, not discovered as a missing
        // glyph in game.
        // Replace Bevy's default face before text layout starts, including for
        // text spawned with an implicit TextFont.
        let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
        fonts
            .insert(
                AssetId::default(),
                Font::from_bytes(include_bytes!("../../../assets/fonts/Exo2-Regular.ttf").to_vec()),
            )
            .expect("Bevy's default font asset ID must accept the game UI font");
        fonts
            .insert(
                title::TITLE_FONT.id(),
                Font::from_bytes(
                    include_bytes!("../../../assets/fonts/Michroma-Regular.ttf").to_vec(),
                ),
            )
            .expect("the title font asset ID must accept the title font");
        fonts
            .insert(
                MONO_FONT.id(),
                Font::from_bytes(
                    include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf").to_vec(),
                ),
            )
            .expect("the monospace font asset ID must accept the monospace font");
        app.add_plugins((
            consumable_hud::ConsumableHudPlugin,
            dialogue_ui::DialogueUiPlugin,
            death_screen::DeathScreenPlugin,
            super::orbit_ui::OrbitUiPlugin,
            power_hud::PowerHudPlugin,
            super::quest_banner::QuestBannerPlugin,
            quest_hud::QuestHudPlugin,
            ranged_hud::RangedHudPlugin,
            sleep::SleepPlugin,
            super::status_hud::StatusHudPlugin,
            super::transfer_overlay::TransferOverlayPlugin,
            super::tutorial::TutorialPlugin,
        ))
        .add_systems(Startup, setup)
        .init_resource::<PauseSelection>()
        .init_resource::<PauseConfirm>()
        .add_systems(OnEnter(GameState::Paused), reset_pause_selection)
        .add_systems(OnExit(GameState::Paused), close_pause_confirm)
        .add_systems(
            PreUpdate,
            pause
                .in_set(PauseInputSystems)
                .after(bevy::input::InputSystems)
                .run_if(plutonian_game::world::transfer::input_unlocked),
        )
        .add_systems(
            PreUpdate,
            pause_menu_input
                .in_set(PauseInputSystems)
                .after(bevy::input::InputSystems)
                .after(pause),
        )
        .add_systems(
            Update,
            (
                (refresh_hud, refresh_status_bars).after(plutonian_game::save::BedSaveSet),
                super::compass::refresh,
                super::compass::refresh_pins.after(ExperienceUpdates),
                refresh_prompt.after(plutonian_game::save::BedSaveSet),
                refresh_experience_notice.after(ExperienceUpdates),
                refresh_pause,
                refresh_pause_confirm,
                (
                    select_hovered_pause_button,
                    style_pause_buttons,
                    select_hovered_confirm_button,
                    style_confirm_buttons,
                )
                    .chain(),
            )
                .after(InteractionSystems),
        );
    }
}
pub(crate) const HUD_TEXT_BACKING: Color = Color::srgba(0.018, 0.035, 0.055, 0.82);

pub(crate) fn text_style(size: f32) -> (TextFont, TextColor) {
    (
        TextFont {
            font_size: size.into(),
            ..default()
        },
        TextColor(Color::srgb(0.78, 0.9, 0.94)),
    )
}

/// [`text_style`] with an explicit text color.
pub(crate) fn styled_text(size: f32, color: Color) -> (TextFont, TextColor) {
    let (font, _) = text_style(size);
    (font, TextColor(color))
}

/// IBM Plex Mono, the monospace face for numeric readouts (`#494`).
pub(crate) const MONO_FONT: Handle<Font> = uuid_handle!("1849d73f-b2a3-4b7c-bfc8-bae4c142fbe9");

/// [`text_style`] in IBM Plex Mono instead of the default face.
pub(crate) fn mono_text_style(size: f32) -> (TextFont, TextColor) {
    let (mut font, color) = text_style(size);
    font.font = MONO_FONT.into();
    (font, color)
}

pub(super) fn setup(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(6),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(4),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|hud| {
            hud.spawn((
                RegionText,
                Text::default(),
                text_style(18.0),
                Pickable::IGNORE,
            ));
            super::compass::spawn(hud);
        });
    let (bar, fill) = spawn_status_bar(&mut commands, StatusBarKind::Health, HEALTH_BAR_BOTTOM_PX);
    commands.entity(bar).insert(HealthBar);
    commands.entity(fill).insert(HealthBarFill);
    let (bar, fill) = spawn_status_bar(&mut commands, StatusBarKind::Stamina, STATUS_BAR_BOTTOM_PX);
    commands.entity(bar).insert(StaminaBar);
    commands.entity(fill).insert(StaminaBarFill);
    spawn_status_bar(&mut commands, StatusBarKind::Uumma, UUMMA_BAR_BOTTOM_PX);
    commands.spawn((
        ExperienceText,
        Text::default(),
        text_style(18.0),
        Node {
            position_type: PositionType::Absolute,
            top: px(24),
            right: px(30),
            padding: UiRect::axes(px(10), px(4)),
            border_radius: BorderRadius::all(px(3)),
            ..default()
        },
        BackgroundColor(HUD_TEXT_BACKING),
        Visibility::Hidden,
        Pickable::IGNORE,
    ));
    commands.spawn((
        StatusText,
        Text::default(),
        text_style(22.0),
        Node {
            position_type: PositionType::Absolute,
            left: px(30),
            bottom: px(65),
            max_width: percent(90),
            ..default()
        },
    ));
    commands
        .spawn((
            PausePanel,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                row_gap: px(20),
                ..default()
            },
            BackgroundColor(Color::srgba(0.005, 0.012, 0.025, 0.94)),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((Text::new("Paused"), text_style(30.0)));
            for (label, action) in [
                ("Resume", Action::Resume),
                ("Load Game", Action::Load),
                ("Settings", Action::Settings),
                ("Quit to Start", Action::QuitToTitle),
                ("Quit to desktop", Action::Quit),
            ] {
                parent
                    .spawn((
                        action,
                        Node {
                            width: px(230),
                            height: px(52),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border: UiRect::all(px(1)),
                            ..default()
                        },
                        BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                        BackgroundColor(Color::srgb(0.05, 0.13, 0.17)),
                    ))
                    .observe(buttons)
                    .with_children(|p| {
                        p.spawn((Text::new(label), text_style(20.0), Pickable::IGNORE));
                    });
            }
        });
    spawn_pause_confirm(&mut commands);
}

fn spawn_pause_confirm(commands: &mut Commands) {
    commands
        .spawn((
            PauseConfirmPanel,
            menu_ui::modal_overlay(),
            Visibility::Hidden,
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(18),
                        padding: UiRect::all(px(28)),
                        border: UiRect::all(px(1)),
                        ..default()
                    },
                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                    BackgroundColor(menu_ui::PANEL),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new("Progress since the last bed save will be lost."),
                        text_style(20.0),
                    ));
                    panel
                        .spawn(Node {
                            column_gap: px(14),
                            ..default()
                        })
                        .with_children(|row| {
                            for &choice in ConfirmChoice::VARIANTS {
                                row.spawn((
                                    choice,
                                    Node {
                                        width: px(140),
                                        height: px(46),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        border: UiRect::all(px(1)),
                                        ..default()
                                    },
                                    BorderColor::all(menu_ui::MENU_IDLE_BORDER),
                                    BackgroundColor(menu_ui::BUTTON),
                                ))
                                .observe(confirm_buttons)
                                .with_child((
                                    Text::new(choice.label()),
                                    text_style(18.0),
                                    Pickable::IGNORE,
                                ));
                            }
                        });
                });
        });
}

fn spawn_status_bar(commands: &mut Commands, kind: StatusBarKind, bottom: f32) -> (Entity, Entity) {
    let bar = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                bottom: px(bottom),
                height: px(STATUS_BAR_HEIGHT_PX),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .id();
    let track = commands
        .spawn((
            ChildOf(bar),
            StatusBarTrack,
            Node {
                width: px(STATUS_BAR_TRACK_WIDTH_PX),
                height: px(STATUS_BAR_HEIGHT_PX),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(2)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(BAR_TRACK_COLOR),
            BorderColor::all(BAR_BORDER_COLOR),
            Pickable::IGNORE,
        ))
        .id();
    let fill = commands
        .spawn((
            ChildOf(track),
            Node {
                width: percent(0),
                height: percent(100),
                ..default()
            },
            BackgroundColor(kind.fill_color()),
            Pickable::IGNORE,
        ))
        .id();
    if matches!(kind, StatusBarKind::Stamina) {
        for &threshold in StaminaThreshold::VARIANTS {
            commands.spawn((
                ChildOf(track),
                StaminaThresholdMarker(threshold),
                Node {
                    position_type: PositionType::Absolute,
                    top: px(0),
                    bottom: px(0),
                    width: px(STAMINA_MARKER_WIDTH_PX),
                    margin: UiRect::left(px(-STAMINA_MARKER_WIDTH_PX / 2.0)),
                    left: percent(0),
                    ..default()
                },
                BackgroundColor(STAMINA_MARKER_AFFORDABLE_COLOR),
                Visibility::Inherited,
                Pickable::IGNORE,
            ));
        }
    }
    commands.entity(bar).insert(StatusBar {
        kind,
        track,
        fill,
        opacity: 0.0,
    });
    (bar, fill)
}

fn reset_pause_selection(mut selection: ResMut<PauseSelection>, mut confirm: ResMut<PauseConfirm>) {
    *selection = PauseSelection::default();
    confirm.close();
}

fn close_pause_confirm(mut confirm: ResMut<PauseConfirm>) {
    confirm.close();
}

fn pause_menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    state: Res<State<GameState>>,
    mut settings: ResMut<SettingsMenu>,
    mut picker: ResMut<SavePicker>,
    mut confirm: ResMut<PauseConfirm>,
    mut selection: ResMut<PauseSelection>,
    mut slot: ResMut<SaveSlot>,
    mut next: ResMut<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
) {
    let owner = host_owner(
        HostMenu::Paused,
        *state.get(),
        !matches!(*next, NextState::Unchanged),
        settings.is_open(),
        picker.is_open(),
        confirm.is_open(),
    );
    match owner {
        MenuOwner::PauseConfirm => {
            pause_confirm_input(
                &keys,
                &bindings,
                &mut confirm,
                &mut picker,
                &mut slot,
                &mut next,
                &mut exit,
            );
        }
        MenuOwner::PauseMenu => {
            let direction = menu_ui::menu_direction(&bindings, &keys);
            if direction != 0 {
                selection.0 = next_action(selection.0, direction);
            }
            if bindings.just_pressed(Control::MenuAction, &keys) {
                activate(
                    selection.0,
                    &mut settings,
                    &mut picker,
                    &mut confirm,
                    &mut slot,
                    &mut next,
                );
            }
        }
        _ => {}
    }
}

fn pause_confirm_input(
    keys: &ButtonInput<KeyCode>,
    bindings: &Keybinds,
    confirm: &mut PauseConfirm,
    picker: &mut SavePicker,
    slot: &mut SaveSlot,
    next: &mut NextState<GameState>,
    exit: &mut MessageWriter<AppExit>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        confirm.close();
        return;
    }
    let direction = confirm_direction(bindings, keys);
    if direction != 0 {
        confirm.selection = next_confirm_choice(confirm.selection, direction);
    }
    if bindings.just_pressed(Control::MenuAction, keys) {
        activate_confirm(confirm.selection, confirm, picker, slot, next, exit);
    }
}

fn confirm_direction(bindings: &Keybinds, keys: &ButtonInput<KeyCode>) -> isize {
    let vertical = menu_ui::menu_direction(bindings, keys);
    if vertical != 0 {
        return vertical;
    }
    if bindings.just_pressed(Control::MenuLeft, keys) {
        -1
    } else if bindings.just_pressed(Control::MenuRight, keys) {
        1
    } else {
        0
    }
}

fn next_confirm_choice(current: ConfirmChoice, direction: isize) -> ConfirmChoice {
    let index = ConfirmChoice::VARIANTS
        .iter()
        .position(|&choice| choice == current)
        .expect("confirm choice is listed");
    let index = isize::try_from(index).expect("confirm choice count fits in isize");
    let len =
        isize::try_from(ConfirmChoice::VARIANTS.len()).expect("confirm choice count fits in isize");
    let index = (index + direction).rem_euclid(len);
    ConfirmChoice::VARIANTS[usize::try_from(index).expect("remainder is non-negative")]
}

fn next_action(current: Action, direction: isize) -> Action {
    let index = Action::VARIANTS
        .iter()
        .position(|&action| action == current)
        .expect("pause action is listed");
    let index = isize::try_from(index).expect("pause action count fits in isize");
    let len = isize::try_from(Action::VARIANTS.len()).expect("pause action count fits in isize");
    let index = (index + direction).rem_euclid(len);
    Action::VARIANTS[usize::try_from(index).expect("remainder is non-negative")]
}

pub(crate) fn pause(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    dialogue: Res<Dialogue>,
    settings: Option<Res<SettingsMenu>>,
    picker: Option<Res<SavePicker>>,
    confirm: Option<Res<PauseConfirm>>,
    mut player_menu: PlayerMenuAdapter,
) {
    let transition_pending = !matches!(*next, NextState::Unchanged);
    let settings_open = settings.as_deref().is_some_and(SettingsMenu::is_open);
    let picker_open = picker.as_deref().is_some_and(SavePicker::is_open);
    let confirm_open = confirm.as_deref().is_some_and(PauseConfirm::is_open);
    if *state.get() == GameState::Paused {
        let owner = host_owner(
            HostMenu::Paused,
            *state.get(),
            transition_pending,
            settings_open,
            picker_open,
            confirm_open,
        );
        if owner == MenuOwner::PauseMenu && keys.just_pressed(KeyCode::Escape) {
            next.set(GameState::Playing);
        }
        return;
    }
    if transition_pending || settings_open || picker_open || confirm_open {
        return;
    }
    if *state.get() == GameState::Playing {
        let owner = playing_owner(dialogue.is_open(), player_menu.owner());
        match owner {
            MenuOwner::Dialogue
            | MenuOwner::Blocked
            | MenuOwner::Title
            | MenuOwner::NameEntry
            | MenuOwner::Creation
            | MenuOwner::Profession
            | MenuOwner::PauseMenu
            | MenuOwner::PauseConfirm
            | MenuOwner::SavePicker
            | MenuOwner::Settings => return,
            MenuOwner::PlayerOverlay(_) => {
                if keys.just_pressed(KeyCode::Escape) {
                    player_menu.back(owner);
                }
                return;
            }
            MenuOwner::PlayerPage(_) | MenuOwner::World => (),
        }

        let shortcuts = MenuShortcuts::read(&keys, &bindings);
        if !shortcuts.escape() && shortcuts.tab() && player_menu.cycle_tab(&keys) {
            return;
        }
        let page_is_open = matches!(owner, MenuOwner::PlayerPage(_));
        if (shortcuts.any_pressed() && player_menu.shortcuts(shortcuts)) || page_is_open {
            return;
        }
        if shortcuts.escape() {
            next.set(GameState::Paused);
        }
    } else if closes_interaction(*state.get(), MenuShortcuts::read(&keys, &bindings)) {
        next.set(GameState::Playing);
    }
}
fn buttons(
    click: On<PointerClick>,
    query: Query<&Action>,
    state: Res<State<GameState>>,
    mut settings: ResMut<SettingsMenu>,
    mut picker: ResMut<SavePicker>,
    mut confirm: ResMut<PauseConfirm>,
    mut slot: ResMut<SaveSlot>,
    mut next: ResMut<NextState<GameState>>,
) {
    let owner = host_owner(
        HostMenu::Paused,
        *state.get(),
        !matches!(*next, NextState::Unchanged),
        settings.is_open(),
        picker.is_open(),
        confirm.is_open(),
    );
    if owner != MenuOwner::PauseMenu || click.button != PointerButton::Primary {
        return;
    }
    if let Ok(action) = query.get(click.entity) {
        activate(
            *action,
            &mut settings,
            &mut picker,
            &mut confirm,
            &mut slot,
            &mut next,
        );
    }
}

fn confirm_buttons(
    click: On<PointerClick>,
    query: Query<&ConfirmChoice>,
    state: Res<State<GameState>>,
    settings: Res<SettingsMenu>,
    mut picker: ResMut<SavePicker>,
    mut confirm: ResMut<PauseConfirm>,
    slot: Res<SaveSlot>,
    mut next: ResMut<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
) {
    let owner = host_owner(
        HostMenu::Paused,
        *state.get(),
        !matches!(*next, NextState::Unchanged),
        settings.is_open(),
        picker.is_open(),
        confirm.is_open(),
    );
    if owner != MenuOwner::PauseConfirm || click.button != PointerButton::Primary {
        return;
    }
    if let Ok(choice) = query.get(click.entity) {
        activate_confirm(
            *choice,
            &mut confirm,
            &mut picker,
            &slot,
            &mut next,
            &mut exit,
        );
    }
}

fn activate(
    action: Action,
    settings: &mut SettingsMenu,
    _picker: &mut SavePicker,
    confirm: &mut PauseConfirm,
    slot: &mut SaveSlot,
    next: &mut NextState<GameState>,
) {
    match action {
        Action::Resume => next.set(GameState::Playing),
        Action::Load => {
            // Refresh before the availability gate so saves created during
            // this run are visible through either input path.
            slot.refresh();
            if slot.available() {
                confirm.open(Action::Load);
            }
        }
        Action::Settings => settings.open(),
        Action::QuitToTitle | Action::Quit => confirm.open(action),
    }
}

fn activate_confirm(
    choice: ConfirmChoice,
    confirm: &mut PauseConfirm,
    picker: &mut SavePicker,
    slot: &SaveSlot,
    next: &mut NextState<GameState>,
    exit: &mut MessageWriter<AppExit>,
) {
    let pending = confirm.pending;
    confirm.close();
    if choice != ConfirmChoice::Confirm {
        return;
    }
    match pending {
        Some(Action::Load) => {
            // Choosing Load already refreshed the list before this prompt.
            if slot.available() {
                picker.open();
            }
        }
        Some(Action::QuitToTitle) => next.set(GameState::Title),
        Some(Action::Quit) => {
            exit.write(AppExit::Success);
        }
        Some(Action::Resume | Action::Settings) | None => {}
    }
}

fn select_hovered_pause_button(
    mut pointer: crate::menu_ui::MenuPointer,
    mut selection: ResMut<PauseSelection>,
    confirm: Option<Res<PauseConfirm>>,
    state: Res<State<GameState>>,
    next: Option<Res<NextState<GameState>>>,
    settings: Option<Res<SettingsMenu>>,
    picker: Option<Res<SavePicker>>,
    buttons: Query<&Action>,
) {
    let target = pointer.target(|entity| buttons.get(entity).ok());
    let owner = host_owner(
        HostMenu::Paused,
        *state.get(),
        next.as_deref()
            .is_some_and(|next| !matches!(next, NextState::Unchanged)),
        settings.as_deref().is_some_and(SettingsMenu::is_open),
        picker.as_deref().is_some_and(SavePicker::is_open),
        confirm.as_deref().is_some_and(PauseConfirm::is_open),
    );
    if owner != MenuOwner::PauseMenu {
        return;
    }
    if let Some(&button) = target {
        selection.0 = button;
    }
}

fn style_pause_buttons(
    selection: Res<PauseSelection>,
    mut buttons: Query<(&Action, &mut BorderColor)>,
) {
    for (action, mut border) in &mut buttons {
        border.set_if_neq(BorderColor::all(if *action == selection.0 {
            menu_ui::MENU_SELECTED_BORDER
        } else {
            menu_ui::MENU_IDLE_BORDER
        }));
    }
}

fn select_hovered_confirm_button(
    mut pointer: crate::menu_ui::MenuPointer,
    mut confirm: ResMut<PauseConfirm>,
    state: Res<State<GameState>>,
    next: Option<Res<NextState<GameState>>>,
    settings: Option<Res<SettingsMenu>>,
    picker: Option<Res<SavePicker>>,
    buttons: Query<&ConfirmChoice>,
) {
    let target = pointer.target(|entity| buttons.get(entity).ok());
    let owner = host_owner(
        HostMenu::Paused,
        *state.get(),
        next.as_deref()
            .is_some_and(|next| !matches!(next, NextState::Unchanged)),
        settings.as_deref().is_some_and(SettingsMenu::is_open),
        picker.as_deref().is_some_and(SavePicker::is_open),
        confirm.is_open(),
    );
    if owner != MenuOwner::PauseConfirm {
        return;
    }
    if let Some(&button) = target {
        confirm.selection = button;
    }
}

fn style_confirm_buttons(
    confirm: Res<PauseConfirm>,
    mut buttons: Query<(&ConfirmChoice, &mut BorderColor)>,
) {
    for (choice, mut border) in &mut buttons {
        border.set_if_neq(BorderColor::all(if *choice == confirm.selection {
            menu_ui::MENU_SELECTED_BORDER
        } else {
            menu_ui::MENU_IDLE_BORDER
        }));
    }
}
fn refresh_hud(
    state: Res<State<GameState>>,
    layout: Res<WorldLayout>,
    areas: Option<Res<plutonian_game::content::Areas>>,
    locations: Option<Res<Locations>>,
    player: Query<(&Player, &Transform)>,
    mut hud: Query<&mut Text, With<RegionText>>,
    mut region_cache: Local<RegionCache>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    if locations.as_ref().is_some_and(Res::is_changed) {
        region_cache.invalidate();
    }
    let player = player.single().ok();
    let area = player.map_or_else(AreaId::default, |(player, _)| player.area);
    let fallback = |area: AreaId| match areas.as_deref() {
        Some(areas) => areas.hud_label(area).to_owned(),
        None => area.key().to_uppercase(),
    };
    let label = match (state.get(), *layout) {
        (GameState::Boot | GameState::Title | GameState::Loading | GameState::GameOver, _) => {
            String::new()
        }
        (_, WorldLayout::SmokeArena) if area == AreaId::default() => "SMOKE ARENA".to_owned(),
        (_, WorldLayout::SmokeArena) => fallback(area),
        (_, WorldLayout::Campaign) => match (player, locations.as_deref(), areas.as_deref()) {
            (Some((_, pose)), Some(locations), Some(areas)) => region_cache
                .hud_label(areas, locations, area, pose.translation)
                .to_owned(),
            (Some((_, pose)), Some(locations), None) => locations
                .region_at(area, pose.translation.to_array())
                .map_or_else(|| fallback(area), |region| region.label.clone()),
            _ => fallback(area),
        },
    };
    if text.as_str() != label {
        **text = label;
    }
}

/// Express a horizontal vector in the same east/north axes as the HUD compass.
pub(super) fn compass_plane(vector: Vec3) -> Vec2 {
    let north = orbit_forward(0.0);
    let east = north.cross(Vec3::Y);
    Vec2::new(vector.dot(east), vector.dot(north))
}

fn stamina_threshold_percent(cost: f32, maximum: f64) -> Option<f32> {
    if cost <= 0.0 || maximum <= 0.0 {
        return None;
    }
    let percentage = (f64::from(cost) / maximum * 100.0).clamp(0.0, 100.0);
    Some(
        percentage
            .checked_as::<f32>()
            .expect("stamina threshold percentage fits in f32"),
    )
}

fn stamina_marker_color(kind: StaminaThreshold, affordable: bool, opacity: f32) -> Color {
    let base = if affordable {
        STAMINA_MARKER_AFFORDABLE_COLOR
    } else {
        match kind {
            StaminaThreshold::Jump => STAMINA_MARKER_JUMP_LOW_COLOR,
            StaminaThreshold::Dodge => STAMINA_MARKER_DODGE_LOW_COLOR,
        }
    };
    base.with_alpha(base.alpha() * opacity)
}

fn refresh_stamina_markers(
    stamina: &Stamina,
    costs: &MovementCosts,
    opacity: f32,
    markers: &mut Query<
        (
            &StaminaThresholdMarker,
            &mut Node,
            &mut BackgroundColor,
            &mut Visibility,
        ),
        (Without<StatusBarTrack>, Without<StatusBar>),
    >,
) {
    let maximum = stamina.maximum();
    for (marker, mut node, mut color, mut visibility) in markers {
        let cost = match marker.0 {
            StaminaThreshold::Jump => costs.jump,
            StaminaThreshold::Dodge => costs.dodge,
        };
        let Some(pct) = stamina_threshold_percent(cost, maximum) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        let left = percent(pct);
        if node.left != left {
            node.left = left;
        }
        let affordable = stamina.can_spend(cost);
        color.set_if_neq(BackgroundColor(stamina_marker_color(
            marker.0, affordable, opacity,
        )));
    }
}

pub(super) fn refresh_status_bars(
    state: Res<State<GameState>>,
    time: Res<Time>,
    player: Query<(&Health, &Stamina, &MovementCosts, Option<&Uumma>), With<Player>>,
    mut bars: Query<(&mut StatusBar, &mut Visibility)>,
    mut track: Query<(&mut BackgroundColor, &mut BorderColor), With<StatusBarTrack>>,
    mut fill: Query<
        (&mut Node, &mut BackgroundColor),
        (Without<StatusBarTrack>, Without<StaminaThresholdMarker>),
    >,
    mut markers: Query<
        (
            &StaminaThresholdMarker,
            &mut Node,
            &mut BackgroundColor,
            &mut Visibility,
        ),
        (Without<StatusBarTrack>, Without<StatusBar>),
    >,
) {
    let player = player.single().ok();
    let show_bars = matches!(
        state.get(),
        GameState::Playing
            | GameState::Transferring
            | GameState::Paused
            | GameState::Looting
            | GameState::Storage
            | GameState::Trading
            | GameState::Crafting
    );
    for (mut bar, mut visibility) in &mut bars {
        let amount = player.and_then(|(health, stamina, _, uumma)| match bar.kind {
            StatusBarKind::Health => (health.maximum() > 0.0).then(|| 100.0 * health.fraction()),
            StatusBarKind::Stamina => Some(100.0 * stamina.fraction()),
            StatusBarKind::Uumma => uumma
                .filter(|pool| pool.maximum() > 0.0)
                .map(|pool| 100.0 * pool.fraction()),
        });
        let Some(amount) = amount.filter(|_| show_bars) else {
            bar.opacity = 0.0;
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if amount < 100.0 {
            bar.opacity = 1.0;
        } else if *state.get() == GameState::Playing && bar.opacity > 0.0 {
            bar.opacity = (bar.opacity - time.delta_secs() / BAR_FADE_SECONDS).max(0.0);
        }
        if bar.opacity == 0.0 {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        if let (Ok((mut track_color, mut border)), Ok((mut fill, mut fill_color))) =
            (track.get_mut(bar.track), fill.get_mut(bar.fill))
        {
            visibility.set_if_neq(Visibility::Inherited);
            // Status percentages stay within 0..=100, so they always fit in f32.
            let width = percent(
                amount
                    .checked_as::<f32>()
                    .expect("status bar percentages fit in f32"),
            );
            if fill.width != width {
                fill.width = width;
            }
            track_color.set_if_neq(BackgroundColor(BAR_TRACK_COLOR.with_alpha(bar.opacity)));
            border.set_if_neq(BorderColor::all(BAR_BORDER_COLOR.with_alpha(bar.opacity)));
            fill_color.set_if_neq(BackgroundColor(
                bar.kind.fill_color().with_alpha(bar.opacity),
            ));
            if matches!(bar.kind, StatusBarKind::Stamina)
                && let Some((_, stamina, costs, _)) = player
            {
                refresh_stamina_markers(stamina, costs, bar.opacity, &mut markers);
            }
        }
    }
}

fn refresh_experience_notice(
    state: Res<State<GameState>>,
    notice: Res<ExperienceNotice>,
    mut label: Single<(&mut Text, &mut Visibility), With<ExperienceText>>,
) {
    let (text, visibility) = &mut *label;
    if *state.get() == GameState::Playing
        && let Some(value) = &notice.text
    {
        if text.0 != *value {
            text.0.clone_from(value);
        }
        visibility.set_if_neq(Visibility::Inherited);
    } else {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

fn refresh_prompt(
    items: Option<Res<Items>>,
    state: Res<State<GameState>>,
    status: Res<LoadStatus>,
    quest: Res<QuestJournal>,
    dungeon: Res<DungeonProgress>,
    dialogue: Res<Dialogue>,
    nearby: Res<Nearby>,
    catalog: Res<DialogueCatalog>,
    (speakers, inspects, readables, portals): (
        Query<&Speaker>,
        Query<&SkillInspect>,
        Query<&ReadableNotice>,
        Query<&plutonian_game::dungeon::PortalMouth>,
    ),
    inventory: Query<(&Player, &plutonian_game::inventory::Inventory), With<Player>>,
    bindings: Res<Keybinds>,
    log: Res<PlayerMenu>,
    notice: Res<SaveNotice>,
    mut prompts: Query<&mut Text, With<StatusText>>,
    mut seen_journal: Local<Option<u64>>,
    mut seen_cellar_key: Local<bool>,
) {
    let journal_changed = *seen_journal != Some(quest.revision());
    let has_cellar_key = inventory
        .single()
        .is_ok_and(|(_, bag)| bag.count(plutonian_game::content::ItemKind::CellarKey) > 0);
    let key_changed = *seen_cellar_key != has_cellar_key;
    if !(state.is_changed()
        || status.is_changed()
        || journal_changed
        || log.is_changed()
        || dungeon.is_changed()
        || dialogue.is_changed()
        || nearby.is_changed()
        || notice.is_changed()
        || key_changed
        || bindings.is_changed())
    {
        return;
    }
    let Ok(mut text) = prompts.single_mut() else {
        return;
    };
    **text = match state.get() {
        GameState::Boot => "Loading gameplay catalogs...".into(),
        GameState::Failed => format!(
            "{}\nCheck the game files and restart the game.",
            status.error.as_deref().unwrap_or("Asset loading failed")
        ),
        GameState::Playing if !dialogue.is_open() && !log.is_open() => {
            if let Some(notice) = notice.text {
                **text = notice.into();
                *seen_journal = Some(quest.revision());
                *seen_cellar_key = has_cellar_key;
                return;
            }
            let key = bindings
                .get(Control::Interact)
                .map_or_else(|| "None".into(), |binding| binding.label());
            nearby.0.map_or(String::new(), |(entity, target)| {
                let action: String = match target {
                    InteractionTarget::Talk => {
                        let Some(profile) = speakers
                            .get(entity)
                            .ok()
                            .and_then(|speaker| catalog.profile(speaker.profile))
                        else {
                            return String::new();
                        };
                        format!("Speak to {}", profile.name)
                    }
                    InteractionTarget::Quest(Target::Core) => "Recover power core".into(),
                    InteractionTarget::Quest(Target::BeaconSocket) => {
                        "Install the beacon core".into()
                    }
                    InteractionTarget::Pickup(pickup) => {
                        format!(
                            "Pick up {} x{}",
                            items.as_ref().map_or_else(
                                || pickup.item.as_str(),
                                |items| items[pickup.item].name()
                            ),
                            pickup.quantity
                        )
                    }
                    InteractionTarget::Corpse => "Loot corpse".into(),
                    InteractionTarget::Chest(chest) => format!("Open {}", chest.name()),
                    InteractionTarget::WeaponRack => "Open Weapon rack".into(),
                    InteractionTarget::Craft(station) => format!("Use {}", station.name()),
                    InteractionTarget::Bed => "Sleep".into(),
                    InteractionTarget::PetVellik => "Pet Vellik".into(),
                    InteractionTarget::Waystone(WaystoneState::Spent) => {
                        "Pull the spent cell".into()
                    }
                    InteractionTarget::Waystone(_) => "Insert a battery".into(),
                    InteractionTarget::Inspect => inspects
                        .get(entity)
                        .map_or_else(|_| "Inspect site".into(), |site| site.label.into()),
                    InteractionTarget::Read => readables
                        .get(entity)
                        .map_or_else(|_| "Read".into(), |item| item.label.clone()),
                    InteractionTarget::Dungeon(target) => match target {
                        DungeonTarget::Switch if dungeon.gate_open() => {
                            "Check maintenance switch".into()
                        }
                        DungeonTarget::Switch => "Operate maintenance switch".into(),
                        DungeonTarget::SurveyLog => "Read the survey log".into(),
                    },
                    InteractionTarget::Portal(_key) => portals
                        .get(entity)
                        .map_or("Take the passage", |mouth| {
                            inventory
                                .single()
                                .ok()
                                .and_then(|(_, bag)| mouth.blocking_gate(&quest, bag))
                                .map_or(mouth.label.as_str(), |gate| gate.blocked_label.as_str())
                        })
                        .into(),
                };
                format!("[{key}] {action}")
            })
        }
        _ => String::new(),
    };
    *seen_journal = Some(quest.revision());
    *seen_cellar_key = has_cellar_key;
}

fn refresh_pause(
    state: Res<State<GameState>>,
    picker: Option<Res<SavePicker>>,
    mut panel: Query<&mut Visibility, With<PausePanel>>,
) {
    if (state.is_changed() || picker.as_ref().is_some_and(|picker| picker.is_changed()))
        && let Ok(mut visibility) = panel.single_mut()
    {
        *visibility = if *state.get() == GameState::Paused
            && picker.as_ref().is_none_or(|picker| !picker.is_open())
        {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

fn refresh_pause_confirm(
    state: Res<State<GameState>>,
    confirm: Res<PauseConfirm>,
    mut panel: Query<&mut Visibility, With<PauseConfirmPanel>>,
) {
    if (state.is_changed() || confirm.is_changed())
        && let Ok(mut visibility) = panel.single_mut()
    {
        *visibility = if *state.get() == GameState::Paused && confirm.is_open() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use plutonian_game::combat::{CombatPlugin, Hit};
    use plutonian_game::player_menu::MenuTab;
    use std::time::Duration;

    /// Owns a unique temporary save directory for one pause-menu test.
    ///
    /// `SaveSlot` discovers saves by listing this directory, so the tests
    /// must use a real on-disk directory to exercise the refresh path
    /// instead of hand-filling entries. Keep the guard alive for the whole
    /// test; dropping it removes the directory.
    struct SaveDirGuard(std::path::PathBuf);

    impl SaveDirGuard {
        /// Create a fresh, uniquely named empty save directory.
        ///
        /// The label only namespaces the path; uniqueness comes from the
        /// process id, current time, and a per-process counter so parallel
        /// tests never share a directory.
        fn new(label: &str) -> Self {
            static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let count = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "plutonian-ui-{label}-{}-{nanos}-{count}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).expect("create test save directory");
            Self(dir)
        }

        /// Build a valid current-format save in the directory.
        ///
        /// The save is validated from the committed inspector JSON
        /// fixture, so `SaveSlot::refresh` reads a real player name and
        /// the test exercises the same disk-to-picker path as a bed save
        /// created during the run, with no second hand-maintained binary.
        /// Call it before `SaveSlot::open` to model a save that exists at
        /// launch, or afterwards to model a save created after the title
        /// snapshot.
        fn write_fixture_save(&self, name: &str) {
            let input = self.0.join("inspector.fixture.json");
            let output = self.0.join(name);
            std::fs::write(
                &input,
                include_str!("../../../tests/fixtures/inspector.json"),
            )
            .expect("write inspector JSON fixture");
            plutonian_game::save::create_from_json(&input, &output)
                .expect("create inspector save from JSON");
            std::fs::remove_file(&input).expect("remove staging inspector JSON");
        }
    }

    impl Drop for SaveDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn pause_load_button_opens_picker_for_save_created_during_run() {
        let dir = SaveDirGuard::new("pause-regression");
        let mut app = pause_click_app(&dir);
        assert!(
            !app.world().resource::<SaveSlot>().available(),
            "launch starts with no saves"
        );
        dir.write_fixture_save("bed-save.save");
        assert!(
            app.world().resource::<SaveSlot>().entries.is_empty(),
            "the title snapshot stays stale until the pause Load click refreshes"
        );
        let button = app.world_mut().spawn(Action::Load).id();
        let confirm = app.world_mut().spawn(ConfirmChoice::Confirm).id();

        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(button));
        assert!(app.world().resource::<PauseConfirm>().is_open());
        assert!(!app.world().resource::<SavePicker>().is_open());

        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(confirm));

        assert!(app.world().resource::<SavePicker>().is_open());
        let entries = &app.world().resource::<SaveSlot>().entries;
        assert_eq!(entries.len(), 1, "the bed save must be listed");
        assert_eq!(
            entries[0].path,
            dir.0.join("bed-save.save"),
            "the picker must list the save created during the run"
        );
        assert!(
            entries[0].name.is_some(),
            "the fixture save must be readable through refresh"
        );
    }

    #[test]
    fn pause_load_with_no_saves_shows_no_confirmation_prompt() {
        let dir = SaveDirGuard::new("pause-load-empty");
        let mut app = pause_input_app(&dir);
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Load;

        press_pause_key(&mut app, KeyCode::Enter);
        app.update();

        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert!(!app.world().resource::<SavePicker>().is_open());
    }

    #[test]
    fn pause_selection_resets_to_resume_on_entering_paused() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PauseSelection>()
            .init_resource::<PauseConfirm>()
            .add_systems(OnEnter(GameState::Paused), reset_pause_selection);
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Quit;
        app.world_mut()
            .resource_mut::<PauseConfirm>()
            .open(Action::Quit);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);

        app.update();

        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Resume);
        assert!(!app.world().resource::<PauseConfirm>().is_open());
    }

    #[test]
    fn pause_menu_navigation_uses_bindings_and_wraps_in_both_directions() {
        let dir = SaveDirGuard::new("pause-navigation");
        let mut app = pause_input_app(&dir);

        press_pause_key(&mut app, KeyCode::KeyS);
        app.update();
        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Load);

        press_pause_key(&mut app, KeyCode::KeyW);
        app.update();
        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Resume);

        press_pause_key(&mut app, KeyCode::KeyW);
        app.update();
        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Quit);

        press_pause_key(&mut app, KeyCode::KeyS);
        app.update();
        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Resume);
    }

    #[test]
    fn menu_action_activates_the_selected_pause_action_and_numpad_enter_is_inert_by_default() {
        use plutonian_game::controls::{Binding, KeybindSlot};

        let dir = SaveDirGuard::new("pause-keyboard-load");
        let mut app = pause_input_app(&dir);
        dir.write_fixture_save("keyboard-save.save");
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Load;

        // NumpadEnter is not bound to Menu Action by default.
        press_pause_key(&mut app, KeyCode::NumpadEnter);
        app.update();
        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert!(!app.world().resource::<SavePicker>().is_open());

        // The Menu Action primary activates the selected action.
        press_pause_key(&mut app, KeyCode::KeyE);
        app.update();
        assert!(app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Cancel
        );
        assert!(!app.world().resource::<SavePicker>().is_open());

        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<PauseConfirm>().is_open());

        // Once bound as the Menu Action secondary, NumpadEnter activates.
        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::MenuAction,
                KeybindSlot::Secondary,
                Binding::Key(KeyCode::NumpadEnter),
            )
            .expect("NumpadEnter is bindable");
        press_pause_key(&mut app, KeyCode::NumpadEnter);
        app.update();
        assert!(app.world().resource::<PauseConfirm>().is_open());

        press_pause_key(&mut app, KeyCode::KeyA);
        app.update();
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Confirm
        );

        press_pause_key(&mut app, KeyCode::NumpadEnter);
        app.update();

        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert!(app.world().resource::<SavePicker>().is_open());
        assert_eq!(app.world().resource::<SaveSlot>().entries.len(), 1);
    }

    #[test]
    fn enter_on_quit_to_start_opens_prompt_and_confirm_returns_to_title_screen() {
        let dir = SaveDirGuard::new("pause-quit-to-start");
        let mut app = pause_input_app(&dir);
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::QuitToTitle;

        press_pause_key(&mut app, KeyCode::Enter);
        app.update();

        assert!(app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );

        press_pause_key(&mut app, KeyCode::KeyW);
        app.update();
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Confirm
        );

        press_pause_key(&mut app, KeyCode::Enter);
        app.update();

        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        assert!(!app.world().resource::<PauseConfirm>().is_open());
    }

    #[test]
    fn quit_to_desktop_prompts_and_confirm_writes_app_exit() {
        let dir = SaveDirGuard::new("pause-quit-to-desktop");
        let mut app = pause_input_app(&dir);
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Quit;

        press_pause_key(&mut app, KeyCode::Enter);
        app.update();

        assert!(app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(
            app.world().resource::<PauseConfirm>().pending,
            Some(Action::Quit)
        );
        assert_eq!(
            app.world().resource::<Messages<AppExit>>().len(),
            0,
            "AppExit must not be written before confirmation"
        );

        press_pause_key(&mut app, KeyCode::KeyD);
        app.update();
        press_pause_key(&mut app, KeyCode::Enter);
        app.update();

        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 1);
    }

    #[test]
    fn cancel_and_escape_close_prompt_with_no_side_effects() {
        let dir = SaveDirGuard::new("pause-confirm-cancel-escape");
        let mut app = pause_input_app(&dir);
        dir.write_fixture_save("existing.save");
        app.init_resource::<Dialogue>();
        app.add_systems(
            PreUpdate,
            pause
                .in_set(PauseInputSystems)
                .after(bevy::input::InputSystems)
                .before(pause_menu_input),
        );

        // Cancel via Enter (initial selection is Cancel) on Quit.
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Quit;
        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Cancel
        );

        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);

        // Escape cancels QuitToTitle and stays in GameState::Paused.
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::QuitToTitle;
        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<PauseConfirm>().is_open());

        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );
        assert!(!app.world().resource::<SavePicker>().is_open());

        // Clicking Cancel on Load closes the prompt without opening the picker.
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Load;
        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<PauseConfirm>().is_open());

        let cancel = app.world_mut().spawn(ConfirmChoice::Cancel).id();
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(cancel));
        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert!(!app.world().resource::<SavePicker>().is_open());

        // Covered or pending pause buttons reject stale clicks.
        let quit_button = app.world_mut().spawn(Action::Quit).id();
        let confirm_button = app.world_mut().spawn(ConfirmChoice::Confirm).id();
        app.add_observer(buttons);
        for (settings_open, picker_open, pending) in [
            (true, false, false),
            (false, true, false),
            (true, true, false),
            (false, false, true),
        ] {
            if settings_open {
                app.world_mut().resource_mut::<SettingsMenu>().open();
            } else {
                app.world_mut().resource_mut::<SettingsMenu>().close();
            }
            let mut picker = app.world_mut().resource_mut::<SavePicker>();
            if picker_open {
                picker.open();
            } else {
                *picker = SavePicker::default();
            }
            if pending {
                app.world_mut()
                    .resource_mut::<NextState<GameState>>()
                    .set(GameState::Playing);
            }
            app.world_mut()
                .trigger(plutonian_game::interaction::pointer_click(quit_button));
            assert!(!app.world().resource::<PauseConfirm>().is_open());
            app.world_mut()
                .resource_mut::<PauseConfirm>()
                .open(Action::Quit);
            app.world_mut()
                .trigger(plutonian_game::interaction::pointer_click(confirm_button));
            assert!(app.world().resource::<PauseConfirm>().is_open());
            assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
            app.world_mut().resource_mut::<PauseConfirm>().close();
            if pending {
                *app.world_mut().resource_mut::<NextState<GameState>>() = NextState::Unchanged;
            }
        }
        app.world_mut().resource_mut::<SettingsMenu>().close();
        *app.world_mut().resource_mut::<SavePicker>() = SavePicker::default();
    }

    #[test]
    fn pause_load_opens_picker_without_loading_and_settings_guard_holds() {
        let dir = SaveDirGuard::new("pause-real-schedules");
        dir.write_fixture_save("existing.save");
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            crate::settings::SettingsPlugin::load(true, None, false, None),
            crate::title::picker::SavePickerPlugin,
        ))
        .insert_state(GameState::Paused)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Dialogue>()
        .init_resource::<PauseSelection>()
        .init_resource::<PauseConfirm>()
        .init_resource::<plutonian_game::save::RunSave>()
        .insert_resource(SaveSlot::open(Some(dir.0.clone())))
        .add_message::<AppExit>()
        .add_systems(
            PreUpdate,
            pause
                .in_set(PauseInputSystems)
                .after(bevy::input::InputSystems)
                .run_if(plutonian_game::world::transfer::input_unlocked),
        )
        .add_systems(
            PreUpdate,
            pause_menu_input
                .in_set(PauseInputSystems)
                .after(bevy::input::InputSystems)
                .after(pause),
        );
        app.update();

        // Choose Load with a save present, enter confirmation, and accept it.
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Load;
        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<PauseConfirm>().is_open());
        assert!(!app.world().resource::<SavePicker>().is_open());

        press_pause_key(&mut app, KeyCode::KeyA);
        app.update();
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Confirm
        );

        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert!(app.world().resource::<SavePicker>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused,
            "accepting Load confirmation must not load the first save on the same action"
        );
        assert!(matches!(
            *app.world().resource::<NextState<GameState>>(),
            NextState::Unchanged
        ));

        // Escape dismisses only the picker; a later Escape resumes.
        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<SavePicker>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );

        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Playing
        );

        // Return to Paused and open Settings via Enter: opening input must not
        // activate the first row.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        app.world_mut().resource_mut::<PauseSelection>().0 = Action::Settings;
        press_pause_key(&mut app, KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<SettingsMenu>().is_open());
        assert!(app.world().resource::<SettingsMenu>().is_on_categories());
        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<SettingsMenu>().is_open());
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Paused
        );
    }

    #[test]
    fn resume_and_settings_are_never_gated_by_confirmation() {
        let dir = SaveDirGuard::new("pause-ungated-actions");
        let mut app = pause_click_app(&dir);
        let settings = app.world_mut().spawn(Action::Settings).id();
        let resume = app.world_mut().spawn(Action::Resume).id();

        let _ = resume;
        app.world_mut()
            .trigger(plutonian_game::interaction::pointer_click(settings));
        assert!(!app.world().resource::<PauseConfirm>().is_open());
        assert!(app.world().resource::<SettingsMenu>().is_open());

        let mut resume_app = pause_click_app(&dir);
        let resume = resume_app.world_mut().spawn(Action::Resume).id();
        resume_app
            .world_mut()
            .trigger(plutonian_game::interaction::pointer_click(resume));
        assert!(!resume_app.world().resource::<PauseConfirm>().is_open());
        assert!(matches!(
            *resume_app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Playing)
        ));
    }

    #[test]
    fn confirm_hover_selects_and_suspends_pause_menu_hover() {
        let dir = SaveDirGuard::new("pause-confirm-hover");
        let mut app = pause_input_app(&dir);
        app.world_mut()
            .resource_mut::<PauseConfirm>()
            .open(Action::Quit);
        let pause_quit = app
            .world_mut()
            .spawn((
                Action::Quit,
                bevy::picking::hover::PickingInteraction::Hovered,
                BorderColor::default(),
            ))
            .id();
        let confirm_button = app
            .world_mut()
            .spawn((
                ConfirmChoice::Confirm,
                bevy::picking::hover::PickingInteraction::Hovered,
                BorderColor::default(),
            ))
            .id();
        app.world_mut()
            .spawn((ConfirmChoice::Cancel, BorderColor::default()));
        app.update();
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Cancel
        );
        menu_ui::move_pointer(&mut app, pause_quit);
        menu_ui::move_pointer(&mut app, confirm_button);

        app.update();

        // Pause menu hover is suspended while the confirmation modal is open.
        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Resume);

        // Hovering Confirm selects it, then keyboard navigation takes over.
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Confirm
        );

        press_pause_key(&mut app, KeyCode::KeyD);
        app.update();
        assert_eq!(
            app.world().resource::<PauseConfirm>().selection,
            ConfirmChoice::Cancel
        );

        // Covered or pending pause/confirm hover drains movement without changing selection.
        for (settings_open, picker_open, pending) in [
            (true, false, false),
            (false, true, false),
            (true, true, false),
            (false, false, true),
        ] {
            if settings_open {
                app.world_mut().resource_mut::<SettingsMenu>().open();
            } else {
                app.world_mut().resource_mut::<SettingsMenu>().close();
            }
            let mut picker = app.world_mut().resource_mut::<SavePicker>();
            if picker_open {
                picker.open();
            } else {
                *picker = SavePicker::default();
            }
            if pending {
                app.world_mut()
                    .resource_mut::<NextState<GameState>>()
                    .set(GameState::Playing);
            }
            menu_ui::move_pointer(&mut app, pause_quit);
            menu_ui::move_pointer(&mut app, confirm_button);
            app.update();
            assert_eq!(app.world().resource::<PauseSelection>().0, Action::Resume);
            assert_eq!(
                app.world().resource::<PauseConfirm>().selection,
                ConfirmChoice::Cancel
            );
            if pending {
                *app.world_mut().resource_mut::<NextState<GameState>>() = NextState::Unchanged;
            }
        }
    }

    #[test]
    fn hovering_selects_one_option_and_keyboard_navigation_takes_over() {
        let dir = SaveDirGuard::new("pause-hover-selection");
        let mut app = pause_input_app(&dir);
        app.world_mut()
            .spawn((Action::Resume, BorderColor::default()));
        let load = app
            .world_mut()
            .spawn((
                Action::Load,
                bevy::picking::hover::PickingInteraction::Hovered,
                BorderColor::default(),
            ))
            .id();
        menu_ui::move_pointer(&mut app, load);
        app.world_mut()
            .spawn((Action::Settings, BorderColor::default()));

        app.update();

        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Load);

        press_pause_key(&mut app, KeyCode::KeyS);
        app.update();

        assert_eq!(app.world().resource::<PauseSelection>().0, Action::Settings);
    }

    fn pause_click_app(dir: &SaveDirGuard) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<SettingsMenu>()
            .init_resource::<SavePicker>()
            .init_resource::<PauseConfirm>()
            .insert_resource(SaveSlot::open(Some(dir.0.clone())))
            .add_message::<AppExit>()
            .add_observer(buttons)
            .add_observer(confirm_buttons);
        app
    }

    fn pause_input_app(dir: &SaveDirGuard) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Paused)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<SettingsMenu>()
            .init_resource::<SavePicker>()
            .init_resource::<PauseSelection>()
            .init_resource::<PauseConfirm>()
            .insert_resource(SaveSlot::open(Some(dir.0.clone())))
            .add_message::<AppExit>()
            .add_observer(confirm_buttons)
            .add_systems(PreUpdate, pause_menu_input)
            .add_systems(
                Update,
                (
                    select_hovered_pause_button,
                    style_pause_buttons,
                    select_hovered_confirm_button,
                    style_confirm_buttons,
                )
                    .chain(),
            );
        app
    }

    fn press_pause_key(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
        keys.press(key);
    }

    #[test]
    fn keyboard_cycles_to_and_from_map_and_reopens_it_after_escape() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<Dialogue>()
            .init_resource::<PlayerMenu>()
            .add_systems(PreUpdate, pause.in_set(PauseInputSystems))
            .add_systems(Last, menu_ui::close);

        press_pause_key(&mut app, KeyCode::Tab);
        app.update();
        assert!(app.world().resource::<PlayerMenu>().is_on(MenuTab::Quest));

        for tab in [
            MenuTab::Inventory,
            MenuTab::Equipment,
            MenuTab::Character,
            MenuTab::Powers,
            MenuTab::Map,
            MenuTab::Quest,
        ] {
            press_pause_key(&mut app, KeyCode::Tab);
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            app.update();
            assert!(app.world().resource::<PlayerMenu>().is_on(tab));
        }

        for tab in [
            MenuTab::Map,
            MenuTab::Powers,
            MenuTab::Character,
            MenuTab::Equipment,
            MenuTab::Inventory,
            MenuTab::Quest,
        ] {
            press_pause_key(&mut app, KeyCode::Tab);
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::ShiftLeft);
            app.update();
            assert!(app.world().resource::<PlayerMenu>().is_on(tab));
        }
        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<PlayerMenu>().is_open());
        assert_eq!(
            app.world().resource::<State<GameState>>().get(),
            &GameState::Playing
        );
        press_pause_key(&mut app, KeyCode::Tab);
        app.update();
        assert!(app.world().resource::<PlayerMenu>().is_on(MenuTab::Quest));
    }

    #[test]
    fn player_overlay_consumes_shortcuts_and_escape_dismisses_one_layer() {
        use crate::character_ui::SkillTreeOpen;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<Dialogue>()
            .init_resource::<PlayerMenu>()
            .init_resource::<SkillTreeOpen>()
            .add_systems(PreUpdate, pause.in_set(PauseInputSystems))
            .add_systems(Last, menu_ui::close);
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Character);
        app.world_mut().resource_mut::<SkillTreeOpen>().0 = true;

        press_pause_key(&mut app, KeyCode::Tab);
        app.update();
        press_pause_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(
            app.world()
                .resource::<PlayerMenu>()
                .is_on(MenuTab::Character)
        );
        assert!(app.world().resource::<SkillTreeOpen>().0);

        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(
            app.world()
                .resource::<PlayerMenu>()
                .is_on(MenuTab::Character)
        );
        assert!(!app.world().resource::<SkillTreeOpen>().0);
        assert_eq!(
            app.world().resource::<State<GameState>>().get(),
            &GameState::Playing
        );

        press_pause_key(&mut app, KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<PlayerMenu>().is_open());
        assert_eq!(
            app.world().resource::<State<GameState>>().get(),
            &GameState::Playing
        );
    }

    #[test]
    fn keyboard_exits_close_interaction_screens_unless_a_request_is_pending() {
        let screens = [
            GameState::Looting,
            GameState::Storage,
            GameState::Trading,
            GameState::Crafting,
        ];
        for screen in screens {
            for key in [KeyCode::Escape, KeyCode::Tab] {
                for pending in [None, Some(GameState::GameOver)] {
                    let mut app = App::new();
                    app.add_plugins((MinimalPlugins, StatesPlugin))
                        .insert_state(screen)
                        .init_resource::<ButtonInput<KeyCode>>()
                        .init_resource::<Keybinds>()
                        .init_resource::<Dialogue>()
                        .add_systems(PreUpdate, pause.in_set(PauseInputSystems));
                    app.update();
                    if let Some(requested) = pending {
                        app.world_mut()
                            .resource_mut::<NextState<GameState>>()
                            .set(requested);
                    }
                    press_pause_key(&mut app, key);
                    app.update();
                    assert_eq!(
                        *app.world().resource::<State<GameState>>().get(),
                        pending.unwrap_or(GameState::Playing),
                        "{key:?} from {screen:?} with pending {pending:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn menu_shortcuts_open_switch_and_close_their_tabs() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Keybinds>()
            .init_resource::<Dialogue>()
            .init_resource::<PlayerMenu>()
            .add_systems(PreUpdate, pause.in_set(PauseInputSystems))
            .add_systems(Last, menu_ui::close);

        for (key, tab) in [
            (KeyCode::KeyM, MenuTab::Map),
            (KeyCode::KeyU, MenuTab::Equipment),
            (KeyCode::KeyH, MenuTab::Character),
            (KeyCode::KeyP, MenuTab::Powers),
        ] {
            press_pause_key(&mut app, key);
            app.update();
            assert!(app.world().resource::<PlayerMenu>().is_on(tab));

            press_pause_key(&mut app, key);
            app.update();
            assert!(!app.world().resource::<PlayerMenu>().is_open());

            app.world_mut()
                .resource_mut::<PlayerMenu>()
                .show(MenuTab::Inventory);
            press_pause_key(&mut app, key);
            app.update();
            assert!(app.world().resource::<PlayerMenu>().is_on(tab));

            press_pause_key(&mut app, KeyCode::Escape);
            app.update();
            assert!(!app.world().resource::<PlayerMenu>().is_open());
        }
    }

    #[test]
    fn the_stamina_bar_shows_spending_and_recovery_then_fades_independently() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                125,
            )))
            .add_systems(Startup, setup)
            .add_systems(Update, refresh_status_bars);
        let player = app.world_mut().spawn(Player::default()).id();
        let stamina_bar = |app: &mut App| {
            let world = app.world_mut();
            let (_, visibility) = world
                .query_filtered::<(&Node, &Visibility), With<StaminaBar>>()
                .single(world)
                .expect("HUD setup must spawn one stamina bar");
            *visibility
        };
        let stamina_fill = |app: &mut App| {
            let world = app.world_mut();
            let (node, color) = world
                .query_filtered::<(&Node, &BackgroundColor), With<StaminaBarFill>>()
                .single(world)
                .expect("HUD setup must spawn one stamina fill");
            (node.width, color.0.alpha())
        };

        app.update();
        assert_eq!(stamina_bar(&mut app), Visibility::Hidden);
        let mut avatar = app.world_mut().entity_mut(player);
        avatar
            .get_mut::<Health>()
            .expect("Player must supply its Health component")
            .set_current(80.0);
        assert!(
            avatar
                .get_mut::<Stamina>()
                .expect("Player must supply its Stamina component")
                .try_spend(50.0)
        );
        app.update();
        assert_eq!(stamina_bar(&mut app), Visibility::Inherited);
        assert_eq!(stamina_fill(&mut app), (percent(50), 1.0));

        for width in [75, 100] {
            app.world_mut()
                .get_mut::<Stamina>(player)
                .expect("Player must supply its Stamina component")
                .recover_standing(1.0);
            app.update();
            assert_eq!(stamina_fill(&mut app).0, percent(width));
        }
        let opacity = stamina_fill(&mut app).1;
        assert!(opacity > 0.0 && opacity < 1.0);
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(stamina_bar(&mut app), Visibility::Hidden);
        let world = app.world_mut();
        let visibility = world
            .query_filtered::<&Visibility, With<HealthBar>>()
            .single(world)
            .expect("HUD setup must spawn one health bar");
        assert_eq!(*visibility, Visibility::Inherited);
    }

    #[test]
    fn stamina_bar_markers_track_costs_and_highlight_when_stamina_is_too_low() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                125,
            )))
            .add_systems(Startup, setup)
            .add_systems(Update, refresh_status_bars);
        let player = app.world_mut().spawn(Player::default()).id();
        let read_marker = |app: &mut App, kind: StaminaThreshold| {
            let world = app.world_mut();
            let (_, node, visibility) = world
                .query::<(&StaminaThresholdMarker, &Node, &Visibility)>()
                .iter(world)
                .find(|(marker, _, _)| marker.0 == kind)
                .expect("stamina threshold marker");
            (node.left, *visibility)
        };

        let costs = *app
            .world()
            .get::<MovementCosts>(player)
            .expect("player movement costs");
        let max_stamina = app
            .world()
            .get::<Stamina>(player)
            .expect("player stamina")
            .maximum();
        let expected_jump = percent(
            stamina_threshold_percent(costs.jump, max_stamina)
                .expect("default jump cost has a marker"),
        );
        let expected_dodge = percent(
            stamina_threshold_percent(costs.dodge, max_stamina)
                .expect("default dodge cost has a marker"),
        );

        // Spend between jump and dodge costs: jump is affordable, dodge is too low.
        let between = f64::midpoint(f64::from(costs.jump), f64::from(costs.dodge));
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(between);
        app.update();
        assert_eq!(
            read_marker(&mut app, StaminaThreshold::Jump),
            (expected_jump, Visibility::Inherited)
        );
        assert_eq!(
            read_marker(&mut app, StaminaThreshold::Dodge),
            (expected_dodge, Visibility::Inherited)
        );

        // Update costs and maximum: positions shift and zero cost hides marker.
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_tuning(200.0, 25.0);
        {
            let mut costs = app
                .world_mut()
                .get_mut::<MovementCosts>(player)
                .expect("player movement costs");
            costs.jump = 0.0;
            costs.dodge = 50.0;
        }
        app.update();
        assert_eq!(
            read_marker(&mut app, StaminaThreshold::Jump).1,
            Visibility::Hidden
        );
        assert_eq!(
            read_marker(&mut app, StaminaThreshold::Dodge),
            (percent(25), Visibility::Inherited)
        );
    }

    #[test]
    fn the_bar_stays_hidden_at_full_health_then_shows_damage_recovery_and_fade() {
        let step = Duration::from_millis(125);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<Dialogue>()
            .insert_resource(Time::<Fixed>::from_duration(step))
            .insert_resource(TimeUpdateStrategy::ManualDuration(step))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                refresh_status_bars.after(plutonian_game::combat::CombatSystems::Resolve),
            );
        let target = app.world_mut().spawn(Player::default()).id();
        let source = app.world_mut().spawn_empty().id();
        let hit = Hit {
            source,
            target,
            damage: 20,
            contact: None,
        };
        let bar = |app: &mut App| {
            let world = app.world_mut();
            *world
                .query_filtered::<&Visibility, With<HealthBar>>()
                .single(world)
                .expect("HUD setup must spawn one health bar")
        };
        let fill = |app: &mut App| {
            let world = app.world_mut();
            let (node, color) = world
                .query_filtered::<(&Node, &BackgroundColor), With<HealthBarFill>>()
                .single(world)
                .expect("HUD setup must spawn one health fill");
            (node.width, color.0.alpha())
        };
        let health = |app: &App| {
            app.world()
                .get::<Health>(target)
                .expect("the player must have health")
                .current()
        };

        app.update();
        assert_eq!(bar(&mut app), Visibility::Hidden);
        app.world_mut().write_message(hit);
        app.update();
        assert_eq!(bar(&mut app), Visibility::Inherited);
        assert_eq!(fill(&mut app), (percent(80), 1.0));
        for _ in 0..16 {
            app.update();
        }
        app.world_mut().write_message(hit);
        app.update();
        assert_eq!(health(&app), 60.0);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        for _ in 0..45 {
            app.update();
        }
        assert_eq!(health(&app), 60.0, "recovery must wait while paused");
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..40 {
            app.update();
        }
        assert_eq!(
            health(&app),
            60.0,
            "the second hit must restart the five-second delay"
        );
        app.update();
        assert_eq!(
            health(&app),
            61.25,
            "recovery lands fractionally between ticks"
        );
        for _ in 0..7 {
            app.update();
        }
        assert_eq!(
            health(&app),
            70.0,
            "one active second must recover 10 health"
        );
        assert_eq!(fill(&mut app), (percent(70), 1.0));
        for _ in 0..24 {
            app.update();
        }
        assert_eq!(health(&app), 100.0);
        assert_eq!(bar(&mut app), Visibility::Inherited);
        let (width, opacity) = fill(&mut app);
        assert_eq!(width, percent(100));
        assert!(opacity > 0.0 && opacity < 1.0);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(bar(&mut app), Visibility::Hidden);
        app.world_mut().write_message(hit);
        app.update();
        assert_eq!(bar(&mut app), Visibility::Inherited);
        assert_eq!(fill(&mut app), (percent(80), 1.0));
    }

    #[test]
    fn refresh_hud_tracks_regions_area_transfers_and_smoke_arena() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin);
        app.init_state::<GameState>();
        app.insert_resource(WorldLayout::Campaign);
        app.insert_resource(plutonian_game::content::test_areas());
        let locations = Locations {
            locations: Vec::new(),
            landmarks: Vec::new(),
            regions: vec![
                plutonian_game::content::RegionDefinition {
                    id: plutonian_game::content::ContentId::new("vault"),
                    label: "VAULT".to_owned(),
                    area: AreaId::NivalisBasin,
                    min_y: None,
                    max_y: Some(4.0),
                    bounds: plutonian_game::content::RegionBounds::Box {
                        min: [10.0, 20.0],
                        max: [20.0, 30.0],
                    },
                },
                plutonian_game::content::RegionDefinition {
                    id: plutonian_game::content::ContentId::new("town"),
                    label: "TOWN".to_owned(),
                    area: AreaId::NivalisBasin,
                    min_y: None,
                    max_y: None,
                    bounds: plutonian_game::content::RegionBounds::Box {
                        min: [-5.0, -5.0],
                        max: [5.0, 5.0],
                    },
                },
            ],
        };
        app.insert_resource(locations);
        app.add_systems(Update, refresh_hud);

        let hud = app.world_mut().spawn((RegionText, Text::default())).id();
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_translation(Vec3::ZERO)))
            .id();
        let hud_text = |app: &App| -> String {
            app.world()
                .get::<Text>(hud)
                .expect("HUD region text")
                .as_str()
                .to_owned()
        };

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        app.update();
        assert_eq!(hud_text(&app), "TOWN");

        for (area, position, expected) in [
            (
                AreaId::NivalisBasin,
                Vec3::new(0.0, 0.0, -20.0),
                "NIVALIS BASIN",
            ),
            (AreaId::NivalisBasin, Vec3::new(15.0, 0.0, 25.0), "VAULT"),
            (
                AreaId::NivalisBasin,
                Vec3::new(15.0, 8.0, 25.0),
                "NIVALIS BASIN",
            ),
            (AreaId::NivalisBasin, Vec3::ZERO, "TOWN"),
            (AreaId::OldRelay, Vec3::ZERO, "THE OLD RELAY"),
            (AreaId::NivalisBasin, Vec3::new(15.0, 0.0, 25.0), "VAULT"),
        ] {
            let mut entity = app.world_mut().entity_mut(player);
            entity.get_mut::<Player>().expect("player").area = area;
            entity
                .get_mut::<Transform>()
                .expect("transform")
                .translation = position;
            app.update();
            assert_eq!(hud_text(&app), expected);
        }

        *app.world_mut().resource_mut::<WorldLayout>() = WorldLayout::SmokeArena;
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Player>()
            .expect("player")
            .area = AreaId::NivalisBasin;
        app.update();
        assert_eq!(hud_text(&app), "SMOKE ARENA");

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        app.update();
        assert_eq!(hud_text(&app), "");
    }
}
