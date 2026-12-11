"""Build the Centiworm creature and Centiworm chitin pickup models and exports."""

import math

import bpy
from asset_helpers import cone, finish, ico, material, save_export
from mathutils import Matrix, Vector


def _skin(obj, rig, bone):
    group = obj.vertex_groups.new(name=bone)
    group.add(list(range(len(obj.data.vertices))), 1.0, 'REPLACE')
    obj.modifiers.new('Centiworm skeleton', 'ARMATURE').object = rig
    obj.parent = rig


def _key_pose(bone, offset, rotation, frame):
    """Key a world-space offset and rotation matrix onto a pose bone."""
    rest = bone.bone.matrix_local.to_3x3()
    bone.location = rest.inverted() @ offset
    bone.rotation_mode = 'XYZ'
    bone.rotation_euler = (rest.inverted() @ rotation @ rest).to_euler('XYZ')
    bone.keyframe_insert('location', frame=frame, group=bone.name)
    bone.keyframe_insert('rotation_euler', frame=frame, group=bone.name)


def _new_action(rig, name):
    previous = bpy.data.actions.get(name)
    if previous is not None:
        bpy.data.actions.remove(previous)
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    rig.animation_data.action = action
    return action


# Rig origin sits 0.42 m above the walkable floor (GROUND_OFFSET = 0.42).
# Blender -Y maps to Bevy +Z (forward). Six spine segments carry six leg pairs.
SPINE_SEGMENTS = [
    ('Head', -0.58, 0.05, (0.34, 0.30, 0.30)),
    ('Collar', -0.28, 0.03, (0.35, 0.25, 0.27)),
    ('Seg1', 0.00, 0.01, (0.33, 0.25, 0.25)),
    ('Seg2', 0.28, -0.01, (0.30, 0.25, 0.23)),
    ('Seg3', 0.55, -0.04, (0.26, 0.24, 0.20)),
    ('Tail', 0.80, -0.09, (0.18, 0.24, 0.15)),
]

LEG_ANCHORS = [
    ('Collar', -0.28, 0.01, 0.30, 0.62, True),
    ('Seg1', -0.03, 0.00, 0.29, 0.58, False),
    ('Seg1', 0.14, -0.01, 0.28, 0.58, False),
    ('Seg2', 0.32, -0.02, 0.26, 0.56, False),
    ('Seg3', 0.52, -0.05, 0.23, 0.52, False),
    ('Tail', 0.72, -0.08, 0.18, 0.44, False),
]


def _build_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'CentiwormRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    for name, y, z, _ in SPINE_SEGMENTS:
        bone = bones.new(name)
        bone.head = (0.0, y, z)
        bone.tail = (0.0, y, z + 0.22)

    for pair_idx, (parent_name, y, z, root_x, foot_x, raptorial) in enumerate(LEG_ANCHORS):
        for side, suffix in ((-1, 'R'), (1, 'L')):
            knee_x = root_x + (foot_x - root_x) * 0.58
            knee_z = z + (0.24 if raptorial else 0.19)
            knee_y = y - (0.08 if raptorial else 0.0)
            foot_y = y - (0.16 if raptorial else 0.02)

            femur = bones.new(f'Leg{pair_idx}{suffix}')
            femur.head = (side * root_x * 0.92, y, z)
            femur.tail = (side * knee_x, knee_y, knee_z)
            femur.parent = bones[parent_name]

            tibia = bones.new(f'Foot{pair_idx}{suffix}')
            tibia.head = femur.tail
            tibia.tail = (side * foot_x, foot_y, -0.42)
            tibia.parent = femur

    bpy.ops.object.mode_set(mode='OBJECT')
    return rig


