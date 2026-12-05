mod musket;
mod pistol;
mod powers;
mod spear;
use az::CheckedAs;

use super::{
    Animation, Failures, Model, Property, Transform, check_clip_names, check_duration,
    expectations::*, gear::GearExpectations, geometry::trs, require_node,
};
use crate::{
    content::{ItemKind, Items},
    equipment::{
        BACK_SLING_DIRECTION, EQUIPMENT_SOCKETS, EquipmentSlot, HOLSTER_ROOT_BONE, Handedness,
        LEFT_HIP_HOLSTER_BONE, POLEARM_HOLSTER_BONE, RIGHT_HIP_HOLSTER_BONE, SPINE_BONE,
        STAFF_HOLSTER_BONE, WeaponKind,
    },
    loading::CHARACTER_MODEL,
    player::{
        ACTOR_DEATH_CLIP, CLIPS, PROFILE_CLIPS, SWORD_SLASH_CLIPS, WEAPON_ARM_BONES,
        directional_walk_clips,
    },
    weapon::ATTACK_CLIP_FPS,
};
use bevy::math::{Mat4, Vec3, Vec4};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn check_character(
    model: &Model,
    models: &BTreeMap<String, Model>,
    gear: Option<&GearExpectations>,
    failures: &mut Failures,
) {
    let expected_base = CLIPS.into_iter().chain(std::iter::once(powers::CAST_CLIP));
    match gear {
        Some(gear) => check_clip_names(
            CHARACTER_MODEL,
            model,
            gear.expected_clips(expected_base),
            failures,
        ),
        None => check_clip_names(CHARACTER_MODEL, model, expected_base, failures),
    }
    let spear = socket(
        EquipmentSlot::MainHand,
        Handedness::TwoHanded,
        Some(WeaponKind::Spear),
    );
    require_node(model, CHARACTER_MODEL, spear, failures);
    check_duration(
        CHARACTER_MODEL,
        model,
        CLIPS[ACTOR_DEATH_CLIP],
        ACTOR_DEATH_DURATION_S,
        failures,
    );
    for profile in &PROFILE_CLIPS {
        for &clip in profile.attack_clips() {
            check_duration(
                CHARACTER_MODEL,
                model,
                CLIPS[clip],
                profile.profile.timing().1,
                failures,
            );
        }
    }
    check_directional_walks(model, failures);
    if let Some(gear) = gear {
        gear.check_gear(model, models, failures);
        musket::check(model, models, gear, failures);
        pistol::check(model, models, gear, failures);
    }
    powers::check(model, models, failures);
}

fn check_directional_walks(model: &Model, failures: &mut Failures) {
    let root = require_node(model, CHARACTER_MODEL, HOLSTER_ROOT_BONE, failures);
    let legs = LEGS.map(|name| require_node(model, CHARACTER_MODEL, name, failures));
    for name in directional_walk_clips() {
        let Some(clip) = model.animation(name) else {
            continue;
        };
        for track in clip.tracks.iter().filter(|track| Some(track.node) == root) {
            failures.require(
                track.values.windows(2).all(|pair| pair[0] == pair[1]),
                CHARACTER_MODEL,
                format!("{name}: {:?} moves the root", track.property),
            );
        }
        for (leg, name_of_leg) in legs.into_iter().zip(LEGS) {
            let Some(leg) = leg else {
                continue;
            };
            let animated_loop = clip
                .tracks
                .iter()
                .find(|track| track.node == leg && track.property == Property::Rotation)
                .is_some_and(|track| animated_loop(&track.values));
            failures.require(
                animated_loop,
                CHARACTER_MODEL,
                format!("{name}: {name_of_leg} must animate and loop"),
            );
        }
    }
}

fn animated_loop(values: &[[f32; 4]]) -> bool {
    let (Some(first), Some(last)) = (values.first(), values.last()) else {
        return false;
    };
    values
        .iter()
        .find(|&value| value != first)
        .is_some_and(|second| values.iter().any(|value| value != first && value != second))
        && Vec4::from_array(*first).distance(Vec4::from_array(*last)) < POSITION_TOLERANCE_M
}

pub(super) fn check_weapons(
    model: &Model,
    items: &Items,
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) {
    let worn = |id| {
        items.require(id).ok()?;
        let path = items[id].worn_model()?;
        Some((path, models.get(path)?))
    };
    spear::check(
        model,
        worn(ItemKind::FieldSpear),
        worn(ItemKind::Trident),
        failures,
    );
    check_staff_holster(model, worn(ItemKind::HushcapStaff), failures);
    check_weapon_holsters(model, items, models, failures);
    check_sword(model, worn(ItemKind::Shortsword), failures);
}

