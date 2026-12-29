use super::{
    SmokeInputPlugin, audio, bench,
    compact_capture::{CompactCapture, CompactSize},
    console, drill, equipment,
    equipment::{EquipmentSmoke, EquipmentSmokePlugin},
    input::{ScriptText, ScriptedTextInput, ui_pointer_location},
    inventory,
    inventory::{
        InventorySmoke, InventorySmokePlugin, PreviewViews, assert_preview_visible, click, walk,
    },
    nemi, quest_tracking,
    spear::{SpearSmoke, SpearSmokePlugin},
    statuses, world,
};
use crate::{
    GameState,
    attributes::CarryLimits,
    camera::Orbit,
    content::{BackgroundId, Backgrounds, ContentId, Items, Powers, Statuses},
    controls::{Control, Keybinds},
    dialogue::{Dialogue, Page, Screen, Speaker},
    equipment::Equipment,
    interaction::{InteractionTarget, Nearby, Target},
    inventory::{DropRequest, Inventory, ItemKind, SelectConsumable},
    loading::LoadStatus,
    loading::PendingScene,
    player::PlayerRead,
    player::{DODGE_KEY, Dodge, Pace, Player, PlayerWrite},
    player_menu::{MenuTab, PlayerMenu},
    powers::{KnownPowers, power_cast_context, quote_power_cost},
    quest::{Beacon, LAST_LIGHT, QuestAction, QuestJournal, QuestStatus},
    skills::{SkillModifiers, SkillRanks},
    statuses::ActorStatuses,
    ui::consumable_hud::{ConsumableHudCount, ConsumableHudSlot},
    ui::inventory_ui::{InventoryAction, InventoryRow, InventoryUiState},
    ui::power_hud::PowerHudSlot,
    ui::quest_ui::{QuestRow, QuestSelection, QuestTrackToggle},
    ui::title::profession::{ProfessionAction, ProfessionPicker},
    ui::title::{
        NameEntry, TitleBackdrop,
        creation::{CharacterCreation, CreationAction, CreationButton, Row},
        creation_preview::CreationVisual,
    },
    ui::tutorial::{TipId, TipPriority, TipRequest, TutorialTips},
    ui::tutorial_popup::{TutorialPopupRow, TutorialPopupText},
    weapon::WeaponStance,
    world::{ARENA_BOULDER_SITES, ARENA_WALL, SmokeRun, WorldLayout},
};
use avian3d::prelude::*;
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    input::{InputSystems, keyboard::Key},
    picking::{
        PickingSystems,
        pointer::{PointerAction, PointerButton, PointerId, PointerInput},
    },
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    time::TimeUpdateStrategy,
    window::PrimaryWindow,
};
use std::{
    env::{self, VarError},
    num::NonZeroU64,
    time::{Duration, Instant},
};

// Give drivers the same virtual delta per frame on desktop and software renderers.
const SMOKE_FRAME_STEP: Duration = Duration::from_millis(20);
const TIMEOUT: Duration = Duration::from_secs(90);
/// The drill drives the full friendly route on foot through the
/// training ground, plus a death recovery and two bed saves, so its
/// virtual budget matches the multi-night run.
const DRILL_TIMEOUT: Duration = Duration::from_secs(240);
const DEFAULT_WALL_BACKSTOP: Duration = Duration::from_mins(15);
const HEAL_POWER: ContentId = ContentId::new("heal");
/// Entry Powers perk whose ranks discount every Power cost; granted for
/// the arena screenshot phase so the Powers tab shows an effective price.
const CONCENTRATION_PERK: ContentId = ContentId::new("concentration");
/// Potions equipped for the arena screenshot, so both flank icons show
/// with a readable count before the smoke setup is removed again.
const HUD_SMOKE_POTION_COUNT: u32 = 3;
const SMOKE_TUTORIAL_TIP: TipId = TipId::new(
    ContentId::new("smoke_tutorial"),
    ContentId::new("sprint_jump"),
);
/// Constrained tutorial row width for the compact capture, not a window size.
const COMPACT_TUTORIAL_SIZE: CompactSize = CompactSize::new(640.0, None);

#[derive(Resource)]
struct WallBackstop(Duration);

impl WallBackstop {
    fn from_env() -> Self {
        // CI needs more wall time to render the same number of smoke frames in software.
        const VARIABLE: &str = "PLUTONIAN_SMOKE_WALL_TIMEOUT_SECS";
        match env::var(VARIABLE) {
            Ok(value) => {
                let seconds = value
                    .parse::<NonZeroU64>()
                    .expect("PLUTONIAN_SMOKE_WALL_TIMEOUT_SECS must be a positive integer");
                Self(Duration::from_secs(seconds.get()))
            }
            Err(VarError::NotPresent) => Self(DEFAULT_WALL_BACKSTOP),
            Err(VarError::NotUnicode(_)) => panic!("{VARIABLE} must contain a positive integer"),
        }
    }
}

/// The directional shadow preset selected for this smoke or shots run, if any.
/// Smoke and shots runs load an isolated config, so a saved quality never
/// reaches them; this environment variable selects the preset instead.
pub(crate) fn directional_shadows_env_override() -> Option<crate::config::DirectionalShadowQuality>
{
    const VARIABLE: &str = "PLUTONIAN_DIRECTIONAL_SHADOWS";
    match env::var(VARIABLE) {
        Ok(value) => Some(
            crate::config::DirectionalShadowQuality::from_config_value(&value)
                .expect("PLUTONIAN_DIRECTIONAL_SHADOWS must be 'off', 'low', or 'high'"),
        ),
        Err(VarError::NotPresent) => None,
        Err(VarError::NotUnicode(_)) => {
            panic!("{VARIABLE} must be 'off', 'low', or 'high'")
        }
    }
}

pub struct SmokePlugin {
    pub arena: bool,
    pub world: bool,
    pub nemi: bool,
    pub quest_tracking: bool,
    pub drill: bool,
    pub statuses: bool,
    pub audio: bool,
    pub console: bool,
    pub bench: bool,
    pub no_screenshots: bool,
}

/// Background the title driver picks for a scenario. World starts as a
/// Mystic so the joint-allocation flow must raise Charm to reach the
/// Surveyor route (#801); every other scenario keeps the baseline Guard.
#[derive(Resource, Clone, Copy)]
struct SmokeBackground(BackgroundId);

#[derive(Resource, Debug, Default)]
enum ArenaStep {
    #[default]
    CaptureArena,
    CaptureHudIcons,
    OpenPowersCost,
    VerifyPowersCost {
        settle_frames: u8,
    },
    ClosePowersCost(Entity),
    WaitEquipmentTab,
    WaitPowersClosed,
    RequestTutorialTip(Entity),
    VerifyTutorialTip,
    ResizeTutorialTipCompact(Entity),
    CaptureTutorialTipCompact {
        compact: CompactCapture,
    },
    Pause {
        capture: Entity,
        restore_row: bool,
    },
    Paused {
        position: Vec3,
        started: Duration,
    },
    Strafe {
        position: Vec3,
        started: Duration,
    },
    Backpedal {
        position: Vec3,
        started: Duration,
    },
    SwitchToCharacter,
    CloseCharacter(u32),
    ReopenCharacter,
    SelectQuestTab,
    OpenJournal(Vec3),
    SelectJournal(Vec3),
    ToggleJournalCheckboxOff,
    VerifyJournalCheckboxOff,
    ToggleJournalCheckboxOn,
    VerifyJournalCheckboxOn,
    CloseJournal,
    Quest,
    SelectCore,
    CheckCore,
    CheckCorePreview,
    CheckCorePreviewClosed,
    TryCoreDrop(Entity),
    CloseCore,
    FrameLevelUp(Entity),
    CaptureLevelUp(Duration),
    Fall(Entity),
    Recover,
    CollectBoulder(u32),
    CheckBurden {
        count: u32,
        after_drop: bool,
        position: Vec3,
        started: Duration,
    },
    DropBoulder(u32),
    ResumeAfterDrop(u32),
}

