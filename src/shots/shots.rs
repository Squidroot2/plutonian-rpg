use super::{arbitrary, cast, crafting, inn_cellar, map, power_cavern, quest_hud, worm_nest};

use crate::{
    CombatAudio, GameState, add_desktop_rendering, add_game_plugins,
    camera::{FollowCamera, Orbit},
    cave::CHAMBER_FLOOR_Y,
    content::{BackgroundId, Backgrounds, Locations},
    dialogue::Dialogue,
    interaction::{InteractionTarget, Nearby},
    loading::LoadStatus,
    player::{Dodge, PLAYER_GROUND_OFFSET, Player},
    save::{SavePlugin, SaveSlot},
    smoke::{SmokeInputPlugin, inventory::click},
    terrain::walkable_height,
    ui::{
        menu_ui::{MenuTab, PlayerMenu},
        title::{
            TitleBackdrop, TitleInput,
            profession::{ProfessionIllustration, ProfessionPicker},
        },
    },
    world::{Area, SmokeRun, WorldLayout},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    render::{
        RenderPlugin,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    time::TimeUpdateStrategy,
    window::{WindowMode, WindowResizeConstraints},
    winit::WinitSettings,
};
use std::{
    ffi::OsString,
    fmt::Display,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const USAGE: &str = "Usage: plutonian-shots [--map | --cast | --crafting | --worm-nest | --power-cavern | --quest-hud | --view <spec>...] --out <dir>\n\
    --map   Capture only the Map tab: map-fresh.png, map-partly-explored.png, map-relay-loaded.png.\n\
    --cast  Capture Crystal Bolt: cast-before-release.png, cast-release.png, cast-in-flight.png.\n\
    --crafting  Check and capture the crafting station and cooking pot menus.\n\
    --worm-nest Capture the Worm Nest surface entrance and staged interior rooms.\n\
    --inn-cellar Capture the Crossing Inn storeroom and staged cellar infestation sequence.\n\
    --power-cavern Capture the power-core cavern entrance and plinth under game lighting.\n\
    --quest-hud Capture the tracked quest HUD: three quest/objective title pairs with the XP notice and top-right FPS counter.\n\
    --view <spec>  Capture one Surface spot per flag, e.g. --view \"file=bat-cave.png;spot=-24,200;bearing=90;pitch=0\".\n\
        spec fields are ';'-separated key=value: file=<name.png>;spot=<x,z>; plus exactly one of look=<x,z> or bearing=<degrees>.\n\
        Optional: pitch=<degrees> (default 6), distance=<metres> (default 7.5), settle=<seconds> (default settled frames), probe_y=<metres> (default 3.0; lower inside roofed interiors, higher on elevated ledges).";
const SHOT_WIDTH: u32 = 1280;
const SHOT_HEIGHT: u32 = 800;
pub(super) const FRAME_STEP: Duration = Duration::from_millis(20);
const TITLE_SETTLE_DELAY: Duration = Duration::from_millis(250);
pub(super) const SETTLE_FRAMES: u8 = 4;
const WALL_TIMEOUT: Duration = Duration::from_mins(5);

const PLAYER_NAME: &str = "Plutonian";
const TENT_BED_POS: Vec3 = Vec3::new(9.45, -0.12, -4.40);
pub(super) const COURTYARD_SPOT: Vec3 = Vec3::new(3.8, 4.0, -4.5);
pub(super) const COURTYARD_LOOK_TARGET: Vec3 = Vec3::new(0.0, 2.5, 5.0);
const NEMI_APPROACH_SPOT: Vec3 = Vec3::new(4.3, 4.0, -1.0);
const CAVERN_CHAMBER_SPOT: Vec3 = Vec3::new(6.4, CHAMBER_FLOOR_Y + 3.0, 130.0);
const CAVERN_LOOK_TARGET: Vec3 = Vec3::new(4.6, CHAMBER_FLOOR_Y + 1.5, 124.4);

#[derive(Resource)]
pub(super) struct OutputDir(pub(super) PathBuf);

#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
enum ShotSuite {
    #[default]
    Documentation,
    Map,
    Cast,
    Crafting,
    WormNest,
    InnCellar,
    PowerCavern,
    QuestHud,
    Arbitrary,
}

#[derive(Debug, PartialEq)]
struct ShotOptions {
    out_dir: PathBuf,
    suite: ShotSuite,
    views: Vec<arbitrary::ArbitraryView>,
}

#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShotStep {
    #[default]
    TitleReady,
    WaitTitleCapture(Entity),
    OpenNameEntry,
    SubmitName,
    ConfirmProfession,
    WaitProfessionCapture(Entity),
    WaitPlaying,
    SettleTent(u8),
    WaitTentCapture(Entity),
    SettleCourtyard(u8),
    WaitCourtyardCapture(Entity),
    ApproachNemi(u8),
    WaitNemiDialogue,
    SettleNemiDialogue(u8),
    WaitNemiDialogueCapture(Entity),
    CloseNemiDialogue,
    OpenPlayerMenu,
    SettleCharacterMenu(u8),
    WaitCharacterMenuCapture(Entity),
    CloseCharacterMenu,
    SettleCavern(u8),
    WaitCavernCapture(Entity),
    SettleLookout(u8),
    WaitLookoutCapture(Entity),
    SettleLight(u8),
    WaitLightCapture(Entity),
    SettleAuditor(u8),
    WaitAuditorCapture(Entity),
    CloseAuditor,
    SettleTrail(u8),
    WaitTrailCapture(Entity),
    SettleInn(u8),
    WaitInnCapture(Entity),
    SettleCommonRoom(u8),
    WaitCommonRoomCapture(Entity),
    SettleApproach(usize, u8),
    WaitApproachCapture(usize, Entity),
    OpenMap(map::View),
    SettleMap(map::View, u8),
    WaitMapCapture(map::View, Entity),
    Cast(cast::Step),
    Crafting(crafting::Step),
    WormNest(worm_nest::Step),
    InnCellar(inn_cellar::Step),
    PowerCavern(power_cavern::Step),
    QuestHud(quest_hud::Step),
    Arbitrary(arbitrary::Step),
}

/// Capture scripted desktop screenshots for documentation and README assets.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<AppExit, String> {
    let Some(ShotOptions {
        out_dir,
        suite,
        views,
    }) = parse_args(args)?
    else {
        println!("{USAGE}");
        return Ok(AppExit::Success);
    };
    fs::create_dir_all(&out_dir)
        .map_err(|error| format!("Could not create {}: {error}", out_dir.display()))?;
    println!("Resolution: {SHOT_WIDTH}x{SHOT_HEIGHT}");

    let mut app = App::new();
    add_desktop_rendering(
        &mut app,
        Window {
            title: "The Plutonian — Shots".into(),
            resolution: (SHOT_WIDTH, SHOT_HEIGHT).into(),
            mode: WindowMode::Windowed,
            resizable: false,
            resize_constraints: WindowResizeConstraints {
                min_width: 1280.0,
                min_height: 800.0,
                max_width: 1280.0,
                max_height: 800.0,
            },
            ..default()
        },
        RenderPlugin {
            synchronous_pipeline_compilation: true,
            ..default()
        },
    );
    app.insert_state(GameState::Boot);
    add_game_plugins(
        &mut app,
        SavePlugin {
            smoke: true,
            directory: None,
        },
        None,
        CombatAudio::Enabled,
        false,
        None,
    );
    // The quest HUD capture needs the FPS counter visible top-right,
    // so it is the one suite that does not hide it.
    if suite != ShotSuite::Documentation && suite != ShotSuite::QuestHud {
        crate::ui::settings::hide_fps_for_capture(&mut app);
    }
    if suite == ShotSuite::Cast {
        app.insert_resource(WinitSettings::continuous());
    }
    if suite == ShotSuite::Crafting {
        app.add_systems(
            PreUpdate,
            crafting::drive.after(InputSystems).before(crate::ui::pause),
        );
    }
    let _checkpoint = if suite == ShotSuite::Map {
        Some(map::stage_checkpoint(app.world().resource::<SaveSlot>())?)
    } else {
        None
    };
    app.add_plugins(SmokeInputPlugin)
        .insert_resource(OutputDir(out_dir))
        .insert_resource(arbitrary::ArbitraryViews(views))
        .insert_resource(suite)
        .insert_resource(SmokeRun(Instant::now()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME_STEP))
        .init_resource::<ShotStep>()
        .add_systems(Update, watchdog)
        .add_systems(
            PreUpdate,
            drive_title
                .after(InputSystems)
                .before(TitleInput)
                .run_if(in_state(GameState::Title)),
        )
        .add_systems(
            PreUpdate,
            (
                drive_world.run_if(resource_equals(ShotSuite::Documentation)),
                map::drive.run_if(resource_equals(ShotSuite::Map)),
                cast::drive_input.run_if(resource_equals(ShotSuite::Cast)),
                worm_nest::drive.run_if(resource_equals(ShotSuite::WormNest)),
                inn_cellar::drive.run_if(resource_equals(ShotSuite::InnCellar)),
                power_cavern::drive.run_if(resource_equals(ShotSuite::PowerCavern)),
                quest_hud::drive.run_if(resource_equals(ShotSuite::QuestHud)),
                arbitrary::drive.run_if(resource_equals(ShotSuite::Arbitrary)),
            )
                .after(InputSystems)
                .before(crate::player::input)
                .before(crate::ui::pause)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            PostUpdate,
            cast::drive_captures
                .run_if(resource_equals(ShotSuite::Cast))
                .run_if(in_state(GameState::Playing)),
        );

    Ok(app.run())
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Option<ShotOptions>, String> {
    let mut out_dir: Option<PathBuf> = None;
    let mut suite = ShotSuite::default();
    let mut views: Vec<arbitrary::ArbitraryView> = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(None);
        } else if arg == "--map"
            || arg == "--cast"
            || arg == "--crafting"
            || arg == "--worm-nest"
            || arg == "--inn-cellar"
            || arg == "--power-cavern"
            || arg == "--quest-hud"
        {
            let requested = match arg.to_str() {
                Some("--map") => ShotSuite::Map,
                Some("--cast") => ShotSuite::Cast,
                Some("--worm-nest") => ShotSuite::WormNest,
                Some("--inn-cellar") => ShotSuite::InnCellar,
                Some("--power-cavern") => ShotSuite::PowerCavern,
                Some("--quest-hud") => ShotSuite::QuestHud,
                _ => ShotSuite::Crafting,
            };
            if suite != ShotSuite::Documentation && suite != requested {
                return Err(format!("Select one screenshot suite\n{USAGE}"));
            }
            suite = requested;
        } else if arg == "--view" {
            if suite != ShotSuite::Documentation && suite != ShotSuite::Arbitrary {
                return Err(format!("Select one screenshot suite\n{USAGE}"));
            }
            suite = ShotSuite::Arbitrary;
            let spec = args
                .next()
                .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
                .ok_or("--view requires a view specification")?;
            let spec = spec.to_str().ok_or_else(|| {
                format!(
                    "--view {} is not valid UTF-8\n{USAGE}",
                    spec.to_string_lossy()
                )
            })?;
            let view = arbitrary::parse_view(spec)?;
            // On Windows the two captures would land on the same file
            // even when their names differ only by case.
            let duplicate = views.iter().any(|existing| {
                existing.file == view.file
                    || (cfg!(windows) && existing.file.eq_ignore_ascii_case(&view.file))
            });
            if duplicate {
                return Err(format!(
                    "Invalid --view '{spec}': duplicate output file '{}'",
                    view.file
                ));
            }
            views.push(view);
        } else if arg == "--out" {
            let value = args
                .next()
                .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
                .ok_or("--out requires a non-empty directory path")?;
            out_dir = Some(PathBuf::from(value));
        } else {
            return Err(format!(
                "Unknown argument: {}\n{USAGE}",
                arg.to_string_lossy()
            ));
        }
    }
    out_dir
        .map(|out_dir| {
            Some(ShotOptions {
                out_dir,
                suite,
                views,
            })
        })
        .ok_or_else(|| format!("--out is required\n{USAGE}"))
}

