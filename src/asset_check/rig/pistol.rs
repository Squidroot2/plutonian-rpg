//! Export contracts shared with the follow-on scatter pistol gameplay integration.

use super::{Failures, Model, PoseTracks, check_duration, parents, require_node};
use crate::{
    asset_check::{
        expectations::POSITION_TOLERANCE_M,
        inventory::{check_equipment_pair, check_pickup_bounds},
    },
    equipment::{HOLSTER_ROOT_BONE, LEFT_SWORD_GRIP, RIGHT_SWORD_GRIP},
    loading::CHARACTER_MODEL,
    player::WEAPON_ARM_BONES,
    weapon::ATTACK_CLIP_FPS,
};
use bevy::math::{Mat4, Vec3};
use std::collections::BTreeMap;

const PICKUP: &str = "models/scatter_pistol.glb";
const WORN: &str = "models/scatter_pistol_worn.glb";
const SHARD: &str = "models/scatter_shard.glb";
const PICKUP_CLEARANCE_M: Vec3 = Vec3::new(0.36, 0.22, 0.54);
const MUZZLE_M: Vec3 = Vec3::new(0.0, 0.145, 0.438);
/// Space between the two Barracks rack jaws in `scripts/village.py`.
const RACK_GRIP_OPENING_M: f32 = 0.078;
const HOLSTERS: [&str; 2] = ["pistol_holster_right", "pistol_holster_left"];

const IDLE: (&str, u16) = ("PistolIdle", 48);
const FIRE: [&str; 2] = ["PistolMainFire", "PistolOffFire"];
const SHOT_FRAME: u32 = 1;
const ACTIONS: [([&str; 2], u16); 3] = [
    (["PistolMainAim", "PistolOffAim"], 24),
    (FIRE, 12),
    (["PistolMainReload", "PistolOffReload"], 36),
];

pub(super) fn clips() -> impl Iterator<Item = (&'static str, u16)> {
    std::iter::once(IDLE).chain(
        ACTIONS
            .into_iter()
            .flat_map(|(names, frames)| names.map(|name| (name, frames))),
    )
}

pub(super) fn check(character: &Model, models: &BTreeMap<String, Model>, failures: &mut Failures) {
    for (name, frames) in clips() {
        check_duration(
            CHARACTER_MODEL,
            character,
            name,
            f32::from(frames) / ATTACK_CLIP_FPS,
            failures,
        );
    }
    if let Some(shard) = models.get(SHARD) {
        require_node(shard, SHARD, "Crystal shard", failures);
    }
    if let Some(pickup) = models.get(PICKUP) {
        check_pickup_bounds(
            PICKUP,
            pickup,
            PICKUP_CLEARANCE_M,
            POSITION_TOLERANCE_M,
            failures,
        );
        if let Some(worn) = models.get(WORN) {
            check_equipment_pair((PICKUP, pickup), (WORN, worn), failures);
        }
    }
    if let Some(worn) = models.get(WORN) {
        check_worn(worn, failures);
    }
    check_holsters(character, failures);
    check_grips(character, failures);
}

fn check_worn(worn: &Model, failures: &mut Failures) {
    if let Some(muzzle) = require_node(worn, WORN, "PistolMuzzle", failures) {
        failures.require(
            worn.nodes[muzzle]
                .transform
                .matrix()
                .abs_diff_eq(Mat4::from_translation(MUZZLE_M), POSITION_TOLERANCE_M),
            WORN,
            "PistolMuzzle must sit on the bore with +Z pointing downrange",
        );
    }
    if let Some(grip) = require_node(worn, WORN, "Pistol grip", failures) {
        let grip = &worn.nodes[grip];
        failures.require(
            grip.transform.translation().length() < POSITION_TOLERANCE_M,
            WORN,
            "pistol grip must be centered on the wrist origin",
        );
        failures.require(
            grip.mesh.is_some_and(|mesh| {
                worn.meshes[mesh]
                    .iter()
                    .all(|bounds| bounds.max[0] - bounds.min[0] <= RACK_GRIP_OPENING_M)
            }),
            WORN,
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

fn check_grips(model: &Model, failures: &mut Failures) {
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
    for (names, end) in std::iter::once(([IDLE.0; 2], IDLE.1)).chain(ACTIONS) {
        let [Some(main), Some(off)] = names.map(|name| model.animation(name)) else {
            continue;
        };
        let main = PoseTracks::new(main, failures);
        let off = PoseTracks::new(off, failures);
        let sample = |clip: &PoseTracks, [arm, forearm, grip]: [usize; 3], frame| {
            Ok::<_, String>(
                clip.local(model, arm, frame)?
                    * clip.local(model, forearm, frame)?
                    * clip.local(model, grip, frame)?,
            )
        };
        for frame in 0..=u32::from(end) {
            let (main, off) = match (sample(&main, right, frame), sample(&off, left, frame)) {
                (Ok(main), Ok(off)) => (main, off),
                (Err(error), _) | (_, Err(error)) => {
                    failures.add(CHARACTER_MODEL, error);
                    break;
                }
            };
            failures.require(
                mirror(main).abs_diff_eq(off, POSITION_TOLERANCE_M),
                CHARACTER_MODEL,
                format!(
                    "{} frame {frame}: pistol wrist poses must be mirrored",
                    names[0]
                ),
            );
            if names == FIRE && frame == SHOT_FRAME {
                failures.require(
                    main.z_axis
                        .truncate()
                        .abs_diff_eq(Vec3::Z, POSITION_TOLERANCE_M),
                    CHARACTER_MODEL,
                    "pistol bore must point straight and level on the shot frame",
                );
            }
        }
    }
}

fn mirror(matrix: Mat4) -> Mat4 {
    let reflection = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    reflection * matrix * reflection
}
