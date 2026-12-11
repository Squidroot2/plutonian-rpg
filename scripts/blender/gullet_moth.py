"""Build the Gullet Moth flying ice-worm caste model and its four animation clips."""

import math

import bmesh
import bpy
from asset_helpers import cone, finish, ico, material, save_export
from mathutils import Matrix, Vector


def _skin(obj, rig, bone):
    group = obj.vertex_groups.new(name=bone)
    group.add(list(range(len(obj.data.vertices))), 1.0, 'REPLACE')
    obj.modifiers.new('Gullet moth skeleton', 'ARMATURE').object = rig
    obj.parent = rig


def _faceted_panel(name, outline_xy, thickness, mat):
    """Extrude a 3D faceted wing panel from ordered (x, y, z) outline points."""
    half = thickness * 0.5
    top = [(x, y, z + half) for x, y, z in outline_xy]
    bot = [(x, y, z - half) for x, y, z in outline_xy]
    count = len(outline_xy)
    vertices = top + bot
    faces = [tuple(range(count)), tuple(reversed(range(count, 2 * count)))]
    for i in range(count):
        nxt = (i + 1) % count
        faces.append((i, nxt, count + nxt, count + i))
    mesh_data = bpy.data.meshes.new(name)
    mesh_data.from_pydata(vertices, [], faces)
    bm = bmesh.new()
    bm.from_mesh(mesh_data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_data)
    bm.free()
    mesh_data.update()
    mesh_data.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh_data)
    bpy.context.collection.objects.link(obj)
    return obj


def _spar(name, start, end, radius_start, radius_end, mat):
    """Build a tapered chitin wing rib connecting two 3D points."""
    p0 = Vector(start)
    p1 = Vector(end)
    delta = p1 - p0
    mid = (p0 + p1) * 0.5
    obj = cone(name, mid, radius_start, delta.length, mat, top=radius_end)
    obj.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()
    return obj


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


def _build_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'GulletMothRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    specs = [
        ('Root', (0.0, 0.0, 0.0), (0.0, 0.0, 0.25), None),
        ('Thorax', (0.0, 0.02, 0.02), (0.0, 0.02, 0.28), 'Root'),
        ('Gullet', (0.0, -0.34, 0.06), (0.0, -0.34, 0.30), 'Thorax'),
        ('Abdomen', (0.0, 0.40, -0.14), (0.0, 0.40, 0.10), 'Thorax'),
    ]
    for side, suffix in ((-1, 'R'), (1, 'L')):
        specs.extend(
            [
                (
                    f'WingInner{suffix}',
                    (side * 0.28, -0.02, 0.14),
                    (side * 0.78, 0.04, 0.26),
                    'Thorax',
                ),
                (
                    f'WingOuter{suffix}',
                    (side * 0.78, 0.04, 0.26),
                    (side * 1.26, 0.12, 0.34),
                    f'WingInner{suffix}',
                ),
                (
                    f'HindWing{suffix}',
                    (side * 0.24, 0.24, 0.04),
                    (side * 0.72, 0.44, -0.06),
                    'Thorax',
                ),
            ]
        )

    for name, head, tail, parent in specs:
        bone = bones.new(name)
        bone.head = head
        bone.tail = tail
        if parent is not None:
            bone.parent = bones[parent]
    bpy.ops.object.mode_set(mode='OBJECT')
    return rig