pub(super) fn capture_to(commands: &mut Commands, out_dir: &Path, filename: &str) -> Entity {
    let path = out_dir.join(filename);
    commands
        .spawn(Screenshot::primary_window())
        .observe(
            move |capture: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                let result = capture
                    .image
                    .clone()
                    .try_into_dynamic()
                    .map_err(|error| error.to_string())
                    .and_then(|image| {
                        image
                            .into_rgb8()
                            .save(&path)
                            .map_err(|error| error.to_string())
                    });
                match result {
                    Ok(()) => println!("{}", path.display()),
                    Err(error) => fail(
                        &mut exit,
                        format_args!("Could not save {}: {error}", path.display()),
                    ),
                }
            },
        )
        .id()
}

#[derive(SystemParam)]
struct TitleImages<'w, 's> {
    backdrop: Query<'w, 's, &'static ImageNode, With<TitleBackdrop>>,
    illustrations: Query<'w, 's, &'static ImageNode, With<ProfessionIllustration>>,
    assets: Res<'w, Assets<Image>>,
}

fn drive_title(
    images: TitleImages,
    captures: Query<(), With<Screenshot>>,
    time: Res<Time>,
    suite: Res<ShotSuite>,
    profession: Res<ProfessionPicker>,
    backgrounds: Option<Res<Backgrounds>>,
    out_dir: Res<OutputDir>,
    mut step: ResMut<ShotStep>,
    mut ready_at: Local<Option<Duration>>,
    mut name_ready_at: Local<Option<Duration>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: Commands,
    windows: Query<Entity, With<Window>>,
    mut keyboard: MessageWriter<KeyboardInput>,
    mut exit: MessageWriter<AppExit>,
) {
    match *step {
        ShotStep::TitleReady => {
            if images
                .backdrop
                .single()
                .is_ok_and(|node| images.assets.contains(&node.image))
            {
                let start = *ready_at.get_or_insert(time.elapsed());
                if time.elapsed() - start >= TITLE_SETTLE_DELAY {
                    *step = match *suite {
                        ShotSuite::Documentation => {
                            let entity = capture_to(&mut commands, &out_dir.0, "title.png");
                            ShotStep::WaitTitleCapture(entity)
                        }
                        ShotSuite::Map
                        | ShotSuite::Cast
                        | ShotSuite::Crafting
                        | ShotSuite::WormNest
                        | ShotSuite::InnCellar
                        | ShotSuite::PowerCavern
                        | ShotSuite::QuestHud
                        | ShotSuite::Arbitrary => {
                            keys.press(KeyCode::Enter);
                            ShotStep::OpenNameEntry
                        }
                    };
                }
            }
        }
        ShotStep::WaitTitleCapture(entity) => {
            if captures.get(entity).is_err() {
                keys.press(KeyCode::Enter);
                *step = ShotStep::OpenNameEntry;
            }
        }
        ShotStep::OpenNameEntry => {
            keys.release(KeyCode::Enter);
            let start = *name_ready_at.get_or_insert(time.elapsed());
            if time.elapsed() - start >= TITLE_SETTLE_DELAY
                && let Ok(window) = windows.single()
            {
                for state in [ButtonState::Pressed, ButtonState::Released] {
                    keyboard.write(KeyboardInput {
                        key_code: KeyCode::KeyP,
                        logical_key: Key::Character(PLAYER_NAME.into()),
                        state,
                        text: (state == ButtonState::Pressed).then(|| PLAYER_NAME.into()),
                        repeat: false,
                        window,
                    });
                }
                *step = ShotStep::SubmitName;
            }
        }
        ShotStep::SubmitName => {
            if let Ok(window) = windows.single() {
                for state in [ButtonState::Pressed, ButtonState::Released] {
                    keyboard.write(KeyboardInput {
                        key_code: KeyCode::Enter,
                        logical_key: Key::Enter,
                        state,
                        text: None,
                        repeat: false,
                        window,
                    });
                }
                *step = ShotStep::ConfirmProfession;
            }
        }
        ShotStep::ConfirmProfession if profession.is_open() => {
            if *suite == ShotSuite::Documentation {
                if !images.illustrations.is_empty()
                    && images
                        .illustrations
                        .iter()
                        .all(|node| images.assets.contains(&node.image))
                {
                    let entity = capture_to(&mut commands, &out_dir.0, "profession.png");
                    *step = ShotStep::WaitProfessionCapture(entity);
                }
                return;
            }
            if *suite == ShotSuite::Cast
                && !select_mystic(&profession, backgrounds, &mut keys, &mut exit)
            {
                return;
            }
            keys.press(KeyCode::Enter);
            *step = ShotStep::WaitPlaying;
        }
        ShotStep::WaitProfessionCapture(entity) if !captures.contains(entity) => {
            keys.press(KeyCode::Enter);
            *step = ShotStep::WaitPlaying;
        }
        _ => {}
    }
}