impl Plugin for SmokePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(SmokeInputPlugin)
            .insert_resource(SmokeRun(Instant::now()))
            .insert_resource(WallBackstop::from_env())
            .insert_resource(SmokeBackground(if self.world {
                BackgroundId::Mystic
            } else {
                BackgroundId::Guard
            }))
            .insert_resource(SmokeScreenshots(!self.no_screenshots))
            .init_resource::<SmokeFrameSamples>()
            .add_systems(Update, watchdog)
            .add_systems(PreUpdate, report_timing)
            .add_systems(PostUpdate, report_exit_timing)
            .add_systems(
                PreUpdate,
                start_from_title
                    .after(InputSystems)
                    .before(PickingSystems::ProcessInput)
                    .in_set(ScriptText)
                    .run_if(in_state(GameState::Title)),
            );
        if !self.bench {
            app.insert_resource(TimeUpdateStrategy::ManualDuration(SMOKE_FRAME_STEP));
        }
        if self.bench {
            app.init_resource::<bench::BenchState>().add_systems(
                PreUpdate,
                bench::drive
                    .after(InputSystems)
                    .before(crate::player::input)
                    .before(crate::pause::PauseInputSystems),
            );
        } else if self.arena {
            app.insert_resource(WorldLayout::SmokeArena)
                .init_resource::<ArenaStep>()
                .add_systems(
                    OnEnter(GameState::Playing),
                    check_arena_wall.run_if(run_once),
                )
                .add_systems(
                    PreUpdate,
                    drive
                        .after(InputSystems)
                        .after(equipment::drive)
                        .before(crate::player::input)
                        .before(crate::pause::PauseInputSystems),
                )
                .add_plugins((InventorySmokePlugin, EquipmentSmokePlugin, SpearSmokePlugin));
        } else if self.nemi {
            app.init_resource::<nemi::Check>()
                .add_systems(
                    OnEnter(GameState::Playing),
                    nemi::isolate_keeper.run_if(run_once),
                )
                .add_systems(
                    PreUpdate,
                    nemi::drive
                        .after(InputSystems)
                        .before(PickingSystems::ProcessInput)
                        .before(crate::pause::PauseInputSystems)
                        .run_if(in_state(GameState::Playing)),
                );
        } else if self.drill {
            app.init_resource::<drill::DrillCheck>()
                .init_resource::<drill::DrillBaseline>()
                .add_systems(
                    PreUpdate,
                    (
                        drill::drive_playing
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .before(crate::player::input)
                            .before(crate::pause::PauseInputSystems)
                            .run_if(in_state(GameState::Playing)),
                        drill::drive_paused
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .before(crate::player::input)
                            .before(crate::pause::PauseInputSystems)
                            .run_if(in_state(GameState::Paused)),
                        drill::drive_sleep_menu
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .run_if(in_state(GameState::SleepMenu)),
                        drill::drive_game_over
                            .before(PickingSystems::ProcessInput)
                            .run_if(in_state(GameState::GameOver)),
                    ),
                );
        } else if self.statuses {
            statuses::register(app);
        } else if self.audio {
            audio::register(app);
        } else if self.console {
            console::register(app);
        } else if self.quest_tracking {
            app.init_resource::<quest_tracking::QuestTrackingCheck>()
                .add_systems(
                    PreUpdate,
                    (
                        quest_tracking::drive_playing
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .before(crate::player::input)
                            .before(crate::pause::PauseInputSystems)
                            .run_if(in_state(GameState::Playing)),
                        quest_tracking::drive_paused
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .before(crate::pause::PauseInputSystems)
                            .run_if(in_state(GameState::Paused)),
                        quest_tracking::drive_sleep_menu
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .run_if(in_state(GameState::SleepMenu)),
                        quest_tracking::drive_game_over
                            .before(PickingSystems::ProcessInput)
                            .run_if(in_state(GameState::GameOver)),
                    ),
                );
        } else {
            app.init_resource::<world::WorldCheck>()
                .init_resource::<world::ProgressionBaseline>()
                .add_systems(
                    PreUpdate,
                    (
                        world::check_death_screen
                            .before(PickingSystems::ProcessInput)
                            .run_if(in_state(GameState::GameOver)),
                        world::drive
                            .after(InputSystems)
                            .before(crate::player::input)
                            .before(crate::pause::PauseInputSystems)
                            .run_if(in_state(GameState::Playing)),
                        world::drive_sleep_menu
                            .after(InputSystems)
                            .before(PickingSystems::ProcessInput)
                            .run_if(in_state(GameState::SleepMenu)),
                    ),
                );
        }
    }
}

#[derive(Resource, Default)]
struct SmokeFrameSamples {
    last_frame: Option<Instant>,
    playing_ms: Vec<f64>,
}

impl SmokeFrameSamples {
    fn record(&mut self, in_world: bool) {
        let now = Instant::now();
        if let Some(prev) = self.last_frame.replace(now)
            && in_world
        {
            self.playing_ms
                .push(now.duration_since(prev).as_secs_f64() * 1000.0);
        }
    }
}

pub(crate) fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    use az::CheckedAs;
    if sorted.is_empty() {
        return 0.0;
    }
    let max_index = sorted.len() - 1;
    let count_f64 = u32::try_from(sorted.len())
        .map(f64::from)
        .expect("smoke frame count fits in u32");
    let index = (count_f64 * fraction)
        .floor()
        .max(0.0)
        .checked_as::<usize>()
        .expect("clamped percentile index fits in usize")
        .min(max_index);
    sorted[index]
}

fn report_timing(
    run: Res<SmokeRun>,
    time: Res<Time<Virtual>>,
    state: Res<State<GameState>>,
    mut samples: ResMut<SmokeFrameSamples>,
    mut frames: Local<u64>,
) {
    let in_world = !matches!(
        state.get(),
        GameState::Boot
            | GameState::Title
            | GameState::Loading
            | GameState::Transferring
            | GameState::Failed
    );
    samples.record(in_world);
    *frames += 1;
    if (*frames).is_multiple_of(100) {
        info!(
            "SMOKE TIMING: frames={}, virtual_seconds={:.2}, wall_seconds={:.2}",
            *frames,
            time.elapsed_secs_f64(),
            run.0.elapsed().as_secs_f64()
        );
    }
}

