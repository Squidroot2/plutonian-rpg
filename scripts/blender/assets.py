"""Run with blender --background -noaudio --factory-startup --python scripts/blender/assets.py -- [--rebuild-all | --list | --export | <asset flag>].

With no script arguments (or -- --help) this prints usage and exits;
-- --rebuild-all is the explicit full rebuild that overwrites the editable
.blend sources under art/ as well as regenerating the GLB exports."""

import json
import math
import random
import struct
import sys
from dataclasses import dataclass
from itertools import pairwise
from pathlib import Path

import bpy
from mathutils import Matrix, Quaternion, Vector

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts' / 'blender'))
import background_armor
import background_gear
import beacon_trail
import bombs
import broodmother
import builds
import carapace_shield
import centiworm
import clara_abbey
import crossing
import facets
import firmament
import fists
import frontier_materials
import growths
import gullet_moth
import ilos_lantern
import inn_cellar
import markings
import musket
import perimeter
import pet_vellik
import powers
import roach_variants
import sawjaw
import scatter_pistol
import training_ground
import trapper_ridge
import village
import worm_nest
import worm_nest_interior
from asset_helpers import box, cone, export, finish, ico, material, save_export
from grounding import ground_outpost

ROOT = Path(__file__).resolve().parents[2]
random.seed(19)


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.context.scene.unit_settings.system = 'METRIC'
    bpy.context.scene.render.fps = 24


def character():
    reset()
    skin = material('Obsidian blue skin', (0.055, 0.13, 0.18), metal=0.15, roughness=0.58)
    cloth = material('Woven basalt cloak', (0.07, 0.065, 0.095), roughness=0.9)
    glow = material('Living phosphor', (0.18, 0.85, 0.78), 3)
    eye = material('Pale eyes', (0.7, 0.95, 1), 5)
    parts = []

    def part(o, bone):
        parts.append((o, bone))

    part(ico('Torso', (0, 0, 0.95), (0.28, 0.19, 0.39), skin, 2), 'spine')
    part(ico('Cranium', (0, 0, 1.55), (0.38, 0.26, 0.4), skin, 3), 'head')
    # Alien faces Blender -Y, exported as Bevy +Z.
    for side in [-1, 1]:
        part(ico('Eye', (side * 0.155, -0.239, 1.59), (0.085, 0.045, 0.12), eye, 2), 'head')
        part(ico('Horn light', (side * 0.28, 0.015, 2.12), (0.035, 0.035, 0.055), glow, 2), 'head')
        part(ico('Arm', (side * 0.39, 0, 1.0), (0.105, 0.105, 0.36), skin, 3), f'arm{side}')
        part(ico('Hand', (side * 0.42, -0.02, 0.65), (0.1, 0.11, 0.12), glow, 2), f'arm{side}')
        part(ico('Leg', (side * 0.15, 0, 0.38), (0.115, 0.13, 0.33), skin, 3), f'leg{side}')
        part(ico('Foot', (side * 0.15, -0.09, 0.10), (0.14, 0.22, 0.10), cloth, 3), f'leg{side}')
    for z in [0.92, 1.06, 1.2]:
        part(ico('Chest rune', (0, -0.21, z), (0.045, 0.025, 0.035), glow), 'spine')
    facets.character(part, skin, glow, cloth)
    bpy.ops.object.armature_add(location=(0, 0, 0))
    rig = bpy.context.object
    rig.name = 'PlutonianRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])
    specs = [
        ('root', (0, 0, 0), (0, 0, 0.2), None),
        ('spine', (0, 0, 0.7), (0, 0, 1.3), 'root'),
        ('head', (0, 0, 1.3), (0, 0, 1.95), 'spine'),
    ]
    for side in [-1, 1]:
        specs += [
            (f'arm{side}', (side * 0.34, 0, 1.3), (side * 0.42, 0, 0.65), 'spine'),
            (f'leg{side}', (side * 0.15, 0, 0.7), (side * 0.15, 0, 0.1), 'root'),
        ]
    for name, head, tail, parent in specs:
        b = bones.new(name)
        b.head, b.tail = head, tail
        if parent:
            b.parent = bones[parent]
    bpy.ops.object.mode_set(mode='OBJECT')
    for o, bone in parts:
        group = o.vertex_groups.new(name=bone)
        group.add(list(range(len(o.data.vertices))), 1, 'REPLACE')
        mod = o.modifiers.new('Rig', 'ARMATURE')
        mod.object = rig
        o.parent = rig
    for name, frames, swing, bob in [
        ('Idle', 48, 0.035, 0.025),
        ('Walk', 24, 0.55, 0.04),
        ('Run', 16, 0.85, 0.08),
        ('Jump', 24, 0.2, 0.025),
    ]:
        rig.animation_data_create()
        rig.animation_data.action = bpy.data.actions.new(name)
        for f in range(1, frames + 2):
            phase = (f - 1) / frames * math.tau
            for bone in rig.pose.bones:
                bone.rotation_mode = 'XYZ'
                bone.rotation_euler = (0, 0, 0)
                bone.location = (0, 0, 0)
                if bone.name.startswith('leg'):
                    sign = -1 if bone.name.endswith('-1') else 1
                    bone.rotation_euler.x = (
                        math.sin(phase) * swing * sign if name != 'Jump' else -0.35
                    )
                if bone.name.startswith('arm'):
                    sign = -1 if bone.name.endswith('-1') else 1
                    bone.rotation_euler.x = (
                        -math.sin(phase) * swing * sign if name != 'Jump' else -0.8
                    )
                if bone.name == 'spine':
                    bone.location.y = math.sin(phase * 2) * bob
                bone.keyframe_insert('rotation_euler', frame=f, group=bone.name)
                bone.keyframe_insert('location', frame=f, group=bone.name)
        rig.animation_data.action.use_fake_user = True
    rig.animation_data.action = None
    add_directional_walks(rig)
    add_spear_animations(rig)
    add_staff_animations(rig)
    add_sword_animations(rig)
    add_plutonian_death(rig)
    add_musket_animations(rig)
    add_pistol_animations(rig)
    add_shield_animations(rig)
    add_power_animations(rig)
    add_fist_animations(rig)
    add_pet_vellik_animation(rig)
    bpy.context.view_layer.update()
    builds.add_builds([o for o, _ in parts])
    save_export('plutonian')


# Carry the shaft at the right hip. The alien's right is Blender -X.
SPEAR_GRIP = (-0.40, -0.42, 0.84)
SPEAR_HAND_SPACING = 0.23
SPEAR_CARRY_ANGLE = math.radians(-16)

# The rig faces -Y and its right side is -X in Blender.
DIRECTIONAL_WALKS = {
    'WalkBack': (0, 1),
    'StrafeLeft': (1, 0),
    'StrafeRight': (-1, 0),
    'WalkForwardLeft': (1, -1),
    'WalkForwardRight': (-1, -1),
    'WalkBackLeft': (1, 1),
    'WalkBackRight': (-1, 1),
}


def new_action(rig, name):
    previous = bpy.data.actions.get(name)
    if previous is not None:
        bpy.data.actions.remove(previous)
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    rig.animation_data.action = action


def key_pose(bone, offset, rotation, frame):
    rest = bone.bone.matrix_local.to_3x3()
    bone.location = rest.inverted() @ offset
    bone.rotation_mode = 'XYZ'
    bone.rotation_euler = (rest.inverted() @ rotation @ rest).to_euler('XYZ')
    bone.keyframe_insert('location', frame=frame, group=bone.name)
    bone.keyframe_insert('rotation_euler', frame=frame, group=bone.name)


def add_plutonian_death(rig):
    rig.animation_data_create()
    new_action(rig, 'PlutonianDeath')
    for frame, height, roll, brace, bend in [
        (0, 0, 0, 0, 0),
        (4, -0.05, 12, 30, 18),
        (10, -0.23, 36, 55, 35),
        (17, 0.20, 84, 20, 12),
        (24, 0.25, 89, 12, 8),
    ]:
        root_rotation = Matrix.Rotation(math.radians(roll), 3, 'Y')
        for bone in rig.pose.bones:
            # The sword sockets inherit the forearms' collapse without their own keys.
            if bone.name in SWORD_GRIPS.values():
                continue
            offset = Vector((0, 0, height)) if bone.name == 'root' else Vector((0, 0, 0))
            rotation = Matrix.Identity(3)
            if bone.name == 'root':
                rotation = root_rotation
            elif bone.name == 'spine':
                rotation = Matrix.Rotation(math.radians(bend * 0.6), 3, 'X')
            elif bone.name == 'head':
                rotation = Matrix.Rotation(math.radians(-bend * 0.5), 3, 'Y')
            elif bone.name in ('arm-1', 'arm1'):
                side = -1 if bone.name == 'arm-1' else 1
                rotation = Matrix.Rotation(math.radians(-brace), 3, 'X')
                rotation = Matrix.Rotation(math.radians(-side * brace * 0.45), 3, 'Y') @ rotation
            elif bone.name in ('leg-1', 'leg1'):
                rotation = Matrix.Rotation(
                    math.radians(bend if bone.name == 'leg-1' else -bend * 0.5), 3, 'X'
                )
            key_pose(bone, offset, rotation, frame)
    rig.animation_data.action = None
    for bone in rig.pose.bones:
        bone.location = (0, 0, 0)
        bone.rotation_euler = (0, 0, 0)


def add_directional_walks(rig):
    rig.animation_data_create()
    frames = 20
    for name, (x, y) in DIRECTIONAL_WALKS.items():
        direction = Vector((x, y)).normalized()
        new_action(rig, name)
        for frame in range(frames + 1):
            cycle = (frame % frames) / frames
            key_pose(
                rig.pose.bones['spine'],
                Vector((0, 0, -0.022 * math.sin(math.tau * cycle) ** 2)),
                Matrix.Identity(3),
                frame,
            )
            for side, shift in [(-1, 0), (1, 0.5)]:
                phase = (cycle + shift) % 1.0
                # The planted foot sweeps against motion, then lifts and recovers.
                swing = max(0.0, 2 * phase - 1)
                stride = 1 - 4 * phase if phase < 0.5 else 2 * swing**2 * (3 - 2 * swing) - 1
                lift = 0.10 * math.sin(math.pi * swing) ** 2
                lateral = direction.x * 0.13 * stride + side * abs(direction.x) * 0.11
                forward = direction.y * 0.24 * stride
                rotation = (
                    Vector((0, 0, -1))
                    .rotation_difference(Vector((lateral, forward, -0.60)))
                    .to_matrix()
                )
                # Account for the shoe's extent so the planted foot stays at floor height.
                shoe_center = rotation @ Vector((0, -0.09, -0.60))
                shoe_extent = Vector(
                    (0.14 * rotation[2][0], 0.22 * rotation[2][1], 0.10 * rotation[2][2])
                ).length
                leg = rig.pose.bones[f'leg{side}']
                height = shoe_extent - shoe_center.z - leg.bone.head_local.z + lift
                key_pose(leg, Vector((0, 0, height)), rotation, frame)
                arm_swing = -0.24 * stride * direction.y
                key_pose(
                    rig.pose.bones[f'arm{side}'],
                    Vector((0, 0, 0)),
                    Matrix.Rotation(arm_swing, 3, 'X'),
                    frame,
                )
    rig.animation_data.action = None


def reset_character_pose(rig):
    rig.animation_data.action = None
    bpy.context.scene.frame_set(1)
    for bone in rig.pose.bones:
        if bone.name.startswith('arm'):
            bone.rotation_mode = 'XYZ'
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()


def add_spear_joints(rig):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    grip = bones.get('spear_grip') or bones.new('spear_grip')
    grip.head = SPEAR_GRIP
    grip.tail = Vector(SPEAR_GRIP) + Vector((0, 0, 0.15))
    grip.parent = bones['spine']
    for side in [-1, 1]:
        forearm = bones.get(f'forearm{side}') or bones.new(f'forearm{side}')
        forearm.head = (side * 0.39, 0, 0.92)
        forearm.tail = (side * 0.42, -0.02, 0.65)
        forearm.parent = bones[f'arm{side}']
    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.context.view_layer.update()
    add_weapon_holsters(rig)

    # Blend the original arm through the elbow. Unarmed clips still move both
    # pieces together because the new joints inherit the original arm motion.
    for obj in rig.children:
        if obj.type != 'MESH':
            continue
        for side in [-1, 1]:
            upper = obj.vertex_groups.get(f'arm{side}')
            if upper is None:
                continue
            lower = obj.vertex_groups.get(f'forearm{side}') or obj.vertex_groups.new(
                name=f'forearm{side}'
            )
            if obj.name.startswith('Hand'):
                lower.add(list(range(len(obj.data.vertices))), 1, 'REPLACE')
                upper.remove(list(range(len(obj.data.vertices))))
            elif obj.name.startswith('Arm'):
                for vertex in obj.data.vertices:
                    height = (obj.matrix_local @ vertex.co).z
                    bend = min(1.0, max(0.0, (0.985 - height) / 0.13))
                    upper.add([vertex.index], 1 - bend, 'REPLACE')
                    lower.add([vertex.index], bend, 'REPLACE')


def bend_arm(rig, side, target, shoulder_offset=None, elbow_hint=None):
    """Solve a two-bone arm IK for ``target`` in spine-rest space.

    ``target`` is expressed in armature space as if the spine were at rest,
    not in posed character world space.
    Callers posing the spine must transform a world-space target by the
    inverse spine delta first (see ``pet_vellik.add_animation``).
    """
    arm = rig.pose.bones[f'arm{side}']
    forearm = rig.pose.bones[f'forearm{side}']
    shoulder = arm.bone.head_local
    rest_elbow = forearm.bone.head_local
    rest_hand = forearm.bone.tail_local
    upper = rest_elbow - shoulder
    lower = rest_hand - rest_elbow
    # Bring the supporting shoulder forward to let the left arm reach across.
    if shoulder_offset is None:
        shoulder_offset = (
            Vector((-0.065, -0.15, -0.045)) if side == 1 else Vector((-0.02, -0.04, 0))
        )
    posed_shoulder = shoulder + shoulder_offset
    reach = target - posed_shoulder
    direction = reach.normalized()
    # Keep a bend even at full extension. Both segments stretch by the same
    # small amount so the wrist meets the grip without moving the shoulder.
    stretch = max(1.0, reach.length / (0.94 * (upper.length + lower.length)))
    upper_length = upper.length * stretch
    lower_length = lower.length * stretch
    along = (upper_length**2 - lower_length**2 + reach.length_squared) / (2 * reach.length)
    outward = Vector((side, -0.58, 0.22)) if elbow_hint is None else elbow_hint
    pole = (outward - outward.dot(direction) * direction).normalized()
    elbow = (
        posed_shoulder + along * direction + math.sqrt(max(0, upper_length**2 - along**2)) * pole
    )

    def posed_bone(bone, start, end, target_start, target_end):
        rotation = (end - start).rotation_difference(target_end - target_start)
        return (
            Matrix.Translation(target_start)
            @ rotation.to_matrix().to_4x4()
            @ Matrix.Scale(stretch, 4)
            @ Matrix.Translation(-start)
            @ bone.bone.matrix_local
        )

    upper_pose = posed_bone(arm, shoulder, rest_elbow, posed_shoulder, elbow)
    lower_pose = posed_bone(forearm, rest_elbow, rest_hand, elbow, target)
    arm.rotation_mode = forearm.rotation_mode = 'XYZ'
    arm.matrix_basis = arm.bone.matrix_local.inverted() @ upper_pose
    forearm.matrix_basis = (
        forearm.bone.matrix_local.inverted()
        @ arm.bone.matrix_local
        @ upper_pose.inverted()
        @ lower_pose
    )
    return arm, forearm, lower_pose


def key_arm(arm, forearm, frame):
    for bone in [arm, forearm]:
        for channel in ['location', 'rotation_euler', 'scale']:
            bone.keyframe_insert(channel, frame=frame, group=bone.name)


def set_spear_grip(rig, frame, advance=0.0, lift=0.0, yaw=SPEAR_CARRY_ANGLE, lean=0.0):
    rear = Vector(SPEAR_GRIP) + Vector((0, -advance, lift))
    # Keep the shaft level while the chest pitches forward under it.
    shaft_rotation = Matrix.Rotation(-lean, 3, 'X') @ Matrix.Rotation(yaw, 3, 'Z')
    key_shaft_pose(rig, frame, rear, shaft_rotation, SPEAR_HAND_SPACING)


def key_shaft_pose(rig, frame, rear, shaft_rotation, hand_spacing):
    grip = rig.pose.bones['spear_grip']
    rest = grip.bone.matrix_local.to_3x3()
    grip.location = rest.inverted() @ (rear - Vector(SPEAR_GRIP))
    grip.rotation_mode = 'XYZ'
    grip.rotation_euler = (rest.inverted() @ shaft_rotation @ rest).to_euler('XYZ')
    for channel in ['location', 'rotation_euler']:
        grip.keyframe_insert(channel, frame=frame, group=grip.name)
    for side, spacing in [(-1, 0.0), (1, hand_spacing)]:
        target = rear + shaft_rotation @ Vector((0, -spacing, 0))
        arm, forearm, _ = bend_arm(rig, side, target)
        key_arm(arm, forearm, frame)


def copy_locomotion_for_arms(rig, prefix, base):
    from bpy_extras.anim_utils import action_get_channelbag_for_slot

    name = prefix + base
    previous = bpy.data.actions.get(name)
    if previous is not None:
        bpy.data.actions.remove(previous)
    source = bpy.data.actions[base]
    action = source.copy()
    action.name = name
    action.use_fake_user = True
    rig.animation_data.action = action
    channelbag = action_get_channelbag_for_slot(action, rig.animation_data.action_slot)
    for curve in list(channelbag.fcurves):
        if curve.data_path.startswith(('pose.bones["arm1"]', 'pose.bones["arm-1"]')):
            channelbag.fcurves.remove(curve)
    return source.frame_range


def add_spear_locomotion(rig, bases):
    rig.animation_data_create()
    rig.animation_data.action = None
    for base in bases:
        # Both arms hold the same shaft-relative pose as their shared spine moves.
        for frame in copy_locomotion_for_arms(rig, 'Spear', base):
            set_spear_grip(rig, frame)
    reset_character_pose(rig)


def add_weapon_holsters(rig):
    """Author the shared polearm and hip mounts without replacing other rig work."""
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    mounts = [
        (
            'polearm_holster',
            'spine',
            Vector((0, 0.40, 1.33)) - 0.86 * Vector((0.62, 0, 0.78)).normalized(),
            Vector((0.62, 0, 0.78)).normalized(),
            0,
        ),
    ]
    # Tuck the hip holsters onto the rear torso of `spine` and roll the wide crossguard
    # and pickaxe head behind the hip so swinging arms clear them through a sprint.
    for side, name in [(-1, 'right_hip_holster'), (1, 'left_hip_holster')]:
        mounts.append(
            (
                name,
                'spine',
                Vector((side * 0.23, 0.35, 1.15)),
                Vector((side * 0.08, 0.26, -0.96)).normalized(),
                side * 90,
            )
        )
    for name, parent, position, direction, roll_deg in mounts:
        holster = bones.get(name) or bones.new(name)
        holster.parent = bones[parent]
        holster.head = (0, 0, 0)
        holster.tail = (0, 0, 0.15)
        holster.roll = 0
        holster.use_deform = False
        rotation = Vector((0, -1, 0)).rotation_difference(direction).to_matrix().to_4x4()
        twist = Matrix.Rotation(math.radians(roll_deg), 4, 'Y')
        frame = rotation @ twist @ holster.matrix
        frame.translation = position
        holster.matrix = frame
    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.context.view_layer.update()
    ilos_lantern.add_mount(rig)


STAFF_NAME = 'hushcap_staff'
STAFF_HAND_SPACING = 0.34
STAFF_HOLSTER = 'staff_holster'
# Midpoint of the [-0.65, +1.26] m shaft along +Z, centering the staff across the back like polearm_holster centers spears.
STAFF_HOLSTER_MIDPOINT = 0.305
# Rear grip in chest space, shaft yaw and upward tilt, then chest twist (degrees).
STAFF_READY = (-0.22, -0.33, 0.91, 75, 28, 0)


