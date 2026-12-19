"""Full-body PetVellik player animation authored against the shipped Vellik."""

import math
from itertools import pairwise

from mathutils import Euler, Matrix, Vector

CLIP = 'PetVellik'
FPS = 24
STROKE_START_FRAME = 15
STROKE_TURN_FRAME = 27
STROKE_END_FRAME = 39
TOTAL_FRAMES = 54

# Staging contract in Vellik-local Bevy coordinates (Y up, Vellik facing +Z).
# Vellik parked collider spans Z in [-1.55, +1.55]; player capsule radius is 0.32 m.
STANCE_OFFSET_BEVY = (0.0, 0.0, 2.25)
FACING_IN_VELLIK_BEVY = (0.0, 0.0, -1.0)
CONTACT_POINT_BEVY = (0.0, 1.24, 1.52)

# Blend IK arm poses cleanly out of and back into the exact Idle rest pose.
REST_BLEND_FRAMES = 5

# Spine rotation in degrees: (pitch forward +X, yaw left +Z, roll left +Y) in Blender frame.
SPINE_TRACK = (
    (0, (0.0, 0.0, 0.0)),
    (7, (8.0, 6.0, -1.0)),
    (STROKE_START_FRAME, (15.0, 10.0, -2.0)),
    (21, (16.0, 5.0, 0.0)),
    (STROKE_TURN_FRAME, (16.0, -1.0, 2.0)),
    (33, (15.0, 4.0, 0.0)),
    (STROKE_END_FRAME, (14.0, 9.0, -2.0)),
    (47, (5.0, 4.0, 0.0)),
    (TOTAL_FRAMES, (0.0, 0.0, 0.0)),
)

# Head rotation relative to spine in degrees: (pitch +X, yaw +Z, roll +Y).
HEAD_TRACK = (
    (0, (0.0, 0.0, 0.0)),
    (6, (-5.0, -10.0, -4.0)),
    (STROKE_START_FRAME, (-9.0, -13.0, -8.0)),
    (21, (-9.0, -3.0, -7.0)),
    (STROKE_TURN_FRAME, (-8.0, 8.0, -5.0)),
    (33, (-9.0, 0.0, -7.0)),
    (STROKE_END_FRAME, (-9.0, -9.0, -8.0)),
    (47, (-4.0, -4.0, -3.0)),
    (TOTAL_FRAMES, (0.0, 0.0, 0.0)),
)

# Right wrist (`sword_grip_right`) target in character-space Blender meters
# (x, y, z) plus orientation (pitch, yaw, roll) in degrees.
# Character faces -Y, right is -X, Z is up.
# At STANCE_OFFSET_BEVY = (0, 0, 2.25) facing -Z_vellik:
#   x_vellik = -x_bl, y_vellik = z_bl, z_vellik = 2.25 + y_bl.
RIGHT_HAND_TRACK = (
    (0, (-0.42, -0.02, 0.65, 0.0, 0.0, 0.0)),
    (5, (-0.40, -0.21, 0.84, -18.0, -10.0, -6.0)),
    (10, (-0.31, -0.46, 1.07, -32.0, -14.0, -10.0)),
    (STROKE_START_FRAME, (-0.21, -0.68, 1.22, -38.0, -14.0, -8.0)),
    (21, (-0.02, -0.61, 1.24, -40.0, 0.0, -5.0)),
    (STROKE_TURN_FRAME, (0.11, -0.615, 1.225, -38.0, 10.0, -3.0)),
    (33, (-0.02, -0.61, 1.23, -40.0, 0.0, -5.0)),
    (STROKE_END_FRAME, (-0.19, -0.67, 1.21, -36.0, -12.0, -8.0)),
    (44, (-0.30, -0.43, 1.03, -26.0, -12.0, -8.0)),
    (49, (-0.39, -0.18, 0.82, -14.0, -8.0, -5.0)),
    (TOTAL_FRAMES, (-0.42, -0.02, 0.65, 0.0, 0.0, 0.0)),
)

# Relaxed free left arm counter-pitch so gravity keeps it hanging naturally while leaning in.
LEFT_ARM_TRACK = (
    (0, (0.0, 0.0, 0.0, 0.0)),
    (STROKE_START_FRAME, (-13.0, -6.0, 4.0, 9.0)),
    (STROKE_TURN_FRAME, (-14.0, 1.0, 4.0, 9.0)),
    (STROKE_END_FRAME, (-12.0, -5.0, 4.0, 8.0)),
    (TOTAL_FRAMES, (0.0, 0.0, 0.0, 0.0)),
)


def smoothstep(t):
    t = max(0.0, min(1.0, t))
    return t * t * (3.0 - 2.0 * t)


def sample_track(keyframes, frame):
    (first, before), (last, after) = next(
        (a, b) for a, b in pairwise(keyframes) if a[0] <= frame <= b[0]
    )
    if frame == first:
        return before
    if frame == last:
        return after
    blend = smoothstep((frame - first) / (last - first))
    return tuple(a + (b - a) * blend for a, b in zip(before, after))


