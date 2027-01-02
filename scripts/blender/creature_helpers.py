"""Shared rigging, animation, validation, and surface-snap helpers for Blender creatures."""

import math

import bpy
from mathutils import Matrix, Vector


def skin(obj, rig, bone, *, modifier='Skeleton'):
    """Bind all vertices of an object rigidly to one armature bone."""
    group = obj.vertex_groups.new(name=bone)
    group.add(list(range(len(obj.data.vertices))), 1.0, 'REPLACE')
    obj.modifiers.new(modifier, 'ARMATURE').object = rig
    obj.parent = rig


def skin_weighted(obj, rig, vertex_weights, *, modifier='Skeleton'):
    """Assign per-vertex bone weights from a list of `{bone_name: weight}` dicts."""
    groups = {}
    for v_idx, weights in enumerate(vertex_weights):
        for bone_name, weight in weights.items():
            if weight <= 0.0:
                continue
            if bone_name not in groups:
                groups[bone_name] = obj.vertex_groups.new(name=bone_name)
            groups[bone_name].add([v_idx], weight, 'REPLACE')
    obj.modifiers.new(modifier, 'ARMATURE').object = rig
    obj.parent = rig


def set_mesh_shading(mesh_data, smooth):
    """Set flat (`False`) or smooth (`True`) shading on every polygon of a mesh."""
    for poly in mesh_data.polygons:
        poly.use_smooth = smooth


def set_shading(obj, smooth):
    """Set flat (`False`) or smooth (`True`) shading on every polygon of an object's mesh."""
    set_mesh_shading(obj.data, smooth)


def smoothstep(t):
    """Cubic Hermite smoothstep clamped to `[0.0, 1.0]`."""
    u = max(0.0, min(1.0, t))
    return u * u * (3.0 - 2.0 * u)


def lerp(a, b, t):
    """Linearly interpolate between `a` and `b` by `t`."""
    return a + (b - a) * t


def key_pose(bone, offset, rotation, frame):
    """Key a world-space offset and 3x3 rotation matrix onto a pose bone."""
    rest = bone.bone.matrix_local.to_3x3()
    bone.location = rest.inverted() @ offset
    bone.rotation_mode = 'XYZ'
    bone.rotation_euler = (rest.inverted() @ rotation @ rest).to_euler('XYZ')
    bone.keyframe_insert('location', frame=frame, group=bone.name)
    bone.keyframe_insert('rotation_euler', frame=frame, group=bone.name)


def new_action(rig, name):
    """Create (or replace) a fake-user Action and assign it as `rig`'s active action."""
    previous = bpy.data.actions.get(name)
    if previous is not None:
        bpy.data.actions.remove(previous)
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    rig.animation_data.action = action
    return action


def reset_pose(rig):
    """Clear the active action and reset every pose bone to its rest transform."""
    if rig.animation_data is not None:
        rig.animation_data.action = None
    bpy.context.scene.frame_set(0)
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()


def scene_bounds(rig, action_name, frame, *, prefix=None):
    """Evaluate deformed world-space `(min, max)` mesh bounds for an action at `frame`."""
    rig.animation_data.action = bpy.data.actions[action_name]
    bpy.context.scene.frame_set(frame)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    mins = Vector((math.inf, math.inf, math.inf))
    maxs = Vector((-math.inf, -math.inf, -math.inf))
    found_vertex = False
    for obj in bpy.context.scene.objects:
        if obj.type != 'MESH':
            continue
        if prefix is not None and not obj.name.startswith(prefix):
            continue
        eval_obj = obj.evaluated_get(depsgraph)
        mesh = eval_obj.to_mesh()
        world = eval_obj.matrix_world
        for v in mesh.vertices:
            found_vertex = True
            p = world @ v.co
            mins.x = min(mins.x, p.x)
            mins.y = min(mins.y, p.y)
            mins.z = min(mins.z, p.z)
            maxs.x = max(maxs.x, p.x)
            maxs.y = max(maxs.y, p.y)
            maxs.z = max(maxs.z, p.z)
        eval_obj.to_mesh_clear()
    if not found_vertex:
        raise RuntimeError(
            f'No mesh vertices matched in {action_name!r} at frame {frame} (prefix={prefix!r})'
        )
    return mins, maxs


def assert_loop_seam(rig, action_name, end_frame, *, tolerance=1e-4):
    """Raise `RuntimeError` if frame 0 and `end_frame` bounds drift beyond `tolerance`."""
    min0, max0 = scene_bounds(rig, action_name, 0)
    min1, max1 = scene_bounds(rig, action_name, end_frame)
    if (min0 - min1).length > tolerance or (max0 - max1).length > tolerance:
        raise RuntimeError(f'{action_name} loop seam mismatch between frame 0 and {end_frame}')
    return min0, max0


def assert_grounded(rig, action_name, frame=0, *, target_z=0.0, tolerance=0.02):
    """Raise `RuntimeError` if the lowest evaluated vertex at `frame` is not near `target_z`."""
    mins, maxs = scene_bounds(rig, action_name, frame)
    if abs(mins.z - target_z) > tolerance:
        raise RuntimeError(
            f'{action_name} frame {frame} not grounded near z={target_z:.3f}: min_z={mins.z:.3f}'
        )
    return mins, maxs


