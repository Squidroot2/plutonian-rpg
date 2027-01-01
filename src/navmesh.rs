//! Ahead-of-time builder and verifier for shipped navigation meshes.
//!
//! Uses the game's own headless app, terrain loading, and navigation mesh generator
//! so packaged builds carry `.nav` files matching runtime fingerprints exactly.

use crate::{
    GameState,
    content::Areas,
    headless_harness,
    loading::{GameAssets, LoadStatus},
    navigation::{AgentSize, NavigationMeshes, file_name, header_fingerprint},
    player::NewPlayerName,
    save::LiveRestoreMode,
    world::{AreaId, AreaInstance, WorldLayout, build_area, remove_area, transfer::assets_ready},
};
use bevy::prelude::*;
#[cfg(feature = "headless")]
use std::path::PathBuf;
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    path::Path,
    time::{Duration, Instant},
};
use strum::VariantArray;

const STEP_TIMEOUT: Duration = Duration::from_secs(180);
const DEFAULT_PLAYER_NAME: &str = "Navmesh";

#[cfg(feature = "headless")]
const USAGE: &str = "Usage: plutonian-navmesh <command>\n\
     \n\
     Commands:\n\
       build [--out <dir>] [--force]   Generate prebuilt .nav files for every Area\n\
       verify [--dir <dir>]            Verify every Area loads from shipped .nav files with zero generation";

/// Metadata reported for one `.nav` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshReport {
    pub file_name: String,
    pub fingerprint_hex: String,
    pub bytes: u64,
}

/// Summary returned by [`build`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildReport {
    pub files: Vec<MeshReport>,
    pub generated: usize,
    pub reused: usize,
    pub pruned: usize,
}

/// Summary returned by [`verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyReport {
    pub files: Vec<MeshReport>,
    pub areas: usize,
}