/// Allow room for locomotion bob when resting on a level floor.
pub(super) const HOLSTER_FLOOR_CLEARANCE_M: f32 = 0.15;
/// Hip holsters drop the grip behind the hip, slightly toward the body's
/// centerline; the left mount mirrors this across X, matching
/// `scripts/assets.py`'s authored directions.
const RIGHT_HIP_HOLSTER_DIRECTION: Vec3 = Vec3::new(-0.15, -0.96, -0.24);

fn check_weapon_holsters(
    character: &Model,
    items: &Items,
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) {
    let parents = parents(character, failures);
    let left_hip_direction = Vec3::new(
        -RIGHT_HIP_HOLSTER_DIRECTION.x,
        RIGHT_HIP_HOLSTER_DIRECTION.y,
        RIGHT_HIP_HOLSTER_DIRECTION.z,
    )
    .normalize();
    let mounts = [
        (
            POLEARM_HOLSTER_BONE,
            SPINE_BONE,
            BACK_SLING_DIRECTION.normalize(),
        ),
        (
            RIGHT_HIP_HOLSTER_BONE,
            HOLSTER_ROOT_BONE,
            RIGHT_HIP_HOLSTER_DIRECTION.normalize(),
        ),
        (LEFT_HIP_HOLSTER_BONE, HOLSTER_ROOT_BONE, left_hip_direction),
    ];
    for (name, parent_name, direction) in mounts {
        let Some(index) = require_node(character, CHARACTER_MODEL, name, failures) else {
            continue;
        };
        let parent = require_node(character, CHARACTER_MODEL, parent_name, failures);
        failures.require(
            parent.is_some() && parents[index] == parent,
            CHARACTER_MODEL,
            format!("{name} must follow {parent_name}"),
        );
        failures.require(
            character.nodes[index]
                .transform
                .matrix()
                .z_axis
                .truncate()
                .abs_diff_eq(direction, POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            format!("{name} must point along its authored direction {direction:?}"),
        );
    }
    if let (Some(right), Some(left)) = (
        require_node(character, CHARACTER_MODEL, RIGHT_HIP_HOLSTER_BONE, failures),
        require_node(character, CHARACTER_MODEL, LEFT_HIP_HOLSTER_BONE, failures),
    ) {
        let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let right = character.nodes[right].transform.matrix();
        let left = character.nodes[left].transform.matrix();
        failures.require(
            (mirror * right * mirror).abs_diff_eq(left, POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            "hip holsters must be mirrored",
        );
    }
    for (name, weapon) in [
        (POLEARM_HOLSTER_BONE, WeaponKind::Spear),
        (RIGHT_HIP_HOLSTER_BONE, WeaponKind::Shortsword),
        (LEFT_HIP_HOLSTER_BONE, WeaponKind::Shortsword),
    ] {
        let Some(index) = require_node(character, CHARACTER_MODEL, name, failures) else {
            continue;
        };
        for item in items
            .ids()
            .filter(|&item| items[item].weapon() == Some(weapon))
        {
            if let Some(path) = items[item].worn_model()
                && let Some(model) = models.get(path)
            {
                check_holster_clearance(
                    character,
                    &parents,
                    index,
                    name,
                    path,
                    model,
                    HOLSTER_FLOOR_CLEARANCE_M,
                    failures,
                );
            }
        }
    }
}

/// Minimum rest clearance above flat ground so the holstered staff stays clear during the -0.08 m run bob.
const HOLSTERED_STAFF_FLOOR_CLEARANCE_M: f32 = 0.20;

fn check_staff_holster(model: &Model, worn: Option<(&str, &Model)>, failures: &mut Failures) {
    let Some(holster) = require_node(model, CHARACTER_MODEL, STAFF_HOLSTER_BONE, failures) else {
        return;
    };
    let spine = require_node(model, CHARACTER_MODEL, SPINE_BONE, failures);
    let parents = parents(model, failures);
    failures.require(
        spine.is_some() && parents[holster] == spine,
        CHARACTER_MODEL,
        format!("{STAFF_HOLSTER_BONE} must follow the spine"),
    );
    let direction = model.nodes[holster].transform.matrix().z_axis.truncate();
    failures.require(
        direction.abs_diff_eq(BACK_SLING_DIRECTION.normalize(), POSITION_TOLERANCE_M),
        CHARACTER_MODEL,
        "staff holster must point across the back in the spine plane",
    );
    let Some((path, staff)) = worn else { return };
    check_holster_clearance(
        model,
        &parents,
        holster,
        STAFF_HOLSTER_BONE,
        path,
        staff,
        HOLSTERED_STAFF_FLOOR_CLEARANCE_M,
        failures,
    );
}

/// World transform of `index` in `model` at rest pose, reporting a failure if the parent chain cycles.
pub(super) fn node_world_matrix(
    model: &Model,
    parents: &[Option<usize>],
    index: usize,
    failures: &mut Failures,
) -> Option<Mat4> {
    let mut world = Mat4::IDENTITY;
    let mut next = Some(index);
    let mut visited = BTreeSet::new();
    while let Some(node) = next {
        if !visited.insert(node) {
            failures.add(CHARACTER_MODEL, "rig hierarchy contains a cycle");
            return None;
        }
        world = model.nodes[node].transform.matrix() * world;
        next = parents[node];
    }
    Some(world)
}

pub(super) fn check_holster_clearance(
    model: &Model,
    parents: &[Option<usize>],
    holster: usize,
    name: &str,
    path: &str,
    worn: &Model,
    clearance: f32,
    failures: &mut Failures,
) {
    let Ok(bounds) =
        super::geometry::world_bounds(worn).inspect_err(|error| failures.add(path, error))
    else {
        return;
    };
    let Some(world) = node_world_matrix(model, parents, holster, failures) else {
        return;
    };
    let mut min_y = f32::INFINITY;
    for x in [bounds.min[0], bounds.max[0]] {
        for y in [bounds.min[1], bounds.max[1]] {
            for z in [bounds.min[2], bounds.max[2]] {
                min_y = min_y.min(world.transform_point3(Vec3::new(x, y, z)).y);
            }
        }
    }
    failures.require(
        min_y >= clearance,
        path,
        format!(
            "{name} lowest point {min_y:.3} m must clear the floor by at least {clearance:.2} m"
        ),
    );
}

fn check_sword(model: &Model, worn: Option<(&str, &Model)>, failures: &mut Failures) {
    if let Some((path, sword)) = worn
        && let Some(wrap) = require_node(sword, path, SWORD_HILT_WRAP, failures)
    {
        failures.require(
            sword.nodes[wrap].transform.translation().length() < POSITION_TOLERANCE_M,
            path,
            "shortsword hilt wrap must be centered on the wrist origin",
        );
    }
    let parents = parents(model, failures);
    let (contact, recovery) = attack_frames(WeaponKind::Shortsword);
    for ((clip, slot), [_, forearm]) in SWORD_SLASH_CLIPS
        .into_iter()
        .zip([EquipmentSlot::MainHand, EquipmentSlot::OffHand])
        .zip(WEAPON_ARM_BONES)
    {
        let name = CLIPS[clip];
        let grip_name = socket(slot, Handedness::OneHanded, None);
        let Some(grip) = require_node(model, CHARACTER_MODEL, grip_name, failures) else {
            continue;
        };
        let parent = require_node(model, CHARACTER_MODEL, forearm, failures);
        failures.require(
            parent.is_some() && parents[grip] == parent,
            CHARACTER_MODEL,
            format!("{grip_name}: sword grip must follow {forearm}"),
        );
        let Some(animation) = model.animation(name) else {
            continue;
        };
        let poses = PoseTracks::new(animation, failures);
        let [guard, chamber, impact, recovered] =
            [0, SWORD_CHAMBER_FRAME, contact, recovery].map(|frame| {
                poses
                    .world_position(model, &parents, grip, frame)
                    .inspect_err(|error| failures.add(CHARACTER_MODEL, error))
            });
        if let (Ok(chamber), Ok(impact)) = (chamber, impact) {
            failures.require(
                impact.z - chamber.z > SWORD_IMPACT_TRAVEL_M,
                CHARACTER_MODEL,
                format!("{name}: striking hand must advance through contact"),
            );
        }
        if let (Ok(guard), Ok(recovered)) = (guard, recovered) {
            failures.require(
                guard.distance(recovered) < POSITION_TOLERANCE_M,
                CHARACTER_MODEL,
                format!("{name}: striking hand must return to guard"),
            );
        }
    }
}

fn parents(model: &Model, failures: &mut Failures) -> Vec<Option<usize>> {
    let mut parents = vec![None; model.nodes.len()];
    for (parent, node) in model.nodes.iter().enumerate() {
        for &child in &node.children {
            if parents[child].replace(parent).is_some() {
                failures.add(
                    CHARACTER_MODEL,
                    format!("node {child} has multiple parents"),
                );
            }
        }
    }
    parents
}

fn socket(
    slot: EquipmentSlot,
    handedness: Handedness,
    profile: Option<WeaponKind>,
) -> &'static str {
    EQUIPMENT_SOCKETS
        .iter()
        .find(|socket| {
            socket.slot == slot && socket.hands == Some(handedness) && socket.profile == profile
        })
        .expect("checked weapon slots must have authored rig sockets")
        .bone
}

fn attack_frames(kind: WeaponKind) -> (u32, u32) {
    let (impact, recovery) = kind.timing();
    (sample_frame(impact), sample_frame(recovery))
}

fn sample_frame(seconds: f32) -> u32 {
    (seconds * ATTACK_CLIP_FPS)
        .round()
        .checked_as::<u32>()
        .expect("attack clip seconds times FPS is a small nonnegative frame number")
}

struct PoseTracks<'a> {
    name: &'a str,
    tracks: BTreeMap<(usize, Property), BTreeMap<u32, [f32; 4]>>,
}