fn select_mystic(
    profession: &ProfessionPicker,
    backgrounds: Option<Res<Backgrounds>>,
    keys: &mut ButtonInput<KeyCode>,
    exit: &mut MessageWriter<AppExit>,
) -> bool {
    let Some(mystic) =
        backgrounds.and_then(|catalog| catalog.ordered().position(|id| id == BackgroundId::Mystic))
    else {
        fail(
            exit,
            "Cast capture could not find Mystic in the profession picker",
        );
        return false;
    };
    keys.release(KeyCode::ArrowDown);
    if profession.selected() == mystic {
        return true;
    }
    keys.press(KeyCode::ArrowDown);
    false
}

#[derive(SystemParam)]
struct WorldDrive<'w, 's> {
    out_dir: Res<'w, OutputDir>,
    step: ResMut<'w, ShotStep>,
    orbit: ResMut<'w, Orbit>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    dialogue: Res<'w, Dialogue>,
    notice: Res<'w, crate::experience::ExperienceNotice>,
    level_banners: Query<'w, 's, (), With<crate::level_up::LevelBanner>>,
    nearby: Res<'w, Nearby>,
    menu: Res<'w, PlayerMenu>,
    spatial: SpatialQuery<'w, 's>,
    locations: Res<'w, Locations>,
    tabs: Query<'w, 's, (Entity, &'static MenuTab)>,
    windows: Query<'w, 's, Entity, With<Window>>,
    cameras: Query<'w, 's, (Entity, &'static mut Projection), With<FollowCamera>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Transform,
            &'static mut Player,
            &'static mut Dodge,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive_world(mut drive: WorldDrive) {
    let Ok((player_entity, mut transform, mut player, mut dodge)) = drive.player.single_mut()
    else {
        return;
    };
    let filter = SpatialQueryFilter::from_excluded_entities([player_entity]);
    match *drive.step {
        ShotStep::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            let delta = TENT_BED_POS - transform.translation;
            drive.orbit.yaw = (-delta.x).atan2(-delta.z) + 0.35;
            drive.orbit.pitch = 0.28;
            drive.orbit.distance = 3.2;
            *drive.step = ShotStep::SettleTent(SETTLE_FRAMES);
        }
        ShotStep::SettleTent(remaining) => {
            settle_or_capture(
                &mut drive,
                remaining,
                "tent-bed.png",
                ShotStep::SettleTent,
                ShotStep::WaitTentCapture,
            );
        }
        ShotStep::WaitTentCapture(entity) if drive.captures.get(entity).is_err() => {
            place_player(
                &drive.spatial,
                &filter,
                &mut player,
                &mut dodge,
                &mut transform,
                &mut drive.orbit,
                Area::Surface,
                COURTYARD_SPOT,
                COURTYARD_LOOK_TARGET,
                0.14,
                5.5,
            );
            *drive.step = ShotStep::SettleCourtyard(SETTLE_FRAMES);
        }
        ShotStep::SettleCourtyard(remaining) => {
            settle_or_capture(
                &mut drive,
                remaining,
                "nivalis-courtyard.png",
                ShotStep::SettleCourtyard,
                ShotStep::WaitCourtyardCapture,
            );
        }
        ShotStep::WaitCourtyardCapture(entity) if drive.captures.get(entity).is_err() => {
            let nemi = WorldLayout::Campaign.keeper();
            place_player(
                &drive.spatial,
                &filter,
                &mut player,
                &mut dodge,
                &mut transform,
                &mut drive.orbit,
                Area::Surface,
                NEMI_APPROACH_SPOT,
                nemi,
                0.18,
                3.8,
            );
            drive.orbit.yaw += 0.30;
            *drive.step = ShotStep::ApproachNemi(SETTLE_FRAMES);
        }
        ShotStep::CloseCharacterMenu => {
            drive.keys.release(KeyCode::Tab);
            if !drive.menu.is_open() {
                place_player(
                    &drive.spatial,
                    &filter,
                    &mut player,
                    &mut dodge,
                    &mut transform,
                    &mut drive.orbit,
                    Area::Surface,
                    CAVERN_CHAMBER_SPOT,
                    CAVERN_LOOK_TARGET,
                    0.22,
                    5.0,
                );
                assert_eq!(
                    drive
                        .locations
                        .hud_label(Area::Surface, transform.translation),
                    "HUSHCAP CAVERNS"
                );
                *drive.step = ShotStep::SettleCavern(SETTLE_FRAMES);
            }
        }
        ShotStep::SettleCavern(remaining) => {
            settle_or_capture(
                &mut drive,
                remaining,
                "hushcap-caverns.png",
                ShotStep::SettleCavern,
                ShotStep::WaitCavernCapture,
            );
        }
        _ => drive_landscapes(&mut drive),
    }
}

// Road to the overlook, then the Bat Cave from the wagon track through the vault.
const APPROACH_VIEWS: [(&str, f32, f32, f32, f32); 7] = [
    ("overlook-rim.png", -57.705, 50.127, 291.0, 0.12),
    ("overlook-fins.png", -66.671, 61.612, 314.0, 0.12),
    ("overlook-spur.png", -105.668, 77.450, 347.0, 0.12),
    ("overlook-waystone.png", -107.5, 89.0, 195.0, 0.12),
    ("bat-cave-road.png", -53.0, 205.0, 75.0, 0.08),
    ("bat-cave-threshold.png", -31.0, 200.0, 90.0, 0.05),
    ("bat-cave-chamber.png", -18.0, 200.0, 90.0, -0.08),
];

fn approach_view(drive: &mut WorldDrive, index: usize) -> (Vec3, Vec3, f32) {
    let (_, x, z, bearing, pitch) = APPROACH_VIEWS[index];
    let probe = Vec3::new(x, 3.0, z);
    let forward = Quat::from_rotation_y(-bearing.to_radians()) * Vec3::NEG_Z;
    *drive.step = ShotStep::SettleApproach(index, SETTLE_FRAMES);
    (probe, probe + forward * 10.0, pitch)
}

// Take this view last so the wider lens only affects the interior.
fn common_room_view(drive: &mut WorldDrive) -> (Vec3, Vec3, f32) {
    let (_, mut projection) = drive.cameras.single_mut().expect("one follow camera");
    if let Projection::Perspective(lens) = projection.as_mut() {
        lens.fov = 76_f32.to_radians();
    }
    *drive.step = ShotStep::SettleCommonRoom(SETTLE_FRAMES);
    (
        Vec3::new(-109.0, 0.5, 506.6),
        crate::crossing::INN_AUDITOR_POST,
        0.12,
    )
}

fn settle_approach(drive: &mut WorldDrive, index: usize, remaining: u8) {
    if drive.notice.text.is_some() || !drive.level_banners.is_empty() {
        return;
    }
    if remaining > 0 {
        *drive.step = ShotStep::SettleApproach(index, remaining - 1);
    } else {
        let entity = capture_to(
            &mut drive.commands,
            &drive.out_dir.0,
            APPROACH_VIEWS[index].0,
        );
        *drive.step = ShotStep::WaitApproachCapture(index, entity);
    }
}

fn drive_landscapes(drive: &mut WorldDrive) {
    let (probe, target, pitch) = match *drive.step {
        ShotStep::WaitCavernCapture(entity) if drive.captures.get(entity).is_err() => {
            *drive.step = ShotStep::SettleLookout(SETTLE_FRAMES);
            (
                Vec3::new(-117.0, 18.0, 70.0),
                Vec3::new(-114.0, 65.0, -100.0),
                -0.14,
            )
        }
        ShotStep::SettleLookout(remaining) => {
            if drive.notice.text.is_some() {
                return;
            }
            return settle_or_capture(
                drive,
                remaining,
                "charon-overlook.png",
                ShotStep::SettleLookout,
                ShotStep::WaitLookoutCapture,
            );
        }
        ShotStep::WaitLookoutCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.orbit.pitch = 0.22;
            *drive.step = ShotStep::SettleLight(SETTLE_FRAMES);
            return;
        }
        ShotStep::SettleLight(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "second-light.png",
                ShotStep::SettleLight,
                ShotStep::WaitLightCapture,
            );
        }
        ShotStep::WaitLightCapture(entity) if drive.captures.get(entity).is_err() => {
            if drive.dialogue.selected_topic() == Some(crate::quest::AUDITOR_MEETING) {
                *drive.step = ShotStep::SettleAuditor(SETTLE_FRAMES);
            }
            return;
        }
        ShotStep::SettleAuditor(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "auditor.png",
                ShotStep::SettleAuditor,
                ShotStep::WaitAuditorCapture,
            );
        }
        ShotStep::WaitAuditorCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.keys.press(KeyCode::Escape);
            *drive.step = ShotStep::CloseAuditor;
            return;
        }
        ShotStep::CloseAuditor => {
            drive.keys.release(KeyCode::Escape);
            if drive.dialogue.is_open() {
                return;
            }
            *drive.step = ShotStep::SettleTrail(SETTLE_FRAMES);
            (
                Vec3::new(2.5, 4.0, -26.0),
                Vec3::new(1.0, 2.0, -50.0),
                -0.045,
            )
        }
        ShotStep::SettleTrail(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "north-trail.png",
                ShotStep::SettleTrail,
                ShotStep::WaitTrailCapture,
            );
        }
        ShotStep::WaitTrailCapture(entity) if drive.captures.get(entity).is_err() => {
            let inn = drive
                .locations
                .locations
                .iter()
                .find(|location| location.id == crate::content::ContentId::new("inn"))
                .expect("shipped inn");
            let entrance = Vec3::from(inn.position);
            *drive.step = ShotStep::SettleInn(SETTLE_FRAMES);
            (entrance + Vec3::new(0.0, 4.0, -14.0), entrance, 0.08)
        }
        ShotStep::SettleInn(remaining) => {
            if drive.notice.text.is_some() {
                return;
            }
            return settle_or_capture(
                drive,
                remaining,
                "crossing-inn.png",
                ShotStep::SettleInn,
                ShotStep::WaitInnCapture,
            );
        }
        ShotStep::WaitInnCapture(entity) if drive.captures.get(entity).is_err() => {
            approach_view(drive, 0)
        }
        ShotStep::SettleCommonRoom(remaining) => {
            return settle_or_capture(
                drive,
                remaining,
                "inn-common-room.png",
                ShotStep::SettleCommonRoom,
                ShotStep::WaitCommonRoomCapture,
            );
        }
        ShotStep::WaitCommonRoomCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.exit.write(AppExit::Success);
            return;
        }
        ShotStep::SettleApproach(index, remaining) => {
            return settle_approach(drive, index, remaining);
        }
        ShotStep::WaitApproachCapture(index, entity) if drive.captures.get(entity).is_err() => {
            if index + 1 == APPROACH_VIEWS.len() {
                common_room_view(drive)
            } else {
                approach_view(drive, index + 1)
            }
        }
        _ => return drive_ui_steps(drive),
    };
    let Ok((entity, mut transform, mut player, mut dodge)) = drive.player.single_mut() else {
        return;
    };
    place_player(
        &drive.spatial,
        &SpatialQueryFilter::from_excluded_entities([entity]),
        &mut player,
        &mut dodge,
        &mut transform,
        &mut drive.orbit,
        Area::Surface,
        probe,
        target,
        pitch,
        7.5,
    );
}