def add_staff_holster(rig):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    grip = bones['spear_grip']
    # Center the balanced staff across the back so the cut heel clears the ground.
    holster = bones.get(STAFF_HOLSTER) or bones.new(STAFF_HOLSTER)
    holster.parent = bones['spine']
    holster.head = (0, 0, 0)
    holster.tail = (0, 0, 0.15)
    holster.roll = 0
    holster.use_deform = False
    direction = Vector((0.62, 0, 0.78)).normalized()
    rotation = Vector((0, -1, 0)).rotation_difference(direction).to_matrix().to_4x4()
    back = Vector((0, 0.40, 1.13))
    holster_frame = rotation @ grip.matrix
    holster_frame.translation = back - STAFF_HOLSTER_MIDPOINT * direction
    holster.matrix = holster_frame
    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.context.view_layer.update()


def key_staff_pose(rig, frame, pose):
    x, y, z, yaw, tilt, _twist = pose
    rotation = Matrix.Rotation(math.radians(yaw), 3, 'Z') @ Matrix.Rotation(
        math.radians(-tilt), 3, 'X'
    )
    key_shaft_pose(rig, frame, Vector((x, y, z)), rotation, STAFF_HAND_SPACING)


def add_staff_locomotion(rig, bases):
    for base in bases:
        for frame in copy_locomotion_for_arms(rig, 'Staff', base):
            key_staff_pose(rig, frame, STAFF_READY)
    reset_character_pose(rig)


def add_staff_animations(rig):
    add_staff_holster(rig)
    add_staff_locomotion(rig, ['Idle', 'Walk', 'Run', 'Jump', *DIRECTIONAL_WALKS])
    new_action(rig, 'StaffSweep')
    poses = [
        (0, STAFF_READY),
        (4, (-0.13, -0.28, 1.03, 99, 35, 16)),
        (8, (-0.06, -0.52, 0.99, 12, 4, -12)),
        (11, (0.08, -0.39, 0.93, -44, -9, -24)),
        (20, STAFF_READY),
    ]
    for frame in range(21):
        (start, before), (end, after) = next(
            pair for pair in pairwise(poses) if pair[0][0] <= frame <= pair[1][0]
        )
        blend = (frame - start) / (end - start)
        blend = blend * blend * (3 - 2 * blend)
        pose = tuple(a + (b - a) * blend for a, b in zip(before, after))
        twist = Matrix.Rotation(math.radians(pose[-1]), 3, 'Z')
        key_pose(rig.pose.bones['spine'], Vector((0, 0, 0)), twist, frame)
        key_staff_pose(rig, frame, pose)
    reset_character_pose(rig)


SWORD_GRIPS = {-1: 'sword_grip_right', 1: 'sword_grip_left'}
SWORD_GUARD = (0.42, -0.27, 0.78, 16, -20, 0)


def add_sword_joints(rig):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    for side, name in SWORD_GRIPS.items():
        forearm = bones[f'forearm{side}']
        grip = bones.get(name) or bones.new(name)
        grip.parent = forearm
        grip.head = forearm.tail
        grip.tail = grip.head + Vector((0, 0, 0.12))
        grip.roll = 0
    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.context.view_layer.update()
    add_weapon_holsters(rig)


def set_sword_pose(rig, side, pose, frame):
    width, depth, height, yaw, pitch, _ = pose
    target = Vector((side * width, depth, height))
    rotation = Matrix.Rotation(math.radians(side * yaw), 3, 'Z') @ Matrix.Rotation(
        math.radians(pitch), 3, 'X'
    )
    key_wrist_pose(rig, side, target, rotation, frame)


def key_wrist_pose(rig, side, target, rotation, frame, shoulder_offset=None, elbow_hint=None):
    if shoulder_offset is None:
        shoulder_offset = Vector((side * 0.015, -0.025, 0))
    arm, forearm, lower_pose = bend_arm(rig, side, target, shoulder_offset, elbow_hint)
    key_arm(arm, forearm, frame)
    key_wrist_rotation(rig, side, forearm, lower_pose, rotation, frame)


def key_wrist_rotation(rig, side, forearm, lower_pose, rotation, frame):
    grip = rig.pose.bones[SWORD_GRIPS[side]]
    rest = grip.bone.matrix_local.to_3x3()
    lower_rotation = lower_pose.to_3x3().normalized()
    inherited = lower_rotation @ forearm.bone.matrix_local.to_3x3().inverted() @ rest
    grip.rotation_mode = 'XYZ'
    grip.rotation_euler = (inherited.inverted() @ rotation @ rest).to_euler('XYZ')
    grip.scale = (1 / lower_pose.to_scale().x,) * 3
    for channel in ['rotation_euler', 'scale']:
        grip.keyframe_insert(channel, frame=frame, group=grip.name)


def add_sword_locomotion(rig, bases):
    rig.animation_data_create()
    rig.animation_data.action = None
    for base in bases:
        for frame in copy_locomotion_for_arms(rig, 'Sword', base):
            for side in SWORD_GRIPS:
                set_sword_pose(rig, side, SWORD_GUARD, frame)
    reset_character_pose(rig)


def add_sword_animations(rig):
    add_sword_joints(rig)
    add_sword_locomotion(rig, ['Idle', 'Walk', 'Run', 'Jump', *DIRECTIONAL_WALKS])
    poses = [
        (0, SWORD_GUARD),
        (2, (0.54, 0.015, 1.10, 85, -30, 12)),
        (5, (0.33, -0.52, 0.87, 9, -5, -10)),
        (7, (0.14, -0.42, 0.78, -58, 18, -16)),
        (12, SWORD_GUARD),
    ]
    for side, name in [(-1, 'SwordMainSlash'), (1, 'SwordOffSlash')]:
        new_action(rig, name)
        for frame in range(13):
            (start, before), (end, after) = next(
                (a, b) for a, b in pairwise(poses) if a[0] <= frame <= b[0]
            )
            blend = (frame - start) / (end - start)
            blend = blend * blend * (3 - 2 * blend)
            pose = tuple(a + (b - a) * blend for a, b in zip(before, after))
            twist = Matrix.Rotation(math.radians(side * pose[-1]), 3, 'Z')
            key_pose(rig.pose.bones['spine'], Vector((0, 0, 0)), twist, frame)
            set_sword_pose(rig, side, pose, frame)
            set_sword_pose(rig, -side, SWORD_GUARD, frame)
        reset_character_pose(rig)


def add_spear_animations(rig):
    add_spear_joints(rig)
    add_spear_locomotion(rig, ['Idle', 'Walk', 'Run', 'Jump', *DIRECTIONAL_WALKS])
    new_action(rig, 'SpearThrust')

    def key_pitch(name, offset, pitch, frame):
        key_pose(rig.pose.bones[name], offset, Matrix.Rotation(pitch, 3, 'X'), frame)

    # Chamber the spear with a step, drive it forward at contact, then reset.
    # Columns after frame: grip advance/lift/yaw, chest drive/dip/lean,
    # lead leg pitch/step lift, rear leg pitch. Angles are in degrees.
    carry = (0, 0, math.degrees(SPEAR_CARRY_ANGLE), 0, 0, 0, 0, 0, 0)
    contact = (0.09, 0.155, 0, 0.01, 0.04, 11, -28, 0, 16)
    poses = [
        (0, *carry),
        (2, -0.15, 0.015, -17, -0.045, 0.045, -4, -12, 0.075, 9),
        (3, -0.22, 0.02, -10, -0.065, 0.07, -7, -21, 0.055, 16),
        (6, *contact),
        (7, *contact),
        (11, -0.04, 0.055, -12, -0.015, 0.025, 3, -25, 0, 14),
        (13, -0.035, 0.012, -18, -0.01, 0.01, 0, -12, 0.065, 7),
        (16, *carry),
    ]
    for frame in range(17):
        start, end = next(
            (start, end) for start, end in pairwise(poses) if start[0] <= frame <= end[0]
        )
        blend = (frame - start[0]) / (end[0] - start[0])
        blend = blend * blend * (3 - 2 * blend)
        advance, lift, yaw, drive, dip, lean, lead, step_lift, rear = (
            a + (b - a) * blend for a, b in zip(start[1:], end[1:])
        )
        lean = math.radians(lean)
        key_pitch('spine', Vector((0, -drive, -dip)), lean, frame)
        set_spear_grip(rig, frame, advance, lift, math.radians(yaw), lean)
        for name, angle, foot_lift in [('leg1', lead, step_lift), ('leg-1', rear, 0)]:
            pitch = math.radians(angle)
            # Offset each leg by the change in its shoe's lowest point.
            shoe_center = Matrix.Rotation(pitch, 3, 'X') @ Vector((0, -0.09, -0.60))
            shoe_extent = math.hypot(0.22 * math.sin(pitch), 0.10 * math.cos(pitch))
            height = shoe_extent - shoe_center.z - 0.70 + foot_lift
            key_pitch(name, Vector((0, 0, height)), pitch, frame)

    reset_character_pose(rig)


MUSKET_READY = (-0.32, -0.43, 0.91, 14, 14)
MUSKET_AIM = (*musket.GRIP_REST, 0, 0)
MUSKET_RELOAD = (-0.30, -0.43, 0.99, 12, 18)
MUSKET_POUCH = (0.58, 0.28, -0.15)
MUSKET_PRESS = (0.032, -0.094, 0.202)


def add_musket_grip(rig):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    grip = bones.get(musket.GRIP_BONE) or bones.new(musket.GRIP_BONE)
    grip.parent = bones['spine']
    grip.head = musket.GRIP_REST
    grip.tail = grip.head + Vector((0, 0, 0.15))
    grip.roll = 0
    grip.use_deform = False

    # Center the shorter weapon across the back, clear of the mantle and horns.
    holster = bones.get('musket_holster') or bones.new('musket_holster')
    holster.parent = bones['spine']
    holster.head = (0, 0, 0)
    holster.tail = (0, 0, 0.15)
    holster.roll = 0
    holster.use_deform = False
    direction = Vector((0.62, 0, 0.78)).normalized()
    rotation = Vector((0, -1, 0)).rotation_difference(direction).to_matrix().to_4x4()
    back = Vector((0, 0.32, 1.15))
    holster_frame = rotation @ grip.matrix
    holster_frame.translation = back - 0.36 * direction
    holster.matrix = holster_frame
    bpy.ops.object.mode_set(mode='OBJECT')


def key_musket_pose(rig, pose, support, frame):
    x, y, z, pitch, yaw = pose
    rear = Vector((x, y, z))
    rotation = Matrix.Rotation(math.radians(yaw), 3, 'Z') @ Matrix.Rotation(
        math.radians(pitch), 3, 'X'
    )
    grip = rig.pose.bones[musket.GRIP_BONE]
    key_pose(grip, rear - Vector(musket.GRIP_REST), rotation, frame)
    # The shoulders reach forward under the mantle; the support arm crosses the chest.
    for side, target, shoulder in [
        (-1, rear, (-0.03, -0.03, 0)),
        (1, rear + rotation @ support, (-0.16, -0.24, -0.02)),
    ]:
        arm, forearm, _ = bend_arm(rig, side, target, Vector(shoulder))
        key_arm(arm, forearm, frame)


def musket_action(rig, name, keyframes):
    new_action(rig, name)
    for (first, pose_from, support_from), (last, pose_to, support_to) in pairwise(keyframes):
        for frame in range(first, last):
            blend = (frame - first) / (last - first)
            blend = blend * blend * (3 - 2 * blend)
            pose = tuple(a + (b - a) * blend for a, b in zip(pose_from, pose_to))
            support = Vector(support_from).lerp(Vector(support_to), blend)
            key_musket_pose(rig, pose, support, frame)
    frame, pose, support = keyframes[-1]
    key_musket_pose(rig, pose, Vector(support), frame)
    reset_character_pose(rig)


def add_musket_animations(rig):
    add_musket_grip(rig)
    hand = musket.SUPPORT
    musket_action(
        rig,
        'MusketIdle',
        [
            (0, MUSKET_READY, hand),
            (24, (-0.32, -0.43, 0.928, 13, 14), hand),
            (48, MUSKET_READY, hand),
        ],
    )
    musket_action(
        rig,
        'MusketAim',
        [
            (0, MUSKET_AIM, hand),
            (12, (-0.34, -0.38, 1.198, 0, 0), hand),
            (24, MUSKET_AIM, hand),
        ],
    )
    # The muzzle is level when the shot leaves at frame 1, before the recoil peaks.
    musket_action(
        rig,
        'MusketFire',
        [
            (0, MUSKET_AIM, hand),
            (1, MUSKET_AIM, hand),
            (3, (-0.34, -0.321, 1.214, -9, -2), hand),
            (6, (-0.34, -0.366, 1.199, -4, -1), hand),
            (9, (-0.34, -0.387, 1.183, 1, 0), hand),
            (12, MUSKET_AIM, hand),
        ],
    )
    # The right hand anchors the weapon through the left-hand fetch, seat, and return.
    musket_action(
        rig,
        'MusketReload',
        [
            (0, MUSKET_READY, hand),
            (8, MUSKET_RELOAD, hand),
            (15, MUSKET_RELOAD, (0.37, 0.08, 0.06)),
            (20, MUSKET_RELOAD, MUSKET_POUCH),
            (24, MUSKET_RELOAD, MUSKET_POUCH),
            (32, MUSKET_RELOAD, (0.23, -0.055, 0.32)),
            (39, MUSKET_RELOAD, musket.BREECH),
            (44, MUSKET_RELOAD, MUSKET_PRESS),
            (48, MUSKET_RELOAD, (0.09, -0.21, 0.14)),
            (54, MUSKET_READY, hand),
            (60, MUSKET_READY, hand),
        ],
    )


def interpolate_track(keyframes):
    for (first, before), (last, after) in pairwise(keyframes):
        for frame in range(first, last):
            blend = (frame - first) / (last - first)
            blend = blend * blend * (3 - 2 * blend)
            yield frame, tuple(a + (b - a) * blend for a, b in zip(before, after))
    yield keyframes[-1]


def pistol_action(rig, name, keyframes, sides, support=None):
    new_action(rig, name)

    if support is None or support == 'brace':
        for frame, pose in interpolate_track(keyframes):
            for side in sides:
                target, rotation = scatter_pistol.wrist_pose(side, pose)
                key_wrist_pose(rig, side, target, rotation, frame)
                if support == 'brace':
                    support_target, support_rotation, shoulder_offset = scatter_pistol.support_pose(
                        side, target, rotation
                    )
                    key_wrist_pose(
                        rig, -side, support_target, support_rotation, frame, shoulder_offset
                    )
    else:
        for (frame, pose), (support_frame, support_pose) in zip(
            interpolate_track(keyframes), interpolate_track(support)
        ):
            assert frame == support_frame
            for side in sides:
                target, rotation = scatter_pistol.wrist_pose(side, pose)
                key_wrist_pose(rig, side, target, rotation, frame)
                support_target, support_rotation = scatter_pistol.wrist_pose(-side, support_pose)
                key_wrist_pose(rig, -side, support_target, support_rotation, frame)
    reset_character_pose(rig)


def add_pistol_animations(rig):
    scatter_pistol.add_holsters(rig)
    pistol_action(rig, 'PistolIdle', scatter_pistol.IDLE, (-1, 1))
    for side, hand in [(-1, 'Main'), (1, 'Off')]:
        for action, keyframes, support in scatter_pistol.ACTIONS:
            pistol_action(rig, f'Pistol{hand}{action}', keyframes, (side,), support)


def add_shield_animations(rig):
    carapace_shield.add_holster(rig, SWORD_GRIPS[1])
    for name, keyframes in carapace_shield.ACTIONS:
        new_action(rig, name)
        for (first, before), (last, after) in pairwise(keyframes):
            for frame in range(first, last):
                blend = (frame - first) / (last - first)
                blend = blend * blend * (3 - 2 * blend)
                pose = tuple(a + (b - a) * blend for a, b in zip(before, after))
                key_shield_pose(rig, frame, pose)
        key_shield_pose(rig, *keyframes[-1])
        reset_character_pose(rig)


def key_shield_pose(rig, frame, pose):
    *position, cant = pose
    wrist = Vector(position)
    arm, forearm, lower_pose = bend_arm(rig, 1, wrist, Vector((0.015, -0.025, 0)))
    key_arm(arm, forearm, frame)
    # The shield's X axis goes through the wrist and forearm strap.
    across = (lower_pose.translation - wrist).normalized()
    out = Vector((0, -1, 0))
    out = (out - out.dot(across) * across).normalized()
    out = Quaternion(across, math.radians(cant)) @ out
    rotation = Matrix((across, -out, across.cross(-out))).transposed()
    key_wrist_rotation(rig, 1, forearm, lower_pose, rotation, frame)


def add_power_animations(rig):
    rig.animation_data_create()
    new_action(rig, powers.CAST_CLIP)
    for frame in range(powers.CAST_FRAMES + 1):
        for side, track in [(-1, powers.RIGHT_POSE), (1, powers.LEFT_POSE)]:
            target, rotation = powers.hand_pose(side, powers.sample_track(track, frame))
            key_wrist_pose(rig, side, target, rotation, frame)
    reset_character_pose(rig)


def add_fist_locomotion(rig, bases):
    fists.add_locomotion(rig, bases, copy_locomotion_for_arms, key_wrist_pose, reset_character_pose)


def add_fist_animations(rig):
    add_fist_locomotion(rig, [*fists.LOCOMOTION_BASES, *DIRECTIONAL_WALKS])
    fists.add_punches(rig, key_wrist_pose, new_action, reset_character_pose)


def add_pet_vellik_animation(rig):
    pet_vellik.add_animation(
        rig,
        new_action,
        key_pose,
        bend_arm,
        key_arm,
        key_wrist_rotation,
        reset_character_pose,
    )


TENT_SOLID = 'Starting tent solid '


