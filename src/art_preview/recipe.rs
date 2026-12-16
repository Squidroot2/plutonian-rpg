use bevy::{asset::AssetPath, prelude::*};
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
    pub framing: Option<CreatureFraming>,
    #[serde(default)]
    pub interior: Option<InteriorFraming>,
    #[serde(default)]
    pub hide_model: bool,
    #[serde(default)]
    pub extra_sockets: Vec<String>,
    #[serde(default)]
    pub effects: Vec<Effect>,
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

impl InteriorFraming {
    fn validate(self) -> Result<(), String> {
        let eye = Vec3::from(self.eye);
        let look_at = Vec3::from(self.look_at);
        if !eye.is_finite() {
            return Err("Interior camera eye must be finite".into());
        }
        if !look_at.is_finite() {
            return Err("Interior camera look_at must be finite".into());
        }
        if eye == look_at {
            return Err("Interior camera eye and look_at must not coincide".into());
        }
        if !self.fov_degrees.is_finite() || self.fov_degrees <= 0.0 {
            return Err("Interior camera fov_degrees must be positive and finite".into());
        }
        if self.fov_degrees >= 180.0 {
            return Err("Interior camera fov_degrees must be less than 180".into());
        }
        Ok(())
    }

    fn camera(self) -> (Transform, Projection) {
        perspective_camera(
            Vec3::from(self.eye),
            Vec3::from(self.look_at),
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
            distance_m: crate::camera::Orbit::default().distance,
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
            Mount::Actor => View::Front,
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
            Self::Front => (Vec3::new(1.5, 1.6, 3.3), Vec3::new(0.0, 1.1, 0.2), 35.0),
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
    if shot.framing.is_some() && !matches!(shot.mount, Mount::Creature) {
        return Err("The framing fields require a Creature mount".into());
    }
    if shot.interior.is_some() && !matches!(shot.mount, Mount::Interior) {
        return Err("The interior camera fields require an Interior mount".into());
    }
    if matches!(shot.view, Some(View::Ground)) && !matches!(shot.mount, Mount::Ground) {
        return Err("The Ground view requires a Ground mount".into());
    }
    let mount_name = match shot.mount {
        Mount::Actor => {
            if !shot.extra_sockets.is_empty() {
                return Err("An Actor shot has no gear extra_sockets".into());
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
    fn ice_worm_recipe_selects_its_own_idle_and_bite_clips() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/ice-worm.ron"
        );
        for (name, clip) in [("idle", "WormIdle"), ("bite", "WormBite")] {
            let (model, shot, _) =
                select([path, name].map(Into::into)).expect("checked-in worm shot");
            assert_eq!(model, "ice_worm");
            assert!(matches!(shot.mount, Mount::Creature));
            assert_eq!(shot.pose.expect("creature pose").clip, clip);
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
    fn worm_nest_interior_recipe_selects_opposing_interior_views() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/worm-nest-interior.ron"
        );
        let mut forwards = Vec::new();
        for name in ["gallery-north", "gallery-south"] {
            let (model, shot, _) =
                select([path, name].map(Into::into)).expect("checked-in interior shot");
            assert_eq!(model, "worm_nest_interior");
            assert!(matches!(shot.mount, Mount::Interior));
            assert!(shot.pose.is_none());
            assert!(shot.view.is_none());
            let interior = shot.interior.expect("interior shot names a camera");
            interior.validate().expect("checked-in camera is valid");
            let (transform, _, parent) = shot.camera(None);
            assert!(parent.is_none());
            assert_eq!(transform.translation, Vec3::from(interior.eye));
            let to_target = Vec3::from(interior.look_at) - Vec3::from(interior.eye);
            assert!(
                transform.forward().dot(to_target.normalize()) > 0.99,
                "the camera looks at the framing target"
            );
            forwards.push(*transform.forward());
        }
        assert!(
            forwards[0].dot(forwards[1]) < -0.9,
            "the two gallery views face opposite ways"
        );
    }

    #[test]
    fn interior_shot_without_fov_degrees_uses_the_default_field_of_view() {
        let framing = "eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0)";
        let defaulted: Shot = ron::from_str(&format!(
            "#![enable(implicit_some)] (mount: Interior, interior: ({framing}))"
        ))
        .expect("syntactically valid interior shot");
        let explicit: Shot = ron::from_str(&format!(
            "#![enable(implicit_some)] (mount: Interior, interior: ({framing}, fov_degrees: {DEFAULT_INTERIOR_FOV_DEGREES:?}))"
        ))
        .expect("syntactically valid interior shot");
        let defaulted_fov = defaulted.interior.expect("defaulted camera").fov_degrees;
        assert_eq!(defaulted_fov, DEFAULT_INTERIOR_FOV_DEGREES);
        assert_eq!(
            defaulted_fov,
            explicit.interior.expect("explicit camera").fov_degrees,
        );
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
            ("", format!("mount: Interior, {camera}"), "requires a model"),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.0, -27.0))"
                    .into(),
                "must not coincide",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (inf, 2.0, -27.0), look_at: (0.0, 2.6, -40.0))"
                    .into(),
                "eye must be finite",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, inf, -40.0))"
                    .into(),
                "look_at must be finite",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0), fov_degrees: 0.0)".to_string(),
                "fov_degrees must be positive",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0), fov_degrees: -5.0)".to_string(),
                "fov_degrees must be positive",
            ),
            (
                "worm_nest_interior",
                "mount: Interior, interior: (eye: (0.0, 2.0, -27.0), look_at: (0.0, 2.6, -40.0), fov_degrees: inf)".to_string(),
                "fov_degrees must be positive",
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
            (
                "worm_nest_interior",
                format!("mount: Interior, {camera}, view: Front"),
                "instead of a preset view",
            ),
            (
                "worm_nest_interior",
                format!("mount: Interior, {camera}, hide_model: true"),
                "cannot hide its model",
            ),
            (
                "worm_nest_interior",
                format!("mount: Interior, {camera}, extra_sockets: [\"root\"]"),
                "no actor sockets",
            ),
            (
                "worm_nest_interior",
                format!(
                    "mount: Interior, {camera}, effects: [(model: \"heal_glow\", socket: \"root\")]"
                ),
                "cannot mount effects",
            ),
            (
                "worm_nest_interior",
                format!("mount: Actor, {camera}"),
                "require an Interior mount",
            ),
        ] {
            let shot: Shot = ron::from_str(&format!("#![enable(implicit_some)] ({fields})"))
                .expect("syntactically valid interior shot");
            let error = recipe_model(model.into(), None, &shot).expect_err("invalid interior shot");
            assert!(error.contains(diagnostic), "{error} lacks {diagnostic}");
        }
    }

    #[test]
    fn musket_recipe_selects_the_shot_pose_and_muzzle_effects() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/musket.ron"
        );
        let (model, shot, output) =
            select([path, "shot"].map(OsString::from)).expect("checked-in musket shot");
        assert_eq!(model, "methane_musket_worn");
        assert!(matches!(shot.mount, Mount::Socket(ref socket) if socket == "musket_grip"));
        let pose = shot.pose.expect("fire pose");
        assert_eq!((pose.clip.as_str(), pose.frame), ("MusketFire", 1));
        assert_eq!(shot.effects.len(), 2);
        assert!(
            shot.effects
                .iter()
                .all(|effect| effect.socket == "MusketMuzzle")
        );
        assert_eq!(output, std::env::temp_dir().join("plutonian-art-shot.png"));
    }

    #[test]
    fn ground_shot_selects_the_pickup_export() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/carapace-shield.ron"
        );
        let (model, shot, _) = select([path, "pickup"].map(Into::into)).expect("ground shot");
        assert!(matches!(shot.mount, Mount::Ground));
        assert!(shot.pose.is_none());
        assert_eq!(model, "carapace_shield");
    }

    #[test]
    fn powers_recipe_selects_heal_and_bolt_actor_effects() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/powers.ron"
        );
        let (model, heal, _) = select([path, "heal"].map(Into::into)).expect("heal shot");
        assert!(model.is_empty());
        assert!(matches!(heal.mount, Mount::Actor));
        assert_eq!(heal.effects.len(), 1);
        assert_eq!(heal.effects[0].socket, "root");

        let (_, bolt, _) = select([path, "bolt"].map(Into::into)).expect("bolt shot");
        assert!(matches!(bolt.mount, Mount::Actor));
        assert_eq!(bolt.effects.len(), 2);
        assert!(
            bolt.effects
                .iter()
                .all(|effect| effect.socket == "sword_grip_right")
        );
    }

    #[test]
    fn scatter_pistol_recipe_selects_two_handed_aim_aimed_fire_and_one_hand_hip_shot() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/contributing/previews/scatter-pistol.ron"
        );
        let (_, aim, _) = select([path, "aim"].map(OsString::from)).expect("aim shot");
        let aim_pose = aim.pose.expect("aim pose");
        assert_eq!(
            (aim_pose.clip.as_str(), aim_pose.frame),
            ("PistolMainAim", 0)
        );
        assert!(aim_pose.overlay.is_none());

        let (_, aimed_fire, _) =
            select([path, "aimed-fire"].map(OsString::from)).expect("aimed-fire shot");
        let aimed_fire_pose = aimed_fire.pose.expect("aimed-fire pose");
        assert_eq!(
            (aimed_fire_pose.clip.as_str(), aimed_fire_pose.frame),
            ("PistolMainFire", 1)
        );
        assert!(aimed_fire_pose.overlay.is_none());
        assert_eq!(aimed_fire.effects.len(), 1);
        assert_eq!(aimed_fire.effects[0].socket, "PistolMuzzle");

        let (_, hip_shot, _) = select([path, "shot"].map(OsString::from)).expect("hip shot");
        let hip_pose = hip_shot.pose.expect("hip shot pose");
        assert_eq!((hip_pose.clip.as_str(), hip_pose.frame), ("Idle", 1));
        let overlay = hip_pose.overlay.expect("hip shot overlay");
        assert_eq!(
            (overlay.clip.as_str(), overlay.frame),
            ("PistolMainFire", 1)
        );
    }

    #[test]
    fn background_gear_recipes_select_pickup_and_worn_shots() {
        let cases = [
            ("dagger.ron", "dagger", "dagger_worn", "drawn"),
            ("longsword.ron", "longsword", "longsword_worn", "drawn"),
            ("halberd.ron", "halberd", "halberd_worn", "drawn"),
            ("pickaxe.ron", "pickaxe", "pickaxe_worn", "drawn"),
            (
                "heavy-shield.ron",
                "heavy_shield",
                "heavy_shield_worn",
                "rest",
            ),
            (
                "light-shield.ron",
                "light_shield",
                "light_shield_worn",
                "rest",
            ),
        ];
        for (file, pickup, worn, worn_shot) in cases {
            let path = format!(
                "{}/docs/contributing/previews/{file}",
                env!("CARGO_MANIFEST_DIR")
            );
            let (model, shot, _) =
                select([path.as_str(), "pickup"].map(OsString::from)).expect("pickup shot");
            assert!(matches!(shot.mount, Mount::Ground));
            assert_eq!(model, pickup);

            let (model, shot, _) =
                select([path.as_str(), worn_shot].map(OsString::from)).expect("worn shot");
            assert!(matches!(shot.mount, Mount::Socket(_)));
            assert!(!shot.hide_model);
            assert_eq!(model, worn);
        }
    }

    #[test]
    fn background_armor_recipes_select_pickups_and_worn_sets() {
        let paired_sets = [
            (
                "heavy-armor.ron",
                "heavy_armor",
                "heavy_armor_worn",
                "heavy_helmet_worn",
            ),
            (
                "mining-gear.ron",
                "mining_gear",
                "mining_gear_worn",
                "miner_helmet_worn",
            ),
            (
                "guard-armor.ron",
                "guard_armor",
                "guard_armor_worn",
                "guard_helmet_worn",
            ),
            (
                "common-clothes.ron",
                "common_clothes",
                "common_clothes_worn",
                "explorer_hat_worn",
            ),
        ];
        for (file, pickup, body, helmet) in paired_sets {
            let path = format!(
                "{}/docs/contributing/previews/{file}",
                env!("CARGO_MANIFEST_DIR")
            );
            let (model, shot, _) =
                select([path.as_str(), "pickup"].map(OsString::from)).expect("pickup shot");
            assert!(matches!(shot.mount, Mount::Ground));
            assert_eq!(model, pickup);

            let (model, shot, _) =
                select([path.as_str(), "front"].map(OsString::from)).expect("set front shot");
            assert!(model.is_empty());
            assert!(matches!(shot.mount, Mount::Actor));
            assert_eq!(shot.effects.len(), 2);
            assert_eq!(shot.effects[0].model, body);
            assert_eq!(shot.effects[0].socket, "spine");
            assert_eq!(shot.effects[1].model, helmet);
            assert_eq!(shot.effects[1].socket, "head");
        }

        for (file, pickup, worn) in [
            ("robes.ron", "robes", "robes_worn"),
            ("fine-clothes.ron", "fine_clothes", "fine_clothes_worn"),
        ] {
            let path = format!(
                "{}/docs/contributing/previews/{file}",
                env!("CARGO_MANIFEST_DIR")
            );
            let (model, shot, _) =
                select([path.as_str(), "pickup"].map(OsString::from)).expect("pickup shot");
            assert!(matches!(shot.mount, Mount::Ground));
            assert_eq!(model, pickup);

            let (model, shot, _) =
                select([path.as_str(), "front"].map(OsString::from)).expect("worn front shot");
            assert!(matches!(shot.mount, Mount::Socket(ref socket) if socket == "spine"));
            assert_eq!(model, worn);
        }
    }

    #[test]
    fn holstered_weapon_recipes_select_back_dual_and_run_views() {
        for (file, worn_model, right_holster, left_holster) in [
            (
                "scatter-pistol.ron",
                "scatter_pistol_worn",
                "pistol_holster_right",
                "pistol_holster_left",
            ),
            (
                "shortsword.ron",
                "shortsword_worn",
                "right_hip_holster",
                "left_hip_holster",
            ),
        ] {
            let path = format!(
                "{}/docs/contributing/previews/{file}",
                env!("CARGO_MANIFEST_DIR")
            );
            for (shot_name, view, clip, frame, extra) in [
                ("holstered-back", View::Back, "Idle", 1, &[][..]),
                ("holstered-dual", View::Back, "Idle", 1, &[left_holster][..]),
                ("holstered-run", View::Hip, "Run", 5, &[][..]),
            ] {
                let (model, shot, _) = select([path.as_str(), shot_name].map(OsString::from))
                    .expect("checked-in holster shot");
                assert_eq!(model, worn_model);
                assert!(matches!(shot.mount, Mount::Socket(ref socket) if socket == right_holster));
                assert!(
                    matches!(shot.view, Some(actual) if std::mem::discriminant(&actual) == std::mem::discriminant(&view))
                );
                assert_eq!(shot.extra_sockets, extra);
                let pose = shot.pose.expect("holstered pose");
                assert_eq!((pose.clip.as_str(), pose.frame), (clip, frame));
            }
        }
    }
}