def _smooth_hit_normal(mesh, face_idx, loc_local, fallback_normal):
    """Interpolate vertex normals across a smooth-shaded polygon at `loc_local`."""
    poly = mesh.polygons[face_idx]
    if not poly.use_smooth:
        return fallback_normal
    verts = [mesh.vertices[idx] for idx in poly.vertices]
    if len(verts) < 3:
        return fallback_normal
    # Fan-triangulate the polygon and find the triangle containing `loc_local`.
    v0 = verts[0]
    p0 = v0.co
    for i in range(1, len(verts) - 1):
        v1 = verts[i]
        v2 = verts[i + 1]
        e1 = v1.co - p0
        e2 = v2.co - p0
        vp = loc_local - p0
        d11 = e1.dot(e1)
        d12 = e1.dot(e2)
        d22 = e2.dot(e2)
        dp1 = vp.dot(e1)
        dp2 = vp.dot(e2)
        denom = d11 * d22 - d12 * d12
        if abs(denom) < 1e-12:
            continue
        u = (d22 * dp1 - d12 * dp2) / denom
        v = (d11 * dp2 - d12 * dp1) / denom
        w = 1.0 - u - v
        if u >= -1e-4 and v >= -1e-4 and w >= -1e-4:
            blended = v0.normal * w + v1.normal * u + v2.normal * v
            if blended.length > 1e-6:
                return blended.normalized()
    return fallback_normal


def snap_to_surface(target_obj, ray_origin, ray_dir, *, distance=10.0):
    """Raycast onto `target_obj` in world space and return `(hit_location, hit_normal)`.

    Interpolates vertex normals against the evaluated mesh when the hit polygon is smooth-shaded,
    and returns the exact face normal on flat-shaded facets. Raises `RuntimeError` if the ray
    misses so feature placement errors fail fast.
    """
    world_dir = Vector(ray_dir)
    if world_dir.length <= 1e-12:
        raise ValueError('ray_dir must be non-zero')
    if distance <= 0.0:
        raise ValueError(f'distance must be positive (got {distance})')
    world_dir.normalize()

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    world_to_local = target_obj.matrix_world.inverted()
    local_origin = world_to_local @ Vector(ray_origin)
    local_vec = world_to_local.to_3x3() @ world_dir
    local_scale = local_vec.length
    if local_scale <= 1e-12:
        raise ValueError(f'Degenerate transform on {target_obj.name!r} along ray_dir')
    local_dir = local_vec / local_scale
    local_distance = distance * local_scale

    hit, loc_local, norm_local, face_idx = target_obj.ray_cast(
        local_origin, local_dir, distance=local_distance, depsgraph=depsgraph
    )
    if not hit:
        raise RuntimeError(
            f'Surface raycast missed {target_obj.name!r} from {tuple(ray_origin)} '
            f'along {tuple(ray_dir)}'
        )
    eval_obj = target_obj.evaluated_get(depsgraph)
    eval_mesh = eval_obj.to_mesh()
    try:
        norm_local = _smooth_hit_normal(eval_mesh, face_idx, loc_local, norm_local)
    finally:
        eval_obj.to_mesh_clear()
    world_loc = target_obj.matrix_world @ loc_local
    normal_matrix = world_to_local.transposed().to_3x3()
    world_normal = (normal_matrix @ norm_local).normalized()
    return world_loc, world_normal


def surface_frame(normal, *, up_hint=(0.0, 0.0, 1.0), facing_axis='-Y'):
    """Build a right-handed 3x3 rotation matrix aligned to an outward `normal`.

    - `facing_axis='-Y'` (default): local `-Y` points along `normal`, local `+Z` tracks `up_hint`
      (matches Blender's `-Y` forward convention for eyes, cheeks, and decals).
    - `facing_axis='+Z'`: local `+Z` points along `normal`, local `+Y` tracks `up_hint`
      (matches cones, crystals, and spikes authored along `+Z`).
    - `facing_axis='+Y'`: local `+Y` points along `normal`, local `+Z` tracks `up_hint`.
    """
    n = Vector(normal).normalized()
    up = Vector(up_hint).normalized()
    if abs(n.dot(up)) > 0.99:
        up = Vector((0.0, 1.0, 0.0)) if abs(n.y) < 0.9 else Vector((1.0, 0.0, 0.0))

    if facing_axis == '-Y':
        y_axis = -n
        x_axis = y_axis.cross(up).normalized()
        z_axis = x_axis.cross(y_axis).normalized()
    elif facing_axis == '+Y':
        y_axis = n
        x_axis = y_axis.cross(up).normalized()
        z_axis = x_axis.cross(y_axis).normalized()
    elif facing_axis == '+Z':
        z_axis = n
        x_axis = up.cross(z_axis).normalized()
        y_axis = z_axis.cross(x_axis).normalized()
    else:
        raise ValueError(f'Unsupported facing_axis {facing_axis!r}; expected "-Y", "+Y", or "+Z"')

    return Matrix(
        (
            (x_axis.x, y_axis.x, z_axis.x),
            (x_axis.y, y_axis.y, z_axis.y),
            (x_axis.z, y_axis.z, z_axis.z),
        )
    )


def place_on_surface(
    target_obj,
    ray_origin,
    ray_dir,
    *,
    inset=0.0,
    up_hint=(0.0, 0.0, 1.0),
    facing_axis='-Y',
    distance=10.0,
):
    """Snap to `target_obj` and return `(position, normal, frame_matrix, euler)`.

    Positive `inset` seats the point slightly inside the mesh along `-normal`
    (useful for eye bezels, cheeks, or crystal bases).
    """
    hit_loc, hit_normal = snap_to_surface(target_obj, ray_origin, ray_dir, distance=distance)
    frame = surface_frame(hit_normal, up_hint=up_hint, facing_axis=facing_axis)
    pos = hit_loc - hit_normal * inset
    return pos, hit_normal, frame, frame.to_euler('XYZ')
