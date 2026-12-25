"""Build the Sawjaw beetle-bat creature model and its five animation clips."""

import math

import bmesh
import bpy
from asset_helpers import cone, finish, ico, material
from mathutils import Matrix, Vector

# Published geometry & anchor constants (Blender Z-up, -Y forward; glTF/Bevy Y-up, +Z forward).
ROOST_FOOT_ANCHOR_Z = 0.74
DEATH_GROUND_OFFSET = 0.36


def _skin(obj, rig, bone):
    group = obj.vertex_groups.new(name=bone)
    group.add(list(range(len(obj.data.vertices))), 1.0, 'REPLACE')
    obj.modifiers.new('Sawjaw skeleton', 'ARMATURE').object = rig
    obj.parent = rig


def _skin_weighted(obj, rig, vertex_weights):
    """Assign per-vertex bone weights: list of dicts {bone_name: weight}."""
    groups = {}
    for v_idx, weights in enumerate(vertex_weights):
        for bone_name, weight in weights.items():
            if weight <= 0.0:
                continue
            if bone_name not in groups:
                groups[bone_name] = obj.vertex_groups.new(name=bone_name)
            groups[bone_name].add([v_idx], weight, 'REPLACE')
    obj.modifiers.new('Sawjaw skeleton', 'ARMATURE').object = rig
    obj.parent = rig


def _spar(name, start, end, radius_start, radius_end, mat, vertices=6):
    """Build a tapered faceted chitin strut connecting two 3D points."""
    p0 = Vector(start)
    p1 = Vector(end)
    delta = p1 - p0
    mid = (p0 + p1) * 0.5
    bpy.ops.mesh.primitive_cone_add(
        vertices=vertices,
        radius1=radius_start,
        radius2=radius_end,
        depth=delta.length,
        location=mid,
    )
    obj = finish(name, mat, (1.0, 1.0, 1.0))
    obj.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()
    return obj


def _faceted_plate(name, vertices, faces, mat):
    """Create a faceted mesh object from explicit vertices and faces."""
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


def _smoothstep(t):
    u = max(0.0, min(1.0, t))
    return u * u * (3.0 - 2.0 * u)


def _lerp(a, b, t):
    return a + (b - a) * t


