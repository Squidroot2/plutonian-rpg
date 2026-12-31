//! Power casting art checks: shared cast gesture, Heal glow, projectiles, and Frost Pulse.
use crate::asset_check::expectations::POSITION_TOLERANCE_M;

use super::super::{Failures, Model, check_duration};
use super::super::{geometry::world_bounds, require_node};
use super::PoseTracks;
use glam::Vec3;
use plutonian_asset_contracts::models::{
    CHARACTER_MODEL, CRYSTAL_BOLT_MODEL, CRYSTAL_LANCE_MODEL, FROST_PULSE_MODEL, RIME_BOLT_MODEL,
};
use plutonian_asset_contracts::timing::ATTACK_CLIP_FPS;
use plutonian_game::runtime::{
    equipment::{LEFT_SWORD_GRIP, RIGHT_SWORD_GRIP},
    player::WEAPON_ARM_BONES,
};
use std::collections::BTreeMap;

pub(super) const CAST_CLIP: &str = "PowerCast";
const CAST_FRAMES: f32 = 24.0;
const CAST_CHANNEL_FRAME: u32 = 12;
const CAST_RELEASE_FRAME: u32 = 18;
const CAST_END_FRAME: u32 = 24;
const CAST_LIFT_M: f32 = 0.25;
const CAST_THRUST_M: f32 = 0.15;

const HEAL_GLOW: &str = "models/heal_glow.glb";
const HEAL_GLOW_CLIP: &str = "HealGlow";
const HEAL_GLOW_FRAMES: f32 = 18.0;

const BOLT_CENTER_TOLERANCE_M: f32 = 0.02;
const BOLT_MIN_TIP_Z_M: f32 = 0.15;

