"""Build the Charger (Bellows) and Spitter (Fan) roach models and animation clips."""

import itertools
import math

import bmesh
import bpy
from asset_helpers import ico, material
from mathutils import Matrix, Vector

# Published geometry & anchor constants (Blender Z-up, -Y forward; glTF/Bevy Y-up, +Z forward).
CHARGER_GROUND_OFFSET = 0.34
SPITTER_GROUND_OFFSET = 0.32

FPS = 60

# Charger leg layout: (pair_idx, hip_x, hip_y, hip_z, foot_x, foot_y, femur_len, tibia_len)
# Wide crouched stance with high bent knees matching art/concepts/charger-roach-bellows.png.
CHARGER_LEGS = (
    (0, 0.34, -0.36, -0.05, 0.88, -0.58, 0.44, 0.50),
    (1, 0.42, 0.02, -0.04, 0.94, 0.04, 0.46, 0.51),
    (2, 0.36, 0.40, -0.05, 0.86, 0.62, 0.45, 0.51),
)

# Spitter leg layout: wide crouched stance matching art/concepts/spitter-roach-fan.png.
SPITTER_LEGS = (
    (0, 0.26, -0.30, -0.05, 0.78, -0.50, 0.40, 0.46),
    (1, 0.32, 0.04, -0.04, 0.84, 0.05, 0.42, 0.47),
    (2, 0.28, 0.36, -0.05, 0.76, 0.58, 0.41, 0.47),
)

# Spitter fan rib specs: (angle_deg from center +Z toward +X/-X, length_m).
# 7 russet chitin ribs spanning a broad 172-degree semicircular fan behind the head.
SPITTER_FRILL_PIVOT = Vector((0.0, -0.34, 0.05))
SPITTER_FAN_CANT_DEG = 14.0
SPITTER_RIB_SPECS = (
    (-86.0, 0.68),
    (-57.0, 0.78),
    (-28.5, 0.85),
    (0.0, 0.88),
    (28.5, 0.85),
    (57.0, 0.78),
    (86.0, 0.68),
)


def _smoothstep(t):
    u = max(0.0, min(1.0, t))
    return u * u * (3.0 - 2.0 * u)


def _lerp(a, b, t):
    return a + (b - a) * t


def _piecewise(u, knots):
    """C1-continuous piecewise smoothstep interpolation through sorted (u, value) knots."""
    if u <= knots[0][0]:
        return knots[0][1]
    for (u0, v0), (u1, v1) in itertools.pairwise(knots):
        if u <= u1:
            return _lerp(v0, v1, _smoothstep((u - u0) / (u1 - u0)))
    return knots[-1][1]


def _set_flat_shading(mesh_data):
    for poly in mesh_data.polygons:
        poly.use_smooth = False


def _skin(obj, rig, bone):
    group = obj.vertex_groups.new(name=bone)
    group.add(list(range(len(obj.data.vertices))), 1.0, 'REPLACE')
    obj.modifiers.new('Skeleton', 'ARMATURE').object = rig
    obj.parent = rig


def _skin_weighted(obj, rig, vertex_weights):
    groups = {}
    for v_idx, weights in enumerate(vertex_weights):
        for bone_name, weight in weights.items():
            if weight <= 0.0:
                continue
            if bone_name not in groups:
                groups[bone_name] = obj.vertex_groups.new(name=bone_name)
            groups[bone_name].add([v_idx], weight, 'REPLACE')
    obj.modifiers.new('Skeleton', 'ARMATURE').object = rig
    obj.parent = rig


def _new_action(rig, name):
    previous = bpy.data.actions.get(name)
    if previous is not None:
        bpy.data.actions.remove(previous)
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    rig.animation_data.action = action
    return action


def _create_mesh(name, bm, mats):
    mesh_data = bpy.data.meshes.new(name)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_data)
    bm.free()
    _set_flat_shading(mesh_data)
    mesh_data.update()
    for mat in mats:
        mesh_data.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh_data)
    bpy.context.collection.objects.link(obj)
    return obj


def _faceted_strut(name, start, end, r_start, r_end, mat, sides=6, aspect_y=1.0):
    """Build a crisp flat-shaded tapered strut between two 3D points."""
    p0 = Vector(start)
    p1 = Vector(end)
    delta = p1 - p0
    if delta.length <= 1e-4:
        return None
    z_axis = delta.normalized()
    ref = Vector((0.0, 0.0, 1.0)) if abs(z_axis.z) < 0.92 else Vector((1.0, 0.0, 0.0))
    x_axis = ref.cross(z_axis).normalized()
    y_axis = z_axis.cross(x_axis).normalized()

    bm = bmesh.new()
    ring0 = []
    ring1 = []
    for i in range(sides):
        angle = math.tau * i / sides
        radial = x_axis * math.cos(angle) + y_axis * (math.sin(angle) * aspect_y)
        ring0.append(bm.verts.new(p0 + radial * r_start))
        ring1.append(bm.verts.new(p1 + radial * r_end))
    bm.faces.new(list(reversed(ring0)))
    if r_end > 1e-4:
        bm.faces.new(ring1)
    for i in range(sides):
        j = (i + 1) % sides
        if r_end > 1e-4:
            bm.faces.new((ring0[i], ring0[j], ring1[j], ring1[i]))
        else:
            tip = bm.verts.new(p1) if i == 0 else ring1[0]
            ring1[0] = tip
            bm.faces.new((ring0[i], ring0[j], tip))
    return _create_mesh(name, bm, (mat,))


def _faceted_claw(name, start, end, radius, mat):
    """Build a sharp pyramidal claw tip at the end of a roach leg."""
    p0 = Vector(start)
    p1 = Vector(end)
    delta = p1 - p0
    z_axis = delta.normalized()
    ref = Vector((0.0, 0.0, 1.0)) if abs(z_axis.z) < 0.92 else Vector((1.0, 0.0, 0.0))
    x_axis = ref.cross(z_axis).normalized()
    y_axis = z_axis.cross(x_axis).normalized()

    bm = bmesh.new()
    base = []
    for i in range(5):
        angle = math.tau * i / 5
        radial = x_axis * math.cos(angle) + y_axis * math.sin(angle)
        base.append(bm.verts.new(p0 + radial * radius))
    tip = bm.verts.new(p1)
    bm.faces.new(list(reversed(base)))
    for i in range(5):
        bm.faces.new((base[i], base[(i + 1) % 5], tip))
    return _create_mesh(name, bm, (mat,))


def _curved_antenna(name, points, r_start, r_end, mat, sides=5):
    """Build a curved tapered faceted antenna mesh along control points."""
    bm = bmesh.new()
    rings = []
    count = len(points)
    for idx, pt in enumerate(points):
        p = Vector(pt)
        t = idx / (count - 1)
        radius = _lerp(r_start, r_end, t**0.85)
        if idx == 0:
            tangent = (Vector(points[1]) - p).normalized()
        elif idx == count - 1:
            tangent = (p - Vector(points[idx - 1])).normalized()
        else:
            tangent = (Vector(points[idx + 1]) - Vector(points[idx - 1])).normalized()
        ref = Vector((0.0, 0.0, 1.0)) if abs(tangent.z) < 0.92 else Vector((1.0, 0.0, 0.0))
        x_axis = ref.cross(tangent).normalized()
        y_axis = tangent.cross(x_axis).normalized()
        if idx == count - 1 and radius <= 0.004:
            rings.append([bm.verts.new(p)])
        else:
            ring = []
            for s in range(sides):
                ang = math.tau * s / sides
                radial = x_axis * math.cos(ang) + y_axis * math.sin(ang)
                ring.append(bm.verts.new(p + radial * radius))
            rings.append(ring)
    bm.faces.new(list(reversed(rings[0])))
    for r in range(len(rings) - 1):
        a = rings[r]
        b = rings[r + 1]
        if len(b) == 1:
            tip = b[0]
            for s in range(len(a)):
                bm.faces.new((a[s], a[(s + 1) % len(a)], tip))
        else:
            for s in range(len(a)):
                s_next = (s + 1) % len(a)
                bm.faces.new((a[s], a[s_next], b[s_next], b[s]))
    if len(rings[-1]) > 1:
        bm.faces.new(rings[-1])
    return _create_mesh(name, bm, (mat,))


def _arched_plate(name, stations, thickness, mats, rim_rows=1, arch_steps=8):
    """Build a thick faceted arched carapace plate with narrow worn rim and dark inner recess.

    stations: list of (y, half_width, base_z, crown_z, flare_curve) from front (-Y) to rear (+Y).
    mats: (carapace_mat, worn_rim_mat, gap_dark_mat).
    """
    bm = bmesh.new()
    outer_rings = []
    inner_rings = []
    for y, half_w, base_z, crown_z, power in stations:
        outer_row = []
        inner_row = []
        for s in range(arch_steps + 1):
            u = s / arch_steps
            theta = _lerp(-math.pi * 0.5, math.pi * 0.5, u)
            sin_t = math.sin(theta)
            cos_t = max(0.0, math.cos(theta))
            x = half_w * sin_t
            arch = cos_t**power
            z = _lerp(base_z, crown_z, arch)
            outer_row.append(bm.verts.new((x, y, z)))
            in_x = x * max(0.76, 1.0 - thickness / max(half_w, 0.12))
            in_z = z - thickness * (0.45 + 0.55 * arch)
            inner_row.append(bm.verts.new((in_x, y, in_z)))
        outer_rings.append(outer_row)
        inner_rings.append(inner_row)

    # Outer shell surface: narrow leading rim_rows get worn rim (slot 1); rest get carapace (0).
    for r in range(len(stations) - 1):
        mat_idx = 1 if r < rim_rows else 0
        for s in range(arch_steps):
            f = bm.faces.new(
                (
                    outer_rings[r][s],
                    outer_rings[r][s + 1],
                    outer_rings[r + 1][s + 1],
                    outer_rings[r + 1][s],
                )
            )
            f.material_index = mat_idx

    # Inner shell surface: deep shadowed dark gap material (slot 2).
    for r in range(len(stations) - 1):
        for s in range(arch_steps):
            f = bm.faces.new(
                (
                    inner_rings[r][s],
                    inner_rings[r + 1][s],
                    inner_rings[r + 1][s + 1],
                    inner_rings[r][s + 1],
                )
            )
            f.material_index = 2

    # Leading rim edge cap: worn rim material (slot 1) so the curved front lip catches light.
    for s in range(arch_steps):
        f = bm.faces.new(
            (
                outer_rings[0][s + 1],
                outer_rings[0][s],
                inner_rings[0][s],
                inner_rings[0][s + 1],
            )
        )
        f.material_index = 1

    # Trailing edge cap: dark gap material (slot 2).
    last = len(stations) - 1
    for s in range(arch_steps):
        f = bm.faces.new(
            (
                outer_rings[last][s],
                outer_rings[last][s + 1],
                inner_rings[last][s + 1],
                inner_rings[last][s],
            )
        )
        f.material_index = 2

    # Side lower rims along left and right edges.
    for r in range(len(stations) - 1):
        mat_idx = 1 if r < rim_rows else 0
        f_r = bm.faces.new(
            (
                outer_rings[r][0],
                outer_rings[r + 1][0],
                inner_rings[r + 1][0],
                inner_rings[r][0],
            )
        )
        f_r.material_index = mat_idx
        f_l = bm.faces.new(
            (
                outer_rings[r][arch_steps],
                inner_rings[r][arch_steps],
                inner_rings[r + 1][arch_steps],
                outer_rings[r + 1][arch_steps],
            )
        )
        f_l.material_index = mat_idx

    return _create_mesh(name, bm, mats)


