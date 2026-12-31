"""Stage two .blend sources together read-only and report contact and grounding.

Run headless from the repository root:

    blender --background -noaudio --factory-startup --python-exit-code 1 \\
        --python scripts/blender/stage_check.py -- --target art/vellik.blend \\
        --actor art/plutonian.blend --action PetVellik \\
        --stance 0,0,2.25 --facing 0,0,-1 --ref-action Idle:1

Staging inputs use Bevy coordinates (Y up, +Z forward) and are converted
internally to Blender's frame (Z up, -Y forward).
The target stays at the origin and the actor is placed relative to it.
Sources are appended into a throwaway scene and never saved,
so no .blend file is modified.
Metrics are printed per frame and as a summary:
signed mesh clearance, foot grounding, collider clearance,
maximum bone scale, and optional start/end pose parity.
"""

import argparse
import math
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_ACTOR = ROOT / 'art/plutonian.blend'
PARITY_TOLERANCE = 1e-6
# Mirrors PLUTONIAN_COLLIDER_RADIUS_M in crates/plutonian-asset-contracts/src/geometry.rs; keep the two in sync.
PLUTONIAN_COLLIDER_RADIUS_M = 0.32
# Bevy (x, y, z) -> Blender (x, -z, y): Y-up/+Z-forward becomes Z-up/-Y-forward.
BEVY_TO_BLENDER = Matrix(((1, 0, 0), (0, 0, -1), (0, 1, 0)))


def bevy_to_blender(value):
    return Vector((value[0], -value[2], value[1]))


def parse_vector3(text):
    parts = text.split(',')
    if len(parts) != 3:
        raise argparse.ArgumentTypeError(f'expected x,y,z, got {text!r}')
    try:
        return tuple(float(part) for part in parts)
    except ValueError:
        raise argparse.ArgumentTypeError(f'expected numbers x,y,z, got {text!r}') from None


def parse_clearance(text):
    if ':' not in text:
        raise argparse.ArgumentTypeError(f'expected <actor_mesh>:<target_mesh>, got {text!r}')
    actor, target = (part.strip() for part in text.split(':', 1))
    if not actor or not target:
        raise argparse.ArgumentTypeError(f'expected <actor_mesh>:<target_mesh>, got {text!r}')
    return actor, target


def parse_rotate_target(text):
    if ':' not in text:
        raise argparse.ArgumentTypeError(f'expected <node>:<rx,ry,rz>, got {text!r}')
    node, angles = text.rsplit(':', 1)
    if not node.strip():
        raise argparse.ArgumentTypeError(f'expected <node>:<rx,ry,rz>, got {text!r}')
    return node.strip(), parse_vector3(angles)


def parse_ref_action(text):
    if ':' not in text:
        raise argparse.ArgumentTypeError(f'expected <clip>:<frame>, got {text!r}')
    clip, frame = text.rsplit(':', 1)
    try:
        return clip.strip(), int(frame)
    except ValueError:
        raise argparse.ArgumentTypeError(f'expected <clip>:<frame>, got {text!r}') from None


def parse_frame_list(text):
    try:
        frames = [int(part) for part in text.split(',') if part.strip()]
    except ValueError:
        raise argparse.ArgumentTypeError(f'expected frame list, got {text!r}') from None
    if not frames:
        raise argparse.ArgumentTypeError(f'expected frame list, got {text!r}')
    return frames


def clear_default_scene():
    # --factory-startup still seeds a Cube, Camera, and Light;
    # the staged scene must contain only the appended sources.
    for obj in list(bpy.context.scene.objects):
        bpy.data.objects.remove(obj, do_unlink=True)


def resolve_path(text):
    path = Path(text).expanduser()
    if path.is_absolute():
        return path
    rooted = ROOT / path
    return rooted if rooted.exists() else path.absolute()


def load_file(path):
    if not path.is_file():
        raise RuntimeError(f'Blender source not found: {path}')
    with bpy.data.libraries.load(str(path), link=False) as (data_from, data_to):
        data_to.objects = data_from.objects
        data_to.actions = data_from.actions
        # data_from lists are the names as authored in the source file.
        # Blender renames appended datablocks that collide with already-loaded
        # ones (for example `Hand` -> `Hand.003`), so resolution by user-facing
        # name keys off these originals, paired with the loaded datablocks by index.
        from_objects = list(data_from.objects)
        from_actions = list(data_from.actions)
    objects = list(data_to.objects)
    for obj in objects:
        bpy.context.scene.collection.objects.link(obj)
    objects_by_name = dict(zip(from_objects, objects))
    actions_by_name = dict(zip(from_actions, data_to.actions))
    return objects, actions_by_name, objects_by_name


