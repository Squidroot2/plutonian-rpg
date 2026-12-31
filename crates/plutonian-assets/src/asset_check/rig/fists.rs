//! Drawn-fist guard locomotion and per-hand punch art checks.
use crate::asset_check::expectations::POSITION_TOLERANCE_M;

use super::super::require_node;
use super::super::{Failures, Model, check_duration};
use super::sample_frame;
use super::{PoseTracks, parents};
use glam::{Mat4, Vec3};
use plutonian_asset_contracts::models::CHARACTER_MODEL;
use plutonian_asset_contracts::timing::{ATTACK_CLIP_FPS, fist_timing};
use plutonian_game::runtime::{
    equipment::{LEFT_SWORD_GRIP, RIGHT_SWORD_GRIP, SPINE_BONE},
    player::WEAPON_ARM_BONES,
};

const DIRECTIONAL_WALK_START: usize = 4;
const LOCOMOTION_LEN: usize = 11;

const CLIPS: [(&str, u16); 13] = [
    ("FistIdle", 49),
    ("FistWalk", 25),
    ("FistRun", 17),
    ("FistJump", 25),
    ("FistWalkBack", 20),
    ("FistStrafeLeft", 20),
    ("FistStrafeRight", 20),
    ("FistWalkForwardLeft", 20),
    ("FistWalkForwardRight", 20),
    ("FistWalkBackLeft", 20),
    ("FistWalkBackRight", 20),
    ("FistMainPunch", 12),
    ("FistOffPunch", 12),
];

const IDLE_CLIP: &str = "FistIdle";
const IDLE_START_FRAME: u32 = 1;
const MAIN_PUNCH: &str = "FistMainPunch";
const OFF_PUNCH: &str = "FistOffPunch";
const PUNCH_WINDUP_FRAME: u32 = 3;

/// Impact and recovery sample frames derive from the shared timing in
/// `plutonian_asset_contracts::timing::fist_timing()`, the single contract
/// both contact and clip validation read, as `attack_frames` does for weapons.
fn punch_frames() -> (u32, u32) {
    let (impact, recovery) = fist_timing();
    (sample_frame(impact), sample_frame(recovery))
}

const MIN_GUARD_HEIGHT_M: f32 = 0.95;
const MIN_GUARD_FORWARD_M: f32 = 0.30;
const MIN_WINDUP_RETRACT_M: f32 = 0.20;
const MIN_IMPACT_TRAVEL_M: f32 = 0.45;
const MIN_IMPACT_EXTENSION_M: f32 = 0.20;
const MIN_CONCURRENT_HAND_GAP_M: f32 = 0.25;

pub(super) fn clip_names<'a>() -> impl Iterator<Item = &'a str> {
    CLIPS.iter().map(|&(name, _)| name)
}

pub(super) fn directional_walk_clips<'a>() -> impl Iterator<Item = &'a str> {
    CLIPS[DIRECTIONAL_WALK_START..LOCOMOTION_LEN]
        .iter()
        .map(|&(name, _)| name)
}

pub(super) fn check(character: &Model, failures: &mut Failures) {
    for &(name, frames) in &CLIPS {
        check_duration(
            CHARACTER_MODEL,
            character,
            name,
            f32::from(frames) / ATTACK_CLIP_FPS,
            failures,
        );
    }
    let parent_map = parents(character, failures);
    let spine = require_node(character, CHARACTER_MODEL, SPINE_BONE, failures);
    let Some(arms) = arm_chains(character, &parent_map, spine, failures) else {
        return;
    };
    let Some(guard) = check_guard(character, &parent_map, arms, failures) else {
        return;
    };
    check_punch(
        character,
        &parent_map,
        MAIN_PUNCH,
        arms[0],
        arms[1],
        spine,
        guard[0],
        failures,
    );
    check_punch(
        character,
        &parent_map,
        OFF_PUNCH,
        arms[1],
        arms[0],
        spine,
        guard[1],
        failures,
    );
    check_mirrored_punches(character, &parent_map, arms, failures);
}

fn arm_chains(
    character: &Model,
    parent_map: &[Option<usize>],
    spine: Option<usize>,
    failures: &mut Failures,
) -> Option<[[usize; 3]; 2]> {
    let [right, left] = std::array::from_fn(|side| {
        let [arm_name, forearm_name] = WEAPON_ARM_BONES[side];
        let grip_name = [RIGHT_SWORD_GRIP, LEFT_SWORD_GRIP][side];
        let arm = require_node(character, CHARACTER_MODEL, arm_name, failures)?;
        let forearm = require_node(character, CHARACTER_MODEL, forearm_name, failures)?;
        let grip = require_node(character, CHARACTER_MODEL, grip_name, failures)?;
        failures.require(
            spine.is_some() && parent_map[arm] == spine,
            CHARACTER_MODEL,
            format!("{arm_name} must follow {SPINE_BONE}"),
        );
        failures.require(
            parent_map[forearm] == Some(arm),
            CHARACTER_MODEL,
            format!("{forearm_name} must follow {arm_name}"),
        );
        failures.require(
            parent_map[grip] == Some(forearm),
            CHARACTER_MODEL,
            format!("{grip_name} must follow {forearm_name}"),
        );
        Some([arm, forearm, grip])
    });
    Some([right?, left?])
}