def _solve_leg_ik(hip_world, foot_world, side, femur_len, tibia_len, knee_lift=0.22):
    """Two-bone analytical IK returning (knee_world, femur_matrix, tibia_matrix)."""
    delta = foot_world - hip_world
    dist = delta.length
    min_d = abs(femur_len - tibia_len) + 0.03
    max_d = femur_len + tibia_len - 0.008
    clamped = max(min_d, min(max_d, dist))
    direction = delta.normalized() if dist > 1e-5 else Vector((side, 0.0, -1.0)).normalized()

    # Upward + outward knee pole vector so knees arch fiercely up and out like a beetle/roach.
    pole = Vector((side * 0.24, 0.0, 1.0)).normalized()
    plane_normal = direction.cross(pole)
    if plane_normal.length < 1e-4:
        plane_normal = Vector((0.0, 1.0, 0.0))
    else:
        plane_normal.normalize()
    perp = plane_normal.cross(direction).normalized()
    if perp.z < 0.0:
        perp = -perp
        plane_normal = -plane_normal

    cos_a = (femur_len * femur_len + clamped * clamped - tibia_len * tibia_len) / (
        2.0 * femur_len * clamped
    )
    cos_a = max(-1.0, min(1.0, cos_a))
    along = femur_len * cos_a
    height = femur_len * math.sqrt(max(0.0, 1.0 - cos_a * cos_a))
    knee_world = hip_world + direction * along + perp * max(height, knee_lift * 0.05)

    femur_y = (knee_world - hip_world).normalized()
    femur_x = plane_normal
    femur_z = femur_x.cross(femur_y).normalized()
    femur_x = femur_y.cross(femur_z).normalized()
    femur_rot = Matrix((femur_x, femur_y, femur_z)).transposed()

    tibia_y = (foot_world - knee_world).normalized()
    tibia_x = plane_normal
    tibia_z = tibia_x.cross(tibia_y).normalized()
    tibia_x = tibia_y.cross(tibia_z).normalized()
    tibia_rot = Matrix((tibia_x, tibia_y, tibia_z)).transposed()

    return knee_world, femur_rot, tibia_rot


def _bone_basis_rotation(pose_bone, target_world_rot, parent_world_rot):
    """Compute exact pose-bone rotation_euler so the bone attains target_world_rot."""
    rest = pose_bone.bone.matrix_local.to_3x3()
    if pose_bone.parent is not None:
        parent_rest = pose_bone.parent.bone.matrix_local.to_3x3()
        basis = rest.inverted() @ parent_rest @ parent_world_rot.inverted() @ target_world_rot
    else:
        basis = rest.inverted() @ target_world_rot
    return basis.to_euler('XYZ')


def _key_bone(pose_bone, loc, target_world_rot, parent_world_rot, frame, scale=(1.0, 1.0, 1.0)):
    """Key location (world offset in rest frame), world rotation, and scale on a pose bone."""
    rest = pose_bone.bone.matrix_local.to_3x3()
    pose_bone.location = rest.inverted() @ Vector(loc)
    pose_bone.rotation_mode = 'XYZ'
    pose_bone.rotation_euler = _bone_basis_rotation(pose_bone, target_world_rot, parent_world_rot)
    pose_bone.scale = scale
    pose_bone.keyframe_insert('location', frame=frame, group=pose_bone.name)
    pose_bone.keyframe_insert('rotation_euler', frame=frame, group=pose_bone.name)
    pose_bone.keyframe_insert('scale', frame=frame, group=pose_bone.name)


def _key_local(pose_bone, local_offset, world_delta_rot, frame, scale=(1.0, 1.0, 1.0)):
    """Key a local offset & world-axis delta rotation relative to rest pose."""
    rest = pose_bone.bone.matrix_local.to_3x3()
    pose_bone.location = rest.inverted() @ Vector(local_offset)
    pose_bone.rotation_mode = 'XYZ'
    pose_bone.rotation_euler = (rest.inverted() @ world_delta_rot @ rest).to_euler('XYZ')
    pose_bone.scale = scale
    pose_bone.keyframe_insert('location', frame=frame, group=pose_bone.name)
    pose_bone.keyframe_insert('rotation_euler', frame=frame, group=pose_bone.name)
    pose_bone.keyframe_insert('scale', frame=frame, group=pose_bone.name)


def _key_body(body_bone, body_offset, body_rot, frame):
    """Key world-space offset and delta rotation on the Body root bone."""
    rest = body_bone.bone.matrix_local.to_3x3()
    body_bone.location = rest.inverted() @ Vector(body_offset)
    body_bone.rotation_mode = 'XYZ'
    body_bone.rotation_euler = (rest.inverted() @ body_rot @ rest).to_euler('XYZ')
    body_bone.scale = (1.0, 1.0, 1.0)
    body_bone.keyframe_insert('location', frame=frame, group=body_bone.name)
    body_bone.keyframe_insert('rotation_euler', frame=frame, group=body_bone.name)
    body_bone.keyframe_insert('scale', frame=frame, group=body_bone.name)


def _add_leg_bones(bones, root, leg_specs, ground_offset):
    """Create two-bone femur + tibia chains oriented along the solved rest pose."""
    for pair_idx, hip_x, hip_y, hip_z, foot_x, foot_y, femur_len, tibia_len in leg_specs:
        for side, suffix in ((-1, 'R'), (1, 'L')):
            hip = Vector((side * hip_x, hip_y, hip_z))
            foot = Vector((side * foot_x, foot_y, -ground_offset))
            knee, _, _ = _solve_leg_ik(hip, foot, side, femur_len, tibia_len)

            femur = bones.new(f'Femur{pair_idx}{suffix}')
            femur.head = hip
            femur.tail = knee
            femur.parent = root

            tibia = bones.new(f'Tibia{pair_idx}{suffix}')
            tibia.head = knee
            tibia.tail = foot
            tibia.parent = femur
            tibia.use_connect = True


def _build_leg_meshes(rig, leg_specs, ground_offset, dark_mat, joint_mat, thickness=1.0):
    """Build angular faceted two-segment legs with pointed claw tips."""
    for pair_idx, hip_x, hip_y, hip_z, foot_x, foot_y, femur_len, tibia_len in leg_specs:
        for side, suffix in ((-1, 'R'), (1, 'L')):
            hip = Vector((side * hip_x, hip_y, hip_z))
            foot = Vector((side * foot_x, foot_y, -ground_offset))
            knee, _, _ = _solve_leg_ik(hip, foot, side, femur_len, tibia_len)

            femur_obj = _faceted_strut(
                f'Femur {pair_idx}{suffix}',
                hip,
                knee,
                0.068 * thickness,
                0.056 * thickness,
                dark_mat,
                sides=6,
            )
            _skin(femur_obj, rig, f'Femur{pair_idx}{suffix}')

            # Angular faceted knee joint cap catching grazing cellar light.
            knee_cap = ico(
                f'Knee {pair_idx}{suffix}',
                knee,
                (0.064 * thickness, 0.064 * thickness, 0.068 * thickness),
                joint_mat,
                1,
            )
            _set_flat_shading(knee_cap.data)
            _skin(knee_cap, rig, f'Femur{pair_idx}{suffix}')

            # Tibia upper shaft + pointed triangular claw foot tip.
            ankle = knee.lerp(foot, 0.78)
            tibia_obj = _faceted_strut(
                f'Tibia {pair_idx}{suffix}',
                knee,
                ankle,
                0.052 * thickness,
                0.036 * thickness,
                dark_mat,
                sides=6,
            )
            _skin(tibia_obj, rig, f'Tibia{pair_idx}{suffix}')

            claw = _faceted_claw(
                f'Claw {pair_idx}{suffix}',
                ankle,
                foot,
                0.044 * thickness,
                joint_mat,
            )
            _skin(claw, rig, f'Tibia{pair_idx}{suffix}')


def _build_ventral_sternites(rig, mat_belly, mat_gap, y_positions, widths, z_level):
    """Build segmented ventral belly plates so belly-up death poses read crisply."""
    for idx, (y, width) in enumerate(zip(y_positions, widths)):
        plate = ico(
            f'Ventral sternite {idx}',
            (0.0, y, z_level),
            (width, 0.13, 0.060),
            mat_belly if idx % 2 == 0 else mat_gap,
            1,
        )
        _set_flat_shading(plate.data)
        _skin(plate, rig, 'Body')