def find_action(name, actions_by_name):
    action = actions_by_name.get(name)
    if action is not None:
        return action
    known = ', '.join(sorted(actions_by_name)) or '(none)'
    raise RuntimeError(f'Action {name!r} not found; loaded actions: {known}')


def assign_action(rig, action):
    if rig.animation_data is None:
        rig.animation_data_create()
    rig.animation_data.action = action
    if rig.animation_data.action_slot is None and action.slots:
        rig.animation_data.action_slot = action.slots[0]


def find_object(objects_by_name, name, label):
    obj = objects_by_name.get(name)
    if obj is not None:
        return obj
    raise RuntimeError(f'{label} {name!r} not found; loaded: ' + ', '.join(sorted(objects_by_name)))


def resolve_meshes(objects_by_name, name, label):
    obj = find_object(objects_by_name, name, label)
    meshes = (
        [obj] if obj.type == 'MESH' else [o for o in obj.children_recursive if o.type == 'MESH']
    )
    if not meshes:
        raise RuntimeError(f'{label} {name!r} has no mesh geometry')
    return meshes


def placement_matrix(stance, facing):
    if math.hypot(facing[0], facing[2]) < 1e-9:
        raise RuntimeError('--facing must be a nonzero horizontal vector (x,z in Bevy coordinates)')
    yaw = math.atan2(facing[0], facing[2])
    return Matrix.Translation(bevy_to_blender(stance)) @ Matrix.Rotation(yaw, 4, 'Z')


def place_actor(objects, matrix):
    bpy.context.view_layer.update()
    for obj in objects:
        if obj.parent is None:
            obj.matrix_world = matrix @ obj.matrix_world
    bpy.context.view_layer.update()


def rotate_target(objects_by_name, name, euler_bevy_degrees):
    obj = find_object(objects_by_name, name, 'Target node')
    rx, ry, rz = (math.radians(angle) for angle in euler_bevy_degrees)
    bevy_rotation = (
        Matrix.Rotation(rz, 3, 'Z') @ Matrix.Rotation(ry, 3, 'Y') @ Matrix.Rotation(rx, 3, 'X')
    )
    blender_rotation = BEVY_TO_BLENDER @ bevy_rotation @ BEVY_TO_BLENDER.transposed()
    location, rotation, scale = obj.matrix_local.decompose()
    delta = blender_rotation.to_quaternion()
    obj.matrix_local = Matrix.LocRotScale(location, delta @ rotation, scale)


def evaluated_vertices_faces(obj, depsgraph):
    evaluated = obj.evaluated_get(depsgraph)
    mesh = evaluated.to_mesh()
    verts = [evaluated.matrix_world @ vertex.co for vertex in mesh.vertices]
    faces = [tuple(poly.vertices) for poly in mesh.polygons]
    evaluated.to_mesh_clear()
    if not verts or not faces:
        raise RuntimeError(f'{obj.name!r} evaluated to empty geometry')
    return verts, faces


def point_inside(point, tree):
    # Ray-parity test along a deliberately unaligned direction,
    # so the ray is unlikely to pass exactly through a shared edge.
    direction = Vector((0.317, 0.213, 1.0)).normalized()
    origin = Vector(point)
    crossings = 0
    for _ in range(64):
        hit, _normal, _index, _distance = tree.ray_cast(origin, direction)
        if hit is None:
            break
        crossings += 1
        origin = hit + direction * 1e-4
    return crossings % 2 == 1


def signed_distance(verts_a, faces_a, verts_b, faces_b):
    tree_a = BVHTree.FromPolygons(verts_a, faces_a)
    tree_b = BVHTree.FromPolygons(verts_b, faces_b)
    unsigned_min = math.inf
    deepest = 0.0
    for verts, tree in ((verts_a, tree_b), (verts_b, tree_a)):
        for vertex in verts:
            _location, _normal, _index, distance = tree.find_nearest(vertex)
            unsigned_min = min(unsigned_min, distance)
            if distance > 1e-6 and point_inside(vertex, tree):
                deepest = max(deepest, distance)
    if deepest > 0:
        return -deepest
    if tree_a.overlap(tree_b):
        # Faces cross without any vertex landing inside the other mesh.
        return -unsigned_min
    return unsigned_min


