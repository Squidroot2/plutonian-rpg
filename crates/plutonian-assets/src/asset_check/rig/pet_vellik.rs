//! PetVellik full-body petting clip and Vellik-relative contact validation.

use super::super::{
    Failures, Model, check_duration,
    expectations::{LEGS, POSITION_TOLERANCE_M},
    require_node,
};
use super::{PoseTracks, parents, sample_frame};
use glam::{Mat4, Vec3};
use plutonian_asset_contracts::rig::{
    HOLSTER_ROOT_BONE, LEFT_SWORD_GRIP, RIGHT_SWORD_GRIP, SPINE_BONE, WEAPON_ARM_BONES,
};
use plutonian_asset_contracts::{
    crossing::{VELLIK_COLLIDER_SIZE, VELLIK_MODEL},
    geometry::PLUTONIAN_COLLIDER_RADIUS_M,
    models::CHARACTER_MODEL,
};
use plutonian_game::runtime::player::{CLIPS, PET_VELLIK, PET_VELLIK_CLIP};
use std::collections::BTreeMap;

const HEAD_BONE: &str = "head";
const IDLE_CLIP: &str = "Idle";
const IDLE_START_FRAME: u32 = 1;
const VELLIK_HEAD_NODE: &str = "Lowered shield head";
const VELLIK_CROWN_NODE: &str = "Vellik Crown";

/// Hand mesh radius (m) from wrist center (`sword_grip_right`) to outer palm surface.
const HAND_RADIUS_M: f32 = 0.11;
/// Half-width (m) across the nose apex where `Lowered shield head` reaches `contact_point_m.z`.
/// Beyond this band the faceted head tapers back to ~1.44..1.49 m; within it the wrist center
/// must clear `contact_point_m.z + HAND_RADIUS_M`.
const CENTER_NOSE_HALF_WIDTH_M: f32 = 0.05;
/// Maximum allowed distance from the stroking wrist to `PET_VELLIK.contact_point_m`.
const MAX_CONTACT_WRIST_GAP_M: f32 = 0.16;
/// Minimum wrist-center Z offset past `contact_point_m.z` across the entire clip,
/// including reach, lateral stroke edges (where the curved shield head tapers back to ~1.44 m),
/// and withdrawal.
const MIN_FRONT_SURFACE_OFFSET_M: f32 = 0.04;
/// Minimum forward reach from idle to stroke start.
const MIN_REACH_FORWARD_M: f32 = 0.45;
/// Minimum upward lift of the petting hand from idle to stroke start.
const MIN_REACH_LIFT_M: f32 = 0.45;
/// Minimum withdrawal progress by the midpoint between `stroke_end` and `recovery`
/// so a clip that holds extended and snaps on the final frame fails validation.
const MIN_WITHDRAWAL_MID_STEP_M: f32 = 0.10;
/// Minimum lateral sweep across the front of the head during the stroke interval.
const MIN_STROKE_LATERAL_M: f32 = 0.25;
/// Minimum cumulative wrist travel during the stroke interval so a static hold fails.
const MIN_STROKE_PATH_M: f32 = 0.45;
/// Minimum forward lean of the head joint relative to frame 0 during the stroke.
const MIN_LEAN_FORWARD_M: f32 = 0.08;
/// Minimum head rotation angle (rad) relative to frame 0 during the stroke.
const MIN_HEAD_TURN_RAD: f32 = 0.10;
/// Maximum distance between `contact_point_m.z` and the Vellik head mesh front face.
const CONTACT_SURFACE_TOLERANCE_M: f32 = 0.03;

struct PetNodes {
    root: usize,
    spine: usize,
    head: usize,
    legs: [usize; 2],
    right_wrist: usize,
    left_wrist: usize,
}