def euler_matrix(pitch_deg, yaw_deg, roll_deg):
    return (
        Matrix.Rotation(math.radians(yaw_deg), 3, 'Z')
        @ Matrix.Rotation(math.radians(pitch_deg), 3, 'X')
        @ Matrix.Rotation(math.radians(roll_deg), 3, 'Y')
    )


def blend_basis_with_rest(bone, weight):
    """Interpolate a pose bone's matrix_basis between rest identity and its posed transform."""
    if weight <= 0.0:
        bone.location = (0.0, 0.0, 0.0)
        bone.rotation_mode = 'XYZ'
        bone.rotation_euler = (0.0, 0.0, 0.0)
        bone.scale = (1.0, 1.0, 1.0)
        return
    if weight >= 1.0:
        return
    loc, rot, scale = bone.matrix_basis.decompose()
    blended_loc = Vector((0.0, 0.0, 0.0)).lerp(loc, weight)
    blended_rot = Euler((0.0, 0.0, 0.0), 'XYZ').to_quaternion().slerp(rot, weight)
    blended_scale = Vector((1.0, 1.0, 1.0)).lerp(scale, weight)
    bone.location = blended_loc
    bone.rotation_mode = 'XYZ'
    bone.rotation_euler = blended_rot.to_euler('XYZ')
    bone.scale = blended_scale


def rest_blend_weight(frame):
    if frame <= 0 or frame >= TOTAL_FRAMES:
        return 0.0
    if frame < REST_BLEND_FRAMES:
        return smoothstep(frame / REST_BLEND_FRAMES)
    if frame > TOTAL_FRAMES - REST_BLEND_FRAMES:
        return smoothstep((TOTAL_FRAMES - frame) / REST_BLEND_FRAMES)
    return 1.0


def add_animation(
    rig,
    new_action,
    key_pose,
    bend_arm,
    key_arm,
    key_wrist_rotation,
    reset_character_pose,
):
    rig.animation_data_create()
    new_action(rig, CLIP)
    spine_bone = rig.pose.bones['spine']
    head_bone = rig.pose.bones['head']
    left_arm = rig.pose.bones['arm1']
    left_forearm = rig.pose.bones['forearm1']
    left_wrist = rig.pose.bones['sword_grip_left']
    right_wrist = rig.pose.bones['sword_grip_right']
    spine_pivot = spine_bone.bone.head_local
    elbow_hint_world = Vector((-0.75, 0.20, -0.60))

    for frame in range(TOTAL_FRAMES + 1):
        # Keep root and planted legs stationary throughout.
        for bone_name in ('root', 'leg-1', 'leg1'):
            key_pose(rig.pose.bones[bone_name], Vector((0.0, 0.0, 0.0)), Matrix.Identity(3), frame)

        # Spine lean and subtle torso follow-through.
        spine_rot = euler_matrix(*sample_track(SPINE_TRACK, frame))
        key_pose(spine_bone, Vector((0.0, 0.0, 0.0)), spine_rot, frame)

        # Head turns and tilts gently toward the Vellik.
        head_rot = euler_matrix(*sample_track(HEAD_TRACK, frame))
        key_pose(head_bone, Vector((0.0, 0.0, 0.0)), head_rot, frame)

        # Transform world-space right-hand targets into spine-rest space so bend_arm
        # places the hand at exact character-world coordinates under the leaning spine.
        spine_delta = (
            Matrix.Translation(spine_pivot) @ spine_rot.to_4x4() @ Matrix.Translation(-spine_pivot)
        )
        inv_spine = spine_delta.inverted()
        inv_spine_rot = spine_rot.inverted()

        rx, ry, rz, rpitch, ryaw, rroll = sample_track(RIGHT_HAND_TRACK, frame)
        target_spine_space = inv_spine @ Vector((rx, ry, rz))
        wrist_rot_spine = inv_spine_rot @ euler_matrix(rpitch, ryaw, rroll)
        hint_spine = (inv_spine_rot @ elbow_hint_world).normalized()
        weight = rest_blend_weight(frame)

        arm, forearm, lower_pose = bend_arm(
            rig,
            -1,
            target_spine_space,
            Vector((-0.02, -0.03, 0.0)) * weight,
            hint_spine,
        )
        key_wrist_rotation(rig, -1, forearm, lower_pose, wrist_rot_spine, frame)
        if weight < 1.0:
            for bone in (arm, forearm, right_wrist):
                blend_basis_with_rest(bone, weight)
            for channel in ('rotation_euler', 'scale'):
                right_wrist.keyframe_insert(channel, frame=frame, group=right_wrist.name)
        key_arm(arm, forearm, frame)

        # Keep the free left arm hanging naturally under gravity while leaning in.
        lpitch, lyaw, lroll, lforearm_pitch = sample_track(LEFT_ARM_TRACK, frame)
        left_arm_rot = euler_matrix(lpitch, lyaw, lroll)
        left_forearm_rot = Matrix.Rotation(math.radians(lforearm_pitch), 3, 'X')
        key_pose(left_arm, Vector((0.0, 0.0, 0.0)), left_arm_rot, frame)
        key_pose(left_forearm, Vector((0.0, 0.0, 0.0)), left_forearm_rot, frame)
        key_pose(left_wrist, Vector((0.0, 0.0, 0.0)), Matrix.Identity(3), frame)

    reset_character_pose(rig)