def pair_clearance(actor_meshes, target_meshes, depsgraph):
    best = math.inf
    for actor_mesh in actor_meshes:
        verts_a, faces_a = evaluated_vertices_faces(actor_mesh, depsgraph)
        for target_mesh in target_meshes:
            verts_b, faces_b = evaluated_vertices_faces(target_mesh, depsgraph)
            best = min(best, signed_distance(verts_a, faces_a, verts_b, faces_b))
    return best


def foot_measurements(foot_meshes, depsgraph):
    min_z = math.inf
    points = []
    for obj in foot_meshes:
        verts, _faces = evaluated_vertices_faces(obj, depsgraph)
        for vertex in verts:
            min_z = min(min_z, vertex.z)
            points.append(vertex)
    return min_z, points


def collider_clearance(points, collider, radius):
    wx, _wy, wz = collider
    half_x, half_z = wx / 2, wz / 2
    best = math.inf
    for point in points:
        # Blender (x, y) is Bevy (x, z) on the ground plane.
        qx = abs(point.x) - half_x
        qz = abs(-point.y) - half_z
        outside = math.hypot(max(qx, 0.0), max(qz, 0.0))
        inside = min(max(qx, qz), 0.0)
        best = min(best, outside + inside - radius)
    return best


def max_bone_scale(rigs):
    best_value, best_bone = 0.0, '-'
    for rig in rigs:
        for pose_bone in rig.pose.bones:
            value = max(pose_bone.scale)
            if value > best_value:
                best_value, best_bone = value, pose_bone.name
    return best_value, best_bone


def pose_snapshot(rigs):
    return {rig.name: {bone.name: bone.matrix.copy() for bone in rig.pose.bones} for rig in rigs}


def reset_pose_channels(rigs):
    # An action only overwrites the channels it keys; without a reset, a snapshot
    # taken after switching actions inherits stale location/rotation/scale values
    # left by the previously evaluated action.
    for rig in rigs:
        for pose_bone in rig.pose.bones:
            pose_bone.matrix_basis = Matrix.Identity(4)


def snapshot_at(rigs, action, frame):
    reset_pose_channels(rigs)
    for rig in rigs:
        assign_action(rig, action)
    bpy.context.scene.frame_set(frame)
    bpy.context.view_layer.update()
    return pose_snapshot(rigs)


def snapshot_diff(first, second):
    worst = 0.0
    for rig_name, bones in first.items():
        for bone_name, matrix in bones.items():
            other = second[rig_name][bone_name]
            worst = max(
                worst,
                max(
                    abs(a - b) for row_a, row_b in zip(matrix, other) for a, b in zip(row_a, row_b)
                ),
            )
    return worst


def aim(obj, location, destination):
    obj.location = location
    obj.rotation_euler = (
        (Vector(destination) - Vector(location)).to_track_quat('-Z', 'Y').to_euler()
    )


def render_views(directory, frames, rigs, action, stance, facing):
    directory.mkdir(parents=True, exist_ok=True)
    scene = bpy.context.scene
    scene.render.engine = 'BLENDER_EEVEE'
    scene.render.resolution_x = 960
    scene.render.resolution_y = 720
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGB'

    world = bpy.data.worlds.new('Stage check world')
    world.use_nodes = True
    background = world.node_tree.nodes['Background']
    background.inputs['Color'].default_value = (0.05, 0.06, 0.08, 1)
    background.inputs['Strength'].default_value = 0.6
    scene.world = world

    bpy.ops.object.light_add(type='SUN', location=(6, -8, 12))
    sun = bpy.context.object
    aim(sun, sun.location, (0, 0, 0))
    sun.data.energy = 3.0

    bpy.ops.mesh.primitive_plane_add(size=40, location=(0, 0, 0))
    ground = bpy.context.object
    material = bpy.data.materials.new('Stage check ground')
    material.use_nodes = True
    principled = material.node_tree.nodes['Principled BSDF']
    principled.inputs['Base Color'].default_value = (0.03, 0.035, 0.045, 1)
    principled.inputs['Roughness'].default_value = 1.0
    ground.data.materials.append(material)

    bpy.ops.object.camera_add()
    camera = bpy.context.object
    camera.data.lens = 42
    scene.camera = camera

    actor_pos = bevy_to_blender(stance)
    forward = bevy_to_blender(facing)
    forward.z = 0
    forward.normalize()
    side = forward.cross(Vector((0, 0, 1)))
    mid = Vector((actor_pos.x / 2, actor_pos.y / 2, 1.1))
    contact = Vector((mid.x, mid.y, 1.25))
    views = [
        ('three-quarter', mid - forward * 2.2 + side * 3.2 + Vector((0, 0, 2.0)), mid),
        ('side', contact + side * 3.0 + Vector((0, 0, 0.5)), contact),
        ('behind', actor_pos - forward * 4.2 + Vector((0, 0, 2.3)), Vector((0, 0, 1.1))),
    ]
    for rig in rigs:
        assign_action(rig, action)
    for frame in frames:
        scene.frame_set(frame)
        bpy.context.view_layer.update()
        for view_name, eye, look_at in views:
            aim(camera, eye, look_at)
            output = directory / f'frame-{frame:03d}-{view_name}.png'
            scene.render.filepath = str(output)
            bpy.ops.render.render(write_still=True)
            print(f'rendered {output}')


