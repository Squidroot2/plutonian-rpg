"""Build the Broodmother (Worm Queen) creature model, animations, and GLB export."""

import math

import bpy
from asset_helpers import cone, finish, ico, material, save_export
from mathutils import Matrix, Vector


def _skin(obj, rig, bone):
    group = obj.vertex_groups.new(name=bone)
    group.add(list(range(len(obj.data.vertices))), 1.0, 'REPLACE')
    obj.modifiers.new('Broodmother skeleton', 'ARMATURE').object = rig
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


# Rig origin sits 1.45 m above the chamber floor (GROUND_OFFSET = 1.45).
# Blender -Y maps to Bevy +Z (forward). The towering hood and gaping maw
# rise above a heavy floor-coiled body with amber brood seams.
SPINE_SEGMENTS = [
    ('Head', -1.55, 1.02, (1.02, 0.88, 1.02)),
    ('Hood', -0.78, 0.84, (1.34, 0.96, 1.24)),
    ('Thorax', 0.05, 0.14, (1.22, 0.96, 1.16)),
    ('Midbody', 0.92, -0.36, (1.10, 0.94, 1.04)),
    ('Hindbody', 1.78, -0.60, (0.92, 0.90, 0.84)),
    ('Tail', 2.58, -0.84, (0.64, 0.88, 0.60)),
]


def _build_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'BroodmotherRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    for name, y, z, _ in SPINE_SEGMENTS:
        bone = bones.new(name)
        bone.head = (0.0, y, z)
        bone.tail = (0.0, y, z + 0.45)

    for side, suffix in ((-1, 'R'), (1, 'L')):
        crest = bones.new(f'HoodCrest{suffix}')
        crest.head = (side * 0.72, -0.75, 0.96)
        crest.tail = (side * 1.45, -0.60, 1.68)
        crest.parent = bones['Hood']

    bpy.ops.object.mode_set(mode='OBJECT')
    return rig