impl<'a> PoseTracks<'a> {
    fn new(animation: &'a Animation, failures: &mut Failures) -> Self {
        let mut tracks = BTreeMap::new();
        for track in &animation.tracks {
            let samples: BTreeMap<_, _> = track
                .times
                .iter()
                .copied()
                .map(sample_frame)
                .zip(track.values.iter().copied())
                .collect();
            if samples.len() != track.times.len()
                || tracks
                    .insert((track.node, track.property), samples)
                    .is_some()
            {
                failures.add(
                    CHARACTER_MODEL,
                    format!(
                        "{}: duplicate or unreadable {:?} samples on node {}",
                        animation.name, track.property, track.node
                    ),
                );
            }
        }
        Self {
            name: &animation.name,
            tracks,
        }
    }

    fn local(&self, model: &Model, index: usize, frame: u32) -> Result<Mat4, String> {
        let node = &model.nodes[index];
        let sample = |property| -> Result<Option<[f32; 4]>, String> {
            let Some(track) = self.tracks.get(&(index, property)) else {
                return Ok(None);
            };
            if let Some(sample) = track.get(&frame) {
                return Ok(Some(*sample));
            }
            if let Some(first) = track.values().next()
                && track.values().all(|value| value == first)
            {
                return Ok(Some(*first));
            }
            let label = node.name.as_deref().unwrap_or("<unnamed>");
            Err(format!(
                "{} frame {frame}: {label} missing varying {property:?} sample",
                self.name
            ))
        };

        let translation = sample(Property::Translation)?.map(|[x, y, z, _]| [x, y, z]);
        let rotation = sample(Property::Rotation)?;
        let scale = sample(Property::Scale)?.map(|[x, y, z, _]| [x, y, z]);
        match node.transform {
            Transform::Trs {
                translation: rest_translation,
                rotation: rest_rotation,
                scale: rest_scale,
            } => Ok(trs(
                translation.unwrap_or(rest_translation),
                rotation.unwrap_or(rest_rotation),
                scale.unwrap_or(rest_scale),
            )),
            Transform::Matrix(matrix)
                if translation.is_none() && rotation.is_none() && scale.is_none() =>
            {
                Ok(Mat4::from_cols_array_2d(&matrix))
            }
            Transform::Matrix(_) => Err(format!(
                "{} frame {frame}: animated node {index} uses a matrix",
                self.name
            )),
        }
    }

    pub(super) fn frames(&self, nodes: &[usize]) -> BTreeSet<u32> {
        let mut frames = BTreeSet::new();
        for ((node, _), samples) in &self.tracks {
            if nodes.contains(node) {
                frames.extend(samples.keys().copied());
            }
        }
        frames
    }

    pub(super) fn world_matrix(
        &self,
        model: &Model,
        parents: &[Option<usize>],
        index: usize,
        frame: u32,
    ) -> Result<Mat4, String> {
        let mut next = Some(index);
        let mut visited = BTreeSet::new();
        let mut world = Mat4::IDENTITY;
        while let Some(node) = next {
            if !visited.insert(node) {
                return Err(format!("{}: rig hierarchy contains a cycle", self.name));
            }
            world = self.local(model, node, frame)? * world;
            next = parents[node];
        }
        Ok(world)
    }

    fn world_position(
        &self,
        model: &Model,
        parents: &[Option<usize>],
        index: usize,
        frame: u32,
    ) -> Result<Vec3, String> {
        self.world_matrix(model, parents, index, frame)
            .map(|world| world.w_axis.truncate())
    }
}