def _build_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'SawjawRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    specs = [
        ('Root', (0.0, 0.0, 0.0), (0.0, 0.0, 0.22), None),
        ('Thorax', (0.0, 0.02, 0.0), (0.0, 0.02, 0.24), 'Root'),
        ('Head', (0.0, -0.28, -0.01), (0.0, -0.46, -0.02), 'Thorax'),
        ('JawL', (0.12, -0.39, -0.05), (0.18, -0.66, -0.08), 'Head'),
        ('JawR', (-0.12, -0.39, -0.05), (-0.18, -0.66, -0.08), 'Head'),
        ('Abdomen', (0.0, 0.22, -0.04), (0.0, 0.48, -0.11), 'Thorax'),
    ]
    for side, suffix in ((-1, 'R'), (1, 'L')):
        specs.extend(
            [
                (
                    f'Leg{suffix}',
                    (side * 0.11, 0.38, -0.10),
                    (side * 0.12, 0.58, -0.16),
                    'Abdomen',
                ),
                (
                    f'Foot{suffix}',
                    (side * 0.12, 0.58, -0.16),
                    (side * 0.12, 0.72, -0.18),
                    f'Leg{suffix}',
                ),
                (
                    f'WingShoulder{suffix}',
                    (side * 0.22, -0.05, 0.07),
                    (side * 0.50, 0.06, 0.04),
                    'Thorax',
                ),
                (
                    f'WingForearm{suffix}',
                    (side * 0.50, 0.06, 0.04),
                    (side * 0.72, -0.16, 0.32),
                    f'WingShoulder{suffix}',
                ),
                (
                    f'WingHand{suffix}',
                    (side * 0.72, -0.16, 0.32),
                    (side * 1.42, 0.04, 0.10),
                    f'WingForearm{suffix}',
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


def _build_carapace_and_belly(rig, mats):
    shell, ridge, dark, belly, belly_seam, _, _, _, _ = mats

    # Core thorax body mass (flattened beetle torso).
    _skin(ico('Thorax core', (0.0, 0.02, -0.01), (0.28, 0.30, 0.19), dark, 2), rig, 'Thorax')

    # Paired arched emerald elytra (left & right carapace shells split by a crisp center seam).
    for side, suffix in ((-1, 'R'), (1, 'L')):
        elytron = ico(
            f'Elytron {suffix}',
            (side * 0.135, 0.06, 0.115),
            (0.185, 0.32, 0.135),
            shell,
            2,
        )
        elytron.rotation_euler = (-0.12, side * 0.28, side * -0.08)
        _skin(elytron, rig, 'Thorax')

        # Brighter emerald dorsal crest facet along the upper elytron edge.
        crest = ico(
            f'Elytron crest {suffix}',
            (side * 0.105, 0.04, 0.185),
            (0.115, 0.25, 0.068),
            ridge,
            1,
        )
        crest.rotation_euler = (-0.10, side * 0.20, side * -0.05)
        _skin(crest, rig, 'Thorax')

        # Layered angular shoulder armor plate (matches concept's faceted flank plates).
        shoulder_plate = ico(
            f'Shoulder plate {suffix}',
            (side * 0.25, -0.08, 0.03),
            (0.11, 0.16, 0.085),
            ridge,
            1,
        )
        shoulder_plate.rotation_euler = (0.14, side * 0.42, side * -0.22)
        _skin(shoulder_plate, rig, 'Thorax')

        # Lower lateral carapace skirt plate.
        flank_plate = ico(
            f'Flank plate {suffix}',
            (side * 0.23, 0.14, -0.03),
            (0.095, 0.17, 0.075),
            shell,
            1,
        )
        flank_plate.rotation_euler = (-0.18, side * 0.35, side * -0.14)
        _skin(flank_plate, rig, 'Thorax')

    # Broad pronotum shield bridging thorax to head.
    pronotum = ico('Pronotum shield', (0.0, -0.17, 0.11), (0.25, 0.16, 0.11), ridge, 2)
    pronotum.rotation_euler = (0.24, 0.0, 0.0)
    _skin(pronotum, rig, 'Thorax')

    # Segmented abdomen with overlapping dorsal plates and chevron olive-bronze belly sternites.
    abdomen_segments = [
        (0.24, -0.05, 0.21, 0.13, 0.15),
        (0.35, -0.08, 0.18, 0.12, 0.13),
        (0.45, -0.11, 0.14, 0.10, 0.105),
        (0.53, -0.13, 0.09, 0.08, 0.075),
    ]
    for idx, (y, z, w, length, h) in enumerate(abdomen_segments):
        # Upper emerald overlapping carapace ring.
        top_plate = ico(
            f'Abdomen dorsal {idx + 1}', (0.0, y, z + h * 0.35), (w, length, h * 0.65), shell, 1
        )
        top_plate.rotation_euler = (-0.22, 0.0, 0.0)
        _skin(top_plate, rig, 'Abdomen')

        # Segmented olive-bronze belly sternite plate (prominent in both flying and hanging poses).
        sternite = ico(
            f'Belly sternite {idx + 1}',
            (0.0, y - 0.02, z - h * 0.42),
            (w * 0.86, length * 0.84, h * 0.62),
            belly,
            1,
        )
        sternite.rotation_euler = (0.18, 0.0, 0.0)
        _skin(sternite, rig, 'Abdomen')

        # Dark seam collar between segments for crisp segmented reading.
        seam = ico(
            f'Belly seam {idx + 1}',
            (0.0, y + length * 0.36, z - h * 0.38),
            (w * 0.78, length * 0.35, h * 0.48),
            belly_seam,
            1,
        )
        _skin(seam, rig, 'Abdomen')

    # Chest sternite plates under Thorax so the segmented belly runs continuously up to the head.
    for idx, (y, z, w, length, h) in enumerate(
        [
            (-0.10, -0.14, 0.20, 0.12, 0.095),
            (0.06, -0.13, 0.23, 0.14, 0.105),
        ]
    ):
        chest_plate = ico(f'Chest sternite {idx + 1}', (0.0, y, z), (w, length, h), belly, 1)
        _skin(chest_plate, rig, 'Thorax')
        chest_seam = ico(
            f'Chest seam {idx + 1}',
            (0.0, y + 0.07, z + 0.01),
            (w * 0.88, length * 0.38, h * 0.75),
            belly_seam,
            1,
        )
        _skin(chest_seam, rig, 'Thorax')


def _build_head_and_jaws(rig, mats):
    shell, ridge, dark, _, _, _, eye, mandible, mandible_base = mats

    # Head capsule + angular emerald brow wedge overhanging the compound eyes.
    _skin(ico('Head core', (0.0, -0.32, -0.02), (0.19, 0.14, 0.12), dark, 2), rig, 'Head')
    brow = ico('Head brow plate', (0.0, -0.34, 0.06), (0.21, 0.17, 0.075), ridge, 1)
    brow.rotation_euler = (0.34, 0.0, 0.0)
    _skin(brow, rig, 'Head')

    # Pointed nose/rostrum crest projecting slightly forward between the eyes.
    rostrum = cone('Head rostrum', (0.0, -0.45, 0.03), 0.11, 0.16, ridge)
    rostrum.rotation_euler = (math.pi * 0.5 + 0.24, 0.0, 0.0)
    _skin(rostrum, rig, 'Head')

    # Glowing amber compound eyes: main outer cluster + smaller inner forward cluster per side.
    for side, suffix in ((-1, 'R'), (1, 'L')):
        main_eye = ico(
            f'Compound eye outer {suffix}',
            (side * 0.145, -0.35, -0.01),
            (0.068, 0.062, 0.062),
            eye,
            2,
        )
        _skin(main_eye, rig, 'Head')
        inner_eye = ico(
            f'Compound eye inner {suffix}',
            (side * 0.072, -0.425, -0.032),
            (0.044, 0.042, 0.042),
            eye,
            2,
        )
        _skin(inner_eye, rig, 'Head')

        # Pale serrated stag-beetle mandibles skinned to JawL / JawR.
        jaw_bone = f'Jaw{suffix}'
        collar = ico(
            f'Mandible base {suffix}',
            (side * 0.13, -0.40, -0.05),
            (0.058, 0.065, 0.055),
            mandible_base,
            1,
        )
        _skin(collar, rig, jaw_bone)

        # Curved pincer spine built from 4 bold faceted segments bowing out then curving in.
        arc_pts = [
            Vector((side * 0.135, -0.41, -0.05)),
            Vector((side * 0.245, -0.49, -0.065)),
            Vector((side * 0.275, -0.62, -0.085)),
            Vector((side * 0.210, -0.74, -0.105)),
            Vector((side * 0.065, -0.82, -0.120)),
        ]
        radii = [0.050, 0.046, 0.039, 0.028, 0.008]
        for seg_idx in range(len(arc_pts) - 1):
            seg_mat = mandible_base if seg_idx == 0 else mandible
            seg = _spar(
                f'Mandible arc {suffix} {seg_idx + 1}',
                arc_pts[seg_idx],
                arc_pts[seg_idx + 1],
                radii[seg_idx],
                radii[seg_idx + 1],
                seg_mat,
                vertices=6,
            )
            _skin(seg, rig, jaw_bone)

        # Four sharp inward-pointing saw serration teeth along the inner curve of each mandible.
        teeth = [
            (Vector((side * 0.215, -0.50, -0.066)), Vector((side * 0.135, -0.49, -0.066)), 0.026),
            (Vector((side * 0.250, -0.57, -0.078)), Vector((side * 0.155, -0.57, -0.078)), 0.028),
            (Vector((side * 0.245, -0.65, -0.090)), Vector((side * 0.145, -0.65, -0.090)), 0.026),
            (Vector((side * 0.195, -0.72, -0.102)), Vector((side * 0.110, -0.72, -0.102)), 0.022),
        ]
        for t_idx, (t_base, t_tip, t_rad) in enumerate(teeth):
            tooth = _spar(
                f'Mandible tooth {suffix} {t_idx + 1}',
                t_base,
                t_tip,
                t_rad,
                0.004,
                mandible,
                vertices=5,
            )
            _skin(tooth, rig, jaw_bone)

    # Subtle lower mouthplate under the eyes.
    _skin(ico('Labrum', (0.0, -0.41, -0.065), (0.09, 0.07, 0.04), shell, 1), rig, 'Head')


def _build_legs_and_feet(rig, mats):
    shell, _, dark, _, _, _, _, claw_mat, _ = mats
    for side, suffix in ((-1, 'R'), (1, 'L')):
        hip = (side * 0.11, 0.38, -0.10)
        knee = (side * 0.12, 0.50, -0.14)
        ankle = (side * 0.12, 0.59, -0.16)
        _skin(_spar(f'Femur {suffix}', hip, knee, 0.040, 0.030, shell), rig, f'Leg{suffix}')
        _skin(_spar(f'Tibia {suffix}', knee, ankle, 0.030, 0.024, dark), rig, f'Leg{suffix}')
        _skin(
            ico(f'Knee joint {suffix}', knee, (0.036, 0.036, 0.036), dark, 1), rig, f'Leg{suffix}'
        )

        # Foot tarsus + 3 curved hooked claws that grip the ceiling rock in SawjawRoost.
        foot_pad = (side * 0.12, 0.65, -0.17)
        _skin(_spar(f'Tarsus {suffix}', ankle, foot_pad, 0.026, 0.028, shell), rig, f'Foot{suffix}')
        for c_idx, dx in enumerate((-0.030, 0.0, 0.030)):
            c_mid = (side * 0.12 + dx, 0.72, -0.18)
            c_tip = (side * 0.12 + dx * 1.15, 0.76, -0.23)
            _skin(
                _spar(
                    f'Claw base {suffix} {c_idx + 1}', foot_pad, c_mid, 0.015, 0.011, claw_mat, 5
                ),
                rig,
                f'Foot{suffix}',
            )
            _skin(
                _spar(f'Claw hook {suffix} {c_idx + 1}', c_mid, c_tip, 0.011, 0.003, claw_mat, 5),
                rig,
                f'Foot{suffix}',
            )


def _build_wings(rig, mats):
    shell, ridge, dark, _, _, membrane, _, claw_mat, _ = mats

    for side, suffix in ((-1, 'R'), (1, 'L')):
        shoulder = Vector((side * 0.22, -0.05, 0.07))
        elbow = Vector((side * 0.50, 0.06, 0.04))
        wrist = Vector((side * 0.72, -0.16, 0.32))

        # Articulated bat-wing arm spars & joints.
        _skin(
            _spar(f'Wing humerus {suffix}', shoulder, elbow, 0.052, 0.040, shell),
            rig,
            f'WingShoulder{suffix}',
        )
        _skin(
            ico(f'Wing elbow {suffix}', elbow, (0.050, 0.050, 0.050), dark, 1),
            rig,
            f'WingShoulder{suffix}',
        )
        _skin(
            _spar(f'Wing forearm {suffix}', elbow, wrist, 0.042, 0.036, ridge),
            rig,
            f'WingForearm{suffix}',
        )
        _skin(
            ico(f'Wing wrist {suffix}', wrist, (0.054, 0.052, 0.052), dark, 1),
            rig,
            f'WingForearm{suffix}',
        )

        # Sharp pale curved thumb claw at the top of the wrist (key concept feature!).
        thumb_mid = wrist + Vector((side * 0.05, -0.07, 0.08))
        thumb_tip = wrist + Vector((side * 0.13, -0.10, 0.04))
        _skin(
            _spar(f'Wing thumb base {suffix}', wrist, thumb_mid, 0.024, 0.016, claw_mat, 5),
            rig,
            f'WingForearm{suffix}',
        )
        _skin(
            _spar(f'Wing thumb tip {suffix}', thumb_mid, thumb_tip, 0.016, 0.004, claw_mat, 5),
            rig,
            f'WingForearm{suffix}',
        )

        # Finger ribs fanning from the wrist to the sweeping wingtip and deep scalloped trailing spikes.
        tip_outer = Vector((side * 1.44, -0.02, 0.08))
        tip_mid1 = Vector((side * 1.24, 0.34, -0.02))
        tip_mid2 = Vector((side * 0.92, 0.48, -0.05))
        tip_inner = Vector((side * 0.56, 0.50, -0.07))
        body_rear = Vector((side * 0.21, 0.38, -0.03))
        body_mid = Vector((side * 0.24, 0.12, 0.04))

        # Deep concave scallop arches between finger tips (matching B2 concept).
        scallop_1 = Vector((side * 1.20, 0.12, 0.08))
        scallop_2 = Vector((side * 0.98, 0.28, 0.03))
        scallop_3 = Vector((side * 0.70, 0.33, 0.00))
        scallop_4 = Vector((side * 0.38, 0.31, -0.01))

        # Finger spars skinned to WingHand.
        _skin(
            _spar(f'Wing leading spar {suffix}', wrist, tip_outer, 0.034, 0.011, ridge),
            rig,
            f'WingHand{suffix}',
        )
        _skin(
            _spar(f'Wing finger 1 {suffix}', wrist, tip_mid1, 0.024, 0.009, shell),
            rig,
            f'WingHand{suffix}',
        )
        _skin(
            _spar(f'Wing finger 2 {suffix}', wrist, tip_mid2, 0.022, 0.008, shell),
            rig,
            f'WingHand{suffix}',
        )
        _skin(
            _spar(f'Wing finger 3 {suffix}', wrist, tip_inner, 0.020, 0.007, dark),
            rig,
            f'WingHand{suffix}',
        )

        # Continuous weighted bat-wing membrane mesh (top & bottom skin with thin faceted thickness).
        # Vertex order:
        # 0: shoulder, 1: elbow, 2: wrist,
        # 3: tip_outer, 4: scallop_1, 5: tip_mid1, 6: scallop_2,
        # 7: tip_mid2, 8: scallop_3, 9: tip_inner, 10: scallop_4,
        # 11: body_rear, 12: body_mid
        pts = [
            shoulder,
            elbow,
            wrist,
            tip_outer,
            scallop_1,
            tip_mid1,
            scallop_2,
            tip_mid2,
            scallop_3,
            tip_inner,
            scallop_4,
            body_rear,
            body_mid,
        ]
        # Per-vertex bone weights so the membrane flexes cleanly during flapping & folding.
        w_sh = f'WingShoulder{suffix}'
        w_fa = f'WingForearm{suffix}'
        w_ha = f'WingHand{suffix}'
        base_weights = [
            {'Thorax': 0.7, w_sh: 0.3},  # 0 shoulder
            {w_sh: 0.6, w_fa: 0.4},  # 1 elbow
            {w_fa: 0.5, w_ha: 0.5},  # 2 wrist
            {w_ha: 1.0},  # 3 tip_outer
            {w_ha: 1.0},  # 4 scallop_1
            {w_ha: 1.0},  # 5 tip_mid1
            {w_ha: 1.0},  # 6 scallop_2
            {w_ha: 0.85, w_fa: 0.15},  # 7 tip_mid2
            {w_ha: 0.6, w_fa: 0.4},  # 8 scallop_3
            {w_fa: 0.65, w_sh: 0.35},  # 9 tip_inner
            {w_sh: 0.6, 'Thorax': 0.4},  # 10 scallop_4
            {'Thorax': 0.85, 'Abdomen': 0.15},  # 11 body_rear
            {'Thorax': 0.8, w_sh: 0.2},  # 12 body_mid
        ]

        # Build two-sided thin faceted membrane (thickness 0.024 m along Z).
        half_t = 0.012
        verts = [(p.x, p.y, p.z + half_t) for p in pts] + [(p.x, p.y, p.z - half_t) for p in pts]
        n = len(pts)
        # Triangulated top surface following the bat finger fan for crisp faceted shading.
        tris = [
            (2, 3, 4),
            (2, 4, 5),
            (2, 5, 6),
            (2, 6, 7),
            (2, 7, 8),
            (2, 8, 9),
            (2, 9, 1),
            (1, 9, 10),
            (1, 10, 12),
            (12, 10, 11),
            (0, 1, 12),
            (0, 2, 1),
        ]
        faces = list(tris)
        # Bottom surface with reversed winding.
        for a, b, c in tris:
            faces.append((c + n, b + n, a + n))
        # Perimeter edge quads along the boundary loop.
        boundary = [0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
        for i in range(len(boundary)):
            a = boundary[i]
            b = boundary[(i + 1) % len(boundary)]
            faces.append((a, b, b + n, a + n))

        mem_obj = _faceted_plate(f'Wing membrane {suffix}', verts, faces, membrane)
        _skin_weighted(mem_obj, rig, base_weights + base_weights)


def _pose_jaws(rig, frame, open_angle):
    """Positive open_angle flares mandibles wide; negative snaps them shut."""
    for suffix, sign in (('L', 1.0), ('R', -1.0)):
        rot = Matrix.Rotation(sign * open_angle, 3, 'Z')
        _key_pose(rig.pose.bones[f'Jaw{suffix}'], Vector((0.0, 0.0, 0.0)), rot, frame)


def _pose_legs(rig, frame, leg_pitch, foot_pitch):
    for suffix in ('L', 'R'):
        _key_pose(
            rig.pose.bones[f'Leg{suffix}'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(leg_pitch, 3, 'X'),
            frame,
        )
        _key_pose(
            rig.pose.bones[f'Foot{suffix}'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(foot_pitch, 3, 'X'),
            frame,
        )


def _pose_wings(
    rig,
    frame,
    sh_roll_l,
    sh_roll_r,
    sh_yaw_l,
    sh_yaw_r,
    fa_roll_l,
    fa_roll_r,
    fa_yaw_l,
    fa_yaw_r,
    ha_roll_l,
    ha_roll_r,
    ha_yaw_l,
    ha_yaw_r,
):
    for suffix, sign, sr, sy, fr, fy, hr, hy in (
        ('L', 1.0, sh_roll_l, sh_yaw_l, fa_roll_l, fa_yaw_l, ha_roll_l, ha_yaw_l),
        ('R', -1.0, sh_roll_r, sh_yaw_r, fa_roll_r, fa_yaw_r, ha_roll_r, ha_yaw_r),
    ):
        # Roll around Y: negative lifts wing upward, positive sweeps downward.
        # Yaw around Z: positive sweeps wing forward/inward toward belly/head.
        sh_rot = Matrix.Rotation(sign * sy, 3, 'Z') @ Matrix.Rotation(sign * sr, 3, 'Y')
        fa_rot = Matrix.Rotation(sign * fy, 3, 'Z') @ Matrix.Rotation(sign * fr, 3, 'Y')
        ha_rot = Matrix.Rotation(sign * hy, 3, 'Z') @ Matrix.Rotation(sign * hr, 3, 'Y')
        _key_pose(rig.pose.bones[f'WingShoulder{suffix}'], Vector((0.0, 0.0, 0.0)), sh_rot, frame)
        _key_pose(rig.pose.bones[f'WingForearm{suffix}'], Vector((0.0, 0.0, 0.0)), fa_rot, frame)
        _key_pose(rig.pose.bones[f'WingHand{suffix}'], Vector((0.0, 0.0, 0.0)), ha_rot, frame)


def _roost_root_rot(sway_x=0.0, sway_y=0.0):
    """Hanging upside down: feet at +Z, head at -Z, segmented belly facing -Y (forward)."""
    return (
        Matrix.Rotation(sway_x, 3, 'X')
        @ Matrix.Rotation(sway_y, 3, 'Y')
        @ Matrix.Rotation(math.pi, 3, 'Z')
        @ Matrix.Rotation(math.pi * 0.5, 3, 'X')
    )


def _roost_wing_matrices(side, breath=0.0):
    """Compute exact (sh_rot, fa_rot, ha_rot) matrices that fold each wing into a sleek cocoon
    wrapping the torso flanks without poking above the ceiling claws."""
    # Rest bone vectors in armature space.
    v_sh = Vector((side * 0.28, 0.11, -0.03))
    v_fa = Vector((side * 0.22, -0.22, 0.28))
    v_ha = Vector((side * 0.70, 0.20, -0.22))

    # Target directions in torso space (+Y toward ceiling feet, -Y toward head, -Z toward belly).
    t_sh = Vector((side * (0.11 + breath * 0.01), 0.26, -0.07))
    t_fa = Vector((side * (-0.04), 0.38, -0.12))
    t_ha = Vector((side * (0.04 + breath * 0.01), -0.70, 0.04))

    r_sh = v_sh.rotation_difference(t_sh).to_matrix()
    # Forearm is a child of shoulder; rotate from its post-shoulder direction to t_fa.
    r_fa = (r_sh @ v_fa).rotation_difference(t_fa).to_matrix()
    r_fa_world = r_fa @ r_sh
    # Hand is a child of forearm; rotate from its post-forearm direction to t_ha,
    # and roll its membrane plane inward around the flank.
    r_ha_dir = (r_fa_world @ v_ha).rotation_difference(t_ha).to_matrix()
    r_ha_roll = Matrix.Rotation(side * 0.45, 3, t_ha.normalized())
    r_ha = r_ha_roll @ r_ha_dir
    # Convert world-delta rotations back to parent-relative armature-space rotations for _key_pose.
    return (
        r_sh,
        r_sh.inverted() @ r_fa_world,
        r_fa_world.inverted() @ (r_ha @ r_fa_world),
    )


def _roost_pose_params(phase):
    """Compute roosting bone parameters for a loop phase in [0, tau]."""
    breath = math.sin(phase)
    sway_x = math.sin(phase) * 0.025
    sway_y = math.sin(phase * 0.5) * 0.018
    # Pivot tiny pendulum sway around the ceiling foot anchor so claws stay planted.
    pivot = Vector((0.0, 0.0, ROOST_FOOT_ANCHOR_Z))
    sway_mat = Matrix.Rotation(sway_x, 3, 'X') @ Matrix.Rotation(sway_y, 3, 'Y')
    root_off = pivot - (sway_mat @ pivot)
    root_rot = _roost_root_rot(sway_x, sway_y)
    wing_l = _roost_wing_matrices(1.0, breath)
    wing_r = _roost_wing_matrices(-1.0, breath)
    return {
        'root_off': root_off,
        'root_rot': root_rot,
        'thorax_pitch': breath * 0.02,
        'head_pitch': 0.28 + breath * 0.03,  # tilt face gently toward viewer/downward
        'abdomen_pitch': -0.08,
        'jaw_open': 0.04 + 0.03 * math.sin(phase * 2.0),
        'leg_pitch': -0.20,  # extend legs straight up toward ceiling hold
        'foot_pitch': 0.35,  # hook claws over ceiling rock
        'wing_mats': (wing_l, wing_r),
    }


def _wing_mats_from_angles(sh_roll, sh_yaw, fa_roll, fa_yaw, ha_roll, ha_yaw):
    pair = []
    for sign in (1.0, -1.0):
        sh_rot = Matrix.Rotation(sign * sh_yaw, 3, 'Z') @ Matrix.Rotation(sign * sh_roll, 3, 'Y')
        fa_rot = Matrix.Rotation(sign * fa_yaw, 3, 'Z') @ Matrix.Rotation(sign * fa_roll, 3, 'Y')
        ha_rot = Matrix.Rotation(sign * ha_yaw, 3, 'Z') @ Matrix.Rotation(sign * ha_roll, 3, 'Y')
        pair.append((sh_rot, fa_rot, ha_rot))
    return tuple(pair)


def _flight_pose_params(phase):
    """Compute looping flight bone parameters for a loop phase in [0, tau]."""
    flap = math.sin(phase)
    flap_lag = math.sin(phase - 0.75)
    flap_tip = math.sin(phase - 1.25)
    z_bob = math.sin(phase - 0.35) * 0.065
    x_weave = math.sin(phase) * 0.045
    roll = -math.cos(phase) * 0.09
    pitch = -0.10 + math.sin(phase) * 0.07
    root_rot = Matrix.Rotation(roll, 3, 'Y') @ Matrix.Rotation(pitch, 3, 'X')
    # Bat upstroke tucks forearm/hand slightly inward; downstroke extends wide.
    upstroke_tuck = max(0.0, -flap) * 0.28
    return {
        'root_off': Vector((x_weave, 0.0, z_bob)),
        'root_rot': root_rot,
        'thorax_pitch': math.sin(phase) * 0.05,
        'head_pitch': 0.06 + math.sin(phase) * 0.04,
        'abdomen_pitch': -math.sin(phase) * 0.12 - 0.06,
        'jaw_open': 0.08 + 0.03 * math.sin(phase),
        'leg_pitch': 0.35 + math.sin(phase) * 0.06,  # tucked cleanly under abdomen
        'foot_pitch': 0.20,
        'sh_roll': flap * 0.40 - 0.14,
        'sh_yaw': -0.08 + flap * 0.10,
        'fa_roll': flap_lag * 0.26 + upstroke_tuck * 0.18,
        'fa_yaw': -0.04 + upstroke_tuck * 0.65,
        'ha_roll': flap_tip * 0.22,
        'ha_yaw': upstroke_tuck * 0.40,
    }


def _apply_symmetric_pose(rig, frame, p):
    _key_pose(rig.pose.bones['Root'], p['root_off'], p['root_rot'], frame)
    _key_pose(
        rig.pose.bones['Thorax'],
        Vector((0.0, 0.0, 0.0)),
        Matrix.Rotation(p['thorax_pitch'], 3, 'X'),
        frame,
    )
    _key_pose(
        rig.pose.bones['Head'],
        Vector((0.0, 0.0, 0.0)),
        Matrix.Rotation(p['head_pitch'], 3, 'X'),
        frame,
    )
    _key_pose(
        rig.pose.bones['Abdomen'],
        Vector((0.0, 0.0, 0.0)),
        Matrix.Rotation(p['abdomen_pitch'], 3, 'X'),
        frame,
    )
    _pose_jaws(rig, frame, p['jaw_open'])
    _pose_legs(rig, frame, p['leg_pitch'], p['foot_pitch'])
    if 'wing_mats' in p:
        for suffix, (sh_rot, fa_rot, ha_rot) in zip(('L', 'R'), p['wing_mats']):
            _key_pose(
                rig.pose.bones[f'WingShoulder{suffix}'], Vector((0.0, 0.0, 0.0)), sh_rot, frame
            )
            _key_pose(
                rig.pose.bones[f'WingForearm{suffix}'], Vector((0.0, 0.0, 0.0)), fa_rot, frame
            )
            _key_pose(rig.pose.bones[f'WingHand{suffix}'], Vector((0.0, 0.0, 0.0)), ha_rot, frame)
    else:
        _pose_wings(
            rig,
            frame,
            p['sh_roll'],
            p['sh_roll'],
            p['sh_yaw'],
            p['sh_yaw'],
            p['fa_roll'],
            p['fa_roll'],
            p['fa_yaw'],
            p['fa_yaw'],
            p['ha_roll'],
            p['ha_roll'],
            p['ha_yaw'],
            p['ha_yaw'],
        )


def _animate_roost(rig):
    # 96 frames @ 60 fps = 1.600 s seamless hanging idle loop.
    frames = 96
    _new_action(rig, 'SawjawRoost')
    for frame in range(frames + 1):
        phase = frame / frames * math.tau
        # Ensure exact seam closure between frame 0 and frame 96.
        if frame == frames:
            phase = 0.0
        _apply_symmetric_pose(rig, frame, _roost_pose_params(phase))


def _animate_release(rig):
    # 36 frames @ 60 fps = 0.600 s: unhook, unfold wings, and roll smoothly into SawjawFlight.
    frames = 36
    _new_action(rig, 'SawjawRelease')
    start = _roost_pose_params(0.0)
    end = _flight_pose_params(0.0)
    q_start = start['root_rot'].to_quaternion()
    q_end = end['root_rot'].to_quaternion()
    end_wing_mats = _wing_mats_from_angles(
        end['sh_roll'],
        end['sh_yaw'],
        end['fa_roll'],
        end['fa_yaw'],
        end['ha_roll'],
        end['ha_yaw'],
    )

    for frame in range(frames + 1):
        t = frame / frames
        u = _smoothstep(t)
        # Unfold wings slightly ahead of full body righting so silhouette blooms clearly.
        u_wing = _smoothstep(min(1.0, max(0.0, (t - 0.10) / 0.72)))
        # Subtle local drop arc (gameplay owns actual world vertical descent).
        local_arc_z = -math.sin(t * math.pi) * 0.08
        root_off = start['root_off'].lerp(end['root_off'], u) + Vector((0.0, 0.0, local_arc_z))
        root_rot = q_start.slerp(q_end, u).to_matrix()

        # First wide wing-flare peak around t = 0.75 before settling into flight frame 0.
        flare = math.sin(max(0.0, (t - 0.35) / 0.65) * math.pi) * 0.22
        wing_mats = []
        for sign, s_side, e_side in zip((1.0, -1.0), start['wing_mats'], end_wing_mats):
            flare_mats = (
                Matrix.Rotation(-sign * flare, 3, 'Y'),
                Matrix.Rotation(-sign * flare * 0.5, 3, 'Y'),
                Matrix.Rotation(-sign * flare * 0.4, 3, 'Y'),
            )
            wing_mats.append(
                tuple(
                    f_m @ s_m.to_quaternion().slerp(e_m.to_quaternion(), u_wing).to_matrix()
                    for s_m, e_m, f_m in zip(s_side, e_side, flare_mats)
                )
            )
        p = {
            'root_off': root_off,
            'root_rot': root_rot,
            'thorax_pitch': _lerp(start['thorax_pitch'], end['thorax_pitch'], u),
            'head_pitch': _lerp(start['head_pitch'], end['head_pitch'], u),
            'abdomen_pitch': _lerp(start['abdomen_pitch'], end['abdomen_pitch'], u),
            'jaw_open': _lerp(start['jaw_open'], end['jaw_open'], u) + math.sin(t * math.pi) * 0.14,
            'leg_pitch': _lerp(start['leg_pitch'], end['leg_pitch'], u),
            'foot_pitch': _lerp(start['foot_pitch'], end['foot_pitch'], u),
            'wing_mats': tuple(wing_mats),
        }
        _apply_symmetric_pose(rig, frame, p)


def _animate_flight(rig):
    # 48 frames @ 60 fps = 0.800 s seamless bat-like looping flight.
    frames = 48
    _new_action(rig, 'SawjawFlight')
    for frame in range(frames + 1):
        phase = 0.0 if frame == frames else frame / frames * math.tau
        _apply_symmetric_pose(rig, frame, _flight_pose_params(phase))


def _animate_attack(rig):
    # 84 frames @ 60 fps = 1.400 s:
    # 0..33 (0.000..0.550 s): windup — wings flare high, body rears, mandibles open WIDE.
    # 33..45 (0.550..0.750 s): swooping bite — dart forward, wings drive down, jaws SNAP shut
    #                          at bite contact frame 42 (0.700 s).
    # 45..84 (0.750..1.400 s): punishable recovery hover settling back to flight frame 0.
    frames = 84
    _new_action(rig, 'SawjawAttack')
    base = _flight_pose_params(0.0)
    q_base = base['root_rot'].to_quaternion()

    for frame in range(frames + 1):
        if frame <= 33:
            t = _smoothstep(frame / 33.0)
            y_off = 0.18 * t
            z_off = _lerp(base['root_off'].z, 0.14, t)
            x_off = _lerp(base['root_off'].x, 0.0, t)
            pitch = -0.32 * t  # nose up to bare open mandibles
            head_pitch = _lerp(base['head_pitch'], -0.14, t)
            jaw_open = _lerp(base['jaw_open'], 0.56, t)  # wide readable mandible flare
            sh_roll = _lerp(base['sh_roll'], -0.78, t)
            sh_yaw = _lerp(base['sh_yaw'], -0.28, t)
            fa_roll = _lerp(base['fa_roll'], -0.45, t)
            fa_yaw = _lerp(base['fa_yaw'], -0.18, t)
            ha_roll = _lerp(base['ha_roll'], -0.32, t)
            ha_yaw = _lerp(base['ha_yaw'], -0.10, t)
            root_rot = q_base.slerp(Matrix.Rotation(pitch, 3, 'X').to_quaternion(), t).to_matrix()
        elif frame <= 45:
            # Contact peaks at frame 42 (0.700 s), held briefly through frame 45.
            t_lunge = _smoothstep((frame - 33) / 12.0)
            t_snap = _smoothstep(min(1.0, (frame - 33) / 9.0))
            y_off = _lerp(0.18, -0.34, t_lunge)
            z_off = _lerp(0.14, -0.10, t_lunge)
            x_off = 0.0
            pitch = _lerp(-0.32, 0.24, t_lunge)
            head_pitch = _lerp(-0.14, 0.12, t_lunge)
            jaw_open = _lerp(0.56, -0.24, t_snap)  # violent jaw snap at frame 42
            sh_roll = _lerp(-0.78, 0.68, t_lunge)
            sh_yaw = _lerp(-0.28, 0.24, t_lunge)
            fa_roll = _lerp(-0.45, 0.52, t_lunge)
            fa_yaw = _lerp(-0.18, 0.18, t_lunge)
            ha_roll = _lerp(-0.32, 0.42, t_lunge)
            ha_yaw = _lerp(-0.10, 0.14, t_lunge)
            root_rot = Matrix.Rotation(pitch, 3, 'X')
        else:
            t = _smoothstep((frame - 45) / 39.0)
            fade = 1.0 - _smoothstep(max(0.0, (frame - 66) / 18.0))
            flutter = math.sin((frame - 45) / 39.0 * math.tau * 1.5) * 0.16 * fade
            y_off = _lerp(-0.34, 0.0, t)
            z_off = _lerp(-0.10, base['root_off'].z, t)
            x_off = _lerp(0.0, base['root_off'].x, t)
            pitch = _lerp(0.24, 0.0, t)
            head_pitch = _lerp(0.12, base['head_pitch'], t)
            jaw_open = _lerp(-0.24, base['jaw_open'], t)
            sh_roll = _lerp(0.68, base['sh_roll'], t) + flutter
            sh_yaw = _lerp(0.24, base['sh_yaw'], t)
            fa_roll = _lerp(0.52, base['fa_roll'], t) + flutter * 0.7
            fa_yaw = _lerp(0.18, base['fa_yaw'], t)
            ha_roll = _lerp(0.42, base['ha_roll'], t) + flutter * 0.5
            ha_yaw = _lerp(0.14, base['ha_yaw'], t)
            root_rot = Matrix.Rotation(pitch, 3, 'X').to_quaternion().slerp(q_base, t).to_matrix()

        p = {
            'root_off': Vector((x_off, y_off, z_off)),
            'root_rot': root_rot,
            'thorax_pitch': 0.0,
            'head_pitch': head_pitch,
            'abdomen_pitch': -0.10,
            'jaw_open': jaw_open,
            'leg_pitch': base['leg_pitch'],
            'foot_pitch': base['foot_pitch'],
            'sh_roll': sh_roll,
            'sh_yaw': sh_yaw,
            'fa_roll': fa_roll,
            'fa_yaw': fa_yaw,
            'ha_roll': ha_roll,
            'ha_yaw': ha_yaw,
        }
        _apply_symmetric_pose(rig, frame, p)


def _animate_death(rig):
    # 54 frames @ 60 fps = 0.900 s: in-place collapse around origin so runtime (#658)
    # owns the ground-probed vertical drop to DEATH_GROUND_OFFSET (0.36 m).
    frames = 54
    _new_action(rig, 'SawjawDeath')
    for frame in range(frames + 1):
        crumple = _smoothstep(frame / frames)
        y_slide = -0.08 * crumple
        root_rot = (
            Matrix.Rotation(0.16 * crumple, 3, 'Y')
            @ Matrix.Rotation(0.08 * crumple, 3, 'X')
            @ Matrix.Rotation(0.18 * crumple, 3, 'Z')
        )
        _key_pose(rig.pose.bones['Root'], Vector((0.0, y_slide, 0.0)), root_rot, frame)
        _key_pose(
            rig.pose.bones['Thorax'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.06 * crumple, 3, 'X'),
            frame,
        )
        _key_pose(
            rig.pose.bones['Head'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.14 * crumple, 3, 'X'),
            frame,
        )
        _key_pose(
            rig.pose.bones['Abdomen'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(-0.14 * crumple, 3, 'X'),
            frame,
        )
        _pose_jaws(rig, frame, 0.16 * crumple)
        _pose_legs(rig, frame, 0.48 * crumple, 0.40 * crumple)
        # Crumple wings gently upward and inward over the carapace so no wingtip clips the floor.
        _pose_wings(
            rig,
            frame,
            -0.58 * crumple,
            -0.46 * crumple,
            0.48 * crumple,
            0.40 * crumple,
            -0.36 * crumple,
            -0.30 * crumple,
            0.65 * crumple,
            0.55 * crumple,
            -0.28 * crumple,
            -0.24 * crumple,
            0.68 * crumple,
            0.60 * crumple,
        )


def _scene_bounds(rig, action_name, frame, prefix=None):
    rig.animation_data.action = bpy.data.actions[action_name]
    bpy.context.scene.frame_set(frame)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    mins = Vector((math.inf, math.inf, math.inf))
    maxs = Vector((-math.inf, -math.inf, -math.inf))
    for obj in bpy.context.scene.objects:
        if obj.type != 'MESH':
            continue
        if prefix is not None and not obj.name.startswith(prefix):
            continue
        eval_obj = obj.evaluated_get(depsgraph)
        mesh = eval_obj.to_mesh()
        world = eval_obj.matrix_world
        for v in mesh.vertices:
            p = world @ v.co
            mins.x = min(mins.x, p.x)
            mins.y = min(mins.y, p.y)
            mins.z = min(mins.z, p.z)
            maxs.x = max(maxs.x, p.x)
            maxs.y = max(maxs.y, p.y)
            maxs.z = max(maxs.z, p.z)
        eval_obj.to_mesh_clear()
    return mins, maxs


def _assert_contract(rig):
    """Validate loop seams, roost foot anchor, and death floor clearance."""
    # 1. Check death final frame floor clearance (torso rests at -DEATH_GROUND_OFFSET, wings above).
    all_min, _ = _scene_bounds(rig, 'SawjawDeath', 54)
    wing_min, _ = _scene_bounds(rig, 'SawjawDeath', 54, prefix='Wing')
    if wing_min.z <= -0.26:
        raise RuntimeError(f'SawjawDeath final frame wings dip too low: min_z={wing_min.z:.3f}')
    if not (-DEATH_GROUND_OFFSET <= all_min.z <= -0.24):
        raise RuntimeError(f'SawjawDeath final frame body base out of range: min_z={all_min.z:.3f}')

    # 2. Check roost foot anchor height, ceiling clearance, and folded silhouette bounds
    # against the exact envelope published in crates/plutonian-game/src/sawjaw.rs.
    roost_min, roost_max = _scene_bounds(rig, 'SawjawRoost', 0)
    _claw_min, claw_max = _scene_bounds(rig, 'SawjawRoost', 0, prefix='Claw')
    if abs(claw_max.z - ROOST_FOOT_ANCHOR_Z) > 0.01:
        raise RuntimeError(
            f'SawjawRoost claw top {claw_max.z:.3f} drifted from anchor {ROOST_FOOT_ANCHOR_Z:.3f}'
        )
    if roost_max.z > 0.75:
        raise RuntimeError(
            f'SawjawRoost geometry exceeds published ceiling cap (0.75 m): max_z={roost_max.z:.3f}'
        )
    if (roost_max.x - roost_min.x) > 0.81:
        raise RuntimeError(
            f'SawjawRoost folded width exceeds published 0.80 m envelope: '
            f'{roost_max.x - roost_min.x:.3f} m'
        )
    if roost_min.z < -0.79:
        raise RuntimeError(
            f'SawjawRoost hanging drop exceeds published -0.78 m bottom: min_z={roost_min.z:.3f}'
        )

    # 3. Check loop seam continuity for SawjawRoost and SawjawFlight, and release-to-flight seam.
    for action_name, end_frame in (('SawjawRoost', 96), ('SawjawFlight', 48)):
        min0, max0 = _scene_bounds(rig, action_name, 0)
        min1, max1 = _scene_bounds(rig, action_name, end_frame)
        if (min0 - min1).length > 1e-4 or (max0 - max1).length > 1e-4:
            raise RuntimeError(f'{action_name} loop seam mismatch between frame 0 and {end_frame}')
    rel_min0, rel_max0 = _scene_bounds(rig, 'SawjawRelease', 0)
    if (rel_min0 - roost_min).length > 1e-4 or (rel_max0 - roost_max).length > 1e-4:
        raise RuntimeError('SawjawRelease frame 0 does not match SawjawRoost frame 0')
    rel_min1, rel_max1 = _scene_bounds(rig, 'SawjawRelease', 36)
    flight_min, flight_max = _scene_bounds(rig, 'SawjawFlight', 0)
    if (rel_min1 - flight_min).length > 1e-4 or (rel_max1 - flight_max).length > 1e-4:
        raise RuntimeError('SawjawRelease final frame does not match SawjawFlight frame 0')
    print(
        f'Sawjaw bounds — roost: ({roost_min.x:.2f}..{roost_max.x:.2f}, '
        f'{roost_min.y:.2f}..{roost_max.y:.2f}, {roost_min.z:.2f}..{roost_max.z:.2f}) '
        f'claw_top={claw_max.z:.3f}; '
        f'flight: ({flight_min.x:.2f}..{flight_max.x:.2f}, '
        f'{flight_min.y:.2f}..{flight_max.y:.2f}, {flight_min.z:.2f}..{flight_max.z:.2f}); '
        f'death_min_z={all_min.z:.3f}, death_wing_min_z={wing_min.z:.3f}'
    )


def build():
    """Build the Sawjaw armature, geometry, and five animation actions in the active scene."""
    bpy.context.scene.render.fps = 60
    shell = material('Emerald carapace', (0.09, 0.34, 0.24), metal=0.22)
    ridge = material('Emerald ridge', (0.18, 0.52, 0.36), metal=0.18)
    dark = material('Dark chitin', (0.055, 0.115, 0.095), metal=0.20)
    belly = material('Segmented belly', (0.28, 0.23, 0.14), metal=0.10)
    belly_seam = material('Belly seam', (0.11, 0.09, 0.06), metal=0.05)
    membrane = material('Wing membrane', (0.08, 0.25, 0.22), metal=0.06)
    eye = material('Amber eye', (1.0, 0.36, 0.04), emission=3.5)
    mandible = material('Serrated mandible', (0.74, 0.68, 0.44), metal=0.14)
    mandible_base = material('Mandible base', (0.28, 0.29, 0.18), metal=0.18)
    # Give carapace and mandibles slightly crisper facet sheen while remaining mostly matte.
    for mat, rough in ((shell, 0.48), (ridge, 0.44), (mandible, 0.42), (membrane, 0.68)):
        mat.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = rough
    mats = (shell, ridge, dark, belly, belly_seam, membrane, eye, mandible, mandible_base)

    rig = _build_rig()
    _build_carapace_and_belly(rig, mats)
    _build_head_and_jaws(rig, mats)
    _build_legs_and_feet(rig, mats)
    _build_wings(rig, mats)

    rig.animation_data_create()
    _animate_roost(rig)
    _animate_release(rig)
    _animate_flight(rig)
    _animate_attack(rig)
    _animate_death(rig)
    _assert_contract(rig)

    rig.animation_data.action = None
    bpy.context.scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()
