use super::lighting::PreviewLighting;
use bevy::{asset::AssetPath, prelude::*};
use plutonian_rpg::runtime::{content::BodyBuild, inventory::PICKUP_GROUND_CLEARANCE_M};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

pub(super) const USAGE: &str = "\
Usage:
  plutonian-art-preview <recipe.ron> <shot> [output.png] [options]
  plutonian-art-preview <recipe.ron> <shot1> <shot2>... [options]
  plutonian-art-preview <recipe.ron> --all [options]

Options:
  -o, --output <path.png>   Output PNG path (single shot, --sheet, --turnaround, or --filmstrip)
  --out-dir <dir>           Output directory for multi-shot captures (<dir>/<shot>.png)
  --all                     Capture every shot in the recipe
  --sheet                   Composite selected shots into one contact-sheet PNG
  --columns <N>             Grid column count for --sheet (default: automatic)
  --turnaround              Capture a 2x2 turnaround (front, 3/4, side, back) into one PNG
  --filmstrip <N>           Sample N evenly spaced animation frames into a horizontal strip
  --ref <path.png>          Composite a concept art PNG beside the rendered output
  --compare                 Composite the recipe's declared concept PNG beside the output
  --lighting <preset>       Override lighting preset
                            (outpost, surface_trail, high_ice, fractured_ice,
                             cavern, hushcap_caverns, worm_nest, neutral_studio)
  -h, --help                Print this help message";

pub(super) const LOCAL_FILES: &str = "preview-files";
pub(super) const ACTOR_ORIGIN: Vec3 = Vec3::new(0.5, -0.15, -4.8);
pub(super) const MIN_FILMSTRIP_FRAMES: u8 = 2;
pub(super) const MAX_FILMSTRIP_FRAMES: u8 = 12;

/// Default creature camera azimuth (degrees around +Y from +Z front), matching `(-0.8, 0.32, 0.6)`.
pub(super) const DEFAULT_CREATURE_AZIMUTH_DEGREES: f32 = -53.130_1;
/// Default creature camera elevation (degrees above horizontal), matching `(-0.8, 0.32, 0.6)`.
pub(super) const DEFAULT_CREATURE_ELEVATION_DEGREES: f32 = 17.744_672;
pub(super) const DEFAULT_CREATURE_FOV_DEGREES: f32 = 35.0;
/// Turnaround azimuths in degrees around +Y from +Z front: front, front 3/4, side, back.
pub(super) const TURNAROUND_AZIMUTHS_DEGREES: [f32; 4] = [0.0, -45.0, -90.0, 180.0];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    #[serde(default)]
    model: String,
    pickup_model: Option<String>,
    concept: Option<String>,
    shots: BTreeMap<String, Shot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shot {
    pub mount: Mount,
    pub view: Option<View>,
    pub pose: Option<Pose>,
    /// Body build of the staged character rig.
    #[serde(default)]
    pub build: BodyBuild,
    pub framing: Option<CreatureFraming>,
    #[serde(default)]
    pub interior: Option<InteriorFraming>,
    #[serde(default)]
    pub camera: Option<ActorFraming>,
    #[serde(default)]
    pub lighting: PreviewLighting,
    pub filmstrip: Option<Filmstrip>,
    #[serde(default)]
    pub hide_model: bool,
    #[serde(default)]
    pub extra_sockets: Vec<String>,
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub companions: Vec<Companion>,
}

#[derive(Deserialize)]
pub(super) enum Mount {
    Actor,
    Socket(String),
    Rack,
    Ground,
    Creature,
    Interior,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filmstrip {
    pub frames: u8,
    pub start_frame: Option<u16>,
    pub end_frame: Option<u16>,
}

impl Filmstrip {
    fn validate(self) -> Result<(), String> {
        if !(MIN_FILMSTRIP_FRAMES..=MAX_FILMSTRIP_FRAMES).contains(&self.frames) {
            return Err(format!(
                "Filmstrip frames must be between {MIN_FILMSTRIP_FRAMES} and {MAX_FILMSTRIP_FRAMES} (got {})",
                self.frames
            ));
        }
        if let (Some(start), Some(end)) = (self.start_frame, self.end_frame)
            && end <= start
        {
            return Err("Filmstrip end_frame must be greater than start_frame".into());
        }
        Ok(())
    }
}

/// Complete, validated execution plan for one `plutonian-art-preview` invocation.
pub(super) struct PreviewPlan {
    pub jobs: Vec<CaptureJob>,
    pub output_mode: OutputMode,
    pub reference: Option<PathBuf>,
}

impl PreviewPlan {
    pub(super) fn needs_outpost(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| !matches!(job.shot.mount, Mount::Interior))
    }

    pub(super) fn needs_floor(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| matches!(job.shot.mount, Mount::Ground | Mount::Creature))
    }

    pub(super) fn needs_preview_areas(&self) -> bool {
        self.jobs.iter().any(|job| {
            job.lighting == PreviewLighting::Outpost && !matches!(job.shot.mount, Mount::Interior)
        })
    }

    pub(super) fn total_captures(&self) -> usize {
        self.jobs.iter().map(CaptureJob::capture_count).sum()
    }
}

pub(super) struct CaptureJob {
    pub name: String,
    pub model: String,
    pub shot: Shot,
    pub mode: CaptureMode,
    pub lighting: PreviewLighting,
}