fn settle_or_capture(
    drive: &mut WorldDrive,
    remaining: u8,
    filename: &str,
    next_settle: fn(u8) -> ShotStep,
    next_wait: fn(Entity) -> ShotStep,
) {
    if remaining > 0 {
        *drive.step = next_settle(remaining - 1);
    } else {
        let entity = capture_to(&mut drive.commands, &drive.out_dir.0, filename);
        *drive.step = next_wait(entity);
    }
}

fn drive_ui_steps(drive: &mut WorldDrive) {
    match *drive.step {
        ShotStep::ApproachNemi(remaining) => {
            if remaining > 0 {
                *drive.step = ShotStep::ApproachNemi(remaining - 1);
            } else if matches!(drive.nearby.0, Some((_, InteractionTarget::Talk))) {
                drive.keys.press(KeyCode::KeyE);
                *drive.step = ShotStep::WaitNemiDialogue;
            }
        }
        ShotStep::WaitNemiDialogue => {
            drive.keys.release(KeyCode::KeyE);
            if drive.dialogue.is_open() {
                *drive.step = ShotStep::SettleNemiDialogue(SETTLE_FRAMES);
            }
        }
        ShotStep::SettleNemiDialogue(remaining) => {
            if drive.dialogue.is_open() {
                settle_or_capture(
                    drive,
                    remaining,
                    "nemi-dialogue.png",
                    ShotStep::SettleNemiDialogue,
                    ShotStep::WaitNemiDialogueCapture,
                );
            }
        }
        ShotStep::WaitNemiDialogueCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.keys.press(KeyCode::Escape);
            *drive.step = ShotStep::CloseNemiDialogue;
        }
        ShotStep::CloseNemiDialogue => {
            drive.keys.release(KeyCode::Escape);
            if !drive.dialogue.is_open() {
                drive.keys.press(KeyCode::Tab);
                *drive.step = ShotStep::OpenPlayerMenu;
            }
        }
        ShotStep::OpenPlayerMenu => {
            drive.keys.release(KeyCode::Tab);
            if drive.menu.is_open()
                && let (Ok(window), Ok((camera, _))) =
                    (drive.windows.single(), drive.cameras.single())
            {
                click(
                    &mut drive.commands,
                    MenuTab::Character,
                    &drive.tabs,
                    window,
                    camera,
                );
                *drive.step = ShotStep::SettleCharacterMenu(SETTLE_FRAMES);
            }
        }
        ShotStep::SettleCharacterMenu(remaining) => {
            if drive.menu.is_on(MenuTab::Character) {
                settle_or_capture(
                    drive,
                    remaining,
                    "character-menu.png",
                    ShotStep::SettleCharacterMenu,
                    ShotStep::WaitCharacterMenuCapture,
                );
            }
        }
        ShotStep::WaitCharacterMenuCapture(entity) if drive.captures.get(entity).is_err() => {
            drive.keys.press(KeyCode::Tab);
            *drive.step = ShotStep::CloseCharacterMenu;
        }
        _ => {}
    }
}