def _key_ik_legs(
    rig,
    leg_specs,
    ground_offset,
    body_offset,
    body_rot,
    foot_targets,
    frame,
):
    """Solve and key all 6 legs so feet land at exact world-space foot_targets."""
    body_world_rot = body_rot @ rig.pose.bones['Body'].bone.matrix_local.to_3x3()
    for pair_idx, hip_x, hip_y, hip_z, _, _, femur_len, tibia_len in leg_specs:
        for side, suffix in ((-1, 'R'), (1, 'L')):
            hip_local = Vector((side * hip_x, hip_y, hip_z))
            hip_world = body_offset + body_rot @ hip_local
            foot_world = foot_targets[(pair_idx, side)]
            _, femur_rot, tibia_rot = _solve_leg_ik(
                hip_world, foot_world, side, femur_len, tibia_len
            )
            femur_bone = rig.pose.bones[f'Femur{pair_idx}{suffix}']
            tibia_bone = rig.pose.bones[f'Tibia{pair_idx}{suffix}']
            _key_bone(femur_bone, (0.0, 0.0, 0.0), femur_rot, body_world_rot, frame)
            _key_bone(tibia_bone, (0.0, 0.0, 0.0), tibia_rot, femur_rot, frame)


def _tripod_foot_targets(
    leg_specs,
    ground_offset,
    phase,
    stride_y=0.14,
    lift_z=0.09,
    splay_x=0.0,
    shift_y=0.0,
):
    """Compute alternating tripod foot targets in world space (planted at z=-ground_offset)."""
    targets = {}
    for pair_idx, _, _, _, foot_x, foot_y, _, _ in leg_specs:
        for side in (-1, 1):
            tripod = (pair_idx + (1 if side > 0 else 0)) % 2
            p = (phase + tripod * math.pi) % math.tau
            u = p / math.tau
            if u < 0.5:
                s = u / 0.5
                dy = _lerp(stride_y, -stride_y, _smoothstep(s))
                dz = lift_z * math.sin(math.pi * s)
            else:
                s = (u - 0.5) / 0.5
                dy = _lerp(-stride_y, stride_y, s)
                dz = 0.0
            targets[(pair_idx, side)] = Vector(
                (side * (foot_x + splay_x), foot_y + shift_y + dy, -ground_offset + dz)
            )
    return targets


def _planted_foot_targets(leg_specs, ground_offset, splay_x=0.0, spread_y=0.0, shift_y=0.0):
    """Compute squarely planted world-space foot targets on z = -ground_offset."""
    targets = {}
    for pair_idx, _, _, _, foot_x, foot_y, _, _ in leg_specs:
        y_dir = -1.0 if pair_idx == 0 else (1.0 if pair_idx == 2 else 0.0)
        for side in (-1, 1):
            targets[(pair_idx, side)] = Vector(
                (
                    side * (foot_x + splay_x),
                    foot_y + shift_y + y_dir * spread_y,
                    -ground_offset,
                )
            )
    return targets


def _key_curled_death_legs(rig, leg_specs, body_rot, frame, frames):
    """Curl all 6 legs upward over the belly during the roach-family belly-up roll."""
    pair_delay = frames / 20.0
    curl_dur = frames * 0.42
    for pair_idx, _, _, _, _, _, _, _ in leg_specs:
        curl = _smoothstep((frame - pair_delay * pair_idx) / curl_dur)
        for side, suffix in ((-1, 'R'), (1, 'L')):
            asym = 1.0 + (0.08 if side > 0 else -0.06) * (pair_idx - 1)
            femur_bone = rig.pose.bones[f'Femur{pair_idx}{suffix}']
            tibia_bone = rig.pose.bones[f'Tibia{pair_idx}{suffix}']
            femur_delta = Matrix.Rotation(side * 0.72 * curl * asym, 3, 'Y') @ Matrix.Rotation(
                (pair_idx - 1) * 0.14 * curl, 3, 'Z'
            )
            tibia_delta = Matrix.Rotation(side * 1.15 * curl * asym, 3, 'Y')
            _key_local(femur_bone, (0.0, 0.0, 0.0), femur_delta, frame)
            _key_local(tibia_bone, (0.0, 0.0, 0.0), tibia_delta, frame)


def _reset_pose(rig):
    rig.animation_data.action = None
    bpy.context.scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)


def _eval_scene_metrics(rig, action_name, frame):
    """Evaluate all meshes and pose bones at (action_name, frame)."""
    rig.animation_data.action = bpy.data.actions[action_name]
    bpy.context.scene.frame_set(frame)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    depsgraph.update()
    mins = Vector((1e9, 1e9, 1e9))
    maxs = Vector((-1e9, -1e9, -1e9))
    claw_tips = {}
    for obj in bpy.context.scene.objects:
        if obj.type != 'MESH':
            continue
        eval_obj = obj.evaluated_get(depsgraph)
        mesh = eval_obj.to_mesh()
        world = eval_obj.matrix_world
        pts = [world @ v.co for v in mesh.vertices]
        if pts:
            for p in pts:
                mins.x = min(mins.x, p.x)
                mins.y = min(mins.y, p.y)
                mins.z = min(mins.z, p.z)
                maxs.x = max(maxs.x, p.x)
                maxs.y = max(maxs.y, p.y)
                maxs.z = max(maxs.z, p.z)
            if obj.name.startswith('Claw '):
                claw_tips[obj.name] = min(pts, key=lambda p: p.z)
        eval_obj.to_mesh_clear()
    bones = {
        b.name: (b.location.copy(), b.rotation_euler.to_quaternion(), b.scale.copy())
        for b in rig.pose.bones
    }
    return mins, maxs, claw_tips, bones


def _assert_bones_match(label, bones_a, bones_b, tol=1e-3):
    for name, (loc_a, quat_a, scale_a) in bones_a.items():
        loc_b, quat_b, scale_b = bones_b[name]
        if (loc_a - loc_b).length > tol or (scale_a - scale_b).length > tol:
            raise RuntimeError(f'{label}: bone {name} loc/scale mismatch')
        if abs(quat_a.dot(quat_b)) < 1.0 - tol:
            raise RuntimeError(f'{label}: bone {name} rotation mismatch')


def _assert_smooth_clip(
    rig,
    action_name,
    end_frame,
    max_claw_step=0.06,
    max_rot_step=0.18,
    max_loc_step=0.04,
):
    prev_claws = None
    prev_bones = None
    for frame in range(end_frame + 1):
        _, _, claws, bones = _eval_scene_metrics(rig, action_name, frame)
        if prev_claws is not None:
            for cname, tip in claws.items():
                step = (tip - prev_claws[cname]).length
                if step > max_claw_step:
                    raise RuntimeError(
                        f'{action_name} f{frame - 1}->f{frame}: {cname} jumped {step:.3f} m'
                    )
            for bname, (loc, quat, _) in bones.items():
                if bname.startswith(('Femur', 'Tibia', 'SpitDrop')):
                    continue
                ploc, pquat, _ = prev_bones[bname]
                if (loc - ploc).length > max_loc_step:
                    raise RuntimeError(
                        f'{action_name} f{frame - 1}->f{frame}: '
                        f'{bname} loc jumped {(loc - ploc).length:.3f} m'
                    )
                angle = 2.0 * math.acos(min(1.0, abs(quat.dot(pquat))))
                if angle > max_rot_step:
                    raise RuntimeError(
                        f'{action_name} f{frame - 1}->f{frame}: {bname} rot jumped {angle:.3f} rad'
                    )
        prev_claws = claws
        prev_bones = bones


def _assert_roach_contract(
    rig,
    ground_offset,
    idle_clip,
    crawl_clip,
    attack_clip,
    attack_frames,
    recovery_clip,
    recovery_frames,
    death_clip,
    death_frames,
    planted_checks,
):
    """Verify loop seams, transition seams, per-frame continuity, grounding, and death floor."""
    for clip_name, end_frame in ((idle_clip, 120), (crawl_clip, 36)):
        _, _, _, b0 = _eval_scene_metrics(rig, clip_name, 0)
        _, _, _, b1 = _eval_scene_metrics(rig, clip_name, end_frame)
        _assert_bones_match(f'{clip_name} loop seam', b0, b1)

    _, _, _, idle_b0 = _eval_scene_metrics(rig, idle_clip, 0)
    _, _, _, atk_b0 = _eval_scene_metrics(rig, attack_clip, 0)
    _, _, _, atk_end = _eval_scene_metrics(rig, attack_clip, attack_frames)
    _, _, _, rec_b0 = _eval_scene_metrics(rig, recovery_clip, 0)
    _, _, _, rec_end = _eval_scene_metrics(rig, recovery_clip, recovery_frames)
    _assert_bones_match(f'{idle_clip} f0 -> {attack_clip} f0', idle_b0, atk_b0)
    _assert_bones_match(f'{attack_clip} f{attack_frames} -> {recovery_clip} f0', atk_end, rec_b0)
    _assert_bones_match(f'{recovery_clip} f{recovery_frames} -> {idle_clip} f0', rec_end, idle_b0)

    _assert_smooth_clip(rig, attack_clip, attack_frames)
    _assert_smooth_clip(rig, recovery_clip, recovery_frames)

    for clip_name, frame in planted_checks:
        _, _, claws, _ = _eval_scene_metrics(rig, clip_name, frame)
        for cname, tip in claws.items():
            if abs(tip.z - (-ground_offset)) > 0.002:
                raise RuntimeError(
                    f'{clip_name} f{frame}: {cname} z={tip.z:.4f} != {-ground_offset:.4f}'
                )

    death_min, _, _, _ = _eval_scene_metrics(rig, death_clip, death_frames)
    if death_min.z < -ground_offset - 0.015:
        raise RuntimeError(
            f'{death_clip} f{death_frames}: lowest vertex {death_min.z:.3f} clips floor '
            f'{-ground_offset:.3f}'
        )
    _reset_pose(rig)


# ============================================================================
# CHARGER ROACH — G, BELLOWS
# ============================================================================