def starting_tent():
    """Build the west-facing shelter on the ice east of the courtyard."""
    ceramic = bpy.data.materials['Ceramic shell']
    basalt = bpy.data.materials['Basalt']
    amber = bpy.data.materials['Amber habitation']
    lining = material('Shelter ceramic lining', (0.19, 0.225, 0.24), metal=0.2, roughness=0.53)
    frame = material('Shelter graphite frame', (0.065, 0.092, 0.108), metal=0.5)
    floor = material('Shelter rubber decking', (0.12, 0.14, 0.15))
    stripe = material('Shelter aisle edging', (0.32, 0.23, 0.105))
    mattress = material('Shelter mattress', (0.17, 0.21, 0.23))
    blanket = material('Shelter rust wool', (0.40, 0.135, 0.065), roughness=0.9)
    pillow = material('Shelter wool pillow', (0.38, 0.37, 0.30), roughness=0.9)
    crate = material('Shelter enamel green', (0.13, 0.23, 0.205), metal=0.25)

    # Local X follows the aisle. The floor surface is Z = 0 in this frame.
    origin = Vector((10, 3, -0.825))
    base_radius = 3.6
    shoulder_radius = 2.98
    shoulder_height = 3.28
    crown_radius = 1.52
    crown_height = 4.55
    wall_thickness = 0.16
    corner = math.sqrt(2) - 1

    def block(name, location, dimensions, mat):
        return box('Starting tent ' + name, origin + Vector(location), dimensions, mat)

    def mesh(name, vertices, faces, mat):
        data = bpy.data.meshes.new(name)
        data.from_pydata(vertices, [], faces)
        data.update()
        obj = bpy.data.objects.new(name, data)
        bpy.context.collection.objects.link(obj)
        obj.location = origin
        obj.data.materials.append(mat)
        return obj

    def shell_panel(name, outside, inside, outer, inner=None):
        count = len(outside)
        faces = [tuple(range(count)), tuple(reversed(range(count, count * 2)))]
        for index in range(count):
            following = (index + 1) % count
            faces.append((index, index + count, following + count, following))
        obj = mesh(TENT_SOLID + name, outside + inside, faces, outer)
        if inner is not None:
            obj.data.materials.append(inner)
            obj.data.polygons[1].material_index = 1

    def octagon(radius, z):
        bevel = radius * corner
        return [
            Vector((x, y, z))
            for x, y in [
                (-radius, -bevel),
                (-bevel, -radius),
                (bevel, -radius),
                (radius, -bevel),
                (radius, bevel),
                (bevel, radius),
                (-bevel, radius),
                (-radius, bevel),
            ]
        ]

    def radius_at(height):
        return base_radius + (shoulder_radius - base_radius) * height / shoulder_height

    def facet(edge, low, high, inset=0):
        bottom = octagon(radius_at(low) - inset, low)
        top = octagon(radius_at(high) - inset, high)
        following = (edge + 1) % len(bottom)
        return [bottom[edge], bottom[following], top[following], top[edge]]

    def beam(name, start, end, width, mat):
        direction = end - start
        obj = block(name, (start + end) / 2, (width, width, direction.length + 0.035), mat)
        obj.rotation_mode = 'QUATERNION'
        obj.rotation_quaternion = direction.to_track_quat('Z', 'Y')

    shell_panel('deck', octagon(base_radius, 0), octagon(base_radius, -0.18), floor)
    mesh(
        TENT_SOLID + 'threshold ramp',
        [
            (-4.23, -0.78, -0.22),
            (-3.58, -0.78, -0.22),
            (-3.58, 0.78, -0.22),
            (-4.23, 0.78, -0.22),
            (-4.23, -0.78, -0.15),
            (-3.58, -0.78, 0),
            (-3.58, 0.78, 0),
            (-4.23, 0.78, -0.15),
        ],
        [(3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)],
        frame,
    )
    for edge in range(7):
        name = 'rear wall' if edge == 3 else 'sidewall'
        shell_panel(
            name,
            facet(edge, 0, shoulder_height),
            facet(edge, 0, shoulder_height, wall_thickness),
            ceramic,
            lining,
        )

    # The western facet is split around a walk-through hatch with clipped corners.
    jamb = 0.86
    opening_top = 2.46
    opening_shoulder = 1.92
    opening_corner = 0.61

    def hatch_point(y, height, inset=0):
        return Vector((-radius_at(height) + inset, y, height))

    for side in (-1, 1):
        outline = [
            (jamb, 0),
            (base_radius * corner, 0),
            (shoulder_radius * corner, shoulder_height),
            (opening_corner, shoulder_height),
            (opening_corner, opening_top),
            (jamb, opening_shoulder),
        ]
        if side > 0:
            outline.reverse()
        shell_panel(
            'hatch jamb',
            [hatch_point(side * y, z) for y, z in outline],
            [hatch_point(side * y, z, wall_thickness) for y, z in outline],
            ceramic,
            lining,
        )
        block('aisle stripe', (-0.05, side * 0.65, 0.007), (6.94, 0.042, 0.012), stripe)

    lintel = [
        (opening_corner, opening_top),
        (-opening_corner, opening_top),
        (-opening_corner, shoulder_height),
        (opening_corner, shoulder_height),
    ]
    shell_panel(
        'hatch lintel',
        [hatch_point(y, z) for y, z in lintel],
        [hatch_point(y, z, wall_thickness) for y, z in lintel],
        ceramic,
        lining,
    )
    surround = [
        (-0.94, 0.02),
        (-0.94, 1.94),
        (-0.66, 2.53),
        (0.66, 2.53),
        (0.94, 1.94),
        (0.94, 0.02),
    ]
    for inset in (-0.065, wall_thickness + 0.065):
        for (y0, z0), (y1, z1) in pairwise(surround):
            start, end = hatch_point(y0, z0, inset), hatch_point(y1, z1, inset)
            beam('hatch frame', start, end, 0.17, basalt)
            if z0 > 0.02 and z1 > 0.02:
                lip = Vector((math.copysign(0.091, inset), 0, 0))
                beam(
                    'hatch amber inlay',
                    start.lerp(end, 0.12) + lip,
                    start.lerp(end, 0.88) + lip,
                    0.047,
                    amber,
                )

    # A basalt collar and faceted cap echo the other shelters around the beacon.
    roof_base = octagon(shoulder_radius + 0.23, shoulder_height - 0.08)
    roof_top = octagon(crown_radius, crown_height)
    roof_inside = octagon(shoulder_radius - wall_thickness, shoulder_height - 0.12)
    roof_top_inside = octagon(crown_radius, crown_height - 0.17)
    for edge in range(8):
        following = (edge + 1) % 8
        shell_panel(
            'roof facet',
            [roof_base[edge], roof_base[following], roof_top[following], roof_top[edge]],
            [
                roof_inside[edge],
                roof_inside[following],
                roof_top_inside[following],
                roof_top_inside[edge],
            ],
            basalt,
            lining,
        )
        beam('roof collar', roof_base[edge], roof_base[following], 0.18, frame)
    shell_panel('roof crown', roof_top, roof_top_inside, basalt, lining)

    # Carry the same pair of pale bands from the departure view across the roof.
    # Each row runs from the hatch side of a band to the edge of its facet.
    porcelain = material('Shelter pale ceramic', (0.68, 0.78, 0.74), emission=0.09, roughness=0.48)

    def band(name, rows, reverse):
        vertices = [point for row in rows for point in row]
        faces = [(i, i + 1, i + 3, i + 2) for i in range(0, len(vertices) - 2, 2)]
        if reverse:
            faces = [face[::-1] for face in faces]
        mesh('Starting tent ' + name, vertices, faces, porcelain)

    for side in (-1, 1):
        for inset in (-0.012, wall_thickness + 0.012):
            rows = []
            for height, inner in [
                (0, 1.02),
                (opening_shoulder, 1.02),
                (opening_top, 0.76),
                (shoulder_height, 0.76),
            ]:
                outer = (radius_at(height) - max(inset, 0)) * corner
                rows.append([hatch_point(side * y, height, inset) for y in (inner, outer)])
            band('hatch band', rows, (side > 0) == (inset < 0))

        rows = []
        for ring, index, inner in [
            (roof_base, 0, 0.76),
            (roof_top, 0, 0.15),
            (roof_top, 3, 0.15),
            (roof_base, 3, 0.76),
        ]:
            x, y, z = ring[index]
            rows.append([(x, side * width, z + 0.014) for width in (inner, abs(y))])
        band('roof band', rows, side > 0)

    inner_base = octagon(base_radius - wall_thickness - 0.035, 0.1)
    inner_shoulder = octagon(shoulder_radius - wall_thickness - 0.035, shoulder_height - 0.08)
    for edge in range(8):
        beam('interior rib', inner_base[edge], inner_shoulder[edge], 0.11, frame)
        beam('vault rib', inner_shoulder[edge], roof_top_inside[edge], 0.085, frame)

    # Amber viewports sit on the two angled facets beside the entrance.
    for edge, center in ((0, 0.32), (6, 0.68)):
        for inset, mat, width, low, high in [
            (-0.025, basalt, 0.22, 1.92, 2.34),
            (-0.043, amber, 0.16, 2.0, 2.26),
            (wall_thickness + 0.025, basalt, 0.22, 1.92, 2.34),
            (wall_thickness + 0.043, amber, 0.16, 2.0, 2.26),
        ]:
            a, b, c, d = facet(edge, low, high, inset)
            vertices = [
                a.lerp(b, center - width),
                a.lerp(b, center + width),
                d.lerp(c, center + width),
                d.lerp(c, center - width),
            ]
            face = (3, 2, 1, 0) if inset > 0 else (0, 1, 2, 3)
            mesh('Starting tent viewport', vertices, [face], mat)

    # The large furnishings have matching collision bodies. Small details sit on top.
    block('solid cot base', (-0.55, 1.72, 0.19), (2.5, 1.19, 0.38), frame)
    block('solid mattress', (-0.55, 1.72, 0.435), (2.38, 1.11, 0.18), mattress)
    block('folded blanket', (-0.16, 1.72, 0.548), (1.36, 1.12, 0.05), blanket)
    block('blanket fold', (-0.72, 1.72, 0.582), (0.22, 1.13, 0.036), blanket)
    for offset in (-0.025, 0.025):
        block('blanket seam', (0.41 + offset, 1.72, 0.577), (0.012, 1.1, 0.012), pillow)
    ico('Starting tent pillow', origin + Vector((-1.43, 1.73, 0.57)), (0.29, 0.45, 0.12), pillow, 2)
    for x in (-1.55, 0.45):
        block('cot frame trim', (x, 1.12, 0.28), (0.09, 0.05, 0.23), stripe)

    lamp_x, lamp_y = -2.16, 1.75
    for x, y, width, depth, height in [
        (lamp_x, lamp_y, 0.75, 0.66, 0.58),
        (-1.85, -1.69, 1.2, 0.81, 0.67),
        (-0.57, -2.02, 0.9, 0.73, 0.45),
    ]:
        block('solid supply crate', (x, y, height / 2), (width, depth, height), crate)
        block('crate lid', (x, y, height - 0.046), (width + 0.05, depth + 0.05, 0.09), frame)
        # Keep the latch embedded in the chest with its face proud of the lid overhang.
        latch_y = y - math.copysign(depth / 2 + 0.015, y)
        for side in (-1, 1):
            block(
                'crate latch',
                (x + side * width * 0.27, latch_y, height - 0.105),
                (0.09, 0.05, 0.12),
                stripe,
            )
    cone(
        'Starting tent heat lamp base',
        origin + Vector((lamp_x, lamp_y, 0.64)),
        0.16,
        0.12,
        basalt,
        0.09,
    )
    ico(
        'Starting tent heat lamp crystal',
        origin + Vector((lamp_x, lamp_y, 0.85)),
        (0.11, 0.11, 0.20),
        amber,
    )
    for angle in (0, math.tau / 3, 2 * math.tau / 3):
        x, y = math.cos(angle), math.sin(angle)
        beam(
            'heat lamp guard',
            Vector((lamp_x + x * 0.14, lamp_y + y * 0.14, 0.66)),
            Vector((lamp_x + x * 0.18, lamp_y + y * 0.18, 0.96)),
            0.039,
            frame,
        )


def power_core_cavern(ice, stone, solid, offset=beacon_trail.CAVERN_OFFSET_BLENDER):
    """Build the blue-crystal cavern around the campaign core plinth.

    The cavern is authored around Blender (0, 122, 0.75) and shifted by ``offset``
    onto the northeast summit plateau (plinth at Bevy (146, 16.5, -229)).
    The mouth opens south, the side walls bow asymmetrically into exterior rock
    masses, and talus aprons break the floor-to-wall junction. Solids keep the
    ``Cavern ``, ``Core plinth`` and ``Cave crystal`` prefixes that
    ``collision_from_world`` and ``grounding`` key on. The central route, the
    ground in front of the plinth, and the cavern worm's perch stay clear of
    crystal clusters and aprons.
    """
    dx, dy, dz = offset
    frost = bpy.data.materials.get('Cavern frost') or material(
        'Cavern frost', (0.135, 0.225, 0.315), metal=0.18, roughness=0.78
    )
    crystal = bpy.data.materials.get('Cavern crystal') or material(
        'Cavern crystal', (0.02, 0.17, 0.44), 0.6, metal=0.05
    )
    pale = bpy.data.materials.get('Cavern crystal pale') or material(
        'Cavern crystal pale', (0.06, 0.28, 0.52), 0.35
    )
    rng = random.Random(566)

    def shift(pos):
        return (pos[0] + dx, pos[1] + dy, pos[2] + dz)

    def slab(name, pos, scale, mat, rotation=(0, 0, 0)):
        obj = box(name, shift(pos), scale, mat)
        obj.rotation_euler = rotation
        return solid(obj)

    def facet(name, pos, scale, mat, yaw=0):
        obj = ico(name, shift(pos), scale, mat, 1)
        obj.rotation_euler.z = yaw
        return solid(obj)

    # Stepped side walls pushed outward into an asymmetric bowed plan: four
    # leaning segments a side, each overlapping the next along y, tops buried
    # into the widened ceiling slabs, feet below the shelf. Inner faces sit
    # 6.0-6.9 m from the centreline, varying along the cavern and differing
    # by side, so no two stretches of wall line up as a built corridor.
    # (name, centre, size, material, yaw, lean of the top toward the route)
    walls = [
        ('Cavern wall east mouth', (8.0, 106.5, 3.4), (3.8, 7.5, 9.8), ice, 0.14, -0.08),
        ('Cavern wall east mid', (8.6, 112.5, 3.0), (4.4, 6.8, 9.2), frost, -0.06, -0.13),
        ('Cavern wall east deep', (9.2, 118.5, 3.5), (4.6, 7.2, 10.2), ice, 0.05, -0.07),
        ('Cavern wall east back', (8.8, 124.8, 3.2), (5.0, 6.8, 9.6), frost, -0.10, -0.15),
        ('Cavern wall west mouth', (-8.6, 106.0, 3.1), (4.2, 7.0, 9.4), ice, -0.16, 0.10),
        ('Cavern wall west mid', (-9.0, 112.0, 3.6), (4.8, 6.8, 10.4), frost, 0.07, 0.05),
        ('Cavern wall west deep', (-8.2, 118.8, 3.0), (4.4, 7.2, 9.2), ice, -0.04, 0.14),
        ('Cavern wall west back', (-9.4, 124.8, 3.4), (5.2, 6.8, 10.0), frost, 0.11, 0.07),
    ]
    for name, pos, scale, mat, yaw, lean in walls:
        slab(name, pos, scale, mat, (0, lean, yaw))
    # Talus aprons half-buried along the wall feet at the segment joints:
    # sloped rock spilling from the walls onto the floor, breaking the hard
    # floor-to-wall corner. Kept between crystal clusters and off the route.
    for name, pos, scale, mat, yaw in [
        ('Cavern apron', (-6.1, 108.5, 1.15), (2.0, 2.5, 1.7), stone, 0.35),
        ('Cavern apron', (-6.4, 115.0, 1.0), (1.8, 2.4, 1.5), ice, -0.25),
        ('Cavern apron', (-6.0, 121.8, 1.25), (2.1, 2.6, 1.9), frost, 0.5),
        ('Cavern apron', (6.3, 110.0, 1.1), (2.0, 2.5, 1.7), ice, -0.3),
        ('Cavern apron', (6.8, 116.2, 1.2), (1.9, 2.5, 1.8), frost, 0.22),
        ('Cavern apron', (6.6, 122.6, 1.05), (2.2, 2.7, 1.6), stone, -0.45),
    ]:
        facet(name, pos, scale, mat, yaw)
    # Exterior rock masses extending the walls outward into the escarpment
    # field, plus enlarged mouth shoulders and approach rocks flanking the
    # trail, so the cavern grows out of the landscape instead of sitting on it.
    for name, pos, scale, mat, yaw in [
        ('Cavern outer rock', (-11.5, 108, 2.6), (4.2, 5.0, 4.6), ice, 0.3),
        ('Cavern outer rock', (-12.5, 120, 3.0), (4.6, 5.5, 5.2), stone, -0.2),
        ('Cavern outer rock', (11.8, 110, 2.8), (4.4, 5.2, 4.8), stone, -0.35),
        ('Cavern outer rock', (12.6, 122, 3.2), (4.8, 5.6, 5.4), ice, 0.25),
    ]:
        facet(name, pos, scale, mat, yaw)
    facet('Cavern shoulder west', (-8.4, 102.2, 2.35), (3.5, 3.6, 4.3), ice, -0.3)
    facet('Cavern shoulder east', (8.4, 102.5, 2.45), (3.7, 3.8, 4.5), stone, 0.35)
    facet('Cavern approach rock west', (-10.2, 97.8, 1.9), (3.3, 3.7, 3.7), ice, 0.5)
    facet('Cavern approach rock east', (10.4, 98.6, 2.1), (3.5, 3.9, 3.9), stone, -0.4)
    # Broken entrance brow: two stepped slabs drooping over the mouth,
    # with short teeth hanging off-centre so the route stays open.
    slab('Cavern brow west', (-4.0, 104.0, 6.2), (9.6, 3.4, 1.7), stone, (-0.12, 0.08, 0.10))
    slab('Cavern brow east', (4.2, 104.4, 6.5), (9.2, 3.8, 1.5), ice, (-0.07, -0.06, -0.13))
    facet('Cavern brow tooth', (-1.7, 104.8, 5.3), (0.95, 1.15, 1.2), frost, 0.3)
    facet('Cavern brow tooth', (2.6, 105.2, 5.6), (0.7, 0.9, 0.9), ice, -0.2)
    # Back wall: three stepped slabs, the centre one recessed behind the plinth.
    slab('Cavern back west', (-6.4, 129.2, 3.2), (8.4, 3.2, 9.8), ice, (0.07, 0, 0.06))
    slab('Cavern back centre', (0, 129.9, 3.4), (7.2, 3.2, 10.2), ice, (0.04, 0, -0.05))
    slab('Cavern back east', (6.4, 129.2, 3.15), (8.6, 3.4, 9.6), frost, (0.09, 0, -0.08))
    facet('Cavern corner west', (-7.2, 127.3, 2.7), (1.8, 1.8, 3.6), stone, 0.4)
    facet('Cavern corner east', (7.2, 127.3, 2.7), (1.8, 1.8, 3.6), ice, -0.4)
    # Ceiling of three overlapping slabs at varied pitch and height,
    # widened to cap the pushed-out walls and offset asymmetrically,
    # so no single flat lid reads from below or from the trail.
    slab('Cavern ceiling mouth', (-0.4, 108.5, 7.6), (22, 10.5, 1.9), ice, (0.06, 0.05, 0.05))
    slab('Cavern ceiling mid', (0.6, 117.5, 7.85), (21.5, 11.5, 1.7), frost, (-0.05, -0.05, -0.04))
    slab('Cavern ceiling back', (-0.8, 125.8, 7.7), (22.5, 11, 2.0), ice, (0.07, 0.03, 0.06))
    # Ice teeth hanging from the ceiling near the walls, clear of the route.
    for pos, top, depth, mat in [
        ((-5.8, 112, 5.9), 0.5, 1.9, ice),
        ((5.9, 118, 6.1), 0.45, 1.7, frost),
        ((-5.4, 124, 6.0), 0.55, 2.1, ice),
        ((6.1, 124.5, 6.2), 0.4, 1.6, stone),
    ]:
        tooth = cone('Cavern ceiling tooth', shift(pos), 0.05, depth, mat, top)
        tooth.rotation_euler = (rng.uniform(-0.08, 0.08), rng.uniform(-0.08, 0.08), 0)
        solid(tooth)
    # Rubble beside the route for scale, kept off the worm perch and plinth front.
    facet('Cavern rubble', (-3.5, 109.5, 0.85), (0.7, 0.9, 0.5), stone, 0.3)
    facet('Cavern rubble', (-3.5, 116.5, 0.9), (0.8, 1.0, 0.55), ice, -0.2)
    facet('Cavern rubble', (3.5, 121.0, 0.85), (0.7, 0.9, 0.5), stone, 0.15)
    # The plinth keeps its authored cone, stepped on a wider grounded foot.
    solid(cone('Core plinth step', shift((0, 122, 0.5)), 1.55, 0.5, stone, 1.3))
    solid(cone('Core plinth', shift((0, 122, 0.95)), 1.2, 1.6, stone, 0.9))

    def cluster(cx, cy, hero_height):
        # A dark rock mound roots the cluster; shards are grounded to the
        # shelf individually, so their feet disappear into the mound.
        facet(
            'Cavern cluster base', (cx, cy, 0.75), (1.05, 0.95, 0.42), stone, rng.uniform(-0.4, 0.4)
        )
        side = 1 if cx >= 0 else -1
        for index in range(rng.randint(4, 6)):
            if index == 0:
                x, y, height = cx, cy, hero_height
                lean_x, lean_y = rng.uniform(-0.16, 0.16), side * rng.uniform(0.04, 0.20)
            else:
                height = hero_height * rng.uniform(0.32, 0.72)
                x, y = cx + rng.uniform(-0.85, 0.85), cy + rng.uniform(-0.85, 0.85)
                lean_x, lean_y = (rng.uniform(-0.38, 0.38) for _ in range(2))
                if abs(cx) >= 3.9:
                    x = side * max(abs(x), 3.05)
                else:
                    x = side * min(max(abs(x), 1.05), 2.75)
                y = min(max(y, 102.9), 127.45)
            radius = height * rng.uniform(0.15, 0.21)
            top = radius * (0.12 if index == 0 or rng.random() < 0.65 else 0.30)
            mat = crystal if index == 0 or rng.random() < 0.7 else pale
            shard = cone('Cave crystal', shift((x, y, 1.55)), radius, height, mat, top)
            shard.rotation_euler = (lean_x, lean_y, rng.uniform(0, 3.14))
            solid(shard)

    # Mouth shoulders, mid-wall groups, deep groups framing the plinth,
    # and low backdrop groups behind it against the back wall.
    for cx, cy, hero in [
        (-5.4, 105.2, 1.9),
        (5.4, 105.6, 2.2),
        (-6.2, 111.5, 2.6),
        (6.2, 113.0, 2.4),
        (-5.7, 118.5, 2.9),
        (6.4, 119.5, 2.7),
        (-6.1, 124.8, 2.3),
        (6.2, 125.2, 2.5),
        (-5.2, 127.2, 2.8),
        (5.2, 127.4, 3.0),
        (-1.9, 127.6, 1.5),
        (2.0, 127.7, 1.7),
    ]:
        cluster(cx, cy, hero)