pub(super) fn place_player(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    player: &mut Player,
    dodge: &mut Dodge,
    transform: &mut Transform,
    orbit: &mut Orbit,
    area: Area,
    probe: Vec3,
    look_target: Vec3,
    pitch: f32,
    distance: f32,
) {
    let ground = walkable_height(spatial, filter, probe, 12.0, 0.0)
        .unwrap_or_else(|| panic!("missing walkable ground below {probe}"));
    let pos = Vec3::new(probe.x, ground + PLAYER_GROUND_OFFSET, probe.z);
    player.respawn(dodge, transform, pos);
    player.area = area;
    let delta = look_target - pos;
    let yaw = (-delta.x).atan2(-delta.z);
    transform.rotation = Quat::from_rotation_y(yaw);
    orbit.yaw = yaw;
    orbit.pitch = pitch;
    orbit.distance = distance;
}

fn watchdog(
    run: Res<SmokeRun>,
    state: Res<State<GameState>>,
    status: Res<LoadStatus>,
    step: Res<ShotStep>,
    mut exit: MessageWriter<AppExit>,
) {
    if *state.get() == GameState::Failed {
        fail(
            &mut exit,
            format_args!("Shot harness asset loading failed: {:?}", status.error),
        );
        return;
    }
    if run.0.elapsed() >= WALL_TIMEOUT {
        fail(
            &mut exit,
            format_args!(
                "Shot harness timed out after {:?} in state {:?} at step {:?}",
                WALL_TIMEOUT,
                state.get(),
                *step
            ),
        );
    }
}