/// A projectile model's named parts and the largest extents it may fill.
struct Projectile {
    path: &'static str,
    parts: [&'static str; 2],
    max_extents_m: Vec3,
}

const PROJECTILES: [Projectile; 3] = [
    Projectile {
        path: CRYSTAL_BOLT_MODEL,
        parts: ["Crystal bolt", "Crystal wake"],
        max_extents_m: Vec3::new(0.20, 0.20, 0.65),
    },
    Projectile {
        path: RIME_BOLT_MODEL,
        parts: ["Rime core", "Rime point"],
        max_extents_m: Vec3::new(0.34, 0.34, 0.65),
    },
    Projectile {
        path: CRYSTAL_LANCE_MODEL,
        parts: ["Lance head", "Lance shaft"],
        max_extents_m: Vec3::new(0.26, 0.26, 1.20),
    },
];

/// The game scales the pulse by its reach, so its rim must sit at one metre.
const PULSE_RIM_TOLERANCE_M: f32 = 0.04;
const PULSE_GROUND_TOLERANCE_M: f32 = 0.05;

const BOLT_FLASH: &str = "models/crystal_bolt_flash.glb";
const BOLT_FLASH_CLIP: &str = "CrystalBoltFlash";
const BOLT_FLASH_FRAMES: f32 = 8.0;

pub(super) fn check(character: &Model, models: &BTreeMap<String, Model>, failures: &mut Failures) {
    check_duration(
        CHARACTER_MODEL,
        character,
        CAST_CLIP,
        CAST_FRAMES / ATTACK_CLIP_FPS,
        failures,
    );
    check_cast_poses(character, failures);
    check_effect(
        models,
        HEAL_GLOW,
        HEAL_GLOW_CLIP,
        HEAL_GLOW_FRAMES / ATTACK_CLIP_FPS,
        &["CoreShell", "Motes"],
        failures,
    );
    check_effect(
        models,
        BOLT_FLASH,
        BOLT_FLASH_CLIP,
        BOLT_FLASH_FRAMES / ATTACK_CLIP_FPS,
        &["FlashCore", "Sparks"],
        failures,
    );
    for projectile in &PROJECTILES {
        if let Some(model) = models.get(projectile.path) {
            check_projectile(projectile, model, failures);
        }
    }
    if let Some(pulse) = models.get(FROST_PULSE_MODEL) {
        check_pulse(pulse, failures);
    }
}

fn check_cast_poses(character: &Model, failures: &mut Failures) {
    let wrists = std::array::from_fn(|side| {
        let [arm, forearm] = WEAPON_ARM_BONES[side];
        let grip = [RIGHT_SWORD_GRIP, LEFT_SWORD_GRIP][side];
        Some([
            require_node(character, CHARACTER_MODEL, arm, failures)?,
            require_node(character, CHARACTER_MODEL, forearm, failures)?,
            require_node(character, CHARACTER_MODEL, grip, failures)?,
        ])
    });
    let [Some(right), Some(left)] = wrists else {
        return;
    };
    let Some(clip) = character.animation(CAST_CLIP) else {
        return;
    };
    let poses = PoseTracks::new(clip, failures);
    let sample = |hand: [usize; 3], frame| {
        Ok::<_, String>(
            poses.local(character, hand[0], frame)?
                * poses.local(character, hand[1], frame)?
                * poses.local(character, hand[2], frame)?,
        )
    };
    for (label, hand, release_check) in [("right", right, true), ("left", left, false)] {
        let frames = [0, CAST_CHANNEL_FRAME, CAST_RELEASE_FRAME, CAST_END_FRAME]
            .map(|frame| sample(hand, frame));
        let [Ok(start), Ok(channel), Ok(release), Ok(end)] = frames else {
            for result in frames {
                if let Err(error) = result {
                    failures.add(CHARACTER_MODEL, error);
                }
            }
            continue;
        };
        failures.require(
            start.abs_diff_eq(end, POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            format!("{CAST_CLIP}: {label} wrist must return to its start pose"),
        );
        failures.require(
            channel.w_axis.y - start.w_axis.y > CAST_LIFT_M,
            CHARACTER_MODEL,
            format!("{CAST_CLIP}: {label} hand must rise into the mid-cast channel"),
        );
        if release_check {
            failures.require(
                release
                    .z_axis
                    .truncate()
                    .abs_diff_eq(Vec3::Z, POSITION_TOLERANCE_M),
                CHARACTER_MODEL,
                format!("{CAST_CLIP}: right wrist must point straight and level on release"),
            );
            failures.require(
                release.w_axis.z - channel.w_axis.z > CAST_THRUST_M,
                CHARACTER_MODEL,
                format!("{CAST_CLIP}: right hand must extend forward on release"),
            );
        }
    }
}

fn check_effect(
    models: &BTreeMap<String, Model>,
    path: &str,
    clip_name: &str,
    duration_s: f32,
    required_groups: &[&str],
    failures: &mut Failures,
) {
    let Some(model) = models.get(path) else {
        return;
    };
    let nodes: Vec<_> = required_groups
        .iter()
        .map(|name| require_node(model, path, name, failures))
        .collect();
    let animated = |node| {
        model.animation(clip_name).is_some_and(|clip| {
            clip.tracks.iter().any(|track| {
                Some(track.node) == node && track.values.windows(2).any(|pair| pair[0] != pair[1])
            })
        })
    };
    failures.require(
        model.animations.len() == 1 && nodes.into_iter().all(animated),
        path,
        format!("expected one {clip_name} clip animating all effect groups"),
    );
    check_duration(path, model, clip_name, duration_s, failures);
}

fn check_projectile(projectile: &Projectile, model: &Model, failures: &mut Failures) {
    let path = projectile.path;
    for part in projectile.parts {
        require_node(model, path, part, failures);
    }
    if let Ok(bounds) = world_bounds(model).inspect_err(|error| failures.add(path, error)) {
        let min = Vec3::from_array(bounds.min);
        let max = Vec3::from_array(bounds.max);
        let size = max - min;
        let limit = projectile.max_extents_m;
        failures.require(
            size.cmple(limit).all(),
            path,
            format!("exceeds projectile bounds {limit:?} ({size:?})"),
        );
        let center = (min + max) * 0.5;
        failures.require(
            center.x.abs() < BOLT_CENTER_TOLERANCE_M && center.y.abs() < BOLT_CENTER_TOLERANCE_M,
            path,
            format!("must be centered on the flight axis ({center:?})"),
        );
        failures.require(
            max.z > BOLT_MIN_TIP_Z_M,
            path,
            "projectile tip must extend along +Z",
        );
    }
}

fn check_pulse(pulse: &Model, failures: &mut Failures) {
    let path = FROST_PULSE_MODEL;
    for part in ["Frost ring", "Frost veil", "Frost shard"] {
        require_node(pulse, path, part, failures);
    }
    if let Ok(bounds) = world_bounds(pulse).inspect_err(|error| failures.add(path, error)) {
        let [min_x, min_y, min_z] = bounds.min;
        let [max_x, _, max_z] = bounds.max;
        failures.require(
            [-min_x, -min_z, max_x, max_z]
                .into_iter()
                .all(|rim| (rim - 1.0).abs() < PULSE_RIM_TOLERANCE_M),
            path,
            format!("pulse rim must sit at one metre ({bounds:?})"),
        );
        failures.require(
            min_y.abs() < PULSE_GROUND_TOLERANCE_M,
            path,
            "pulse must rest on the ground",
        );
    }
}