def _charger_materials():
    # Rich faceted chestnut-mahogany chitin inspired by hissing cockroaches
    # and art/concepts/charger-roach-bellows.png.
    shell = material('Charger carapace', (0.36, 0.115, 0.045), metal=0.18)
    shell.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.46
    # Subtle burnished russet-copper rim restricted to a thin ~1.5 cm chamfered front edge
    # (no self-emission so it never reads as a painted stripe in dim lighting).
    rim = material('Charger worn rim', (0.48, 0.175, 0.055), emission=0.0, metal=0.22)
    rim.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.36
    # Deep shadowed dark bellows gaps between plates.
    gap = material('Charger gap dark', (0.015, 0.010, 0.009), metal=0.05)
    gap.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.88
    dark = material('Charger limbs', (0.095, 0.052, 0.036), metal=0.16)
    dark.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.54
    joint = material('Charger limb highlight', (0.18, 0.088, 0.048), metal=0.20)
    joint.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.46
    eye = material('Amber eyes', (1.0, 0.46, 0.05), emission=5.2)
    return shell, rim, gap, dark, joint, eye


def _build_charger_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'ChargerRoachRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    body = bones.new('Body')
    body.head, body.tail = (0.0, 0.0, 0.0), (0.0, 0.0, 0.24)

    head = bones.new('Head')
    head.head, head.tail = (0.0, -0.48, -0.06), (0.0, -0.72, -0.09)
    head.parent = body

    for side, suffix in ((-1, 'R'), (1, 'L')):
        ant = bones.new(f'Antenna{suffix}')
        ant.head = (side * 0.14, -0.42, 0.13)
        ant.tail = (side * 0.24, -0.14, 0.50)
        ant.parent = head

    for name, head_pt, tail_pt in (
        ('PlateFront', (0.0, -0.46, 0.05), (0.0, -0.46, 0.25)),
        ('PlateMid', (0.0, -0.10, 0.10), (0.0, -0.10, 0.30)),
        ('PlateRear', (0.0, 0.32, 0.14), (0.0, 0.32, 0.34)),
    ):
        bone = bones.new(name)
        bone.head = head_pt
        bone.tail = tail_pt
        bone.parent = body

    _add_leg_bones(bones, body, CHARGER_LEGS, CHARGER_GROUND_OFFSET)
    bpy.ops.object.mode_set(mode='OBJECT')
    return rig


def _build_charger_meshes(rig, mats):
    shell, rim, gap, dark, joint, eye = mats
    plate_mats = (shell, rim, gap)

    # Dark armored core & bellows seams recessed between the three stepped plates.
    core = ico('Bellows core', (0.0, 0.08, 0.00), (0.39, 0.62, 0.17), gap, 2)
    _set_flat_shading(core.data)
    _skin(core, rig, 'Body')

    # Dark bellows accordion bands tucked into the two inter-plate gaps.
    for idx, (y_pos, w, h) in enumerate(((-0.34, 0.42, 0.18), (-0.01, 0.50, 0.23))):
        collar = ico(f'Bellows seam {idx}', (0.0, y_pos, 0.03), (w, 0.13, h), gap, 2)
        _set_flat_shading(collar.data)
        _skin(collar, rig, 'Body')

    _build_ventral_sternites(
        rig,
        dark,
        gap,
        (-0.32, -0.10, 0.14, 0.38, 0.60),
        (0.28, 0.36, 0.38, 0.34, 0.24),
        -0.13,
    )

    # Plate 1 — Rounded leading hood plate (no flared shovel!), thin ~1.5 cm worn front bevel.
    # Raised slightly over the brow so both glowing amber eyes shine clearly underneath.
    front_stations = (
        (-0.74, 0.25, -0.055, 0.055, 0.72),
        (-0.725, 0.29, -0.055, 0.078, 0.70),
        (-0.63, 0.39, -0.055, 0.148, 0.66),
        (-0.48, 0.44, -0.058, 0.185, 0.65),
        (-0.34, 0.43, -0.062, 0.175, 0.66),
        (-0.26, 0.40, -0.068, 0.145, 0.68),
    )
    plate_front = _arched_plate(
        'Bellows plate front', front_stations, 0.044, plate_mats, rim_rows=1, arch_steps=8
    )
    _skin(plate_front, rig, 'PlateFront')

    # Plate 2 — Stepped overlapping middle bellows tergite rising cleanly above Plate 1
    # with a thin ~1.8 cm worn front bevel and a deep dark shadowed overhang gap beneath it.
    mid_stations = (
        (-0.38, 0.49, -0.035, 0.275, 0.64),
        (-0.362, 0.505, -0.035, 0.286, 0.63),
        (-0.22, 0.54, -0.038, 0.308, 0.63),
        (-0.04, 0.535, -0.042, 0.290, 0.64),
        (0.08, 0.50, -0.052, 0.252, 0.67),
    )
    plate_mid = _arched_plate(
        'Bellows plate mid', mid_stations, 0.050, plate_mats, rim_rows=1, arch_steps=8
    )
    _skin(plate_mid, rig, 'PlateMid')

    # Plate 3 — Broad faceted rear carapace stepping cleanly above Plate 2, tapering to the tail.
    rear_stations = (
        (-0.02, 0.58, -0.020, 0.375, 0.62),
        (-0.002, 0.592, -0.020, 0.386, 0.61),
        (0.18, 0.605, -0.020, 0.395, 0.61),
        (0.42, 0.56, -0.024, 0.355, 0.62),
        (0.66, 0.43, -0.034, 0.255, 0.66),
        (0.88, 0.18, -0.045, 0.095, 0.76),
    )
    plate_rear = _arched_plate(
        'Bellows plate rear', rear_stations, 0.054, plate_mats, rim_rows=1, arch_steps=8
    )
    _skin(plate_rear, rig, 'PlateRear')

    # Compact faceted head tucked beneath Plate 1's rounded hood.
    head_mesh = ico('Charger head', (0.0, -0.57, -0.075), (0.27, 0.22, 0.12), dark, 2)
    _set_flat_shading(head_mesh.data)
    _skin(head_mesh, rig, 'Head')

    brow = _faceted_claw('Charger brow', (0.0, -0.60, -0.04), (0.0, -0.78, -0.105), 0.11, joint)
    _skin(brow, rig, 'Head')

    for side, suffix in ((-1, 'R'), (1, 'L')):
        # Bold slanted glowing amber eyes clearly visible beneath the rounded front arch.
        eye_mesh = ico(
            f'Charger eye {suffix}',
            (side * 0.145, -0.695, -0.068),
            (0.084, 0.052, 0.042),
            eye,
            1,
        )
        eye_mesh.rotation_euler = (0.10, side * -0.22, side * -0.32)
        _set_flat_shading(eye_mesh.data)
        _skin(eye_mesh, rig, 'Head')

        mandible = _faceted_claw(
            f'Charger mandible {suffix}',
            (side * 0.088, -0.69, -0.115),
            (side * 0.054, -0.77, -0.185),
            0.036,
            dark,
        )
        _skin(mandible, rig, 'Head')

        ant_pts = (
            (side * 0.14, -0.42, 0.13),
            (side * 0.19, -0.34, 0.32),
            (side * 0.24, -0.14, 0.51),
            (side * 0.27, 0.14, 0.64),
            (side * 0.28, 0.45, 0.70),
            (side * 0.26, 0.74, 0.71),
        )
        ant = _curved_antenna(f'Charger antenna {suffix}', ant_pts, 0.022, 0.004, joint)
        _skin(ant, rig, f'Antenna{suffix}')

    _build_leg_meshes(rig, CHARGER_LEGS, CHARGER_GROUND_OFFSET, dark, joint, thickness=1.14)


def _key_charger_frame(
    rig,
    frame,
    body_offset,
    body_rot,
    plate_compress,
    plate_lift,
    head_pitch,
    ant_sweep,
    foot_targets,
):
    """Key one Charger frame using bellows compression parameter.

    plate_compress > 0 telescopes the 3 overlapping plates tightly together (brace / rush);
    plate_compress < 0 separates the 3 plates wide apart exposing dark gaps (vulnerable recovery).
    """
    body_bone = rig.pose.bones['Body']
    _key_body(body_bone, body_offset, body_rot, frame)

    # Strong bellows telescoping so compression & separation read clearly at player distance:
    # Compressed (+1.0): PlateRear drives -0.22 m forward, PlateMid -0.11 m, PlateFront drops low.
    # Separated (-1.0): PlateRear pulls +0.18 m back, PlateMid +0.08 m, exposing wide dark gaps.
    front_y = 0.04 * max(0.0, plate_compress) - 0.05 * max(0.0, -plate_compress)
    front_z = -0.040 * plate_compress + 0.035 * plate_lift
    front_pitch = 0.10 * plate_compress - 0.16 * max(0.0, -plate_compress)

    mid_y = -0.11 * max(0.0, plate_compress) + 0.08 * max(0.0, -plate_compress)
    mid_z = -0.035 * plate_compress + 0.045 * plate_lift
    mid_pitch = 0.07 * plate_compress - 0.12 * max(0.0, -plate_compress)

    rear_y = -0.22 * max(0.0, plate_compress) + 0.18 * max(0.0, -plate_compress)
    rear_z = -0.045 * plate_compress + 0.055 * plate_lift
    rear_pitch = 0.05 * plate_compress - 0.10 * max(0.0, -plate_compress)

    for name, dy, dz, pitch in (
        ('PlateFront', front_y, front_z, front_pitch),
        ('PlateMid', mid_y, mid_z, mid_pitch),
        ('PlateRear', rear_y, rear_z, rear_pitch),
    ):
        _key_local(rig.pose.bones[name], (0.0, dy, dz), Matrix.Rotation(pitch, 3, 'X'), frame)

    _key_local(
        rig.pose.bones['Head'],
        (0.0, 0.03 * plate_compress, -0.02 * plate_compress),
        Matrix.Rotation(head_pitch, 3, 'X'),
        frame,
    )
    for side, suffix in ((-1, 'R'), (1, 'L')):
        ant_rot = Matrix.Rotation(ant_sweep, 3, 'X') @ Matrix.Rotation(
            side * 0.12 * abs(ant_sweep), 3, 'Y'
        )
        _key_local(rig.pose.bones[f'Antenna{suffix}'], (0.0, 0.0, 0.0), ant_rot, frame)

    _key_ik_legs(
        rig,
        CHARGER_LEGS,
        CHARGER_GROUND_OFFSET,
        body_offset,
        body_rot,
        foot_targets,
        frame,
    )