pub(super) fn check(character: &Model, models: &BTreeMap<String, Model>, failures: &mut Failures) {
    let clip_name = CLIPS[PET_VELLIK_CLIP];
    check_contract(failures);
    check_duration(
        CHARACTER_MODEL,
        character,
        clip_name,
        PET_VELLIK.recovery_end_s,
        failures,
    );
    if let Some(vellik) = models.get(VELLIK_MODEL) {
        check_vellik_head(vellik, failures);
    }
    let Some(nodes) = resolve_nodes(character, failures) else {
        return;
    };
    let Some(clip) = character.animation(clip_name) else {
        return;
    };
    let parent_map = parents(character, failures);
    let poses = PoseTracks::new(clip, failures);
    let stroke_start = sample_frame(PET_VELLIK.stroke_start_s);
    let stroke_end = sample_frame(PET_VELLIK.stroke_end_s);
    let recovery = sample_frame(PET_VELLIK.recovery_end_s);

    check_stationary_base(character, &poses, &nodes, recovery, failures);
    check_idle_recovery(character, &parent_map, &poses, &nodes, recovery, failures);
    check_stroke_trajectory(
        character,
        &parent_map,
        &poses,
        &nodes,
        stroke_start,
        stroke_end,
        recovery,
        failures,
    );
}

fn check_contract(failures: &mut Failures) {
    let facing = PET_VELLIK.facing_in_vellik;
    failures.require(
        facing.y.abs() < POSITION_TOLERANCE_M
            && (facing.length() - 1.0).abs() < POSITION_TOLERANCE_M,
        CHARACTER_MODEL,
        "PET_VELLIK.facing_in_vellik must be a horizontal unit vector",
    );
    failures.require(
        PET_VELLIK.stance_offset_m.y.abs() < POSITION_TOLERANCE_M,
        CHARACTER_MODEL,
        "PET_VELLIK.stance_offset_m must lie on the ground plane",
    );
    let min_stance_z = VELLIK_COLLIDER_SIZE.z * 0.5 + PLUTONIAN_COLLIDER_RADIUS_M;
    failures.require(
        PET_VELLIK.stance_offset_m.z > min_stance_z,
        CHARACTER_MODEL,
        format!(
            "PET_VELLIK stance z={:.3} m must clear the parked Vellik collider and player radius ({min_stance_z:.3} m)",
            PET_VELLIK.stance_offset_m.z
        ),
    );
    failures.require(
        PET_VELLIK.stroke_start_s > 0.0
            && PET_VELLIK.stroke_start_s < PET_VELLIK.stroke_end_s
            && PET_VELLIK.stroke_end_s < PET_VELLIK.recovery_end_s,
        CHARACTER_MODEL,
        "PET_VELLIK timing must satisfy 0 < stroke_start_s < stroke_end_s < recovery_end_s",
    );
}

fn check_vellik_head(vellik: &Model, failures: &mut Failures) {
    let head = require_node(vellik, VELLIK_MODEL, VELLIK_HEAD_NODE, failures);
    let crown = require_node(vellik, VELLIK_MODEL, VELLIK_CROWN_NODE, failures);
    let Some(head_index) = head else {
        return;
    };
    let head_world = vellik.nodes[head_index].transform.matrix();
    let Some(head_mesh) = vellik.nodes[head_index].mesh else {
        failures.add(VELLIK_MODEL, format!("{VELLIK_HEAD_NODE} has no mesh"));
        return;
    };
    let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    if let Some(bounds_list) = vellik.meshes.get(head_mesh) {
        for bounds in bounds_list {
            for x in [bounds.min[0], bounds.max[0]] {
                for y in [bounds.min[1], bounds.max[1]] {
                    for z in [bounds.min[2], bounds.max[2]] {
                        let point = head_world.transform_point3(Vec3::new(x, y, z));
                        min = min.min(point);
                        max = max.max(point);
                    }
                }
            }
        }
    }
    let contact = PET_VELLIK.contact_point_m;
    failures.require(
        contact.x >= min.x && contact.x <= max.x && contact.y >= min.y && contact.y <= max.y,
        VELLIK_MODEL,
        format!(
            "PET_VELLIK contact point {contact:?} must lie on {VELLIK_HEAD_NODE} X/Y bounds ({min:?}..{max:?})"
        ),
    );
    failures.require(
        (contact.z - max.z).abs() <= CONTACT_SURFACE_TOLERANCE_M,
        VELLIK_MODEL,
        format!(
            "PET_VELLIK contact point z={:.3} m must match {VELLIK_HEAD_NODE} front face z={:.3} m",
            contact.z, max.z
        ),
    );
    if let Some(crown_index) = crown {
        let crown_y = vellik.nodes[crown_index].transform.translation().y;
        failures.require(
            contact.y + HAND_RADIUS_M < crown_y,
            VELLIK_MODEL,
            format!(
                "PET_VELLIK contact height {:.3} m must stay below {VELLIK_CROWN_NODE} at y={crown_y:.3} m",
                contact.y
            ),
        );
    }
}