/// Whether a campaign traversal generates fresh meshes into a directory
/// or verifies shipped meshes loaded from one.
#[derive(Clone, Copy)]
enum Mode<'a> {
    Build(&'a Path),
    Verify(&'a Path),
}

/// Outcome of [`traverse_campaign`]: the expected file set, the area count,
/// and the mesh counters observed while traversing.
struct Traversal {
    expected: BTreeSet<String>,
    areas: usize,
    generations: usize,
    disk_loads: usize,
    shipped_loads: usize,
}

/// Generate `.nav` files for every Area in `data/areas/catalog.area.ron`.
pub fn build(out_dir: &Path, force: bool) -> Result<BuildReport, String> {
    fs::create_dir_all(out_dir)
        .map_err(|error| format!("could not create {}: {error}", out_dir.display()))?;
    if force {
        remove_nav_files(out_dir)?;
    }
    let traversal = traverse_campaign(Mode::Build(out_dir))?;
    let pruned = prune_unexpected_nav_files(out_dir, &traversal.expected)?;
    let files = collect_reports(out_dir, &traversal.expected)?;
    Ok(BuildReport {
        files,
        generated: traversal.generations,
        reused: traversal.disk_loads,
        pruned,
    })
}

/// Verify that `dir` contains exact, fresh, valid `.nav` files for every Area
/// and that every Area loads from `dir` alone with zero mesh generation.
pub fn verify(dir: &Path) -> Result<VerifyReport, String> {
    let traversal = traverse_campaign(Mode::Verify(dir))?;
    if traversal.generations != 0 {
        return Err(format!(
            "expected zero mesh generations from {}, saw {}",
            dir.display(),
            traversal.generations
        ));
    }
    if traversal.disk_loads != 0 {
        return Err(format!(
            "expected zero player-cache loads while verifying {}, saw {}",
            dir.display(),
            traversal.disk_loads
        ));
    }
    if traversal.shipped_loads != traversal.expected.len() {
        return Err(format!(
            "expected {} shipped navigation mesh loads from {}, saw {}",
            traversal.expected.len(),
            dir.display(),
            traversal.shipped_loads
        ));
    }

    let files = collect_reports(dir, &traversal.expected)?;
    Ok(VerifyReport {
        files,
        areas: traversal.areas,
    })
}

/// Run the one campaign traversal shared by [`build`] and [`verify`]:
/// boot to Title, load the startup Area, then build and release every
/// remaining catalog Area in order. The mode only selects the preflight
/// and the mesh stores installed before the startup Area loads.
fn traverse_campaign(mode: Mode<'_>) -> Result<Traversal, String> {
    let mut app = boot_title()?;
    let areas = catalog_areas(&app)?;
    let startup_area = AreaId::default();
    if !areas.contains(&startup_area) {
        return Err(format!(
            "Area catalog is missing startup Area {startup_area}"
        ));
    }
    let expected = expected_file_names(&areas);
    match mode {
        Mode::Build(out_dir) => {
            app.insert_resource(NavigationMeshes::with_stores(
                None,
                Some(out_dir.to_path_buf()),
            ));
        }
        Mode::Verify(dir) => {
            if !dir.is_dir() {
                return Err(format!(
                    "shipped navigation mesh directory does not exist: {}",
                    dir.display()
                ));
            }
            check_directory_contents(dir, &expected)?;
            app.insert_resource(NavigationMeshes::with_stores(Some(dir.to_path_buf()), None));
        }
    }

    load_startup_area(&mut app, startup_area, mode)?;
    pause_session(&mut app);
    for &area in &areas {
        if area == startup_area {
            continue;
        }
        build_and_release_area(&mut app, startup_area, area, mode)?;
    }

    let meshes = app.world().resource::<NavigationMeshes>();
    Ok(Traversal {
        expected,
        areas: areas.len(),
        generations: meshes.generations(),
        disk_loads: meshes.disk_loads(),
        shipped_loads: meshes.shipped_loads(),
    })
}

#[cfg(feature = "headless")]
pub(crate) fn run_cli(args: impl IntoIterator<Item = String>) -> std::process::ExitCode {
    match parse_args(args).and_then(|command| match command {
        CliCommand::Help => {
            println!("{USAGE}");
            Ok(())
        }
        CliCommand::Build { out, force } => {
            let report = build(&out, force)?;
            print_files(&report.files);
            println!(
                "Built {} navigation mesh file(s) in {} (generated={}, reused={}, pruned={})",
                report.files.len(),
                out.display(),
                report.generated,
                report.reused,
                report.pruned,
            );
            Ok(())
        }
        CliCommand::Verify { dir } => {
            let report = verify(&dir)?;
            print_files(&report.files);
            println!(
                "Verified {} navigation mesh file(s) across {} Area(s) in {}",
                report.files.len(),
                report.areas,
                dir.display(),
            );
            Ok(())
        }
    }) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("plutonian-navmesh: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(feature = "headless")]
enum CliCommand {
    Help,
    Build { out: PathBuf, force: bool },
    Verify { dir: PathBuf },
}

#[cfg(feature = "headless")]
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliCommand, String> {
    let mut args = args.into_iter();
    let Some(subcommand) = args.next() else {
        return Ok(CliCommand::Help);
    };
    match subcommand.as_str() {
        "-h" | "--help" => Ok(CliCommand::Help),
        "build" => parse_build_args(args),
        "verify" => parse_verify_args(args),
        other => Err(format!("unknown command {other:?}\n{USAGE}")),
    }
}

#[cfg(feature = "headless")]
fn parse_build_args(mut args: impl Iterator<Item = String>) -> Result<CliCommand, String> {
    let mut out: Option<PathBuf> = None;
    let mut force = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--out" => {
                let value = args
                    .next()
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| "--out requires a directory path".to_owned())?;
                out = Some(PathBuf::from(value));
            }
            "--force" => force = true,
            other => return Err(format!("unknown flag {other:?}\n{USAGE}")),
        }
    }
    Ok(CliCommand::Build {
        out: out.unwrap_or_else(crate::navigation::shipped_dir),
        force,
    })
}