def _animate_charger(rig):
    rig.animation_data_create()

    # 1. ChargerIdle (2.000 s, 120 frames): heavy bellows breathing, solidly planted feet.
    _new_action(rig, 'ChargerIdle')
    idle_frames = 120
    planted = _planted_foot_targets(CHARGER_LEGS, CHARGER_GROUND_OFFSET)
    for frame in range(idle_frames + 1):
        phase = frame / idle_frames * math.tau
        breath = math.sin(phase)
        _key_charger_frame(
            rig,
            frame,
            body_offset=Vector((0.0, 0.0, 0.012 * breath)),
            body_rot=Matrix.Rotation(0.02 * breath, 3, 'X'),
            plate_compress=-0.10 * breath,
            plate_lift=0.10 * breath,
            head_pitch=0.03 * math.sin(phase * 2.0),
            ant_sweep=0.07 * math.sin(phase),
            foot_targets=planted,
        )

    # 2. ChargerCrawl (0.600 s, 36 frames): sturdy tripod scuttle matching roach family cadence.
    _new_action(rig, 'ChargerCrawl')
    crawl_frames = 36
    for frame in range(crawl_frames + 1):
        phase = frame / crawl_frames * math.tau
        feet = _tripod_foot_targets(
            CHARGER_LEGS, CHARGER_GROUND_OFFSET, phase, stride_y=0.14, lift_z=0.09
        )
        _key_charger_frame(
            rig,
            frame,
            body_offset=Vector((0.02 * math.sin(phase), 0.0, 0.016 * abs(math.sin(phase)))),
            body_rot=Matrix.Rotation(0.045 * math.sin(phase), 3, 'Y')
            @ Matrix.Rotation(0.025 * math.cos(phase * 2.0), 3, 'X'),
            plate_compress=0.08 * math.sin(phase * 2.0),
            plate_lift=0.0,
            head_pitch=-0.03,
            ant_sweep=-0.10 + 0.05 * math.sin(phase * 2.0),
            foot_targets=feet,
        )

    # 3. ChargerCharge (1.200 s, 72 frames):
    #    0.000-0.600 s (f0..36): Bellows brace — splay legs wide, drop low, compress 3 plates tight.
    #    0.600-1.200 s (f36..72): Committed low-silhouette rush — blends smoothly out of the braced
    #    stance into rapid tripod churn and back into the exact ChargerRecovery f0 stop stance.
    # Note: in Blender (-Y forward, +Z up), +X rotation pitches the nose DOWN and tail UP.
    _new_action(rig, 'ChargerCharge')
    charge_frames = 72
    brace_end = 36
    brace_feet_end = _planted_foot_targets(
        CHARGER_LEGS, CHARGER_GROUND_OFFSET, splay_x=0.14, spread_y=0.08, shift_y=0.05
    )
    rush_feet_end = _planted_foot_targets(
        CHARGER_LEGS, CHARGER_GROUND_OFFSET, splay_x=0.12, spread_y=0.04, shift_y=-0.04
    )
    rush_neutral_planted = _planted_foot_targets(
        CHARGER_LEGS, CHARGER_GROUND_OFFSET, splay_x=0.12, spread_y=0.0, shift_y=-0.04
    )
    for frame in range(charge_frames + 1):
        if frame <= brace_end:
            t = frame / brace_end
            brace = _smoothstep(t / 0.72)
            # Subtle muscular tremor windowed smoothly inside frames 20..36 (zero at f36).
            tremor = (
                0.014
                * math.sin((frame - 20) * math.pi / 4.0)
                * _smoothstep((frame - 20) / 5.0)
                * (1.0 - _smoothstep((frame - 31) / 5.0))
                if frame > 20
                else 0.0
            )
            body_offset = Vector((tremor, 0.10 * brace, -0.105 * brace))
            body_rot = Matrix.Rotation(0.05 * brace, 3, 'X')
            feet = _planted_foot_targets(
                CHARGER_LEGS,
                CHARGER_GROUND_OFFSET,
                splay_x=0.14 * brace,
                spread_y=0.08 * brace,
                shift_y=0.05 * brace,
            )
            compress = 1.0 * brace
            head_pitch = 0.05 * brace
            ant_sweep = -0.24 * brace
        else:
            r = (frame - brace_end) / (charge_frames - brace_end)
            surge = _smoothstep(min(1.0, r / 0.35))
            # Smoothly ramp tripod stride in from brace_feet_end and back into rush_feet_end.
            stride_env = _smoothstep(min(1.0, r / 0.28)) * _smoothstep(min(1.0, (1.0 - r) / 0.25))
            rush_phase = r * math.tau * 2.0
            raw_tripod = _tripod_foot_targets(
                CHARGER_LEGS,
                CHARGER_GROUND_OFFSET,
                rush_phase,
                stride_y=0.15,
                lift_z=0.075,
                splay_x=0.12,
                shift_y=-0.04,
            )
            feet = {}
            for key, base_end in rush_feet_end.items():
                base_ft = brace_feet_end[key].lerp(base_end, surge)
                gait_delta = raw_tripod[key] - rush_neutral_planted[key]
                feet[key] = base_ft + gait_delta * stride_env
            body_offset = Vector(
                (
                    0.018 * math.sin(rush_phase) * stride_env,
                    _lerp(0.10, -0.06, surge),
                    _lerp(-0.105, -0.095, surge) + 0.012 * abs(math.sin(rush_phase)) * stride_env,
                )
            )
            body_rot = Matrix.Rotation(_lerp(0.05, 0.045, surge), 3, 'X') @ Matrix.Rotation(
                0.03 * math.sin(rush_phase) * stride_env, 3, 'Y'
            )
            compress = 1.0
            head_pitch = 0.05
            ant_sweep = _lerp(-0.24, -0.26, surge)
        _key_charger_frame(
            rig,
            frame,
            body_offset=body_offset,
            body_rot=body_rot,
            plate_compress=compress,
            plate_lift=0.0,
            head_pitch=head_pitch,
            ant_sweep=ant_sweep,
            foot_targets=feet,
        )

    # 4. ChargerRecovery (1.000 s, 60 frames):
    #    C1-continuous piecewise curves starting from the exact ChargerCharge f72 pose,
    #    braking, separating the three plates wide to expose the dark bellows gaps, and
    #    settling cleanly back into ChargerIdle / ChargerCrawl frame 0.
    _new_action(rig, 'ChargerRecovery')
    rec_frames = 60
    rec_compress = ((0.00, 1.0), (0.18, 0.25), (0.42, -1.0), (0.65, -0.78), (1.00, 0.0))
    rec_lift = ((0.00, 0.0), (0.18, 0.15), (0.42, 0.90), (0.65, 0.42), (1.00, 0.0))
    rec_body_z = ((0.00, -0.095), (0.18, -0.010), (0.42, 0.055), (0.65, 0.038), (1.00, 0.0))
    rec_body_y = ((0.00, -0.06), (0.18, 0.04), (0.42, 0.03), (0.65, 0.018), (1.00, 0.0))
    rec_pitch = ((0.00, 0.045), (0.18, -0.14), (0.42, -0.12), (0.65, -0.06), (1.00, 0.0))
    rec_head = ((0.00, 0.05), (0.18, -0.14), (0.42, -0.14), (0.65, -0.06), (1.00, 0.0))
    rec_ant = ((0.00, -0.26), (0.18, 0.14), (0.42, 0.16), (0.65, 0.07), (1.00, 0.0))
    rec_splay = ((0.00, 0.12), (0.18, 0.09), (0.42, 0.06), (0.65, 0.035), (1.00, 0.0))
    rec_spread = ((0.00, 0.04), (0.18, 0.03), (0.42, 0.02), (0.65, 0.01), (1.00, 0.0))
    rec_shift = ((0.00, -0.04), (0.18, 0.0), (1.00, 0.0))
    for frame in range(rec_frames + 1):
        u = frame / rec_frames
        # Smoothly windowed panting heave strictly inside u in [0.18, 0.65] (zero at both ends).
        heave = 0.0
        if 0.18 < u < 0.65:
            k = (u - 0.18) / (0.65 - 0.18)
            heave = 0.12 * (math.sin(math.pi * k) ** 2) * math.sin(math.tau * k)
        compress = _piecewise(u, rec_compress) + heave
        lift = _piecewise(u, rec_lift)
        body_z = _piecewise(u, rec_body_z) + 0.010 * heave
        body_y = _piecewise(u, rec_body_y)
        pitch = _piecewise(u, rec_pitch)
        head_pitch = _piecewise(u, rec_head)
        ant_sweep = _piecewise(u, rec_ant)
        feet = _planted_foot_targets(
            CHARGER_LEGS,
            CHARGER_GROUND_OFFSET,
            splay_x=_piecewise(u, rec_splay),
            spread_y=_piecewise(u, rec_spread),
            shift_y=_piecewise(u, rec_shift),
        )
        _key_charger_frame(
            rig,
            frame,
            body_offset=Vector((0.0, body_y, body_z)),
            body_rot=Matrix.Rotation(pitch, 3, 'X'),
            plate_compress=compress,
            plate_lift=lift,
            head_pitch=head_pitch,
            ant_sweep=ant_sweep,
            foot_targets=feet,
        )

    # 5. ChargerDeath (0.800 s, 48 frames): roach-family belly-up roll with plates popped apart.
    _new_action(rig, 'ChargerDeath')
    death_frames = 48
    roll_end = death_frames * 0.58
    lift_end = death_frames * 0.34
    for frame in range(death_frames + 1):
        turn = _smoothstep(frame / roll_end)
        settle = max(0.0, min(1.0, (frame - roll_end) / (death_frames - roll_end)))
        roll = math.pi * turn + 0.16 * math.sin(math.tau * settle) * (1.0 - settle)
        # Rear crown is at +0.395 m; flipped belly-up at Z=+0.095 rests cleanly at z ~ -0.31.
        lift = 0.28 * math.sin(math.pi * turn) + 0.095 * turn
        lift += 0.14 * math.sin(math.pi * min(frame / lift_end, 1.0)) ** 2
        lift += 0.03 * abs(math.sin(math.tau * settle)) * (1.0 - settle)
        body_offset = Vector((0.0, 0.0, lift))
        body_rot = Matrix.Rotation(-0.06 * turn, 3, 'X') @ Matrix.Rotation(roll, 3, 'Y')
        _key_body(rig.pose.bones['Body'], body_offset, body_rot, frame)

        sep = _smoothstep(frame / (death_frames * 0.65))
        for name, dy, dz, pitch in (
            ('PlateFront', -0.02 * sep, 0.01 * sep, 0.08 * sep),
            ('PlateMid', 0.05 * sep, 0.01 * sep, 0.05 * sep),
            ('PlateRear', 0.11 * sep, 0.01 * sep, 0.04 * sep),
        ):
            _key_local(rig.pose.bones[name], (0.0, dy, dz), Matrix.Rotation(pitch, 3, 'X'), frame)

        _key_local(
            rig.pose.bones['Head'],
            (0.0, 0.0, 0.0),
            Matrix.Rotation(-0.18 * turn, 3, 'X'),
            frame,
        )
        for side, suffix in ((-1, 'R'), (1, 'L')):
            _key_local(
                rig.pose.bones[f'Antenna{suffix}'],
                (0.0, 0.0, 0.0),
                Matrix.Rotation(side * 1.15 * turn, 3, 'Y') @ Matrix.Rotation(-0.25 * turn, 3, 'X'),
                frame,
            )
        _key_curled_death_legs(rig, CHARGER_LEGS, body_rot, frame, death_frames)

    _reset_pose(rig)