fn report_exit_timing(
    run: Res<SmokeRun>,
    time: Res<Time<Virtual>>,
    frames: Res<bevy::diagnostic::FrameCount>,
    samples: Res<SmokeFrameSamples>,
    #[cfg(feature = "diagnostics")] diagnostics: Option<Res<bevy::diagnostic::DiagnosticsStore>>,
    mut exit: MessageReader<AppExit>,
) {
    if exit.read().next().is_some() {
        info!(
            "SMOKE TIMING: frames={}, virtual_seconds={:.2}, wall_seconds={:.2}",
            frames.0,
            time.elapsed_secs_f64(),
            run.0.elapsed().as_secs_f64()
        );
        if !samples.playing_ms.is_empty() {
            let mut sorted = samples.playing_ms.clone();
            sorted.sort_by(f64::total_cmp);
            let count = sorted.len();
            let count_f64 = u32::try_from(count)
                .map(f64::from)
                .expect("smoke frame count fits in u32");
            let mean = sorted.iter().sum::<f64>() / count_f64;
            let fps = if mean > 0.0 { 1000.0 / mean } else { 0.0 };
            info!(
                "SMOKE FRAME STATS: count={}, mean={:.3}ms ({:.1} fps), p50={:.3}ms, p95={:.3}ms, p99={:.3}ms, max={:.3}ms",
                count,
                mean,
                fps,
                percentile(&sorted, 0.50),
                percentile(&sorted, 0.95),
                percentile(&sorted, 0.99),
                sorted[count - 1],
            );
        }
        #[cfg(feature = "diagnostics")]
        if let Some(diagnostics) = diagnostics {
            for (path, smoothed, average) in collect_gpu_passes(&diagnostics) {
                info!("SMOKE GPU PASS: {path} smoothed={smoothed:.3}ms avg={average:.3}ms");
            }
        }
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn collect_gpu_passes(
    diagnostics: &bevy::diagnostic::DiagnosticsStore,
) -> Vec<(String, f64, f64)> {
    let mut passes: Vec<_> = diagnostics
        .iter()
        .filter_map(|diagnostic| {
            let path = diagnostic.path().as_str();
            if path.starts_with("render/") && path.ends_with("/elapsed_gpu") {
                let smoothed = diagnostic.smoothed()?;
                let average = diagnostic.average().unwrap_or(smoothed);
                Some((path.to_owned(), smoothed, average))
            } else {
                None
            }
        })
        .collect();
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    passes
}

#[derive(Default)]
struct TitleShots {
    title: Option<Entity>,
    creation: Option<Entity>,
    name: Option<Entity>,
    profession: Option<Entity>,
}

/// The title driver's progress, kept in one local.
#[derive(Default)]
struct TitleDrive {
    shots: TitleShots,
    phase: u8,
    /// When the screen being waited on became ready to capture.
    ready_at: Option<Duration>,
}

/// How long a screen waits once ready, so the renderer can prepare its
/// first pipelines before the capture.
const SCREEN_SETTLE: Duration = Duration::from_millis(250);
/// Smoke compiles pipelines in the background, and the skinned, morphing
/// preview character takes longer than flat UI before it can draw.
const PREVIEW_SETTLE: Duration = Duration::from_millis(1500);

impl TitleDrive {
    /// Whether `ready` has held for `delay`.
    fn settled(&mut self, ready: bool, now: Duration, delay: Duration) -> bool {
        if !ready {
            self.ready_at = None;
            return false;
        }
        let since = *self.ready_at.get_or_insert(now);
        if now - since >= delay {
            self.ready_at = None;
            return true;
        }
        false
    }
}

/// The character creation screen as the title driver sees it.
#[derive(SystemParam)]
struct CreationView<'w, 's> {
    creation: Res<'w, CharacterCreation>,
    entry: Res<'w, NameEntry>,
    visuals: Query<'w, 's, Entity, With<CreationVisual>>,
    children: Query<'w, 's, &'static Children>,
    pending: Query<'w, 's, (), With<PendingScene>>,
    controls: Query<'w, 's, (Entity, &'static CreationAction)>,
    views: PreviewViews<'w, 's>,
    world_camera: Query<'w, 's, Entity, With<crate::camera::FollowCamera>>,
}

impl CreationView<'_, '_> {
    /// The preview shows its character with every piece loaded.
    fn preview_ready(&self) -> bool {
        self.visuals.single().is_ok_and(|visual| {
            self.children.iter_descendants(visual).next().is_some()
                && self
                    .children
                    .iter_descendants(visual)
                    .all(|part| !self.pending.contains(part))
        })
    }

    fn control(&self, wanted: CreationAction) -> Entity {
        self.controls
            .iter()
            .find_map(|(entity, action)| (*action == wanted).then_some(entity))
            .expect("the creation screen offers the control")
    }
}

/// Character creation through real picking: wait for the preview, capture
/// it, change the growth with its arrow, and confirm with the mouse.
fn drive_creation(
    drive: &mut TitleDrive,
    view: &CreationView,
    pointer: &mut ProfessionPointer,
    commands: &mut SmokeCommands,
    now: Duration,
) {
    let growth = view.control(CreationAction::Step(Row::Growth, 1));
    let confirm = view.control(CreationAction::Press(CreationButton::Confirm));
    let ready = view.creation.is_open() && view.preview_ready();
    match drive.phase {
        1 => {
            if drive.settled(ready, now, PREVIEW_SETTLE) {
                drive.shots.creation = Some(capture(commands, "character-creation"));
                drive.phase = 2;
            }
        }
        2 => {
            assert_preview_visible(
                &view.views,
                view.world_camera.single().expect("the world camera exists"),
            );
            pointer.send(growth, PointerAction::Move { delta: Vec2::ZERO });
            drive.phase = 3;
        }
        3 => {
            pointer.send(growth, PointerAction::Press(PointerButton::Primary));
            drive.phase = 4;
        }
        4 => {
            pointer.send(growth, PointerAction::Release(PointerButton::Primary));
            drive.phase = 5;
        }
        5 => {
            assert!(
                view.creation.draft().growth.is_some(),
                "clicking the growth arrow chooses a growth"
            );
            pointer.send(confirm, PointerAction::Move { delta: Vec2::ZERO });
            drive.phase = 6;
        }
        6 => {
            pointer.send(confirm, PointerAction::Press(PointerButton::Primary));
            drive.phase = 7;
        }
        7 => {
            pointer.send(confirm, PointerAction::Release(PointerButton::Primary));
            drive.phase = 8;
        }
        _ => {}
    }
}

/// Drive both halves of a card through UI picking, including the child hit tests.
#[derive(SystemParam)]
struct ProfessionPointer<'w, 's> {
    window: Single<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    cards: Query<'w, 's, (Entity, &'static ProfessionAction, &'static Children)>,
    artwork: Query<'w, 's, &'static ImageNode>,
    captions: Query<'w, 's, (), With<Text>>,
    layout: Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform)>,
    input: MessageWriter<'w, PointerInput>,
}

impl ProfessionPointer<'_, '_> {
    fn card(&self, index: usize) -> (Entity, &Children) {
        self.cards
            .iter()
            .find_map(|(entity, action, children)| {
                matches!(action, ProfessionAction::Confirm(i) if *i == index)
                    .then_some((entity, children))
            })
            .expect("one card per profession")
    }

    fn illustration(&self, index: usize) -> Entity {
        self.card(index)
            .1
            .iter()
            .find(|&child| self.artwork.contains(child))
            .expect("profession illustration")
    }

    fn caption(&self, index: usize) -> Entity {
        self.card(index)
            .1
            .iter()
            .find(|&child| self.captions.contains(child))
            .expect("profession name")
    }

    /// Aim inside the gap, closer to the first card than the second.
    fn send_in_gap(&mut self, action: PointerAction) {
        let (first, left) = self.layout.get(self.card(0).0).expect("first card");
        let (second, right) = self.layout.get(self.card(1).0).expect("second card");
        let start = left.translation.x + first.size().x / 2.0;
        let end = right.translation.x - second.size().x / 2.0;
        assert!(start < end, "profession cards have a visible gap");
        let mut location = ui_pointer_location(*self.window, first, left);
        let midpoint = (start + end) / 2.0;
        location.position.x = (start + midpoint) / 2.0 / self.window.1.scale_factor();
        self.input
            .write(PointerInput::new(PointerId::Mouse, location, action));
    }

    fn send(&mut self, target: Entity, action: PointerAction) {
        let (node, transform) = self.layout.get(target).expect("laid out profession card");
        let location = ui_pointer_location(*self.window, node, transform);
        self.input
            .write(PointerInput::new(PointerId::Mouse, location, action));
    }
}

fn start_from_title(
    backdrop: Query<&ImageNode, With<TitleBackdrop>>,
    captures: Query<(), With<Screenshot>>,
    assets: Res<Assets<Image>>,
    game_assets: Option<Res<crate::loading::GameAssets>>,
    profession: Res<ProfessionPicker>,
    backgrounds: Res<Backgrounds>,
    smoke_background: Option<Res<SmokeBackground>>,
    time: Res<Time>,
    mut drive: Local<TitleDrive>,
    view: CreationView,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    mut pointer: ProfessionPointer<'_, '_>,
    mut keyboard: MessageWriter<ScriptedTextInput>,
) {
    assert!(
        game_assets.is_none(),
        "the title screen must defer world loading"
    );
    let now = time.elapsed();
    let done = |shot: Option<Entity>| shot.is_some_and(|entity| captures.get(entity).is_err());
    let Some(title) = drive.shots.title else {
        let ready = backdrop
            .single()
            .is_ok_and(|node| assets.contains(&node.image));
        if drive.settled(ready, now, SCREEN_SETTLE) {
            drive.shots.title = Some(capture(&mut commands, "title"));
        }
        return;
    };
    if captures.get(title).is_ok() {
        return;
    }
    // Guard keeps all starting ranks at baseline for gameplay checks;
    // the world scenario starts as a Mystic (see SmokeBackground).
    let wanted = smoke_background
        .as_deref()
        .map_or(BackgroundId::Guard, |background| background.0);
    let guard = backgrounds
        .ordered()
        .position(|id| id == wanted)
        .expect("smoke background");
    let window = pointer.window.0;
    match drive.phase {
        0 => {
            keys.press(KeyCode::Enter);
            drive.phase = 1;
        }
        1 => {
            keys.release(KeyCode::Enter);
            drive_creation(&mut drive, &view, &mut pointer, &mut commands, now);
        }
        2 if done(drive.shots.creation) => {
            drive_creation(&mut drive, &view, &mut pointer, &mut commands, now);
        }
        3..=7 => drive_creation(&mut drive, &view, &mut pointer, &mut commands, now),
        8 => {
            if drive.settled(view.entry.is_open(), now, SCREEN_SETTLE) {
                drive.shots.name = Some(capture(&mut commands, "name-entry"));
                drive.phase = 9;
            }
        }
        9 if done(drive.shots.name) => {
            keyboard.write(ScriptedTextInput::press(
                window,
                KeyCode::KeyS,
                Key::Character("Smoke".into()),
                Some("Smoke"),
            ));
            drive.phase = 10;
        }
        10 => {
            keyboard.write(ScriptedTextInput::press(
                window,
                KeyCode::Enter,
                Key::Enter,
                None,
            ));
            drive.phase = 11;
        }
        11 if profession.is_open() => {
            let ready = backgrounds.ordered().enumerate().all(|(index, _)| {
                let image = pointer
                    .artwork
                    .get(pointer.illustration(index))
                    .expect("card image");
                assets.contains(&image.image)
            });
            if ready {
                pointer.send(
                    pointer.illustration(1),
                    PointerAction::Move { delta: Vec2::ZERO },
                );
                drive.phase = 12;
            }
        }
        12 => {
            assert_eq!(
                profession.selected(),
                1,
                "hovering artwork selects its card"
            );
            pointer.send_in_gap(PointerAction::Move { delta: Vec2::ZERO });
            drive.phase = 13;
        }
        13 => {
            assert_eq!(
                profession.selected(),
                0,
                "the nearer card previews in the gap"
            );
            pointer.send_in_gap(PointerAction::Press(PointerButton::Primary));
            drive.phase = 14;
        }
        14 => {
            pointer.send_in_gap(PointerAction::Release(PointerButton::Primary));
            drive.phase = 15;
        }
        15 => {
            assert!(profession.is_open(), "a gap click must not confirm a card");
            pointer.send(
                pointer.caption(guard),
                PointerAction::Move { delta: Vec2::ZERO },
            );
            drive.phase = 16;
        }
        16 => {
            assert_eq!(
                profession.selected(),
                guard,
                "hovering a caption selects its card"
            );
            drive.shots.profession = Some(capture(&mut commands, "profession"));
            drive.phase = 17;
        }
        17 if done(drive.shots.profession) => {
            pointer.send(
                pointer.caption(guard),
                PointerAction::Press(PointerButton::Primary),
            );
            drive.phase = 18;
        }
        18 => {
            pointer.send(
                pointer.caption(guard),
                PointerAction::Release(PointerButton::Primary),
            );
            drive.phase = 19;
        }
        _ => {}
    }
}

fn watchdog(
    run: Res<SmokeRun>,
    backstop: Res<WallBackstop>,
    time: Res<Time<Virtual>>,
    state: Res<State<GameState>>,
    status: Res<LoadStatus>,
    inventory: Option<Res<InventorySmoke>>,
    weapons: Option<Res<SpearSmoke>>,
    swords: Option<Res<equipment::ShortswordStep>>,
    armor: Option<Res<EquipmentSmoke>>,
    arena: Option<Res<ArenaStep>>,
    world: Option<Res<world::WorldCheck>>,
    nemi: Option<Res<nemi::Check>>,
    quest_tracking: Option<Res<quest_tracking::QuestTrackingCheck>>,
    drill_check: Option<Res<drill::DrillCheck>>,
    statuses_check: Option<Res<statuses::StatusesCheck>>,
    (audio_check, console_check): (
        Option<Res<audio::AudioCheck>>,
        Option<Res<console::ConsoleCheck>>,
    ),
) {
    assert_ne!(
        *state.get(),
        GameState::Failed,
        "smoke test asset loading failed: {:?}",
        status.error
    );
    let virtual_elapsed = time.elapsed();
    let wall_elapsed = run.0.elapsed();
    let limit = if drill_check.is_some() {
        DRILL_TIMEOUT
    } else if statuses_check.is_some() {
        statuses::STATUSES_TIMEOUT
    } else if audio_check.is_some() {
        audio::AUDIO_TIMEOUT
    } else {
        TIMEOUT
    };
    if let Some(budget) = expired_budget(virtual_elapsed, wall_elapsed, backstop.0, limit) {
        panic!(
            "smoke test timed out ({budget} budget; virtual {virtual_elapsed:?}, wall {wall_elapsed:?}) in {:?}; inventory {:?}, spears {:?}, shortswords {:?}, armor {:?}, arena {:?}, world {:?}, Nemi {:?}, quest_tracking {:?}, drill {:?}, statuses {:?}, audio {:?}, console {:?}",
            state.get(),
            inventory.as_deref().map(InventorySmoke::phase),
            weapons.as_deref(),
            swords.as_deref(),
            armor.as_deref().map(EquipmentSmoke::stage),
            arena.as_deref(),
            world.as_deref(),
            nemi.as_deref(),
            quest_tracking.as_deref(),
            drill_check.as_deref(),
            statuses_check.as_deref(),
            audio_check.as_deref(),
            console_check.as_deref(),
        );
    }
}

fn expired_budget(
    virtual_elapsed: Duration,
    wall_elapsed: Duration,
    wall_backstop: Duration,
    limit: Duration,
) -> Option<&'static str> {
    if virtual_elapsed >= limit {
        Some("virtual")
    } else if wall_elapsed >= wall_backstop {
        Some("wall-clock")
    } else {
        None
    }
}

#[derive(Resource)]
struct SmokeScreenshots(bool);

#[derive(SystemParam)]
pub(crate) struct SmokeCommands<'w, 's> {
    pub(crate) ecs: Commands<'w, 's>,
    screenshots: Res<'w, SmokeScreenshots>,
}

/// Return a capture handle that is already resolved when screenshots are disabled.
pub(super) fn capture(commands: &mut SmokeCommands, name: &str) -> Entity {
    if !commands.screenshots.0 {
        // Capture gates query for Screenshot on this entity, so an unspawned handle is ready.
        return Entity::PLACEHOLDER;
    }
    commands
        .ecs
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(
            std::env::temp_dir().join(format!("plutonian-{name}.png")),
        ))
        .id()
}