fn check_guard(
    character: &Model,
    parent_map: &[Option<usize>],
    arms: [[usize; 3]; 2],
    failures: &mut Failures,
) -> Option<[Mat4; 2]> {
    let clip = character.animation(IDLE_CLIP)?;
    let poses = PoseTracks::new(clip, failures);
    let [right, left] = match (
        poses.world_matrix(character, parent_map, arms[0][2], IDLE_START_FRAME),
        poses.world_matrix(character, parent_map, arms[1][2], IDLE_START_FRAME),
    ) {
        (Ok(right), Ok(left)) => [right, left],
        (Err(error), _) | (_, Err(error)) => {
            failures.add(CHARACTER_MODEL, error);
            return None;
        }
    };
    failures.require(
        mirror(right).abs_diff_eq(left, POSITION_TOLERANCE_M),
        CHARACTER_MODEL,
        format!("{IDLE_CLIP}: left and right guard wrists must be mirrored"),
    );
    for (label, wrist) in [("right", right), ("left", left)] {
        let position = wrist.w_axis;
        failures.require(
            position.y >= MIN_GUARD_HEIGHT_M && position.z >= MIN_GUARD_FORWARD_M,
            CHARACTER_MODEL,
            format!("{IDLE_CLIP}: {label} fist guard must be raised forward at chest height"),
        );
    }
    Some([right, left])
}

fn check_punch(
    character: &Model,
    parent_map: &[Option<usize>],
    clip_name: &str,
    active_arm: [usize; 3],
    other_arm: [usize; 3],
    spine: Option<usize>,
    guard: Mat4,
    failures: &mut Failures,
) {
    let Some(clip) = character.animation(clip_name) else {
        return;
    };
    let poses = PoseTracks::new(clip, failures);
    let (impact_frame, recovery_frame) = punch_frames();
    let frames = [0, PUNCH_WINDUP_FRAME, impact_frame, recovery_frame]
        .map(|frame| poses.world_matrix(character, parent_map, active_arm[2], frame));
    let [Ok(start), Ok(windup), Ok(impact), Ok(recovery)] = frames else {
        for result in frames {
            if let Err(error) = result {
                failures.add(CHARACTER_MODEL, error);
            }
        }
        return;
    };
    failures.require(
        guard.abs_diff_eq(start, POSITION_TOLERANCE_M),
        CHARACTER_MODEL,
        format!("{clip_name}: punch must start from the drawn-fist guard"),
    );
    failures.require(
        start.w_axis.z - windup.w_axis.z >= MIN_WINDUP_RETRACT_M,
        CHARACTER_MODEL,
        format!("{clip_name}: striking fist must pull back into windup"),
    );
    failures.require(
        impact.w_axis.z - windup.w_axis.z >= MIN_IMPACT_TRAVEL_M
            && impact.w_axis.z - start.w_axis.z >= MIN_IMPACT_EXTENSION_M,
        CHARACTER_MODEL,
        format!("{clip_name}: striking fist must drive forward into contact"),
    );
    failures.require(
        impact.w_axis.x.abs() * 2.0 >= MIN_CONCURRENT_HAND_GAP_M,
        CHARACTER_MODEL,
        format!("{clip_name}: striking fist must stay clear of midline for simultaneous punches"),
    );
    failures.require(
        start.abs_diff_eq(recovery, POSITION_TOLERANCE_M),
        CHARACTER_MODEL,
        format!("{clip_name}: striking fist must return to guard at recovery"),
    );
    for node in other_arm.into_iter().chain(spine) {
        let constant = clip
            .tracks
            .iter()
            .filter(|track| track.node == node)
            .all(|track| track.values.windows(2).all(|pair| pair[0] == pair[1]));
        let node_name = character.nodes[node].name.as_deref().unwrap_or("<unnamed>");
        failures.require(
            constant,
            CHARACTER_MODEL,
            format!("{clip_name}: unowned node {node_name} must remain unmoved"),
        );
    }
}

fn check_mirrored_punches(
    character: &Model,
    parent_map: &[Option<usize>],
    arms: [[usize; 3]; 2],
    failures: &mut Failures,
) {
    let (Some(main), Some(off)) = (
        character.animation(MAIN_PUNCH),
        character.animation(OFF_PUNCH),
    ) else {
        return;
    };
    let main_poses = PoseTracks::new(main, failures);
    let off_poses = PoseTracks::new(off, failures);
    let (_, recovery_frame) = punch_frames();
    for frame in 0..=recovery_frame {
        match (
            main_poses.world_matrix(character, parent_map, arms[0][2], frame),
            off_poses.world_matrix(character, parent_map, arms[1][2], frame),
        ) {
            (Ok(main_wrist), Ok(off_wrist)) => failures.require(
                mirror(main_wrist).abs_diff_eq(off_wrist, POSITION_TOLERANCE_M),
                CHARACTER_MODEL,
                format!("Fist punches frame {frame}: off-hand punch must mirror main-hand punch"),
            ),
            (Err(error), _) | (_, Err(error)) => {
                failures.add(CHARACTER_MODEL, error);
                break;
            }
        }
    }
}

fn mirror(matrix: Mat4) -> Mat4 {
    let reflection = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    reflection * matrix * reflection
}
