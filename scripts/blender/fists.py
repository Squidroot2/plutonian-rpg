"""Drawn-fist guard locomotion and independent per-hand punch animations."""

import math
from itertools import pairwise

from mathutils import Matrix, Vector

LOCOMOTION_BASES = ('Idle', 'Walk', 'Run', 'Jump')
PUNCH_FRAMES = 12
PUNCH_IMPACT_FRAME = 5
PUNCH_RECOVERY_FRAME = 12

# Hand target in character meters (width, depth, height), then pitch, yaw, roll in degrees.
# Side -1 is main hand (right); side +1 is off hand (left).
GUARD = (0.31, -0.40, 1.12, 12, -16, -8)
GUARD_SHOULDER = (0.015, -0.04, 0.0)

PUNCH_KEYFRAMES = (
    (0, GUARD, GUARD_SHOULDER),
    (3, (0.38, -0.14, 1.07, 18, 18, -14), (0.02, 0.05, -0.01)),
    (5, (0.18, -0.71, 1.18, 0, -4, 4), (-0.03, -0.11, 0.01)),
    (7, (0.22, -0.60, 1.15, 4, -8, 0), (-0.015, -0.08, 0.0)),
    (12, GUARD, GUARD_SHOULDER),
)


def elbow_hint(side):
    # Keep elbows below the shoulder-to-fist line so the forearms angle upward into guard.
    return Vector((side * 0.65, 0.25, -0.75))


def hand_pose(side, pose, shoulder):
    width, depth, height, pitch, yaw, roll = pose
    rotation = (
        Matrix.Rotation(math.radians(side * yaw), 3, 'Z')
        @ Matrix.Rotation(math.radians(pitch), 3, 'X')
        @ Matrix.Rotation(math.radians(side * roll), 3, 'Y')
    )
    sx, sy, sz = shoulder
    return Vector((side * width, depth, height)), rotation, Vector((side * sx, sy, sz))


def sample_punch(frame):
    (first, before_pose, before_shoulder), (last, after_pose, after_shoulder) = next(
        (a, b) for a, b in pairwise(PUNCH_KEYFRAMES) if a[0] <= frame <= b[0]
    )
    if frame == first:
        return before_pose, before_shoulder
    if frame == last:
        return after_pose, after_shoulder
    blend = (frame - first) / (last - first)
    blend = blend * blend * (3 - 2 * blend)
    pose = tuple(a + (b - a) * blend for a, b in zip(before_pose, after_pose))
    shoulder = tuple(a + (b - a) * blend for a, b in zip(before_shoulder, after_shoulder))
    return pose, shoulder


def add_locomotion(rig, bases, copy_locomotion_for_arms, key_wrist_pose, reset_character_pose):
    rig.animation_data_create()
    rig.animation_data.action = None
    for base in bases:
        for frame in copy_locomotion_for_arms(rig, 'Fist', base):
            for side in (-1, 1):
                target, rotation, shoulder = hand_pose(side, GUARD, GUARD_SHOULDER)
                key_wrist_pose(rig, side, target, rotation, frame, shoulder, elbow_hint(side))
    reset_character_pose(rig)


def add_punches(rig, key_wrist_pose, new_action, reset_character_pose):
    rig.animation_data_create()
    for side, name in [(-1, 'FistMainPunch'), (1, 'FistOffPunch')]:
        new_action(rig, name)
        for frame in range(PUNCH_FRAMES + 1):
            pose, shoulder = sample_punch(frame)
            target, rotation, shoulder_offset = hand_pose(side, pose, shoulder)
            key_wrist_pose(rig, side, target, rotation, frame, shoulder_offset, elbow_hint(side))
        reset_character_pose(rig)