impl CaptureJob {
    pub(super) fn capture_count(&self) -> usize {
        match self.mode {
            CaptureMode::Single => 1,
            CaptureMode::Turnaround => TURNAROUND_AZIMUTHS_DEGREES.len(),
            CaptureMode::Filmstrip(strip) => usize::from(strip.frames),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaptureMode {
    Single,
    Turnaround,
    Filmstrip(Filmstrip),
}

pub(super) enum OutputMode {
    /// One output PNG per job, indexed in parallel with `PreviewPlan::jobs`.
    PerJob(Vec<PathBuf>),
    /// Composite all single-frame jobs into one contact-sheet PNG.
    ContactSheet {
        output: PathBuf,
        columns: Option<u32>,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CameraSpec {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_degrees: f32,
    pub parent: Option<Entity>,
}

impl CameraSpec {
    pub(super) fn to_components(self) -> (Transform, Projection, Option<Entity>) {
        let (transform, projection) = perspective_camera(self.eye, self.target, self.fov_degrees);
        (transform, projection, self.parent)
    }
}

/// Gameplay-scale starting field of view for an interior shot
/// that does not name `fov_degrees`.
pub(super) const DEFAULT_INTERIOR_FOV_DEGREES: f32 = 55.0;

fn default_interior_fov_degrees() -> f32 {
    DEFAULT_INTERIOR_FOV_DEGREES
}

/// Scene-local camera for a standalone interior:
/// `eye` and `look_at` are Bevy coordinates in metres (Y up)
/// in the recipe model's own frame.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InteriorFraming {
    pub eye: [f32; 3],
    pub look_at: [f32; 3],
    #[serde(default = "default_interior_fov_degrees")]
    pub fov_degrees: f32,
}

impl Default for InteriorFraming {
    fn default() -> Self {
        Self {
            eye: [0.0, 1.6, 5.0],
            look_at: [0.0, 1.0, 0.0],
            fov_degrees: DEFAULT_INTERIOR_FOV_DEGREES,
        }
    }
}

fn validate_eye_camera(
    label: &str,
    eye: [f32; 3],
    look_at: [f32; 3],
    fov_degrees: f32,
) -> Result<(), String> {
    let eye = Vec3::from(eye);
    let look_at = Vec3::from(look_at);
    if !eye.is_finite() {
        return Err(format!("{label} eye must be finite"));
    }
    if !look_at.is_finite() {
        return Err(format!("{label} look_at must be finite"));
    }
    if eye == look_at {
        return Err(format!("{label} eye and look_at must not coincide"));
    }
    if !fov_degrees.is_finite() || fov_degrees <= 0.0 {
        return Err(format!("{label} fov_degrees must be positive and finite"));
    }
    if fov_degrees >= 180.0 {
        return Err(format!("{label} fov_degrees must be less than 180"));
    }
    Ok(())
}

impl InteriorFraming {
    fn validate(self) -> Result<(), String> {
        validate_eye_camera("Interior camera", self.eye, self.look_at, self.fov_degrees)
    }

    fn camera_spec(self) -> CameraSpec {
        CameraSpec {
            eye: Vec3::from(self.eye),
            target: Vec3::from(self.look_at),
            fov_degrees: self.fov_degrees,
            parent: None,
        }
    }
}

/// Field of view for the `Front` preset and for an Actor shot whose
/// custom camera does not name `fov_degrees`.
pub(super) const DEFAULT_ACTOR_FOV_DEGREES: f32 = 35.0;

fn default_actor_fov_degrees() -> f32 {
    DEFAULT_ACTOR_FOV_DEGREES
}

/// Per-shot camera for an `Actor` shot: `eye` and `look_at` are Bevy
/// coordinates in metres (Y up) relative to `ACTOR_ORIGIN`,
/// generalizing the preset `View` eye/target pairs.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActorFraming {
    pub eye: [f32; 3],
    pub look_at: [f32; 3],
    #[serde(default = "default_actor_fov_degrees")]
    pub fov_degrees: f32,
}

impl ActorFraming {
    fn validate(self) -> Result<(), String> {
        validate_eye_camera("Actor camera", self.eye, self.look_at, self.fov_degrees)
    }

    fn camera_spec(self) -> CameraSpec {
        CameraSpec {
            eye: ACTOR_ORIGIN + Vec3::from(self.eye),
            target: ACTOR_ORIGIN + Vec3::from(self.look_at),
            fov_degrees: self.fov_degrees,
            parent: None,
        }
    }
}

/// Framing for a `Mount::Creature` shot.
/// `azimuth_degrees` orbits around `+Y` from `+Z` (the creature's front):
/// `0` is direct face-on, `-45` is front 3/4, `-90` is side profile, `180` is back.
/// `elevation_degrees` tilts the camera above horizontal (`-90..90`).
#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CreatureFraming {
    pub origin_height_m: f32,
    pub target_height_m: f32,
    pub distance_m: f32,
    pub azimuth_degrees: f32,
    pub elevation_degrees: f32,
    pub fov_degrees: f32,
}

impl Default for CreatureFraming {
    fn default() -> Self {
        Self {
            origin_height_m: 0.0,
            target_height_m: 0.5,
            distance_m: plutonian_rpg::runtime::camera::Orbit::default().distance,
            azimuth_degrees: DEFAULT_CREATURE_AZIMUTH_DEGREES,
            elevation_degrees: DEFAULT_CREATURE_ELEVATION_DEGREES,
            fov_degrees: DEFAULT_CREATURE_FOV_DEGREES,
        }
    }
}

impl CreatureFraming {
    fn validate(self) -> Result<(), String> {
        for (field, value) in [
            ("origin_height_m", self.origin_height_m),
            ("target_height_m", self.target_height_m),
            ("distance_m", self.distance_m),
            ("azimuth_degrees", self.azimuth_degrees),
            ("elevation_degrees", self.elevation_degrees),
            ("fov_degrees", self.fov_degrees),
        ] {
            if !value.is_finite() {
                return Err(format!("Creature framing {field} must be finite"));
            }
        }
        if self.distance_m <= 0.0 {
            return Err("Creature framing distance_m must be positive".into());
        }
        if self.elevation_degrees <= -90.0 || self.elevation_degrees >= 90.0 {
            return Err("Creature framing elevation_degrees must be between -90 and 90".into());
        }
        if self.fov_degrees <= 0.0 || self.fov_degrees >= 180.0 {
            return Err("Creature framing fov_degrees must be between 0 and 180".into());
        }
        Ok(())
    }

    fn camera_spec(self, floor: Option<Entity>) -> CameraSpec {
        let target = Vec3::Y * (self.origin_height_m + self.target_height_m);
        let eye = target
            + orbit_direction(self.azimuth_degrees, self.elevation_degrees) * self.distance_m;
        CameraSpec {
            eye,
            target,
            fov_degrees: self.fov_degrees,
            parent: floor,
        }
    }
}

fn orbit_direction(azimuth_degrees: f32, elevation_degrees: f32) -> Vec3 {
    let azimuth = azimuth_degrees.to_radians();
    let elevation = elevation_degrees.to_radians();
    let cos_el = elevation.cos();
    Vec3::new(
        azimuth.sin() * cos_el,
        elevation.sin(),
        azimuth.cos() * cos_el,
    )
}

impl Shot {
    pub(super) fn camera_spec(&self, floor: Option<Entity>) -> CameraSpec {
        let default_view = match self.mount {
            Mount::Creature => return self.framing.unwrap_or_default().camera_spec(floor),
            Mount::Interior => return self.interior.unwrap_or_default().camera_spec(),
            Mount::Actor => {
                if let Some(camera) = self.camera {
                    return camera.camera_spec();
                }
                View::Front
            }
            Mount::Socket(_) => View::Hand,
            Mount::Rack => View::Rack,
            Mount::Ground => View::Ground,
        };
        let view = self.view.unwrap_or(default_view);
        let mut spec = view.camera_spec();
        if matches!(view, View::Ground) {
            spec.parent = floor;
        }
        spec
    }

    /// Return the four turnaround camera angles (front, front 3/4, side, back).
    pub(super) fn turnaround_cameras(
        &self,
        floor: Option<Entity>,
    ) -> Result<Vec<CameraSpec>, String> {
        match self.mount {
            Mount::Interior | Mount::Rack => {
                Err("Turnaround capture is not supported for Interior or Rack mounts".into())
            }
            Mount::Creature => {
                let framing = self.framing.unwrap_or_default();
                Ok(TURNAROUND_AZIMUTHS_DEGREES
                    .into_iter()
                    .map(|azimuth_degrees| {
                        let angle = CreatureFraming {
                            azimuth_degrees,
                            ..framing
                        };
                        angle.camera_spec(floor)
                    })
                    .collect())
            }
            Mount::Actor | Mount::Socket(_) | Mount::Ground => {
                let base = self.camera_spec(floor);
                let offset = base.eye - base.target;
                let distance = offset.length();
                let horiz = offset.x.hypot(offset.z);
                let elevation_degrees = offset.y.atan2(horiz).to_degrees().clamp(-85.0, 85.0);
                Ok(TURNAROUND_AZIMUTHS_DEGREES
                    .into_iter()
                    .map(|azimuth_degrees| CameraSpec {
                        eye: base.target
                            + orbit_direction(azimuth_degrees, elevation_degrees) * distance,
                        target: base.target,
                        fov_degrees: base.fov_degrees,
                        parent: base.parent,
                    })
                    .collect())
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pose {
    pub clip: String,
    pub frame: u16,
    pub overlay: Option<ClipSample>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ClipSample {
    pub clip: String,
    pub frame: u16,
}

impl From<ClipSample> for Pose {
    fn from(sample: ClipSample) -> Self {
        Self {
            clip: sample.clip,
            frame: sample.frame,
            overlay: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Effect {
    pub model: String,
    pub socket: String,
    #[serde(default)]
    offset: [f32; 3],
    direction: Option<[f32; 3]>,
    scale: Option<f32>,
    pub pose: Option<ClipSample>,
    /// The body item a draped marking is fitted to. Defaults to the bare fit.
    pub fit: Option<String>,
}

impl Effect {
    pub(super) fn transform(&self) -> Result<Transform, String> {
        let mut transform = Transform::from_translation(self.offset.into());
        if let Some(direction) = self.direction {
            let direction = Dir3::new(direction.into())
                .map_err(|error| format!("Invalid effect direction for {}: {error}", self.model))?;
            transform.rotation = Quat::from_rotation_arc(Vec3::Z, *direction);
        }
        if let Some(scale) = self.scale {
            if !scale.is_finite() || scale <= 0.0 {
                return Err(format!("Invalid effect scale for {}: {scale}", self.model));
            }
            transform.scale = Vec3::splat(scale);
        }
        Ok(transform)
    }
}

/// A second world-rooted GLB staged beside the actor on an `Actor` shot.
/// `offset` is relative to the actor origin in Bevy coordinates (metres, `Y` up),
/// and `yaw_degrees` rotates the companion's `+Z` around `Y`.
/// `node_rotations` replaces a named node's local rotation with Euler degrees
/// (`XYZ`) after the scene is ready, for procedural parts with no sampled clip.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Companion {
    pub model: String,
    pub offset: [f32; 3],
    #[serde(default)]
    pub yaw_degrees: f32,
    pub pose: Option<ClipSample>,
    /// Body build, for a companion that stages the character rig.
    #[serde(default)]
    pub build: BodyBuild,
    /// GLBs mounted on the companion's named nodes, like a shot's `effects`.
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub node_rotations: BTreeMap<String, [f32; 3]>,
}

impl Companion {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.model.trim().is_empty() {
            return Err("A companion model requires a model".into());
        }
        if !Vec3::from(self.offset).is_finite() {
            return Err(format!("Companion {} offset must be finite", self.model));
        }
        if !self.yaw_degrees.is_finite() {
            return Err(format!(
                "Companion {} yaw_degrees must be finite",
                self.model
            ));
        }
        if let Some(pose) = &self.pose
            && pose.clip.trim().is_empty()
        {
            return Err(format!(
                "Companion {} pose requires a named clip",
                self.model
            ));
        }
        for (node, euler) in &self.node_rotations {
            if node.trim().is_empty() {
                return Err(format!(
                    "Companion {} node rotation requires a node name",
                    self.model
                ));
            }
            if !Vec3::from(*euler).is_finite() {
                return Err(format!(
                    "Companion {} node rotation for {node:?} must be finite",
                    self.model
                ));
            }
        }
        Ok(())
    }

    pub(super) fn transform(&self) -> Transform {
        Transform::from_translation(ACTOR_ORIGIN + Vec3::from(self.offset)).with_rotation(
            Quat::from_axis_angle(Vec3::Y, self.yaw_degrees.to_radians()),
        )
    }
}

#[derive(Clone, Copy, Deserialize)]
pub(super) enum View {
    Hand,
    Front,
    Shoulder,
    Back,
    Rack,
    Wide,
    Detail,
    Muzzle,
    Hip,
    Cone,
    Ground,
}

impl View {
    fn camera_spec(self) -> CameraSpec {
        // Actor views are relative to the display point in the Nivalis courtyard.
        let (eye, target, fov_degrees) = match self {
            Self::Hand => (
                Vec3::new(-3.46, 1.64, -1.16),
                Vec3::new(-0.09, 1.1, 0.43),
                33.0,
            ),
            Self::Front => (
                Vec3::new(1.5, 1.6, 3.3),
                Vec3::new(0.0, 1.1, 0.2),
                DEFAULT_ACTOR_FOV_DEGREES,
            ),
            Self::Shoulder => (
                Vec3::new(-1.88, 1.71, -2.56),
                Vec3::new(-0.2, 1.28, 0.72),
                26.5,
            ),
            Self::Back => (
                Vec3::new(1.78, 1.67, -3.64),
                Vec3::new(0.0, 1.07, 0.0),
                32.0,
            ),
            Self::Wide => (
                Vec3::new(-6.0, 1.93, -0.18),
                Vec3::new(0.0, 1.17, 1.99),
                30.0,
            ),
            Self::Detail => (
                Vec3::new(-2.78, 1.56, 0.96),
                Vec3::new(0.0, 1.1, 0.44),
                29.0,
            ),
            Self::Muzzle => (
                Vec3::new(-3.32, 1.56, 0.59),
                Vec3::new(-0.25, 1.37, 0.97),
                26.5,
            ),
            Self::Hip => (
                Vec3::new(-2.45, 1.33, -1.46),
                Vec3::new(-0.35, 0.88, -0.1),
                29.0,
            ),
            Self::Cone => (
                Vec3::new(-4.63, 2.25, -0.6),
                Vec3::new(-0.27, 1.27, 1.68),
                30.0,
            ),
            Self::Rack => (
                Vec3::new(-8.21, 1.34, -9.53),
                Vec3::new(-6.85, 0.54, -7.22),
                32.0,
            ),
            Self::Ground => (
                Vec3::new(0.95, 1.38 + PICKUP_GROUND_CLEARANCE_M, 1.45),
                Vec3::new(0.0, 0.14 + PICKUP_GROUND_CLEARANCE_M, 0.0),
                27.0,
            ),
        };
        let origin = if matches!(self, Self::Rack | Self::Ground) {
            Vec3::ZERO
        } else {
            ACTOR_ORIGIN
        };
        CameraSpec {
            eye: origin + eye,
            target: origin + target,
            fov_degrees,
            parent: None,
        }
    }
}

fn perspective_camera(eye: Vec3, target: Vec3, fov_degrees: f32) -> (Transform, Projection) {
    (
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        Projection::Perspective(PerspectiveProjection {
            fov: fov_degrees.to_radians(),
            ..default()
        }),
    )
}

#[derive(Default)]
struct CliOptions {
    positionals: Vec<OsString>,
    output: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    all: bool,
    sheet: bool,
    columns: Option<u32>,
    turnaround: bool,
    filmstrip: Option<u8>,
    reference: Option<PathBuf>,
    compare: bool,
    lighting: Option<PreviewLighting>,
}

fn parse_cli(args: impl IntoIterator<Item = OsString>) -> Result<CliOptions, String> {
    let mut opts = CliOptions::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let Some(text) = arg.to_str() else {
            opts.positionals.push(arg);
            continue;
        };
        match text {
            "-o" | "--output" => {
                let value = iter.next().ok_or("Missing path after --output")?;
                if opts.output.replace(PathBuf::from(value)).is_some() {
                    return Err("Duplicate --output flag".into());
                }
            }
            "--out-dir" => {
                let value = iter.next().ok_or("Missing directory after --out-dir")?;
                if opts.out_dir.replace(PathBuf::from(value)).is_some() {
                    return Err("Duplicate --out-dir flag".into());
                }
            }
            "--all" => opts.all = true,
            "--sheet" => opts.sheet = true,
            "--columns" => {
                let raw = next_utf8(&mut iter, "--columns")?;
                let cols: u32 = raw.parse().map_err(|_| {
                    format!("Invalid --columns value {raw:?}: expected a positive integer")
                })?;
                if cols == 0 {
                    return Err("--columns must be at least 1".into());
                }
                opts.columns = Some(cols);
            }
            "--turnaround" => opts.turnaround = true,
            "--filmstrip" => {
                let raw = next_utf8(&mut iter, "--filmstrip")?;
                let frames: u8 = raw.parse().map_err(|_| {
                    format!(
                        "Invalid --filmstrip value {raw:?}: expected an integer between {MIN_FILMSTRIP_FRAMES} and {MAX_FILMSTRIP_FRAMES}"
                    )
                })?;
                if !(MIN_FILMSTRIP_FRAMES..=MAX_FILMSTRIP_FRAMES).contains(&frames) {
                    return Err(format!(
                        "--filmstrip must be between {MIN_FILMSTRIP_FRAMES} and {MAX_FILMSTRIP_FRAMES} (got {frames})"
                    ));
                }
                opts.filmstrip = Some(frames);
            }
            "--ref" => {
                let value = iter.next().ok_or("Missing path after --ref")?;
                if opts.reference.replace(PathBuf::from(value)).is_some() {
                    return Err("Duplicate --ref flag".into());
                }
            }
            "--compare" => opts.compare = true,
            "--lighting" => {
                let raw = next_utf8(&mut iter, "--lighting")?;
                opts.lighting = Some(PreviewLighting::parse_cli(&raw)?);
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown option {flag:?}\n\n{USAGE}"));
            }
            _ => opts.positionals.push(arg),
        }
    }
    Ok(opts)
}

fn next_utf8(iter: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<String, String> {
    let raw = iter
        .next()
        .ok_or_else(|| format!("Missing value after {flag}"))?;
    raw.into_string()
        .map_err(|_| format!("Non-UTF-8 value after {flag}"))
}

/// Parse CLI arguments and load + validate the preview recipe into a runnable [`PreviewPlan`].
pub(super) fn plan(args: impl IntoIterator<Item = OsString>) -> Result<PreviewPlan, String> {
    let mut opts = parse_cli(args)?;
    if opts.positionals.is_empty() {
        return Err(USAGE.into());
    }
    let recipe_path = PathBuf::from(opts.positionals.remove(0));
    let bytes = fs::read(&recipe_path)
        .map_err(|error| format!("Could not read {}: {error}", recipe_path.display()))?;
    let mut recipe: Recipe = ron::de::from_bytes(&bytes)
        .map_err(|error| format!("Invalid recipe {}: {error}", recipe_path.display()))?;

    let trailing_output = take_trailing_output(&mut opts, &recipe);
    if let Some(path) = trailing_output {
        if opts.output.replace(path).is_some() {
            return Err("Output path was given both positionally and via --output".into());
        }
    }
    validate_cli_combinations(&opts)?;
    let shot_names = resolve_shot_names(&opts, &recipe, &recipe_path)?;
    let reference = resolve_reference(&opts, &recipe, &recipe_path)?;
    let jobs = build_jobs(&mut recipe, &shot_names, &opts, &recipe_path)?;
    let output_mode = resolve_output_mode(&opts, &jobs, &recipe_path)?;

    Ok(PreviewPlan {
        jobs,
        output_mode,
        reference,
    })
}

fn validate_cli_combinations(opts: &CliOptions) -> Result<(), String> {
    if opts.output.is_some() && opts.out_dir.is_some() {
        return Err("Cannot combine --output and --out-dir".into());
    }
    if opts.columns.is_some() && !opts.sheet {
        return Err("--columns requires --sheet".into());
    }
    if opts.turnaround && opts.filmstrip.is_some() {
        return Err("Cannot combine --turnaround and --filmstrip".into());
    }
    if opts.turnaround && opts.sheet {
        return Err("Cannot combine --turnaround and --sheet".into());
    }
    if opts.filmstrip.is_some() && opts.sheet {
        return Err("Cannot combine --filmstrip and --sheet".into());
    }
    if opts.reference.is_some() && opts.compare {
        return Err("Cannot combine --ref and --compare".into());
    }
    if opts.out_dir.is_some() && opts.sheet {
        return Err(
            "Cannot combine --out-dir and --sheet (use --output for a contact sheet)".into(),
        );
    }
    Ok(())
}

fn take_trailing_output(opts: &mut CliOptions, recipe: &Recipe) -> Option<PathBuf> {
    let last = opts.positionals.last()?;
    let last_str = last.to_str();
    if last_str.is_some_and(|name| recipe.shots.contains_key(name)) {
        return None;
    }
    let path = Path::new(last);
    let looks_like_png = path.extension().is_some_and(|ext| ext == "png");
    let looks_like_path = last_str
        .is_some_and(|text| text.contains('/') || text.contains('\\') || text.contains('.'));
    let allow_positional_output = opts.all || opts.positionals.len() >= 2;
    if allow_positional_output
        && (looks_like_png || (opts.positionals.len() == 2 && looks_like_path))
    {
        return opts.positionals.pop().map(PathBuf::from);
    }
    None
}

fn resolve_shot_names(
    opts: &CliOptions,
    recipe: &Recipe,
    recipe_path: &Path,
) -> Result<Vec<String>, String> {
    if opts.all {
        if !opts.positionals.is_empty() {
            return Err("Do not pass shot names alongside --all".into());
        }
        if recipe.shots.is_empty() {
            return Err(format!("{} defines no shots", recipe_path.display()));
        }
        return Ok(recipe.shots.keys().cloned().collect());
    }
    if opts.positionals.is_empty() {
        return Err(USAGE.into());
    }
    let mut names = Vec::with_capacity(opts.positionals.len());
    for raw in &opts.positionals {
        let name = raw
            .clone()
            .into_string()
            .map_err(|_| "Shot names must be valid UTF-8".to_owned())?;
        if !recipe.shots.contains_key(&name) {
            let available = recipe.shots.keys().cloned().collect::<Vec<_>>().join(", ");
            return Err(format!(
                "No shot {name:?} in {}. Available shots: {available}",
                recipe_path.display()
            ));
        }
        names.push(name);
    }
    Ok(names)
}

fn resolve_reference(
    opts: &CliOptions,
    recipe: &Recipe,
    recipe_path: &Path,
) -> Result<Option<PathBuf>, String> {
    let raw = if let Some(path) = &opts.reference {
        Some(path.clone())
    } else if opts.compare {
        let concept = recipe.concept.as_deref().ok_or_else(|| {
            format!(
                "{} has no `concept` field; pass --ref <path.png> or add `concept` to the recipe",
                recipe_path.display()
            )
        })?;
        Some(PathBuf::from(concept))
    } else {
        None
    };
    let Some(candidate) = raw else {
        return Ok(None);
    };
    let resolved = resolve_existing_file(&candidate, recipe_path)?;
    if resolved
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("png"))
    {
        return Err(format!(
            "Reference image must be a .png file (got {})",
            resolved.display()
        ));
    }
    Ok(Some(resolved))
}

fn resolve_existing_file(candidate: &Path, recipe_path: &Path) -> Result<PathBuf, String> {
    if candidate.is_file() {
        return Ok(candidate.to_owned());
    }
    if candidate.is_relative()
        && let Some(parent) = recipe_path.parent()
    {
        let sibling = parent.join(candidate);
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    Err(format!(
        "Reference image not found: {}",
        candidate.display()
    ))
}

fn build_jobs(
    recipe: &mut Recipe,
    shot_names: &[String],
    opts: &CliOptions,
    recipe_path: &Path,
) -> Result<Vec<CaptureJob>, String> {
    let mut jobs = Vec::with_capacity(shot_names.len());
    for name in shot_names {
        let shot = recipe.shots.remove(name).ok_or_else(|| {
            format!(
                "Shot {name:?} was selected more than once in {}",
                recipe_path.display()
            )
        })?;
        let prefix = |error: String| format!("Shot {name:?}: {error}");
        if shot.hide_model && !shot.effects.is_empty() {
            return Err(prefix(
                "A shot that hides the model cannot mount effects on it".into(),
            ));
        }
        let model = recipe_model(recipe.model.clone(), recipe.pickup_model.clone(), &shot)
            .map_err(prefix)?;
        validate_shot_assets(&model, &shot).map_err(prefix)?;
        let mode = resolve_capture_mode(&shot, opts).map_err(prefix)?;
        let lighting = opts.lighting.unwrap_or(shot.lighting);
        jobs.push(CaptureJob {
            name: name.clone(),
            model,
            shot,
            mode,
            lighting,
        });
    }
    Ok(jobs)
}

fn validate_shot_assets(model: &str, shot: &Shot) -> Result<(), String> {
    if !matches!(shot.mount, Mount::Actor) && !shot.hide_model {
        model_path(model)?;
    }
    validate_effects(&shot.effects)?;
    for companion in &shot.companions {
        model_path(&companion.model)?;
        validate_effects(&companion.effects)?;
    }
    Ok(())
}

fn validate_effects(effects: &[Effect]) -> Result<(), String> {
    for effect in effects {
        model_path(&effect.model)?;
        effect.transform()?;
    }
    Ok(())
}

fn resolve_capture_mode(shot: &Shot, opts: &CliOptions) -> Result<CaptureMode, String> {
    if opts.turnaround {
        // Validate mount compatibility upfront before booting the renderer.
        shot.turnaround_cameras(None)?;
        return Ok(CaptureMode::Turnaround);
    }
    let filmstrip = if let Some(frames) = opts.filmstrip {
        Some(Filmstrip {
            frames,
            start_frame: shot.filmstrip.and_then(|fs| fs.start_frame),
            end_frame: shot.filmstrip.and_then(|fs| fs.end_frame),
        })
    } else {
        shot.filmstrip
    };
    if let Some(strip) = filmstrip {
        if opts.sheet {
            return Err("Cannot combine --sheet with a filmstrip shot".into());
        }
        strip.validate()?;
        if shot.pose.is_none() {
            return Err("Filmstrip capture requires a shot with a pose".into());
        }
        return Ok(CaptureMode::Filmstrip(strip));
    }
    Ok(CaptureMode::Single)
}

fn resolve_output_mode(
    opts: &CliOptions,
    jobs: &[CaptureJob],
    recipe_path: &Path,
) -> Result<OutputMode, String> {
    if opts.sheet {
        let output = match &opts.output {
            Some(path) => path.clone(),
            None => default_sheet_path(recipe_path),
        };
        validate_png_path(&output)?;
        return Ok(OutputMode::ContactSheet {
            output,
            columns: opts.columns,
        });
    }
    if jobs.len() == 1 {
        let job = &jobs[0];
        let output = match (&opts.output, &opts.out_dir) {
            (Some(path), None) => path.clone(),
            (None, Some(dir)) => dir.join(format!("{}.png", safe_shot_stem(&job.name)?)),
            (None, None) => default_job_path(&job.name, job.mode)?,
            (Some(_), Some(_)) => return Err("Cannot combine --output and --out-dir".into()),
        };
        validate_png_path(&output)?;
        return Ok(OutputMode::PerJob(vec![output]));
    }
    if opts.output.is_some() {
        return Err(
            "Multiple shots require --sheet for a single output file, or --out-dir <dir> for separate files"
                .into(),
        );
    }
    let mut paths = Vec::with_capacity(jobs.len());
    for job in jobs {
        let path = match &opts.out_dir {
            Some(dir) => dir.join(format!("{}.png", safe_shot_stem(&job.name)?)),
            None => default_job_path(&job.name, job.mode)?,
        };
        validate_png_path(&path)?;
        paths.push(path);
    }
    Ok(OutputMode::PerJob(paths))
}

fn validate_png_path(path: &Path) -> Result<(), String> {
    if path.extension().is_none_or(|extension| extension != "png") {
        return Err("The screenshot path must end in .png".into());
    }
    Ok(())
}

fn safe_shot_stem(name: &str) -> Result<&str, String> {
    if !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    {
        Ok(name)
    } else {
        Err("Supply an output path for a shot with spaces or punctuation".into())
    }
}

fn default_job_path(name: &str, mode: CaptureMode) -> Result<PathBuf, String> {
    let stem = safe_shot_stem(name)?;
    let suffix = match mode {
        CaptureMode::Single => "",
        CaptureMode::Turnaround => "-turnaround",
        CaptureMode::Filmstrip(_) => "-filmstrip",
    };
    Ok(std::env::temp_dir().join(format!("plutonian-art-{stem}{suffix}.png")))
}

fn default_sheet_path(recipe_path: &Path) -> PathBuf {
    let stem = recipe_path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        })
        .unwrap_or("preview");
    std::env::temp_dir().join(format!("plutonian-art-{stem}-sheet.png"))
}

fn recipe_model(model: String, pickup: Option<String>, shot: &Shot) -> Result<String, String> {
    validate_companions(shot)?;
    if let Some(strip) = shot.filmstrip {
        strip.validate()?;
        if shot.pose.is_none() {
            return Err("Filmstrip capture requires a shot with a pose".into());
        }
    }
    if shot.framing.is_some() && !matches!(shot.mount, Mount::Creature) {
        return Err("The framing fields require a Creature mount".into());
    }
    if shot.interior.is_some() && !matches!(shot.mount, Mount::Interior) {
        return Err("The interior camera fields require an Interior mount".into());
    }
    if shot.camera.is_some() && !matches!(shot.mount, Mount::Actor) {
        return Err("The camera fields require an Actor mount".into());
    }
    if shot.camera.is_some() && shot.view.is_some() {
        return Err("An Actor shot uses its camera instead of a preset view".into());
    }
    if matches!(shot.view, Some(View::Ground)) && !matches!(shot.mount, Mount::Ground) {
        return Err("The Ground view requires a Ground mount".into());
    }
    let mount_name = match shot.mount {
        Mount::Actor => {
            if !shot.extra_sockets.is_empty() {
                return Err("An Actor shot has no gear extra_sockets".into());
            }
            if let Some(camera) = shot.camera {
                camera.validate()?;
            }
            return Ok(String::new());
        }
        Mount::Socket(_) => {
            if model.is_empty() {
                return Err("A Socket shot requires a model".into());
            }
            return Ok(model);
        }
        Mount::Rack => "Rack",
        Mount::Ground => "Ground",
        Mount::Creature => {
            validate_creature_shot(&model, shot)?;
            return Ok(model);
        }
        Mount::Interior => {
            validate_interior_shot(&model, shot)?;
            return Ok(model);
        }
    };
    if matches!(shot.mount, Mount::Rack) && model.is_empty() {
        return Err("A Rack shot requires a model".into());
    }
    if shot.pose.is_some() {
        return Err(format!("A {mount_name} shot has no actor to pose"));
    }
    if !shot.extra_sockets.is_empty() {
        return Err(format!("A {mount_name} shot has no actor sockets"));
    }
    match shot.mount {
        Mount::Ground => pickup.ok_or_else(|| "A Ground shot requires pickup_model".into()),
        _ => Ok(model),
    }
}

fn validate_companions(shot: &Shot) -> Result<(), String> {
    if shot.companions.is_empty() {
        return Ok(());
    }
    if !matches!(shot.mount, Mount::Actor) {
        return Err("Companion models require an Actor mount".into());
    }
    for companion in &shot.companions {
        companion.validate()?;
    }
    Ok(())
}

fn validate_creature_shot(model: &str, shot: &Shot) -> Result<(), String> {
    if model.trim().is_empty() {
        return Err("A Creature shot requires a model".into());
    }
    let pose = shot
        .pose
        .as_ref()
        .filter(|pose| !pose.clip.trim().is_empty())
        .ok_or("A Creature shot requires a named clip and frame in pose")?;
    if pose.overlay.is_some() {
        return Err("A Creature shot cannot use an actor pose overlay".into());
    }
    if shot.hide_model || !shot.extra_sockets.is_empty() {
        return Err("A Creature shot cannot use hide_model or extra_sockets".into());
    }
    if shot.view.is_some() {
        return Err("A Creature shot uses framing instead of a preset view".into());
    }
    shot.framing.unwrap_or_default().validate()
}

fn validate_interior_shot(model: &str, shot: &Shot) -> Result<(), String> {
    if model.trim().is_empty() {
        return Err("An Interior shot requires a model".into());
    }
    let interior = shot
        .interior
        .ok_or("An Interior shot requires interior camera framing with eye and look_at")?;
    interior.validate()?;
    if shot.pose.is_some() {
        return Err("An Interior shot has no actor to pose".into());
    }
    if shot.view.is_some() {
        return Err("An Interior shot uses its interior camera instead of a preset view".into());
    }
    if shot.hide_model {
        return Err("An Interior shot cannot hide its model".into());
    }
    if !shot.extra_sockets.is_empty() {
        return Err("An Interior shot has no actor sockets".into());
    }
    if !shot.effects.is_empty() {
        return Err("An Interior shot cannot mount effects".into());
    }
    Ok(())
}

pub(super) fn model_path(model: &str) -> Result<AssetPath<'static>, String> {
    let path = Path::new(model);
    if path.file_name() == Some(path.as_os_str()) && path.extension().is_none() {
        return Ok(AssetPath::from_path_buf(
            Path::new("models").join(path.with_extension("glb")),
        ));
    }
    if path.extension().is_none_or(|extension| extension != "glb") {
        return Err(format!(
            "Expected a registry name or .glb path, got {model:?}"
        ));
    }
    if let Ok(relative) = path.strip_prefix("assets") {
        return Ok(AssetPath::from_path_buf(relative.to_owned()));
    }
    if path.starts_with("models") {
        return Ok(AssetPath::from_path_buf(path.to_owned()));
    }
    let absolute = path
        .canonicalize()
        .map_err(|error| format!("Cannot open GLB {model:?}: {error}"))?;
    let relative = absolute
        .strip_prefix("/")
        .expect("a canonical Linux file path is absolute");
    Ok(AssetPath::from_path_buf(relative.to_owned()).with_source(LOCAL_FILES))
}

#[cfg(test)]
mod tests {
    use super::super::lighting::LIGHTING_NAMES;
    use super::*;

    fn select_single(
        args: impl IntoIterator<Item = OsString>,
    ) -> Result<(String, Shot, PathBuf), String> {
        let mut preview = plan(args)?;
        assert_eq!(preview.jobs.len(), 1, "expected a single shot");
        let job = preview.jobs.remove(0);
        let OutputMode::PerJob(mut paths) = preview.output_mode else {
            panic!("expected per-job output");
        };
        Ok((job.model, job.shot, paths.remove(0)))
    }

    #[test]
    fn registry_name_and_asset_relative_paths_resolve_to_the_same_model() {
        let stem = "methane_musket_worn";
        let model = model_path(stem).expect("registered export stem");
        for prefix in ["models", "assets/models"] {
            let path = format!("{prefix}/{stem}.glb");
            assert_eq!(model_path(&path).expect("export path"), model);
        }
    }

    #[test]
    fn checked_in_preview_recipes_select_every_shot() {
        let mut count = 0;
        let preview_dir = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../..",
            "/docs/contributing/previews"
        ));
        for entry in fs::read_dir(preview_dir).expect("read preview directory") {
            let path = entry.expect("preview entry").path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("ron") {
                continue;
            }
            let text = fs::read_to_string(&path).expect("read preview recipe");
            let recipe: Recipe = ron::from_str(&text).expect("parse preview recipe");
            assert!(!recipe.shots.is_empty(), "{path:?} defines no shots");
            if let Some(concept) = &recipe.concept {
                let repo_root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
                let concept_path = repo_root.join(concept);
                assert!(
                    concept_path.is_file(),
                    "{path:?} references missing concept {}",
                    concept_path.display()
                );
            }
            for shot_name in recipe.shots.keys() {
                let (_, shot, _) =
                    select_single([path.as_os_str().to_owned(), OsString::from(shot_name)])
                        .unwrap_or_else(|error| panic!("{path:?} {shot_name}: {error}"));
                if matches!(shot.mount, Mount::Interior) {
                    let interior = shot.interior.expect("interior shot names a camera");
                    interior.validate().expect("checked-in camera is valid");
                    assert!(shot.pose.is_none() && shot.view.is_none());
                }
                count += 1;
            }
        }
        assert!(count > 0, "expected checked-in preview recipes");
    }

    #[test]
    fn creature_framing_orbit_angles_and_turnaround_circle_the_subject() {
        let base = CreatureFraming {
            elevation_degrees: 0.0,
            distance_m: 3.0,
            ..CreatureFraming::default()
        };
        let front = CreatureFraming {
            azimuth_degrees: 0.0,
            ..base
        }
        .camera_spec(None);
        assert!(
            (front.eye - front.target).abs_diff_eq(Vec3::new(0.0, 0.0, 3.0), 1e-5),
            "azimuth 0 places the camera directly in front (+Z)"
        );

        let side = CreatureFraming {
            azimuth_degrees: -90.0,
            ..base
        }
        .camera_spec(None);
        assert!(
            (side.eye - side.target).abs_diff_eq(Vec3::new(-3.0, 0.0, 0.0), 1e-5),
            "azimuth -90 places the camera on the -X profile side"
        );

        let back = CreatureFraming {
            azimuth_degrees: 180.0,
            ..base
        }
        .camera_spec(None);
        assert!(
            (back.eye - back.target).abs_diff_eq(Vec3::new(0.0, 0.0, -3.0), 1e-5),
            "azimuth 180 places the camera directly behind (-Z)"
        );

        let shot: Shot = ron::from_str(
            "#![enable(implicit_some)] (mount: Creature, pose: (clip: \"WormIdle\", frame: 0), framing: (distance_m: 3.0))",
        )
        .expect("syntactically valid creature shot");
        let cameras = shot.turnaround_cameras(None).expect("creature turnaround");
        assert_eq!(cameras.len(), 4);
        for camera in &cameras {
            assert!(
                ((camera.eye - camera.target).length() - 3.0).abs() < 1e-4,
                "every turnaround angle keeps the configured distance"
            );
        }
    }

    #[test]
    fn creature_recipes_require_a_model_and_single_pose_and_check_framing() {
        let pose = r#"pose: (clip: "WormIdle", frame: 0)"#;
        for (model, fields, diagnostic) in [
            ("", pose.to_owned(), "requires a model"),
            ("ice_worm", String::new(), "requires a named clip and frame"),
            (
                "ice_worm",
                r#"pose: (clip: "", frame: 0)"#.into(),
                "requires a named clip and frame",
            ),
            (
                "ice_worm",
                r#"pose: (clip: "WormIdle", frame: 0, overlay: (clip: "WormBite", frame: 0))"#
                    .into(),
                "cannot use an actor pose overlay",
            ),
            (
                "ice_worm",
                format!("{pose}, framing: (distance_m: 0.0)"),
                "distance_m must be positive",
            ),
            (
                "ice_worm",
                format!("{pose}, framing: (origin_height_m: inf)"),
                "origin_height_m must be finite",
            ),
            (
                "ice_worm",
                format!("{pose}, framing: (elevation_degrees: 90.0)"),
                "elevation_degrees must be between -90 and 90",
            ),
            (
                "ice_worm",
                format!("{pose}, framing: (azimuth_degrees: inf)"),
                "azimuth_degrees must be finite",
            ),
            (
                "ice_worm",
                format!("{pose}, framing: (fov_degrees: 180.0)"),
                "fov_degrees must be between 0 and 180",
            ),
        ] {
            let shot = ron::from_str(&format!(
                "#![enable(implicit_some)] (mount: Creature, {fields})"
            ))
            .expect("syntactically valid creature shot");
            let error = recipe_model(model.into(), None, &shot).expect_err("invalid creature shot");
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn cli_plan_supports_batch_sheet_turnaround_filmstrip_lighting_and_rejects_conflicts() {
        let sawjaw = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../..",
            "/docs/contributing/previews/sawjaw.ron"
        );
        let sheet = plan(
            [
                sawjaw,
                "roost",
                "flight",
                "--sheet",
                "/tmp/sawjaw-sheet.png",
            ]
            .map(OsString::from),
        )
        .expect("multi-shot sheet plan");
        assert_eq!(sheet.jobs.len(), 2);
        assert!(matches!(
            sheet.output_mode,
            OutputMode::ContactSheet { ref output, columns: None } if output == Path::new("/tmp/sawjaw-sheet.png")
        ));

        let sawjaw_recipe: Recipe =
            ron::from_str(&fs::read_to_string(sawjaw).expect("read sawjaw recipe"))
                .expect("parse sawjaw recipe");
        let expected_shot_count = sawjaw_recipe.shots.len();
        let all_dir = plan([sawjaw, "--all", "--out-dir", "/tmp/sawjaw"].map(OsString::from))
            .expect("--all with --out-dir");
        assert_eq!(all_dir.jobs.len(), expected_shot_count);
        assert!(
            matches!(all_dir.output_mode, OutputMode::PerJob(ref paths) if paths.len() == expected_shot_count)
        );

        let turnaround = plan(
            [
                sawjaw,
                "flight",
                "--turnaround",
                "--lighting",
                "neutral_studio",
                "/tmp/turn.png",
            ]
            .map(OsString::from),
        )
        .expect("turnaround with lighting override");
        assert_eq!(turnaround.jobs.len(), 1);
        assert_eq!(turnaround.jobs[0].mode, CaptureMode::Turnaround);
        assert_eq!(turnaround.jobs[0].lighting, PreviewLighting::NeutralStudio);
        assert_eq!(turnaround.total_captures(), 4);

        let strip =
            plan([sawjaw, "flight", "--filmstrip", "6", "/tmp/strip.png"].map(OsString::from))
                .expect("filmstrip plan");
        assert_eq!(
            strip.jobs[0].mode,
            CaptureMode::Filmstrip(Filmstrip {
                frames: 6,
                start_frame: None,
                end_frame: None,
            })
        );
        assert_eq!(strip.total_captures(), 6);

        let interior = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../..",
            "/docs/contributing/previews/worm-nest-interior.ron"
        );
        for (args, diagnostic) in [
            (
                vec![sawjaw, "flight", "out.png", "--out-dir", "/tmp/shots"],
                "Cannot combine --output and --out-dir",
            ),
            (
                vec![sawjaw, "flight", "--turnaround", "--filmstrip", "4"],
                "Cannot combine --turnaround and --filmstrip",
            ),
            (
                vec![sawjaw, "roost", "flight", "/tmp/one.png"],
                "Multiple shots require --sheet",
            ),
            (
                vec![sawjaw, "flight", "--columns", "2"],
                "--columns requires --sheet",
            ),
            (
                vec![interior, "gallery-north", "--turnaround"],
                "Shot \"gallery-north\": Turnaround capture is not supported for Interior or Rack",
            ),
            (
                vec![interior, "gallery-north", "--filmstrip", "4"],
                "Shot \"gallery-north\": Filmstrip capture requires a shot with a pose",
            ),
            (
                vec![sawjaw, "flight", "--lighting", "bogus"],
                LIGHTING_NAMES,
            ),
        ] {
            let Err(error) = plan(args.into_iter().map(OsString::from)) else {
                panic!("expected invalid CLI plan for {diagnostic}");
            };
            assert!(error.contains(diagnostic), "{error} lacks {diagnostic}");
        }

        // Bad model paths and invalid effect transforms fail upfront during `plan` with shot context.
        let bad_shot: Shot = ron::from_str(
            "#![enable(implicit_some)] (mount: Actor, effects: [(model: \"not_a_glb.txt\", socket: \"head\")])",
        )
        .expect("syntactically valid actor shot");
        let err = validate_shot_assets("", &bad_shot).expect_err("invalid effect model path");
        assert!(
            err.contains("Expected a registry name or .glb path"),
            "{err}"
        );

        let bad_scale: Shot = ron::from_str(
            "#![enable(implicit_some)] (mount: Actor, effects: [(model: \"methane_slug\", socket: \"head\", scale: 0.0)])",
        )
        .expect("syntactically valid actor shot");
        let err = validate_shot_assets("", &bad_scale).expect_err("invalid effect scale");
        assert!(err.contains("Invalid effect scale"), "{err}");
    }

    #[test]
    fn interior_recipes_require_a_model_and_camera_and_reject_actor_fields() {
        let camera = "interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0))";
        let valid: Shot = ron::from_str(&format!(
            "#![enable(implicit_some)] (mount: Interior, {camera})"
        ))
        .expect("syntactically valid interior shot");
        assert_eq!(
            recipe_model("worm_nest_interior".into(), None, &valid).expect("valid interior shot"),
            "worm_nest_interior",
        );

        for (model, fields, diagnostic) in [
            (
                "worm_nest_interior",
                "mount: Interior".to_owned(),
                "requires interior camera framing",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (inf, 2.0, -27.0), look_at: (0.0, 2.6, -40.0))"
                    .into(),
                "eye must be finite",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0), fov_degrees: 180.0)".to_string(),
                "fov_degrees must be less than 180",
            ),
            (
                "worm_nest_interior",
                format!("mount: Interior, {camera}, pose: (clip: \"Idle\", frame: 0)"),
                "no actor to pose",
            ),
        ] {
            let shot: Shot = ron::from_str(&format!("#![enable(implicit_some)] ({fields})"))
                .expect("syntactically valid interior shot");
            let error = recipe_model(model.into(), None, &shot).expect_err("invalid interior shot");
            assert!(error.contains(diagnostic), "{error} lacks {diagnostic}");
        }
    }