fn drive(
    (inventory_smoke, armor, run, items): (
        Res<InventorySmoke>,
        Res<EquipmentSmoke>,
        Res<SmokeRun>,
        Option<Res<Items>>,
    ),
    (bag, ui, actions): (
        PlayerWrite<Inventory>,
        Res<InventoryUiState>,
        Query<(Entity, &InventoryAction)>,
    ),
    (step, core_checked, fixed): (ResMut<ArenaStep>, Local<bool>, Res<Time<Fixed>>),
    (state, quest, dialogue, nearby): (
        Res<State<GameState>>,
        Res<QuestJournal>,
        Res<Dialogue>,
        Res<Nearby>,
    ),
    (equipment, known, ranks): (
        PlayerRead<Equipment>,
        PlayerWrite<KnownPowers>,
        PlayerWrite<SkillRanks>,
    ),
    (
        menu,
        selection,
        rows,
        tabs,
        texts,
        toggles,
        powers,
        modifiers,
        actor_statuses,
        status_catalog,
    ): (
        Res<PlayerMenu>,
        Res<QuestSelection>,
        Query<(Entity, &QuestRow)>,
        Query<(Entity, &MenuTab)>,
        Query<&Text>,
        Query<(Entity, &QuestTrackToggle)>,
        Option<Res<Powers>>,
        PlayerRead<SkillModifiers>,
        PlayerRead<ActorStatuses>,
        Option<Res<Statuses>>,
    ),
    mut player: Query<(&mut Transform, &Player, &Dodge, &CarryLimits, &WeaponStance)>,
    targets: Query<
        (Option<&Target>, &Transform),
        (Without<Player>, Or<(With<Target>, With<Speaker>)>),
    >,
    beacon: Query<&PointLight, With<Beacon>>,
    layout: Res<WorldLayout>,
    (captures, preview_views, power_slots, consumable_slots, consumable_counts): (
        Query<(), With<Screenshot>>,
        PreviewViews,
        Query<&Node, With<PowerHudSlot>>,
        Query<&Node, With<ConsumableHudSlot>>,
        Query<(&Node, &Text), With<ConsumableHudCount>>,
    ),
    (mut tips, bindings, mut tutorial_row, tutorial_text): (
        ResMut<TutorialTips>,
        Res<Keybinds>,
        Query<
            (&mut Node, &ComputedNode),
            (
                With<TutorialPopupRow>,
                Without<PowerHudSlot>,
                Without<ConsumableHudSlot>,
                Without<ConsumableHudCount>,
            ),
        >,
        Query<&Text, With<TutorialPopupText>>,
    ),
    orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    exit: MessageWriter<AppExit>,
) {
    let Some(items) = items else {
        return;
    };
    if !armor.done() {
        return;
    }
    let (transform, controller, dodge, limits, stance) =
        player.single_mut().expect("the arena must have one player");
    keys.reset_all();
    let click_action = |commands: &mut Commands, action| {
        click(commands, action, &actions);
    };
    match *step {
        ArenaStep::CaptureArena
        | ArenaStep::CaptureHudIcons
        | ArenaStep::RequestTutorialTip(..)
        | ArenaStep::VerifyTutorialTip
        | ArenaStep::ResizeTutorialTipCompact(..)
        | ArenaStep::CaptureTutorialTipCompact { .. }
        | ArenaStep::Pause { .. }
        | ArenaStep::Paused { .. }
        | ArenaStep::Strafe { .. }
        | ArenaStep::Backpedal { .. } => check_pause_and_movement(
            step,
            fixed,
            state,
            captures,
            orbit,
            keys,
            commands,
            transform,
            controller,
            stance,
            bag,
            known,
            ranks,
            &items,
            &power_slots,
            &consumable_slots,
            &consumable_counts,
            &mut tips,
            &bindings,
            &mut tutorial_row,
            &tutorial_text,
        ),
        ArenaStep::OpenPowersCost
        | ArenaStep::VerifyPowersCost { .. }
        | ArenaStep::ClosePowersCost(_)
        | ArenaStep::WaitEquipmentTab
        | ArenaStep::WaitPowersClosed => drive_powers_cost(
            step,
            &menu,
            &tabs,
            &texts,
            powers.as_deref(),
            &modifiers,
            &actor_statuses,
            status_catalog.as_deref(),
            controller,
            &captures,
            keys,
            &mut commands,
        ),
        ArenaStep::SwitchToCharacter
        | ArenaStep::CloseCharacter(..)
        | ArenaStep::ReopenCharacter
        | ArenaStep::SelectQuestTab
        | ArenaStep::OpenJournal(..)
        | ArenaStep::SelectJournal(..)
        | ArenaStep::ToggleJournalCheckboxOff
        | ArenaStep::VerifyJournalCheckboxOff
        | ArenaStep::ToggleJournalCheckboxOn
        | ArenaStep::VerifyJournalCheckboxOn
        | ArenaStep::CloseJournal => check_journal(
            &bag, step, state, dialogue, menu, selection, rows, tabs, texts, &toggles, &quest,
            keys, commands, transform,
        ),
        ArenaStep::Quest
        | ArenaStep::SelectCore
        | ArenaStep::CheckCore
        | ArenaStep::CheckCorePreview
        | ArenaStep::CheckCorePreviewClosed
        | ArenaStep::TryCoreDrop(..)
        | ArenaStep::CloseCore
        | ArenaStep::FrameLevelUp(..)
        | ArenaStep::CaptureLevelUp(..)
        | ArenaStep::Fall(..)
        | ArenaStep::Recover => check_beacon_quest(
            &bag,
            &items,
            ui,
            step,
            core_checked,
            fixed,
            state,
            quest,
            dialogue,
            nearby,
            menu,
            targets,
            beacon,
            layout,
            captures,
            orbit,
            keys,
            commands,
            transform,
            controller,
            click_action,
            &preview_views,
            inventory_smoke.context,
        ),
        ArenaStep::CollectBoulder(..)
        | ArenaStep::CheckBurden { .. }
        | ArenaStep::DropBoulder(..)
        | ArenaStep::ResumeAfterDrop(..) => check_carrying_limits(
            run, &bag, items, step, fixed, state, nearby, equipment, menu, orbit, keys, commands,
            exit, transform, controller, dodge, limits,
        ),
    }
}