def build_charger_roach():
    """Build the Bellows Charger roach source scene (call save_export('charger_roach') after)."""
    bpy.context.scene.render.fps = FPS
    mats = _charger_materials()
    rig = _build_charger_rig()
    _build_charger_meshes(rig, mats)
    _animate_charger(rig)
    _assert_roach_contract(
        rig,
        CHARGER_GROUND_OFFSET,
        idle_clip='ChargerIdle',
        crawl_clip='ChargerCrawl',
        attack_clip='ChargerCharge',
        attack_frames=72,
        recovery_clip='ChargerRecovery',
        recovery_frames=60,
        death_clip='ChargerDeath',
        death_frames=48,
        planted_checks=(
            ('ChargerIdle', 0),
            ('ChargerIdle', 60),
            ('ChargerCharge', 0),
            ('ChargerCharge', 24),
            ('ChargerCharge', 36),
            ('ChargerCharge', 72),
            ('ChargerRecovery', 0),
            ('ChargerRecovery', 25),
            ('ChargerRecovery', 60),
        ),
    )
    return rig


# ============================================================================
# SPITTER ROACH — E, FAN
# ============================================================================


def _spitter_materials():
    shell = material('Spitter carapace', (0.28, 0.11, 0.068), metal=0.22)
    shell.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.54
    russet = material('Spitter russet rib', (0.44, 0.15, 0.062), emission=0.07, metal=0.18)
    russet.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.46
    dark = material('Spitter limbs', (0.088, 0.052, 0.036), metal=0.15)
    dark.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.58
    joint = material('Spitter limb highlight', (0.16, 0.088, 0.054), metal=0.18)
    joint.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = 0.50
    eye = material('Amber eyes', (1.0, 0.46, 0.05), emission=5.2)

    # Translucent yellow-green frill membrane: low emission so folded frill stays dark/subtle.
    membrane = material('Spitter frill membrane', (0.46, 0.72, 0.08), emission=0.14)
    membrane.surface_render_method = 'BLENDED'
    membrane.use_backface_culling = False
    m_bsdf = membrane.node_tree.nodes.get('Principled BSDF')
    m_bsdf.inputs['Roughness'].default_value = 0.34
    m_bsdf.inputs['Alpha'].default_value = 0.76

    # Luminous yellow-green fluid ribbons, bubbles, and mouth spit droplet.
    # Dedicated material name so gameplay (#670) can also modulate emissive if desired.
    fluid = material('Spitter frill glow', (0.76, 1.0, 0.12), emission=4.2)
    fluid.surface_render_method = 'BLENDED'
    fluid.use_backface_culling = False
    f_bsdf = fluid.node_tree.nodes.get('Principled BSDF')
    f_bsdf.inputs['Roughness'].default_value = 0.22
    f_bsdf.inputs['Alpha'].default_value = 0.90

    return shell, russet, dark, joint, eye, membrane, fluid


def _rib_tip_open(angle_deg, length):
    """Open-fan tip position in Blender space (frill pitched upright behind the head)."""
    rad = math.radians(angle_deg)
    cant = math.radians(SPITTER_FAN_CANT_DEG)
    dx = math.sin(rad) * length
    up = math.cos(rad) * length
    dy = up * math.sin(cant)
    dz = up * math.cos(cant)
    return SPITTER_FRILL_PIVOT + Vector((dx, dy, dz))


def _fan_plane_axis():
    """Positive rotation around this axis rotates +Z toward +X in the open fan plane."""
    cant = math.radians(SPITTER_FAN_CANT_DEG)
    return Vector((0.0, math.cos(cant), -math.sin(cant)))


def _build_spitter_rig():
    bpy.ops.object.armature_add()
    rig = bpy.context.object
    rig.name = 'SpitterRoachRig'
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    bones.remove(bones[0])

    body = bones.new('Body')
    body.head, body.tail = (0.0, 0.0, 0.0), (0.0, 0.0, 0.22)

    head = bones.new('Head')
    head.head, head.tail = (0.0, -0.40, -0.05), (0.0, -0.68, -0.08)
    head.parent = body

    spit_drop = bones.new('SpitDrop')
    spit_drop.head = (0.0, -0.71, -0.105)
    spit_drop.tail = (0.0, -0.76, -0.145)
    spit_drop.parent = head

    for side, suffix in ((-1, 'R'), (1, 'L')):
        ant = bones.new(f'Antenna{suffix}')
        ant.head = (side * 0.10, -0.52, 0.03)
        ant.tail = (side * 0.18, -0.26, 0.42)
        ant.parent = head

    frill_base = bones.new('FrillBase')
    frill_base.head = SPITTER_FRILL_PIVOT
    frill_base.tail = SPITTER_FRILL_PIVOT + Vector((0.0, 0.05, 0.22))
    frill_base.parent = body

    for idx, (angle_deg, length) in enumerate(SPITTER_RIB_SPECS):
        tip = _rib_tip_open(angle_deg, length)
        rib = bones.new(f'FrillRib{idx}')
        rib.head = SPITTER_FRILL_PIVOT
        rib.tail = tip
        rib.parent = frill_base

        glow = bones.new(f'FrillGlow{idx}')
        glow.head = SPITTER_FRILL_PIVOT
        glow.tail = SPITTER_FRILL_PIVOT.lerp(tip, 0.78)
        glow.parent = rib

    _add_leg_bones(bones, body, SPITTER_LEGS, SPITTER_GROUND_OFFSET)
    bpy.ops.object.mode_set(mode='OBJECT')
    return rig


def _build_spitter_frill_meshes(rig, russet, membrane, fluid):
    """Build the 7 russet chitin ribs, 6 scalloped translucent panels, and luminous fluid core."""
    pivot = SPITTER_FRILL_PIVOT
    tips = [_rib_tip_open(angle_deg, length) for angle_deg, length in SPITTER_RIB_SPECS]

    # 1. Seven bold russet chitin ribs with pointed crest tips.
    #    Slightly broad cross-section shields the membrane when pleated tightly closed.
    for idx, tip in enumerate(tips):
        shaft_end = pivot.lerp(tip, 0.87)
        rib_mesh = _faceted_strut(
            f'Frill rib {idx}', pivot, shaft_end, 0.038, 0.022, russet, sides=5, aspect_y=1.15
        )
        _skin(rib_mesh, rig, f'FrillRib{idx}')
        crest = _faceted_claw(f'Frill rib crest {idx}', shaft_end, tip, 0.036, russet)
        _skin(crest, rig, f'FrillRib{idx}')

    # 2. Six translucent yellow-green scalloped panels + russet outer border arches.
    for bay in range(len(tips) - 1):
        tip_a = tips[bay]
        tip_b = tips[bay + 1]
        dir_a = (tip_a - pivot).normalized()
        dir_b = (tip_b - pivot).normalized()
        len_a = (tip_a - pivot).length
        len_b = (tip_b - pivot).length
        bay_normal = dir_a.cross(dir_b)
        if bay_normal.y > 0.0:
            bay_normal = -bay_normal
        bay_normal.normalize()
        pleat_sign = 1.0 if bay % 2 == 0 else -1.0

        bm = bmesh.new()
        weights = []
        grid = []
        r_steps = 4
        c_steps = 4
        for ri in range(r_steps + 1):
            r_frac = _lerp(0.08, 0.92, ri / r_steps)
            row = []
            for ci in range(c_steps + 1):
                u = ci / c_steps
                scallop = 1.0 - 0.14 * math.sin(math.pi * u) * (r_frac**1.6)
                ray = dir_a.lerp(dir_b, u).normalized()
                rad_len = _lerp(len_a, len_b, u) * r_frac * scallop
                pleat = pleat_sign * 0.020 * math.sin(math.pi * u) * r_frac
                pos = pivot + ray * rad_len + bay_normal * pleat
                row.append(bm.verts.new(pos))
                weights.append({f'FrillRib{bay}': 1.0 - u, f'FrillRib{bay + 1}': u})
            grid.append(row)

        for ri in range(r_steps):
            for ci in range(c_steps):
                face = bm.faces.new(
                    (
                        grid[ri][ci],
                        grid[ri][ci + 1],
                        grid[ri + 1][ci + 1],
                        grid[ri + 1][ci],
                    )
                )
                face.material_index = 1 if ri == r_steps - 1 else 0

        panel = _create_mesh(f'Frill panel {bay}', bm, (membrane, russet))
        _skin_weighted(panel, rig, weights)

        # Raised scalloped russet chitin outer border edge along the top arch of each bay.
        arch_pts = []
        for ci in range(c_steps + 1):
            u = ci / c_steps
            scallop = 1.0 - 0.14 * math.sin(math.pi * u)
            ray = dir_a.lerp(dir_b, u).normalized()
            rad_len = _lerp(len_a, len_b, u) * 0.92 * scallop
            arch_pts.append(pivot + ray * rad_len)
        for ci in range(c_steps):
            seg = _faceted_strut(
                f'Frill rim {bay}_{ci}',
                arch_pts[ci],
                arch_pts[ci + 1],
                0.021,
                0.021,
                russet,
                sides=5,
            )
            u_mid = (ci + 0.5) / c_steps
            w = [{f'FrillRib{bay}': 1.0 - u_mid, f'FrillRib{bay + 1}': u_mid}] * len(
                seg.data.vertices
            )
            _skin_weighted(seg, rig, w)

        # 3. Inner luminous yellow-green fluid core & suspended fluid bubbles inside each bay.
        bm_glow = bmesh.new()
        glow_weights = []
        g_rows = []
        for r_frac in (0.10, 0.44, 0.74):
            row = []
            for u in (0.12, 0.50, 0.88):
                scallop = 1.0 - 0.12 * math.sin(math.pi * u) * (r_frac**1.4)
                ray = dir_a.lerp(dir_b, u).normalized()
                rad_len = _lerp(len_a, len_b, u) * r_frac * scallop
                offset = bay_normal * (pleat_sign * 0.025 * math.sin(math.pi * u) * r_frac)
                row.append(bm_glow.verts.new(pivot + ray * rad_len + offset))
                glow_weights.append({f'FrillGlow{bay}': 1.0 - u, f'FrillGlow{bay + 1}': u})
            g_rows.append(row)
        for ri in range(len(g_rows) - 1):
            for ci in range(len(g_rows[0]) - 1):
                bm_glow.faces.new(
                    (
                        g_rows[ri][ci],
                        g_rows[ri][ci + 1],
                        g_rows[ri + 1][ci + 1],
                        g_rows[ri + 1][ci],
                    )
                )
        fluid_core = _create_mesh(f'Frill fluid core {bay}', bm_glow, (fluid,))
        _skin_weighted(fluid_core, rig, glow_weights)

        for b_idx, (u_pos, r_pos, b_rad) in enumerate(((0.46, 0.48, 0.034), (0.60, 0.68, 0.022))):
            ray = dir_a.lerp(dir_b, u_pos).normalized()
            rad_len = _lerp(len_a, len_b, u_pos) * r_pos
            center = pivot + ray * rad_len
            bubble = ico(
                f'Frill fluid bubble {bay}_{b_idx}',
                center,
                (b_rad, b_rad * 0.62, b_rad),
                fluid,
                1,
            )
            _set_flat_shading(bubble.data)
            b_weights = [{f'FrillGlow{bay}': 1.0 - u_pos, f'FrillGlow{bay + 1}': u_pos}] * len(
                bubble.data.vertices
            )
            _skin_weighted(bubble, rig, b_weights)


