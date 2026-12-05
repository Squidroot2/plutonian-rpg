//! Scatter pistol bespoke checks: holster orientation plus grip geometry.
//!
//! Pickup bounds, the pickup/worn pair, clip durations, and node presence
//! for the pistol come from the gear expectations data; this module keeps
//! the checks that are genuinely specific to the pistol.

use super::super::require_node;
use super::{Failures, Model, PoseTracks, parents};
use crate::{
    asset_check::{expectations::POSITION_TOLERANCE_M, gear::GearExpectations},
    content::ItemKind,
    equipment::{HOLSTER_ROOT_BONE, LEFT_SWORD_GRIP, RIGHT_SWORD_GRIP},
    loading::CHARACTER_MODEL,
    player::WEAPON_ARM_BONES,
};
use bevy::math::{Mat4, Vec3};
use std::collections::BTreeMap;

const SHARD: &str = "models/scatter_shard.glb";
const MUZZLE_M: Vec3 = Vec3::new(0.0, 0.145, 0.438);
/// Space between the two Barracks rack jaws in `scripts/village.py`.
const RACK_GRIP_OPENING_M: f32 = 0.078;
const HOLSTERS: [&str; 2] = ["pistol_holster_right", "pistol_holster_left"];

const SHOT_FRAME: u32 = 1;
const IDLE: (&str, &str) = ("PistolIdle", "PistolIdle");
const AIM: (&str, &str) = ("PistolMainAim", "PistolOffAim");
const FIRE: (&str, &str) = ("PistolMainFire", "PistolOffFire");
const RELOAD: (&str, &str) = ("PistolMainReload", "PistolOffReload");
/// Maximum distance in meters between the support wrist and firing wrist
/// during two-handed aim and fire.
const SUPPORT_WRIST_MAX_DISTANCE_M: f32 = 0.18;
/// Minimum support-wrist travel in meters during reload so a frozen or
/// unkeyed support arm fails validation.
const RELOAD_SUPPORT_TRAVEL_M: f32 = 0.10;
/// Main/off-hand clip pairs share mirrored wrist poses; frame counts come
/// from the gear expectations data.
const CLIP_PAIRS: [(&str, &str); 4] = [IDLE, AIM, FIRE, RELOAD];

pub(super) fn check(
    character: &Model,
    models: &BTreeMap<String, Model>,
    gear: &GearExpectations,
    failures: &mut Failures,
) {
    let Some(entry) = gear.entry(ItemKind::ScatterPistol) else {
        // The generic gear checks report clips the character model should not
        // have, so a missing entry still fails validation.
        return;
    };
    if let Some(shard) = models.get(SHARD) {
        require_node(shard, SHARD, "Crystal shard", failures);
    }
    if let Some(worn) = models.get(entry.worn_model.as_str()) {
        check_worn(&entry.worn_model, worn, failures);
    }
    check_holsters(character, failures);
    check_grips(character, &entry.clips, failures);
}

fn check_worn(worn_path: &str, worn: &Model, failures: &mut Failures) {
    if let Some(muzzle) = require_node(worn, worn_path, "PistolMuzzle", failures) {
        failures.require(
            worn.nodes[muzzle]
                .transform
                .matrix()
                .abs_diff_eq(Mat4::from_translation(MUZZLE_M), POSITION_TOLERANCE_M),
            worn_path,
            "PistolMuzzle must sit on the bore with +Z pointing downrange",
        );
    }
    if let Some(grip) = require_node(worn, worn_path, "Pistol grip", failures) {
        let grip = &worn.nodes[grip];
        failures.require(
            grip.transform.translation().length() < POSITION_TOLERANCE_M,
            worn_path,
            "pistol grip must be centered on the wrist origin",
        );
        failures.require(
            grip.mesh.is_some_and(|mesh| {
                worn.meshes[mesh]
                    .iter()
                    .all(|bounds| bounds.max[0] - bounds.min[0] <= RACK_GRIP_OPENING_M)
            }),
            worn_path,
            "pistol grip must fit between the Barracks rack jaws",
        );
    }
}