def world():
    reset()
    ice = material('Blue graphite ice', (0.075, 0.13, 0.19), metal=0.25, roughness=0.4)
    stone = material('Basalt', (0.035, 0.05, 0.075), roughness=0.82)
    wall = material('Ceramic shell', (0.11, 0.13, 0.16), metal=0.35, roughness=0.48)
    _warm = material('Amber habitation', (0.95, 0.34, 0.065), 5)
    teal = material('Trail phosphor', (0.08, 0.65, 0.7), 4)
    path = material('Wind polished ice', (0.13, 0.22, 0.28), metal=0.4, roughness=0.35)
    collision = []

    def solid(o):
        collision.append(o)
        return o

    # A single gently inclined ice sheet, with a safe central route and western nest shelf.
    floor = solid(box('Ice shelf', (-12, 52, -0.95), (120, 160, 1.5), ice))
    floor.rotation_euler.x = 0.015
    # Low ramp provides a grounded traversal test along the trail.
    vertices = []
    faces = []
    for i in range(17):
        y = 39 + i
        h = 0.015 * y - 0.98 + 0.6 * math.sin(math.pi * i / 16) + 0.012
        vertices.extend([(-4.5, y, h), (4.5, y, h), (-4.5, y, h - 0.8), (4.5, y, h - 0.8)])
        if i:
            j = (i - 1) * 4
            faces.extend(
                [
                    (j, j + 1, j + 5, j + 4),
                    (j + 2, j + 6, j + 7, j + 3),
                    (j, j + 4, j + 6, j + 2),
                    (j + 1, j + 3, j + 7, j + 5),
                ]
            )
    faces.extend([(0, 2, 3, 1), (64, 65, 67, 66)])
    mesh = bpy.data.meshes.new('Trail rise')
    mesh.from_pydata(vertices, [], faces)
    ramp = bpy.data.objects.new('Trail rise', mesh)
    bpy.context.collection.objects.link(ramp)
    ramp.data.materials.append(path)
    solid(ramp)
    solid(cone('Beacon foundation', (0, -5, 0.55), 2.5, 1.3, stone, 2))
    solid(cone('Beacon spindle', (0, -5, 4), 0.65, 6, wall, 0.38))
    for h in [3, 4.3, 5.6]:
        bpy.ops.mesh.primitive_torus_add(
            major_radius=1.1,
            minor_radius=0.12,
            major_segments=16,
            minor_segments=6,
            location=(0, -5, h),
        )
        finish('Beacon ring', stone, (1, 1, 1))
    # Landmark ribs along the shelf and northeast mountain climb.
    beacon_trail.build_waystones(stone, teal)
    # Ice cliffs leave a broad route between them.
    for i in range(64):
        y = random.uniform(-20, 122)
        side = random.choice([-1, 1])
        x = side * random.uniform(17, 39)
        o = ico(
            'Ice escarpment',
            (x, y, 1.2),
            (random.uniform(3, 8), random.uniform(4, 10), random.uniform(4, 13)),
            ice,
            1,
        )
        solid(o)
    beacon_trail.reposition_escarpments()
    beacon_trail.build()
    # Blue-crystal cavern at the summit of the northeast mountain trail.
    power_core_cavern(ice, stone, solid)
    ground_outpost()
    starting_tent()
    village.build()
    perimeter.build()
    worm_nest.reposition_escarpments()
    worm_nest.build()
    training_ground.reposition_escarpments()
    training_ground.build()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art/outpost.blend'))


def collision_from_world():
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost.blend'))
    prefixes = (
        'Ice shelf',
        'Trail rise',
        'Beacon foundation',
        'Beacon spindle',
        'Ice escarpment',
        'Cavern ',
        'Cave crystal',
        'Core plinth',
        'Waystone',
        TENT_SOLID,
        perimeter.SOLID_PREFIX,
        village.SOLID,
        worm_nest.SOLID_PREFIX,
        training_ground.SOLID_PREFIX,
        beacon_trail.SOLID_PREFIX,
    )
    for o in list(bpy.data.objects):
        if not o.name.startswith(prefixes) or o.name.startswith('Waystone lamp'):
            bpy.data.objects.remove(o, do_unlink=True)
    save_export('outpost_collision')


def rebuild_village():
    """Replace just the occupied huts in the editable outpost and collider scenes."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost.blend'))
    village.remove_homes()
    village.build()
    # Frost and wear follow what stands on the ice, so lay it again.
    firmament.outpost_ice()
    save_export('outpost')

    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    village.remove_homes()
    with bpy.data.libraries.load(str(ROOT / 'art/outpost.blend')) as (source, target):
        target.objects = [name for name in source.objects if name.startswith(village.SOLID)]
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
    save_export('outpost_collision')


def rebuild_sky():
    """Rebake only the panorama, preserving the authored mesh, moon and terrain."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost.blend'))
    sky = bpy.data.objects['Polar night'].active_material
    node = sky.node_tree.nodes['Image Texture']
    node.image = firmament.packed_image(sky.name, firmament.sky_map())
    save_export('outpost')


def rebuild_ice():
    """Rebake the scoured ice over the authored shelf, Flats floor and overlook."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    for name, finish_ice in [
        ('outpost', firmament.outpost_ice),
        ('listening_flats', firmament.flats_ice),
    ]:
        bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
        finish_ice()
        save_export(name)


def rebuild_perimeter():
    """Replace the perimeter in the authored scenes and preserve the rest of the map."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    outpost = str(ROOT / 'art/outpost.blend')
    bpy.ops.wm.open_mainfile(filepath=outpost)
    perimeter.build()
    # Frost and wear follow what stands on the ice, so lay it again.
    firmament.outpost_ice()
    save_export('outpost')

    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    perimeter.clear()
    with bpy.data.libraries.load(outpost, link=False) as (source, target):
        target.objects = [
            name for name in source.objects if name.startswith(perimeter.SOLID_PREFIX)
        ]
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.update()
    save_export('outpost_collision')


def rebuild_worm_nest():
    """Update the western shelf, nest escarpments, and worm nest props in both outpost scenes."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    outpost = str(ROOT / 'art/outpost.blend')
    bpy.ops.wm.open_mainfile(filepath=outpost)
    worm_nest.reposition_escarpments()
    worm_nest.build()
    facets.worm_nest()
    # Frost and wear follow what stands on the ice, so lay it again.
    firmament.outpost_ice()
    save_export('outpost')

    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    worm_nest.reposition_escarpments()
    worm_nest.clear()
    with bpy.data.libraries.load(outpost, link=False) as (source, target):
        target.objects = [
            name
            for name in source.objects
            if name.startswith(worm_nest.SOLID_PREFIX) and name != worm_nest.OUTER_SHELF
        ]
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
    # Collision keeps a plain slab, without the finished ice's tint cells and textures.
    worm_nest.outer_shelf(bpy.data.materials['Blue graphite ice'])
    bpy.context.view_layer.update()
    save_export('outpost_collision')


def rebuild_beacon_trail():
    """Rebuild the northeast mountain trail, waystones, perimeter breach, and summit cavern."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    outpost = str(ROOT / 'art/outpost.blend')
    bpy.ops.wm.open_mainfile(filepath=outpost)

    # Remove old trail waystones, ferrules, cavern, crystals, plinth, and prior mountain trail.
    replace_prefixes = (
        'Waystone',
        'Trail ferrule',
        'Cavern ',
        'Cave crystal',
        'Core plinth',
        beacon_trail.SOLID_PREFIX,
        beacon_trail.TRIM_PREFIX,
    )
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith(replace_prefixes):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)

    ice = bpy.data.materials['Blue graphite ice']
    stone = bpy.data.materials['Basalt']
    teal = bpy.data.materials['Trail phosphor']

    perimeter.build()
    beacon_trail.reposition_escarpments()
    beacon_trail.build()
    beacon_trail.build_waystones(stone, teal)
    power_core_cavern(ice, stone, lambda obj: obj)
    facets.power_cavern()
    facets.waystones()
    ground_outpost()
    firmament.outpost_ice()
    save_export('outpost')

    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    collision_replace_prefixes = (
        'Waystone',
        'Cavern ',
        'Cave crystal',
        'Core plinth',
        perimeter.SOLID_PREFIX,
        beacon_trail.SOLID_PREFIX,
    )
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith(collision_replace_prefixes):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)
    beacon_trail.reposition_escarpments()
    with bpy.data.libraries.load(outpost, link=False) as (source, target):
        target.objects = [
            name
            for name in source.objects
            if name.startswith(collision_replace_prefixes) and not name.startswith('Waystone lamp')
        ]
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.update()
    save_export('outpost_collision')


def rebuild_training_ground():
    """Update the Barracks training ground escarpments, fissure, and fixtures in both outpost scenes."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    outpost = str(ROOT / 'art/outpost.blend')
    bpy.ops.wm.open_mainfile(filepath=outpost)
    training_ground.reposition_escarpments()
    training_ground.build()
    # Carving replaces the shelf mesh, so lay the ice over the new one.
    firmament.outpost_ice()
    save_export('outpost')

    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    training_ground.reposition_escarpments()
    training_ground.carve_shelf_opening()
    training_ground.clear()
    with bpy.data.libraries.load(outpost, link=False) as (source, target):
        target.objects = [
            name for name in source.objects if name.startswith(training_ground.SOLID_PREFIX)
        ]
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.update()
    save_export('outpost_collision')


def build_listening_flats():
    reset()
    crossing.flats()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art/listening_flats.blend'))
    for obj in list(bpy.context.scene.objects):
        if not obj.name.startswith(('Flats solid ', perimeter.SOLID_PREFIX)):
            bpy.data.objects.remove(obj, do_unlink=True)
    save_export('listening_flats_collision')
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/listening_flats.blend'))
    facets.listening_flats()
    firmament.listening_flats()
    save_export('listening_flats')


def build_crossing():
    build_listening_flats()
    reset()
    perimeter.gate_leaf(
        (
            material('Rim ceramic', (0.096, 0.122, 0.153), metal=0.25, roughness=0.48),
            material('Rim aged alloy', (0.169, 0.237, 0.268), metal=0.46),
            material('Rim graphite panels', (0.092, 0.139, 0.170), metal=0.32),
        )
    )
    save_export('nivalis_gate')

    reset()
    crossing.vellik()
    save_export('vellik')

    build_wagon()


def build_wagon():
    reset()
    crossing.wagon()
    save_export('crossing_wagon')


def add_pillar_collision():
    """Add missing pillar bodies without replacing existing authored collision meshes."""
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    existing = {obj.name for obj in bpy.context.scene.objects}
    with bpy.data.libraries.load(str(ROOT / 'art/outpost.blend'), link=False) as (source, target):
        target.objects = [
            name
            for name in source.objects
            if name.startswith('Waystone')
            and not name.startswith('Waystone lamp')
            and name not in existing
        ]
    for obj in target.objects:
        bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.update()
    print(f'Added {len(target.objects)} pillar collision meshes')
    save_export('outpost_collision')


def core():
    reset()
    metal = material('Core casing', (0.15, 0.2, 0.24), metal=0.8)
    light = material('Core heart', (0.2, 0.9, 1), 7)
    ico('Core heart', (0, 0, 0), (0.26, 0.26, 0.45), light, 2)
    for z in [-0.35, 0.35]:
        cone('Core casing', (0, 0, z), 0.34, 0.18, metal, 0.28)
    save_export('core')


def power_manual():
    """Build the shared, base-origin Power manual pickup."""
    reset()
    cover = material('Manual cover', (0.065, 0.12, 0.16), metal=0.15)
    pages = material('Manual leaves', (0.35, 0.42, 0.44))
    marking = material('Manual marking', (0.12, 0.48, 0.55), 1)
    box('Lower cover', (0, 0, 0.012), (0.38, 0.30, 0.024), cover)
    box('Leaves', (0, 0, 0.042), (0.35, 0.28, 0.036), pages)
    box('Upper cover', (0, 0, 0.072), (0.38, 0.30, 0.024), cover)
    box('Spine', (-0.175, 0, 0.042), (0.03, 0.30, 0.08), cover)
    box('Cover marking', (0.02, 0, 0.086), (0.14, 0.035, 0.004), marking)
    save_export('power_manual')


def items():
    """Build only material pickups, preserving existing world and character source art."""
    for name in ['battery', 'scrap', 'methane_pouch']:
        reset()
        metal = material('Salvaged alloy', (0.13, 0.2, 0.24), metal=0.7)
        dark = material('Insulated shell', (0.035, 0.06, 0.07))
        glow = material(
            'Identification phosphor',
            (0.12, 0.85, 0.62) if name == 'battery' else (0.9, 0.45, 0.13),
            2,
        )
        if name == 'battery':
            box('Battery cell', (0, 0, 0.22), (0.27, 0.21, 0.4), metal)
            for z in [0.06, 0.39]:
                box('Cell band', (0, 0, z), (0.3, 0.24, 0.06), dark)
            box('Charge strip', (0, -0.113, 0.25), (0.12, 0.02, 0.2), glow)
            cone('Terminal', (0, 0, 0.46), 0.055, 0.08, metal, 0.055)
        elif name == 'scrap':
            for i in range(3):
                part = box(
                    'Scrap plate',
                    (0, (i - 1) * 0.09, 0.045 + i * 0.055),
                    (0.44 - i * 0.05, 0.14, 0.07),
                    metal,
                )
                part.rotation_euler.z = (i - 1) * 0.45
            box('Salvage marking', (0, -0.15, 0.09), (0.13, 0.025, 0.05), glow)
        else:
            pouch = material('Methane membrane', (0.14, 0.3, 0.38), metal=0.15)
            ico('Methane pouch', (0, 0, 0.22), (0.25, 0.15, 0.22), pouch, 2)
            cone('Sealed neck', (0, 0, 0.44), 0.065, 0.12, metal, 0.05)
            box('Seal', (0, 0, 0.51), (0.15, 0.1, 0.035), dark)
            box('Pouch marking', (0, -0.15, 0.23), (0.12, 0.02, 0.09), glow)
        bpy.context.view_layer.update()
        bottom = min(
            (o.matrix_world @ Vector(c)).z for o in bpy.context.scene.objects for c in o.bound_box
        )
        for obj in bpy.context.scene.objects:
            obj.location.z -= bottom
        bpy.context.view_layer.update()
        save_export(name)


MEAT_NAMES = ['worm_meat', 'roach_meat']


def meat_pickups():
    reset()
    flesh = material('Worm flesh', (0.32, 0.09, 0.20))
    skin = material('Worm skin', (0.14, 0.07, 0.14))
    for y, width in [(-0.14, 0.15), (0, 0.17), (0.14, 0.15)]:
        ico('Worm cut', (0, y, 0.082), (width, 0.093, 0.082), flesh, 2)
    ico('Ribbed skin', (0, 0, 0.071), (0.177, 0.20, 0.07), skin, 2)
    save_export('worm_meat')

    reset()
    flesh = material('Roach flesh', (0.57, 0.29, 0.11))
    shell = material('Roach shell', (0.23, 0.091, 0.032), metal=0.15)
    ico('Roach cut', (0, 0, 0.073), (0.19, 0.23, 0.073), flesh, 2)
    for y, width in [(-0.10, 0.15), (0, 0.20), (0.10, 0.15)]:
        ico('Shell plate', (0, y, 0.12), (width, 0.067, 0.049), shell, 2)
    save_export('roach_meat')


def large_boulder():
    reset()
    stone = material('Icebound rock', (0.16, 0.21, 0.25), metal=0.12)
    rock = ico('Large Boulder', (0, 0, 0.40), (0.54, 0.47, 0.40), stone, 2)
    for vertex in rock.data.vertices:
        vertex.co *= random.uniform(0.87, 1.0)
    rock.location.z = -min(vertex.co.z for vertex in rock.data.vertices)
    save_export('large_boulder')


SPEAR_NAMES = ['field_spear', 'trident']
SHORTSWORD_NAME = 'shortsword'
GEAR_NAMES = [
    'field_armor',
    'reinforced_armor',
    'field_helmet',
    'reinforced_helmet',
    *SPEAR_NAMES,
    SHORTSWORD_NAME,
    musket.NAME,
    scatter_pistol.NAME,
    carapace_shield.NAME,
    STAFF_NAME,
    *background_gear.NAMES,
    *background_armor.NAMES,
]


def attachment_frames(bones=('spine', 'head', 'spear_grip')):
    """Read the exported rig's actual rest frames; do not guess Blender bone axis conversion."""
    data = (ROOT / 'assets/models/plutonian.glb').read_bytes()
    document = json.loads(data[20 : 20 + struct.unpack_from('<I', data, 12)[0]])
    nodes = document['nodes']
    parents = {child: i for i, node in enumerate(nodes) for child in node.get('children', [])}

    def world(index):
        node = nodes[index]
        if 'matrix' in node:
            matrix = Matrix(
                [[node['matrix'][row + 4 * col] for col in range(4)] for row in range(4)]
            )
        else:
            x, y, z, w = node.get('rotation', [0, 0, 0, 1])
            matrix = (
                Matrix.Translation(Vector(node.get('translation', [0, 0, 0])))
                @ Quaternion((w, x, y, z)).to_matrix().to_4x4()
                @ Matrix.Diagonal((*node.get('scale', [1, 1, 1]), 1))
            )
        return world(parents[index]) @ matrix if index in parents else matrix

    convert = Matrix.Rotation(-math.pi / 2, 4, 'X')
    result = {}
    for bone in bones:
        index = next(i for i, node in enumerate(nodes) if node.get('name') == bone)
        result[bone] = convert.inverted() @ world(index).inverted() @ convert
    return result


def sword_attachment_rotation(side=-1):
    name = SWORD_GRIPS[side]
    return attachment_frames((name,))[name].to_3x3().to_4x4()


def export_equipment(name):
    """Export bone-local worn geometry and a base-origin pickup from one editable source."""
    export(name + '_worn')
    bpy.context.view_layer.update()
    roots = [
        obj
        for obj in bpy.context.scene.objects
        if obj.parent is None and obj.type in {'MESH', 'EMPTY'}
    ]
    matrices = {obj: obj.matrix_world.copy() for obj in roots}
    # Convert the worn mesh to character space before grounding the pickup.
    frame = None
    if name in SPEAR_NAMES or name == STAFF_NAME:
        frame = attachment_frames()['spear_grip'].inverted()
    elif name == background_gear.HALBERD:
        # Lay the vertical axe head flat on the ice for the pickup export.
        frame = Matrix.Rotation(math.pi / 2, 4, 'Y') @ attachment_frames()['spear_grip'].inverted()
    elif name in (SHORTSWORD_NAME, *background_gear.ONE_HAND_WEAPONS):
        frame = sword_attachment_rotation().inverted()
    elif name == scatter_pistol.NAME:
        # Set the pickup on its broad side, leaving the shared worn/rack axes intact.
        frame = Matrix.Rotation(-math.pi / 2, 4, 'Y') @ sword_attachment_rotation().inverted()
    elif name in (carapace_shield.NAME, *background_gear.SHIELDS):
        # The pickup lies face-up, resting on its backing straps.
        frame = Matrix.Rotation(-math.pi / 2, 4, 'X') @ sword_attachment_rotation(1).inverted()
    elif name == ilos_lantern.NAME:
        frame = attachment_frames((ilos_lantern.MOUNT_BONE,))[ilos_lantern.MOUNT_BONE].inverted()
    if frame is not None:
        for obj in roots:
            obj.matrix_world = frame @ matrices[obj]
        bpy.context.view_layer.update()
    placement = {obj: obj.matrix_world.copy() for obj in roots}
    corners = [
        obj.matrix_world @ Vector(corner)
        for obj in bpy.context.scene.objects
        if obj.type == 'MESH'
        for corner in obj.bound_box
    ]
    low = Vector(tuple(min(p[axis] for p in corners) for axis in range(3)))
    high = Vector(tuple(max(p[axis] for p in corners) for axis in range(3)))
    offset = Vector((-(low.x + high.x) / 2, -(low.y + high.y) / 2, -low.z))
    for obj in roots:
        obj.matrix_world = Matrix.Translation(offset) @ placement[obj]
    bpy.context.view_layer.update()
    export(name)
    for obj in roots:
        obj.matrix_world = matrices[obj]
    bpy.context.view_layer.update()