fn resolve_nodes(character: &Model, failures: &mut Failures) -> Option<PetNodes> {
    let root = require_node(character, CHARACTER_MODEL, HOLSTER_ROOT_BONE, failures)?;
    let spine = require_node(character, CHARACTER_MODEL, SPINE_BONE, failures)?;
    let head = require_node(character, CHARACTER_MODEL, HEAD_BONE, failures)?;
    let leg_right = require_node(character, CHARACTER_MODEL, LEGS[0], failures)?;
    let leg_left = require_node(character, CHARACTER_MODEL, LEGS[1], failures)?;
    for [arm, forearm] in WEAPON_ARM_BONES {
        require_node(character, CHARACTER_MODEL, arm, failures)?;
        require_node(character, CHARACTER_MODEL, forearm, failures)?;
    }
    let right_wrist = require_node(character, CHARACTER_MODEL, RIGHT_SWORD_GRIP, failures)?;
    let left_wrist = require_node(character, CHARACTER_MODEL, LEFT_SWORD_GRIP, failures)?;
    Some(PetNodes {
        root,
        spine,
        head,
        legs: [leg_right, leg_left],
        right_wrist,
        left_wrist,
    })
}

fn check_stationary_base(
    character: &Model,
    poses: &PoseTracks,
    nodes: &PetNodes,
    recovery: u32,
    failures: &mut Failures,
) {
    let clip_name = CLIPS[PET_VELLIK_CLIP];
    for node in [nodes.root, nodes.legs[0], nodes.legs[1]] {
        let label = character.nodes[node].name.as_deref().unwrap_or("<unnamed>");
        let rest = character.nodes[node].transform.matrix();
        for frame in 0..=recovery {
            match poses.local(character, node, frame) {
                Ok(sample) => {
                    if !sample.abs_diff_eq(rest, POSITION_TOLERANCE_M) {
                        failures.add(
                            CHARACTER_MODEL,
                            format!(
                                "{clip_name} frame {frame}: {label} must stay stationary and grounded"
                            ),
                        );
                        break;
                    }
                }
                Err(error) => {
                    failures.add(CHARACTER_MODEL, error);
                    break;
                }
            }
        }
    }
}

fn check_idle_recovery(
    character: &Model,
    parent_map: &[Option<usize>],
    poses: &PoseTracks,
    nodes: &PetNodes,
    recovery: u32,
    failures: &mut Failures,
) {
    let clip_name = CLIPS[PET_VELLIK_CLIP];
    let Some(idle_clip) = character.animation(IDLE_CLIP) else {
        return;
    };
    let idle = PoseTracks::new(idle_clip, failures);
    for (label, node) in [
        ("spine", nodes.spine),
        ("head", nodes.head),
        ("right wrist", nodes.right_wrist),
        ("left wrist", nodes.left_wrist),
    ] {
        let idle_pose = match idle.world_matrix(character, parent_map, node, IDLE_START_FRAME) {
            Ok(pose) => pose,
            Err(error) => {
                failures.add(CHARACTER_MODEL, error);
                continue;
            }
        };
        for (phase, frame) in [("start", 0), ("recovery", recovery)] {
            match poses.world_matrix(character, parent_map, node, frame) {
                Ok(pose) => failures.require(
                    pose.abs_diff_eq(idle_pose, POSITION_TOLERANCE_M),
                    CHARACTER_MODEL,
                    format!("{clip_name}: {label} at {phase} frame {frame} must match {IDLE_CLIP}"),
                ),
                Err(error) => failures.add(CHARACTER_MODEL, error),
            }
        }
    }
}