def add_arguments(parser):
    parser.add_argument('--target', required=True, help='target .blend path (staged at the origin)')
    parser.add_argument('--actor', default=str(DEFAULT_ACTOR), help='actor .blend path')
    parser.add_argument('--action', required=True, help='actor animation clip to sample')
    parser.add_argument('--stance', type=parse_vector3, default=(0.0, 0.0, 0.0))
    parser.add_argument('--facing', type=parse_vector3, default=(0.0, 0.0, 1.0))
    parser.add_argument('--start', type=int, default=None, help='first frame (default: clip start)')
    parser.add_argument('--end', type=int, default=None, help='last frame (default: clip end)')
    parser.add_argument('--step', type=int, default=1, help='frame step (default: 1)')
    parser.add_argument(
        '--collider', type=parse_vector3, default=None, help='target box wx,wy,wz (Bevy)'
    )
    parser.add_argument('--actor-radius', type=float, default=PLUTONIAN_COLLIDER_RADIUS_M)
    parser.add_argument('--ref-action', type=parse_ref_action, default=None, help='<clip>:<frame>')
    parser.add_argument('--clearance', type=parse_clearance, action='append', default=[])
    parser.add_argument('--rotate-target', type=parse_rotate_target, action='append', default=[])
    parser.add_argument('--render', dest='render_dir', default=None, help='PNG output directory')
    parser.add_argument(
        '--frames', type=parse_frame_list, default=None, help='render frames, e.g. 0,15,54'
    )
    parser.add_argument('--fail-on-penetration', action='store_true')