/// Equip an active Power and some potions for the arena screenshot,
/// so both flank icons show with a readable count.
fn equip_hud_icons(
    mut bag: PlayerWrite<Inventory>,
    mut known: PlayerWrite<KnownPowers>,
    mut ranks: PlayerWrite<SkillRanks>,
    items: &Items,
    commands: &mut SmokeCommands,
) {
    known.learn(HEAL_POWER);
    known
        .set_active(Some(HEAL_POWER))
        .expect("the smoke Heal power is learned");
    ranks.set_rank(CONCENTRATION_PERK, 1);
    assert!(
        bag.add(ItemKind::HealingPotion, HUD_SMOKE_POTION_COUNT, items),
        "the smoke potions fit in the arena bag"
    );
    commands
        .ecs
        .trigger(SelectConsumable(Some(ItemKind::HealingPotion)));
}

/// Remove the screenshot setup again, restoring the bag and active Power
/// the later arena phases expect.
fn unequip_hud_icons(
    mut bag: PlayerWrite<Inventory>,
    mut known: PlayerWrite<KnownPowers>,
    mut ranks: PlayerWrite<SkillRanks>,
    commands: &mut SmokeCommands,
) {
    assert!(bag.remove(ItemKind::HealingPotion, HUD_SMOKE_POTION_COUNT));
    commands.ecs.trigger(SelectConsumable(None));
    known
        .set_active(None)
        .expect("clearing the smoke active power succeeds");
    ranks.set_rank(CONCENTRATION_PERK, 0);
}

/// With the HUD-icon setup still equipped (and its discount perk granted),
/// open the Powers tab, check the displayed Heal price is the effective
/// cost rather than the catalog cost, capture it, and close the menu.
fn drive_powers_cost(
    mut step: ResMut<ArenaStep>,
    menu: &PlayerMenu,
    tabs: &Query<(Entity, &MenuTab)>,
    texts: &Query<&Text>,
    powers: Option<&Powers>,
    modifiers: &PlayerRead<SkillModifiers>,
    actor_statuses: &PlayerRead<ActorStatuses>,
    status_catalog: Option<&Statuses>,
    controller: &Player,
    captures: &Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    commands: &mut SmokeCommands,
) {
    match *step {
        ArenaStep::OpenPowersCost if menu.is_open() => {
            click(&mut commands.ecs, MenuTab::Powers, tabs);
            *step = ArenaStep::VerifyPowersCost { settle_frames: 0 };
        }
        ArenaStep::VerifyPowersCost { settle_frames } => {
            if settle_frames < 2 {
                *step = ArenaStep::VerifyPowersCost {
                    settle_frames: settle_frames + 1,
                };
                return;
            }
            assert!(menu.is_on(MenuTab::Powers), "smoke Powers tab must be open");
            let powers = powers.expect("powers catalog is loaded");
            let definition = powers.get(HEAL_POWER).expect("smoke Heal power");
            let expected = quote_power_cost(
                definition,
                Some(modifiers),
                &power_cast_context(controller),
                Some(actor_statuses),
                status_catalog,
            )
            .cost;
            assert!(
                expected < f64::from(definition.cost),
                "granted perk must discount the displayed cost: {expected}"
            );
            let needle = format!("Uumma cost: {expected}");
            assert!(
                texts.iter().any(|text| text.0.contains(&needle)),
                "Powers tab must display the effective cost {needle}"
            );
            *step = ArenaStep::ClosePowersCost(capture(commands, "powers-cost"));
        }
        ArenaStep::ClosePowersCost(entity) if captures.get(entity).is_err() => {
            // Leave Equipment as the last tab, as later phases expect Tab
            // to reopen it.
            click(&mut commands.ecs, MenuTab::Equipment, tabs);
            *step = ArenaStep::WaitEquipmentTab;
        }
        ArenaStep::WaitEquipmentTab if menu.is_on(MenuTab::Equipment) => {
            keys.press(KeyCode::Tab);
            *step = ArenaStep::WaitPowersClosed;
        }
        ArenaStep::WaitPowersClosed if !menu.is_open() => {
            *step = ArenaStep::RequestTutorialTip(capture(commands, "smoke-arena"));
        }
        _ => {}
    }
}

/// Check, a tick after equipping, that both flank icons are showing
/// and the consumable icon carries the bag count.
fn assert_hud_icons_flanking(
    power_slots: &Query<&Node, With<PowerHudSlot>>,
    consumable_slots: &Query<&Node, With<ConsumableHudSlot>>,
    consumable_counts: &Query<(&Node, &Text), With<ConsumableHudCount>>,
) {
    let power = power_slots
        .single()
        .expect("the arena must have one Power HUD slot");
    assert_eq!(
        power.display,
        Display::Flex,
        "the active Power icon must show left of the pool bars"
    );
    let consumable = consumable_slots
        .single()
        .expect("the arena must have one consumable HUD slot");
    assert_eq!(
        consumable.display,
        Display::Flex,
        "the equipped consumable icon must show right of the pool bars"
    );
    let (_, count) = consumable_counts
        .single()
        .expect("the arena must have one consumable HUD count");
    assert_eq!(
        count.as_str(),
        format!("×{HUD_SMOKE_POTION_COUNT}"),
        "the consumable icon must carry the smoke bag count"
    );
}

type TutorialPopupRowFilter = (
    With<TutorialPopupRow>,
    Without<PowerHudSlot>,
    Without<ConsumableHudSlot>,
    Without<ConsumableHudCount>,
);

fn assert_tutorial_popup_visible(
    tutorial_row: &Query<(&mut Node, &ComputedNode), TutorialPopupRowFilter>,
    tutorial_text: &Query<&Text, With<TutorialPopupText>>,
    bindings: &Keybinds,
) {
    let (row, _) = tutorial_row.single().expect("tutorial popup row");
    assert_eq!(
        row.display,
        Display::Flex,
        "tutorial popup must be visible for the active smoke tip"
    );
    let text = &tutorial_text.single().expect("tutorial popup text").0;
    let sprint = crate::ui::menu_ui::binding_label(bindings, Control::Sprint);
    let jump = crate::ui::menu_ui::binding_label(bindings, Control::Jump);
    let sprint_pos = text
        .find(&sprint)
        .unwrap_or_else(|| panic!("tutorial popup must contain Sprint binding {sprint:?}: {text}"));
    let jump_pos = text
        .find(&jump)
        .unwrap_or_else(|| panic!("tutorial popup must contain Jump binding {jump:?}: {text}"));
    assert!(
        sprint_pos < jump_pos,
        "tutorial popup must show Sprint before Jump: {text}"
    );
}

