//! Runs one workload: loads the world, adds the population, lets it settle,
//! measures a fixed number of ticks, checks what the actors did and reports.
//!
//! The player strolls round a small circle, stopping now and then, and cannot die.
//! Every window is counted in fixed ticks,
//! so the headless and desktop runners measure the same stretch of play.

use super::{
    placement::{self, Kind, Placement},
    spawn::{self, Catalogs, PopulationActor},
    workload::{Scenario, Workload},
};
use crate::{
    GameState,
    combat::{Health, Hit},
    enemy::{MeleePhase, MeleePursuit},
    player::{NewPlayerName, Player},
    world::WorldLayout,
};
use az::CheckedAs;
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::renderer::RenderAdapterInfo,
    window::PrimaryWindow,
};
use plutonian_game::{
    navigation::{PathQueue, PathQueueStats},
    workload::{self as work, Counter, Counts},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt::Write, fs, path::PathBuf, time::Instant};
use strum::VariantArray;

/// Two seconds at the game's 64 Hz: long enough for actors to notice the player and close in.
pub(super) const WARMUP_TICKS: u32 = 128;
/// Ten seconds at 64 Hz.
pub(super) const MEASURE_TICKS: u32 = 640;
const PLAYER_CIRCLE_RADIUS_M: f32 = 2.0;
const PLAYER_SPEED_MPS: f32 = 1.5;
/// The player walks this long, then stands as long.
/// Standing lets pursuers land the bites that a walking player slips.
const PLAYER_STRIDE_S: f32 = 2.0;
/// An actor meant to stand still may settle by this much.
const STILL_M: f32 = 0.05;
/// A walker or pursuer that covered less than this did not really move.
const MOVED_M: f32 = 0.5;
/// The fraction of walkers and pursuers that must be seen to act.
const ACTING_SHARE: f32 = 0.9;
/// Pursuers crowded out by others may wait, so fewer of them must move.
const PURSUERS_MOVING_SHARE: f32 = 0.5;

#[derive(Resource, Clone)]
pub(crate) struct PopulationConfig {
    pub(super) workload: Workload,
    pub(super) seed: u64,
    pub(super) placements: Vec<Placement>,
    /// Where to write the results, if anywhere.
    pub(super) out: Option<PathBuf>,
    pub(super) warmup_ticks: u32,
    pub(super) measure_ticks: u32,
    /// Whether to record work counts.
    /// Only a single-threaded app sees all of them, and only with `workload-counters`.
    pub(super) counting: bool,
}

impl PopulationConfig {
    pub(super) fn new(workload: Workload, seed: u64, out: Option<PathBuf>) -> Self {
        Self {
            workload,
            seed,
            placements: placement::place(workload.scenario, seed),
            out,
            warmup_ticks: WARMUP_TICKS,
            measure_ticks: MEASURE_TICKS,
            counting: false,
        }
    }

    fn layout(&self) -> WorldLayout {
        match self.workload.scenario {
            Scenario::Normal => WorldLayout::Campaign,
            _ => WorldLayout::SmokeArena,
        }
    }
}

/// What the actors of one kind were seen to do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Behavior {
    pub(super) actors: u16,
    pub(super) engaged: u16,
    pub(super) moved: u16,
    /// The furthest any one of them travelled.
    pub(super) max_travel_m: f32,
    pub(super) total_travel_m: f32,
}

/// One frame of the measurement window.
#[derive(Clone, Copy)]
struct Frame {
    ms: f64,
    ticks: u32,
    counts: Counts,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Outcome {
    /// Work counted in each measured frame.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the headless tests compare runs by it")
    )]
    pub(super) counts: Vec<Counts>,
    pub(super) behavior: BTreeMap<&'static str, Behavior>,
    /// Hits pursuers landed on the player since they appeared.
    pub(super) hits: u32,
    /// How the actors fell short of the workload's intent.
    pub(super) failures: Vec<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Loading,
    Warmup,
    Measure,
    Done,
}

#[derive(Resource, Default)]
pub(super) struct PopulationRun {
    phase: Phase,
    /// Fixed ticks since the current phase began.
    ticks: u32,
    /// Fixed ticks since the last frame was recorded.
    frame_ticks: u32,
    /// Fixed ticks since the player appeared.
    played: u32,
    /// Seconds of those spent walking.
    walked_s: f32,
    anchor: Option<Vec3>,
    last_frame: Option<Instant>,
    tick_started: Option<Instant>,
    frames: Vec<Frame>,
    tick_ms: Vec<f64>,
    hits: u32,
    /// Set once the run is over.
    pub(super) outcome: Option<Outcome>,
}

