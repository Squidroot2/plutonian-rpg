"""Drawn-fist guard locomotion and independent per-hand punch animations."""

import math
from itertools import pairwise
from typing import NamedTuple

from mathutils import Matrix, Vector

LOCOMOTION_BASES = ('Idle', 'Walk', 'Run', 'Jump')
PUNCH_WINDUP_FRAME = 3
PUNCH_IMPACT_FRAME = 5
PUNCH_FOLLOW_FRAME = 7
PUNCH_FRAMES = 12


class WristTarget(NamedTuple):
    """Hand target in character meters and Euler orientation in degrees."""

    width: float
    depth: float
    height: float
    pitch: float
    yaw: float
    roll: float


# Side -1 is main hand (right); side +1 is off hand (left).
GUARD = WristTarget(width=0.31, depth=-0.40, height=1.12, pitch=12, yaw=-16, roll=-8)
GUARD_SHOULDER = (0.015, -0.04, 0.0)

PUNCH_KEYFRAMES = (
    (0, GUARD, GUARD_SHOULDER),
    (
        PUNCH_WINDUP_FRAME,
        WristTarget(width=0.38, depth=-0.14, height=1.07, pitch=18, yaw=18, roll=-14),
        (0.02, 0.05, -0.01),
    ),
    (
        PUNCH_IMPACT_FRAME,
        WristTarget(width=0.18, depth=-0.71, height=1.18, pitch=0, yaw=-4, roll=4),
        (-0.03, -0.11, 0.01),
    ),
    (
        PUNCH_FOLLOW_FRAME,
        WristTarget(width=0.22, depth=-0.60, height=1.15, pitch=4, yaw=-8, roll=0),
        (-0.015, -0.08, 0.0),
    ),
    (PUNCH_FRAMES, GUARD, GUARD_SHOULDER),
)


def elbow_hint(side):
    # Keep elbows below the shoulder-to-fist line so the forearms angle upward into guard.
    return Vector((side * 0.65, 0.25, -0.75))


def hand_pose(side, pose, shoulder):
    rotation = (
        Matrix.Rotation(math.radians(side * pose.yaw), 3, 'Z')
        @ Matrix.Rotation(math.radians(pose.pitch), 3, 'X')
        @ Matrix.Rotation(math.radians(side * pose.roll), 3, 'Y')
    )
    sx, sy, sz = shoulder
    return (
        Vector((side * pose.width, pose.depth, pose.height)),
        rotation,
        Vector((side * sx, sy, sz)),
    )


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
    pose = WristTarget(*(a + (b - a) * blend for a, b in zip(before_pose, after_pose)))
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