def equipment():
    frames = attachment_frames()
    for name in GEAR_NAMES:
        if name == STAFF_NAME:
            staff_model(frames['spear_grip'])
            continue
        if name in SPEAR_NAMES:
            spear_model(frames['spear_grip'], name)
            continue
        if name == SHORTSWORD_NAME:
            shortsword_model()
            continue
        if name == musket.NAME:
            musket_model()
            continue
        if name == scatter_pistol.NAME:
            pistol_model()
            continue
        if name == carapace_shield.NAME:
            shield_model()
            continue
        if name in background_gear.NAMES:
            background_gear_model(name, frames['spear_grip'])
            continue
        if name in background_armor.NAMES:
            background_armor_model(name, frames)
            continue
        reset()
        reinforced = name.startswith('reinforced')
        plate = material('Plutonian field plate', (0.10, 0.19, 0.23), metal=0.65)
        edge = material('Basalt edging', (0.025, 0.045, 0.065), metal=0.3)
        phosphor = material(
            'Equipment identification', (0.95, 0.43, 0.10) if reinforced else (0.15, 0.8, 0.68), 2.4
        )
        if name.endswith('armor'):
            # Fitted cuirass over the mantle; no arm pieces to obstruct limb animation.
            box('Chest plate', (0, -0.31, 1.0), (0.54, 0.13, 0.51), plate)
            box('Back plate', (0, 0.28, 1.0), (0.53, 0.12, 0.5), plate)
            for side in [-1, 1]:
                box('Side plate', (side * 0.29, 0, 1.0), (0.12, 0.55, 0.47), edge)
                ico('Shoulder plate', (side * 0.3, 0, 1.24), (0.11, 0.25, 0.085), plate, 2)
            for z in [0.88, 1.0, 1.12]:
                box('Chest marking', (0, -0.383, z), (0.11, 0.025, 0.045), phosphor)
            if reinforced:
                for side in [-1, 1]:
                    ico(
                        'Reinforced shoulder', (side * 0.32, 0, 1.26), (0.17, 0.29, 0.105), plate, 2
                    )
                    box('Outer brace', (side * 0.3, -0.22, 1.0), (0.09, 0.22, 0.54), plate)
                box('Sternum guard', (0, -0.40, 1.0), (0.19, 0.055, 0.42), edge)
                box('Guard marking', (0, -0.433, 1.07), (0.08, 0.015, 0.15), phosphor)
            bone = 'spine'
        else:
            # Open face and narrow crown: the large eyes and both sensory horns stay visible.
            for side in [-1, 1]:
                box('Helmet side', (side * 0.39, 0, 1.65), (0.08, 0.48, 0.4), plate)
                box('Side identification', (side * 0.437, 0, 1.68), (0.018, 0.2, 0.06), phosphor)
            box('Helmet back', (0, 0.26, 1.66), (0.64, 0.1, 0.4), plate)
            box('Brow guard', (0, -0.26, 1.81), (0.73, 0.11, 0.1), edge)
            box('Crown between horns', (0, 0, 1.9), (0.37, 0.59, 0.075), plate)
            box('Brow identification', (0, -0.323, 1.81), (0.22, 0.015, 0.035), phosphor)
            if reinforced:
                for side in [-1, 1]:
                    box(
                        'Helmet reinforcement',
                        (side * 0.438, 0.02, 1.65),
                        (0.065, 0.42, 0.42),
                        edge,
                    )
                box('Rear reinforcement', (0, 0.325, 1.67), (0.57, 0.055, 0.35), edge)
                box('Crown stripe', (0, 0, 1.947), (0.09, 0.5, 0.025), phosphor)
            bone = 'head'
        bpy.context.view_layer.update()
        for obj in list(bpy.context.scene.objects):
            obj.matrix_world = frames[bone] @ obj.matrix_world
        bpy.context.scene['equipment_bone'] = bone
        bpy.context.scene['equipment_item'] = name
        bpy.context.view_layer.update()
        bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
        export_equipment(name)


def staff_model(frame):
    reset()
    stalk = material('Cut cavern stalk', (0.29, 0.39, 0.38))
    rind = material('Blue slate rind', (0.12, 0.18, 0.23))
    wrap = material('Woven grip binding', (0.052, 0.073, 0.088))
    gill = material('Exposed gill tissue', (0.17, 0.53, 0.41), emission=0.45)
    x, y, z = SPEAR_GRIP

    def segment(name, start, end, base, tip, mat, offset=0):
        obj = cone(name, (x + offset, y - (start + end) / 2, z), base, end - start, mat, tip)
        obj.rotation_euler.x = math.pi / 2

    segment('Cut heel', -0.65, -0.52, 0.065, 0.043, rind)
    segment('Fibrous stalk', -0.52, 1.11, 0.043, 0.059, stalk)
    for center in [0, STAFF_HAND_SPACING]:
        segment('Grip binding', center - 0.075, center + 0.075, 0.052, 0.054, wrap)
    # Shelf-like fruiting bodies stagger up the stalk towards the terminal crown.
    for i, (offset, start, radius) in enumerate(
        [(-0.037, 0.91, 0.087), (0.042, 1.01, 0.105), (0, 1.10, 0.145)]
    ):
        segment(f'Gill fan {i}', start, start + 0.066, 0.039, radius, gill, offset)
        segment(f'Slate cap {i}', start + 0.066, start + 0.16, radius, radius * 0.32, rind, offset)
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = 'spear_grip'
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{STAFF_NAME}.blend'))
    export_equipment(STAFF_NAME)


def spear_model(frame, name):
    reset()
    shaft = material('Dark alloy shaft', (0.13, 0.23, 0.26), metal=0.65)
    grip = material('Insulated grip', (0.035, 0.055, 0.065))
    blade = material('Pale ice alloy', (0.32, 0.52, 0.57), metal=0.75)
    tint = (0.63, 0.28, 0.95) if name == 'trident' else (0.12, 0.87, 0.7)
    glow = material('Spear identification', tint, emission=3)
    x, rear, z = SPEAR_GRIP
    box('Octagonal shaft core', (x, rear - 0.72, z), (0.065, 1.8, 0.061), shaft)
    box('Rear hand wrap', (x, rear, z), (0.094, 0.20, 0.088), grip)
    box('Forward hand wrap', (x, rear - SPEAR_HAND_SPACING, z), (0.094, 0.20, 0.088), grip)
    box('End cap', (x, rear + 0.18, z), (0.106, 0.085, 0.095), blade)
    if name == 'trident':
        box('Fork crosspiece', (x, rear - 1.55, z), (0.47, 0.11, 0.09), shaft)
        box('Fork inlay', (x, rear - 1.55, z + 0.048), (0.38, 0.045, 0.012), glow)
        for side, label in [(-1, 'Right'), (1, 'Left')]:
            tine_x = x + side * 0.195
            box(f'{label} tine base', (tine_x, rear - 1.61, z), (0.086, 0.17, 0.071), blade)
            tine = cone(f'{label} tine', (tine_x, rear - 1.765, z), 0.062, 0.24, blade)
            tine.rotation_euler.x = math.pi / 2
            tine.scale.y = 0.64
    else:
        box('Glowing collar', (x, rear - 1.57, z), (0.115, 0.095, 0.096), glow)
    point = cone(
        'Center tine' if name == 'trident' else 'Spear point',
        (x, rear - 1.755, z),
        0.095,
        0.38,
        blade,
    )
    point.rotation_euler.x = math.pi / 2
    point.scale.y = 0.64
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = 'spear_grip'
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
    export_equipment(name)


def shortsword_model():
    reset()
    steel = material('Frosted blade alloy', (0.40, 0.57, 0.61), metal=0.7, roughness=0.32)
    hilt = material('Basalt hilt', (0.06, 0.10, 0.13), metal=0.55, roughness=0.82)
    wrap = material('Insulated grip', (0.04, 0.07, 0.08), roughness=0.86)
    inlay = material('Shortsword identification', (0.16, 0.83, 0.70), emission=2.4)

    vertices = []
    for y, width, ridge in [(-0.105, 0.077, 0.024), (-0.48, 0.066, 0.020), (-0.58, 0.043, 0.016)]:
        vertices.extend([(0, y, ridge), (-width, y, 0), (0, y, -ridge), (width, y, 0)])
    vertices.append((0, -0.675, 0))
    faces = [(3, 2, 1, 0)]
    for ring in (0, 4):
        for index in range(4):
            following = (index + 1) % 4
            faces.append((ring + index, ring + following, ring + 4 + following, ring + 4 + index))
    faces.extend((8 + index, 8 + (index + 1) % 4, 12) for index in range(4))
    mesh = bpy.data.meshes.new('Double-edged blade')
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    blade = bpy.data.objects.new('Double-edged blade', mesh)
    bpy.context.collection.objects.link(blade)
    blade.data.materials.append(steel)

    box('Guard', (0, -0.096, 0), (0.23, 0.053, 0.065), hilt)
    box('Guard inlay', (0, -0.096, 0.032), (0.12, 0.020, 0.010), inlay)
    box('Hand wrap', (0, 0, 0), (0.083, 0.16, 0.077), wrap)
    for y in [-0.054, -0.027, 0, 0.027, 0.054]:
        box('Grip rib', (0, y, 0), (0.089, 0.012, 0.083), hilt)
    ico('Pommel', (0, 0.094, 0), (0.055, 0.033, 0.046), steel, 2)

    frame = sword_attachment_rotation()
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{SHORTSWORD_NAME}.blend'))
    export_equipment(SHORTSWORD_NAME)


def practice_dummy():
    reset()
    stand = material('Training stand alloy', (0.055, 0.12, 0.16), metal=0.58)
    pad = material('Woven target pad', (0.34, 0.14, 0.085))
    paint = material('Training target bands', (0.95, 0.44, 0.11), emission=1.0)
    box('Pedestal', (0, 0, 0.075), (0.72, 0.55, 0.15), stand)
    box('Spring post', (0, 0, 0.53), (0.16, 0.16, 0.9), stand)
    box('Target pad', (0, 0, 1.05), (0.68, 0.32, 0.75), pad)
    for side in [-1, 1]:
        for size, radius, y in [(0.04, 0.26, 0.175), (0.035, 0.16, 0.196), (0.028, 0.068, 0.216)]:
            bpy.ops.mesh.primitive_torus_add(
                major_segments=16,
                minor_segments=6,
                major_radius=radius,
                minor_radius=size,
                location=(0, side * y, 1.04),
                rotation=(math.pi / 2, 0, 0),
            )
            finish('Target ring', paint, (1, 1, 1))
    box('Top marker', (0, 0, 1.46), (0.31, 0.33, 0.08), stand)
    save_export('practice_dummy')


def ice_worm():
    reset()
    scene = bpy.context.scene
    scene.render.fps = 60
    shell = material('Glacial chitin', (0.095, 0.185, 0.195), metal=0.16)
    ridge = material('Ice-crusted plates', (0.37, 0.47, 0.44))
    belly = material('Deep blue tissue', (0.045, 0.105, 0.15))
    mouth = material('Warm throat', (1.0, 0.25, 0.045), 4)
    dark = material('Mouth cavity', (0.026, 0.012, 0.016))
    fang = material('Frost fangs', (0.66, 0.9, 0.92))

    # The origin is the collision center, 0.56 m above the ground. Forward is -Y.
    segments = [
        ('Head', -0.40, 0.05, (0.39, 0.37, 0.41)),
        ('Collar', -0.06, -0.07, (0.40, 0.36, 0.36)),
        ('Body', 0.27, -0.15, (0.36, 0.34, 0.32)),
        ('Hindbody', 0.56, -0.23, (0.28, 0.29, 0.25)),
        ('Tail', 0.81, -0.34, (0.18, 0.25, 0.16)),
    ]
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'IceWormRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])
    for name, y, z, _ in segments:
        bone = bones.new(name)
        bone.head, bone.tail = (0, y, z), (0, y, z + 0.25)
    bpy.ops.object.mode_set(mode='OBJECT')

    def skin(obj, bone):
        group = obj.vertex_groups.new(name=bone)
        group.add(list(range(len(obj.data.vertices))), 1, 'REPLACE')
        obj.modifiers.new('Ice worm skeleton', 'ARMATURE').object = rig
        obj.parent = rig

    for name, y, z, (width, length, height) in segments:
        skin(ico(name + ' shell', (0, y, z), (width, length, height), shell, 3), name)
        skin(
            ico(
                name + ' plating',
                (0, y + 0.06, z + height * 0.49),
                (width * 0.85, length * 0.63, height * 0.64),
                ridge,
                2,
            ),
            name,
        )
        if name != 'Head':
            skin(
                ico(
                    name + ' underside',
                    (0, y - 0.05, z - height * 0.45),
                    (width * 0.65, length * 0.76, height * 0.60),
                    belly,
                    2,
                ),
                name,
            )

    gill = material('Thermal gill', (0.94, 0.34, 0.085), 0.85)
    for name, y, z, (width, length, height) in segments:
        # A recessed luminous slit sits beneath each swept cheek plate.
        for side in (-1, 1):
            plate = ico(
                name + ' cheek',
                (side * width * 0.77, y + 0.045, z + height * 0.36),
                (width * 0.28, length * 0.8, height * 0.44),
                ridge,
                2,
            )
            plate.rotation_euler = (0.36, side * 0.32, side * 0.22)
            skin(plate, name)
            slit = ico(
                name + ' gill',
                (side * width * 0.99, y, z + height * 0.08),
                (width * 0.046, length * 0.50, height * 0.057),
                gill,
                2,
            )
            slit.rotation_euler.x = 0.32
            skin(slit, name)
            spine = cone(
                name + ' dorsal barb',
                (side * width * 0.53, y + length * 0.32, z + height * 0.88),
                width * 0.19,
                height * 0.84,
                fang,
                0.006,
            )
            spine.rotation_euler = (-0.91, side * 0.43, 0)
            skin(spine, name)

    skin(ico('Recessed throat', (0, -0.743, 0.05), (0.235, 0.045, 0.215), dark, 2), 'Head')
    skin(ico('Inner mouth glow', (0, -0.781, 0.05), (0.108, 0.024, 0.100), mouth, 2), 'Head')
    bpy.ops.mesh.primitive_torus_add(
        major_segments=32,
        minor_segments=8,
        major_radius=0.22,
        minor_radius=0.029,
        location=(0, -0.783, 0.05),
        rotation=(math.pi / 2, 0, 0),
    )
    skin(finish('Luminous jaws', mouth, (1, 1, 1)), 'Head')
    for index in range(8):
        angle = index * math.tau / 8
        radial = Vector((math.cos(angle), 0, math.sin(angle)))
        tooth = cone(
            f'Tooth {index + 1}', Vector((0, -0.822, 0.05)) + radial * 0.196, 0.045, 0.14, fang
        )
        tooth.rotation_euler = (-radial + Vector((0, -0.38, 0))).to_track_quat('Z', 'Y').to_euler()
        skin(tooth, 'Head')

    for name, frames in [('WormIdle', 120), ('WormCrawl', 54), ('WormBite', 84), ('WormDeath', 42)]:
        rig.animation_data_create()
        action = bpy.data.actions.new(name)
        action.use_fake_user = True
        rig.animation_data.action = action
        for frame in range(frames + 1):
            phase = frame / frames * math.tau
            rear = max(0, 1 - abs(frame - 26) / 26)
            snap = max(0, 1 - abs(frame - 33) / 7)
            collapse = frame / frames
            for index, bone in enumerate(rig.pose.bones):
                bone.rotation_mode = 'XYZ'
                bone.location = (0, 0, 0)
                bone.rotation_euler = (0, 0, 0)
                if name in ('WormIdle', 'WormCrawl'):
                    amplitude = 0.13 if name == 'WormCrawl' else 0.026
                    wave = math.sin(phase - index * 0.9)
                    bone.location.x = wave * amplitude
                    bone.location.y = abs(wave) * amplitude * 0.24
                    bone.rotation_euler.y = wave * amplitude * 1.4
                elif name == 'WormBite' and index < 3:
                    weight = 1 - index * 0.32
                    bone.location.y = (0.36 * rear - 0.07 * snap) * weight
                    bone.location.z = (0.20 * snap - 0.13 * rear) * weight
                    bone.rotation_euler.x = (0.21 * snap - 0.42 * rear) * weight
                elif name == 'WormDeath':
                    bone.location.y = -0.18 * collapse * (1 - index * 0.19)
                    bone.rotation_euler.z = collapse * (0.72 + index * 0.08)
                bone.keyframe_insert('location', frame=frame, group=bone.name)
                bone.keyframe_insert('rotation_euler', frame=frame, group=bone.name)
    rig.animation_data.action = None
    scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()
    save_export('ice_worm')


def roach_death_pose(bone, frame, frames):
    # Roll about the roach's length in armature space. The body's local Y points up.
    roll_end = frames * 2 / 3
    lift_end = frames * 3 / 7
    turn = min(max(frame / roll_end, 0), 1)
    roll = math.pi * turn * turn * (3 - 2 * turn)
    if bone.name == 'Body':
        # Clear the folding legs, then rock once on the shell before settling.
        settle = min(max((frame - roll_end) / (frames - roll_end), 0), 1)
        roll += 0.22 * math.sin(math.tau * settle) * (1 - settle)
        lift = 0.31 * math.sin(math.pi * turn) - 0.01 * turn
        lift += 0.26 * math.sin(math.pi * min(frame / lift_end, 1)) ** 2
        bone.location.y = lift + 0.045 * abs(math.sin(math.tau * settle)) * (1 - settle)
        rotation = Matrix.Rotation(-0.18 * turn, 3, 'X') @ Matrix.Rotation(roll, 3, 'Y')
    else:
        side = -1 if '-1' in bone.name else 1
        index = int(bone.name[-1])
        pair_delay = frames / 21
        curl_duration = 8 * pair_delay
        curl = min(max(frame - pair_delay * index, 0) / curl_duration, 1)
        rotation = Matrix.Rotation(side * (1.4 - 0.12 * index) * curl, 3, 'Y')
    rest = bone.bone.matrix_local.to_3x3()
    bone.rotation_euler = (rest.transposed() @ rotation @ rest).to_euler()


