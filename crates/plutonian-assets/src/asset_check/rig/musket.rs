//! Musket bespoke checks: the slug and muzzle-flash contracts plus grip geometry.
//!
//! Pickup bounds, the pickup/worn pair, clip durations, and node presence
//! for the musket come from the gear expectations data; this module keeps
//! the checks that are genuinely specific to the musket.
use crate::asset_check::{
    expectations::{HAND_WRAP_TOLERANCE_M, POSITION_TOLERANCE_M},
    gear::GearExpectations,
};

use super::super::require_node;
use super::super::{Failures, Model, check_duration};
use super::{PoseTracks, parents};

use glam::{Mat4, Vec3};
use plutonian_asset_contracts::models::CHARACTER_MODEL;
use plutonian_asset_contracts::timing::ATTACK_CLIP_FPS;
use plutonian_content::ItemKind;
use plutonian_game::runtime::{
    equipment::{BACK_SLING_DIRECTION, LEFT_SWORD_GRIP, MUSKET_GRIP, RIGHT_SWORD_GRIP, SPINE_BONE},
    player::WEAPON_ARM_BONES,
};
use std::collections::BTreeMap;

const SLUG: &str = "models/methane_slug.glb";
const FLASH: &str = "models/methane_muzzle_flash.glb";
const HOLSTER: &str = "musket_holster";
const MUZZLE: Vec3 = Vec3::new(0.0, 0.165, 1.06);
/// Gap between the jaw blocks authored by `scripts/blender/village.py`.
const RACK_GRIP_OPENING_M: f32 = 0.078;

const FIRE: &str = "MusketFire";
const RELOAD: &str = "MusketReload";
const SHOT_FRAME: u16 = 1;
const RELOAD_LEAVE: u16 = 8;
const RELOAD_REGRIP: u16 = 54;

const FLASH_CLIP: &str = "MethaneMuzzleFlash";
const FLASH_END_S: f32 = 10.0 / ATTACK_CLIP_FPS;

pub(super) fn check(
    character: &Model,
    models: &BTreeMap<String, Model>,
    gear: &GearExpectations,
    failures: &mut Failures,
) {
    let Some(entry) = gear.entry(ItemKind::MethaneMusket) else {
        // The generic gear checks report clips the character model should not
        // have, so a missing entry still fails validation.
        return;
    };
    if let Some(slug) = models.get(SLUG) {
        require_node(slug, SLUG, "Slug", failures);
        require_node(slug, SLUG, "Tapered wake", failures);
    }
    if let Some(flash) = models.get(FLASH) {
        let [ignition, smoke] =
            ["Ignition", "Smoke"].map(|node| require_node(flash, FLASH, node, failures));
        let animated = |node| {
            flash.animation(FLASH_CLIP).is_some_and(|clip| {
                clip.tracks.iter().any(|track| {
                    Some(track.node) == node
                        && track.values.windows(2).any(|pair| pair[0] != pair[1])
                })
            })
        };
        failures.require(
            flash.animations.len() == 1 && animated(ignition) && animated(smoke),
            FLASH,
            "expected one MethaneMuzzleFlash clip animating both ignition and smoke",
        );
        check_duration(FLASH, flash, FLASH_CLIP, FLASH_END_S, failures);
    }
    if let Some(worn) = models.get(entry.worn_model.as_str()) {
        check_worn(character, &entry.worn_model, worn, &entry.clips, failures);
    }
}

