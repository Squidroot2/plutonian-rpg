//! Drives the benchmark's fixed plan of steps and writes what it measured.
//!
//! Settings come from the environment:
//! - `PLUTONIAN_RESIDENCY_OUT`: output directory (required).
//! - `PLUTONIAN_RESIDENCY_SCENARIO`: `full` (default), `startup` or `trips`.
//! - `PLUTONIAN_RESIDENCY_ROUNDS`: round trips through every interior (default 4).
//! - `PLUTONIAN_RESIDENCY_COPIES`: extra Nivalis Basin terrain copies (default 0).
//! - `PLUTONIAN_RESIDENCY_SHIPPED_NAV`: shipped prebuilt navigation directory (default none).
//! - `PLUTONIAN_RESIDENCY_NAV_CACHE`: navigation disk cache directory (default none).
//! - `PLUTONIAN_RESIDENCY_SAVE`: JSON save fixture for checkpoint loads.
//! - `PLUTONIAN_RESIDENCY_SETTLE_MS`: pause before each settled sample (default 3000).
//!   Shorten it only to keep a traced run small.

use super::{
    fixture::{self, SurfaceCopies},
    probe::{SurfaceContent, WorldProbe},
    route,
};
use crate::{
    GameState,
    camera::Orbit,
    combat::Health,
    content::SaveCatalogResources,
    dungeon::{DungeonTarget, PortalMouth, UseDungeonTarget},
    loading::LoadStatus,
    navigation::NavigationMeshes,
    player::{NewPlayerName, PLAYER_GROUND_OFFSET, Player},
    save::{RunSave, SaveSlot},
    smoke::{SmokeInputPlugin, directional_shadows_env_override},
    terrain::walkable_height,
    world::{AreaId, DirectionalShadowPreference, SmokeRun, transfer::Transfer},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, input::InputSystems, prelude::*,
    render::renderer::RenderAdapterInfo, window::PrimaryWindow,
};
use serde_json::{Value, json};
use std::{
    env,
    fmt::Write,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const DEFAULT_SETTLE_MS: u64 = 3000;
/// The last pause is this many ordinary ones.
const FINAL_SETTLES: u32 = 3;
/// Long enough for an expanded Nivalis Basin to generate its navigation meshes.
const STEP_TIMEOUT: Duration = Duration::from_secs(300);
/// How far above the planned floor the tour looks for the real one, and how far down.
const PROBE_UP_M: f32 = 3.0;
const PROBE_RANGE_M: f32 = 8.0;
/// Matches the sprint pace of ordinary play.
const SPRINT_SPEED_MPS: f32 = 8.4;
const CHECKPOINT_FILE: &str = "residency-checkpoint.save";

#[derive(Clone, Copy)]
enum MouthRef {
    Hook(DungeonTarget),
    Portal(&'static str),
}

const INTERIORS: [(AreaId, MouthRef, MouthRef); 5] = [
    (
        AreaId::OldRelay,
        MouthRef::Hook(DungeonTarget::Hatch),
        MouthRef::Portal("exit"),
    ),
    (
        AreaId::WormNest,
        MouthRef::Portal("worm_nest_entrance"),
        MouthRef::Portal("worm_nest_exit"),
    ),
    (
        AreaId::InnCellar,
        MouthRef::Hook(DungeonTarget::InnCellarEntrance),
        MouthRef::Portal("inn_cellar_exit"),
    ),
    (
        AreaId::ClaraAbbey,
        MouthRef::Portal("clara_pass_entrance"),
        MouthRef::Portal("clara_pass_exit"),
    ),
    (
        AreaId::TrapperRidge,
        MouthRef::Portal("trapper_pass_entrance"),
        MouthRef::Portal("trapper_pass_exit"),
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    /// Start, reload a checkpoint and stop.
    Startup,
    /// Interior round trips without the Nivalis Basin tour.
    Trips,
    Full,
}

#[derive(Clone, Copy)]
enum Step {
    NewGame,
    LoadCheckpoint,
    Settle(&'static str, Duration),
    Tour,
    Travel {
        round: u16,
        destination: AreaId,
        target: MouthRef,
    },
    Exit,
}

fn plan(scenario: Scenario, rounds: u16, checkpoint: bool, settle: Duration) -> Vec<Step> {
    let mut steps = vec![Step::NewGame, Step::Settle("new_game", settle)];
    if checkpoint {
        steps.extend([Step::LoadCheckpoint, Step::Settle("checkpoint", settle)]);
    }
    if scenario == Scenario::Full {
        steps.extend([Step::Tour, Step::Settle("after_tour", settle)]);
    }
    if scenario != Scenario::Startup {
        for round in 1..=rounds {
            for (area, enter, leave) in INTERIORS {
                for (destination, target) in [(area, enter), (AreaId::NivalisBasin, leave)] {
                    steps.extend([
                        Step::Travel {
                            round,
                            destination,
                            target,
                        },
                        Step::Settle("after_travel", settle),
                    ]);
                }
            }
        }
    }
    steps.extend([Step::Settle("final", settle * FINAL_SETTLES), Step::Exit]);
    steps
}

#[derive(Resource)]
struct Residency {
    out: PathBuf,
    fixture: Option<PathBuf>,
    steps: Vec<Step>,
    index: usize,
    step_started: Instant,
    /// Set once the current step's request has been made.
    requested: bool,
    /// Set once a requested load or transfer has left `Playing`.
    left_playing: bool,
    last_frame: Option<Instant>,
    last_sample: Instant,
    content: Option<String>,
    events: Vec<Value>,
    samples: Vec<Value>,
    frames: String,
    positions: String,
}

fn number<T: std::str::FromStr>(variable: &str, default: T) -> T {
    env::var(variable).map_or(default, |value| {
        value
            .parse()
            .unwrap_or_else(|_| panic!("{variable} must be a number"))
    })
}

impl Residency {
    fn from_env() -> Self {
        let out = PathBuf::from(
            env::var_os("PLUTONIAN_RESIDENCY_OUT")
                .expect("--smoke-residency needs PLUTONIAN_RESIDENCY_OUT"),
        );
        let scenario = match env::var("PLUTONIAN_RESIDENCY_SCENARIO").as_deref() {
            Ok("startup") => Scenario::Startup,
            Ok("trips") => Scenario::Trips,
            Ok("full") | Err(_) => Scenario::Full,
            Ok(other) => panic!("unknown PLUTONIAN_RESIDENCY_SCENARIO {other}"),
        };
        let fixture = env::var_os("PLUTONIAN_RESIDENCY_SAVE").map(PathBuf::from);
        let rounds = number("PLUTONIAN_RESIDENCY_ROUNDS", 4);
        let now = Instant::now();
        Self {
            out,
            steps: plan(
                scenario,
                rounds,
                fixture.is_some(),
                Duration::from_millis(number("PLUTONIAN_RESIDENCY_SETTLE_MS", DEFAULT_SETTLE_MS)),
            ),
            fixture,
            index: 0,
            step_started: now,
            requested: false,
            left_playing: false,
            last_frame: None,
            last_sample: now,
            content: None,
            events: Vec::new(),
            samples: Vec::new(),
            frames: String::from("phase,ms\n"),
            positions: String::from("seconds,x,z\n"),
        }
    }

    fn step(&self) -> Step {
        self.steps[self.index]
    }

    fn phase(&self) -> String {
        match self.step() {
            Step::NewGame => "new_game_load".into(),
            Step::LoadCheckpoint => "checkpoint_load".into(),
            Step::Settle(label, _) => label.into(),
            Step::Tour => "surface_tour".into(),
            Step::Travel {
                round, destination, ..
            } => format!("travel_{destination:?}_round{round}"),
            Step::Exit => "exit".into(),
        }
    }

    fn advance(&mut self) {
        self.index += 1;
        self.step_started = Instant::now();
        self.requested = false;
        self.left_playing = false;
    }

    fn event(&mut self, run: &SmokeRun, kind: &str, mut value: Value) {
        value["kind"] = kind.into();
        value["at_s"] = run.0.elapsed().as_secs_f64().into();
        info!("RESIDENCY {value}");
        self.events.push(value);
    }

    fn write(&self, adapter: &RenderAdapterInfo, resolution: UVec2, copies: u16) {
        fs::create_dir_all(&self.out).expect("create the residency output directory");
        let run = json!({
            "meta": {
                "adapter": adapter.name,
                "backend": format!("{:?}", adapter.backend),
                "driver": format!("{} {}", adapter.driver, adapter.driver_info),
                "resolution": [resolution.x, resolution.y],
                "debug_build": cfg!(debug_assertions),
                "surface_copies": copies,
            },
            "events": self.events,
            "samples": self.samples,
        });
        for (name, text) in [
            ("run.json", run.to_string()),
            ("frames.csv", self.frames.clone()),
            ("positions.csv", self.positions.clone()),
            ("content.csv", self.content.clone().unwrap_or_default()),
        ] {
            fs::write(self.out.join(name), text).expect("write a residency result");
        }
    }
}

pub(crate) struct ResidencyPlugin;

impl Plugin for ResidencyPlugin {
    fn build(&self, app: &mut App) {
        let copies = number("PLUTONIAN_RESIDENCY_COPIES", 0);
        let shipped = env::var_os("PLUTONIAN_RESIDENCY_SHIPPED_NAV").map(PathBuf::from);
        let cache = env::var_os("PLUTONIAN_RESIDENCY_NAV_CACHE").map(PathBuf::from);
        if shipped.is_some() || cache.is_some() {
            app.insert_resource(NavigationMeshes::with_stores(shipped, cache));
        }
        app.add_plugins(SmokeInputPlugin)
            .insert_resource(SmokeRun(Instant::now()))
            .insert_resource(Residency::from_env())
            .insert_resource(SurfaceCopies(copies))
            .add_observer(fixture::spawn_copies)
            .add_systems(
                PreUpdate,
                (record_frame, drive)
                    .chain()
                    // The catalogs the driver reads exist from the title screen on.
                    .run_if(not(in_state(GameState::Boot)))
                    .after(InputSystems)
                    .before(crate::player::input)
                    .before(crate::pause::PauseInputSystems),
            );
    }
}

fn record_frame(mut state: ResMut<Residency>) {
    let now = Instant::now();
    if let Some(previous) = state.last_frame.replace(now) {
        let phase = state.phase();
        let ms = now.duration_since(previous).as_secs_f64() * 1000.0;
        writeln!(state.frames, "{phase},{ms:.3}").expect("writing to a string");
    }
}

#[derive(SystemParam)]
struct Checkpoint<'w> {
    slot: ResMut<'w, SaveSlot>,
    run: ResMut<'w, RunSave>,
    catalogs: SaveCatalogResources<'w>,
}

impl Checkpoint<'_> {
    /// Load `fixture` into the run the way the title screen loads a save.
    fn load(&mut self, fixture: &std::path::Path) {
        let target = self
            .slot
            .directory()
            .expect("smoke runs have an isolated save slot")
            .join(CHECKPOINT_FILE);
        crate::save::create_from_json(fixture, &target).expect("stage the checkpoint fixture");
        self.slot.refresh();
        let index = self
            .slot
            .entries
            .iter()
            .position(|entry| entry.path == target)
            .expect("the staged checkpoint is listed");
        let loaded = self
            .slot
            .load_into(index, &mut self.run, self.catalogs.save_catalogs());
        assert!(loaded, "checkpoint fixture: {:?}", self.slot.error());
    }
}

#[derive(SystemParam)]
struct Actors<'w, 's> {
    players: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Transform,
            &'static mut Health,
        ),
    >,
    targets: Query<
        'w,
        's,
        (
            Entity,
            Option<&'static DungeonTarget>,
            Option<&'static PortalMouth>,
        ),
    >,
    spatial: SpatialQuery<'w, 's>,
    orbit: ResMut<'w, Orbit>,
}

#[derive(SystemParam)]
struct Report<'w, 's> {
    adapter: Res<'w, RenderAdapterInfo>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    copies: Res<'w, SurfaceCopies>,
    exit: MessageWriter<'w, AppExit>,
}

impl Report<'_, '_> {
    fn finish(&mut self, state: &Residency, status: AppExit) {
        let resolution = self
            .windows
            .single()
            .map_or(UVec2::ZERO, |window| window.resolution.physical_size());
        state.write(&self.adapter, resolution, self.copies.0);
        self.exit.write(status);
    }
}

fn drive(
    mut state: ResMut<Residency>,
    run: Res<SmokeRun>,
    game: Res<State<GameState>>,
    status: Res<LoadStatus>,
    transfer: Res<Transfer>,
    probe: WorldProbe,
    content: SurfaceContent,
    mut actors: Actors,
    mut checkpoint: Checkpoint,
    mut report: Report,
    mut shadows: ResMut<DirectionalShadowPreference>,
    mut name: ResMut<NewPlayerName>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    if matches!(state.step(), Step::Exit) {
        return;
    }
    if state.last_sample.elapsed() >= Duration::from_secs(1) {
        state.last_sample = Instant::now();
        take_sample(&mut state, &run, &probe, None);
    }
    if *game.get() == GameState::Failed || state.step_started.elapsed() > STEP_TIMEOUT {
        let reason = json!({ "phase": state.phase(), "load_error": status.error });
        state.event(&run, "failed", reason);
        report.finish(&state, AppExit::error());
        state.index = state.steps.len() - 1;
        return;
    }
    for (_, _, _, mut health) in &mut actors.players {
        health.god_mode = true;
    }
    let playing = *game.get() == GameState::Playing;
    state.left_playing |= state.requested && !playing;
    match state.step() {
        Step::NewGame | Step::LoadCheckpoint => {
            if !state.requested {
                // The title screen must be up before the first load can be requested.
                if !matches!(game.get(), GameState::Title | GameState::Playing) {
                    return;
                }
                if let Some(quality) = directional_shadows_env_override() {
                    shadows.0 = quality;
                }
                if matches!(state.step(), Step::LoadCheckpoint) {
                    let fixture = state.fixture.clone().expect("planned with a fixture");
                    checkpoint.load(&fixture);
                } else {
                    name.0 = "Residency".into();
                }
                next.set(GameState::Loading);
                state.requested = true;
                state.step_started = Instant::now();
            } else if playing && state.left_playing {
                let value = json!({
                    "phase": state.phase(),
                    "load_ms": state.step_started.elapsed().as_secs_f64() * 1000.0,
                });
                state.event(&run, "load", value);
                state.advance();
            }
        }
        Step::Settle(label, duration) => {
            if state.step_started.elapsed() < duration {
                return;
            }
            take_sample(&mut state, &run, &probe, Some(label));
            if state.content.is_none() {
                state.content = Some(content.csv());
            }
            state.advance();
        }
        Step::Tour => drive_tour(&mut state, &mut actors),
        Step::Travel {
            round,
            destination,
            target,
        } => {
            let Ok((_, player, ..)) = actors.players.single() else {
                return;
            };
            if !state.requested {
                if !playing || transfer.busy() {
                    return;
                }
                let entity = actors
                    .targets
                    .iter()
                    .find_map(|(entity, hook, mouth)| {
                        match target {
                            MouthRef::Hook(expected) => hook.is_some_and(|t| *t == expected),
                            MouthRef::Portal(expected) => {
                                mouth.is_some_and(|m| m.key.as_str() == expected)
                            }
                        }
                        .then_some(entity)
                    })
                    .expect("every planned portal exists in the current Area");
                commands.trigger(UseDungeonTarget(entity));
                state.requested = true;
                state.step_started = Instant::now();
            } else if playing && !transfer.busy() && state.left_playing {
                assert_eq!(player.area, destination, "the transfer must arrive");
                let value = json!({
                    "destination": format!("{destination:?}"),
                    "round": round,
                    "load_ms": state.step_started.elapsed().as_secs_f64() * 1000.0,
                });
                state.event(&run, "transfer", value);
                state.advance();
            }
        }
        Step::Exit => {}
    }
    if matches!(state.step(), Step::Exit) {
        report.finish(&state, AppExit::Success);
    }
}

fn take_sample(state: &mut Residency, run: &SmokeRun, probe: &WorldProbe, settled: Option<&str>) {
    let mut sample = probe.sample();
    sample["at_s"] = run.0.elapsed().as_secs_f64().into();
    sample["phase"] = state.phase().into();
    sample["settled"] = settled.into();
    sample["step"] = state.index.into();
    state.samples.push(sample);
}

/// Carry the player along the tour at sprint speed, camera facing ahead.
fn drive_tour(state: &mut Residency, actors: &mut Actors) {
    let elapsed = state.step_started.elapsed().as_secs_f32();
    let Some((planned, heading)) = route::surface_tour(elapsed * SPRINT_SPEED_MPS) else {
        state.advance();
        return;
    };
    let Ok((entity, mut player, mut pose, _)) = actors.players.single_mut() else {
        return;
    };
    let filter = SpatialQueryFilter::from_excluded_entities([entity]);
    let height = walkable_height(
        &actors.spatial,
        &filter,
        planned + Vec3::Y * PROBE_UP_M,
        PROBE_RANGE_M,
        PLAYER_GROUND_OFFSET,
    )
    .unwrap_or(planned.y + PLAYER_GROUND_OFFSET);
    pose.translation = planned.with_y(height);
    player.velocity = Vec3::ZERO;
    actors.orbit.yaw = (-heading.x).atan2(-heading.y);
    writeln!(state.positions, "{elapsed:.3},{},{}", planned.x, planned.z)
        .expect("writing to a string");
}