def relay_roach():
    reset()
    scene = bpy.context.scene
    scene.render.fps = 60
    shell = material('Roach carapace', (0.18, 0.12, 0.09), metal=0.25)
    dark = material('Roach limbs', (0.065, 0.045, 0.035))
    eye = material('Amber eyes', (1, 0.38, 0.08), 3)
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'RoachRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])
    root = bones.new('Body')
    root.head, root.tail = (0, 0, 0), (0, 0, 0.2)
    for side in [-1, 1]:
        for index in range(3):
            bone = bones.new(f'Leg{side}_{index}')
            bone.head = (side * 0.35, (index - 1) * 0.3, 0)
            bone.tail = (side * 0.75, (index - 1) * 0.42, -0.25)
            bone.parent = root
    bpy.ops.object.mode_set(mode='OBJECT')

    def skin(obj, name):
        group = obj.vertex_groups.new(name=name)
        group.add(list(range(len(obj.data.vertices))), 1, 'REPLACE')
        obj.modifiers.new('Skeleton', 'ARMATURE').object = rig
        obj.parent = rig

    skin(ico('Armored abdomen', (0, 0.15, 0.02), (0.48, 0.68, 0.24), shell, 2), 'Body')
    skin(ico('Head', (0, -0.50, -0.02), (0.29, 0.25, 0.18), dark, 2), 'Body')
    for side in [-1, 1]:
        skin(ico('Eye', (side * 0.20, -0.68, 0.02), (0.07, 0.05, 0.06), eye), 'Body')
        antenna = cone('Antenna', (side * 0.23, -0.85, 0.20), 0.018, 0.65, dark)
        antenna.rotation_euler.x = -0.8
        antenna.rotation_euler.y = side * 0.3
        skin(antenna, 'Body')
        for index in range(3):
            limb = ico('Leg', (side * 0.57, (index - 1) * 0.35, -0.16), (0.30, 0.055, 0.055), dark)
            limb.rotation_euler.y = side * 0.45
            skin(limb, f'Leg{side}_{index}')
    for name, frames in [
        ('RoachIdle', 120),
        ('RoachCrawl', 36),
        ('RoachBite', 72),
        ('RoachDeath', 42),
    ]:
        rig.animation_data_create()
        action = bpy.data.actions.new(name)
        action.use_fake_user = True
        rig.animation_data.action = action
        for frame in range(frames + 1):
            phase = frame / frames * math.tau
            for bone in rig.pose.bones:
                bone.rotation_mode = 'XYZ'
                bone.rotation_euler = (0, 0, 0)
                bone.location = (0, 0, 0)
                if bone.name.startswith('Leg') and name in ('RoachIdle', 'RoachCrawl'):
                    side = -1 if '-1' in bone.name else 1
                    index = int(bone.name[-1])
                    bone.rotation_euler.z = math.sin(
                        phase + index * math.pi + (side + 1) * math.pi / 2
                    ) * (0.35 if name == 'RoachCrawl' else 0.025)
                if bone.name == 'Body' and name == 'RoachBite':
                    bone.rotation_euler.x = -0.4 * max(0, 1 - abs(frame - 24) / 24)
                if name == 'RoachDeath':
                    roach_death_pose(bone, frame, frames)
                bone.keyframe_insert('location', frame=frame, group=bone.name)
                bone.keyframe_insert('rotation_euler', frame=frame, group=bone.name)
    rig.animation_data.action = None
    scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    save_export('relay_roach')


def fungal_thread(name, points, width, mat):
    """Bake a tapered strand from a polyline so GLB export preserves its shape."""
    curve = bpy.data.curves.new(name, 'CURVE')
    curve.dimensions = '3D'
    curve.bevel_depth = width
    curve.bevel_resolution = 0
    spline = curve.splines.new('POLY')
    spline.points.add(len(points) - 1)
    for index, (point, position) in enumerate(zip(spline.points, points)):
        point.co = (*position, 1)
        point.radius = 1 - 0.82 * index / (len(points) - 1)
    strand = bpy.data.objects.new(name, curve)
    bpy.context.collection.objects.link(strand)
    curve.materials.append(mat)
    bpy.ops.object.select_all(action='DESELECT')
    strand.select_set(True)
    bpy.context.view_layer.objects.active = strand
    bpy.ops.object.convert(target='MESH')
    return bpy.context.object


def hushcap_crown(dark, slate, frost, gill):
    segments = 42
    rings = [
        (0.072, 1.61),
        (0.29, 1.57),
        (0.56, 1.46),
        (0.73, 1.31),
        (0.75, 1.24),
        (0.68, 1.19),
        (0.22, 1.15),
    ]
    vertices = []
    for radius, height in rings:
        for index in range(segments):
            a = math.tau * index / segments
            wave = math.sin(a * 5 + 0.8) * 0.04 + math.cos(a * 9) * 0.023
            vertices.append(
                (
                    math.cos(a) * (radius + wave),
                    math.sin(a) * (radius + wave) * 0.91 + 0.045,
                    height + wave * 0.72,
                )
            )
    faces = [tuple(range(segments))]
    for row in range(len(rings) - 1):
        for index in range(segments):
            next_index = (index + 1) % segments
            faces.append(
                (
                    row * segments + index,
                    (row + 1) * segments + index,
                    (row + 1) * segments + next_index,
                    row * segments + next_index,
                )
            )
    faces.append(tuple(reversed(range(len(vertices) - segments, len(vertices)))))
    mesh = bpy.data.meshes.new('Layered Hushcap crown')
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    cap = bpy.data.objects.new(mesh.name, mesh)
    bpy.context.collection.objects.link(cap)
    for mat in (dark, slate, frost, gill):
        mesh.materials.append(mat)
    for face in mesh.polygons[1:-1]:
        row, sector = divmod(face.index - 1, segments)
        veins = math.sin(sector * 0.79 + row * 0.65) + math.sin(sector * 1.61)
        face.material_index = (
            3
            if row == 5
            else 2
            if row == 4 or veins > 1.44
            else 1
            if row == 3 or veins > 0.10
            else 0
        )
    return cap


def hushcap_actions(rig):
    crown = rig.pose.bones['Crown']
    crown.rotation_mode = 'XYZ'
    # Frame 51 at 60 fps is the point the glob leaves the mouth in the game.
    # Each key specifies drop, pitch, and compression around the base of the crown.
    actions = {
        'HushcapIdle': [
            (0, 0, 0, 1),
            (30, 0.014, 0.031, 1.015),
            (90, -0.018, -0.023, 0.99),
            (120, 0, 0, 1),
        ],
        'HushcapSpit': [
            (0, 0, 0, 1),
            (27, -0.045, 0.14, 0.95),
            (49, -0.11, 0.29, 0.85),
            (51, 0.02, -0.11, 1.06),
            (57, 0.025, -0.20, 1.035),
            (78, -0.032, 0.10, 0.98),
            (126, 0, 0, 1),
        ],
        'HushcapDeath': [
            (0, 0, 0, 1),
            (9, -0.18, 0.27, 0.88),
            (33, -0.63, -0.74, 0.72),
            (48, -0.67, -0.83, 0.72),
        ],
    }
    rig.animation_data_create()
    for name, keys in actions.items():
        action = bpy.data.actions.new(name)
        action.use_fake_user = True
        rig.animation_data.action = action
        for frame, drop, pitch, compression in keys:
            crown.location = (0, drop, 0)
            crown.rotation_euler = (pitch, 0, 0)
            crown.scale = (compression, compression, compression)
            for channel in ('location', 'rotation_euler', 'scale'):
                crown.keyframe_insert(channel, frame=frame, group=crown.name)
    rig.animation_data.action = None
    crown.matrix_basis = Matrix.Identity(4)
    bpy.context.scene.frame_set(0)
    bpy.context.view_layer.update()


def hushcap():
    reset()
    bpy.context.scene.render.fps = 60
    charcoal = material('Charcoal rind', (0.057, 0.070, 0.095))
    slate = material('Blue slate laminae', (0.16, 0.24, 0.29))
    frost = material('Deposited frost', (0.52, 0.68, 0.71))
    stalk = material('Pale fibrous stalk', (0.29, 0.39, 0.38))
    gill = material('Luminous gill tissue', (0.17, 0.53, 0.41), 0.55)
    throat = material('Dark vent', (0.021, 0.044, 0.048))
    charge = material('Phosphor in vent', (0.32, 0.83, 0.57), 1.25)

    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'HushcapRig'
    bpy.ops.object.mode_set(mode='EDIT')
    root = rig.data.edit_bones[0]
    root.name = 'Roots'
    root.head, root.tail = (0, 0, 0), (0, 0, 0.44)
    crown = rig.data.edit_bones.new('Crown')
    crown.head, crown.tail = (0, 0, 0.88), (0, 0, 1.38)
    crown.parent = root
    bpy.ops.object.mode_set(mode='OBJECT')

    def skin(obj, bone):
        group = obj.vertex_groups.new(name=bone)
        group.add(list(range(len(obj.data.vertices))), 1, 'REPLACE')
        obj.modifiers.new('Hushcap skeleton', 'ARMATURE').object = rig
        obj.parent = rig

    skin(ico('Root knot', (0, 0.04, 0.17), (0.44, 0.36, 0.26), stalk, 2), 'Roots')
    skin(ico('Pleated stalk', (0, 0.05, 0.53), (0.30, 0.28, 0.53), stalk, 2), 'Roots')
    for index in range(12):
        a = index * math.tau / 12
        s, c = math.sin(a), math.cos(a)
        radius = 0.48 + (index % 4) * 0.067
        skin(
            fungal_thread(
                'Root filament',
                [
                    (c * 0.12, s * 0.12, 0.34),
                    (c * 0.31, s * 0.31, 0.13),
                    (c * 0.47, s * 0.42, 0.037),
                    (c * radius, s * radius, 0.022),
                ],
                0.052,
                frost,
            ),
            'Roots',
        )
    skin(ico('Collar', (0, 0.027, 0.95), (0.38, 0.37, 0.30), slate, 2), 'Crown')
    skin(hushcap_crown(charcoal, slate, frost, gill), 'Crown')
    for index in range(34):
        a = math.tau * index / 34
        c, s = math.cos(a), math.sin(a)
        skin(
            fungal_thread(
                'Radial gill',
                [
                    (c * 0.24, s * 0.21 + 0.045, 1.085),
                    (c * 0.38, s * 0.35 + 0.045, 1.072),
                    (c * 0.56, s * 0.51 + 0.045, 1.12),
                    (c * 0.70, s * 0.63 + 0.045, 1.216),
                ],
                0.030,
                gill if index % 3 else frost,
            ),
            'Crown',
        )
    skin(ico('Spit vent cavity', (0, -0.358, 1.005), (0.22, 0.10, 0.14), throat, 2), 'Crown')
    skin(ico('Glowing throat', (0, -0.434, 1.01), (0.095, 0.031, 0.063), charge, 2), 'Crown')
    for side in [-1, 1]:
        lip = ico('Split vent lip', (side * 0.154, -0.399, 0.99), (0.079, 0.119, 0.142), slate, 2)
        lip.rotation_euler.y = side * 0.23
        skin(lip, 'Crown')
    hushcap_actions(rig)
    save_export('hushcap')


def mycelium():
    reset()
    pale = material('Mycelium fibers', (0.57, 0.69, 0.63))
    living = material('Mycelium phosphor', (0.27, 0.58, 0.41), 0.75)
    ico('Root sample', (0, 0, 0.075), (0.143, 0.11, 0.075), pale, 2)
    for index in range(21):
        a = index * math.tau / 21
        radius = 0.115 + 0.012 * (index % 9)
        lift = (index % 5) * 0.025
        points = [
            (0, 0, 0.09),
            (math.cos(a) * 0.08, math.sin(a) * 0.08, 0.13 + lift),
            (math.cos(a + 0.5) * radius, math.sin(a + 0.5) * radius, 0.072 + lift),
            (math.cos(a + 0.8) * radius * 1.19, math.sin(a + 0.8) * radius * 1.19, 0.035 + lift),
        ]
        fungal_thread('Mycelium strand', points, 0.024, pale if index % 4 else living)
    save_export('mycelium')


def center_on_ground():
    """Move every object so the scene's bounding box sits centered on a base origin."""
    bpy.context.view_layer.update()
    corners = [
        obj.matrix_world @ Vector(corner)
        for obj in bpy.context.scene.objects
        for corner in obj.bound_box
    ]
    shift = Vector(
        (
            -(min(corner.x for corner in corners) + max(corner.x for corner in corners)) / 2,
            -(min(corner.y for corner in corners) + max(corner.y for corner in corners)) / 2,
            -min(corner.z for corner in corners),
        )
    )
    for obj in bpy.context.scene.objects:
        obj.location += shift
    bpy.context.view_layer.update()


def tuber_plant():
    """Build the base-origin tuber plant gatherable that grows on the South Basin shelf."""
    reset()
    rng = random.Random(31)
    rind = material('Tuber rind', (0.30, 0.22, 0.13))
    flesh = material('Starchy tuber flesh', (0.88, 0.72, 0.42), 0.5)
    leaf = material('Frost-hardened leaf', (0.11, 0.33, 0.30))
    midrib = material('Pale leaf midrib', (0.50, 0.66, 0.62), 0.45)
    frost = material('Deposited frost', (0.52, 0.68, 0.71))

    tuber = ico('Tuber', (0, 0, 0.075), (0.135, 0.115, 0.085), rind, 2)
    for vertex in tuber.data.vertices:
        vertex.co *= rng.uniform(0.87, 1.0)
    # The pale broken skin shows the starch the plant stores against the cold.
    ico('Exposed tuber flesh', (0, -0.04, 0.112), (0.078, 0.062, 0.05), flesh, 2)
    ico('Crown', (0, 0, 0.165), (0.055, 0.055, 0.04), leaf, 2)

    def leaf_ring(count, half_length, tilt, inner_radius, inner_height, phase):
        radius = inner_radius + half_length * math.cos(tilt)
        height = inner_height + half_length * math.sin(tilt)
        for index in range(count):
            angle = math.tau * index / count + phase
            center = (math.cos(angle) * radius, math.sin(angle) * radius, height)
            blade = ico('Leaf blade', center, (half_length, half_length * 0.42, 0.011), leaf, 2)
            blade.rotation_euler = (0, -tilt, angle)
            rib = ico('Leaf midrib', center, (half_length * 0.86, 0.009, 0.016), midrib, 2)
            rib.rotation_euler = (0, -tilt, angle)

    leaf_ring(7, 0.15, 0.5, 0.04, 0.17, 0.2)
    leaf_ring(4, 0.10, 1.0, 0.03, 0.19, 0.6)
    for index in range(6):
        a = math.tau * index / 6 + 0.35
        c, s = math.cos(a), math.sin(a)
        fungal_thread(
            'Root filament',
            [
                (c * 0.05, s * 0.05, 0.055),
                (c * 0.15, s * 0.15, 0.034),
                (c * 0.26, s * 0.26, 0.018),
                (c * 0.33, s * 0.33, 0.009),
            ],
            0.022,
            rind,
        )
    for index in range(5):
        a = math.tau * index / 5 + 0.9
        shard = cone(
            'Frost shard', (math.cos(a) * 0.25, math.sin(a) * 0.25, 0.04), 0.028, 0.08, frost
        )
        shard.rotation_euler = (math.sin(a) * 0.3, -math.cos(a) * 0.3, 0)
    center_on_ground()
    save_export('tuber_plant')


def methane_ice():
    """Build the base-origin frozen methane crystal cluster pickup."""
    reset()
    basalt = material('Seam basalt', (0.075, 0.095, 0.13), roughness=0.82)
    crystal = material('Methane ice crystal', (0.50, 0.82, 0.92), 0.38, metal=0.10, roughness=0.22)
    frost = material('Methane frost', (0.76, 0.92, 0.97), 0.48, roughness=0.18)

    base = ico('Seam rock base', (0, 0, 0.055), (0.18, 0.16, 0.068), basalt, 1)
    base.rotation_euler.z = 0.35

    # Faceted hexagonal prisms jutting from the dark basalt matrix.
    prisms = [
        ((0.0, 0.01, 0.19), 0.078, 0.32, 0.022, (0.08, -0.06, 0.20), crystal),
        ((-0.095, -0.04, 0.145), 0.060, 0.24, 0.018, (0.28, -0.34, 0.70), frost),
        ((0.10, -0.03, 0.135), 0.058, 0.22, 0.016, (0.22, 0.38, -0.50), crystal),
        ((0.02, 0.095, 0.13), 0.054, 0.21, 0.015, (-0.36, 0.12, 1.10), frost),
        ((-0.06, 0.08, 0.10), 0.044, 0.16, 0.014, (-0.32, -0.38, 0.40), crystal),
    ]
    for index, (pos, radius, depth, top, rot, mat) in enumerate(prisms):
        bpy.ops.mesh.primitive_cone_add(
            vertices=6, radius1=radius, radius2=top, depth=depth, location=pos
        )
        shard = finish(f'Methane prism {index}', mat, (1, 1, 1))
        shard.rotation_euler = rot

    for index, (x, y, z, s) in enumerate(
        [
            (-0.14, 0.02, 0.045, 0.042),
            (0.13, 0.05, 0.042, 0.038),
            (0.01, -0.12, 0.040, 0.040),
        ]
    ):
        chip = ico(f'Methane chip {index}', (x, y, z), (s, s * 0.85, s * 0.65), frost, 1)
        chip.rotation_euler.z = index * 0.9

    center_on_ground()
    save_export('methane_ice')


def damaged_conduit(rib, etched, floor):
    # The torn end hangs from the last clamp, clear of the switch below.
    for y, length in ((9.45, 1.50), (12.05, 1.50)):
        box('Broken conduit', (11.02, y, 1.55), (0.16, length, 0.14), rib)
    for y in (10.16, 11.34):
        box('Conduit ferrule', (11.0, y, 1.55), (0.21, 0.10, 0.24), floor)
    for level, drop in ((1.51, 0.34), (1.60, 0.19)):
        end = Vector((10.93, 10.57, level - drop))
        start = Vector((11.0, 10.20, level))
        delta = end - start
        wire = box('Torn feed', (start + end) / 2, (0.05, 0.05, delta.length), etched)
        wire.rotation_mode = 'QUATERNION'
        wire.rotation_quaternion = delta.to_track_quat('Z', 'Y')