def _build_body(rig, mats):
    shell, ridge, belly, leg_pale, mouth, dark, fang = mats
    for name, y, z, (width, length, height) in SPINE_SEGMENTS:
        _skin(ico(f'{name} shell', (0.0, y, z), (width, length, height), shell, 2), rig, name)
        _skin(
            ico(
                f'{name} plating',
                (0.0, y + 0.04, z + height * 0.50),
                (width * 0.88, length * 0.68, height * 0.52),
                ridge,
            ),
            rig,
            name,
        )
        _skin(
            ico(
                f'{name} underside',
                (0.0, y - 0.02, z - height * 0.44),
                (width * 0.64, length * 0.72, height * 0.50),
                belly,
            ),
            rig,
            name,
        )

    # Dorsal chitin crests heighten the multi-segment silhouette along the corridor.
    for name, y, z, (width, _, height) in SPINE_SEGMENTS[1:-1]:
        for side in (-1, 1):
            spur = cone(
                f'{name} crest {side}',
                (side * width * 0.58, y + 0.06, z + height * 0.46),
                0.052,
                0.18,
                ridge,
            )
            spur.rotation_euler = (-0.38, side * 0.52, 0.0)
            _skin(spur, rig, name)

    # Rear tail pincers give the silhouette a distinctly myriapod taper.
    for side, suffix in ((-1, 'R'), (1, 'L')):
        cercus = cone(
            f'Tail cercus {suffix}',
            (side * 0.10, 0.99, -0.08),
            0.038,
            0.28,
            leg_pale,
        )
        cercus.rotation_euler = (-math.pi * 0.5 - 0.08, 0.0, side * -0.32)
        _skin(cercus, rig, 'Tail')

    # Glowing mouth, dark cavity, and ringed fangs reused from WormPlugin's fade contract.
    _skin(ico('Recessed throat', (0.0, -0.845, 0.05), (0.20, 0.04, 0.185), dark, 2), rig, 'Head')
    _skin(
        ico('Inner mouth glow', (0.0, -0.882, 0.05), (0.098, 0.022, 0.092), mouth, 2), rig, 'Head'
    )
    bpy.ops.mesh.primitive_torus_add(
        major_segments=16,
        minor_segments=6,
        major_radius=0.19,
        minor_radius=0.04,
        location=(0.0, -0.884, 0.05),
        rotation=(math.pi * 0.5, 0.0, 0.0),
    )
    _skin(finish('Luminous jaws', mouth, (1.0, 1.0, 1.0)), rig, 'Head')
    for index in range(8):
        angle = index * math.tau / 8
        radial = Vector((math.cos(angle), 0.0, math.sin(angle)))
        tooth = cone(
            f'Tooth {index + 1}',
            Vector((0.0, -0.916, 0.05)) + radial * 0.168,
            0.036,
            0.135,
            fang,
        )
        tooth.rotation_euler = (
            (-radial + Vector((0.0, -0.38, 0.0))).to_track_quat('Z', 'Y').to_euler()
        )
        _skin(tooth, rig, 'Head')

    # Anterior sensory antennae sweeping forward around the jaws.
    for side, suffix in ((-1, 'R'), (1, 'L')):
        antenna = cone(
            f'Antenna {suffix}',
            (side * 0.20, -0.84, 0.18),
            0.024,
            0.36,
            leg_pale,
        )
        antenna.rotation_euler = (math.pi * 0.42, side * 0.24, side * 0.26)
        _skin(antenna, rig, 'Head')


def _limb(name, start, end, r_start, r_end, mat):
    p0 = Vector(start)
    p1 = Vector(end)
    delta = p1 - p0
    mid = (p0 + p1) * 0.5
    obj = cone(name, mid, r_start, delta.length, mat, top=r_end)
    obj.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()
    return obj


def _build_legs(rig, mats):
    shell, _, _, leg_pale, _, _, _ = mats
    for pair_idx, (_, y, z, root_x, foot_x, raptorial) in enumerate(LEG_ANCHORS):
        for side, suffix in ((-1, 'R'), (1, 'L')):
            knee_x = root_x + (foot_x - root_x) * 0.58
            knee_z = z + (0.24 if raptorial else 0.19)
            knee_y = y - (0.08 if raptorial else 0.0)
            foot_y = y - (0.16 if raptorial else 0.02)

            femur = _limb(
                f'Femur {pair_idx}{suffix}',
                (side * root_x * 0.92, y, z),
                (side * knee_x, knee_y, knee_z),
                0.058 if raptorial else 0.048,
                0.042 if raptorial else 0.036,
                shell,
            )
            _skin(femur, rig, f'Leg{pair_idx}{suffix}')

            tibia = _limb(
                f'Tibia {pair_idx}{suffix}',
                (side * knee_x, knee_y, knee_z),
                (side * foot_x, foot_y, -0.42),
                0.048 if raptorial else 0.038,
                0.016,
                leg_pale,
            )
            _skin(tibia, rig, f'Foot{pair_idx}{suffix}')

            # Bright joint cap accentuates the articulated insectoid silhouette in low light.
            cap = ico(
                f'Knee cap {pair_idx}{suffix}',
                (side * knee_x, knee_y, knee_z),
                (0.052, 0.046, 0.046),
                leg_pale,
            )
            _skin(cap, rig, f'Leg{pair_idx}{suffix}')