def _build_torso(rig, mats):
    shell, ridge, belly, mouth, dark, fang, _ = mats
    # Truncated, swollen worm segments: forward is Blender -Y, origin is hover torso center.
    segments = [
        ('Gullet', -0.34, 0.06, (0.38, 0.34, 0.38)),
        ('Thorax', 0.02, 0.02, (0.38, 0.36, 0.36)),
        ('Abdomen', 0.40, -0.14, (0.28, 0.34, 0.25)),
    ]
    for name, y, z, (width, length, height) in segments:
        _skin(ico(f'{name} shell', (0.0, y, z), (width, length, height), shell, 2), rig, name)
        _skin(
            ico(
                f'{name} plating',
                (0.0, y + 0.05, z + height * 0.47),
                (width * 0.84, length * 0.64, height * 0.58),
                ridge,
            ),
            rig,
            name,
        )
        _skin(
            ico(
                f'{name} underside',
                (0.0, y - 0.04, z - height * 0.44),
                (width * 0.66, length * 0.76, height * 0.56),
                belly,
            ),
            rig,
            name,
        )

    # Tapered curled tail stub on Abdomen.
    _skin(ico('Tail stub', (0.0, 0.68, -0.26), (0.16, 0.22, 0.15), shell, 2), rig, 'Abdomen')
    _skin(
        ico('Tail plating', (0.0, 0.70, -0.18), (0.13, 0.15, 0.10), ridge),
        rig,
        'Abdomen',
    )

    # Gaping anterior gullet: split cheek flaps, dark cavity, glowing Warm throat & jaws, fangs.
    for side, suffix in ((-1, 'R'), (1, 'L')):
        flap = ico(
            f'Cheek flap {suffix}',
            (side * 0.26, -0.54, 0.06),
            (0.11, 0.20, 0.26),
            ridge,
        )
        flap.rotation_euler = (0.0, side * 0.22, side * -0.28)
        _skin(flap, rig, 'Gullet')

    _skin(ico('Recessed throat', (0.0, -0.64, 0.06), (0.27, 0.055, 0.25), dark, 2), rig, 'Gullet')
    _skin(
        ico('Inner mouth glow', (0.0, -0.678, 0.06), (0.135, 0.028, 0.125), mouth, 2),
        rig,
        'Gullet',
    )
    bpy.ops.mesh.primitive_torus_add(
        major_segments=16,
        minor_segments=6,
        major_radius=0.25,
        minor_radius=0.052,
        location=(0.0, -0.682, 0.06),
        rotation=(math.pi * 0.5, 0.0, 0.0),
    )
    _skin(finish('Luminous jaws', mouth, (1.0, 1.0, 1.0)), rig, 'Gullet')

    fang_count = 10
    for index in range(fang_count):
        angle = index * math.tau / fang_count
        radial = Vector((math.cos(angle), 0.0, math.sin(angle)))
        tooth = cone(
            f'Gullet fang {index + 1}',
            Vector((0.0, -0.725, 0.06)) + radial * 0.224,
            0.042,
            0.145,
            fang,
        )
        tooth.rotation_euler = (
            (-radial + Vector((0.0, -0.36, 0.0))).to_track_quat('Z', 'Y').to_euler()
        )
        _skin(tooth, rig, 'Gullet')