/// Register the driver. Call before the world is loaded.
pub(super) fn install(app: &mut App, config: PopulationConfig) {
    app.insert_resource(config.layout())
        .insert_resource(config)
        .init_resource::<PopulationRun>()
        .add_observer(spawn::spawn_field)
        .add_systems(First, open_window)
        .add_systems(PreUpdate, request_load)
        .add_systems(FixedFirst, begin_tick)
        .add_systems(FixedLast, end_tick)
        .add_systems(Update, populate.run_if(in_state(GameState::Playing)))
        .add_systems(Last, record_frame);
}

#[cfg(feature = "smoke")]
pub(crate) struct PopulationPlugin(PopulationConfig);

#[cfg(feature = "smoke")]
impl Plugin for PopulationPlugin {
    fn build(&self, app: &mut App) {
        install(app, self.0.clone());
    }
}

#[cfg(feature = "smoke")]
impl PopulationPlugin {
    /// The workload named by `PLUTONIAN_POPULATION_WORKLOAD`, writing to
    /// `PLUTONIAN_POPULATION_OUT`, seeded by `PLUTONIAN_POPULATION_SEED` (default 1).
    pub(crate) fn from_env() -> Self {
        let name = std::env::var("PLUTONIAN_POPULATION_WORKLOAD")
            .expect("--smoke-population needs PLUTONIAN_POPULATION_WORKLOAD");
        let workload = super::workload::find(&name)
            .unwrap_or_else(|| panic!("unknown population workload {name}"));
        if let Scenario::Unavailable(reason) = workload.scenario {
            panic!("{name} is unavailable: {reason}");
        }
        let seed = std::env::var("PLUTONIAN_POPULATION_SEED").map_or(1, |seed| {
            seed.parse()
                .expect("PLUTONIAN_POPULATION_SEED must be a number")
        });
        let out = std::env::var_os("PLUTONIAN_POPULATION_OUT")
            .expect("--smoke-population needs PLUTONIAN_POPULATION_OUT");
        Self(PopulationConfig::new(workload, seed, Some(out.into())))
    }
}

/// The desktop game waits on its title screen; start a new game from it.
fn request_load(
    game: Res<State<GameState>>,
    run: Res<PopulationRun>,
    mut name: ResMut<NewPlayerName>,
    mut next: ResMut<NextState<GameState>>,
) {
    if run.phase == Phase::Loading && *game.get() == GameState::Title {
        name.0 = "Population".into();
        next.set(GameState::Loading);
    }
}

fn populate(
    config: Res<PopulationConfig>,
    catalogs: Catalogs,
    mut run: ResMut<PopulationRun>,
    mut commands: Commands,
) {
    if run.phase != Phase::Loading {
        return;
    }
    spawn::spawn_actors(&config.placements, &catalogs, &mut commands);
    run.phase = Phase::Warmup;
    run.ticks = 0;
}

fn open_window(
    config: Res<PopulationConfig>,
    mut run: ResMut<PopulationRun>,
    mut queue: ResMut<PathQueue>,
    actors: Query<(Entity, &PopulationActor)>,
    mut commands: Commands,
) {
    if run.phase != Phase::Warmup || run.ticks < config.warmup_ticks {
        return;
    }
    spawn::release_walkers(&actors, &mut commands);
    work::take();
    queue.reset_stats();
    run.phase = Phase::Measure;
    run.ticks = 0;
    run.frame_ticks = 0;
    run.last_frame = Some(Instant::now());
}

/// Stroll the player round a circle and keep them alive.
fn begin_tick(
    time: Res<Time<Fixed>>,
    mut run: ResMut<PopulationRun>,
    mut players: Query<(&mut Player, &mut Transform, &mut Health)>,
) {
    run.tick_started = Some(Instant::now());
    if matches!(run.phase, Phase::Loading | Phase::Done) {
        return;
    }
    let Ok((mut player, mut pose, mut health)) = players.single_mut() else {
        return;
    };
    health.god_mode = true;
    player.velocity = Vec3::ZERO;
    let anchor = *run.anchor.get_or_insert(pose.translation);
    let elapsed_s = run
        .played
        .checked_as::<f32>()
        .expect("a u32 is in range of f32")
        * time.delta_secs();
    run.played += 1;
    if elapsed_s % (2.0 * PLAYER_STRIDE_S) < PLAYER_STRIDE_S {
        run.walked_s += time.delta_secs();
    }
    let angle = run.walked_s * PLAYER_SPEED_MPS / PLAYER_CIRCLE_RADIUS_M;
    pose.translation.x = anchor.x + PLAYER_CIRCLE_RADIUS_M * angle.cos();
    pose.translation.z = anchor.z + PLAYER_CIRCLE_RADIUS_M * angle.sin();
}