def _add_idle_and_skitter(rig):
    specs = [('CentiwormIdle', 96, False), ('CentiwormSkitter', 30, True)]
    for name, frames, moving in specs:
        _new_action(rig, name)
        for frame in range(frames + 1):
            phase = frame / frames * math.tau
            for seg_idx, (seg_name, _, _, _) in enumerate(SPINE_SEGMENTS):
                amp = 0.095 if moving else 0.022
                wave = math.sin(phase - seg_idx * 0.95)
                offset = Vector(
                    (
                        wave * amp,
                        0.0,
                        math.cos(phase * 2.0 - seg_idx) * (0.022 if moving else 0.008),
                    )
                )
                rot = Matrix.Rotation(wave * (0.18 if moving else 0.05), 3, 'Z')
                _key_pose(rig.pose.bones[seg_name], offset, rot, frame)

            for pair_idx in range(len(LEG_ANCHORS)):
                for side, suffix in ((-1, 'R'), (1, 'L')):
                    leg_phase = phase + pair_idx * 1.15 + (0.0 if side == 1 else math.pi)
                    swing = math.sin(leg_phase)
                    lift = max(0.0, math.cos(leg_phase))
                    yaw = swing * (0.64 if moving else 0.045)
                    roll = side * lift * (0.42 if moving else 0.03)
                    rot_femur = Matrix.Rotation(yaw, 3, 'Z') @ Matrix.Rotation(roll, 3, 'Y')
                    _key_pose(
                        rig.pose.bones[f'Leg{pair_idx}{suffix}'],
                        Vector((0.0, 0.0, 0.0)),
                        rot_femur,
                        frame,
                    )
                    rot_tibia = Matrix.Rotation(-side * lift * (0.34 if moving else 0.02), 3, 'Y')
                    _key_pose(
                        rig.pose.bones[f'Foot{pair_idx}{suffix}'],
                        Vector((0.0, 0.0, 0.0)),
                        rot_tibia,
                        frame,
                    )


def _add_attack(rig):
    # 60 frames @ 60 fps = 1.0 s (windup 0.35 s = frame 21, recovery 0.65 s = frames 22..60).
    _new_action(rig, 'CentiwormAttack')
    frames = 60
    for frame in range(frames + 1):
        if frame <= 16:
            t = math.sin((frame / 16.0) * math.pi * 0.5)
            rear, lunge, snap = t, -0.18 * t, 0.0
        elif frame <= 23:
            t = (frame - 16) / 7.0
            rear, lunge, snap = 1.0 - t * 1.15, -0.18 + 0.72 * t, math.sin(t * math.pi * 0.75)
        elif frame <= 39:
            t = (frame - 23) / 16.0
            rear, lunge, snap = -0.15 * (1.0 - t), 0.54 * (1.0 - t), 0.7 * (1.0 - t)
        else:
            t = (frame - 39) / 21.0
            rear, lunge, snap = 0.0, 0.04 * math.sin(t * math.pi), 0.0

        for seg_idx, (seg_name, _, _, _) in enumerate(SPINE_SEGMENTS):
            w = max(0.0, 1.0 - seg_idx * 0.22)
            offset = Vector((0.0, -lunge * w, (0.34 * rear - 0.06 * snap) * w))
            pitch = (0.58 * rear - 0.24 * snap) * w
            _key_pose(rig.pose.bones[seg_name], offset, Matrix.Rotation(-pitch, 3, 'X'), frame)

        # Splay front raptorial pairs outward and upward on rear, then slash shut on strike.
        for pair_idx in range(len(LEG_ANCHORS)):
            front_w = 1.0 if pair_idx == 0 else (0.65 if pair_idx == 1 else 0.15)
            for side, suffix in ((-1, 'R'), (1, 'L')):
                splay = side * (-0.68 * rear + 0.14 * snap) * front_w
                forward_rake = -side * (0.48 * rear - 0.60 * snap) * front_w
                rot_f = Matrix.Rotation(forward_rake, 3, 'Z') @ Matrix.Rotation(splay, 3, 'Y')
                _key_pose(
                    rig.pose.bones[f'Leg{pair_idx}{suffix}'], Vector((0.0, 0.0, 0.0)), rot_f, frame
                )
                rot_t = Matrix.Rotation(side * (-0.42 * rear + 0.26 * snap) * front_w, 3, 'Y')
                _key_pose(
                    rig.pose.bones[f'Foot{pair_idx}{suffix}'], Vector((0.0, 0.0, 0.0)), rot_t, frame
                )