fn check_stroke_trajectory(
    character: &Model,
    parent_map: &[Option<usize>],
    poses: &PoseTracks,
    nodes: &PetNodes,
    stroke_start: u32,
    stroke_end: u32,
    recovery: u32,
    failures: &mut Failures,
) {
    let clip_name = CLIPS[PET_VELLIK_CLIP];
    let to_vellik = vellik_from_player(PET_VELLIK.stance_offset_m, PET_VELLIK.facing_in_vellik);
    let sample_wrist =
        |frame| poses.world_position(character, parent_map, nodes.right_wrist, frame);
    let (Ok(start), Ok(contact_begin), Ok(contact_end), Ok(end)) = (
        sample_wrist(0),
        sample_wrist(stroke_start),
        sample_wrist(stroke_end),
        sample_wrist(recovery),
    ) else {
        for frame in [0, stroke_start, stroke_end, recovery] {
            if let Err(error) = sample_wrist(frame) {
                failures.add(CHARACTER_MODEL, error);
            }
        }
        return;
    };

    failures.require(
        contact_begin.z - start.z >= MIN_REACH_FORWARD_M
            && contact_begin.y - start.y >= MIN_REACH_LIFT_M,
        CHARACTER_MODEL,
        format!(
            "{clip_name}: right hand must reach forward and up to the Vellik's head by frame {stroke_start}"
        ),
    );
    failures.require(
        end.distance(start) < POSITION_TOLERANCE_M && contact_end.z - end.z >= MIN_REACH_FORWARD_M,
        CHARACTER_MODEL,
        format!("{clip_name}: right hand must withdraw back to idle after frame {stroke_end}"),
    );

    let withdrawal_mid = (stroke_end + recovery) / 2;
    match sample_wrist(withdrawal_mid) {
        Ok(mid_pos) => failures.require(
            contact_end.z - mid_pos.z >= MIN_WITHDRAWAL_MID_STEP_M
                && mid_pos.z - end.z >= MIN_WITHDRAWAL_MID_STEP_M,
            CHARACTER_MODEL,
            format!(
                "{clip_name}: right hand must withdraw smoothly through frame {withdrawal_mid} instead of snapping on recovery"
            ),
        ),
        Err(error) => failures.add(CHARACTER_MODEL, error),
    }

    check_full_clip_clearance(
        character,
        parent_map,
        poses,
        nodes.right_wrist,
        to_vellik,
        recovery,
        failures,
    );

    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut path_length = 0.0_f32;
    let mut closest_to_contact = f32::INFINITY;
    let mut previous: Option<Vec3> = None;

    for frame in stroke_start..=stroke_end {
        let player_wrist = match sample_wrist(frame) {
            Ok(pos) => pos,
            Err(error) => {
                failures.add(CHARACTER_MODEL, error);
                return;
            }
        };
        let vellik_wrist = to_vellik.transform_point3(player_wrist);
        min_x = min_x.min(vellik_wrist.x);
        max_x = max_x.max(vellik_wrist.x);
        closest_to_contact =
            closest_to_contact.min(vellik_wrist.distance(PET_VELLIK.contact_point_m));
        if let Some(prev) = previous {
            path_length += vellik_wrist.distance(prev);
        }
        previous = Some(vellik_wrist);
    }

    let lateral_span = max_x - min_x;
    failures.require(
        lateral_span >= MIN_STROKE_LATERAL_M && path_length >= MIN_STROKE_PATH_M,
        CHARACTER_MODEL,
        format!(
            "{clip_name}: stroking hand must sweep gently across the head during frames {stroke_start}..={stroke_end} (lateral {lateral_span:.3} m, path {path_length:.3} m)"
        ),
    );
    failures.require(
        closest_to_contact <= MAX_CONTACT_WRIST_GAP_M,
        CHARACTER_MODEL,
        format!(
            "{clip_name}: right wrist stays {closest_to_contact:.3} m from contact point {:?} (max {MAX_CONTACT_WRIST_GAP_M:.2} m)",
            PET_VELLIK.contact_point_m
        ),
    );

    check_lean_and_head_turn(
        character,
        parent_map,
        poses,
        nodes,
        stroke_start,
        stroke_end,
        failures,
    );
}