#[derive(SystemParam)]
struct Watched<'w, 's> {
    actors: Query<
        'w,
        's,
        (
            &'static mut PopulationActor,
            &'static Transform,
            Option<&'static MeleePursuit>,
        ),
    >,
    players: Query<'w, 's, Entity, With<Player>>,
    hits: MessageReader<'w, 's, Hit>,
}

fn end_tick(mut run: ResMut<PopulationRun>, mut watched: Watched) {
    let measuring = run.phase == Phase::Measure;
    if measuring && let Some(started) = run.tick_started {
        run.tick_ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    run.ticks += 1;
    run.frame_ticks += 1;
    let player = watched.players.single().ok();
    for hit in watched.hits.read() {
        if Some(hit.target) == player && watched.actors.contains(hit.source) {
            run.hits += 1;
        }
    }
    for (mut actor, pose, pursuit) in &mut watched.actors {
        actor.engaged |= pursuit.is_some_and(|pursuit| {
            !matches!(pursuit.phase, MeleePhase::Waiting | MeleePhase::Returning)
        });
        if measuring {
            actor.travel_m += actor.last.xz().distance(pose.translation.xz());
        }
        actor.last = pose.translation;
    }
}

#[derive(SystemParam)]
struct Machine<'w, 's> {
    adapter: Option<Res<'w, RenderAdapterInfo>>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    time: Res<'w, Time<Fixed>>,
    queue: Res<'w, PathQueue>,
}

fn record_frame(
    config: Res<PopulationConfig>,
    mut run: ResMut<PopulationRun>,
    actors: Query<&PopulationActor>,
    machine: Machine,
    mut exit: MessageWriter<AppExit>,
) {
    if run.phase != Phase::Measure {
        return;
    }
    let now = Instant::now();
    let ms = run
        .last_frame
        .replace(now)
        .map_or(0.0, |last| now.duration_since(last).as_secs_f64() * 1000.0);
    let ticks = std::mem::take(&mut run.frame_ticks);
    run.frames.push(Frame {
        ms,
        ticks,
        counts: work::take(),
    });
    if run.ticks < config.measure_ticks {
        return;
    }
    run.phase = Phase::Done;
    let queue_stats = machine.queue.stats();
    let queue_budget = machine.queue.budget();
    let outcome = judge(&config, &run, actors.iter(), queue_budget, queue_stats);
    if let Some(out) = &config.out {
        write_results(out, &config, &run, &outcome, &machine);
    }
    exit.write(if outcome.failures.is_empty() {
        AppExit::Success
    } else {
        for failure in &outcome.failures {
            error!("POPULATION {}: {failure}", config.workload.name);
        }
        AppExit::error()
    });
    run.outcome = Some(outcome);
}

/// Compare what the actors did with what the workload set them up to do.
fn judge<'a>(
    config: &PopulationConfig,
    run: &PopulationRun,
    actors: impl Iterator<Item = &'a PopulationActor>,
    queue_budget: usize,
    queue_stats: PathQueueStats,
) -> Outcome {
    let mut behavior = BTreeMap::<&'static str, Behavior>::new();
    for actor in actors {
        let seen = behavior.entry(actor.kind.into()).or_default();
        seen.actors += 1;
        seen.engaged += u16::from(actor.engaged);
        seen.moved += u16::from(actor.travel_m >= MOVED_M);
        seen.max_travel_m = seen.max_travel_m.max(actor.travel_m);
        seen.total_travel_m += actor.travel_m;
    }
    let mut failures = Vec::new();
    for &kind in Kind::VARIANTS {
        let planned = config
            .placements
            .iter()
            .filter(|placement| placement.kind == kind)
            .count();
        let name: &'static str = kind.into();
        let seen = behavior.get(name).copied().unwrap_or_default();
        if usize::from(seen.actors) != planned {
            failures.push(format!("{} of {planned} {name} actors remain", seen.actors));
        }
        if seen.actors == 0 {
            continue;
        }
        let share = |count: u16| f32::from(count) / f32::from(seen.actors);
        let still = seen.max_travel_m <= STILL_M;
        let fell_short = match kind {
            Kind::Idle => (!still).then_some("moved"),
            Kind::Waiting => (!still || seen.engaged > 0).then_some("moved or took notice"),
            Kind::Walker => (share(seen.moved) < ACTING_SHARE).then_some("did not walk"),
            Kind::Pursuer => (share(seen.engaged) < ACTING_SHARE
                || share(seen.moved) < PURSUERS_MOVING_SHARE
                || run.hits == 0)
                .then_some("did not chase and attack"),
        };
        if let Some(problem) = fell_short {
            failures.push(format!("{name} actors {problem}: {seen:?}"));
        }
    }
    let counts: Vec<Counts> = run.frames.iter().map(|frame| frame.counts).collect();
    if config.counting
        && let Scenario::Lanes { walkers } = config.workload.scenario
    {
        let peak = counts
            .iter()
            .map(|counts| count_of(counts, Counter::RouteAttempts))
            .max()
            .unwrap_or(0);
        let budget = u64::try_from(queue_budget).expect("budget fits in u64");
        if peak > budget {
            failures.push(format!(
                "path queue dispatched {peak} routes on one tick, exceeding budget {budget}"
            ));
        }
        if queue_stats.completed < u64::from(walkers) {
            failures.push(format!(
                "only {} of {walkers} lane routes completed",
                queue_stats.completed
            ));
        }
    }
    Outcome {
        counts,
        behavior,
        hits: run.hits,
        failures,
    }
}