fn check_worn(
    character: &Model,
    worn_path: &str,
    worn: &Model,
    clips: &[(String, u16)],
    failures: &mut Failures,
) {
    let [rear, support, muzzle] = ["Trigger grip", "Forward hand wrap", "MusketMuzzle"]
        .map(|name| require_node(worn, worn_path, name, failures));
    if let Some(muzzle) = muzzle {
        let aim = worn.nodes[muzzle].transform.matrix();
        failures.require(
            aim.abs_diff_eq(Mat4::from_translation(MUZZLE), POSITION_TOLERANCE_M),
            worn_path,
            "MusketMuzzle must sit on the bore with +Z pointing downrange",
        );
    }
    let (Some(rear), Some(support)) = (rear, support) else {
        return;
    };
    let rear_node = &worn.nodes[rear];
    let wraps = [rear_node, &worn.nodes[support]].map(|node| node.transform.translation());
    failures.require(
        wraps[0].length() < POSITION_TOLERANCE_M,
        worn_path,
        "trigger grip must be centered on the grip origin",
    );
    failures.require(
        rear_node.mesh.is_some_and(|mesh| {
            worn.meshes[mesh]
                .iter()
                .all(|bounds| bounds.max[0] - bounds.min[0] <= RACK_GRIP_OPENING_M)
        }),
        worn_path,
        "trigger grip must fit between the Barracks rack jaws",
    );
    check_grip(character, clips, wraps, failures);
}

fn check_grip(
    character: &Model,
    clips: &[(String, u16)],
    wraps: [Vec3; 2],
    failures: &mut Failures,
) {
    let Some(grip) = require_node(character, CHARACTER_MODEL, MUSKET_GRIP, failures) else {
        return;
    };
    let spine = require_node(character, CHARACTER_MODEL, SPINE_BONE, failures);
    let parents = parents(character, failures);
    let holster = require_node(character, CHARACTER_MODEL, HOLSTER, failures);
    for (name, index) in [(MUSKET_GRIP, Some(grip)), (HOLSTER, holster)] {
        if let Some(index) = index {
            failures.require(
                spine.is_some() && parents[index] == spine,
                CHARACTER_MODEL,
                format!("{name} must follow the spine"),
            );
        }
    }
    if let Some(holster) = holster {
        let direction = character.nodes[holster]
            .transform
            .matrix()
            .z_axis
            .truncate();
        failures.require(
            direction.abs_diff_eq(BACK_SLING_DIRECTION.normalize(), POSITION_TOLERANCE_M),
            CHARACTER_MODEL,
            "musket holster must point across the back in the spine plane",
        );
    }
    let hands = std::array::from_fn(|side| {
        let [arm, forearm] = WEAPON_ARM_BONES[side];
        let wrist = [RIGHT_SWORD_GRIP, LEFT_SWORD_GRIP][side];
        Some([
            require_node(character, CHARACTER_MODEL, arm, failures)?,
            require_node(character, CHARACTER_MODEL, forearm, failures)?,
            require_node(character, CHARACTER_MODEL, wrist, failures)?,
        ])
    });
    for (name, last) in clips {
        let Some(clip) = character.animation(name) else {
            continue;
        };
        let poses = PoseTracks::new(clip, failures);
        for frame in 0..=*last {
            if let Err(error) = check_grip_frame(character, grip, &hands, wraps, &poses, frame) {
                failures.add(CHARACTER_MODEL, error);
            }
        }
    }
}

fn check_grip_frame(
    character: &Model,
    grip: usize,
    hands: &[Option<[usize; 3]>; 2],
    wraps: [Vec3; 2],
    poses: &PoseTracks,
    frame: u16,
) -> Result<(), String> {
    let sample = |node| poses.local(character, node, u32::from(frame));
    let mount = sample(grip)?;
    let name = poses.name;
    if name == FIRE
        && frame == SHOT_FRAME
        && !mount
            .z_axis
            .truncate()
            .abs_diff_eq(Vec3::Z, POSITION_TOLERANCE_M)
    {
        return Err(format!(
            "{name} frame {frame}: muzzle must point straight and level"
        ));
    }
    for (side, (hand, wrap)) in hands.iter().zip(wraps).enumerate() {
        let Some([arm, forearm, wrist]) = *hand else {
            continue;
        };
        // The support hand is free to leave the fore-end during the transfer.
        if side == 1 && name == RELOAD && (RELOAD_LEAVE + 1..RELOAD_REGRIP).contains(&frame) {
            continue;
        }
        let hand = sample(arm)? * sample(forearm)? * sample(wrist)?;
        if hand
            .w_axis
            .truncate()
            .distance(mount.transform_point3(wrap))
            > HAND_WRAP_TOLERANCE_M
        {
            return Err(format!("{name} frame {frame}: hand {side} lost the grip"));
        }
    }
    Ok(())
}
