use super::{areas, builds, expectations, gear, geometry, inventory, rig};

use glam::{Mat4, Vec3};
use plutonian_asset_contracts::enemy::{
    ENEMY_MODELS, EnemyModel, charger_roach, frost_puff, spitter_roach,
};
use plutonian_asset_contracts::models::CHARACTER_MODEL;
use plutonian_content::{
    Areas, BARE_MARKING_FIT, Catalog, EquipmentSlot, GROWTH_FACET_MATERIAL, GrowthStyle, ItemKind,
    Items, MARKING_MATERIAL, MarkingStyle, SurfaceRole, marking_fit, read_ron,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Bounds of one primitive in its mesh's local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// One morph target of a mesh, with the bounds it gives each primitive at
/// full weight.
#[derive(Clone, Debug)]
pub struct MorphTarget {
    pub name: String,
    pub default_weight: f32,
    /// Morphed bounds by primitive; `None` where the target is absent.
    pub bounds: Vec<Option<Bounds>>,
    /// Largest vertex displacement, in metres.
    pub max_displacement_m: f32,
}

pub enum Transform {
    Matrix([[f32; 4]; 4]),
    Trs {
        translation: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    },
}

pub struct Node {
    pub name: Option<String>,
    pub transform: Transform,
    pub mesh: Option<usize>,
    pub children: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Property {
    Translation,
    Rotation,
    Scale,
}

pub struct Track {
    pub node: usize,
    pub property: Property,
    pub times: Vec<f32>,
    /// Translation and scale use the first three components.
    pub values: Vec<[f32; 4]>,
}

pub struct Animation {
    pub name: String,
    pub duration_s: Option<f32>,
    pub tracks: Vec<Track>,
    pub drives_morph_weights: bool,
}

/// Decoded GLB data used by the model checks.
pub struct Model {
    pub scenes: Vec<Vec<usize>>,
    pub meshes: Vec<Vec<Bounds>>,
    /// Per-primitive glTF material indices, parallel to `meshes`.
    pub mesh_primitive_materials: Vec<Vec<Option<usize>>>,
    /// Morph targets by mesh index; empty for a mesh without any.
    pub morph_targets: Vec<Vec<MorphTarget>>,
    /// Exported material names, in glTF order (empty for unnamed).
    pub materials: Vec<String>,
    pub nodes: Vec<Node>,
    pub has_skin: bool,
    pub has_external_images: bool,
    pub has_external_buffers: bool,
    pub animations: Vec<Animation>,
    /// Every scene triangle in world space (scene 0 pose), for geometry
    /// probes such as transition landing checks.
    pub world_triangles: Vec<[Vec3; 3]>,
    pub decode_failures: Vec<String>,
}

impl Model {
    pub(super) fn animation(&self, name: &str) -> Option<&Animation> {
        self.animations.iter().find(|clip| clip.name == name)
    }

    pub(super) fn node_index(&self, name: &str) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| node.name.as_deref() == Some(name))
    }
}

#[derive(Default)]
pub(super) struct Failures(pub(super) Vec<String>);

impl Failures {
    pub(super) fn add(
        &mut self,
        path: impl std::fmt::Display,
        expectation: impl std::fmt::Display,
    ) {
        self.0.push(format!("{path}: {expectation}"));
    }

    pub(super) fn require(&mut self, pass: bool, path: &str, message: impl std::fmt::Display) {
        if !pass {
            self.add(path, message);
        }
    }
}