def _build_spitter_meshes(rig, mats):
    shell, russet, dark, joint, eye, membrane, fluid = mats

    # Sleek faceted chestnut abdomen behind the frill (no throat sac!).
    abdomen_stations = (
        (-0.30, 0.34, -0.05, 0.16, 0.66),
        (-0.24, 0.38, -0.05, 0.19, 0.65),
        (0.02, 0.44, -0.05, 0.23, 0.64),
        (0.32, 0.42, -0.05, 0.22, 0.64),
        (0.58, 0.33, -0.05, 0.16, 0.68),
        (0.84, 0.10, -0.04, 0.04, 0.80),
    )
    abdomen = _arched_plate(
        'Spitter carapace', abdomen_stations, 0.038, (shell, russet, dark), rim_rows=1, arch_steps=8
    )
    _skin(abdomen, rig, 'Body')

    # Flat dark ventral thorax & sternites (explicitly omitting any throat sac).
    core = ico('Spitter thorax core', (0.0, 0.08, -0.04), (0.31, 0.50, 0.13), dark, 2)
    _set_flat_shading(core.data)
    _skin(core, rig, 'Body')
    _build_ventral_sternites(
        rig,
        joint,
        dark,
        (-0.24, -0.04, 0.16, 0.38, 0.58),
        (0.22, 0.28, 0.30, 0.25, 0.18),
        -0.12,
    )

    # Faceted russet-chestnut head immediately ahead of the frill hinge.
    head_cap = ico('Spitter head', (0.0, -0.52, -0.045), (0.21, 0.21, 0.115), shell, 2)
    _set_flat_shading(head_cap.data)
    _skin(head_cap, rig, 'Head')

    snout = _faceted_claw('Spitter snout', (0.0, -0.55, -0.03), (0.0, -0.73, -0.095), 0.095, russet)
    _skin(snout, rig, 'Head')

    for side, suffix in ((-1, 'R'), (1, 'L')):
        eye_mesh = ico(
            f'Spitter eye {suffix}',
            (side * 0.122, -0.625, -0.042),
            (0.074, 0.046, 0.038),
            eye,
            1,
        )
        eye_mesh.rotation_euler = (0.08, side * -0.20, side * -0.32)
        _set_flat_shading(eye_mesh.data)
        _skin(eye_mesh, rig, 'Head')

        mandible = _faceted_claw(
            f'Spitter mandible {suffix}',
            (side * 0.068, -0.64, -0.095),
            (side * 0.042, -0.72, -0.155),
            0.026,
            dark,
        )
        _skin(mandible, rig, 'Head')

        ant_pts = (
            (side * 0.09, -0.58, 0.03),
            (side * 0.14, -0.56, 0.34),
            (side * 0.19, -0.42, 0.68),
            (side * 0.22, -0.10, 0.94),
            (side * 0.22, 0.32, 1.04),
            (side * 0.19, 0.72, 1.02),
        )
        ant = _curved_antenna(f'Spitter antenna {suffix}', ant_pts, 0.019, 0.003, russet)
        _skin(ant, rig, f'Antenna{suffix}')

    # Teardrop glowing spit droplet at the mouth tip (hidden inside mouth until late windup).
    drop = ico('Spitter mouth droplet', (0.0, -0.73, -0.118), (0.032, 0.040, 0.046), fluid, 1)
    _set_flat_shading(drop.data)
    _skin(drop, rig, 'SpitDrop')

    _build_spitter_frill_meshes(rig, russet, membrane, fluid)
    _build_leg_meshes(rig, SPITTER_LEGS, SPITTER_GROUND_OFFSET, dark, joint, thickness=0.94)


def _key_spitter_frame(
    rig,
    frame,
    body_offset,
    body_rot,
    frill_open,
    glow_strength,
    head_pitch,
    head_thrust,
    spit_drop_scale,
    ant_sweep,
    foot_targets,
):
    """Key one Spitter frame.

    frill_open in [0.0, 1.0]: 0.0 = pleated & folded sleekly back over carapace; 1.0 = broad fan.
    glow_strength in [0.0, 1.2]: scales the luminous fluid core & bubbles inside the fan.
    """
    body_bone = rig.pose.bones['Body']
    _key_body(body_bone, body_offset, body_rot, frame)

    # FrillBase pitches backward ~71 deg when folded (0.0) so the pleated russet ribs rest
    # visibly atop the carapace (distinct silhouette even at rest), and stands erect when open (1.0).
    base_pitch = _lerp(-math.radians(71.0), math.radians(2.0), frill_open)
    base_z = _lerp(0.145, 0.0, frill_open)
    base_y = _lerp(0.04, 0.0, frill_open)
    _key_local(
        rig.pose.bones['FrillBase'],
        (0.0, base_y, base_z),
        Matrix.Rotation(base_pitch, 3, 'X'),
        frame,
    )

    # Individual ribs pleat INWARD smoothly toward the centerline (±14 deg) when folded
    # and fan wide (±86 deg) when open, using the positive +Y fan normal so ribs never cross.
    rib_len_scale = _lerp(0.76, 1.0, frill_open)
    glow_scale = max(0.02, glow_strength)
    fan_axis = _fan_plane_axis()
    for idx, (angle_deg, _) in enumerate(SPITTER_RIB_SPECS):
        target_deg = _lerp(angle_deg * 0.16, angle_deg, frill_open)
        delta_rad = math.radians(target_deg - angle_deg)
        rib_rot = Matrix.Rotation(delta_rad, 3, fan_axis)
        _key_local(
            rig.pose.bones[f'FrillRib{idx}'],
            (0.0, 0.0, 0.0),
            rib_rot,
            frame,
            scale=(1.0, rib_len_scale, 1.0),
        )
        _key_local(
            rig.pose.bones[f'FrillGlow{idx}'],
            (0.0, 0.0, 0.0),
            Matrix.Identity(3),
            frame,
            scale=(glow_scale, glow_scale, glow_scale),
        )

    _key_local(
        rig.pose.bones['Head'],
        (0.0, -head_thrust, 0.015 * head_thrust),
        Matrix.Rotation(head_pitch, 3, 'X'),
        frame,
    )
    ds = max(0.01, spit_drop_scale)
    _key_local(
        rig.pose.bones['SpitDrop'],
        (0.0, 0.0, 0.0),
        Matrix.Identity(3),
        frame,
        scale=(ds, ds, ds),
    )

    for side, suffix in ((-1, 'R'), (1, 'L')):
        ant_rot = Matrix.Rotation(ant_sweep, 3, 'X') @ Matrix.Rotation(
            side * 0.10 * frill_open, 3, 'Z'
        )
        _key_local(rig.pose.bones[f'Antenna{suffix}'], (0.0, 0.0, 0.0), ant_rot, frame)

    _key_ik_legs(
        rig,
        SPITTER_LEGS,
        SPITTER_GROUND_OFFSET,
        body_offset,
        body_rot,
        foot_targets,
        frame,
    )