def old_relay():
    reset()
    rock = material('Relay basalt', (0.092, 0.148, 0.19))
    floor = material('Worn slate', (0.13, 0.22, 0.26), metal=0.2)
    rib = material('Old relay alloy', (0.20, 0.31, 0.36), metal=0.52)
    etched = material('Inlaid tracks', (0.13, 0.25, 0.30), metal=0.25)
    amber = material('Maintenance amber', (1.0, 0.41, 0.10), 3.2)
    cyan = material('Archive cyan', (0.15, 0.76, 0.86), 3.3)
    ice = material('Blue cave crystal', (0.13, 0.31, 0.45), 0.16, 0.26)

    # +Y is deeper into the relay. World placement subtracts this from Bevy Z.
    collision = set()

    def solid(name, pos, size, mat=rock):
        obj = box(name, pos, size, mat)
        collision.add(obj.name)
        return obj

    def shell(name, left, right, near, far):
        width, length = right - left, far - near
        x, y = (right + left) / 2, (far + near) / 2
        solid(name + ' floor', (x, y, -0.25), (width, length, 0.5), floor)
        solid(name + ' ceiling', (x, y, 4.95), (width, length, 0.5))
        # Subtle panels along the seam keep the low-lit rooms legible.
        for lane in [-1, 1]:
            edge = x + lane * (width / 2 - 0.36)
            box(name + ' floor trim', (edge, y, 0.008), (0.12, length - 0.14, 0.016), etched)

    def length_wall(name, x, near, far):
        solid(name, (x, (near + far) / 2, 2.35), (0.28, far - near, 4.7))

    def end_wall(name, y, left, right):
        solid(name, ((left + right) / 2, y, 2.35), (right - left, 0.28, 4.7))

    shell('Vestibule', -2.6, 2.6, -2, 6)
    length_wall('Vestibule west wall', -2.6, -2, 6)
    length_wall('Vestibule east wall', 2.6, -2, 6)
    end_wall('Vestibule entry wall', -2, -2.6, 2.6)

    shell('Junction', -5.25, 5.25, 6, 15)
    length_wall('Junction west wall', -5.25, 6, 15)
    length_wall('Junction east bounds', 5.25, 6, 9)
    length_wall('Junction east return', 5.25, 12.5, 15)
    for side in [-1, 1]:
        left, right = sorted((side * 2.6, side * 5.25))
        end_wall('Junction entry shoulder', 6, left, right)
        left, right = sorted((side * 2, side * 5.25))
        end_wall('Junction gate shoulder', 15, left, right)

    shell('Maintenance', 5.25, 11.25, 8, 14)
    length_wall('Maintenance back wall', 11.25, 8, 14)
    end_wall('Maintenance near wall', 8, 5.25, 11.25)
    end_wall('Maintenance far wall', 14, 5.25, 11.25)
    solid('Switch plinth', (10.45, 10.75, 0.48), (0.64, 0.82, 0.96), rib)
    box('Switch housing inlay', (10.10, 10.75, 0.70), (0.055, 0.43, 0.19), amber)
    box('Maintenance service conduit', (11.02, 10.75, 0.42), (0.16, 4.1, 0.14), rib)
    damaged_conduit(rib, etched, floor)
    for y in (9.3, 10.0, 11.5, 12.2):
        box('Maintenance conduit clamp', (10.93, y, 1.55), (0.09, 0.12, 0.27), etched)
    for x in (3.1, 4.4, 5.7, 7.0, 8.3, 9.6):
        box('Maintenance guide light', (x, 12.01, 0.018), (0.54, 0.12, 0.035), amber)

    shell('Gate passage', -2, 2, 15, 20)
    length_wall('Gate passage west wall', -2, 15, 20)
    length_wall('Gate passage east wall', 2, 15, 20)
    for side in [-1, 1]:
        box('Gate guide rail', (side * 1.92, 17.4, 2.35), (0.16, 0.48, 4.7), rib)
        box('Gate guide light', (side * 1.80, 17.0, 2.2), (0.08, 0.15, 2.9), cyan)
    box('Gate header', (0, 17.4, 4.48), (4.0, 0.52, 0.42), rib)

    shell('Archive', -5.5, 5.5, 20, 30)
    length_wall('Archive west wall', -5.5, 20, 30)
    length_wall('Archive east wall', 5.5, 20, 30)
    end_wall('Archive far wall', 30, -5.5, 5.5)
    for side in [-1, 1]:
        left, right = sorted((side * 2, side * 5.5))
        end_wall('Archive entry shoulder', 20, left, right)
        for y in (22.0, 25.0, 28.4):
            solid('Archive data cabinet', (side * 4.75, y, 1.12), (0.92, 1.28, 2.24), rib)
            for z in (1.28, 1.52, 1.76):
                box('Archive status slit', (side * 4.26, y, z), (0.065, 0.62, 0.065), cyan)
    solid('Survey log pedestal', (0, 27.30, 0.53), (1.36, 0.95, 1.06), rib)
    console = (1.77, 23.55)
    solid('Archive service console', (*console, 0.69), (1.26, 0.72, 1.38), rib)
    box(
        'Service console dark panel',
        (console[0], console[1] - 0.366, 0.93),
        (1.06, 0.04, 0.46),
        etched,
    )
    for x in (1.42, 1.62, 1.82):
        box('Service console indicator', (x, console[1] - 0.394, 1.02), (0.096, 0.02, 0.042), amber)
    box('Archive conduit from east wall', (4.52, 26.45, 0.125), (1.8, 0.24, 0.24), rib)
    crack = box('Dislodged conduit end', (3.61, 26.33, 0.083), (0.54, 0.26, 0.16), etched)
    crack.rotation_euler.z = -0.44
    box('Archive map backdrop', (0, 29.78, 2.65), (5.3, 0.21, 2.23), rib)
    landmarks = [
        (-1.95, 2.15),
        (-1.25, 2.48),
        (-0.52, 2.78),
        (0.31, 2.58),
        (1.05, 3.06),
        (1.85, 3.30),
    ]
    for x, z in landmarks:
        box('Survey route landmark', (x, 29.63, z), (0.18, 0.08, 0.18), cyan)
    for (x, z), (next_x, next_z) in pairwise(landmarks):
        path = box(
            'Survey route trace',
            ((x + next_x) / 2, 29.65, (z + next_z) / 2),
            (math.hypot(next_x - x, next_z - z), 0.05, 0.035),
            cyan,
        )
        path.rotation_euler.y = -math.atan2(next_z - z, next_x - x)

    for x, y, tint in [
        (-2.35, 3.8, cyan),
        (2.35, 3.8, cyan),
        (-5.0, 9.0, cyan),
        (-5.0, 13.1, amber),
        (10.99, 10.7, amber),
        (-5.23, 23.6, cyan),
        (5.23, 23.6, cyan),
        (0, 29.6, cyan),
    ]:
        box('Relay lamp housing', (x, y, 3.52), (0.35, 0.58, 0.9), rib)
        box('Relay lamp tube', (x, y - 0.16, 3.52), (0.38, 0.27, 0.69), tint)
    for x, y, z, pitch in [
        (-4.68, 7.5, 0.44, 0.2),
        (-4.95, 8.15, 0.62, -0.30),
        (4.75, 13.9, 0.45, -0.22),
        (5.0, 13.55, 0.61, 0.18),
    ]:
        crystal = cone('Ice along wall', (x, y, z), 0.27, z * 1.9, ice)
        crystal.rotation_euler.y = pitch

    save_export('old_relay')
    for obj in list(bpy.context.scene.objects):
        if obj.name not in collision:
            bpy.data.objects.remove(obj, do_unlink=True)
    save_export('old_relay_collision')


SOUTH_BASIN_MODELS = ['south_basin', 'south_basin_collision']


def south_basin_mesh(name, sections, materials, cap_start=True, cap_end=True):
    """Join cross sections ordered around the perimeter in Bevy X/Y/Z coordinates."""
    count = len(sections[0])
    vertices = [(x, -z, y) for section in sections for x, y, z in section]
    faces = []
    for index in range(len(sections) - 1):
        start = index * count
        for side in range(count):
            a, b = start + side, start + (side + 1) % count
            faces.extend([(a, a + count, b + count), (a, b + count, b)])
    if cap_start:
        faces.append(tuple(range(count)))
    if cap_end:
        faces.append(tuple(range(len(vertices) - 1, len(vertices) - count - 1, -1)))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    for mat in materials:
        mesh.materials.append(mat)
    return obj


def south_basin_exterior(ice, frost, rock, rng):
    sections = []
    # The inlet slips just under the existing shelf where its southern edge meets the basin.
    for z, y, left, right in [
        (27.3, -1.43, -20, 20),
        (30, -1.44, -21, 21),
        (41, -1.75, -26, 27),
        (51, -2.35, -29, 31),
        (62, -2.05, -27, 31),
        (74, -1.82, -24, 30),
        (84.05, -1.86, -16, 28),
    ]:
        sections.append(
            [
                (left, y - 0.2, z),
                (left * 0.53, y, z),
                (0, y - 0.19, z),
                (right * 0.53, y, z),
                (right, y - 0.18, z),
                (right, y - 3, z),
                (left, y - 3, z),
            ]
        )
    shelf = south_basin_mesh('South Basin shelf', sections, [ice, frost])
    for face in shelf.data.polygons:
        if face.index % 14 < 8 and rng.random() < 0.34:
            face.material_index = 1

    # The crest spans every ray from the settlement to the cave mouth.
    ridge_profiles = [
        (58, -6, 27, 6.0),
        (62, -9, 31, 11.0),
        (68, -10, 31, 12.5),
        (73, -8, 30, 10.5),
        (76, -2, 27, 5.5),
    ]
    ridge = south_basin_mesh(
        'South Basin blind ridge',
        [
            [
                (left, -3, z),
                (left + 1.5, height * 0.7, z),
                (left + 6, height, z),
                ((left + right) / 2 + 3, height + 0.8, z),
                (right - 3, height * 0.79, z),
                (right, -3, z),
            ]
            for z, left, right, height in ridge_profiles
        ],
        [rock, ice, frost],
    )
    for face in ridge.data.polygons:
        face.material_index = [0, 1, 0, 2, 1, 0][face.index % 6]

    solids = {shelf.name, ridge.name}
    for x, z, width, depth, height in [
        (-6, 43, 2.4, 3.1, 3.9),
        (-2, 48, 2.3, 4.7, 4.0),
        (2, 51.3, 2.0, 3.1, 2.7),
        (-23, 50, 4.1, 9.0, 4.9),
        (25, 45, 5.4, 8.2, 4.5),
        (-21, 66, 3.7, 7.0, 4.2),
        (4, 83, 8.0, 4.0, 5.9),
        (25, 83, 7.1, 4.4, 6.6),
    ]:
        rock_fin = ico('South Basin ice fin', (x, -1.3, -z), (width, depth, height), frost, 2)
        rock_fin.rotation_euler.y = rng.uniform(-0.4, 0.4)
        solids.add(rock_fin.name)
    return solids


def south_basin_tunnel(rock, ice, frost, rng):
    # (depth, center, half width, floor height, vault height), all in meters.
    profiles = [
        perimeter.CAVE_MOUTH,
        perimeter.CAVE_APPROACH,
        (94, 11, 3.6, -3.75, 5.1),
        (100, 13, 7, -5.50, 7.1),
        (104, 14, 12, -5.50, 8.2),
        (113, 14, 12, -5.50, 8.7),
        (117, 13, 4.5, -5.50, 5.8),
        (121, 12, 12, -5.50, 9.5),
        (132, 12, 12, -5.50, 9.4),
        (138, 14, 4.6, -5.50, 6.0),
        (142, 15, 12, -5.50, 10.6),
        (151, 14, 14, -5.50, 13.4),
        (158, 14, 11, -5.50, 11.2),
        (161, 14, 7, -5.50, 6.7),
    ]
    tunnel = south_basin_mesh(
        'Hushcap Caverns shell',
        [
            [(x + dx * w, floor + height * h, z) for dx, height in perimeter.TUNNEL_RING]
            for z, x, w, floor, h in profiles
        ],
        [rock, ice, frost],
        cap_start=False,
    )
    for face in tunnel.data.polygons:
        face.material_index = rng.choices([0, 1, 2], [6, 4, 1])[0]

    solids = {tunnel.name}
    for label, x, z, width, depth, height in [
        ('Entrance cover', 12.6, 103.2, 1.65, 1.18, 1.6),
        ('First chamber buttress', 17.6, 109.0, 1.8, 2.4, 3.7),
        ('Split chamber column', 12, 126.1, 4.2, 5.5, 7.3),
        ('West passage cover', 4.3, 129.4, 1.15, 1.65, 2.0),
        ('Gallery screen', 16.2, 143.0, 2.7, 2.4, 4.6),
        ('Gallery low cover', 10.8, 149.4, 1.65, 1.9, 1.8),
        ('Gallery vault pillar', 22.2, 153.4, 3.05, 4.0, 8.0),
    ]:
        formation = ico(
            label, (x, -z, -5.7 + height * 0.53), (width, depth, height * 0.67), rock, 2
        )
        formation.rotation_euler.y = rng.uniform(-0.23, 0.23)
        solids.add(formation.name)
    return solids


def south_basin_growth(ice, chalk, glow, rng):
    for x, z in [
        (7, 102),
        (23, 105),
        (4.3, 110),
        (20, 114),
        (2, 122),
        (22, 129),
        (8.5, 134),
        (5, 144),
        (24, 147),
        (4.5, 152),
        (20, 156),
        (12, 159),
    ]:
        for _ in range(5):
            px, pz = x + rng.uniform(-0.9, 0.9), -z + rng.uniform(-1.1, 1.1)
            height = rng.uniform(0.15, 0.65)
            radius = rng.uniform(0.12, 0.36)
            cone('Pale fungal stalk', (px, pz, -5.5 + height / 2), radius * 0.24, height, chalk)
            ico(
                'Phosphorescent cup',
                (px, pz, -5.5 + height),
                (radius, radius * 0.83, radius * 0.27),
                glow,
                2,
            )
            side = rng.choice((-1, 1))
            fungal_thread(
                'Mycelium on the floor',
                [
                    (px, pz, -5.47),
                    (px + side * 0.24, pz + 0.08, -5.47),
                    (px + side * 0.42, pz + 0.31, -5.47),
                    (px + side * 0.69, pz + 0.41, -5.47),
                ],
                0.028,
                chalk,
            )
        for _ in range(3):
            px, pz = x + rng.uniform(-1.2, 1.2), -z + rng.uniform(-1.3, 1.3)
            shard = cone('Ice needles', (px, pz, -5.31), rng.uniform(0.07, 0.17), 0.44, ice)
            shard.rotation_euler.y = rng.uniform(-0.45, 0.45)


def south_basin_guide_mushroom(shelf, chalk, beacon_glow, beacon_crown):
    """Place one tall bioluminescent mushroom beside the ridge bend, visible from Nivalis."""
    import bmesh

    bx, by = -11.5, -72.5
    lean_x, lean_y = -0.18, -0.08
    bpy.context.view_layer.update()
    inv = shelf.matrix_world.inverted()
    down = inv.to_3x3() @ Vector((0, 0, -1))

    def floor_z(x, y):
        hit, loc, _, _ = shelf.ray_cast(inv @ Vector((x, y, 10.0)), down)
        if not hit:
            raise RuntimeError(f'Guide mushroom point ({x:.2f}, {y:.2f}) missed South Basin shelf')
        return (shelf.matrix_world @ loc).z

    def revolved_mesh(name, rings, segments, materials, material_for_face):
        vertices = []
        for cx, cy, z, radius, wave_amp in rings:
            for index in range(segments):
                angle = math.tau * index / segments
                wave = (math.sin(angle * 7 + 0.5) * 0.65 + math.cos(angle * 11) * 0.35) * wave_amp
                r = radius + wave
                vertices.append(
                    (cx + math.cos(angle) * r, cy + math.sin(angle) * r, z + wave * 0.45)
                )
        faces = [tuple(range(segments))]
        for row in range(len(rings) - 1):
            for index in range(segments):
                nxt = (index + 1) % segments
                a = row * segments + index
                b = row * segments + nxt
                c = (row + 1) * segments + nxt
                d = (row + 1) * segments + index
                faces.append((a, d, c, b))
        faces.append(tuple(reversed(range(len(vertices) - segments, len(vertices)))))
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(vertices, [], faces)
        bm = bmesh.new()
        bm.from_mesh(mesh)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(mesh)
        bm.free()
        mesh.update()
        for mat in materials:
            mesh.materials.append(mat)
        for face in mesh.polygons[1:-1]:
            row, sector = divmod(face.index - 1, segments)
            face.material_index = material_for_face(row, sector)
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.collection.objects.link(obj)
        return obj

    gz = floor_z(bx, by)
    stalk_rings = [
        (bx + lean_x * t, by + lean_y * t, gz + h, r, 0.0)
        for h, r, t in [
            (-0.20, 0.64, 0.0),
            (0.02, 0.56, 0.0),
            (0.40, 0.40, 0.08),
            (1.15, 0.28, 0.34),
            (1.95, 0.25, 0.66),
            (2.60, 0.32, 0.90),
            (2.98, 0.48, 1.0),
        ]
    ]
    stalk = revolved_mesh(
        'South Basin solid Guide mushroom stalk',
        stalk_rings,
        14,
        [chalk, beacon_crown],
        lambda row, _: 1 if row >= len(stalk_rings) - 2 else 0,
    )

    cap_x, cap_y = bx + lean_x, by + lean_y
    cap_rings = [
        (cap_x, cap_y, gz + h, r, amp)
        for r, h, amp in [
            (0.08, 3.66, 0.0),
            (0.52, 3.56, 0.02),
            (1.04, 3.34, 0.05),
            (1.44, 3.04, 0.07),
            (1.62, 2.80, 0.08),
            (1.50, 2.66, 0.06),
            (0.94, 2.80, 0.02),
            (0.42, 2.70, 0.0),
        ]
    ]
    revolved_mesh(
        'Guide mushroom cap',
        cap_rings,
        24,
        [beacon_glow, beacon_crown],
        lambda row, sector: 0 if row >= 3 or sector % 3 == 0 else 1,
    )

    for index in range(14):
        angle = math.tau * index / 14
        c, s = math.cos(angle), math.sin(angle)
        fungal_thread(
            'Guide mushroom gill',
            [
                (cap_x + c * 0.40, cap_y + s * 0.40, gz + 2.70),
                (cap_x + c * 0.92, cap_y + s * 0.92, gz + 2.77),
                (cap_x + c * 1.46, cap_y + s * 1.46, gz + 2.68),
            ],
            0.036,
            beacon_glow,
        )

    for index in range(9):
        angle = math.tau * index / 9 + 0.22
        c, s = math.cos(angle), math.sin(angle)
        reach = 1.35 + (index % 3) * 0.26
        pts = [
            (bx + c * 0.42, by + s * 0.42, gz + 0.28),
            (bx + c * 0.76, by + s * 0.76, floor_z(bx + c * 0.76, by + s * 0.76) + 0.06),
            (
                bx + c * (reach * 0.78),
                by + s * (reach * 0.78),
                floor_z(bx + c * (reach * 0.78), by + s * (reach * 0.78)) + 0.038,
            ),
            (bx + c * reach, by + s * reach, floor_z(bx + c * reach, by + s * reach) + 0.024),
        ]
        fungal_thread('Guide mushroom root', pts, 0.058, chalk)

    return {stalk.name}


def south_basin():
    reset()
    rng = random.Random(47)
    ice = material('Blue graphite ice', (0.075, 0.13, 0.19), metal=0.25)
    frost = material('Layered silvery frost', (0.15, 0.24, 0.31), metal=0.22)
    rock = material('Violet basalt', (0.071, 0.068, 0.105), metal=0.08)
    chalk = material('Pale mycelium', (0.52, 0.62, 0.51), 0.12)
    glow = material('Fungal phosphor', (0.24, 0.86, 0.61), 2.4)
    beacon_glow = material('Guide fungal phosphor', (0.24, 0.92, 0.66), 7.5)
    beacon_crown = material('Guide fungal crown', (0.18, 0.72, 0.56), 3.4)
    solids = south_basin_exterior(ice, frost, rock, rng)
    solids.update(south_basin_tunnel(rock, ice, frost, rng))
    south_basin_growth(frost, chalk, glow, rng)
    solids.update(
        south_basin_guide_mushroom(
            bpy.data.objects['South Basin shelf'], chalk, beacon_glow, beacon_crown
        )
    )
    visual_name, collision_name = SOUTH_BASIN_MODELS
    save_export(visual_name)
    for obj in list(bpy.context.scene.objects):
        if obj.name not in solids:
            bpy.data.objects.remove(obj, do_unlink=True)
    save_export(collision_name)


def spear_assets():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_spear_animations(rig)
    save_export('plutonian')
    frame = attachment_frames()['spear_grip']
    for name in SPEAR_NAMES:
        spear_model(frame, name)
    practice_dummy()


def build_shortsword():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_sword_animations(rig)
    save_export('plutonian')
    shortsword_model()


def musket_model():
    reset()
    musket.model()
    # The editable model is already in grip space with the shot along Blender -Y.
    bpy.context.scene['equipment_bone'] = musket.GRIP_BONE
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{musket.NAME}.blend'))
    export_equipment(musket.NAME)


def build_musket_effects():
    reset()
    musket.slug()
    save_export(musket.SLUG)
    reset()
    musket.muzzle_flash()
    save_export(musket.FLASH)


def build_musket():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_musket_animations(rig)
    save_export('plutonian')
    musket_model()
    build_musket_effects()


def pistol_model():
    reset()
    scatter_pistol.model()
    # Match the shortsword wrist frame; both wrists have the same rest basis.
    rotation = sword_attachment_rotation()
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = rotation @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = SWORD_GRIPS[-1]
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{scatter_pistol.NAME}.blend'))
    export_equipment(scatter_pistol.NAME)


def build_pistol_shard():
    reset()
    scatter_pistol.shard()
    save_export(scatter_pistol.SHARD)


def build_pistol():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_pistol_animations(rig)
    save_export('plutonian')
    pistol_model()
    build_pistol_shard()


def shield_model():
    reset()
    carapace_shield.model()
    rotation = sword_attachment_rotation(1)
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = rotation @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = SWORD_GRIPS[1]
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{carapace_shield.NAME}.blend'))
    export_equipment(carapace_shield.NAME)


def build_shield():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_shield_animations(rig)
    save_export('plutonian')
    shield_model()


def build_staff():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_staff_animations(rig)
    save_export('plutonian')
    staff_model(attachment_frames()['spear_grip'])


def ilos_lantern_model(frame):
    reset()
    ilos_lantern.model()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = frame @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = ilos_lantern.MOUNT_BONE
    bpy.context.scene['equipment_item'] = ilos_lantern.NAME
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{ilos_lantern.NAME}.blend'))
    export_equipment(ilos_lantern.NAME)


def build_ilos_lantern_model():
    ilos_lantern_model(attachment_frames((ilos_lantern.MOUNT_BONE,))[ilos_lantern.MOUNT_BONE])


def build_ilos_lantern():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    ilos_lantern.add_mount(rig)
    save_export('plutonian')
    build_ilos_lantern_model()


