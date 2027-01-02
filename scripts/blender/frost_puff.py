"""Build the Frost Puff creature model and its four animation clips."""

import math

import bmesh
import bpy
from asset_helpers import ico, material, save_export
from creature_helpers import (
    assert_grounded,
    assert_loop_seam,
    key_pose,
    lerp,
    new_action,
    place_on_surface,
    reset_pose,
    scene_bounds,
    set_shading,
    skin,
    skin_weighted,
    smoothstep,
)
from mathutils import Euler, Matrix, Vector

# Published geometry constants (Blender Z-up, -Y forward; glTF/Bevy Y-up, +Z forward).
STANDING_HEIGHT_M = 0.65


def _smooth_sphere(name, pos, scale, mat, subdivisions=3):
    obj = ico(name, pos, scale, mat, subdivisions=subdivisions)
    set_shading(obj, True)
    return obj


def _crystal_tuft(name, base, tip, width, thickness, mat, sides=5, mid_frac=0.48):
    """Build a stout, plump diamond-faceted ice crystal tuft (Concept B scale/leaf silhouette)."""
    p0 = Vector(base)
    p1 = Vector(tip)
    axis = p1 - p0
    length = axis.length
    if length < 1e-5:
        raise ValueError(f'Degenerate crystal {name}')

    bm = bmesh.new()
    v_base = bm.verts.new((0.0, 0.0, -length * 0.14))
    v_tip = bm.verts.new((0.0, 0.0, length))

    ring_low = []
    ring_mid = []
    z_low = length * 0.12
    z_mid = length * mid_frac
    for i in range(sides):
        angle = i * math.tau / sides + math.pi / sides
        ca = math.cos(angle)
        sa = math.sin(angle)
        ring_low.append(bm.verts.new((ca * width * 0.88, sa * thickness * 0.86, z_low)))
        ring_mid.append(bm.verts.new((ca * width, sa * thickness, z_mid)))

    for i in range(sides):
        nxt = (i + 1) % sides
        bm.faces.new((v_base, ring_low[nxt], ring_low[i]))
        bm.faces.new((ring_low[i], ring_low[nxt], ring_mid[nxt], ring_mid[i]))
        bm.faces.new((ring_mid[i], ring_mid[nxt], v_tip))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.location = p0
    obj.rotation_euler = axis.to_track_quat('Z', 'Y').to_euler()
    set_shading(obj, False)
    return obj


def _gem_cabochon(name, center, radii, rot_euler, mat, sides=10, table_frac=0.58):
    """Build a faceted cut-gemstone cabochon dome facing -Y (local +Z oriented along -Y)."""
    rx, ry, rz = radii
    bm = bmesh.new()
    # Base ring (embedded in bezel), mid-crown bezel ring, and flat/slightly domed front table.
    v_center = bm.verts.new((0.0, -ry, 0.0))
    ring_base = []
    ring_crown = []
    for i in range(sides):
        a = i * math.tau / sides + math.pi / sides
        ca = math.cos(a)
        sa = math.sin(a)
        ring_base.append(bm.verts.new((ca * rx, 0.0, sa * rz)))
        ring_crown.append(bm.verts.new((ca * rx * table_frac, -ry * 0.78, sa * rz * table_frac)))

    for i in range(sides):
        nxt = (i + 1) % sides
        bm.faces.new((ring_base[i], ring_base[nxt], ring_crown[nxt], ring_crown[i]))
        bm.faces.new((ring_crown[i], ring_crown[nxt], v_center))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.location = Vector(center)
    obj.rotation_euler = rot_euler
    set_shading(obj, False)
    return obj


def _faceted_limb(name, start, end, r_start, r_end, mat, segments=7):
    """Build a crisp, crystal-faceted limb segment with capped ends."""
    p0 = Vector(start)
    p1 = Vector(end)
    delta = p1 - p0
    length = delta.length
    if length < 1e-5:
        raise ValueError(f'Degenerate limb {name}')

    bm = bmesh.new()
    v_bot = bm.verts.new((0.0, 0.0, -r_start * 0.45))
    v_top = bm.verts.new((0.0, 0.0, length + r_end * 0.45))

    rings = []
    for z, r in (
        (0.0, r_start * 0.96),
        (length * 0.45, (r_start * 0.58 + r_end * 0.42)),
        (length, r_end * 0.96),
    ):
        ring = []
        for s in range(segments):
            a = s * math.tau / segments
            ring.append(bm.verts.new((math.cos(a) * r, math.sin(a) * r, z)))
        rings.append(ring)

    for s in range(segments):
        nxt = (s + 1) % segments
        bm.faces.new((v_bot, rings[0][nxt], rings[0][s]))
    for r_idx in range(len(rings) - 1):
        r0 = rings[r_idx]
        r1 = rings[r_idx + 1]
        for s in range(segments):
            nxt = (s + 1) % segments
            bm.faces.new((r0[s], r0[nxt], r1[nxt], r1[s]))
    for s in range(segments):
        nxt = (s + 1) % segments
        bm.faces.new((rings[-1][s], rings[-1][nxt], v_top))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.location = p0
    obj.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()
    set_shading(obj, False)
    return obj


def _smooth_curve_stroke(name, points, radius, mat, segments=8):
    """Build a smooth slender stroke along a polyline (used for the cute :3 smile)."""
    bm = bmesh.new()
    rings = []
    for idx, pt in enumerate(points):
        p = Vector(pt)
        if idx == 0:
            tangent = (Vector(points[1]) - p).normalized()
        elif idx == len(points) - 1:
            tangent = (p - Vector(points[-2])).normalized()
        else:
            tangent = (Vector(points[idx + 1]) - Vector(points[idx - 1])).normalized()
        rot = tangent.to_track_quat('Z', 'Y').to_matrix()
        r = radius * (0.72 if idx in (0, len(points) - 1) else 1.0)
        ring = []
        for s in range(segments):
            a = s * math.tau / segments
            offset = rot @ Vector((math.cos(a) * r, math.sin(a) * r, 0.0))
            ring.append(bm.verts.new(p + offset))
        rings.append(ring)

    v_start = bm.verts.new(Vector(points[0]))
    v_end = bm.verts.new(Vector(points[-1]))
    for s in range(segments):
        nxt = (s + 1) % segments
        bm.faces.new((v_start, rings[0][nxt], rings[0][s]))
    for r_idx in range(len(rings) - 1):
        r0 = rings[r_idx]
        r1 = rings[r_idx + 1]
        for s in range(segments):
            nxt = (s + 1) % segments
            bm.faces.new((r0[s], r0[nxt], r1[nxt], r1[s]))
    for s in range(segments):
        nxt = (s + 1) % segments
        bm.faces.new((rings[-1][s], rings[-1][nxt], v_end))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    set_shading(obj, True)
    return obj