def _add_death(rig):
    # 48 frames @ 60 fps = 0.8 s: body drops onto floor and curled legs go limp.
    _new_action(rig, 'CentiwormDeath')
    frames = 48
    for frame in range(frames + 1):
        t = frame / frames
        ease = t * t * (3.0 - 2.0 * t)
        for seg_idx, (seg_name, _, _, _) in enumerate(SPINE_SEGMENTS):
            offset = Vector((0.0, 0.0, -0.17 * ease * (1.0 - seg_idx * 0.07)))
            roll = (0.52 + seg_idx * 0.06) * ease
            _key_pose(rig.pose.bones[seg_name], offset, Matrix.Rotation(roll, 3, 'Y'), frame)

        for pair_idx in range(len(LEG_ANCHORS)):
            for side, suffix in ((-1, 'R'), (1, 'L')):
                curl = side * (-0.72 * ease)
                sweep = side * (0.30 + (pair_idx % 2) * 0.14) * ease
                rot_f = Matrix.Rotation(sweep, 3, 'Z') @ Matrix.Rotation(curl, 3, 'Y')
                _key_pose(
                    rig.pose.bones[f'Leg{pair_idx}{suffix}'], Vector((0.0, 0.0, 0.0)), rot_f, frame
                )
                _key_pose(
                    rig.pose.bones[f'Foot{pair_idx}{suffix}'],
                    Vector((0.0, 0.0, 0.0)),
                    Matrix.Rotation(side * 1.15 * ease, 3, 'Y'),
                    frame,
                )


def build():
    scene = bpy.context.scene
    scene.render.fps = 60
    mats = (
        material('Glacial chitin', (0.08, 0.22, 0.28), metal=0.18),
        material('Ice-crusted plates', (0.26, 0.50, 0.54)),
        material('Deep blue tissue', (0.04, 0.095, 0.14)),
        material('Pale leg chitin', (0.62, 0.78, 0.82)),
        material('Warm throat', (1.0, 0.25, 0.045), 4.0),
        material('Mouth cavity', (0.026, 0.012, 0.016)),
        material('Frost fangs', (0.70, 0.92, 0.94)),
    )
    rig = _build_rig()
    _build_body(rig, mats)
    _build_legs(rig, mats)

    rig.animation_data_create()
    _add_idle_and_skitter(rig)
    _add_attack(rig)
    _add_death(rig)

    rig.animation_data.action = None
    scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()
    save_export('centiworm')


def build_chitin_pickup():
    shell = material('Glacial chitin', (0.08, 0.22, 0.28), metal=0.18)
    ridge = material('Ice-crusted plates', (0.26, 0.50, 0.54))
    leg_pale = material('Pale leg chitin', (0.62, 0.78, 0.82))
    belly = material('Deep blue tissue', (0.04, 0.095, 0.14))

    # Base-origin (z >= 0) bundle of harvested pale-chitin plates fitting 0.62 x 0.60 x 0.62 m.
    ico('Chitin core', (0.0, 0.0, 0.065), (0.16, 0.15, 0.065), belly, 2)
    ico('Dorsal carapace', (0.0, 0.0, 0.105), (0.18, 0.17, 0.048), shell, 2)
    ico('Frost crest', (0.0, 0.02, 0.135), (0.12, 0.11, 0.032), ridge)
    for side in (-1, 1):
        for idx, y_off in enumerate((-0.09, 0.0, 0.09)):
            blade = cone(
                f'Harvested plate {side}_{idx}',
                (side * 0.145, y_off, 0.095),
                0.036,
                0.19,
                leg_pale,
                top=0.012,
            )
            blade.rotation_euler = (0.18 * (idx - 1), side * 1.12, side * 0.20)
    save_export('centiworm_chitin')