def background_gear_model(name, spear_frame):
    reset()
    if name == background_gear.DAGGER:
        background_gear.dagger()
        transform, bone = sword_attachment_rotation(), SWORD_GRIPS[-1]
    elif name == background_gear.LONGSWORD:
        background_gear.longsword()
        transform, bone = sword_attachment_rotation(), SWORD_GRIPS[-1]
    elif name == background_gear.PICKAXE:
        background_gear.pickaxe()
        transform, bone = sword_attachment_rotation(), SWORD_GRIPS[-1]
    elif name == background_gear.HALBERD:
        background_gear.halberd(SPEAR_GRIP, SPEAR_HAND_SPACING)
        transform, bone = spear_frame, 'spear_grip'
    elif name == background_gear.HEAVY_SHIELD:
        background_gear.heavy_shield()
        transform, bone = sword_attachment_rotation(1), SWORD_GRIPS[1]
    elif name == background_gear.LIGHT_SHIELD:
        background_gear.light_shield()
        transform, bone = sword_attachment_rotation(1), SWORD_GRIPS[1]
    else:
        raise ValueError(f'Unknown background gear asset: {name}')
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        obj.matrix_world = transform @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = bone
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
    export_equipment(name)


def build_background_gear():
    spear_frame = attachment_frames()['spear_grip']
    for name in background_gear.NAMES:
        background_gear_model(name, spear_frame)


def background_armor_model(name, frames):
    reset()
    background_armor.BUILDERS[name]()
    bone = background_armor.BONES[name]
    bpy.context.view_layer.update()
    for obj in list(bpy.context.scene.objects):
        obj.matrix_world = frames[bone] @ obj.matrix_world
    bpy.context.scene['equipment_bone'] = bone
    bpy.context.scene['equipment_item'] = name
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
    export_equipment(name)


def build_background_armor(names=background_armor.NAMES):
    frames = attachment_frames(('spine', 'head'))
    for name in names:
        background_armor_model(name, frames)


def build_growths():
    frames = attachment_frames(('head',))
    for name in growths.NAMES:
        reset()
        growths.build(name, frames['head'])
        save_export(name)


def build_markings():
    frames = attachment_frames(('spine',))
    for name in markings.NAMES:
        reset()
        markings.build(name, frames['spine'])
        save_export(name)


def build_frontier_materials():
    frontier_materials.build_all(reset)


def build_bombs():
    bombs.build_all(reset)


def build_power_effects():
    for name, builder in [
        (powers.HEAL_GLOW, powers.heal_glow),
        (powers.BOLT, powers.crystal_bolt),
        (powers.BOLT_FLASH, powers.crystal_bolt_flash),
    ]:
        reset()
        builder()
        save_export(name)


def build_outward_powers():
    for name, builder in [
        (powers.RIME_BOLT, powers.rime_bolt),
        (powers.CRYSTAL_LANCE, powers.crystal_lance),
        (powers.FROST_PULSE, powers.frost_pulse),
    ]:
        reset()
        builder()
        save_export(name)


def build_powers():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_power_animations(rig)
    save_export('plutonian')
    build_power_effects()


def build_fists():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_fist_animations(rig)
    save_export('plutonian')


def build_pet_vellik():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_pet_vellik_animation(rig)
    save_export('plutonian')


def build_body_shapes():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    builds.add_builds(bpy.context.scene.objects)
    save_export('plutonian')


def build_locomotion():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_directional_walks(rig)
    add_spear_locomotion(rig, DIRECTIONAL_WALKS)
    add_staff_locomotion(rig, DIRECTIONAL_WALKS)
    add_sword_locomotion(rig, DIRECTIONAL_WALKS)
    add_fist_locomotion(rig, DIRECTIONAL_WALKS)
    save_export('plutonian')


def build_crossing_and_perimeter():
    rebuild_perimeter()
    build_crossing()


def build_outpost():
    world()
    collision_from_world()
    # Only the visual scene receives the high-detail surfaces and packed maps.
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost.blend'))
    facets.outpost()
    firmament.sky()
    firmament.charon()
    firmament.outpost_ice()
    save_export('outpost')


def build_grounded_sources():
    # Repair existing sources without replacing authored meshes or materials.
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost.blend'))
    changes = ground_outpost()
    # Frost and wear follow what stands on the ice, so lay it again.
    firmament.outpost_ice()
    save_export('outpost')
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/outpost_collision.blend'))
    for obj in bpy.context.scene.objects:
        if obj.name in changes:
            matrix = obj.matrix_world.copy()
            matrix.translation.z += changes[obj.name]
            obj.matrix_world = matrix
    bpy.context.view_layer.update()
    save_export('outpost_collision')


def export_plutonian_death():
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.file_preview_type = 'NONE'
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    add_plutonian_death(rig)
    save_export('plutonian')


def build_hushcap_group():
    hushcap()
    mycelium()


def build_gullet_moth_group():
    reset()
    gullet_moth.build()
    save_export('gullet_moth')
    reset()
    gullet_moth.build_membrane_pickup()


def build_centiworm_group():
    reset()
    centiworm.build()
    reset()
    centiworm.build_chitin_pickup()


def build_broodmother():
    reset()
    broodmother.build()


def build_sawjaw():
    reset()
    sawjaw.build()
    save_export('sawjaw')


def build_charger_roach():
    reset()
    roach_variants.build_charger_roach()
    save_export('charger_roach')


def build_spitter_roach():
    reset()
    roach_variants.build_spitter_roach()
    save_export('spitter_roach')


def build_worm_nest_interior():
    reset()
    solids = worm_nest_interior.build()
    save_export('worm_nest_interior')
    for obj in list(bpy.context.scene.objects):
        if obj.name not in solids:
            bpy.data.objects.remove(obj, do_unlink=True)
    save_export('worm_nest_interior_collision')


def build_inn_cellar():
    reset()
    solids = inn_cellar.build()
    save_export('inn_cellar')
    for obj in list(bpy.context.scene.objects):
        if obj.name not in solids:
            bpy.data.objects.remove(obj, do_unlink=True)
    save_export('inn_cellar_collision')


def build_outdoor_area(*scenes):
    """Export each (name, builder) scene with the collision companion its builder names."""
    for name, builder in scenes:
        reset()
        solids = builder()
        save_export(name)
        for obj in list(bpy.context.scene.objects):
            if obj.name not in solids:
                bpy.data.objects.remove(obj, do_unlink=True)
        save_export(f'{name}_collision')


def build_clara_abbey():
    build_outdoor_area(
        ('clara_abbey', clara_abbey.build),
        ('clara_pass', clara_abbey.build_pass),
    )


def build_trapper_ridge():
    build_outdoor_area(
        ('trapper_ridge', trapper_ridge.build),
        ('trapper_pass', trapper_ridge.build_pass),
    )


@dataclass(frozen=True)
class AssetEntry:
    """One registry row: command wiring and the assets it builds or exports."""

    flag: str
    export_names: tuple[str, ...]
    builder: object | None
    export_only: bool = False
    export_selector: bool = False
    equipment: bool = False
    export_all: bool = True
    export_order: int | None = None
    rebuild_order: int | None = None
    rebuild_builder: object | None = None


# Export and rebuild orders are explicit because they differ. Character must
# precede equipment: equipment builders read attachment frames from plutonian.glb.
ASSET_REGISTRY = (
    AssetEntry(
        '--character',
        ('plutonian',),
        character,
        export_selector=True,
        export_order=0,
        rebuild_order=0,
    ),
    AssetEntry(
        '--build-outpost',
        ('outpost', 'outpost_collision'),
        build_outpost,
        export_order=1,
        rebuild_order=1,
    ),
    AssetEntry('--core', ('core',), core, export_order=3, rebuild_order=3),
    AssetEntry(
        '--items', ('battery', 'scrap', 'methane_pouch'), items, export_order=4, rebuild_order=4
    ),
    AssetEntry(
        '--power-manual',
        ('power_manual',),
        power_manual,
        export_selector=True,
        export_order=5,
        rebuild_order=18,
    ),
    AssetEntry('--boulder', ('large_boulder',), large_boulder, export_order=7, rebuild_order=6),
    AssetEntry(
        '--equipment',
        tuple(GEAR_NAMES),
        equipment,
        equipment=True,
        export_order=24,
        rebuild_order=7,
    ),
    AssetEntry(
        '--practice-dummy', ('practice_dummy',), practice_dummy, export_order=8, rebuild_order=8
    ),
    AssetEntry(
        '--worm', ('ice_worm',), ice_worm, export_selector=True, export_order=9, rebuild_order=9
    ),
    AssetEntry('--roach', ('relay_roach',), relay_roach, export_order=10, rebuild_order=10),
    AssetEntry(
        '--hushcap',
        ('hushcap', 'mycelium'),
        build_hushcap_group,
        export_selector=True,
        export_order=11,
        rebuild_order=11,
    ),
    AssetEntry(
        '--gullet-moth',
        ('gullet_moth', 'gullet_membrane'),
        build_gullet_moth_group,
        export_selector=True,
        export_order=12,
        rebuild_order=21,
    ),
    AssetEntry(
        '--centiworm',
        ('centiworm', 'centiworm_chitin'),
        build_centiworm_group,
        export_selector=True,
        export_order=28,
        rebuild_order=22,
    ),
    AssetEntry(
        '--broodmother',
        ('broodmother',),
        build_broodmother,
        export_selector=True,
        export_order=29,
        rebuild_order=23,
    ),
    AssetEntry(
        '--sawjaw',
        ('sawjaw',),
        build_sawjaw,
        export_selector=True,
        export_order=30,
        rebuild_order=24,
    ),
    AssetEntry(
        '--charger-roach',
        ('charger_roach',),
        build_charger_roach,
        export_selector=True,
        export_order=32,
        rebuild_order=26,
    ),
    AssetEntry(
        '--spitter-roach',
        ('spitter_roach',),
        build_spitter_roach,
        export_selector=True,
        export_order=33,
        rebuild_order=27,
    ),
    AssetEntry(
        '--relay',
        ('old_relay', 'old_relay_collision'),
        old_relay,
        export_selector=True,
        export_order=13,
        rebuild_order=12,
    ),
    AssetEntry(
        '--south-basin',
        tuple(SOUTH_BASIN_MODELS),
        south_basin,
        export_selector=True,
        export_order=15,
        rebuild_order=13,
    ),
    AssetEntry(
        '--worm-nest-interior',
        ('worm_nest_interior', 'worm_nest_interior_collision'),
        build_worm_nest_interior,
        export_selector=True,
        export_order=16,
        rebuild_order=20,
    ),
    AssetEntry(
        '--inn-cellar',
        ('inn_cellar', 'inn_cellar_collision'),
        build_inn_cellar,
        export_selector=True,
        export_order=31,
        rebuild_order=25,
    ),
    AssetEntry(
        '--clara-abbey',
        ('clara_abbey', 'clara_abbey_collision', 'clara_pass', 'clara_pass_collision'),
        build_clara_abbey,
        export_selector=True,
        export_order=36,
        rebuild_order=30,
    ),
    AssetEntry(
        '--trapper-ridge',
        ('trapper_ridge', 'trapper_ridge_collision', 'trapper_pass', 'trapper_pass_collision'),
        build_trapper_ridge,
        export_selector=True,
        export_order=38,
        rebuild_order=32,
    ),
    AssetEntry(
        '--listening-flats',
        ('listening_flats', 'listening_flats_collision'),
        build_listening_flats,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--build-crossing',
        tuple(crossing.MODELS),
        build_crossing_and_perimeter,
        export_order=17,
        rebuild_order=14,
        rebuild_builder=build_crossing,
    ),
    AssetEntry('--meat', tuple(MEAT_NAMES), meat_pickups, export_order=22, rebuild_order=5),
    AssetEntry(
        '--tuber',
        ('tuber_plant',),
        tuber_plant,
        export_selector=True,
        export_order=23,
        rebuild_order=19,
    ),
    AssetEntry(
        '--methane-ice',
        ('methane_ice',),
        methane_ice,
        export_selector=True,
        export_order=36,
        rebuild_order=30,
    ),
    AssetEntry(
        '--ilos-lantern',
        (ilos_lantern.NAME,),
        build_ilos_lantern,
        equipment=True,
        export_selector=True,
        export_order=37,
        rebuild_order=31,
        rebuild_builder=build_ilos_lantern_model,
    ),
    AssetEntry(
        '--spear', ('plutonian', *SPEAR_NAMES, 'practice_dummy'), spear_assets, export_all=False
    ),
    AssetEntry(
        '--build-village', ('outpost', 'outpost_collision'), rebuild_village, export_all=False
    ),
    AssetEntry('--build-sky', ('outpost',), rebuild_sky, export_selector=True, export_all=False),
    AssetEntry('--build-ice', ('outpost', 'listening_flats'), rebuild_ice, export_all=False),
    AssetEntry(
        '--build-perimeter', ('outpost', 'outpost_collision'), rebuild_perimeter, export_all=False
    ),
    AssetEntry(
        '--build-worm-nest', ('outpost', 'outpost_collision'), rebuild_worm_nest, export_all=False
    ),
    AssetEntry(
        '--build-beacon-trail',
        ('outpost', 'outpost_collision'),
        rebuild_beacon_trail,
        export_all=False,
    ),
    AssetEntry(
        '--build-training-ground',
        ('outpost', 'outpost_collision'),
        rebuild_training_ground,
        export_all=False,
    ),
    AssetEntry('--build-wagon', ('crossing_wagon',), build_wagon, export_all=False),
    AssetEntry(
        '--shortsword',
        ('plutonian', SHORTSWORD_NAME),
        build_shortsword,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--musket',
        ('plutonian', musket.NAME, musket.SLUG, musket.FLASH),
        build_musket,
        export_selector=True,
        export_order=25,
        rebuild_order=15,
        rebuild_builder=build_musket_effects,
    ),
    AssetEntry(
        '--scatter-pistol',
        ('plutonian', scatter_pistol.NAME, scatter_pistol.SHARD),
        build_pistol,
        export_selector=True,
        export_order=26,
        rebuild_order=16,
        rebuild_builder=build_pistol_shard,
    ),
    AssetEntry(
        '--carapace-shield',
        ('plutonian', carapace_shield.NAME),
        build_shield,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--hushcap-staff',
        ('plutonian', STAFF_NAME),
        build_staff,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--background-gear',
        background_gear.NAMES,
        build_background_gear,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--clan-attire',
        background_armor.CLAN,
        lambda: build_background_armor(background_armor.CLAN),
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--background-armor',
        background_armor.NAMES,
        build_background_armor,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--growths',
        growths.NAMES,
        build_growths,
        export_selector=True,
        export_order=34,
        rebuild_order=28,
    ),
    AssetEntry(
        '--markings',
        markings.NAMES,
        build_markings,
        export_selector=True,
        export_order=35,
        rebuild_order=29,
    ),
    AssetEntry(
        '--frontier-materials',
        frontier_materials.NAMES,
        build_frontier_materials,
        export_selector=True,
        export_order=36,
        rebuild_order=30,
    ),
    AssetEntry(
        '--bombs',
        bombs.NAMES,
        build_bombs,
        export_selector=True,
        export_order=37,
        rebuild_order=31,
    ),
    AssetEntry(
        '--powers',
        ('plutonian', powers.HEAL_GLOW, powers.BOLT, powers.BOLT_FLASH),
        build_powers,
        export_selector=True,
        export_order=27,
        rebuild_order=17,
        rebuild_builder=build_power_effects,
    ),
    AssetEntry(
        '--outward-powers',
        (powers.RIME_BOLT, powers.CRYSTAL_LANCE, powers.FROST_PULSE),
        build_outward_powers,
        export_selector=True,
        export_order=36,
        rebuild_order=30,
    ),
    AssetEntry('--locomotion', ('plutonian',), build_locomotion, export_all=False),
    AssetEntry('--fists', ('plutonian',), build_fists, export_selector=True, export_all=False),
    AssetEntry(
        '--pet-vellik', ('plutonian',), build_pet_vellik, export_selector=True, export_all=False
    ),
    AssetEntry(
        '--body-shapes',
        ('plutonian',),
        build_body_shapes,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry('--pillars', ('outpost_collision',), add_pillar_collision, export_all=False),
    AssetEntry(
        '--ground', ('outpost', 'outpost_collision'), build_grounded_sources, export_all=False
    ),
    AssetEntry('--plutonian-death', ('plutonian',), None, export_only=True, export_all=False),
    # Export selectors preserve the historical --export subsets.
    AssetEntry(
        '--outpost',
        ('outpost', 'outpost_collision'),
        None,
        export_only=True,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--crossing',
        tuple(crossing.MODELS),
        None,
        export_only=True,
        export_selector=True,
        export_all=False,
    ),
    AssetEntry(
        '--wagon',
        ('crossing_wagon',),
        None,
        export_only=True,
        export_selector=True,
        export_all=False,
    ),
)


def script_flags():
    """Return every argument after Blender's separator, flags and bare words alike.

    Bare words count as arguments so a stray token cannot silently opt into a
    rebuild, and `--rebuild-all` can reject any mix with them.
    """
    args = sys.argv[sys.argv.index('--') + 1 :] if '--' in sys.argv else []
    return set(args)


USAGE = """\
Usage: blender --background -noaudio --factory-startup --python-exit-code 1 \\
  --python scripts/blender/assets.py -- [script arguments]

With no script arguments, or with -- --help, this prints usage and does nothing.

--list
    Print the registered asset flags, builder status, and export names.
--export [asset flag ...]
    Re-export edited .blend sources without regenerating them; append
    per-asset flags to export just those sources.
<asset flag>
    Rebuild one asset group, overwriting its sources and exports; see --list.
--rebuild-all
    Rebuild every registered asset in registry order. This overwrites the
    editable .blend sources under art/ as well as regenerating the GLB
    exports, so it must be the only script argument.
"""


def print_usage():
    print(USAGE, end='')


def list_assets():
    for entry in ASSET_REGISTRY:
        status = 'export-only' if entry.export_only else 'built'
        names = ', '.join(entry.export_names)
        print(f'{entry.flag}\t{status}\t{names}')


def export_names_for(flags):
    selectors = [entry for entry in ASSET_REGISTRY if entry.export_selector and entry.flag in flags]
    if selectors:
        return tuple(dict.fromkeys(name for entry in selectors for name in entry.export_names))
    ordered = sorted(
        (entry for entry in ASSET_REGISTRY if entry.export_all and entry.export_order is not None),
        key=lambda entry: entry.export_order,
    )
    return tuple(dict.fromkeys(name for entry in ordered for name in entry.export_names))


def rebuild_all():
    """Rebuild every registered asset in registry order, overwriting sources."""
    ordered = sorted(
        (entry for entry in ASSET_REGISTRY if entry.rebuild_order is not None),
        key=lambda entry: entry.rebuild_order,
    )
    for entry in ordered:
        builder = entry.rebuild_builder or entry.builder
        if builder is not None:
            builder()


def dispatch(flags):
    if not flags or flags == {'--help'}:
        print_usage()
        return False
    if flags == {'--list'}:
        list_assets()
        return True
    if '--rebuild-all' in flags:
        if len(flags) > 1:
            raise SystemExit(
                '--rebuild-all must be the only script argument: '
                f'{sorted(flags - {"--rebuild-all"})}'
            )
        rebuild_all()
        return True
    known = {'--export', '--list'} | {entry.flag for entry in ASSET_REGISTRY}
    unknown = sorted(flags - known)
    if unknown:
        raise SystemExit(f'Unknown asset flag: {unknown[0]}')
    if '--export' in flags:
        if '--plutonian-death' in flags:
            export_plutonian_death()
            return True
        equipment_names = {
            name for entry in ASSET_REGISTRY if entry.equipment for name in entry.export_names
        }
        for name in export_names_for(flags):
            bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art' / f'{name}.blend'))
            if name in equipment_names:
                export_equipment(name)
            else:
                export(name)
        return True
    selected = next(
        (
            entry
            for entry in ASSET_REGISTRY
            if entry.flag in flags and entry.builder is not None and not entry.export_only
        ),
        None,
    )
    if selected:
        selected.builder()
        return True
    raise SystemExit(f'Asset flag has no builder: {min(flags)}')


if dispatch(script_flags()):
    print('Exported Plutonian RPG assets')