fn check_holsters(model: &Model, failures: &mut Failures) {
    let root = require_node(model, CHARACTER_MODEL, HOLSTER_ROOT_BONE, failures);
    let parents = parents(model, failures);
    let sockets = HOLSTERS.map(|name| {
        let index = require_node(model, CHARACTER_MODEL, name, failures)?;
        failures.require(
            root.is_some() && parents[index] == root,
            CHARACTER_MODEL,
            format!("{name} must follow the root"),
        );
        let socket = model.nodes[index].transform.matrix();
        failures.require(
            socket.z_axis.y < -0.9,
            CHARACTER_MODEL,
            format!("{name} must holster the pistol muzzle-down"),
        );
        Some(socket)
    });
    if let [Some(right), Some(left)] = sockets {
        failures.require(
            mirror(right).abs_diff_eq(left, POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            "pistol holsters must be mirrored",
        );
    }
}

fn check_grips(model: &Model, clips: &[(String, u16)], failures: &mut Failures) {
    let ends: BTreeMap<&str, u16> = clips
        .iter()
        .map(|(name, frames)| (name.as_str(), *frames))
        .collect();
    let wrists = std::array::from_fn(|side| {
        let [arm, forearm] = WEAPON_ARM_BONES[side];
        let grip = [RIGHT_SWORD_GRIP, LEFT_SWORD_GRIP][side];
        Some([
            require_node(model, CHARACTER_MODEL, arm, failures)?,
            require_node(model, CHARACTER_MODEL, forearm, failures)?,
            require_node(model, CHARACTER_MODEL, grip, failures)?,
        ])
    });
    let [Some(right), Some(left)] = wrists else {
        return;
    };
    for pair in CLIP_PAIRS {
        let (Some(main_end), Some(off_end)) = (ends.get(pair.0), ends.get(pair.1)) else {
            continue;
        };
        // Both sides of a pair share the authored length; the generic
        // duration checks pin each clip, so the mirrored comparison walks
        // the shorter side.
        let end = u32::from((*main_end).min(*off_end));
        let [Some(main), Some(off)] = [pair.0, pair.1].map(|name| model.animation(name)) else {
            continue;
        };
        check_clip_pair(model, pair, main, off, [right, left], end, failures);
    }
}

fn check_clip_pair(
    model: &Model,
    pair: (&str, &str),
    main: &super::Animation,
    off: &super::Animation,
    [right, left]: [[usize; 3]; 2],
    end: u32,
    failures: &mut Failures,
) {
    let (main_name, _) = pair;
    let main_tracks = PoseTracks::new(main, failures);
    let off_tracks = PoseTracks::new(off, failures);
    let sample = |clip: &PoseTracks, [arm, forearm, grip]: [usize; 3], frame| {
        Ok::<_, String>(
            clip.local(model, arm, frame)?
                * clip.local(model, forearm, frame)?
                * clip.local(model, grip, frame)?,
        )
    };
    let mut start_aim: Option<(Mat4, Mat4)> = None;
    let mut start_reload_support: Option<Vec3> = None;
    let mut max_reload_travel = 0.0_f32;
    for frame in 0..=end {
        let (main_firing, off_firing) = match (
            sample(&main_tracks, right, frame),
            sample(&off_tracks, left, frame),
        ) {
            (Ok(main), Ok(off)) => (main, off),
            (Err(error), _) | (_, Err(error)) => {
                failures.add(CHARACTER_MODEL, error);
                break;
            }
        };
        failures.require(
            mirror(main_firing).abs_diff_eq(off_firing, POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            format!("{main_name} frame {frame}: pistol wrist poses must be mirrored"),
        );
        if pair == FIRE && frame == SHOT_FRAME {
            failures.require(
                main_firing
                    .z_axis
                    .truncate()
                    .abs_diff_eq(Vec3::Z, POSITION_TOLERANCE_M),
                CHARACTER_MODEL,
                "pistol bore must point straight and level on the shot frame",
            );
        }
        if pair == IDLE {
            continue;
        }
        let (main_support, off_support) = match (
            sample(&main_tracks, left, frame),
            sample(&off_tracks, right, frame),
        ) {
            (Ok(main), Ok(off)) => (main, off),
            (Err(error), _) | (_, Err(error)) => {
                failures.add(CHARACTER_MODEL, error);
                break;
            }
        };
        failures.require(
            mirror(main_support).abs_diff_eq(off_support, POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            format!("{main_name} frame {frame}: pistol support wrist poses must be mirrored"),
        );
        if pair == AIM || pair == FIRE {
            let support_distance = main_support
                .w_axis
                .truncate()
                .distance(main_firing.w_axis.truncate());
            failures.require(
                support_distance <= SUPPORT_WRIST_MAX_DISTANCE_M,
                CHARACTER_MODEL,
                format!(
                    "{main_name} frame {frame}: support wrist is {support_distance:.3} m from firing wrist (max {SUPPORT_WRIST_MAX_DISTANCE_M:.2} m)"
                ),
            );
        }
        if pair == AIM {
            failures.require(
                main_firing
                    .z_axis
                    .truncate()
                    .abs_diff_eq(Vec3::Z, POSITION_TOLERANCE_M),
                CHARACTER_MODEL,
                format!("{main_name} frame {frame}: pistol bore must stay level during aim"),
            );
            if frame == 0 {
                start_aim = Some((main_firing, main_support));
            } else if frame == end
                && let Some((first_firing, first_support)) = start_aim
            {
                failures.require(
                    first_firing.abs_diff_eq(main_firing, POSITION_TOLERANCE_M)
                        && first_support.abs_diff_eq(main_support, POSITION_TOLERANCE_M),
                    CHARACTER_MODEL,
                    format!("{main_name}: aim hold must loop seamlessly"),
                );
            }
        }
        if pair == RELOAD {
            let pos = main_support.w_axis.truncate();
            let origin = *start_reload_support.get_or_insert(pos);
            max_reload_travel = max_reload_travel.max(pos.distance(origin));
        }
    }
    if pair == RELOAD {
        failures.require(
            max_reload_travel >= RELOAD_SUPPORT_TRAVEL_M,
            CHARACTER_MODEL,
            format!(
                "{main_name}: support wrist traveled {max_reload_travel:.3} m during reload (min {RELOAD_SUPPORT_TRAVEL_M:.2} m)"
            ),
        );
    }
}

fn mirror(matrix: Mat4) -> Mat4 {
    let reflection = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    reflection * matrix * reflection
}