fn check_full_clip_clearance(
    character: &Model,
    parent_map: &[Option<usize>],
    poses: &PoseTracks,
    right_wrist: usize,
    to_vellik: Mat4,
    recovery: u32,
    failures: &mut Failures,
) {
    let clip_name = CLIPS[PET_VELLIK_CLIP];
    let min_edge_z = PET_VELLIK.contact_point_m.z + MIN_FRONT_SURFACE_OFFSET_M;
    let min_center_z = PET_VELLIK.contact_point_m.z + HAND_RADIUS_M;
    for frame in 0..=recovery {
        let player_wrist = match poses.world_position(character, parent_map, right_wrist, frame) {
            Ok(pos) => pos,
            Err(error) => {
                failures.add(CHARACTER_MODEL, error);
                return;
            }
        };
        let vellik_wrist = to_vellik.transform_point3(player_wrist);
        let min_allowed_z = if vellik_wrist.x.abs() <= CENTER_NOSE_HALF_WIDTH_M {
            min_center_z
        } else {
            min_edge_z
        };
        if vellik_wrist.z < min_allowed_z {
            failures.add(
                CHARACTER_MODEL,
                format!(
                    "{clip_name} frame {frame}: right wrist z={:.3} m at x={:+.3} m penetrates past the head front clearance ({min_allowed_z:.3} m)",
                    vellik_wrist.z, vellik_wrist.x
                ),
            );
            return;
        }
    }
}

fn check_lean_and_head_turn(
    character: &Model,
    parent_map: &[Option<usize>],
    poses: &PoseTracks,
    nodes: &PetNodes,
    stroke_start: u32,
    stroke_end: u32,
    failures: &mut Failures,
) {
    let clip_name = CLIPS[PET_VELLIK_CLIP];
    let head_start = match poses.world_matrix(character, parent_map, nodes.head, 0) {
        Ok(pose) => pose,
        Err(error) => {
            failures.add(CHARACTER_MODEL, error);
            return;
        }
    };
    let (_, start_rot, start_pos) = head_start.to_scale_rotation_translation();
    let mut max_lean = 0.0_f32;
    let mut max_turn = 0.0_f32;
    for frame in stroke_start..=stroke_end {
        match poses.world_matrix(character, parent_map, nodes.head, frame) {
            Ok(head_pose) => {
                let (_, rot, pos) = head_pose.to_scale_rotation_translation();
                max_lean = max_lean.max(pos.z - start_pos.z);
                max_turn = max_turn.max(start_rot.angle_between(rot));
            }
            Err(error) => {
                failures.add(CHARACTER_MODEL, error);
                return;
            }
        }
    }
    failures.require(
        max_lean >= MIN_LEAN_FORWARD_M,
        CHARACTER_MODEL,
        format!("{clip_name}: torso must lean forward during the stroke (found {max_lean:.3} m)"),
    );
    failures.require(
        max_turn >= MIN_HEAD_TURN_RAD,
        CHARACTER_MODEL,
        format!("{clip_name}: head must turn during the stroke (found {max_turn:.3} rad)"),
    );
}