def _build_body(rig, mats):
    shell, ridge, belly, mouth, dark, fang, amber = mats
    for name, y, z, (width, length, height) in SPINE_SEGMENTS:
        _skin(ico(f'{name} shell', (0.0, y, z), (width, length, height), shell, 2), rig, name)
        _skin(
            ico(
                f'{name} carapace',
                (0.0, y + 0.12, z + height * 0.56),
                (width * 0.92, length * 0.72, height * 0.56),
                ridge,
                2,
            ),
            rig,
            name,
        )
        # Keep underside plating grounded cleanly at floor height z = -1.45 without sinking below.
        belly_z = max(-1.45 + height * 0.34, z - height * 0.48)
        _skin(
            ico(
                f'{name} underside',
                (0.0, y - 0.06, belly_z),
                (width * 0.72, length * 0.78, height * 0.46),
                belly,
            ),
            rig,
            name,
        )

    # Dorsal chitin spires give the queen an unmistakable jagged silhouette from the bend.
    dorsal_spires = [
        ('Hood', 0.0, -0.58, 2.28, 0.20, 0.68, -0.28),
        ('Thorax', -0.42, 0.14, 1.42, 0.17, 0.62, -0.35),
        ('Thorax', 0.42, 0.14, 1.42, 0.17, 0.62, -0.35),
        ('Midbody', 0.0, 1.02, 0.78, 0.18, 0.56, -0.40),
        ('Hindbody', -0.34, 1.84, 0.32, 0.15, 0.48, -0.45),
        ('Hindbody', 0.34, 1.84, 0.32, 0.15, 0.48, -0.45),
    ]
    for idx, (seg_name, x, y, z, rad, depth, pitch) in enumerate(dorsal_spires, start=1):
        spire = cone(f'{seg_name} spire {idx}', (x, y, z), rad, depth, ridge)
        spire.rotation_euler = (pitch, -x * 0.25, 0.0)
        _skin(spire, rig, seg_name)

    # Flared articulated lateral hood shields framing her towering head and maw.
    for side, suffix in ((-1, 'R'), (1, 'L')):
        blade = cone(
            f'Hood flange {suffix}',
            (side * 1.24, -0.66, 1.26),
            0.34,
            1.42,
            shell,
            top=0.06,
        )
        blade.rotation_euler = (-0.22, side * 0.76, side * -0.18)
        _skin(blade, rig, f'HoodCrest{suffix}')

        fin = cone(
            f'Hood crest ridge {suffix}',
            (side * 1.38, -0.54, 1.62),
            0.22,
            0.98,
            ridge,
            top=0.04,
        )
        fin.rotation_euler = (-0.34, side * 0.58, 0.0)
        _skin(fin, rig, f'HoodCrest{suffix}')

        rib_spur = cone(
            f'Hood mandible spur {suffix}',
            (side * 1.12, -1.06, 0.76),
            0.16,
            0.78,
            fang,
            top=0.02,
        )
        rib_spur.rotation_euler = (math.pi * 0.46, side * 0.42, side * 0.22)
        _skin(rib_spur, rig, f'HoodCrest{suffix}')

    # Glowing amber resin nodes nestled along the brood flanks connect visually to the chamber rear.
    amber_nodes = [
        ('Thorax', -0.98, 0.20, 0.24, 0.24),
        ('Thorax', 0.98, 0.20, 0.24, 0.24),
        ('Midbody', -0.88, 1.02, -0.26, 0.22),
        ('Midbody', 0.88, 1.02, -0.26, 0.22),
        ('Hindbody', -0.70, 1.84, -0.52, 0.19),
        ('Hindbody', 0.70, 1.84, -0.52, 0.19),
    ]
    for idx, (seg_name, x, y, z, scale) in enumerate(amber_nodes, start=1):
        _skin(
            ico(f'Brood amber node {idx}', (x, y, z), (scale, scale * 1.35, scale * 0.9), amber),
            rig,
            seg_name,
        )

    # Heavy forked tail flukes resting cleanly on the chamber ice.
    for side, suffix in ((-1, 'R'), (1, 'L')):
        fluke = cone(
            f'Tail fluke {suffix}',
            (side * 0.34, 3.04, -0.96),
            0.18,
            0.96,
            ridge,
            top=0.03,
        )
        fluke.rotation_euler = (-math.pi * 0.5 - 0.12, 0.0, side * -0.34)
        _skin(fluke, rig, 'Tail')

    # Cavernous glowing maw sharing WormPlugin's 'Warm throat' / 'Mouth cavity' contract.
    _skin(ico('Recessed throat', (0.0, -2.23, 1.00), (0.62, 0.14, 0.60), dark, 2), rig, 'Head')
    _skin(ico('Inner mouth glow', (0.0, -2.29, 1.00), (0.24, 0.08, 0.23), mouth, 2), rig, 'Head')
    bpy.ops.mesh.primitive_torus_add(
        major_segments=20,
        minor_segments=8,
        major_radius=0.64,
        minor_radius=0.14,
        location=(0.0, -2.35, 1.00),
        rotation=(math.pi * 0.5, 0.0, 0.0),
    )
    _skin(finish('Luminous jaws', mouth, (1.0, 1.0, 1.0)), rig, 'Head')

    for index in range(10):
        angle = index * math.tau / 10
        radial = Vector((math.cos(angle), 0.0, math.sin(angle)))
        tooth = cone(
            f'Outer fang {index + 1}',
            Vector((0.0, -2.44, 1.00)) + radial * 0.58,
            0.11,
            0.44,
            fang,
            top=0.015,
        )
        tooth.rotation_euler = (
            (-radial + Vector((0.0, -0.45, 0.0))).to_track_quat('Z', 'Y').to_euler()
        )
        _skin(tooth, rig, 'Head')

    for index in range(6):
        angle = index * math.tau / 6 + 0.25
        radial = Vector((math.cos(angle), 0.0, math.sin(angle)))
        inner = cone(
            f'Inner fang {index + 1}',
            Vector((0.0, -2.38, 1.00)) + radial * 0.36,
            0.075,
            0.28,
            fang,
            top=0.01,
        )
        inner.rotation_euler = (
            (-radial * 0.65 + Vector((0.0, -0.75, 0.0))).to_track_quat('Z', 'Y').to_euler()
        )
        _skin(inner, rig, 'Head')

    for side, suffix in ((-1, 'R'), (1, 'L')):
        horn = cone(
            f'Crown horn {suffix}',
            (side * 0.54, -1.78, 1.88),
            0.11,
            0.64,
            fang,
            top=0.015,
        )
        horn.rotation_euler = (-0.52, side * 0.32, side * -0.18)
        _skin(horn, rig, 'Head')


def _add_idle_and_shift(rig):
    specs = [('BroodmotherIdle', 144, False), ('BroodmotherShift', 72, True)]
    for name, frames, moving in specs:
        _new_action(rig, name)
        for frame in range(frames + 1):
            phase = frame / frames * math.tau
            for seg_idx, (seg_name, _, _, _) in enumerate(SPINE_SEGMENTS):
                amp_x = 0.22 if moving else 0.075
                amp_z = 0.08 if seg_idx < 2 else 0.025
                wave = math.sin(phase - seg_idx * 0.72)
                offset = Vector(
                    (
                        wave * amp_x,
                        math.sin(phase * 2.0) * 0.03,
                        math.cos(phase - seg_idx * 0.5) * amp_z,
                    )
                )
                yaw = wave * (0.14 if moving else 0.05)
                pitch = math.cos(phase) * (0.04 if seg_idx < 2 else 0.01)
                rot = Matrix.Rotation(yaw, 3, 'Z') @ Matrix.Rotation(pitch, 3, 'X')
                _key_pose(rig.pose.bones[seg_name], offset, rot, frame)

            flare = math.sin(phase) * (0.14 if moving else 0.07)
            for side, suffix in ((-1, 'R'), (1, 'L')):
                rot = Matrix.Rotation(side * flare, 3, 'Y') @ Matrix.Rotation(
                    -side * flare * 0.4, 3, 'Z'
                )
                _key_pose(rig.pose.bones[f'HoodCrest{suffix}'], Vector((0.0, 0.0, 0.0)), rot, frame)