/// Checks the inventory and model contracts relative to the repository root.
pub fn check_repository(root: &Path) -> Vec<String> {
    let mut failures = Failures::default();
    let items = inventory::load_items(root, &mut failures);
    let gear = gear::load(root, &mut failures);
    let paths = inventory::model_paths(root, items.as_ref(), gear.as_ref(), &mut failures);
    let models = inventory::load_models(root, &paths, &mut failures);
    for (path, model) in &models {
        check_structure(path, model, &mut failures);
    }
    let areas_path = Path::new("data").join(Areas::PATH.trim_start_matches("data://"));
    let areas = match read_ron::<Areas>(root.join(&areas_path)) {
        Ok(areas) => Some(areas),
        Err(error) => {
            failures.add(areas_path.display(), error);
            None
        }
    };
    areas::check(&paths, &models, areas.as_ref(), &mut failures);
    check_enemies(ENEMY_MODELS, &models, &mut failures);
    check_roach_variant_continuity(&models, &mut failures);
    check_frost_puff_continuity(&models, &mut failures);
    if let Some(character) = models.get(CHARACTER_MODEL) {
        check_surface_roles(CHARACTER_MODEL, character, &mut failures);
        builds::check(character, &mut failures);
        check_growths(character, &models, &mut failures);
        check_markings(character, &models, &mut failures);
        rig::check_character(character, &models, gear.as_ref(), &mut failures);
        if let Some(items) = &items {
            rig::check_weapons(character, items, &models, &mut failures);
        }
    }
    if let Some(items) = &items {
        check_marking_fits(items, &models, &mut failures);
        inventory::check_pickups(items, &models, &mut failures);
        if let Some(gear) = &gear {
            gear.check_consistency(items, &mut failures);
        }
    }
    inventory::check_trap_fixtures(&models, &mut failures);
    failures.0
}

/// Every registered character surface role must resolve against the
/// character export. Without this gate a renamed or dropped material would turn
/// every tint of that role into a silent no-op at runtime.
fn check_surface_roles(path: &str, model: &Model, failures: &mut Failures) {
    for role in SurfaceRole::ALL
        .into_iter()
        .filter(|role| role.on_character())
    {
        let material = role.material_name();
        failures.require(
            model.materials.iter().any(|name| name == material),
            path,
            format!("expected surface material {material:?} for {role:?}"),
        );
    }
}

/// Shared Plutonian cranium apex in Bevy rest space (`Y` up, `+Z` forward).
const CRANIUM_APEX_Y_M: f32 = 1.95;
/// Lowest seated root height on the cranium so a growth never drops into the neck.
const GROWTH_MIN_Y_M: f32 = 1.50;
/// Maximum crown height above the floor in rest pose.
const GROWTH_MAX_Y_M: f32 = 2.45;
/// Forward limit in Bevy `+Z` keeping growths clear of the eyes (`Z = 0.239 m`).
const GROWTH_MAX_FORWARD_Z_M: f32 = 0.16;
/// Rearward extent limit in Bevy `-Z`.
const GROWTH_MIN_REAR_Z_M: f32 = -0.60;
/// Lateral half-width limit in Bevy `±X`.
const GROWTH_MAX_LATERAL_X_M: f32 = 0.50;

/// Bounds a marking must stay within in Bevy rest space, so it clears the
/// eyes and the ground and stays near the body it dresses.
const MARKING_MIN_M: Vec3 = Vec3::new(-0.65, 0.35, -0.50);
const MARKING_MAX_M: Vec3 = Vec3::new(0.65, 1.80, 0.55);

/// Every registered crystalline head growth must export as a rigid head-bone
/// attachment with the tintable primary facet material and rest-space bounds
/// seated on the shared Plutonian skull under an identity local transform.
fn check_growths(character: &Model, models: &BTreeMap<String, Model>, failures: &mut Failures) {
    let Some(head) = bone_world(character, "head", failures) else {
        return;
    };
    for &style in GrowthStyle::ALL {
        let path = style.model_path();
        let Some((min, max)) =
            check_rigid_piece(path, GROWTH_FACET_MATERIAL, head, models, failures)
        else {
            continue;
        };
        failures.require(
            min.y < CRANIUM_APEX_Y_M && min.y >= GROWTH_MIN_Y_M && max.y > CRANIUM_APEX_Y_M,
            path,
            format!(
                "identity mount on head must seat in the cranium ({GROWTH_MIN_Y_M}..{CRANIUM_APEX_Y_M}) and rise above it (found Y {:.3}..{:.3})",
                min.y, max.y
            ),
        );
        failures.require(
            max.y <= GROWTH_MAX_Y_M
                && max.z <= GROWTH_MAX_FORWARD_Z_M
                && min.z >= GROWTH_MIN_REAR_Z_M
                && min.x.abs() <= GROWTH_MAX_LATERAL_X_M
                && max.x.abs() <= GROWTH_MAX_LATERAL_X_M,
            path,
            format!("identity mount on head exceeds skull envelope (bounds {min:?} to {max:?})"),
        );
    }
}