def _build_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'FrostPuffRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    specs = [
        ('Root', (0.0, 0.0, 0.0), (0.0, 0.0, 0.14), None),
        ('Pelvis', (0.0, 0.02, 0.21), (0.0, 0.02, 0.34), 'Root'),
        ('Torso', (0.0, 0.0, 0.27), (0.0, -0.02, 0.44), 'Pelvis'),
        ('Head', (0.0, -0.03, 0.40), (0.0, -0.05, 0.56), 'Torso'),
        ('Tail', (0.0, 0.20, 0.18), (0.0, 0.31, 0.23), 'Pelvis'),
    ]
    for side, suffix in ((-1, 'R'), (1, 'L')):
        specs.extend(
            [
                (
                    f'Arm{suffix}',
                    (side * 0.135, -0.085, 0.315),
                    (side * 0.095, -0.185, 0.220),
                    'Torso',
                ),
                (
                    f'Leg{suffix}',
                    (side * 0.135, 0.020, 0.185),
                    (side * 0.135, 0.000, 0.060),
                    'Pelvis',
                ),
                (
                    f'Foot{suffix}',
                    (side * 0.135, 0.000, 0.050),
                    (side * 0.135, -0.120, 0.040),
                    f'Leg{suffix}',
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


def _build_body(rig, mats):
    """Build a crisp, gem-faceted frost-crystal body with broad deliberate planes."""
    body_mat, belly_mat, _, _, _, _, _, _, _, _, _, _, _ = mats

    # Clean 10-sided crystal-faceted lofted pear body (broad gem-like planes, matching Concept B).
    slices = [
        (0.080, 0.032, 0.115, 0.105, 0.115),
        (0.145, 0.026, 0.195, 0.182, 0.198),
        (0.225, 0.015, 0.218, 0.200, 0.218),
        (0.305, 0.000, 0.195, 0.180, 0.192),
        (0.375, -0.014, 0.165, 0.152, 0.160),
        (0.425, -0.024, 0.125, 0.115, 0.120),
    ]
    segments = 10
    bm = bmesh.new()
    v_bot = bm.verts.new((0.0, 0.032, 0.062))
    v_top = bm.verts.new((0.0, -0.028, 0.445))

    rings = []
    for r_idx, (z, yc, rx, ry_f, ry_b) in enumerate(slices):
        ring = []
        # Stagger alternating rings by half a segment for diamond-cut crystal facets!
        twist = (math.pi / segments) if (r_idx % 2 == 1) else 0.0
        for s in range(segments):
            a = s * math.tau / segments + twist
            ca = math.cos(a)
            sa = math.sin(a)
            ry = ry_f if sa < 0.0 else ry_b
            ring.append(bm.verts.new((ca * rx, yc + sa * ry, z)))
        rings.append(ring)

    for s in range(segments):
        nxt = (s + 1) % segments
        bm.faces.new((v_bot, rings[0][nxt], rings[0][s]))
    for r_idx in range(len(rings) - 1):
        r0 = rings[r_idx]
        r1 = rings[r_idx + 1]
        for s in range(segments):
            nxt = (s + 1) % segments
            # Triangulate diamond-cut facets cleanly for crisp crystal highlights.
            bm.faces.new((r0[s], r0[nxt], r1[s]))
            bm.faces.new((r0[nxt], r1[nxt], r1[s]))
    for s in range(segments):
        nxt = (s + 1) % segments
        bm.faces.new((rings[-1][s], rings[-1][nxt], v_top))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new('Body')
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(body_mat)

    body_obj = bpy.data.objects.new('Body', mesh)
    bpy.context.collection.objects.link(body_obj)
    set_shading(body_obj, False)

    weights = []
    for v in mesh.vertices:
        t = smoothstep((v.co.z - 0.19) / 0.15)
        weights.append({'Pelvis': 1.0 - t, 'Torso': t})
    skin_weighted(body_obj, rig, weights)

    # Bright pale crystal-faceted belly plate integrated cleanly on the front of the torso.
    belly = ico('Belly', (0.0, -0.092, 0.228), (0.148, 0.122, 0.148), belly_mat, subdivisions=2)
    set_shading(belly, False)
    belly_weights = []
    for v in belly.data.vertices:
        t = smoothstep((v.co.z - 0.18) / 0.14)
        belly_weights.append({'Pelvis': 1.0 - t, 'Torso': t})
    skin_weighted(belly, rig, belly_weights)


def _build_head(rig, mats):
    """Build Concept B's smooth, round, pale frosty face framed by dense crystal tufts."""
    (
        _body,
        _belly,
        face_mat,
        crys_bright,
        crys_mid,
        crys_sea,
        eye_rim,
        eye_glow,
        eye_inner,
        eye_highlight,
        cheek_glow,
        feature_dark,
        _paw_toe_mat,
    ) = mats

    # Plump, smooth, round chubby head (wider than tall, gently flattened front—no snout!).
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=4, radius=1.0)
    for v in bm.verts:
        x, y, z = v.co.x, v.co.y, v.co.z
        nx = x * 0.195
        ny = y * 0.165
        nz = z * 0.152
        # Soft round cheek fullness on lower left/right sides.
        cheek = max(0.0, -z + 0.15) * (abs(x) ** 1.2)
        nx += math.copysign(0.016 * cheek, x)
        # Gently flatten the very front (-Y) so the face reads cute, broad, and open.
        if y < -0.55:
            ny = -0.55 * 0.165 + (y + 0.55) * 0.115
        v.co = Vector((nx, ny - 0.042, nz + 0.448))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new('Head core')
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(face_mat)
    head = bpy.data.objects.new('Head core', mesh)
    bpy.context.collection.objects.link(head)
    set_shading(head, True)
    skin(head, rig, 'Head')

    # Cute tiny nose sitting flush on the smooth round face (no snout bump!).
    nose = _smooth_sphere('Nose', (0.0, -0.192, 0.432), (0.014, 0.008, 0.009), feature_dark, 2)
    skin(nose, rig, 'Head')

    # Adorable `:3` ("w"-shaped) smile curve directly below the nose!
    smile_l = _smooth_curve_stroke(
        'Smile L',
        [
            (0.0, -0.194, 0.415),
            (0.012, -0.193, 0.405),
            (0.026, -0.190, 0.404),
            (0.038, -0.184, 0.411),
        ],
        0.0042,
        feature_dark,
    )
    skin(smile_l, rig, 'Head')
    smile_r = _smooth_curve_stroke(
        'Smile R',
        [
            (0.0, -0.194, 0.415),
            (-0.012, -0.193, 0.405),
            (-0.026, -0.190, 0.404),
            (-0.038, -0.184, 0.411),
        ],
        0.0042,
        feature_dark,
    )
    skin(smile_r, rig, 'Head')
    # Tiny vertical stem connecting nose to the center of the `:3` smile.
    philtrum = _smooth_curve_stroke(
        'Philtrum',
        [(0.0, -0.193, 0.428), (0.0, -0.194, 0.414)],
        0.0036,
        feature_dark,
    )
    skin(philtrum, rig, 'Head')

    # Luminous faceted aquamarine gemstone eyes (mystical cabochon gems, not cartoon eyeballs).
    for side, suffix in ((-1, 'R'), (1, 'L')):
        yaw = side * -0.22
        eye_rot = (0.02, side * 0.05, yaw)
        eye_center = Vector((side * 0.088, -0.156, 0.459))
        eye_frame = Euler(eye_rot, 'XYZ').to_matrix()
        eye_normal = eye_frame @ Vector((0.0, -1.0, 0.0))
        eye_up = eye_frame @ Vector((0.0, 0.0, 1.0))
        eye_right = eye_frame @ Vector((1.0, 0.0, 0.0))

        # Sleek, thin dark navy-teal bezel setting hugging the perimeter of the gemstone.
        bezel = _smooth_sphere(
            f'Eye bezel {suffix}',
            eye_center + eye_up * 0.0015,
            (0.048, 0.010, 0.043),
            eye_rim,
            3,
        )
        bezel.rotation_euler = eye_rot
        skin(bezel, rig, 'Head')

        # Main cut-faceted cerulean-teal aquamarine gemstone filling ~88% of the bezel.
        gem_outer = _gem_cabochon(
            f'Eye gem {suffix}',
            eye_center + eye_normal * 0.005,
            (0.044, 0.015, 0.039),
            eye_rot,
            eye_inner,
            sides=10,
            table_frac=0.66,
        )
        skin(gem_outer, rig, 'Head')

        # Radiant turquoise-cyan internal caustic core glowing through the lower-center of the gem.
        gem_core = _gem_cabochon(
            f'Eye core {suffix}',
            eye_center + eye_normal * 0.010 - eye_up * 0.006,
            (0.032, 0.012, 0.025),
            eye_rot,
            eye_glow,
            sides=8,
            table_frac=0.62,
        )
        skin(gem_core, rig, 'Head')

        # Soft bright aqua caustic gleam along the bottom crystal bevel.
        gem_gleam = _gem_cabochon(
            f'Eye gleam {suffix}',
            eye_center + eye_normal * 0.013 - eye_up * 0.015,
            (0.018, 0.008, 0.009),
            eye_rot,
            eye_highlight,
            sides=6,
            table_frac=0.55,
        )
        skin(gem_gleam, rig, 'Head')

        # Crisp white faceted specular reflection on the upper-left crown of the gemstone.
        glint_big = _gem_cabochon(
            f'Eye glint big {suffix}',
            eye_center + eye_normal * 0.016 - eye_right * 0.013 + eye_up * 0.013,
            (0.009, 0.005, 0.0075),
            eye_rot,
            eye_highlight,
            sides=6,
            table_frac=0.55,
        )
        skin(glint_big, rig, 'Head')

        # Subtle secondary pinpoint sparkle on the opposite lower-right edge.
        glint_small = _gem_cabochon(
            f'Eye glint small {suffix}',
            eye_center + eye_normal * 0.016 + eye_right * 0.015 - eye_up * 0.006,
            (0.0045, 0.0035, 0.0045),
            eye_rot,
            eye_highlight,
            sides=6,
            table_frac=0.55,
        )
        skin(glint_small, rig, 'Head')

        # Soft glowing aqua oval cheek blush seated flush under the outer corner of each eye.
        cheek_pos, _, _, cheek_rot = place_on_surface(
            head,
            (side * 0.122, -0.40, 0.410),
            (0.0, 1.0, 0.0),
            inset=0.004,
            facing_axis='-Y',
        )
        cheek = _smooth_sphere(
            f'Cheek {suffix}',
            cheek_pos,
            (0.028, 0.009, 0.015),
            cheek_glow,
            3,
        )
        cheek.rotation_euler = cheek_rot
        skin(cheek, rig, 'Head')

        # Subtle pale ice-crystal brow fleck seated flush above each eye (Concept B detail).
        brow_pos, _, _, brow_rot = place_on_surface(
            head,
            (side * 0.072, -0.40, 0.514),
            (0.0, 1.0, 0.0),
            inset=0.003,
            facing_axis='-Y',
        )
        brow = _smooth_sphere(
            f'Brow fleck {suffix}',
            brow_pos,
            (0.016, 0.008, 0.012),
            crys_mid,
            2,
        )
        brow.rotation_euler = brow_rot
        skin(brow, rig, 'Head')

    # Lush necklace ruff of broad, plump crystal diamonds directly under the chin & cheeks.
    ruff_specs = [
        (0.0, -0.135, 0.342, 0.0, -0.210, 0.285, 0.044, 0.026, crys_bright),
        (0.052, -0.132, 0.348, 0.088, -0.198, 0.298, 0.040, 0.024, crys_mid),
        (-0.052, -0.132, 0.348, -0.088, -0.198, 0.298, 0.040, 0.024, crys_mid),
        (0.105, -0.115, 0.362, 0.162, -0.168, 0.322, 0.040, 0.024, crys_bright),
        (-0.105, -0.115, 0.362, -0.162, -0.168, 0.322, 0.040, 0.024, crys_bright),
        (0.148, -0.088, 0.388, 0.218, -0.125, 0.358, 0.040, 0.024, crys_sea),
        (-0.148, -0.088, 0.388, -0.218, -0.125, 0.358, 0.040, 0.024, crys_sea),
        (0.172, -0.052, 0.420, 0.245, -0.068, 0.405, 0.040, 0.025, crys_bright),
        (-0.172, -0.052, 0.420, -0.245, -0.068, 0.405, 0.040, 0.025, crys_bright),
    ]
    for idx, (bx, by, bz, tx, ty, tz, w, th, mat) in enumerate(ruff_specs):
        shard = _crystal_tuft(f'Ruff crystal {idx}', (bx, by, bz), (tx, ty, tz), w, th, mat)
        skin(shard, rig, 'Head')

    # Plump, tightly shingled crystal crown framing the round forehead and sides (Concept B hairdo).
    crown_specs = [
        # Front hairline crest (framing forehead cleanly above the eyes).
        (0.0, -0.112, 0.530, 0.0, -0.128, 0.628, 0.052, 0.036, crys_bright),
        (0.062, -0.108, 0.522, 0.110, -0.118, 0.618, 0.048, 0.034, crys_mid),
        (-0.062, -0.108, 0.522, -0.110, -0.118, 0.618, 0.048, 0.034, crys_mid),
        (0.122, -0.092, 0.502, 0.192, -0.098, 0.578, 0.046, 0.032, crys_bright),
        (-0.122, -0.092, 0.502, -0.192, -0.098, 0.578, 0.046, 0.032, crys_bright),
        (0.162, -0.065, 0.468, 0.240, -0.065, 0.520, 0.044, 0.030, crys_sea),
        (-0.162, -0.065, 0.468, -0.240, -0.065, 0.520, 0.044, 0.030, crys_sea),
        # Mid-crown overlapping row (taller central crystal peak like Concept B!).
        (0.0, -0.040, 0.545, 0.0, -0.010, 0.662, 0.058, 0.040, crys_bright),
        (0.072, -0.035, 0.535, 0.142, -0.005, 0.638, 0.054, 0.036, crys_bright),
        (-0.072, -0.035, 0.535, -0.142, -0.005, 0.638, 0.054, 0.036, crys_bright),
        (0.142, -0.025, 0.502, 0.228, 0.002, 0.575, 0.050, 0.034, crys_mid),
        (-0.142, -0.025, 0.502, -0.228, 0.002, 0.575, 0.050, 0.034, crys_mid),
        (0.168, -0.015, 0.452, 0.255, 0.012, 0.495, 0.046, 0.032, crys_bright),
        (-0.168, -0.015, 0.452, -0.255, 0.012, 0.495, 0.046, 0.032, crys_bright),
        # Rear crown row sweeping cleanly into the back coat.
        (0.0, 0.030, 0.532, 0.0, 0.105, 0.635, 0.058, 0.040, crys_mid),
        (0.078, 0.028, 0.518, 0.158, 0.095, 0.605, 0.054, 0.036, crys_bright),
        (-0.078, 0.028, 0.518, -0.158, 0.095, 0.605, 0.054, 0.036, crys_bright),
        (0.145, 0.025, 0.478, 0.235, 0.082, 0.538, 0.050, 0.034, crys_sea),
        (-0.145, 0.025, 0.478, -0.235, 0.082, 0.538, 0.050, 0.034, crys_sea),
    ]
    for idx, (bx, by, bz, tx, ty, tz, w, th, mat) in enumerate(crown_specs):
        shard = _crystal_tuft(f'Crown crystal {idx}', (bx, by, bz), (tx, ty, tz), w, th, mat)
        skin(shard, rig, 'Head')


def _build_back_crystals_and_tail(rig, mats):
    """Build Concept B's tight, shingled frost-crystal coat and stubby tail tuft."""
    _, _, _, crys_bright, crys_mid, crys_sea, _, _, _, _, _, _, _ = mats

    # Plump, stout overlapping crystal scales hugging the shoulders and back (skin to Torso).
    torso_crystals = [
        # Upper back row.
        (0.0, 0.095, 0.455, 0.0, 0.195, 0.540, 0.060, 0.040, crys_bright),
        (0.082, 0.082, 0.445, 0.168, 0.165, 0.515, 0.054, 0.036, crys_mid),
        (-0.082, 0.082, 0.445, -0.168, 0.165, 0.515, 0.054, 0.036, crys_mid),
        (0.148, 0.045, 0.405, 0.242, 0.105, 0.455, 0.050, 0.034, crys_bright),
        (-0.148, 0.045, 0.405, -0.242, 0.105, 0.455, 0.050, 0.034, crys_bright),
        # Mid-upper back row.
        (0.0, 0.140, 0.392, 0.0, 0.252, 0.462, 0.062, 0.042, crys_mid),
        (0.088, 0.125, 0.382, 0.188, 0.222, 0.438, 0.056, 0.038, crys_bright),
        (-0.088, 0.125, 0.382, -0.188, 0.222, 0.438, 0.056, 0.038, crys_bright),
        (0.158, 0.072, 0.342, 0.262, 0.142, 0.382, 0.052, 0.034, crys_sea),
        (-0.158, 0.072, 0.342, -0.262, 0.142, 0.382, 0.052, 0.034, crys_sea),
        # Shoulder side scales.
        (0.172, 0.005, 0.352, 0.255, 0.038, 0.382, 0.046, 0.032, crys_bright),
        (-0.172, 0.005, 0.352, -0.255, 0.038, 0.382, 0.046, 0.032, crys_bright),
        # Lower-mid back row.
        (0.0, 0.172, 0.325, 0.0, 0.285, 0.382, 0.060, 0.040, crys_bright),
        (0.095, 0.158, 0.315, 0.198, 0.255, 0.362, 0.056, 0.038, crys_sea),
        (-0.095, 0.158, 0.315, -0.198, 0.255, 0.362, 0.056, 0.038, crys_sea),
        (0.168, 0.102, 0.282, 0.268, 0.175, 0.312, 0.050, 0.034, crys_mid),
        (-0.168, 0.102, 0.282, -0.268, 0.175, 0.312, 0.050, 0.034, crys_mid),
    ]
    for idx, (bx, by, bz, tx, ty, tz, w, th, mat) in enumerate(torso_crystals):
        shard = _crystal_tuft(f'Back crystal {idx}', (bx, by, bz), (tx, ty, tz), w, th, mat)
        skin(shard, rig, 'Torso')

    # Lower back / rump crystal scales (skin to Pelvis).
    pelvis_crystals = [
        (0.0, 0.188, 0.262, 0.0, 0.300, 0.305, 0.058, 0.038, crys_mid),
        (0.095, 0.172, 0.252, 0.198, 0.272, 0.288, 0.054, 0.036, crys_bright),
        (-0.095, 0.172, 0.252, -0.198, 0.272, 0.288, 0.054, 0.036, crys_bright),
        (0.168, 0.118, 0.225, 0.262, 0.192, 0.242, 0.048, 0.032, crys_sea),
        (-0.168, 0.118, 0.225, -0.262, 0.192, 0.242, 0.048, 0.032, crys_sea),
        (0.165, 0.050, 0.228, 0.248, 0.092, 0.236, 0.044, 0.030, crys_bright),
        (-0.165, 0.050, 0.228, -0.248, 0.092, 0.236, 0.044, 0.030, crys_bright),
    ]
    for idx, (bx, by, bz, tx, ty, tz, w, th, mat) in enumerate(pelvis_crystals):
        shard = _crystal_tuft(f'Rump crystal {idx}', (bx, by, bz), (tx, ty, tz), w, th, mat)
        skin(shard, rig, 'Pelvis')

    # Cute stubby crystal tail tuft (skin to Tail).
    tail_specs = [
        (0.0, 0.200, 0.185, 0.0, 0.312, 0.238, 0.042, 0.030, crys_bright),
        (0.036, 0.195, 0.180, 0.094, 0.295, 0.218, 0.036, 0.026, crys_mid),
        (-0.036, 0.195, 0.180, -0.094, 0.295, 0.218, 0.036, 0.026, crys_mid),
        (0.0, 0.195, 0.158, 0.0, 0.295, 0.172, 0.038, 0.028, crys_sea),
        (0.026, 0.195, 0.205, 0.064, 0.285, 0.262, 0.032, 0.022, crys_bright),
        (-0.026, 0.195, 0.205, -0.064, 0.285, 0.262, 0.032, 0.022, crys_bright),
    ]
    for idx, (bx, by, bz, tx, ty, tz, w, th, mat) in enumerate(tail_specs):
        shard = _crystal_tuft(f'Tail crystal {idx}', (bx, by, bz), (tx, ty, tz), w, th, mat)
        skin(shard, rig, 'Tail')


def _build_limbs(rig, mats):
    """Build crisp, crystal-faceted arms, thighs, and feet matching Concept B's sculpted ice limbs."""
    body, belly, _, _, _, _, _, _, _, _, _, _, paw_toe_mat = mats

    for side, suffix in ((-1, 'R'), (1, 'L')):
        # Short, cute crystal-faceted arms held inward over the chest.
        arm = _faceted_limb(
            f'Arm {suffix}',
            (side * 0.140, -0.072, 0.312),
            (side * 0.092, -0.178, 0.222),
            0.052,
            0.038,
            belly,
            segments=7,
        )
        skin(arm, rig, f'Arm{suffix}')

        paw = ico(
            f'Paw {suffix}',
            (side * 0.086, -0.192, 0.208),
            (0.038, 0.040, 0.030),
            belly,
            subdivisions=1,
        )
        set_shading(paw, False)
        skin(paw, rig, f'Arm{suffix}')

        # Three tiny pale frosted front paw toes.
        for t_idx, tx in enumerate((-0.018, 0.0, 0.018)):
            toe = ico(
                f'Paw toe {suffix} {t_idx}',
                (side * 0.086 + tx, -0.220, 0.198),
                (0.009, 0.016, 0.009),
                paw_toe_mat,
                subdivisions=1,
            )
            set_shading(toe, False)
            skin(toe, rig, f'Arm{suffix}')

        # Bold, crystal-faceted hopping hind thigh (broad gem-like planes like Concept B!).
        thigh = ico(
            f'Thigh {suffix}',
            (side * 0.148, 0.015, 0.148),
            (0.090, 0.104, 0.098),
            body,
            subdivisions=1,
        )
        set_shading(thigh, False)
        skin(thigh, rig, f'Leg{suffix}')

        # Faceted lower shin down to ankle.
        shin = _faceted_limb(
            f'Shin {suffix}',
            (side * 0.138, 0.015, 0.125),
            (side * 0.132, 0.000, 0.048),
            0.056,
            0.044,
            body,
            segments=7,
        )
        skin(shin, rig, f'Leg{suffix}')

        # Broad faceted hopping hind foot grounded cleanly at z = 0.0.
        foot = ico(
            f'Foot {suffix}',
            (side * 0.132, -0.048, 0.034),
            (0.064, 0.096, 0.034),
            belly,
            subdivisions=2,
        )
        set_shading(foot, False)
        skin(foot, rig, f'Foot{suffix}')

        # Three faceted hind toes grounded cleanly above z = 0.0.
        for t_idx, (tx, ty) in enumerate(((-0.032, -0.118), (0.0, -0.132), (0.032, -0.118))):
            toe = ico(
                f'Foot toe {suffix} {t_idx}',
                (side * 0.132 + tx, ty, 0.022),
                (0.016, 0.024, 0.016),
                paw_toe_mat,
                subdivisions=1,
            )
            set_shading(toe, False)
            skin(toe, rig, f'Foot{suffix}')


def _animate_idle(rig):
    """96 frames @ 60 fps = 1.60 s: gentle breathing bob, curious head tilt, tiny tail twitch."""
    frames = 96
    new_action(rig, 'FrostPuffIdle')
    for frame in range(frames + 1):
        phase = frame / frames * math.tau
        breath = math.sin(phase * 2.0)
        look = math.sin(phase)

        key_pose(rig.pose.bones['Root'], Vector((0.0, 0.0, 0.0)), Matrix.Identity(3), frame)
        key_pose(
            rig.pose.bones['Pelvis'],
            Vector((0.0, 0.0, 0.008 * breath)),
            Matrix.Rotation(0.02 * breath, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Torso'],
            Vector((0.0, 0.0, 0.005 * breath)),
            Matrix.Rotation(0.03 * breath, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Head'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.14 * look, 3, 'Z')
            @ Matrix.Rotation(0.07 * math.sin(phase + 0.6), 3, 'Y')
            @ Matrix.Rotation(-0.04 * breath, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Tail'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.12 * math.sin(phase * 3.0), 3, 'X')
            @ Matrix.Rotation(0.08 * look, 3, 'Z'),
            frame,
        )
        for side, suffix in ((-1, 'R'), (1, 'L')):
            key_pose(
                rig.pose.bones[f'Arm{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(0.08 * breath, 3, 'X')
                @ Matrix.Rotation(side * 0.04 * look, 3, 'Y'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Leg{suffix}'],
                Vector((0.0, 0.0, -0.008 * breath)),
                Matrix.Identity(3),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Foot{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Identity(3),
                frame,
            )


def _animate_startle(rig):
    """24 frames @ 60 fps = 0.40 s: quick startle crouch, little pop-up hop, alert landing."""
    frames = 24
    new_action(rig, 'FrostPuffStartle')
    for frame in range(frames + 1):
        u = frame / frames
        if u < 0.25:
            t = smoothstep(u / 0.25)
            z_off = lerp(0.0, -0.035, t)
            pitch = lerp(0.0, 0.14, t)
            head_pitch = lerp(0.0, -0.18, t)
            arm_splay = lerp(0.0, 0.22, t)
            leg_ext = lerp(0.0, -0.12, t)
            tail_up = lerp(0.0, 0.25, t)
        elif u < 0.65:
            t = (u - 0.25) / 0.40
            arc = math.sin(t * math.pi)
            z_off = -0.035 * (1.0 - t) + 0.17 * arc
            pitch = lerp(0.14, -0.10, arc)
            head_pitch = -0.22 * arc
            arm_splay = 0.22 + 0.42 * arc
            leg_ext = 0.48 * arc
            tail_up = 0.45 * arc
        else:
            t = smoothstep((u - 0.65) / 0.35)
            z_off = -0.025 * math.sin(t * math.pi)
            pitch = lerp(-0.04, 0.06, t)
            head_pitch = lerp(-0.12, -0.06, t)
            arm_splay = lerp(0.20, 0.08, t)
            leg_ext = lerp(0.08, 0.0, t)
            tail_up = lerp(0.22, 0.10, t)

        key_pose(
            rig.pose.bones['Root'],
            Vector((0.0, 0.0, max(0.0, z_off))),
            Matrix.Identity(3),
            frame,
        )
        crouch_z = min(0.0, z_off)
        key_pose(
            rig.pose.bones['Pelvis'],
            Vector((0.0, 0.0, crouch_z)),
            Matrix.Rotation(pitch, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Torso'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(pitch * 0.5, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Head'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(head_pitch, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Tail'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(tail_up, 3, 'X'),
            frame,
        )
        for side, suffix in ((-1, 'R'), (1, 'L')):
            key_pose(
                rig.pose.bones[f'Arm{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(-arm_splay * 0.6, 3, 'X')
                @ Matrix.Rotation(side * arm_splay, 3, 'Y'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Leg{suffix}'],
                Vector((0.0, 0.0, -crouch_z)),
                Matrix.Rotation(-leg_ext, 3, 'X'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Foot{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(-leg_ext * 0.55, 3, 'X'),
                frame,
            )


def _animate_hop(rig):
    """30 frames @ 60 fps = 0.50 s: energetic bounding hop cycle matching Concept B's flee pose."""
    frames = 30
    new_action(rig, 'FrostPuffHop')
    for frame in range(frames + 1):
        u = frame / frames
        air = math.sin(u * math.pi)
        stretch = math.sin(u * math.pi * 2.0)

        root_z = 0.24 * (air**1.15)
        crouch_z = -0.042 * (1.0 - air)
        body_pitch = lerp(0.20, 0.52, air) - 0.10 * stretch
        head_pitch = -body_pitch * 0.55
        leg_kick = lerp(-0.22, 0.82, air) - 0.14 * stretch
        foot_point = lerp(0.18, 0.52, air)
        arm_reach = lerp(-0.15, -0.68, air)
        tail_bob = 0.28 * air - 0.16 * stretch

        key_pose(
            rig.pose.bones['Root'],
            Vector((0.0, 0.0, root_z)),
            Matrix.Identity(3),
            frame,
        )
        key_pose(
            rig.pose.bones['Pelvis'],
            Vector((0.0, 0.0, crouch_z)),
            Matrix.Rotation(body_pitch, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Torso'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.10 * air, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Head'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(head_pitch, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Tail'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(tail_bob, 3, 'X'),
            frame,
        )
        for side, suffix in ((-1, 'R'), (1, 'L')):
            key_pose(
                rig.pose.bones[f'Arm{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(arm_reach, 3, 'X') @ Matrix.Rotation(side * 0.18 * air, 3, 'Y'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Leg{suffix}'],
                Vector((0.0, 0.0, -crouch_z)),
                Matrix.Rotation(-leg_kick, 3, 'X'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Foot{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(-foot_point, 3, 'X'),
                frame,
            )


def _animate_death(rig):
    """36 frames @ 60 fps = 0.60 s: gentle flop onto its side, resting cleanly on z >= 0."""
    frames = 36
    new_action(rig, 'FrostPuffDeath')
    for frame in range(frames + 1):
        u = smoothstep(frame / frames)
        roll = 1.48 * u
        root_z = 0.06 * math.sin(u * math.pi) + 0.22 * u
        pelvis_z = -0.02 * u

        key_pose(
            rig.pose.bones['Root'],
            Vector((0.0, 0.0, root_z)),
            Matrix.Rotation(roll, 3, 'Y') @ Matrix.Rotation(0.18 * u, 3, 'Z'),
            frame,
        )
        key_pose(
            rig.pose.bones['Pelvis'],
            Vector((0.0, 0.0, pelvis_z)),
            Matrix.Rotation(0.10 * u, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Torso'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.08 * u, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Head'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(0.18 * u, 3, 'X'),
            frame,
        )
        key_pose(
            rig.pose.bones['Tail'],
            Vector((0.0, 0.0, 0.0)),
            Matrix.Rotation(-0.20 * u, 3, 'X'),
            frame,
        )
        for side, suffix in ((-1, 'R'), (1, 'L')):
            key_pose(
                rig.pose.bones[f'Arm{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(0.32 * u, 3, 'X') @ Matrix.Rotation(side * 0.20 * u, 3, 'Y'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Leg{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(0.35 * u, 3, 'X'),
                frame,
            )
            key_pose(
                rig.pose.bones[f'Foot{suffix}'],
                Vector((0.0, 0.0, 0.0)),
                Matrix.Rotation(0.25 * u, 3, 'X'),
                frame,
            )


def _assert_contract(rig):
    idle_min, idle_max = assert_grounded(rig, 'FrostPuffIdle', 0, target_z=0.0, tolerance=0.025)
    for action_name, end_frame in (('FrostPuffIdle', 96), ('FrostPuffHop', 30)):
        assert_loop_seam(rig, action_name, end_frame)

    hop_min, hop_max = scene_bounds(rig, 'FrostPuffHop', 15)
    death_min, death_max = scene_bounds(rig, 'FrostPuffDeath', 36)
    print(
        f'FrostPuff bounds — idle: ({idle_min.x:.2f}..{idle_max.x:.2f}, '
        f'{idle_min.y:.2f}..{idle_max.y:.2f}, {idle_min.z:.2f}..{idle_max.z:.2f}); '
        f'hop_peak_min_z={hop_min.z:.2f}, hop_peak_max_z={hop_max.z:.2f}; '
        f'death_z=({death_min.z:.2f}..{death_max.z:.2f})'
    )


def build():
    """Build the Frost Puff armature, geometry, and four animation actions in the active scene."""
    bpy.context.scene.render.fps = 60

    # Bright snowy frost-white / pale silver-ice palette calibrated for Nivalis's dim polar night.
    # Gentle frost luminescence keeps the creature snowy white like Concept B under game lighting,
    # while staying far quieter than waystones or combat telegraphs.
    body = material(
        'Frost puff body', (0.80, 0.85, 0.94), emission=0.16, roughness=0.34, metal=0.04
    )
    belly = material(
        'Frost puff belly', (0.92, 0.96, 1.00), emission=0.22, roughness=0.34, metal=0.02
    )
    face = material('Frost puff face', (0.95, 0.98, 1.00), emission=0.26, roughness=0.44, metal=0.0)
    crys_bright = material(
        'Frost crystal bright', (0.98, 0.99, 1.00), emission=0.40, roughness=0.20, metal=0.04
    )
    crys_mid = material(
        'Frost crystal mid', (0.82, 0.93, 1.00), emission=0.28, roughness=0.24, metal=0.06
    )
    crys_sea = material(
        'Frost crystal sea', (0.66, 0.86, 0.96), emission=0.20, roughness=0.28, metal=0.06
    )
    eye_rim = material('Frost puff eye bezel', (0.04, 0.10, 0.18), roughness=0.28, metal=0.10)
    eye_inner = material(
        'Frost puff eye gem', (0.06, 0.56, 0.74), emission=0.80, roughness=0.08, metal=0.18
    )
    eye_glow = material(
        'Frost puff eye core', (0.30, 0.94, 1.00), emission=1.55, roughness=0.06, metal=0.08
    )
    eye_highlight = material(
        'Frost puff eye highlight', (0.94, 0.99, 1.00), emission=2.1, roughness=0.04
    )
    cheek_glow = material('Frost puff cheek', (0.48, 0.92, 0.98), emission=0.45, roughness=0.45)
    feature_dark = material('Frost puff slate detail', (0.22, 0.26, 0.34), roughness=0.52)
    paw_toe = material('Frost puff paw detail', (0.56, 0.63, 0.74), emission=0.08, roughness=0.42)

    mats = (
        body,
        belly,
        face,
        crys_bright,
        crys_mid,
        crys_sea,
        eye_rim,
        eye_glow,
        eye_inner,
        eye_highlight,
        cheek_glow,
        feature_dark,
        paw_toe,
    )

    rig = _build_rig()
    _build_body(rig, mats)
    _build_head(rig, mats)
    _build_back_crystals_and_tail(rig, mats)
    _build_limbs(rig, mats)

    rig.animation_data_create()
    _animate_idle(rig)
    _animate_startle(rig)
    _animate_hop(rig)
    _animate_death(rig)
    _assert_contract(rig)

    reset_pose(rig)


def _cut_eye_gem(name, center, radii, rot_euler, mats, sides=12):
    """Build a single cohesive multi-faceted aquamarine gemstone eye facing local -Y.

    ``mats`` is ``(sapphire_deep, gem_mid, gem_aqua, gem_core, gem_highlight)`` assigned
    per geometric facet so upper crown planes read deep oceanic sapphire, mid crown planes
    catch crisp aquamarine facets, and the lower heart glows with internal caustic fire.
    """
    rx, ry, rz = radii
    bm = bmesh.new()

    v_front = bm.verts.new((0.0, -ry, 0.0))
    v_back = bm.verts.new((0.0, ry * 0.88, 0.0))

    def ring_at(scale_xz, y_frac, phase=0.0):
        verts = []
        for i in range(sides):
            a = i * math.tau / sides + phase
            ca = math.cos(a)
            sa = math.sin(a)
            # Subtle almond/oval eye taper at outer X corners (keeps it mystical, not round).
            pinch = 1.0 - 0.06 * (ca * ca) * (1.0 - abs(sa))
            verts.append(
                bm.verts.new(
                    (
                        ca * rx * scale_xz,
                        ry * y_frac,
                        sa * rz * scale_xz * pinch,
                    )
                )
            )
        return verts

    half_step = math.pi / sides
    ring_pav = ring_at(0.60, 0.56, half_step)
    ring_girdle = ring_at(1.00, 0.00, 0.0)
    ring_crown = ring_at(0.80, -0.46, half_step)
    ring_star = ring_at(0.54, -0.78, 0.0)
    ring_table = ring_at(0.28, -0.95, half_step)

    def stitch_staggered(r_a, r_b, tag):
        tagged = []
        for i in range(sides):
            nxt = (i + 1) % sides
            f0 = bm.faces.new((r_a[i], r_a[nxt], r_b[i]))
            f1 = bm.faces.new((r_a[nxt], r_b[nxt], r_b[i]))
            tagged.append((f0, tag, i, 0))
            tagged.append((f1, tag, i, 1))
        return tagged

    tagged_faces = []
    for i in range(sides):
        nxt = (i + 1) % sides
        tagged_faces.append((bm.faces.new((v_back, ring_pav[i], ring_pav[nxt])), 'pav', i, 0))
    tagged_faces.extend(stitch_staggered(ring_pav, ring_girdle, 'pav'))
    tagged_faces.extend(stitch_staggered(ring_girdle, ring_crown, 'outer_crown'))
    tagged_faces.extend(stitch_staggered(ring_crown, ring_star, 'mid_crown'))
    tagged_faces.extend(stitch_staggered(ring_star, ring_table, 'star'))
    for i in range(sides):
        nxt = (i + 1) % sides
        tagged_faces.append(
            (bm.faces.new((ring_table[i], ring_table[nxt], v_front)), 'table', i, 0)
        )

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)

    # Assign per-facet gemstone materials based on band and vertical position (z in local space):
    # 0 = deep sapphire, 1 = mid cerulean-aquamarine, 2 = bright aqua, 3 = luminous core, 4 = highlight
    for face, band, idx, sub in tagged_faces:
        c = face.calc_center_median()
        nz = c.z / max(rz, 1e-5)  # +1 top of eye, -1 bottom of eye
        nx = c.x / max(rx, 1e-5)  # -1 left, +1 right
        if band == 'pav':
            mat_idx = 0
        elif band == 'outer_crown':
            if nz > 0.15:
                mat_idx = 0
            elif nz < -0.45 and sub == 1:
                mat_idx = 2
            else:
                mat_idx = 1 if (idx + sub) % 2 == 0 else 0
        elif band == 'mid_crown':
            if nz > 0.42:
                mat_idx = 0 if sub == 0 else 1
            elif nz < -0.30:
                mat_idx = 3 if sub == 1 else 2
            else:
                mat_idx = 1 if (idx + sub) % 2 == 0 else 2
        elif band == 'star':
            # Upper-left & subtle lower-right diamond facets catch crisp glints; lower crescent glows.
            is_glint = (-0.55 < nx < -0.08 and nz > 0.18 and sub == 1) or (
                0.32 < nx < 0.62 and -0.45 < nz < -0.10 and sub == 0
            )
            if is_glint:
                mat_idx = 4
            elif nz > 0.18:
                mat_idx = 1 if (idx + sub) % 2 == 0 else 2
            elif nz < -0.15:
                mat_idx = 3
            else:
                mat_idx = 2 if sub == 0 else 3
        else:  # 'table'
            if nz < -0.02:
                mat_idx = 3
            elif nx < -0.05 and nz > 0.08:
                mat_idx = 2
            else:
                mat_idx = 2 if idx % 2 == 0 else 1
        face.material_index = mat_idx

    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    for mat in mats:
        mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.location = Vector(center)
    obj.rotation_euler = rot_euler
    set_shading(obj, False)
    return obj


def _socket_cup(name, center, radii, rot_euler, mat, sides=12):
    """Build a sleek sculpted dark-navy crystalline bezel cup cradling the gemstone eye."""
    rx, ry, rz = radii
    bm = bmesh.new()

    v_back = bm.verts.new((0.0, ry * 0.94, 0.0))
    half_step = math.pi / sides

    def ring_at(scale_xz, y_frac, phase=0.0, scallop=0.0):
        verts = []
        for i in range(sides):
            a = i * math.tau / sides + phase
            ca = math.cos(a)
            sa = math.sin(a)
            pinch = 1.0 - 0.06 * (ca * ca) * (1.0 - abs(sa))
            s = scale_xz * (1.0 + scallop * (1.0 if i % 2 == 0 else -1.0))
            verts.append(bm.verts.new((ca * rx * s, ry * y_frac, sa * rz * s * pinch)))
        return verts

    ring_base = ring_at(0.62, 0.66, half_step)
    ring_mid = ring_at(1.03, 0.14, 0.0)
    ring_lip = ring_at(1.06, -0.14, half_step, scallop=0.03)
    ring_inner = ring_at(0.92, -0.06, half_step)
    v_well = bm.verts.new((0.0, ry * 0.28, 0.0))

    def stitch_staggered(r_a, r_b):
        for i in range(sides):
            nxt = (i + 1) % sides
            bm.faces.new((r_a[i], r_a[nxt], r_b[i]))
            bm.faces.new((r_a[nxt], r_b[nxt], r_b[i]))

    for i in range(sides):
        nxt = (i + 1) % sides
        bm.faces.new((v_back, ring_base[i], ring_base[nxt]))
    stitch_staggered(ring_base, ring_mid)
    stitch_staggered(ring_mid, ring_lip)
    for i in range(sides):
        nxt = (i + 1) % sides
        bm.faces.new((ring_lip[i], ring_lip[nxt], ring_inner[nxt], ring_inner[i]))
        bm.faces.new((ring_inner[i], ring_inner[nxt], v_well))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.location = Vector(center)
    obj.rotation_euler = rot_euler
    set_shading(obj, False)
    return obj


def _center_pickup_on_ground():
    """Apply rotation/scale, center horizontally at the origin, and rest cleanly on z = 0."""
    bpy.context.view_layer.update()
    meshes = [obj for obj in bpy.context.scene.objects if obj.type == 'MESH']
    if not meshes:
        raise ValueError('Cannot ground an empty pickup scene')
    with bpy.context.temp_override(active_object=meshes[0], selected_editable_objects=meshes):
        bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    bpy.context.view_layer.update()
    world_verts = [obj.matrix_world @ v.co for obj in meshes for v in obj.data.vertices]
    min_x = min(v.x for v in world_verts)
    max_x = max(v.x for v in world_verts)
    min_y = min(v.y for v in world_verts)
    max_y = max(v.y for v in world_verts)
    min_z = min(v.z for v in world_verts)
    max_z = max(v.z for v in world_verts)
    shift = Vector((-(min_x + max_x) * 0.5, -(min_y + max_y) * 0.5, -min_z))
    for obj in meshes:
        obj.location += shift
    bpy.context.view_layer.update()
    print(
        f'FrostPuffEye pickup bounds — '
        f'size=({max_x - min_x:.3f}, {max_y - min_y:.3f}, {max_z - min_z:.3f}) m'
    )


def build_eye_pickup():
    """Build the rare Frost Puff Eye gemstone trophy pickup and save/export it."""
    # Match the Frost Puff's mystical aquamarine gemstone eye & snowy frost-crystal palette,
    # graded across cut facets so every bevel reads crisply under polar-night lighting.
    eye_rim = material('Frost puff eye bezel', (0.030, 0.072, 0.140), roughness=0.22, metal=0.28)
    eye_clasp = material(
        'Frost puff eye clasp', (0.20, 0.44, 0.60), emission=0.22, roughness=0.18, metal=0.45
    )
    gem_sapphire = material(
        'Frost puff eye sapphire', (0.018, 0.18, 0.36), emission=0.14, roughness=0.07, metal=0.34
    )
    gem_mid = material(
        'Frost puff eye gem', (0.045, 0.44, 0.66), emission=0.34, roughness=0.06, metal=0.26
    )
    gem_aqua = material(
        'Frost puff eye aqua', (0.12, 0.76, 0.90), emission=0.72, roughness=0.05, metal=0.16
    )
    gem_core = material(
        'Frost puff eye core', (0.34, 0.96, 1.00), emission=1.55, roughness=0.04, metal=0.08
    )
    gem_highlight = material(
        'Frost puff eye highlight', (0.95, 0.99, 1.00), emission=2.20, roughness=0.03
    )
    crys_bright = material(
        'Frost crystal bright', (0.94, 0.98, 1.00), emission=0.28, roughness=0.20, metal=0.06
    )
    crys_mid = material(
        'Frost crystal mid', (0.76, 0.90, 0.99), emission=0.20, roughness=0.24, metal=0.08
    )
    crys_sea = material(
        'Frost crystal sea', (0.48, 0.78, 0.92), emission=0.16, roughness=0.28, metal=0.10
    )

    # Negative X rotation tilts local -Y upward toward +Z so the cut gemstone eye faces
    # forward and up (~38 deg) toward both third-person players and front/3-4 cameras.
    eye_center = Vector((0.0, -0.005, 0.092))
    eye_rot = (math.radians(-38.0), 0.0, 0.0)
    eye_frame = Euler(eye_rot, 'XYZ').to_matrix()
    eye_normal = eye_frame @ Vector((0.0, -1.0, 0.0))
    eye_up = eye_frame @ Vector((0.0, 0.0, 1.0))
    eye_right = eye_frame @ Vector((1.0, 0.0, 0.0))

    # Sleek midnight-navy crystalline bezel cup cradling the lower/rear hemisphere of the eye.
    _socket_cup(
        'Eye bezel cup',
        eye_center - eye_normal * 0.006,
        (0.106, 0.072, 0.088),
        eye_rot,
        eye_rim,
        sides=12,
    )

    # Four subtle frosted-alloy crystal bezel prongs gripping the gem's girdle.
    for idx, angle_deg in enumerate((26.0, 154.0, 214.0, 326.0)):
        ang = math.radians(angle_deg)
        dir_ring = eye_right * math.cos(ang) * 0.105 + eye_up * math.sin(ang) * 0.087
        base = eye_center + dir_ring - eye_normal * 0.018
        tip = eye_center + dir_ring * 0.85 + eye_normal * 0.024
        _crystal_tuft(f'Bezel clasp {idx}', base, tip, 0.013, 0.010, eye_clasp, sides=5)

    # Hero 12-sided cut-faceted aquamarine gemstone eye with layered sapphire-to-caustic fire.
    _cut_eye_gem(
        'Eye gem main',
        eye_center + eye_normal * 0.004,
        (0.095, 0.068, 0.078),
        eye_rot,
        (gem_sapphire, gem_mid, gem_aqua, gem_core, gem_highlight),
        sides=12,
    )

    # Organic asymmetric frost-crystal cluster cradling the rear & flanks of the eye bezel
    # (echoing the Frost Puff's crystal tufts while leaving the gemstone face unobstructed).
    calyx_specs = [
        # Tall off-center snowy hero crystal rising behind the right-upper edge.
        (0.022, 0.044, 0.068, 0.056, 0.106, 0.194, 0.044, 0.026, crys_bright),
        # Complementary medium crest crystal leaning gently left-back.
        (-0.036, 0.042, 0.064, -0.094, 0.100, 0.164, 0.038, 0.023, crys_mid),
        # Sculpted rear center scale hugging the back of the dark bezel dome.
        (-0.004, 0.050, 0.062, -0.012, 0.136, 0.138, 0.044, 0.026, crys_bright),
        # Right flank crystal shard rooted deeply in the bezel and grounding the right side.
        (0.070, 0.020, 0.050, 0.150, 0.046, 0.094, 0.034, 0.022, crys_bright),
        # Left flank crystal shard balancing the silhouette asymmetrically.
        (-0.068, 0.012, 0.046, -0.146, 0.028, 0.080, 0.032, 0.021, crys_bright),
        # Low rear-flank grounding crystals stabilizing the cradle cleanly on the floor.
        (0.048, 0.044, 0.034, 0.118, 0.112, 0.048, 0.030, 0.019, crys_sea),
        (-0.052, 0.040, 0.032, -0.120, 0.098, 0.042, 0.028, 0.018, crys_mid),
        # Low rear keel shard completing the crystalline nest from behind.
        (0.008, 0.056, 0.030, 0.022, 0.148, 0.046, 0.034, 0.020, crys_sea),
    ]
    for idx, (bx, by, bz, tx, ty, tz, w, th, mat) in enumerate(calyx_specs):
        _crystal_tuft(f'Calyx crystal {idx}', (bx, by, bz), (tx, ty, tz), w, th, mat)

    _center_pickup_on_ground()
    save_export('frost_puff_eye')