    #[test]
    fn actor_companions_parse_defaults_transform_and_reject_invalid_fields() {
        let minimal: Shot = ron::from_str(
            "#![enable(implicit_some)] (mount: Actor, companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25))])",
        )
        .expect("syntactically valid minimal companion shot");
        recipe_model(String::new(), None, &minimal).expect("valid minimal companion shot");
        let companion = minimal
            .companions
            .first()
            .expect("minimal companion is present");
        assert_eq!(companion.yaw_degrees, 0.0, "yaw defaults to facing +Z");
        assert!(companion.pose.is_none(), "pose defaults to none");
        assert!(
            companion.node_rotations.is_empty(),
            "node rotations default to none"
        );
        assert!(
            (companion.transform().rotation * Vec3::Z).abs_diff_eq(Vec3::Z, 1e-5),
            "a default yaw leaves the companion facing +Z"
        );

        let full: Shot = ron::from_str(
            "#![enable(implicit_some)] (mount: Actor, companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25), yaw_degrees: 180.0, pose: (clip: \"PetVellik\", frame: 27), node_rotations: {\"Vellik Crown\": (15.0, 0.0, 0.0)})])",
        )
        .expect("syntactically valid full companion shot");
        recipe_model(String::new(), None, &full).expect("valid full companion shot");
        let companion = full.companions.first().expect("full companion is present");
        let transform = companion.transform();
        assert!(
            transform
                .translation
                .abs_diff_eq(ACTOR_ORIGIN + Vec3::new(0.0, 0.0, 2.25), 1e-5),
            "the companion offset is relative to the actor origin"
        );
        assert!(
            (transform.rotation * Vec3::Z).abs_diff_eq(Vec3::NEG_Z, 1e-5),
            "a 180 degree yaw turns the companion's +Z to -Z"
        );
        let pose = companion
            .pose
            .as_ref()
            .expect("full companion pose is present");
        assert_eq!(pose.clip, "PetVellik");
        assert_eq!(pose.frame, 27);
        assert_eq!(
            companion.node_rotations.get("Vellik Crown"),
            Some(&[15.0, 0.0, 0.0])
        );

        let companion = "companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25))]";
        for (fields, diagnostic) in [
            (
                format!(
                    "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0)), {companion}"
                ),
                "require an Actor mount",
            ),
            (
                format!("mount: Socket(\"sword_grip_right\"), {companion}"),
                "require an Actor mount",
            ),
            (
                format!("mount: Creature, pose: (clip: \"WormIdle\", frame: 0), {companion}"),
                "require an Actor mount",
            ),
            (
                "mount: Actor, companions: [(model: \"\", offset: (0.0, 0.0, 2.25))]".to_owned(),
                "requires a model",
            ),
            (
                "mount: Actor, companions: [(model: \"vellik\", offset: (inf, 0.0, 2.25))]".into(),
                "offset must be finite",
            ),
            (
                "mount: Actor, companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25), yaw_degrees: inf)]".into(),
                "yaw_degrees must be finite",
            ),
            (
                "mount: Actor, companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25), pose: (clip: \"\", frame: 0))]".into(),
                "requires a named clip",
            ),
            (
                "mount: Actor, companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25), node_rotations: {\"Vellik Crown\": (inf, 0.0, 0.0)})]".into(),
                "node rotation for \"Vellik Crown\" must be finite",
            ),
            (
                "mount: Actor, companions: [(model: \"vellik\", offset: (0.0, 0.0, 2.25), node_rotations: {\"\": (0.0, 0.0, 0.0)})]".into(),
                "requires a node name",
            ),
        ] {
            let shot: Shot = ron::from_str(&format!("#![enable(implicit_some)] ({fields})"))
                .expect("syntactically valid companion shot");
            let error =
                recipe_model(String::new(), None, &shot).expect_err("invalid companion shot");
            assert!(error.contains(diagnostic), "{error} lacks {diagnostic}");
        }
    }