fn assert_tutorial_popup_hidden(
    tutorial_row: &Query<(&mut Node, &ComputedNode), TutorialPopupRowFilter>,
    reason: &str,
) {
    let (row, _) = tutorial_row.single().expect("tutorial popup row");
    assert_eq!(row.display, Display::None, "{reason}");
}

fn drive_tutorial_popup(
    step: &mut ArenaStep,
    state: &State<GameState>,
    captures: &Query<(), With<Screenshot>>,
    commands: &mut SmokeCommands,
    tips: &mut TutorialTips,
    bindings: &Keybinds,
    tutorial_row: &mut Query<(&mut Node, &ComputedNode), TutorialPopupRowFilter>,
    tutorial_text: &Query<&Text, With<TutorialPopupText>>,
) {
    match *step {
        ArenaStep::RequestTutorialTip(capture_entity) if captures.get(capture_entity).is_err() => {
            assert!(tips.request(TipRequest {
                id: SMOKE_TUTORIAL_TIP,
                priority: TipPriority::Normal,
                controls: &[Control::Sprint, Control::Jump],
                objective: None,
            }));
            *step = ArenaStep::VerifyTutorialTip;
        }
        ArenaStep::VerifyTutorialTip if *state.get() == GameState::Playing => {
            assert_tutorial_popup_visible(tutorial_row, tutorial_text, bindings);
            *step = ArenaStep::ResizeTutorialTipCompact(capture(commands, "tutorial-popup"));
        }
        ArenaStep::ResizeTutorialTipCompact(capture_entity)
            if captures.get(capture_entity).is_err() =>
        {
            let compact = CompactCapture::new(COMPACT_TUTORIAL_SIZE, 2);
            let (mut row, _) = tutorial_row
                .single_mut()
                .expect("tutorial popup row for compact layout");
            compact.resize_node(&mut row);
            row.right = Val::Auto;
            *step = ArenaStep::CaptureTutorialTipCompact { compact };
        }
        ArenaStep::CaptureTutorialTipCompact { compact } => {
            let mut compact = compact;
            if compact.tick_settle() {
                assert_tutorial_popup_visible(tutorial_row, tutorial_text, bindings);
                let (_, computed) = tutorial_row.single().expect("tutorial popup row");
                compact.assert_layout(computed, "compact tutorial row");
                *step = ArenaStep::Pause {
                    capture: capture(commands, "tutorial-popup-compact"),
                    restore_row: true,
                };
            } else {
                *step = ArenaStep::CaptureTutorialTipCompact { compact };
            }
        }
        _ => {}
    }
}

fn check_pause_and_movement(
    mut step: ResMut<ArenaStep>,
    fixed: Res<Time<Fixed>>,
    state: Res<State<GameState>>,
    captures: Query<(), With<Screenshot>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    transform: Mut<Transform>,
    controller: &Player,
    stance: &WeaponStance,
    bag: PlayerWrite<Inventory>,
    known: PlayerWrite<KnownPowers>,
    ranks: PlayerWrite<SkillRanks>,
    items: &Items,
    power_slots: &Query<&Node, With<PowerHudSlot>>,
    consumable_slots: &Query<&Node, With<ConsumableHudSlot>>,
    consumable_counts: &Query<(&Node, &Text), With<ConsumableHudCount>>,
    tips: &mut TutorialTips,
    bindings: &Keybinds,
    tutorial_row: &mut Query<(&mut Node, &ComputedNode), TutorialPopupRowFilter>,
    tutorial_text: &Query<&Text, With<TutorialPopupText>>,
) {
    match *step {
        ArenaStep::CaptureArena if *state.get() == GameState::Playing && controller.grounded => {
            equip_hud_icons(bag, known, ranks, items, &mut commands);
            *step = ArenaStep::CaptureHudIcons;
        }
        ArenaStep::CaptureHudIcons if *state.get() == GameState::Playing => {
            assert_hud_icons_flanking(power_slots, consumable_slots, consumable_counts);
            keys.press(KeyCode::Tab);
            *step = ArenaStep::OpenPowersCost;
        }
        ArenaStep::RequestTutorialTip(..)
        | ArenaStep::VerifyTutorialTip
        | ArenaStep::ResizeTutorialTipCompact(..)
        | ArenaStep::CaptureTutorialTipCompact { .. } => {
            drive_tutorial_popup(
                &mut step,
                &state,
                &captures,
                &mut commands,
                tips,
                bindings,
                tutorial_row,
                tutorial_text,
            );
        }
        ArenaStep::Pause {
            capture,
            restore_row,
        } if captures.get(capture).is_err() => {
            if restore_row && let Ok((mut row, _)) = tutorial_row.single_mut() {
                row.width = Val::Auto;
                row.right = px(0);
            }
            unequip_hud_icons(bag, known, ranks, &mut commands);
            keys.press(KeyCode::Escape);
            *step = ArenaStep::Paused {
                position: transform.translation,
                started: fixed.elapsed(),
            };
        }
        ArenaStep::Paused { position, started } if *state.get() == GameState::Paused => {
            if fixed.elapsed() - started >= fixed.timestep() * 2 {
                assert_tutorial_popup_hidden(tutorial_row, "tutorial popup must hide while paused");
            }
            keys.press(KeyCode::KeyW);
            assert!(
                position.distance(transform.translation) < 0.01,
                "player moved while paused"
            );
            if fixed.elapsed() - started >= fixed.timestep() * 3 {
                keys.press(KeyCode::Escape);
                *step = ArenaStep::Strafe {
                    position: transform.translation,
                    started: fixed.elapsed(),
                };
            }
        }
        ArenaStep::Strafe { position, started } if *state.get() == GameState::Playing => {
            if fixed.elapsed() - started >= fixed.timestep() * 2 {
                assert_tutorial_popup_visible(tutorial_row, tutorial_text, bindings);
            }
            orbit.yaw = 0.0;
            // The equipment phases can leave an empty-handed player with
            // fists drawn; neutral travel movement requires them holstered.
            if *stance == WeaponStance::Drawn {
                keys.press(KeyCode::KeyX);
            }
            keys.press(KeyCode::KeyD);
            keys.press(KeyCode::ShiftLeft);
            if fixed.elapsed() - started >= fixed.timestep() * 12 {
                let travel = transform.translation - position;
                assert!(
                    travel.x > 0.3 && travel.z.abs() < 0.03,
                    "D must strafe right: {travel:?}"
                );
                assert!(
                    controller.pace == Pace::Sprint,
                    "Shift+D must sprint right when unarmed"
                );
                assert!(
                    (transform.rotation * Vec3::Z).abs_diff_eq(Vec3::X, 0.001),
                    "the unarmed player must face right while moving right"
                );
                tips.retire_immediately(SMOKE_TUTORIAL_TIP);
                capture(&mut commands, "strafe");
                // Switch inputs before the next fixed step.
                *step = ArenaStep::Backpedal {
                    position: transform.translation,
                    started: fixed.elapsed(),
                };
                keys.release(KeyCode::KeyD);
                keys.press(KeyCode::KeyS);
            }
        }
        ArenaStep::Backpedal { position, started } if *state.get() == GameState::Playing => {
            if fixed.elapsed() - started >= fixed.timestep() * 2 {
                assert_tutorial_popup_hidden(
                    tutorial_row,
                    "tutorial popup must hide after retiring",
                );
            }
            keys.press(KeyCode::KeyS);
            keys.press(KeyCode::ShiftLeft);
            if fixed.elapsed() - started >= fixed.timestep() * 12 {
                let travel = transform.translation - position;
                assert!(
                    travel.z > 0.3 && travel.x.abs() < 0.03,
                    "S must backpedal: {travel:?}"
                );
                assert!(
                    controller.pace == Pace::Sprint,
                    "Shift+S must sprint toward the camera when unarmed"
                );
                assert!(
                    (transform.rotation * Vec3::Z).abs_diff_eq(Vec3::Z, 0.001),
                    "the unarmed player must face the camera while moving toward it"
                );
                capture(&mut commands, "backpedal");
                info!(
                    "MOVEMENT SMOKE PASS: sprinted right and toward the camera while facing the direction of travel"
                );
                keys.press(KeyCode::Tab);
                keys.press(KeyCode::KeyE);
                *step = ArenaStep::SwitchToCharacter;
            }
        }
        _ => {}
    }
}