#[cfg(feature = "headless")]
fn parse_verify_args(mut args: impl Iterator<Item = String>) -> Result<CliCommand, String> {
    let mut dir: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--dir" => {
                let value = args
                    .next()
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| "--dir requires a directory path".to_owned())?;
                dir = Some(PathBuf::from(value));
            }
            other => return Err(format!("unknown flag {other:?}\n{USAGE}")),
        }
    }
    Ok(CliCommand::Verify {
        dir: dir.unwrap_or_else(crate::navigation::shipped_dir),
    })
}

#[cfg(feature = "headless")]
fn print_files(files: &[MeshReport]) {
    for file in files {
        println!("{} {} {}", file.file_name, file.fingerprint_hex, file.bytes);
    }
}

fn boot_title() -> Result<App, String> {
    let mut app = headless_harness::game();
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        app.update();
        let state = *app.world().resource::<State<GameState>>().get();
        if state == GameState::Failed {
            let error = app
                .world()
                .resource::<LoadStatus>()
                .error
                .clone()
                .unwrap_or_else(|| "unknown boot failure".to_owned());
            return Err(format!("boot failed: {error}"));
        }
        if state == GameState::Title {
            return Ok(app);
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for Title state".to_owned());
        }
        std::thread::yield_now();
    }
}

fn catalog_areas(app: &App) -> Result<Vec<AreaId>, String> {
    let areas: Vec<AreaId> = app.world().resource::<Areas>().ids().collect();
    if areas.is_empty() {
        return Err("Area catalog is empty".to_owned());
    }
    Ok(areas)
}

fn expected_file_names(areas: &[AreaId]) -> BTreeSet<String> {
    let mut expected = BTreeSet::new();
    for &area in areas {
        for &size in AgentSize::VARIANTS {
            expected.insert(file_name(WorldLayout::Campaign, area, size));
        }
    }
    expected
}

fn load_startup_area(app: &mut App, area: AreaId, mode: Mode<'_>) -> Result<(), String> {
    {
        let mut new_name = app.world_mut().resource_mut::<NewPlayerName>();
        if new_name.0.is_empty() {
            new_name.0 = DEFAULT_PLAYER_NAME.into();
        }
    }
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        app.update();
        check_no_generation(app, area, mode)?;
        let state = *app.world().resource::<State<GameState>>().get();
        if state == GameState::Failed {
            let error = app
                .world()
                .resource::<LoadStatus>()
                .error
                .clone()
                .unwrap_or_else(|| "unknown loading failure".to_owned());
            return Err(format!("failed loading startup Area {area}: {error}"));
        }
        if state == GameState::Playing {
            return require_area_archipelagos(app, area);
        }
        if Instant::now() >= deadline {
            return Err(format!("timed out loading startup Area {area}"));
        }
        std::thread::yield_now();
    }
}

fn pause_session(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Paused);
    app.update();
}

fn build_and_release_area(
    app: &mut App,
    startup_area: AreaId,
    area: AreaId,
    mode: Mode<'_>,
) -> Result<(), String> {
    let server = app.world().resource::<AssetServer>().clone();
    let areas = app.world().resource::<Areas>().clone();
    app.world_mut()
        .resource_mut::<GameAssets>()
        .request_area(&areas, area, &server);
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        app.update();
        if assets_ready(app.world(), area)? {
            break;
        }
        if Instant::now() >= deadline {
            return Err(format!("timed out loading assets for Area {area}"));
        }
        std::thread::yield_now();
    }
    let instance = build_area(app.world_mut(), area, LiveRestoreMode::Reentry)
        .ok_or_else(|| format!("could not start build for Area {area}"))?;
    let ready_result = wait_area_ready(app, instance, area, mode);
    let archipelago_result = ready_result.and_then(|()| require_area_archipelagos(app, area));
    remove_area(app.world_mut(), instance);
    app.world_mut()
        .resource_mut::<GameAssets>()
        .retain_areas(&[startup_area]);
    archipelago_result
}

fn wait_area_ready(
    app: &mut App,
    instance: Entity,
    area: AreaId,
    mode: Mode<'_>,
) -> Result<(), String> {
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        app.update();
        check_no_generation(app, area, mode)?;
        let built = app
            .world()
            .get::<AreaInstance>(instance)
            .ok_or_else(|| format!("Area instance for {area} disappeared during build"))?;
        if let Some(error) = built.navigation_error() {
            return Err(format!("navigation failed for Area {area}: {error}"));
        }
        if built.ready() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("timed out building Area {area}"));
        }
        std::thread::yield_now();
    }
}