def _build_wings(rig, mats):
    shell, ridge, _, _, _, _, membrane = mats
    for side, suffix in ((-1, 'R'), (1, 'L')):
        # Inner forewing panel + leading chitin spar + radial strut.
        inner_outline = [
            (side * 0.28, -0.14, 0.16),
            (side * 0.80, -0.08, 0.27),
            (side * 0.78, 0.36, 0.16),
            (side * 0.54, 0.28, 0.12),
            (side * 0.44, 0.42, 0.10),
            (side * 0.26, 0.24, 0.10),
        ]
        _skin(
            _faceted_panel(f'Forewing inner {suffix}', inner_outline, 0.045, membrane),
            rig,
            f'WingInner{suffix}',
        )
        _skin(
            _spar(
                f'Forewing leading spar {suffix}',
                (side * 0.27, -0.12, 0.17),
                (side * 0.80, -0.07, 0.28),
                0.065,
                0.042,
                shell,
            ),
            rig,
            f'WingInner{suffix}',
        )
        _skin(
            _spar(
                f'Forewing frost ridge {suffix}',
                (side * 0.32, -0.02, 0.18),
                (side * 0.76, 0.18, 0.22),
                0.036,
                0.020,
                ridge,
            ),
            rig,
            f'WingInner{suffix}',
        )

        # Outer ragged forewing blade + wingtip claw spar.
        outer_outline = [
            (side * 0.77, -0.09, 0.27),
            (side * 1.26, -0.02, 0.36),
            (side * 1.14, 0.22, 0.28),
            (side * 1.22, 0.40, 0.23),
            (side * 0.96, 0.34, 0.19),
            (side * 0.88, 0.50, 0.15),
            (side * 0.76, 0.34, 0.16),
        ]
        _skin(
            _faceted_panel(f'Forewing outer {suffix}', outer_outline, 0.038, membrane),
            rig,
            f'WingOuter{suffix}',
        )
        _skin(
            _spar(
                f'Forewing outer spar {suffix}',
                (side * 0.78, -0.07, 0.28),
                (side * 1.28, -0.01, 0.37),
                0.042,
                0.016,
                ridge,
            ),
            rig,
            f'WingOuter{suffix}',
        )
        _skin(
            _spar(
                f'Forewing rib {suffix}',
                (side * 0.78, 0.10, 0.24),
                (side * 1.19, 0.38, 0.22),
                0.028,
                0.012,
                shell,
            ),
            rig,
            f'WingOuter{suffix}',
        )

        # Tattered secondary hindwing lobe.
        hind_outline = [
            (side * 0.22, 0.18, 0.05),
            (side * 0.68, 0.32, -0.03),
            (side * 0.74, 0.58, -0.09),
            (side * 0.52, 0.54, -0.10),
            (side * 0.44, 0.70, -0.13),
            (side * 0.22, 0.50, -0.08),
        ]
        _skin(
            _faceted_panel(f'Hindwing {suffix}', hind_outline, 0.032, membrane),
            rig,
            f'HindWing{suffix}',
        )
        _skin(
            _spar(
                f'Hindwing spar {suffix}',
                (side * 0.23, 0.20, 0.05),
                (side * 0.72, 0.55, -0.08),
                0.036,
                0.014,
                shell,
            ),
            rig,
            f'HindWing{suffix}',
        )


def _smoothstep(t):
    u = max(0.0, min(1.0, t))
    return u * u * (3.0 - 2.0 * u)


def _pose_wings(rig, frame, inner_l, inner_r, outer_l, outer_r, hind_l, hind_r):
    for suffix, inner, outer, hind, sign in (
        ('L', inner_l, outer_l, hind_l, 1.0),
        ('R', inner_r, outer_r, hind_r, -1.0),
    ):
        # Flap around world Y (roll); negative angles lift both wings upward,
        # positive angles sweep them down.
        inner_rot = Matrix.Rotation(sign * inner, 3, 'Y')
        outer_rot = Matrix.Rotation(sign * outer, 3, 'Y')
        hind_rot = Matrix.Rotation(sign * hind, 3, 'Y')
        _key_pose(rig.pose.bones[f'WingInner{suffix}'], Vector((0.0, 0.0, 0.0)), inner_rot, frame)
        _key_pose(rig.pose.bones[f'WingOuter{suffix}'], Vector((0.0, 0.0, 0.0)), outer_rot, frame)
        _key_pose(rig.pose.bones[f'HindWing{suffix}'], Vector((0.0, 0.0, 0.0)), hind_rot, frame)