fn check_journal(
    inventory: &Inventory,
    mut step: ResMut<ArenaStep>,
    state: Res<State<GameState>>,
    dialogue: Res<Dialogue>,
    menu: Res<PlayerMenu>,
    selection: Res<QuestSelection>,
    rows: Query<(Entity, &QuestRow)>,
    tabs: Query<(Entity, &MenuTab)>,
    texts: Query<&Text>,
    toggles: &Query<(Entity, &QuestTrackToggle)>,
    quest: &QuestJournal,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    transform: Mut<Transform>,
) {
    match *step {
        ArenaStep::SwitchToCharacter => {
            assert!(
                menu.is_on(MenuTab::Equipment),
                "Tab must reopen Equipment after the gear checks"
            );
            click(&mut commands.ecs, MenuTab::Character, &tabs);
            let batteries = inventory.count(ItemKind::Battery);
            assert!(batteries > 0);
            commands.ecs.trigger(DropRequest {
                key: inventory
                    .entries_of(ItemKind::Battery)
                    .next()
                    .expect("a battery stack to test the menu guard")
                    .key,
                quantity: 1,
            });
            *step = ArenaStep::CloseCharacter(batteries);
        }
        ArenaStep::CloseCharacter(batteries) => {
            assert!(menu.is_on(MenuTab::Character));
            assert!(
                texts.iter().any(|text| text.0 == "Level 1 | 35 / 70 XP"),
                "the Character tab must show XP from the arena worm"
            );
            assert_eq!(
                inventory.count(ItemKind::Battery),
                batteries,
                "a hidden Inventory tab must reject drop requests"
            );
            capture(&mut commands, "character-menu");
            keys.press(KeyCode::Tab);
            *step = ArenaStep::ReopenCharacter;
        }
        ArenaStep::ReopenCharacter => {
            assert!(!menu.is_open());
            keys.press(KeyCode::Tab);
            *step = ArenaStep::SelectQuestTab;
        }
        ArenaStep::SelectQuestTab => {
            assert!(menu.is_on(MenuTab::Character));
            click(&mut commands.ecs, MenuTab::Quest, &tabs);
            *step = ArenaStep::OpenJournal(transform.translation);
        }
        ArenaStep::OpenJournal(position) => {
            assert!(menu.is_on(MenuTab::Quest));
            assert!(!dialogue.is_open());
            assert_eq!(*state.get(), GameState::Playing);
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::KeyE);
            let (row, _) = rows
                .iter()
                .find(|(_, row)| row.id == LAST_LIGHT && row.status == QuestStatus::Active)
                .expect("The Last Light must have an active journal row");
            commands.ecs.trigger(inventory::pointer_click(row));
            *step = ArenaStep::SelectJournal(position);
        }
        ArenaStep::SelectJournal(position) => {
            assert_eq!(selection.selected(), Some(LAST_LIGHT));
            assert!(transform.translation.xz().distance(position.xz()) < 0.025);
            assert!(!dialogue.is_open());
            assert!(
                quest.is_tracked(LAST_LIGHT),
                "a fresh arena journal auto-tracks The Last Light"
            );
            assert!(
                toggles
                    .iter()
                    .any(|(_, toggle)| toggle.id == LAST_LIGHT && toggle.tracked),
                "the active row's checkbox must show The Last Light as tracked"
            );
            capture(&mut commands, "quest-log");
            *step = ArenaStep::ToggleJournalCheckboxOff;
        }
        ArenaStep::ToggleJournalCheckboxOff => {
            click_journal_toggle(toggles, &mut commands);
            *step = ArenaStep::VerifyJournalCheckboxOff;
        }
        ArenaStep::VerifyJournalCheckboxOff => {
            assert!(
                !quest.is_tracked(LAST_LIGHT),
                "clicking the checkbox must untrack The Last Light"
            );
            assert!(
                toggles
                    .iter()
                    .all(|(_, toggle)| !(toggle.id == LAST_LIGHT && toggle.tracked)),
                "the checkbox must show The Last Light as untracked"
            );
            assert_eq!(
                selection.selected(),
                Some(LAST_LIGHT),
                "toggling tracking must not change the displayed details"
            );
            capture(&mut commands, "quest-log-untracked");
            *step = ArenaStep::ToggleJournalCheckboxOn;
        }
        ArenaStep::ToggleJournalCheckboxOn => {
            click_journal_toggle(toggles, &mut commands);
            *step = ArenaStep::VerifyJournalCheckboxOn;
        }
        ArenaStep::VerifyJournalCheckboxOn => {
            assert!(quest.is_tracked(LAST_LIGHT));
            assert!(
                toggles
                    .iter()
                    .any(|(_, toggle)| toggle.id == LAST_LIGHT && toggle.tracked),
                "clicking the checkbox again must retrack The Last Light"
            );
            assert_eq!(selection.selected(), Some(LAST_LIGHT));
            keys.press(KeyCode::Escape);
            keys.press(KeyCode::KeyE);
            *step = ArenaStep::CloseJournal;
        }
        ArenaStep::CloseJournal => {
            assert!(!menu.is_open());
            assert_eq!(*state.get(), GameState::Playing);
            assert!(!dialogue.is_open());
            *step = ArenaStep::Quest;
        }
        _ => {}
    }
}

/// Click The Last Light's tracking checkbox through the real observer path.
fn click_journal_toggle(
    toggles: &Query<(Entity, &QuestTrackToggle)>,
    commands: &mut SmokeCommands,
) {
    let (toggle, _) = toggles
        .iter()
        .find(|(_, toggle)| toggle.id == LAST_LIGHT)
        .expect("The Last Light must have a tracking checkbox");
    commands.ecs.trigger(inventory::pointer_click(toggle));
}

fn check_beacon_quest(
    inventory: &Inventory,
    items: &Items,
    ui: Res<InventoryUiState>,
    mut step: ResMut<ArenaStep>,
    mut core_checked: Local<bool>,
    fixed: Res<Time<Fixed>>,
    state: Res<State<GameState>>,
    quest: Res<QuestJournal>,
    dialogue: Res<Dialogue>,
    nearby: Res<Nearby>,
    menu: Res<PlayerMenu>,
    targets: Query<
        (Option<&Target>, &Transform),
        (Without<Player>, Or<(With<Target>, With<Speaker>)>),
    >,
    beacon: Query<&PointLight, With<Beacon>>,
    layout: Res<WorldLayout>,
    captures: Query<(), With<Screenshot>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    mut transform: Mut<Transform>,
    controller: &Player,
    click_action: impl Fn(&mut Commands, InventoryAction),
    preview_views: &PreviewViews,
    ui_context: Option<(Entity, Entity)>,
) {
    match *step {
        ArenaStep::Quest if *state.get() == GameState::Playing => {
            if dialogue.is_open() {
                keys.press(
                    if matches!(
                        dialogue.screen(),
                        Some(Screen::Conversation {
                            page: Page::Topics,
                            ..
                        })
                    ) {
                        KeyCode::Enter
                    } else {
                        KeyCode::Escape
                    },
                );
                return;
            }
            if quest.is_complete(LAST_LIGHT) {
                assert_eq!(inventory.count(ItemKind::BeaconCore), 0);
                assert!(
                    beacon.single().is_ok_and(|light| light.intensity > 0.0),
                    "turning in the core must light the beacon"
                );
                let beacon_capture = capture(&mut commands, "beacon");
                *step = if commands.screenshots.0 {
                    ArenaStep::FrameLevelUp(beacon_capture)
                } else {
                    ArenaStep::Fall(beacon_capture)
                };
                return;
            }
            if quest.expects_fact(crate::quest::FactId::new("returned_beacon_core"))
                && !*core_checked
            {
                assert_eq!(inventory.count(ItemKind::BeaconCore), 1);
                keys.press(KeyCode::KeyI);
                *step = ArenaStep::SelectCore;
                return;
            }
            let target = if quest.expects(QuestAction::RecoveredCore) {
                Some(Target::Core)
            } else {
                None
            };
            let interaction = target.map_or(InteractionTarget::Talk, InteractionTarget::Quest);
            if nearby.0.is_some_and(|(_, nearby)| nearby == interaction) {
                keys.press(KeyCode::KeyE);
            } else {
                let (_, destination) = targets
                    .iter()
                    .find(|(current, _)| current.copied() == target)
                    .expect("the active quest target must have a world entity");
                walk(
                    &mut keys,
                    &mut orbit,
                    transform.translation,
                    destination.translation,
                );
            }
        }
        ArenaStep::SelectCore if menu.is_on(MenuTab::Inventory) => {
            let item = ItemKind::BeaconCore;
            let key = inventory
                .entries_of(item)
                .next()
                .expect("the carried Core")
                .key;
            click_action(
                &mut commands.ecs,
                InventoryAction::Select(InventoryRow::Bag(item, key)),
            );
            *step = ArenaStep::CheckCore;
        }
        ArenaStep::CheckCore => {
            assert_eq!(ui.selected_item(), Some(ItemKind::BeaconCore));
            assert_eq!(
                ui.amount(items, inventory),
                None,
                "the core must be protected in inventory"
            );
            keys.press(KeyCode::KeyE);
            *step = ArenaStep::CheckCorePreview;
        }
        ArenaStep::CheckCorePreview => {
            assert!(ui.popup_is_open(), "Menu Action must open the core popup");
            let (_, camera) = ui_context.expect("inventory smoke supplies the world camera");
            assert_preview_visible(preview_views, camera);
            keys.press(KeyCode::Escape);
            *step = ArenaStep::CheckCorePreviewClosed;
        }
        ArenaStep::CheckCorePreviewClosed => {
            assert!(menu.is_on(MenuTab::Inventory));
            assert!(!ui.popup_is_open());
            *step = ArenaStep::TryCoreDrop(capture(&mut commands, "quest-inventory"));
        }
        ArenaStep::TryCoreDrop(capture) if captures.get(capture).is_err() => {
            click_action(&mut commands.ecs, InventoryAction::Drop);
            *step = ArenaStep::CloseCore;
        }
        ArenaStep::CloseCore => {
            assert!(
                !ui.drop_is_open(),
                "a protected item cannot open the drop prompt"
            );
            assert_eq!(inventory.count(ItemKind::BeaconCore), 1);
            *core_checked = true;
            keys.press(KeyCode::KeyI);
            *step = ArenaStep::Quest;
        }
        ArenaStep::FrameLevelUp(beacon_capture) if captures.get(beacon_capture).is_err() => {
            const LEVEL_UP_VIEW_TURN_RADIANS: f32 = 2.1;
            orbit.yaw += LEVEL_UP_VIEW_TURN_RADIANS;
            *step = ArenaStep::CaptureLevelUp(fixed.elapsed());
        }
        ArenaStep::CaptureLevelUp(started) => {
            // Let the camera settle and the sparks rise before reading back the frame.
            const LEVEL_UP_CAPTURE_DELAY: Duration = Duration::from_millis(320);
            if fixed.elapsed().saturating_sub(started) >= LEVEL_UP_CAPTURE_DELAY {
                *step = ArenaStep::Fall(capture(&mut commands, "level-up"));
            }
        }
        ArenaStep::Fall(capture) if captures.get(capture).is_err() => {
            transform.translation.y = -20.0;
            *step = ArenaStep::Recover;
        }
        ArenaStep::Recover
            if controller.grounded && transform.translation.distance(layout.start()) < 0.1 =>
        {
            assert!(quest.is_complete(LAST_LIGHT));
            assert_eq!(inventory.count(ItemKind::BeaconCore), 0);
            *step = ArenaStep::CollectBoulder(1);
        }
        _ => {}
    }
}