fn check_no_generation(app: &App, area: AreaId, mode: Mode<'_>) -> Result<(), String> {
    if let Mode::Verify(dir) = mode {
        let generations = app.world().resource::<NavigationMeshes>().generations();
        if generations > 0 {
            return Err(format!(
                "shipped navigation mesh in {} was missing, stale, or corrupt for Area {area} (triggered {generations} generation(s))",
                dir.display()
            ));
        }
    }
    Ok(())
}

fn require_area_archipelagos(app: &App, area: AreaId) -> Result<(), String> {
    let meshes = app.world().resource::<NavigationMeshes>();
    for &size in AgentSize::VARIANTS {
        if meshes
            .archipelago(WorldLayout::Campaign, area, size)
            .is_none()
        {
            return Err(format!(
                "missing built navigation archipelago for Area {area} ({size:?})"
            ));
        }
    }
    Ok(())
}

fn remove_nav_files(dir: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("could not read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("could not read {}: {error}", dir.display()))?;
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "nav") {
            fs::remove_file(&path)
                .map_err(|error| format!("could not remove {}: {error}", path.display()))?;
        }
    }
    Ok(())
}

fn prune_unexpected_nav_files(dir: &Path, expected: &BTreeSet<String>) -> Result<usize, String> {
    let mut pruned = 0_usize;
    let entries =
        fs::read_dir(dir).map_err(|error| format!("could not read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("could not read {}: {error}", dir.display()))?;
        let path = entry.path();
        if !path.is_file() || path.extension().is_none_or(|ext| ext != "nav") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("non-UTF-8 navigation file name: {}", path.display()))?;
        if !expected.contains(name) {
            fs::remove_file(&path)
                .map_err(|error| format!("could not remove {}: {error}", path.display()))?;
            pruned += 1;
        }
    }
    Ok(pruned)
}

fn check_directory_contents(dir: &Path, expected: &BTreeSet<String>) -> Result<(), String> {
    let mut actual = BTreeSet::new();
    let entries =
        fs::read_dir(dir).map_err(|error| format!("could not read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("could not read {}: {error}", dir.display()))?;
        let file_name = entry.file_name();
        let name = file_name
            .to_str()
            .ok_or_else(|| format!("non-UTF-8 entry in {}: {:?}", dir.display(), file_name))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("could not inspect {}: {error}", entry.path().display()))?;
        if !file_type.is_file() {
            return Err(format!(
                "unexpected non-file entry in {}: {name}",
                dir.display()
            ));
        }
        actual.insert(name.to_owned());
    }
    let missing: Vec<&str> = expected.difference(&actual).map(String::as_str).collect();
    if !missing.is_empty() {
        return Err(format!(
            "missing shipped navigation mesh file(s) in {}: {}",
            dir.display(),
            missing.join(", ")
        ));
    }
    let extra: Vec<&str> = actual.difference(expected).map(String::as_str).collect();
    if !extra.is_empty() {
        return Err(format!(
            "unexpected file(s) in {}: {}",
            dir.display(),
            extra.join(", ")
        ));
    }
    Ok(())
}

fn collect_reports(dir: &Path, expected: &BTreeSet<String>) -> Result<Vec<MeshReport>, String> {
    let mut files = Vec::with_capacity(expected.len());
    for name in expected {
        let path = dir.join(name);
        let bytes = fs::metadata(&path)
            .map_err(|error| format!("missing navigation mesh {}: {error}", path.display()))?
            .len();
        let fingerprint = header_fingerprint(&path)
            .map_err(|error| format!("could not read header of {}: {error}", path.display()))?
            .ok_or_else(|| format!("invalid navigation mesh header in {}", path.display()))?;
        files.push(MeshReport {
            file_name: name.clone(),
            fingerprint_hex: hex_fingerprint(&fingerprint),
            bytes,
        });
    }
    Ok(files)
}

fn hex_fingerprint(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