def _animate_spitter(rig):
    rig.animation_data_create()

    # 1. SpitterIdle (2.000 s, 120 frames): frill pleated sleekly back, subtle breathing.
    _new_action(rig, 'SpitterIdle')
    idle_frames = 120
    planted = _planted_foot_targets(SPITTER_LEGS, SPITTER_GROUND_OFFSET)
    for frame in range(idle_frames + 1):
        phase = frame / idle_frames * math.tau
        breath = math.sin(phase)
        _key_spitter_frame(
            rig,
            frame,
            body_offset=Vector((0.0, 0.0, 0.010 * breath)),
            body_rot=Matrix.Rotation(0.02 * breath, 3, 'X'),
            frill_open=0.02 + 0.015 * breath,
            glow_strength=0.02,
            head_pitch=0.04 * math.sin(phase * 2.0),
            head_thrust=0.0,
            spit_drop_scale=0.01,
            ant_sweep=0.08 * math.sin(phase),
            foot_targets=planted,
        )

    # 2. SpitterCrawl (0.600 s, 36 frames): nimble scuttle with frill kept tightly folded back.
    _new_action(rig, 'SpitterCrawl')
    crawl_frames = 36
    for frame in range(crawl_frames + 1):
        phase = frame / crawl_frames * math.tau
        feet = _tripod_foot_targets(
            SPITTER_LEGS, SPITTER_GROUND_OFFSET, phase, stride_y=0.14, lift_z=0.09
        )
        _key_spitter_frame(
            rig,
            frame,
            body_offset=Vector((0.022 * math.sin(phase), 0.0, 0.015 * abs(math.sin(phase)))),
            body_rot=Matrix.Rotation(0.05 * math.sin(phase), 3, 'Y')
            @ Matrix.Rotation(-0.02, 3, 'X'),
            frill_open=0.0,
            glow_strength=0.02,
            head_pitch=-0.04,
            head_thrust=0.0,
            spit_drop_scale=0.01,
            ant_sweep=-0.16 + 0.06 * math.sin(phase * 2.0),
            foot_targets=feet,
        )

    # 3. SpitterSpit (0.900 s, 54 frames):
    #    0.000-0.800 s (f0..48): plant feet, spread frill into broad glowing fan, charge spit.
    #    0.800 s (f48): mouth spit release at full fan extension!
    #    0.800-0.900 s (f48..54): forward mouth-spit thrust into post-spit follow-through pose.
    _new_action(rig, 'SpitterSpit')
    spit_frames = 54
    release_frame = 48
    for frame in range(spit_frames + 1):
        if frame <= release_frame:
            t = frame / release_frame
            plant = _smoothstep(t / 0.25)
            fan = _lerp(0.02, 1.0, _smoothstep((t - 0.05) / 0.72))
            pulse = (
                0.05
                * math.sin((t - 0.70) / 0.30 * math.tau)
                * _smoothstep((t - 0.70) / 0.08)
                * (1.0 - _smoothstep((t - 0.92) / 0.08))
                if t > 0.70
                else 0.0
            )
            glow = _lerp(0.02, 1.15, _smoothstep((t - 0.12) / 0.78)) + pulse
            coil = _smoothstep((t - 0.55) / 0.35)
            body_offset = Vector((0.0, 0.05 * coil, -0.025 * plant + 0.03 * (fan - 0.02) / 0.98))
            body_rot = Matrix.Rotation(-0.14 * (fan - 0.02) / 0.98 - 0.05 * coil, 3, 'X')
            head_pitch = 0.08 * (fan - 0.02) / 0.98 - 0.04 * coil
            head_thrust = -0.02 * coil
            drop_scale = _lerp(0.01, 1.0, _smoothstep((t - 0.55) / 0.40))
            ant_sweep = _lerp(0.0, -0.22, (fan - 0.02) / 0.98)
        else:
            k = _smoothstep((frame - release_frame) / (spit_frames - release_frame))
            fan = 1.0
            glow = _lerp(1.15, 0.95, k)
            body_offset = Vector((0.0, _lerp(0.05, -0.04, k), _lerp(0.005, -0.015, k)))
            body_rot = Matrix.Rotation(_lerp(-0.19, 0.06, k), 3, 'X')
            head_pitch = _lerp(0.04, 0.08, k)
            head_thrust = _lerp(-0.02, 0.09, k)
            drop_scale = 0.01 if frame > release_frame + 1 else 0.65
            ant_sweep = _lerp(-0.22, -0.28, k)
        feet = _planted_foot_targets(
            SPITTER_LEGS,
            SPITTER_GROUND_OFFSET,
            splay_x=0.09 * _smoothstep(frame / 14.0),
            spread_y=0.05 * _smoothstep(frame / 14.0),
        )
        _key_spitter_frame(
            rig,
            frame,
            body_offset=body_offset,
            body_rot=body_rot,
            frill_open=fan,
            glow_strength=glow,
            head_pitch=head_pitch,
            head_thrust=head_thrust,
            spit_drop_scale=drop_scale,
            ant_sweep=ant_sweep,
            foot_targets=feet,
        )

    # 4. SpitterRecovery (0.900 s, 54 frames):
    #    Starts at exact SpitterSpit f54 pose, dims glow first, folds frill completely flat
    #    back over the carapace, and relaxes legs cleanly into Idle/Crawl frame 0.
    _new_action(rig, 'SpitterRecovery')
    rec_frames = 54
    for frame in range(rec_frames + 1):
        u = frame / rec_frames
        glow = _lerp(0.95, 0.02, _smoothstep(u / 0.34))
        fan = _lerp(1.0, 0.02, _smoothstep((u - 0.14) / 0.68))
        settle = _smoothstep((u - 0.25) / 0.70)
        body_offset = Vector((0.0, _lerp(-0.04, 0.0, settle), _lerp(-0.015, 0.0, settle)))
        body_rot = Matrix.Rotation(_lerp(0.06, 0.0, settle), 3, 'X')
        head_pitch = _lerp(0.08, 0.0, _smoothstep(u / 0.65))
        head_thrust = _lerp(0.09, 0.0, _smoothstep(u / 0.45))
        ant_sweep = _lerp(-0.28, 0.0, _smoothstep((u - 0.12) / 0.70))
        splay = _lerp(0.09, 0.0, _smoothstep((u - 0.45) / 0.55))
        feet = _planted_foot_targets(
            SPITTER_LEGS,
            SPITTER_GROUND_OFFSET,
            splay_x=splay,
            spread_y=0.05 * (1.0 - _smoothstep((u - 0.45) / 0.55)),
        )
        _key_spitter_frame(
            rig,
            frame,
            body_offset=body_offset,
            body_rot=body_rot,
            frill_open=fan,
            glow_strength=glow,
            head_pitch=head_pitch,
            head_thrust=head_thrust,
            spit_drop_scale=0.01,
            ant_sweep=ant_sweep,
            foot_targets=feet,
        )

    # 5. SpitterDeath (0.800 s, 48 frames): roach-family belly-up roll, frill wilts flat & dims.
    _new_action(rig, 'SpitterDeath')
    death_frames = 48
    roll_end = death_frames * 0.58
    lift_end = death_frames * 0.34
    fan_axis = _fan_plane_axis()
    for frame in range(death_frames + 1):
        turn = _smoothstep(frame / roll_end)
        settle = max(0.0, min(1.0, (frame - roll_end) / (death_frames - roll_end)))
        roll = math.pi * turn + 0.18 * math.sin(math.tau * settle) * (1.0 - settle)
        lift = 0.26 * math.sin(math.pi * turn) - 0.055 * turn
        lift += 0.14 * math.sin(math.pi * min(frame / lift_end, 1.0)) ** 2
        lift += 0.03 * abs(math.sin(math.tau * settle)) * (1.0 - settle)
        body_offset = Vector((0.0, 0.0, lift))
        body_rot = Matrix.Rotation(-0.08 * turn, 3, 'X') @ Matrix.Rotation(roll, 3, 'Y')
        _key_body(rig.pose.bones['Body'], body_offset, body_rot, frame)

        # Frill pleats tightly inward against the carapace and dims out completely.
        _key_local(
            rig.pose.bones['FrillBase'],
            (0.0, 0.04, 0.145),
            Matrix.Rotation(-math.radians(74.0), 3, 'X'),
            frame,
        )
        for idx, (angle_deg, _) in enumerate(SPITTER_RIB_SPECS):
            target_deg = angle_deg * 0.16
            _key_local(
                rig.pose.bones[f'FrillRib{idx}'],
                (0.0, 0.0, 0.0),
                Matrix.Rotation(math.radians(target_deg - angle_deg), 3, fan_axis),
                frame,
                scale=(1.0, 0.74, 1.0),
            )
            _key_local(
                rig.pose.bones[f'FrillGlow{idx}'],
                (0.0, 0.0, 0.0),
                Matrix.Identity(3),
                frame,
                scale=(0.02, 0.02, 0.02),
            )

        _key_local(
            rig.pose.bones['Head'],
            (0.0, 0.0, 0.0),
            Matrix.Rotation(-0.16 * turn, 3, 'X'),
            frame,
        )
        _key_local(
            rig.pose.bones['SpitDrop'],
            (0.0, 0.0, 0.0),
            Matrix.Identity(3),
            frame,
            scale=(0.01, 0.01, 0.01),
        )
        for side, suffix in ((-1, 'R'), (1, 'L')):
            _key_local(
                rig.pose.bones[f'Antenna{suffix}'],
                (0.0, 0.0, 0.0),
                Matrix.Rotation(side * 1.25 * turn, 3, 'Y') @ Matrix.Rotation(-0.22 * turn, 3, 'X'),
                frame,
            )
        _key_curled_death_legs(rig, SPITTER_LEGS, body_rot, frame, death_frames)

    _reset_pose(rig)


def build_spitter_roach():
    """Build the Fan Spitter roach source scene (call save_export('spitter_roach') after)."""
    bpy.context.scene.render.fps = FPS
    mats = _spitter_materials()
    rig = _build_spitter_rig()
    _build_spitter_meshes(rig, mats)
    _animate_spitter(rig)
    _assert_roach_contract(
        rig,
        SPITTER_GROUND_OFFSET,
        idle_clip='SpitterIdle',
        crawl_clip='SpitterCrawl',
        attack_clip='SpitterSpit',
        attack_frames=54,
        recovery_clip='SpitterRecovery',
        recovery_frames=54,
        death_clip='SpitterDeath',
        death_frames=48,
        planted_checks=(
            ('SpitterIdle', 0),
            ('SpitterIdle', 60),
            ('SpitterSpit', 0),
            ('SpitterSpit', 24),
            ('SpitterSpit', 48),
            ('SpitterSpit', 54),
            ('SpitterRecovery', 0),
            ('SpitterRecovery', 24),
            ('SpitterRecovery', 54),
        ),
    )
    return rig