fn check_carrying_limits(
    run: Res<SmokeRun>,
    inventory: &Inventory,
    items: Res<Items>,
    mut step: ResMut<ArenaStep>,
    fixed: Res<Time<Fixed>>,
    state: Res<State<GameState>>,
    nearby: Res<Nearby>,
    equipment: PlayerRead<Equipment>,
    menu: Res<PlayerMenu>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    mut exit: MessageWriter<AppExit>,
    transform: Mut<Transform>,
    controller: &Player,
    dodge: &Dodge,
    limits: &CarryLimits,
) {
    match *step {
        ArenaStep::CollectBoulder(count) => {
            if inventory.count(ItemKind::LargeBoulder) == count {
                *step = ArenaStep::CheckBurden {
                    count,
                    after_drop: false,
                    position: transform.translation,
                    started: fixed.elapsed(),
                };
            } else if matches!(nearby.0, Some((_, InteractionTarget::Pickup(pickup))) if pickup.item == ItemKind::LargeBoulder)
            {
                keys.press(KeyCode::KeyE);
            } else {
                walk(
                    &mut keys,
                    &mut orbit,
                    transform.translation,
                    ARENA_BOULDER_SITES
                        [usize::try_from(count).expect("arena boulder count fits in usize") - 1],
                );
            }
        }
        ArenaStep::CheckBurden {
            count,
            after_drop,
            position,
            started,
        } if *state.get() == GameState::Playing => {
            orbit.yaw = 0.0;
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
            if count > 0 {
                keys.press(KeyCode::Space);
                keys.press(DODGE_KEY);
            }
            if fixed.elapsed() - started >= fixed.timestep() * 10 {
                let weight_hg = inventory.carried_weight_hg(&equipment, &items);
                let travel = transform.translation - position;
                match count {
                    2 => {
                        assert!(
                            !limits.allows_movement(weight_hg) && travel.length() < 0.02,
                            "the severe load must prevent movement, load {weight_hg} hg, travel {travel:?}"
                        );
                        keys.press(KeyCode::KeyI);
                        *step = ArenaStep::DropBoulder(1);
                    }
                    1 => {
                        assert!(
                            !limits.within_capacity(weight_hg)
                                && limits.allows_movement(weight_hg)
                                && travel.z < -0.2,
                            "the moderate load must allow walking, load {weight_hg} hg, travel {travel:?}"
                        );
                        assert!(
                            controller.pace == Pace::Walk && controller.grounded && !dodge.active(),
                            "a load above capacity must prevent sprinting, jumping and dodging"
                        );
                        if !after_drop {
                            *step = ArenaStep::CollectBoulder(2);
                        } else {
                            keys.press(KeyCode::KeyI);
                            *step = ArenaStep::DropBoulder(0);
                        }
                    }
                    _ => {
                        assert!(
                            controller.pace == Pace::Sprint && travel.z < -0.4,
                            "dropping the boulders must restore sprinting"
                        );
                        info!(
                            "SMOKE PASS: arena gameplay and carrying limits verified in {:.2}s",
                            run.0.elapsed().as_secs_f64()
                        );
                        exit.write(AppExit::Success);
                    }
                }
            }
        }
        ArenaStep::DropBoulder(remaining) if menu.is_on(MenuTab::Inventory) => {
            commands.ecs.trigger(DropRequest {
                key: inventory
                    .entries_of(ItemKind::LargeBoulder)
                    .next()
                    .expect("carried boulder")
                    .key,
                quantity: 1,
            });
            *step = ArenaStep::ResumeAfterDrop(remaining);
        }
        ArenaStep::ResumeAfterDrop(remaining) => {
            assert_eq!(
                inventory.count(ItemKind::LargeBoulder),
                remaining,
                "the overloaded player must still be able to drop a boulder"
            );
            keys.press(KeyCode::KeyI);
            *step = ArenaStep::CheckBurden {
                count: remaining,
                after_drop: true,
                position: transform.translation,
                started: fixed.elapsed(),
            };
        }
        _ => {}
    }
}

fn check_arena_wall(players: Query<&Collider, With<Player>>, mover: MoveAndSlide) {
    let capsule = players
        .single()
        .expect("arena collision check requires one player capsule");
    let position = mover
        .move_and_slide(
            capsule,
            ARENA_WALL + Vec3::new(0.0, -0.085, -2.0),
            Quat::IDENTITY,
            Vec3::Z * 5.0,
            Duration::from_secs(1),
            &MoveAndSlideConfig::default(),
            &SpatialQueryFilter::default(),
            |_| MoveAndSlideHitResponse::Accept,
        )
        .position;
    assert!(
        (0.45..0.65).contains(&(ARENA_WALL.z - position.z)),
        "the movement capsule must approach and stop at the arena wall, position {position:?}"
    );
    info!("ARENA COLLISION PASS: wall stops the character capsule");
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn watchdog_uses_virtual_budget_and_wall_backstop() {
        let before = TIMEOUT - Duration::from_nanos(1);
        let wall_backstop = Duration::from_mins(30);
        assert_eq!(
            expired_budget(before, DEFAULT_WALL_BACKSTOP, wall_backstop, TIMEOUT),
            None
        );
        assert_eq!(
            expired_budget(TIMEOUT, TIMEOUT, wall_backstop, TIMEOUT),
            Some("virtual")
        );
        assert_eq!(
            expired_budget(before, wall_backstop, wall_backstop, TIMEOUT),
            Some("wall-clock")
        );
    }

    #[test]
    fn disabled_capture_returns_a_resolved_handle_without_spawning() {
        let mut world = World::new();
        world.insert_resource(SmokeScreenshots(false));
        let handle = world
            .run_system_once(|mut commands: SmokeCommands| capture(&mut commands, "disabled"))
            .expect("the world supplies the smoke screenshot settings");

        assert!(world.get_entity(handle).is_err());
        assert_eq!(world.query::<&Screenshot>().iter(&world).count(), 0);
    }
}