def _animate_idle_and_flight(rig):
    for name, frames, bob_z, weave_x, bank, beat, speed_tilt in (
        ('MothIdle', 96, 0.085, 0.025, 0.04, 0.34, 0.06),
        ('MothFlight', 48, 0.10, 0.16, 0.24, 0.56, -0.18),
    ):
        _new_action(rig, name)
        for frame in range(frames + 1):
            phase = frame / frames * math.tau
            z_bob = math.sin(phase) * bob_z
            x_weave = math.sin(phase * 0.5 if name == 'MothIdle' else phase) * weave_x
            roll = -math.cos(phase) * bank
            yaw = math.sin(phase) * (0.14 if name == 'MothFlight' else 0.03)
            root_rot = (
                Matrix.Rotation(yaw, 3, 'Z')
                @ Matrix.Rotation(roll, 3, 'Y')
                @ Matrix.Rotation(speed_tilt, 3, 'X')
            )
            _key_pose(rig.pose.bones['Root'], Vector((x_weave, 0.0, z_bob)), root_rot, frame)
            _key_pose(
                rig.pose.bones['Thorax'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(math.sin(phase) * 0.06, 3, 'X'),
                frame,
            )
            _key_pose(
                rig.pose.bones['Gullet'],
                Vector((0.0, -0.02 * math.sin(phase * 2.0), 0.0)),
                Matrix.Rotation(math.sin(phase * 2.0) * 0.08, 3, 'X'),
                frame,
            )
            _key_pose(
                rig.pose.bones['Abdomen'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(-math.sin(phase) * 0.14, 3, 'X'),
                frame,
            )
            inner = math.sin(phase) * beat + 0.08
            outer = math.sin(phase - 0.85) * (beat * 0.65)
            hind = math.sin(phase - 1.1) * (beat * 0.72)
            _pose_wings(rig, frame, -inner, -inner, -outer, -outer, -hind, -hind)


def _animate_attack(rig):
    # 90 frames @ 60 fps = 1.500 s:
    # 0..36 windup (flare wide, rear back & pitch up to bare gullet)
    # 36..52 swoop-strike (snap wings down, dart forward along -Y)
    # 52..90 recovery hover (steadier, lower fatigued hover for melee counterplay)
    frames = 90
    _new_action(rig, 'MothAttack')
    for frame in range(frames + 1):
        if frame <= 36:
            t = _smoothstep(frame / 36.0)
            y_off = 0.34 * t
            z_off = 0.22 * t
            pitch = -0.34 * t  # nose up (-X in Blender pitches -Y nose toward +Z)
            wing_in = -0.72 * t
            wing_out = -0.38 * t
            wing_hind = -0.45 * t
            gullet_pitch = -0.18 * t
        elif frame <= 52:
            t = _smoothstep((frame - 36) / 16.0)
            y_off = 0.34 - 0.92 * t  # lunges to -0.58 m forward
            z_off = 0.22 - 0.36 * t  # swoops down to -0.14 m
            pitch = -0.34 + 0.60 * t  # snaps nose forward/down
            wing_in = -0.72 + 1.48 * t
            wing_out = -0.38 + 0.92 * t
            wing_hind = -0.45 + 0.95 * t
            gullet_pitch = -0.18 + 0.28 * t
        else:
            t = _smoothstep((frame - 52) / 38.0)
            # Settle smoothly back toward low neutral recovery hover (and close to 0 at end).
            fade_tail = 1.0 - _smoothstep((frame - 74) / 16.0)
            y_off = -0.58 * (1.0 - t)
            z_off = -0.14 * (1.0 - 0.7 * t) * fade_tail
            pitch = 0.26 * (1.0 - t)
            flutter = math.sin((frame - 52) / 38.0 * math.tau * 1.5) * 0.14 * fade_tail
            wing_in = 0.76 * (1.0 - t) + flutter
            wing_out = 0.54 * (1.0 - t) + flutter * 0.7
            wing_hind = 0.50 * (1.0 - t) + flutter * 0.5
            gullet_pitch = 0.10 * (1.0 - t)

        _key_pose(
            rig.pose.bones['Root'],
            Vector((0.0, y_off, z_off)),
            Matrix.Rotation(pitch, 3, 'X'),
            frame,
        )
        _key_pose(rig.pose.bones['Thorax'], Vector((0.0, 0.0, 0.0)), Matrix.Identity(3), frame)
        _key_pose(
            rig.pose.bones['Gullet'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(gullet_pitch, 3, 'X'),
            frame,
        )
        _key_pose(
            rig.pose.bones['Abdomen'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(-pitch * 0.45, 3, 'X'),
            frame,
        )
        _pose_wings(rig, frame, wing_in, wing_in, wing_out, wing_out, wing_hind, wing_hind)


def _animate_death(rig):
    # 54 frames @ 60 fps = 0.900 s: in-place collapse around the model origin so runtime (#444)
    # owns the ground-probed vertical drop from hover height (1.15 m) down to resting corpse
    # height (0.36 m above walkable floor), avoiding double-drops and floor clipping.
    frames = 54
    _new_action(rig, 'MothDeath')
    for frame in range(frames + 1):
        t = frame / frames
        crumple = _smoothstep(t)
        y_slide = -0.14 * crumple
        root_rot = (
            Matrix.Rotation(0.20 * crumple, 3, 'Y')
            @ Matrix.Rotation(0.05 * crumple, 3, 'X')
            @ Matrix.Rotation(0.22 * crumple, 3, 'Z')
        )
        _key_pose(rig.pose.bones['Root'], Vector((0.0, y_slide, 0.0)), root_rot, frame)
        _key_pose(
            rig.pose.bones['Thorax'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.05 * crumple, 3, 'X'),
            frame,
        )
        _key_pose(
            rig.pose.bones['Gullet'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.06 * crumple, 3, 'X'),
            frame,
        )
        _key_pose(
            rig.pose.bones['Abdomen'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(-0.20 * crumple, 3, 'X'),
            frame,
        )
        # Fold both left and right wings upward (negative angles in _pose_wings)
        # so neither wingtip dips below the floor plane when rolled onto the ground.
        _pose_wings(
            rig,
            frame,
            -0.92 * crumple,
            -0.68 * crumple,
            -0.52 * crumple,
            -0.44 * crumple,
            -0.62 * crumple,
            -0.48 * crumple,
        )


def _assert_death_floor_clearance(rig):
    """Verify the final MothDeath frame keeps all wings above the floor plane and torso grounded."""
    rig.animation_data.action = bpy.data.actions['MothDeath']
    bpy.context.scene.frame_set(54)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    all_min_z = math.inf
    wing_min_z = math.inf
    for obj in bpy.context.scene.objects:
        if obj.type != 'MESH':
            continue
        eval_obj = obj.evaluated_get(depsgraph)
        mesh = eval_obj.to_mesh()
        world = eval_obj.matrix_world
        min_z = min((world @ v.co).z for v in mesh.vertices)
        eval_obj.to_mesh_clear()
        all_min_z = min(all_min_z, min_z)
        if obj.name.startswith(('Forewing', 'Hindwing')):
            wing_min_z = min(wing_min_z, min_z)
    if wing_min_z <= -0.30:
        raise RuntimeError(f'MothDeath final frame wings dip too low: min_z={wing_min_z:.3f}')
    if not (-0.38 <= all_min_z <= -0.30):
        raise RuntimeError(f'MothDeath final frame body base out of range: min_z={all_min_z:.3f}')


def build():
    """Build the Gullet Moth armature, geometry, and animation actions in the active scene."""
    bpy.context.scene.render.fps = 60
    shell = material('Glacial chitin', (0.09, 0.25, 0.30), metal=0.16)
    ridge = material('Ice-crusted plates', (0.25, 0.49, 0.52))
    belly = material('Deep blue tissue', (0.045, 0.105, 0.15))
    mouth = material('Warm throat', (1.0, 0.25, 0.045), emission=4)
    dark = material('Mouth cavity', (0.026, 0.012, 0.016))
    fang = material('Frost fangs', (0.66, 0.9, 0.92))
    membrane = material('Wing hide', (0.12, 0.22, 0.29), metal=0.08)
    mats = (shell, ridge, belly, mouth, dark, fang, membrane)

    rig = _build_rig()
    _build_torso(rig, mats)
    _build_wings(rig, mats)

    rig.animation_data_create()
    _animate_idle_and_flight(rig)
    _animate_attack(rig)
    _animate_death(rig)
    _assert_death_floor_clearance(rig)

    rig.animation_data.action = None
    bpy.context.scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()


def build_membrane_pickup():
    """Build the base-origin Gullet Membrane wing-tissue pickup and save/export it."""
    shell = material('Glacial chitin', (0.09, 0.25, 0.30), metal=0.16)
    ridge = material('Ice-crusted plates', (0.25, 0.49, 0.52))
    belly = material('Deep blue tissue', (0.045, 0.105, 0.15))
    membrane = material('Wing hide', (0.12, 0.22, 0.29), metal=0.08)

    # Severed wing-root tissue anchoring the folded membrane bundle at the origin.
    ico('Membrane root tissue', (-0.02, -0.02, 0.045), (0.13, 0.11, 0.045), belly, 2)
    ico('Wing joint knuckle', (-0.05, -0.04, 0.085), (0.075, 0.065, 0.045), shell, 2)

    # Lower splayed ragged wing sheet resting on the floor (z >= 0).
    lower_wing = [
        (-0.25, -0.14, 0.022),
        (-0.04, -0.20, 0.052),
        (0.24, -0.10, 0.032),
        (0.26, 0.08, 0.020),
        (0.14, 0.06, 0.024),
        (0.19, 0.21, 0.020),
        (0.02, 0.16, 0.028),
        (-0.08, 0.23, 0.020),
        (-0.22, 0.11, 0.024),
    ]
    _faceted_panel('Lower wing membrane', lower_wing, 0.032, membrane)

    # Upper folded ragged wing flap pitched across the lower sheet for a bold silhouette.
    upper_wing = [
        (-0.22, -0.09, 0.065),
        (-0.02, -0.15, 0.155),
        (0.20, -0.04, 0.115),
        (0.22, 0.11, 0.068),
        (0.10, 0.08, 0.085),
        (0.11, 0.19, 0.052),
        (-0.06, 0.13, 0.075),
        (-0.18, 0.07, 0.055),
    ]
    _faceted_panel('Upper folded membrane', upper_wing, 0.028, membrane)

    # Leading chitin spars framing both wing edges.
    _spar('Lower leading spar', (-0.24, -0.13, 0.032), (0.23, -0.09, 0.042), 0.026, 0.015, shell)
    _spar('Upper leading spar', (-0.21, -0.08, 0.076), (-0.02, -0.15, 0.166), 0.028, 0.020, shell)
    _spar('Upper outer spar', (-0.02, -0.15, 0.166), (0.20, -0.04, 0.124), 0.020, 0.012, shell)

    # Frost-rimmed radial veins giving high-contrast readability in dark cavern lighting.
    _spar('Frost vein center', (-0.03, -0.13, 0.162), (0.09, 0.17, 0.062), 0.015, 0.008, ridge)
    _spar('Frost vein right', (0.04, -0.11, 0.150), (0.20, 0.10, 0.078), 0.014, 0.007, ridge)
    _spar('Frost vein left', (-0.07, -0.11, 0.145), (-0.16, 0.07, 0.066), 0.014, 0.007, ridge)
    _spar('Lower frost rim', (-0.20, 0.10, 0.036), (-0.07, 0.21, 0.030), 0.013, 0.008, ridge)

    # Center horizontally around the origin and ground cleanly on z = 0.
    bpy.context.view_layer.update()
    world_verts = [
        obj.matrix_world @ v.co
        for obj in bpy.context.scene.objects
        if obj.type == 'MESH'
        for v in obj.data.vertices
    ]
    mid_x = (min(v.x for v in world_verts) + max(v.x for v in world_verts)) * 0.5
    mid_y = (min(v.y for v in world_verts) + max(v.y for v in world_verts)) * 0.5
    min_z = min(v.z for v in world_verts)
    for obj in bpy.context.scene.objects:
        if obj.type == 'MESH':
            obj.location.x -= mid_x
            obj.location.y -= mid_y
            obj.location.z -= min_z
    bpy.context.view_layer.update()
    save_export('gullet_membrane')