/// Every registered marking must export as a rigid spine-bone attachment with
/// the tintable marking material, seated around the torso.
fn check_markings(character: &Model, models: &BTreeMap<String, Model>, failures: &mut Failures) {
    let Some(spine) = bone_world(character, "spine", failures) else {
        return;
    };
    for &style in MarkingStyle::ALL {
        let path = style.model_path();
        let Some((min, max)) = check_rigid_piece(path, MARKING_MATERIAL, spine, models, failures)
        else {
            continue;
        };
        failures.require(
            min.cmpge(MARKING_MIN_M).all() && max.cmple(MARKING_MAX_M).all(),
            path,
            format!("identity mount on spine exceeds torso envelope (bounds {min:?} to {max:?})"),
        );
    }
}

/// A marking with fits must have one for the bare body and one for every body
/// item, or it would vanish when that item is worn.
fn check_marking_fits(items: &Items, models: &BTreeMap<String, Model>, failures: &mut Failures) {
    let garments: Vec<ItemKind> = items
        .ids()
        .filter(|&id| items[id].fits_slot(EquipmentSlot::Body))
        .collect();
    let expected: BTreeSet<&str> = garments
        .iter()
        .map(ItemKind::as_str)
        .chain([BARE_MARKING_FIT])
        .collect();
    for &style in MarkingStyle::ALL {
        let path = style.model_path();
        let Some(model) = models.get(path) else {
            continue;
        };
        let fits: BTreeSet<&str> = model
            .nodes
            .iter()
            .filter_map(|node| marking_fit(node.name.as_deref()?))
            .collect();
        failures.require(
            fits.is_empty() || fits == expected,
            path,
            format!("fits must match the body items {expected:?} (found {fits:?})"),
        );
    }
}

fn bone_world(character: &Model, bone: &str, failures: &mut Failures) -> Option<Mat4> {
    let node = require_node(character, CHARACTER_MODEL, bone, failures)?;
    let parents = rig::parents(character, failures);
    rig::node_world_matrix(character, &parents, node, failures)
}

/// Check the shared contract of a mounted appearance model,
/// and return its rest-space bounds under an identity mount on `bone`.
fn check_rigid_piece(
    path: &str,
    material: &str,
    bone: Mat4,
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) -> Option<(Vec3, Vec3)> {
    // Inventory loading already reports missing or unreadable GLBs.
    let model = models.get(path)?;
    failures.require(
        !model.has_skin,
        path,
        "appearance model must be rigid (no skin)",
    );
    failures.require(
        model.animations.is_empty(),
        path,
        "appearance model must not carry animation clips",
    );
    failures.require(
        model.materials.iter().any(|name| name == material),
        path,
        format!("expected tintable material {material:?}"),
    );
    let primitives = geometry::primitive_bounds(model)
        .inspect_err(|error| failures.add(path, error))
        .ok()?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for (local, bounds) in primitives {
        let world = bone * local;
        for x in [bounds.min[0], bounds.max[0]] {
            for y in [bounds.min[1], bounds.max[1]] {
                for z in [bounds.min[2], bounds.max[2]] {
                    let point = world.transform_point3(Vec3::new(x, y, z));
                    min = min.min(point);
                    max = max.max(point);
                }
            }
        }
    }
    Some((min, max))
}

pub(super) fn require_node(
    model: &Model,
    path: &str,
    name: &str,
    failures: &mut Failures,
) -> Option<usize> {
    let node = model.node_index(name);
    failures.require(node.is_some(), path, format!("expected node {name:?}"));
    node
}

fn check_structure(path: &str, model: &Model, failures: &mut Failures) {
    failures.require(model.scenes.len() == 1, path, "expected one scene");
    failures.require(!model.meshes.is_empty(), path, "expected at least one mesh");
    failures.require(!model.has_external_images, path, "external image");
    failures.require(!model.has_external_buffers, path, "external buffer");
    for issue in &model.decode_failures {
        failures.add(path, issue);
    }
}