    #[test]
    fn actor_custom_cameras_frame_from_actor_origin_and_reject_invalid_fields() {
        let camera = "camera: (eye: (1.5, 1.6, 3.3), look_at: (0.0, 1.1, 0.2))";
        let minimal: Shot = ron::from_str(&format!(
            "#![enable(implicit_some)] (mount: Actor, {camera})"
        ))
        .expect("syntactically valid minimal Actor camera shot");
        recipe_model(String::new(), None, &minimal).expect("valid minimal Actor camera shot");
        let framing = minimal.camera.expect("Actor camera is present");
        assert_eq!(
            framing.fov_degrees, DEFAULT_ACTOR_FOV_DEGREES,
            "an omitted fov_degrees defaults to the default Actor view's field of view"
        );
        let (transform, projection, parent) = minimal.camera_spec(None).to_components();
        assert!(
            parent.is_none(),
            "an Actor custom camera has no floor parent"
        );
        assert!(
            transform
                .translation
                .abs_diff_eq(ACTOR_ORIGIN + Vec3::from(framing.eye), 1e-5),
            "the custom eye is relative to the actor origin"
        );
        let expected_look_at = ACTOR_ORIGIN + Vec3::from(framing.look_at);
        assert!(
            (transform.rotation * Vec3::NEG_Z)
                .abs_diff_eq((expected_look_at - transform.translation).normalize(), 1e-4),
            "the custom camera looks at the actor-origin-relative look_at"
        );
        let Projection::Perspective(projection) = projection else {
            panic!("an Actor custom camera is a perspective projection");
        };
        assert!(
            (projection.fov - DEFAULT_ACTOR_FOV_DEGREES.to_radians()).abs() < 1e-5,
            "the custom camera uses the defaulted field of view"
        );

        let explicit: Shot = ron::from_str(
            "#![enable(implicit_some)] (mount: Actor, camera: (eye: (1.5, 1.6, 3.3), look_at: (0.0, 1.1, 0.2), fov_degrees: 40.0))",
        )
        .expect("syntactically valid Actor camera shot");
        recipe_model(String::new(), None, &explicit).expect("valid Actor camera shot");

        for (fields, diagnostic) in [
            (
                format!("mount: Socket(\"sword_grip_right\"), {camera}"),
                "require an Actor mount",
            ),
            (
                format!("mount: Rack, {camera}"),
                "require an Actor mount",
            ),
            (
                format!("mount: Ground, {camera}"),
                "require an Actor mount",
            ),
            (
                format!(
                    "mount: Creature, pose: (clip: \"WormIdle\", frame: 0), {camera}"
                ),
                "require an Actor mount",
            ),
            (
                format!(
                    "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0)), {camera}"
                ),
                "require an Actor mount",
            ),
            (
                format!("mount: Actor, view: Front, {camera}"),
                "instead of a preset view",
            ),
            (
                "mount: Actor, camera: (eye: (inf, 1.6, 3.3), look_at: (0.0, 1.1, 0.2))".into(),
                "eye must be finite",
            ),
            (
                "mount: Actor, camera: (eye: (1.5, 1.6, 3.3), look_at: (0.0, inf, 0.2))".into(),
                "look_at must be finite",
            ),
            (
                "mount: Actor, camera: (eye: (1.5, 1.6, 3.3), look_at: (1.5, 1.6, 3.3))".into(),
                "must not coincide",
            ),
            (
                "mount: Actor, camera: (eye: (1.5, 1.6, 3.3), look_at: (0.0, 1.1, 0.2), fov_degrees: inf)".into(),
                "fov_degrees must be positive and finite",
            ),
            (
                "mount: Actor, camera: (eye: (1.5, 1.6, 3.3), look_at: (0.0, 1.1, 0.2), fov_degrees: 0.0)".into(),
                "fov_degrees must be positive and finite",
            ),
            (
                "mount: Actor, camera: (eye: (1.5, 1.6, 3.3), look_at: (0.0, 1.1, 0.2), fov_degrees: 180.0)".into(),
                "fov_degrees must be less than 180",
            ),
        ] {
            let shot: Shot = ron::from_str(&format!("#![enable(implicit_some)] ({fields})"))
                .expect("syntactically valid Actor camera shot");
            let error =
                recipe_model(String::new(), None, &shot).expect_err("invalid Actor camera shot");
            assert!(error.contains(diagnostic), "{error} lacks {diagnostic}");
        }
    }
}