def main(argv=None):
    parser = argparse.ArgumentParser(description='Stage-check two .blend sources read-only.')
    add_arguments(parser)
    args = parser.parse_args(argv)
    if args.step < 1:
        parser.error('--step must be >= 1')
    if args.actor_radius < 0:
        parser.error('--actor-radius must be >= 0')
    if args.collider is not None and min(args.collider) <= 0:
        parser.error('--collider components must be > 0')
    if args.frames is not None and not args.render_dir:
        parser.error('--frames requires --render')

    clear_default_scene()
    _target_objects, _target_actions, target_by_name = load_file(resolve_path(args.target))
    actor_objects, actor_actions, actor_by_name = load_file(resolve_path(args.actor))
    place_actor(actor_objects, placement_matrix(args.stance, args.facing))
    for node, angles in args.rotate_target:
        rotate_target(target_by_name, node, angles)
        print(f'rotated target {node!r} by Bevy Euler degrees {angles}')

    rigs = [obj for obj in actor_objects if obj.type == 'ARMATURE']
    if not rigs:
        raise RuntimeError('actor source has no armature to animate')
    action = find_action(args.action, actor_actions)
    for rig in rigs:
        assign_action(rig, action)

    pairs = []
    for actor_name, target_name in args.clearance:
        label = f'{actor_name}:{target_name}'
        pairs.append(
            (
                label,
                resolve_meshes(actor_by_name, actor_name, 'Actor mesh'),
                resolve_meshes(target_by_name, target_name, 'Target mesh'),
            )
        )
    actor_meshes = [obj for obj in actor_objects if obj.type == 'MESH']
    foot_meshes = [obj for obj in actor_meshes if obj.name.startswith('Foot')] or actor_meshes

    clip_start = math.ceil(action.frame_range[0])
    clip_end = math.floor(action.frame_range[1])
    start = clip_start if args.start is None else args.start
    end = clip_end if args.end is None else args.end
    if end < start:
        parser.error(f'frame range {start}..{end} is empty')
    frames = list(range(start, end + 1, args.step))

    scene = bpy.context.scene
    pair_min = {label: (math.inf, None) for label, _actor, _target in pairs}
    pair_penetrations = {}
    feet_min = (math.inf, None)
    collider_min = (math.inf, None)
    collider_penetrations = []
    scale_max = (0.0, None, '-')
    for frame in frames:
        scene.frame_set(frame)
        bpy.context.view_layer.update()
        depsgraph = bpy.context.evaluated_depsgraph_get()
        parts = []
        for label, actor_pair, target_pair in pairs:
            value = pair_clearance(actor_pair, target_pair, depsgraph)
            parts.append(f'{label}={value:.3f}')
            if value < pair_min[label][0]:
                pair_min[label] = (value, frame)
            if value < 0:
                first_frame, first_value, count = pair_penetrations.get(label, (frame, value, 0))
                pair_penetrations[label] = (first_frame, first_value, count + 1)
        min_z, foot_points = foot_measurements(foot_meshes, depsgraph)
        parts.append(f'feet_min_z={min_z:.3f}')
        if min_z < feet_min[0]:
            feet_min = (min_z, frame)
        if args.collider is not None:
            if foot_meshes is actor_meshes:
                points = [rig.matrix_world.translation.copy() for rig in rigs]
            else:
                points = foot_points
            value = collider_clearance(points, args.collider, args.actor_radius)
            parts.append(f'collider={value:.3f}')
            if value < collider_min[0]:
                collider_min = (value, frame)
            if value < 0:
                collider_penetrations.append(frame)
        scale, bone = max_bone_scale(rigs)
        parts.append(f'bone_scale={scale:.3f}')
        if scale > scale_max[0]:
            scale_max = (scale, frame, bone)
        print(f'frame {frame}: ' + ' '.join(parts))

    parity = []
    if args.ref_action is not None:
        ref_clip, ref_frame = args.ref_action
        ref_action = find_action(ref_clip, actor_actions)
        reference = snapshot_at(rigs, ref_action, ref_frame)
        for frame in (start, end):
            posed = snapshot_at(rigs, action, frame)
            diff = snapshot_diff(posed, reference)
            parity.append((frame, diff))
            verdict = 'exact' if diff <= PARITY_TOLERANCE else 'differs'
            print(f'ref-parity {ref_clip}:{ref_frame} frame {frame} max_diff={diff:.3e} {verdict}')

    render_frames = args.frames
    if args.render_dir and render_frames is None:
        render_frames = [start, end]
    if args.render_dir:
        render_views(
            resolve_path(args.render_dir), render_frames, rigs, action, args.stance, args.facing
        )

    print('Summary:')
    for label, _actor, _target in pairs:
        value, frame = pair_min[label]
        print(f'  clearance {label} min={value:.3f} m at frame {frame}')
    print(f'  feet min_z={feet_min[0]:.3f} m at frame {feet_min[1]}')
    if args.collider is not None:
        where = 'outside' if collider_min[0] >= 0 else 'inside'
        print(
            f'  collider clearance min={collider_min[0]:.3f} m at frame {collider_min[1]} ({where})'
        )
    print(f'  bone scale max={scale_max[0]:.3f} at frame {scale_max[1]} ({scale_max[2]})')
    for frame, diff in parity:
        verdict = 'exact' if diff <= PARITY_TOLERANCE else 'differs'
        print(f'  ref parity frame {frame} max_diff={diff:.3e} {verdict}')
    for label, (frame, value, count) in sorted(pair_penetrations.items()):
        print(f'  PENETRATION {label} frame {frame} signed={value:.3f} m ({count} frames)')
    if collider_penetrations:
        print(
            f'  PENETRATION collider frame {collider_penetrations[0]} '
            f'clearance={collider_min[0]:.3f} m ({len(collider_penetrations)} frames)'
        )
    if args.fail_on_penetration and (pair_penetrations or collider_penetrations):
        print('stage_check: penetration detected, exiting non-zero (--fail-on-penetration)')
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[sys.argv.index('--') + 1 :] if '--' in sys.argv else []))
