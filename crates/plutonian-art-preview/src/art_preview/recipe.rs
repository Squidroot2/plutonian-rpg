use bevy::{asset::AssetPath, prelude::*};
use plutonian_rpg::runtime::content::BodyBuild;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

pub(super) const USAGE: &str = "Usage: plutonian-art-preview <recipe.ron> <shot> [output.png]";
pub(super) const LOCAL_FILES: &str = "preview-files";
pub(super) const ACTOR_ORIGIN: Vec3 = Vec3::new(0.5, -0.15, -4.8);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    #[serde(default)]
    model: String,
    pickup_model: Option<String>,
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

    fn camera(self) -> (Transform, Projection) {
        perspective_camera(
            Vec3::from(self.eye),
            Vec3::from(self.look_at),
            self.fov_degrees,
        )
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

    fn camera(self) -> (Transform, Projection) {
        perspective_camera(
            ACTOR_ORIGIN + Vec3::from(self.eye),
            ACTOR_ORIGIN + Vec3::from(self.look_at),
            self.fov_degrees,
        )
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CreatureFraming {
    pub origin_height_m: f32,
    target_height_m: f32,
    distance_m: f32,
}

impl Default for CreatureFraming {
    fn default() -> Self {
        Self {
            origin_height_m: 0.0,
            target_height_m: 0.5,
            distance_m: plutonian_rpg::runtime::camera::Orbit::default().distance,
        }
    }
}

impl CreatureFraming {
    fn validate(self) -> Result<(), String> {
        for (field, value) in [
            ("origin_height_m", self.origin_height_m),
            ("target_height_m", self.target_height_m),
            ("distance_m", self.distance_m),
        ] {
            if !value.is_finite() {
                return Err(format!("Creature framing {field} must be finite"));
            }
        }
        if self.distance_m <= 0.0 {
            return Err("Creature framing distance_m must be positive".into());
        }
        Ok(())
    }

    fn camera(self) -> (Transform, Projection) {
        const EYE_DIRECTION: Vec3 = Vec3::new(-0.8, 0.32, 0.6);
        const FOV_DEGREES: f32 = 35.0;
        let target = Vec3::Y * (self.origin_height_m + self.target_height_m);
        let eye = target + EYE_DIRECTION.normalize() * self.distance_m;
        perspective_camera(eye, target, FOV_DEGREES)
    }
}

impl Shot {
    pub(super) fn camera(&self, floor: Option<Entity>) -> (Transform, Projection, Option<Entity>) {
        let default_view = match self.mount {
            Mount::Creature => {
                let (transform, projection) = self.framing.unwrap_or_default().camera();
                return (transform, projection, floor);
            }
            Mount::Interior => {
                let (transform, projection) = self.interior.unwrap_or_default().camera();
                return (transform, projection, None);
            }
            Mount::Actor => {
                if let Some(camera) = self.camera {
                    let (transform, projection) = camera.camera();
                    return (transform, projection, None);
                }
                View::Front
            }
            Mount::Socket(_) => View::Hand,
            Mount::Rack => View::Rack,
            Mount::Ground => View::Ground,
        };
        let view = self.view.unwrap_or(default_view);
        let (transform, projection) = view.camera();
        let parent = if matches!(view, View::Ground) {
            floor
        } else {
            None
        };
        (transform, projection, parent)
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
    fn camera(self) -> (Transform, Projection) {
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
            Self::Ground => (Vec3::new(0.95, 1.38, 1.45), Vec3::new(0.0, 0.14, 0.0), 27.0),
        };
        let origin = if matches!(self, Self::Rack | Self::Ground) {
            Vec3::ZERO
        } else {
            ACTOR_ORIGIN
        };
        perspective_camera(origin + eye, origin + target, fov_degrees)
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

pub(super) fn select(
    args: impl IntoIterator<Item = OsString>,
) -> Result<(String, Shot, PathBuf), String> {
    let mut args = args.into_iter();
    let recipe_path = PathBuf::from(args.next().ok_or(USAGE)?);
    let name = args
        .next()
        .and_then(|name| name.into_string().ok())
        .ok_or(USAGE)?;
    let output = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    let bytes = fs::read(&recipe_path)
        .map_err(|error| format!("Could not read {}: {error}", recipe_path.display()))?;
    let mut recipe: Recipe = ron::de::from_bytes(&bytes)
        .map_err(|error| format!("Invalid recipe {}: {error}", recipe_path.display()))?;
    let shot = recipe.shots.remove(&name).ok_or_else(|| {
        let names = recipe.shots.keys().cloned().collect::<Vec<_>>().join(", ");
        format!(
            "No shot {name:?} in {}. Available shots: {names}",
            recipe_path.display()
        )
    })?;
    if shot.hide_model && !shot.effects.is_empty() {
        return Err("A shot that hides the model cannot mount effects on it".into());
    }
    let model = recipe_model(recipe.model, recipe.pickup_model, &shot)?;
    let output = match output {
        Some(path) => path,
        None if !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)) =>
        {
            std::env::temp_dir().join(format!("plutonian-art-{name}.png"))
        }
        None => return Err("Supply an output path for a shot with spaces or punctuation".into()),
    };
    if output
        .extension()
        .is_none_or(|extension| extension != "png")
    {
        return Err("The screenshot path must end in .png".into());
    }
    Ok((model, shot, output))
}

fn recipe_model(model: String, pickup: Option<String>, shot: &Shot) -> Result<String, String> {
    validate_companions(shot)?;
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
    use super::*;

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
            for shot_name in recipe.shots.keys() {
                let (_, shot, _) = select([path.as_os_str().to_owned(), OsString::from(shot_name)])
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
        let (transform, projection, parent) = minimal.camera(None);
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