pub(super) fn count_of(counts: &Counts, counter: Counter) -> u64 {
    Counter::VARIANTS
        .iter()
        .zip(counts)
        .find_map(|(&known, &count)| (known == counter).then_some(count))
        .expect("every counter is listed")
}

fn write_results(
    out: &std::path::Path,
    config: &PopulationConfig,
    run: &PopulationRun,
    outcome: &Outcome,
    machine: &Machine,
) {
    let behavior: BTreeMap<&str, Value> = outcome
        .behavior
        .iter()
        .map(|(&kind, seen)| {
            (
                kind,
                json!({
                    "actors": seen.actors,
                    "engaged": seen.engaged,
                    "moved": seen.moved,
                    "max_travel_m": seen.max_travel_m,
                    "total_travel_m": seen.total_travel_m,
                }),
            )
        })
        .collect();
    let desktop = machine.adapter.as_ref().map(|adapter| {
        let resolution = machine
            .windows
            .single()
            .map_or(UVec2::ZERO, |window| window.resolution.physical_size());
        json!({
            "adapter": adapter.name,
            "backend": format!("{:?}", adapter.backend),
            "driver": format!("{} {}", adapter.driver, adapter.driver_info),
            "resolution": [resolution.x, resolution.y],
        })
    });
    let queue_stats = machine.queue.stats();
    let meta = json!({
        "workload": config.workload.name,
        "map": match config.workload.scenario {
            Scenario::Normal => "campaign",
            _ => "arena field",
        },
        "seed": config.seed,
        "fixed_timestep_ms": machine.time.timestep().as_secs_f64() * 1000.0,
        "warmup_ticks": config.warmup_ticks,
        "measure_ticks": config.measure_ticks,
        "debug_build": cfg!(debug_assertions),
        "executor": if config.counting { "single-threaded" } else { "multi-threaded" },
        "desktop": desktop,
        "behavior": behavior,
        "hits_on_player": outcome.hits,
        "path_queue": {
            "budget": machine.queue.budget(),
            "peak_depth": queue_stats.peak_depth,
            "completed": queue_stats.completed,
            "invalidated": queue_stats.invalidated,
            "coalesced": queue_stats.coalesced,
            "completed_by_priority": queue_stats.completed_by_priority,
            "max_wait_ticks_by_priority": queue_stats.max_wait_ticks_by_priority,
            "total_wait_ticks_by_priority": queue_stats.total_wait_ticks_by_priority,
            "fairness_dispatches": queue_stats.fairness_dispatches,
        },
        "failures": outcome.failures,
    });

    let counters = if config.counting {
        Counter::VARIANTS
    } else {
        &[]
    };
    let mut frames = String::from("ms,ticks");
    for &counter in counters {
        let name: &str = counter.into();
        write!(frames, ",{name}").expect("writing to a string");
    }
    for frame in &run.frames {
        write!(frames, "\n{:.4},{}", frame.ms, frame.ticks).expect("writing to a string");
        for count in frame.counts.iter().take(counters.len()) {
            write!(frames, ",{count}").expect("writing to a string");
        }
    }
    frames.push('\n');
    let mut ticks = String::from("ms\n");
    for ms in &run.tick_ms {
        writeln!(ticks, "{ms:.4}").expect("writing to a string");
    }
    let mut actors = String::from("kind,x,z\n");
    for placement in &config.placements {
        let kind: &str = placement.kind.into();
        writeln!(actors, "{kind},{},{}", placement.at.x, placement.at.y)
            .expect("writing to a string");
    }

    fs::create_dir_all(out).expect("create the population output directory");
    for (name, text) in [
        ("run.json", meta.to_string()),
        ("frames.csv", frames),
        ("ticks.csv", ticks),
        ("actors.csv", actors),
    ] {
        fs::write(out.join(name), text).expect("write a population result");
    }
}