fn check_enemies(
    registry: &[EnemyModel],
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) {
    for enemy in registry {
        let Some(model) = models.get(enemy.path) else {
            // The inventory reports missing or unreadable models.
            continue;
        };
        let clips = enemy.all_clips();
        check_clip_names(
            enemy.path,
            model,
            clips.clone().map(|clip| clip.name),
            failures,
        );
        for clip in clips {
            check_duration(enemy.path, model, clip.name, clip.duration_s, failures);
        }
    }
}

pub(super) fn check_clip_names<'a>(
    path: &str,
    model: &Model,
    expected: impl IntoIterator<Item = &'a str>,
    failures: &mut Failures,
) {
    failures.require(model.has_skin, path, "expected a skin");
    let expected: BTreeSet<_> = expected.into_iter().collect();
    let mut found = BTreeSet::new();
    for animation in &model.animations {
        if !found.insert(animation.name.as_str()) {
            failures.add(path, format!("duplicate clip {:?}", animation.name));
        }
    }
    for name in expected.difference(&found) {
        failures.add(
            path,
            format!("expected clip {name:?} not found (found: {found:?})"),
        );
    }
    for name in found.difference(&expected) {
        failures.add(path, format!("unexpected clip {name:?}"));
    }
}

pub(super) fn check_duration(
    path: &str,
    model: &Model,
    name: &str,
    expected_s: f32,
    failures: &mut Failures,
) {
    if let Some(clip) = model.animation(name) {
        match clip.duration_s {
            Some(seconds) if (seconds - expected_s).abs() < expectations::DURATION_TOLERANCE_S => {}
            Some(seconds) => failures.add(
                path,
                format!("clip {name:?} expected duration {expected_s:.3} s (found {seconds:.3} s)"),
            ),
            None => failures.add(path, format!("clip {name:?} has no readable duration")),
        }
    }
}

const SEAM_TRANSLATION_TOLERANCE_M: f32 = 0.005;
const SEAM_ROTATION_DOT_MIN: f32 = 0.999;
const MAX_FRAME_TRANSLATION_STEP_M: f32 = 0.06;
const MAX_FRAME_ROTATION_STEP_RAD: f32 = 0.35;

fn check_roach_variant_continuity(models: &BTreeMap<String, Model>, failures: &mut Failures) {
    let variants = [
        (charger_roach::MODEL, charger_roach::RECOVERY_CLIP),
        (spitter_roach::MODEL, spitter_roach::RECOVERY_CLIP),
    ];
    for (variant, recovery_name) in variants {
        check_variant_continuity(&variant, recovery_name, models, failures);
    }
}

fn check_frost_puff_continuity(models: &BTreeMap<String, Model>, failures: &mut Failures) {
    let path = frost_puff::MODEL.path;
    let Some(model) = models.get(path) else {
        return;
    };
    let idle = frost_puff::MODEL.idle.name;
    let death = frost_puff::MODEL.death.name;
    check_clip_seam(path, model, idle, true, idle, false, failures);
    if let Some(hop) = frost_puff::MODEL.locomotion {
        check_clip_seam(path, model, hop.name, true, hop.name, false, failures);
        check_clip_smoothness(path, model, hop.name, failures);
    }
    check_clip_smoothness(path, model, frost_puff::STARTLE_CLIP, failures);
    check_clip_smoothness(path, model, death, failures);
}