pub(super) fn fail(exit: &mut MessageWriter<AppExit>, error: impl Display) {
    error!("{error}");
    eprintln!("{error}");
    exit.write(AppExit::error());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_app::{base_app, finish_app, spawn_static_floor};
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn place_player_sets_the_requested_area() {
        let mut app = base_app(FRAME_STEP);
        spawn_static_floor(&mut app);
        finish_app(&mut app, 2);

        app.world_mut()
            .run_system_once(|spatial: SpatialQuery| {
                let mut player = Player::default();
                let mut dodge = Dodge::default();
                let mut transform = Transform::default();
                let mut orbit = Orbit::default();
                let filter = SpatialQueryFilter::default();
                let (pitch, distance) = (orbit.pitch, orbit.distance);

                for area in [Area::WormNest, Area::OldRelay, Area::Surface] {
                    place_player(
                        &spatial,
                        &filter,
                        &mut player,
                        &mut dodge,
                        &mut transform,
                        &mut orbit,
                        area,
                        Vec3::Y,
                        Vec3::NEG_Z,
                        pitch,
                        distance,
                    );
                    assert_eq!(player.area, area);
                }
            })
            .expect("the floor query system runs");
    }

    #[test]
    fn parse_args_requires_out_and_accepts_help() {
        assert!(parse_args([]).is_err());
        assert_eq!(parse_args(["--help".into()]), Ok(None));
        assert_eq!(
            parse_args(["--out".into(), "docs/images".into()]),
            Ok(Some(ShotOptions {
                out_dir: PathBuf::from("docs/images"),
                suite: ShotSuite::Documentation,
                views: Vec::new(),
            }))
        );
        assert!(parse_args(["--out".into()]).is_err());
        assert!(parse_args(["--unknown".into()]).is_err());
    }

    #[test]
    fn map_mode_is_opt_in_and_still_requires_an_output_directory() {
        assert!(parse_args(["--map".into()]).is_err());
        assert_eq!(
            parse_args(["--map".into(), "--out".into(), "map-shots".into()]),
            Ok(Some(ShotOptions {
                out_dir: PathBuf::from("map-shots"),
                suite: ShotSuite::Map,
                views: Vec::new(),
            }))
        );
    }

    #[test]
    fn cast_mode_requires_an_output_directory_and_cannot_be_combined_with_map() {
        assert!(parse_args(["--cast".into()]).is_err());
        assert_eq!(
            parse_args(["--cast".into(), "--out".into(), "cast-shots".into()]),
            Ok(Some(ShotOptions {
                out_dir: PathBuf::from("cast-shots"),
                suite: ShotSuite::Cast,
                views: Vec::new(),
            }))
        );
        for flags in [["--map", "--cast"], ["--cast", "--map"]] {
            assert!(
                parse_args(flags.into_iter().chain(["--out", "shots"]).map(Into::into)).is_err()
            );
        }
    }

    #[test]
    fn power_cavern_mode_is_opt_in_and_cannot_be_combined_with_other_suites() {
        assert!(parse_args(["--power-cavern".into()]).is_err());
        assert_eq!(
            parse_args([
                "--power-cavern".into(),
                "--out".into(),
                "cavern-shots".into()
            ]),
            Ok(Some(ShotOptions {
                out_dir: PathBuf::from("cavern-shots"),
                suite: ShotSuite::PowerCavern,
                views: Vec::new(),
            }))
        );
        for flags in [
            ["--map", "--power-cavern"],
            ["--power-cavern", "--worm-nest"],
        ] {
            assert!(
                parse_args(flags.into_iter().chain(["--out", "shots"]).map(Into::into)).is_err()
            );
        }
    }

    #[test]
    fn inn_cellar_mode_is_opt_in_and_cannot_be_combined_with_other_suites() {
        assert!(parse_args(["--inn-cellar".into()]).is_err());
        assert_eq!(
            parse_args([
                "--inn-cellar".into(),
                "--out".into(),
                "inn-cellar-shots".into()
            ]),
            Ok(Some(ShotOptions {
                out_dir: PathBuf::from("inn-cellar-shots"),
                suite: ShotSuite::InnCellar,
                views: Vec::new(),
            }))
        );
        for flags in [["--map", "--inn-cellar"], ["--inn-cellar", "--worm-nest"]] {
            assert!(
                parse_args(flags.into_iter().chain(["--out", "shots"]).map(Into::into)).is_err()
            );
        }
    }

    fn parse_error(args: impl IntoIterator<Item = &'static str>) -> String {
        parse_args(args.into_iter().map(Into::into)).expect_err("invalid invocation is rejected")
    }

    #[test]
    fn arbitrary_view_parses_look_with_landscape_defaults() {
        assert_eq!(
            parse_args([
                "--view".into(),
                "file=bat-cave-chamber.png;spot=-18,200;look=-13,203".into(),
                "--out".into(),
                "bat-cave-shots".into(),
            ]),
            Ok(Some(ShotOptions {
                out_dir: PathBuf::from("bat-cave-shots"),
                suite: ShotSuite::Arbitrary,
                views: vec![arbitrary::ArbitraryView {
                    file: "bat-cave-chamber.png".into(),
                    spot_x: -18.0,
                    spot_z: 200.0,
                    direction: arbitrary::Direction::Look { x: -13.0, z: 203.0 },
                    probe_y: arbitrary::DEFAULT_PROBE_Y,
                    pitch_degrees: arbitrary::DEFAULT_PITCH_DEGREES,
                    distance_m: arbitrary::DEFAULT_DISTANCE_M,
                    settle: arbitrary::default_settle(),
                }],
            }))
        );
    }

    #[test]
    fn arbitrary_views_parse_bearing_overrides_and_repeat_the_flag() {
        let parsed = parse_args([
            "--view".into(),
            "file=bat-cave-flight.png;spot=-18,200;bearing=90;pitch=12;distance=5;settle=3;probe_y=0.5"
                .into(),
            "--view".into(),
            "file=bat-cave-roost.png;spot=-20,198;look=-13,203;settle=0".into(),
            "--out".into(),
            "bat-cave-shots".into(),
        ])
        .expect("two valid views parse");
        let views = parsed.expect("an invocation, not help").views;
        assert_eq!(
            views,
            vec![
                arbitrary::ArbitraryView {
                    file: "bat-cave-flight.png".into(),
                    spot_x: -18.0,
                    spot_z: 200.0,
                    direction: arbitrary::Direction::Bearing { degrees: 90.0 },
                    probe_y: 0.5,
                    pitch_degrees: 12.0,
                    distance_m: 5.0,
                    settle: Duration::from_secs(3),
                },
                arbitrary::ArbitraryView {
                    file: "bat-cave-roost.png".into(),
                    spot_x: -20.0,
                    spot_z: 198.0,
                    direction: arbitrary::Direction::Look { x: -13.0, z: 203.0 },
                    probe_y: arbitrary::DEFAULT_PROBE_Y,
                    pitch_degrees: arbitrary::DEFAULT_PITCH_DEGREES,
                    distance_m: arbitrary::DEFAULT_DISTANCE_M,
                    settle: Duration::ZERO,
                },
            ]
        );
    }

    #[test]
    fn arbitrary_view_parses_probe_y_for_interiors_and_elevated_spots() {
        for (spec, expected) in [
            (
                "file=inn.png;spot=-104,502.6;bearing=90;probe_y=0.5;distance=4.0",
                0.5,
            ),
            (
                "file=overlook.png;spot=-117,70;look=-114,-100;probe_y=18",
                18.0,
            ),
            ("file=pocket.png;spot=0,0;look=1,1;probe_y=-1.46", -1.46),
        ] {
            let parsed = parse_args(["--view".into(), spec.into(), "--out".into(), "shots".into()])
                .expect("a valid view parses");
            let views = parsed.expect("an invocation, not help").views;
            assert_eq!(views.len(), 1);
            assert_eq!(views[0].probe_y, expected);
        }
    }

    #[test]
    fn arbitrary_view_rejects_invalid_probe_y() {
        for (spec, fragment) in [
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=0.5;probe_y=18",
                "duplicate field 'probe_y'",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=",
                "field 'probe_y' requires a value",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=high",
                "field 'probe_y' must be a finite number",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=inf",
                "field 'probe_y' must be a finite number",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=NaN",
                "field 'probe_y' must be a finite number",
            ),
        ] {
            let error = parse_error(["--view", spec, "--out", "shots"]);
            assert!(error.contains(spec), "error was {error}");
            assert!(error.contains(fragment), "error was {error}");
        }
    }

    #[test]
    fn arbitrary_view_requires_out_and_a_specification() {
        let error = parse_error(["--view", "file=a.png;spot=0,0;look=1,1"]);
        assert!(error.contains("--out"), "error was {error}");
        let error = parse_error(["--view", "--out", "shots"]);
        assert!(error.contains("--view"), "error was {error}");
    }

    #[test]
    fn arbitrary_view_cannot_be_combined_with_other_suites() {
        let spec = "file=a.png;spot=0,0;look=1,1";
        for args in [
            &["--view", spec, "--map", "--out", "shots"][..],
            &["--map", "--view", spec, "--out", "shots"][..],
            &["--view", spec, "--power-cavern", "--out", "shots"][..],
        ] {
            let error = parse_error(args.iter().copied());
            assert!(
                error.contains("Select one screenshot suite"),
                "error was {error}"
            );
        }
    }

    #[test]
    fn arbitrary_view_rejects_missing_and_both_directions() {
        let missing = "file=a.png;spot=0,0";
        let error = parse_error(["--view", missing, "--out", "shots"]);
        assert!(error.contains(missing), "error was {error}");
        assert!(error.contains("'look'"), "error was {error}");
        assert!(error.contains("'bearing'"), "error was {error}");
        let both = "file=a.png;spot=0,0;look=1,1;bearing=90";
        let error = parse_error(["--view", both, "--out", "shots"]);
        assert!(error.contains(both), "error was {error}");
        assert!(error.contains("exactly one"), "error was {error}");
    }

    #[test]
    fn arbitrary_view_rejects_unknown_non_numeric_and_negative_fields() {
        for (spec, fragment) in [
            (
                "file=a.png;spot=0,0;look=1,1;bogus=1",
                "unknown field 'bogus'",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;pitch=high",
                "field 'pitch' must be a finite number",
            ),
            ("file=a.png;spot=0,0;look=1,1;pitch=-1", "field 'pitch'"),
            (
                "file=a.png;spot=0,0;look=1,1;distance=-1",
                "field 'distance'",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;distance=0",
                "field 'distance'",
            ),
            ("file=a.png;spot=0,0;look=1,1;settle=-1", "field 'settle'"),
            ("file=a.png;spot=zero,0;look=1,1", "field 'spot'"),
            ("spot=0,0;look=1,1", "missing required field 'file'"),
            ("file=a.png;look=1,1", "missing required field 'spot'"),
            (
                "file=sub/a.png;spot=0,0;look=1,1",
                "field 'file' must be a plain file name",
            ),
            (
                "file=C:shot.png;spot=0,0;look=1,1",
                "field 'file' must be a plain file name",
            ),
        ] {
            let error = parse_error(["--view", spec, "--out", "shots"]);
            assert!(error.contains(spec), "error was {error}");
            assert!(error.contains(fragment), "error was {error}");
        }
    }

    #[test]
    fn arbitrary_view_rejects_duplicate_output_files() {
        let error = parse_error([
            "--view",
            "file=a.png;spot=0,0;look=1,1",
            "--view",
            "file=a.png;spot=2,2;look=3,3",
            "--out",
            "shots",
        ]);
        assert!(
            error.contains("duplicate output file 'a.png'"),
            "error was {error}"
        );
        assert!(
            error.contains("file=a.png;spot=2,2;look=3,3"),
            "error was {error}"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn arbitrary_view_rejects_case_variant_duplicate_outputs_on_windows() {
        let error = parse_error([
            "--view",
            "file=bat-cave.png;spot=0,0;look=1,1",
            "--view",
            "file=Bat-Cave.png;spot=2,2;look=3,3",
            "--out",
            "shots",
        ]);
        assert!(
            error.contains("duplicate output file 'Bat-Cave.png'"),
            "error was {error}"
        );
    }
}