fn vellik_from_player(stance_offset_m: Vec3, facing_in_vellik: Vec3) -> Mat4 {
    let z_axis = facing_in_vellik.normalize();
    let x_axis = Vec3::Y.cross(z_axis).normalize();
    Mat4::from_cols(
        x_axis.extend(0.0),
        Vec3::Y.extend(0.0),
        z_axis.extend(0.0),
        stance_offset_m.extend(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset_check::{Animation, Node, Property, Track, Transform};
    use glam::Quat;

    const FPS: f32 = 24.0;

    fn node(name: &str, translation: [f32; 3], children: Vec<usize>) -> Node {
        Node {
            name: Some(name.into()),
            transform: Transform::Trs {
                translation,
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
            },
            mesh: None,
            children,
        }
    }

    fn trs_track(
        node: usize,
        property: Property,
        frames: impl IntoIterator<Item = (u32, [f32; 4])>,
    ) -> Track {
        let mut times = Vec::new();
        let mut values = Vec::new();
        for (frame, value) in frames {
            times.push(f32::from(u16::try_from(frame).expect("small test frame")) / FPS);
            values.push(value);
        }
        Track {
            node,
            property,
            times,
            values,
        }
    }

    fn base_character(pet_clip: Option<Animation>) -> Model {
        let id = [0.0, 0.0, 0.0, 1.0];
        // Minimal hierarchy matching PlutonianRig bone names and parent links.
        let nodes = vec![
            node("root", [0.0, 0.0, 0.0], vec![1, 9, 10]),
            node("spine", [0.0, 0.70, 0.0], vec![2, 3, 6]),
            node("head", [0.0, 0.60, 0.0], vec![]),
            node("arm-1", [-0.34, 0.60, 0.0], vec![4]),
            node("forearm-1", [-0.05, -0.38, 0.0], vec![5]),
            node("sword_grip_right", [-0.03, -0.27, 0.02], vec![]),
            node("arm1", [0.34, 0.60, 0.0], vec![7]),
            node("forearm1", [0.05, -0.38, 0.0], vec![8]),
            node("sword_grip_left", [0.03, -0.27, 0.02], vec![]),
            node("leg-1", [-0.15, 0.70, 0.0], vec![]),
            node("leg1", [0.15, 0.70, 0.0], vec![]),
        ];
        let idle = Animation {
            name: IDLE_CLIP.into(),
            duration_s: Some(2.0),
            drives_morph_weights: false,
            tracks: vec![trs_track(0, Property::Rotation, [(1, id)])],
        };
        let mut animations = vec![idle];
        if let Some(pet) = pet_clip {
            animations.push(pet);
        }
        Model {
            world_triangles: Vec::new(),
            scenes: vec![vec![0]],
            meshes: vec![],
            mesh_primitive_materials: vec![],
            morph_targets: vec![],
            materials: vec![],
            nodes,
            has_skin: true,
            has_external_images: false,
            has_external_buffers: false,
            animations,
            decode_failures: vec![],
        }
    }

    fn valid_pet_clip() -> Animation {
        let start = sample_frame(PET_VELLIK.stroke_start_s);
        let mid = (start + sample_frame(PET_VELLIK.stroke_end_s)) / 2;
        let end = sample_frame(PET_VELLIK.stroke_end_s);
        let recovery = sample_frame(PET_VELLIK.recovery_end_s);

        let id = [0.0, 0.0, 0.0, 1.0];
        let lean_quat = Quat::from_rotation_x(0.25);
        let lean = lean_quat.to_array();
        let turn = Quat::from_rotation_y(0.22).to_array();
        let rest_wrist = [-0.03, -0.27, 0.02, 0.0];
        // Compute forearm-local wrist translations that place the wrist at exact
        // player-space stroke endpoints under the leaning spine.
        let forearm_under_lean = Mat4::from_translation(Vec3::new(0.0, 0.70, 0.0))
            * Mat4::from_quat(lean_quat)
            * Mat4::from_translation(Vec3::new(-0.34, 0.60, 0.0))
            * Mat4::from_translation(Vec3::new(-0.05, -0.38, 0.0));
        let inv_forearm = forearm_under_lean.inverse();
        let to_local = |player_world: Vec3| {
            inv_forearm
                .transform_point3(player_world)
                .extend(0.0)
                .to_array()
        };
        let stroke_right = to_local(Vec3::new(-0.20, 1.22, 0.65));
        let stroke_center = to_local(Vec3::new(0.0, 1.24, 0.61));
        let stroke_left = to_local(Vec3::new(0.11, 1.23, 0.61));
        let lerp_arr = |a: [f32; 4], b: [f32; 4], t: f32| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
                0.0,
            ]
        };

        let mut spine_frames = Vec::new();
        let mut head_frames = Vec::new();
        let mut wrist_frames = Vec::new();
        for f in 0..=recovery {
            let leaning = f >= start && f <= end;
            spine_frames.push((f, if leaning { lean } else { id }));
            head_frames.push((f, if leaning { turn } else { id }));
            let wrist = if f == 0 || f == recovery {
                rest_wrist
            } else if f < start {
                let t = f32::from(u16::try_from(f).expect("small"))
                    / f32::from(u16::try_from(start).expect("small"));
                lerp_arr(rest_wrist, stroke_right, t)
            } else if f <= mid {
                let half = (start + mid) / 2;
                if f <= half {
                    let t = f32::from(u16::try_from(f - start).expect("small"))
                        / f32::from(u16::try_from(half - start).expect("small"));
                    lerp_arr(stroke_right, stroke_center, t)
                } else {
                    let t = f32::from(u16::try_from(f - half).expect("small"))
                        / f32::from(u16::try_from(mid - half).expect("small"));
                    lerp_arr(stroke_center, stroke_left, t)
                }
            } else if f <= end {
                let half = (mid + end) / 2;
                if f <= half {
                    let t = f32::from(u16::try_from(f - mid).expect("small"))
                        / f32::from(u16::try_from(half - mid).expect("small"));
                    lerp_arr(stroke_left, stroke_center, t)
                } else {
                    let t = f32::from(u16::try_from(f - half).expect("small"))
                        / f32::from(u16::try_from(end - half).expect("small"));
                    lerp_arr(stroke_center, stroke_right, t)
                }
            } else {
                let t = f32::from(u16::try_from(f - end).expect("small"))
                    / f32::from(u16::try_from(recovery - end).expect("small"));
                lerp_arr(stroke_right, rest_wrist, t)
            };
            wrist_frames.push((f, wrist));
        }

        Animation {
            name: CLIPS[PET_VELLIK_CLIP].into(),
            duration_s: Some(PET_VELLIK.recovery_end_s),
            drives_morph_weights: false,
            tracks: vec![
                trs_track(
                    0,
                    Property::Translation,
                    [(0, [0.0; 4]), (recovery, [0.0; 4])],
                ),
                trs_track(1, Property::Rotation, spine_frames),
                trs_track(2, Property::Rotation, head_frames),
                trs_track(5, Property::Translation, wrist_frames),
            ],
        }
    }

    #[test]
    fn pet_vellik_validation_rejects_broken_clips_and_accepts_valid_motion() {
        let mut valid_failures = Failures::default();
        check(
            &base_character(Some(valid_pet_clip())),
            &BTreeMap::new(),
            &mut valid_failures,
        );
        assert!(
            valid_failures.0.is_empty(),
            "expected valid synthetic PetVellik to pass, got: {:?}",
            valid_failures.0
        );

        let recovery = sample_frame(PET_VELLIK.recovery_end_s);
        let cases: &[(&str, Box<dyn Fn(&mut Animation)>, &str)] = &[
            (
                "motionless hand",
                Box::new(|clip| {
                    let wrist = clip.tracks.iter_mut().find(|t| t.node == 5).expect("wrist");
                    let rest = wrist.values[0];
                    wrist.values.fill(rest);
                }),
                "must reach forward and up",
            ),
            (
                "missing recovery",
                Box::new(|clip| {
                    let wrist = clip.tracks.iter_mut().find(|t| t.node == 5).expect("wrist");
                    let held = wrist.values
                        [usize::try_from(sample_frame(PET_VELLIK.stroke_start_s)).expect("idx")];
                    *wrist.values.last_mut().expect("last") = held;
                }),
                "must match Idle",
            ),
            (
                "static hold without lateral sweep",
                Box::new(|clip| {
                    let wrist = clip.tracks.iter_mut().find(|t| t.node == 5).expect("wrist");
                    let start =
                        usize::try_from(sample_frame(PET_VELLIK.stroke_start_s)).expect("idx");
                    let end = usize::try_from(sample_frame(PET_VELLIK.stroke_end_s)).expect("idx");
                    let held = wrist.values[start];
                    for slot in &mut wrist.values[start..=end] {
                        *slot = held;
                    }
                }),
                "must sweep gently across the head",
            ),
            (
                "moving root",
                Box::new(move |clip| {
                    clip.tracks[0] = trs_track(
                        0,
                        Property::Translation,
                        (0..=recovery)
                            .map(|f| (f, [0.0, 0.0, if f == 10 { 0.25 } else { 0.0 }, 0.0])),
                    );
                }),
                "must stay stationary and grounded",
            ),
            (
                "reach-phase penetration",
                Box::new(|clip| {
                    let wrist = clip.tracks.iter_mut().find(|t| t.node == 5).expect("wrist");
                    wrist.values[8] = [0.39, 0.32, 0.90, 0.0];
                }),
                "penetrates past the head front clearance",
            ),
            (
                "late snap-back withdrawal",
                Box::new(|clip| {
                    let end = usize::try_from(sample_frame(PET_VELLIK.stroke_end_s)).expect("idx");
                    for node in [1, 5] {
                        let track = clip
                            .tracks
                            .iter_mut()
                            .find(|t| t.node == node)
                            .expect("track");
                        let held = track.values[end];
                        let last = track.values.len() - 1;
                        for slot in &mut track.values[end..last] {
                            *slot = held;
                        }
                    }
                }),
                "must withdraw smoothly",
            ),
            (
                "missing head sample at frame 0",
                Box::new(|clip| {
                    let head = clip.tracks.iter_mut().find(|t| t.node == 2).expect("head");
                    head.times.remove(0);
                    head.values.remove(0);
                }),
                "head missing varying Rotation sample",
            ),
        ];

        for (label, mutate, expected_fragment) in cases {
            let mut clip = valid_pet_clip();
            mutate(&mut clip);
            let mut failures = Failures::default();
            check(&base_character(Some(clip)), &BTreeMap::new(), &mut failures);
            assert!(
                failures.0.iter().any(|msg| msg.contains(expected_fragment)),
                "case {label:?} expected failure containing {expected_fragment:?}, got {:?}",
                failures.0
            );
        }

        // Missing clip is caught by check_clip_names in check_character.
        let mut missing_failures = Failures::default();
        super::super::super::check_clip_names(
            CHARACTER_MODEL,
            &base_character(None),
            [IDLE_CLIP, CLIPS[PET_VELLIK_CLIP]],
            &mut missing_failures,
        );
        assert!(
            missing_failures
                .0
                .iter()
                .any(|msg| msg.contains("expected clip \"PetVellik\" not found")),
            "missing PetVellik clip must fail validation: {:?}",
            missing_failures.0
        );
    }
}