fn check_variant_continuity(
    variant: &EnemyModel,
    recovery_name: &str,
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) {
    let path = variant.path;
    let idle = variant.idle.name;
    let Some(attack) = variant.attack.map(|clip| clip.name) else {
        failures.add(path, "expected an attack clip declaration");
        return;
    };
    let crawl = variant.locomotion.map(|clip| clip.name);
    failures.require(
        crawl.is_some(),
        path,
        "expected a locomotion clip declaration",
    );
    let recovery = variant
        .extra_clips
        .iter()
        .find_map(|clip| (clip.name == recovery_name).then_some(clip.name));
    failures.require(
        recovery.is_some(),
        path,
        format!("expected a {recovery_name:?} clip declaration"),
    );
    let Some(model) = models.get(path) else {
        return;
    };
    check_clip_seam(path, model, idle, true, idle, false, failures);
    if let Some(crawl) = crawl {
        check_clip_seam(path, model, crawl, true, crawl, false, failures);
    }
    check_clip_seam(path, model, idle, false, attack, false, failures);
    if let Some(recovery) = recovery {
        check_clip_seam(path, model, attack, true, recovery, false, failures);
        check_clip_seam(path, model, recovery, true, idle, false, failures);
    }
    check_clip_smoothness(path, model, attack, failures);
    if let Some(recovery) = recovery {
        check_clip_smoothness(path, model, recovery, failures);
    }
}

fn check_clip_seam(
    path: &str,
    model: &Model,
    from_name: &str,
    from_end: bool,
    to_name: &str,
    to_end: bool,
    failures: &mut Failures,
) {
    let (Some(from_clip), Some(to_clip)) = (model.animation(from_name), model.animation(to_name))
    else {
        return;
    };
    let to_tracks: BTreeMap<(usize, Property), &Track> = to_clip
        .tracks
        .iter()
        .map(|track| ((track.node, track.property), track))
        .collect();
    for from_track in &from_clip.tracks {
        if from_track.property == Property::Scale {
            continue;
        }
        let Some(to_track) = to_tracks.get(&(from_track.node, from_track.property)) else {
            continue;
        };
        let from_val = if from_end {
            from_track.values.last()
        } else {
            from_track.values.first()
        };
        let to_val = if to_end {
            to_track.values.last()
        } else {
            to_track.values.first()
        };
        let (Some(&a), Some(&b)) = (from_val, to_val) else {
            continue;
        };
        if !samples_match(from_track.property, a, b) {
            let node_name = model
                .nodes
                .get(from_track.node)
                .and_then(|node| node.name.as_deref())
                .unwrap_or("<unnamed>");
            failures.add(
                path,
                format!(
                    "pose seam mismatch between {from_name:?} and {to_name:?} on {node_name:?} ({:?})",
                    from_track.property
                ),
            );
            return;
        }
    }
}

fn check_clip_smoothness(path: &str, model: &Model, clip_name: &str, failures: &mut Failures) {
    let Some(clip) = model.animation(clip_name) else {
        return;
    };
    for track in &clip.tracks {
        if track.property == Property::Scale {
            continue;
        }
        for (index, pair) in track.values.windows(2).enumerate() {
            let too_far = match track.property {
                Property::Translation => {
                    vec3_distance(pair[0], pair[1]) > MAX_FRAME_TRANSLATION_STEP_M
                }
                Property::Rotation => quat_angle(pair[0], pair[1]) > MAX_FRAME_ROTATION_STEP_RAD,
                Property::Scale => false,
            };
            if too_far {
                let node_name = model
                    .nodes
                    .get(track.node)
                    .and_then(|node| node.name.as_deref())
                    .unwrap_or("<unnamed>");
                failures.add(
                    path,
                    format!(
                        "clip {clip_name:?} jumps at sample {index}->{next} on {node_name:?} ({:?})",
                        track.property,
                        next = index + 1
                    ),
                );
                return;
            }
        }
    }
}

fn samples_match(property: Property, a: [f32; 4], b: [f32; 4]) -> bool {
    match property {
        Property::Translation => vec3_distance(a, b) <= SEAM_TRANSLATION_TOLERANCE_M,
        Property::Rotation => quat_abs_dot(a, b) >= SEAM_ROTATION_DOT_MIN,
        Property::Scale => true,
    }
}

fn vec3_distance(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn quat_abs_dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]).abs()
}