def _add_slam(rig):
    # 198 frames @ 60 fps = 3.30 s (windup 1.25 s = frame 75, recovery 2.05 s = frames 76..198).
    _new_action(rig, 'BroodmotherSlam')
    frames = 198
    for frame in range(frames + 1):
        if frame <= 58:
            t = math.sin((frame / 58.0) * math.pi * 0.5)
            rear, slam, flare = t, 0.0, t
        elif frame <= 75:
            t = (frame - 58) / 17.0
            ease = t * t * (3.0 - 2.0 * t)
            rear, slam, flare = 1.0 - ease * 1.15, ease, 1.0 - ease * 1.1
        elif frame <= 156:
            t = (frame - 75) / 81.0
            breathe = math.sin(t * math.pi * 2.0) * 0.04
            rear, slam, flare = -0.15 * (1.0 - t * 0.25), 1.0 - t * 0.12 + breathe, -0.1
        else:
            t = (frame - 156) / 42.0
            ease = t * t * (3.0 - 2.0 * t)
            rear, slam, flare = -0.11 * (1.0 - ease), 0.88 * (1.0 - ease), -0.1 * (1.0 - ease)

        for seg_idx, (seg_name, _, _, _) in enumerate(SPINE_SEGMENTS):
            w = max(0.0, 1.0 - seg_idx * 0.24)
            fwd = (-0.42 * rear + 1.12 * slam) * w
            lift = (1.35 * rear - 1.12 * slam) * w
            pitch = (0.52 * rear - 0.38 * slam) * w
            _key_pose(
                rig.pose.bones[seg_name],
                Vector((0.0, -fwd, lift)),
                Matrix.Rotation(-pitch, 3, 'X'),
                frame,
            )

        for side, suffix in ((-1, 'R'), (1, 'L')):
            rot = Matrix.Rotation(side * (-0.36 * flare + 0.16 * slam), 3, 'Y') @ Matrix.Rotation(
                side * (0.28 * flare), 3, 'Z'
            )
            _key_pose(rig.pose.bones[f'HoodCrest{suffix}'], Vector((0.0, 0.0, 0.0)), rot, frame)


def _add_death(rig):
    # 90 frames @ 60 fps = 1.50 s: queen shudders, rolls onto her side, and settles on the chamber floor.
    _new_action(rig, 'BroodmotherDeath')
    frames = 90
    for frame in range(frames + 1):
        t = frame / frames
        ease = t * t * (3.0 - 2.0 * t)
        shudder = math.sin(t * math.tau * 2.0) * (1.0 - t) * 0.18
        for seg_idx, (seg_name, _, z, (_, _, height)) in enumerate(SPINE_SEGMENTS):
            min_drop = (-1.45 + height * 0.56) - z
            drop = min_drop * ease * max(0.35, 1.0 - seg_idx * 0.11)
            roll = (0.92 + seg_idx * 0.10) * ease + shudder * 0.45
            yaw = shudder * (0.22 - seg_idx * 0.03)
            rot = Matrix.Rotation(roll, 3, 'Y') @ Matrix.Rotation(yaw, 3, 'Z')
            _key_pose(rig.pose.bones[seg_name], Vector((0.28 * ease, 0.0, drop)), rot, frame)

        for side, suffix in ((-1, 'R'), (1, 'L')):
            rot = Matrix.Rotation(side * 0.35 * ease, 3, 'Y')
            _key_pose(rig.pose.bones[f'HoodCrest{suffix}'], Vector((0.0, 0.0, 0.0)), rot, frame)


def build():
    scene = bpy.context.scene
    scene.render.fps = 60
    mats = (
        material('Glacial chitin', (0.08, 0.21, 0.27), metal=0.20),
        material('Ice-crusted plates', (0.28, 0.52, 0.56)),
        material('Deep blue tissue', (0.04, 0.09, 0.14)),
        material('Warm throat', (1.0, 0.26, 0.045), 4.5),
        material('Mouth cavity', (0.024, 0.010, 0.015)),
        material('Frost fangs', (0.74, 0.94, 0.96)),
        material('Brood amber resin', (0.95, 0.44, 0.12), 1.8),
    )
    rig = _build_rig()
    _build_body(rig, mats)

    rig.animation_data_create()
    _add_idle_and_shift(rig)
    _add_slam(rig)
    _add_death(rig)

    rig.animation_data.action = None
    scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()
    save_export('broodmother')