fn quat_angle(a: [f32; 4], b: [f32; 4]) -> f32 {
    2.0 * quat_abs_dot(a, b).min(1.0).acos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_asset_contracts::enemy::EnemyClip;

    #[test]
    fn registry_entry_checks_missing_extra_clips_and_durations() {
        const EXTRA: &[EnemyClip] = &[
            EnemyClip::new("FixtureRelease", 0.6),
            EnemyClip::new("FixturePerch", 0.5),
        ];
        let registry = [EnemyModel {
            path: "fixture.glb",
            idle: EnemyClip::new("FixtureIdle", 2.0),
            attack: Some(EnemyClip::new("FixtureAttack", 1.0)),
            death: EnemyClip::new("FixtureDeath", 1.0),
            locomotion: Some(EnemyClip::new("FixtureFlight", 0.8)),
            extra_clips: EXTRA,
            visual_offset: Vec3::ZERO,
        }];
        let model = Model {
            world_triangles: Vec::new(),
            scenes: vec![vec![]],
            meshes: vec![],
            mesh_primitive_materials: vec![],
            morph_targets: vec![],
            materials: vec![],
            nodes: vec![],
            has_skin: true,
            has_external_images: false,
            has_external_buffers: false,
            animations: [
                ("FixtureIdle", 2.0),
                ("FixtureDeath", 0.5),
                ("FixtureFlight", 0.8),
                ("FixtureRelease", 0.3),
            ]
            .map(|(name, seconds)| Animation {
                name: name.into(),
                duration_s: Some(seconds),
                drives_morph_weights: false,
                tracks: vec![],
            })
            .into(),
            decode_failures: vec![],
        };
        let models = BTreeMap::from([(registry[0].path.into(), model)]);
        let mut failures = Failures::default();
        check_enemies(&registry, &models, &mut failures);
        assert_eq!(failures.0.len(), 4);
        assert!(
            failures
                .0
                .iter()
                .any(|f| f.starts_with("fixture.glb: expected clip \"FixtureAttack\" not found"))
        );
        assert!(failures.0.iter().any(|f| {
            f == "fixture.glb: clip \"FixtureDeath\" expected duration 1.000 s (found 0.500 s)"
        }));
        assert!(
            failures
                .0
                .iter()
                .any(|f| f.starts_with("fixture.glb: expected clip \"FixturePerch\" not found"))
        );
        assert!(failures.0.iter().any(|f| {
            f == "fixture.glb: clip \"FixtureRelease\" expected duration 0.600 s (found 0.300 s)"
        }));
    }

    #[test]
    fn clip_seam_and_smoothness_checks_catch_jumps_and_mismatched_transitions() {
        let identity = [0.0, 0.0, 0.0, 1.0];
        let rotated = [0.0, 0.5, 0.0, 0.866_025_4];
        let model = Model {
            world_triangles: Vec::new(),
            scenes: vec![vec![0]],
            meshes: vec![],
            mesh_primitive_materials: vec![],
            morph_targets: vec![],
            materials: vec![],
            nodes: vec![Node {
                name: Some("Body".into()),
                transform: Transform::Trs {
                    translation: [0.0; 3],
                    rotation: identity,
                    scale: [1.0; 3],
                },
                mesh: None,
                children: vec![],
            }],
            has_skin: true,
            has_external_images: false,
            has_external_buffers: false,
            animations: vec![
                Animation {
                    name: "Attack".into(),
                    duration_s: Some(1.0),
                    drives_morph_weights: false,
                    tracks: vec![Track {
                        node: 0,
                        property: Property::Rotation,
                        times: vec![0.0, 0.5, 1.0],
                        values: vec![identity, identity, rotated],
                    }],
                },
                Animation {
                    name: "Recovery".into(),
                    duration_s: Some(1.0),
                    drives_morph_weights: false,
                    tracks: vec![Track {
                        node: 0,
                        property: Property::Rotation,
                        times: vec![0.0, 1.0],
                        values: vec![identity, identity],
                    }],
                },
            ],
            decode_failures: vec![],
        };
        let mut failures = Failures::default();
        check_clip_seam(
            "fixture.glb",
            &model,
            "Attack",
            true,
            "Recovery",
            false,
            &mut failures,
        );
        check_clip_smoothness("fixture.glb", &model, "Attack", &mut failures);
        assert_eq!(failures.0.len(), 2);
        assert!(failures.0[0].contains("pose seam mismatch"));
        assert!(failures.0[1].contains("jumps at sample 1->2"));
    }

    #[test]
    fn surface_roles_must_resolve_against_the_character_export() {
        fn model_with(materials: Vec<String>) -> Model {
            Model {
                world_triangles: Vec::new(),
                scenes: vec![vec![]],
                meshes: vec![],
                mesh_primitive_materials: vec![],
                morph_targets: vec![],
                materials,
                nodes: vec![],
                has_skin: true,
                has_external_images: false,
                has_external_buffers: false,
                animations: vec![],
                decode_failures: vec![],
            }
        }

        let mut failures = Failures::default();
        check_surface_roles(
            "character.glb",
            &model_with(vec!["Some other material".into()]),
            &mut failures,
        );
        // Growth and marking surfaces belong to their own models, checked separately.
        let roles: Vec<_> = SurfaceRole::ALL
            .into_iter()
            .filter(|role| role.on_character())
            .collect();
        assert_eq!(failures.0.len(), roles.len());
        for (role, failure) in roles.iter().zip(&failures.0) {
            assert!(
                failure.contains(role.material_name()),
                "a missing surface names the registered material: {:?}",
                failures.0
            );
        }

        let mut failures = Failures::default();
        check_surface_roles(
            "character.glb",
            &model_with(
                SurfaceRole::ALL
                    .iter()
                    .map(|role| role.material_name().to_owned())
                    .collect(),
            ),
            &mut failures,
        );
        assert!(
            failures.0.is_empty(),
            "registered surfaces resolve: {:?}",
            failures.0
        );
    }

    #[test]
    fn head_growths_require_tintable_material_and_head_frame_placement() {
        let character = Model {
            world_triangles: Vec::new(),
            scenes: vec![vec![0]],
            meshes: vec![],
            mesh_primitive_materials: vec![],
            morph_targets: vec![],
            materials: vec![],
            nodes: vec![Node {
                name: Some("head".into()),
                transform: Transform::Trs {
                    translation: [0.0, 1.3, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0; 3],
                },
                mesh: None,
                children: vec![],
            }],
            has_skin: true,
            has_external_images: false,
            has_external_buffers: false,
            animations: vec![],
            decode_failures: vec![],
        };
        let growth_with = |materials: Vec<String>, min: [f32; 3], max: [f32; 3]| Model {
            world_triangles: Vec::new(),
            scenes: vec![vec![0]],
            meshes: vec![vec![Bounds { min, max }]],
            mesh_primitive_materials: vec![vec![Some(0)]],
            morph_targets: vec![],
            materials,
            nodes: vec![Node {
                name: Some("Prism".into()),
                transform: Transform::Trs {
                    translation: [0.0; 3],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0; 3],
                },
                mesh: Some(0),
                children: vec![],
            }],
            has_skin: false,
            has_external_images: false,
            has_external_buffers: false,
            animations: vec![],
            decode_failures: vec![],
        };

        let sample = GrowthStyle::SweptFan;
        let mut models = BTreeMap::from([(
            sample.model_path().to_owned(),
            growth_with(
                vec!["Some other material".into()],
                [-0.1, 1.85, -0.3],
                [0.1, 2.15, 0.05],
            ),
        )]);
        let mut failures = Failures::default();
        check_growths(&character, &models, &mut failures);
        assert!(
            failures.0.iter().any(|f| f.contains(GROWTH_FACET_MATERIAL)),
            "missing tintable facet material must fail: {:?}",
            failures.0
        );
        assert!(
            failures
                .0
                .iter()
                .any(|f| f.contains("identity mount on head")),
            "unconverted character-space bounds must fail: {:?}",
            failures.0
        );

        models.insert(
            sample.model_path().to_owned(),
            growth_with(
                vec![GROWTH_FACET_MATERIAL.to_owned()],
                [-0.15, 0.45, -0.35],
                [0.15, 0.85, 0.05],
            ),
        );
        let mut failures = Failures::default();
        check_growths(&character, &models, &mut failures);
        assert!(
            failures.0.is_empty(),
            "properly framed head growth must pass: {:?}",
            failures.0
        );
    }
}
