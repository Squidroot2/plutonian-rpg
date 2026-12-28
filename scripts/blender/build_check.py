"""Check every authored body build against the shared landmarks and worn armour.

Run with blender --background -noaudio --factory-startup --python-exit-code 1 \\
  --python scripts/blender/build_check.py

Sources are opened read-only and nothing is saved. Two things are compared
with the neutral body, because the neutral fit is the accepted baseline:

- the lowest point and the hand vertices of the posed body, per sampled frame;
- how far the torso layers stand proud of each rigid body armour. Torso, mantle,
  and armour all follow the `spine` bone, so their rest-pose fit holds in every clip.

Exits non-zero when a build moves a landmark or pushes the body through armour
that covers the neutral one.
"""

import math
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
import background_armor
import builds

ROOT = Path(__file__).resolve().parents[2]
CLIPS = ('Idle', 'Walk', 'Run', 'SpearRun', 'SpearThrust', 'SwordMainSlash', 'PlutonianDeath')
# Shared with the marking fits in markings.py, so a new body garment is
# clearance-checked and fitted from the one list in background_armor.py.
TORSO_ARMOR = background_armor.BODY_GARMENTS
LANDMARK_TOLERANCE_M = 1e-5
# The faceted shells already sit within a few millimetres of the mantle.
FIT_TOLERANCE_M = 0.004
PROBE_RADIUS_M = 1.5
PROBE_ANGLES = 96
PROBE_HEIGHTS = [0.655 + 0.01 * step for step in range(60)]


def select_build(objects, name):
    for obj in objects:
        if obj.data.shape_keys:
            for key in obj.data.shape_keys.key_blocks[1:]:
                key.value = float(key.name == name)
    bpy.context.view_layer.update()


def posed_vertices(objects):
    depsgraph = bpy.context.evaluated_depsgraph_get()
    result = []
    for obj in objects:
        evaluated = obj.evaluated_get(depsgraph)
        mesh = evaluated.to_mesh()
        result += [evaluated.matrix_world @ vertex.co for vertex in mesh.vertices]
        evaluated.to_mesh_clear()
    return result


def surface(objects, frame=None):
    """World-space triangles of evaluated meshes, optionally re-based out of a bone frame."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    vertices, polygons = [], []
    for obj in objects:
        evaluated = obj.evaluated_get(depsgraph)
        mesh = evaluated.to_mesh()
        matrix = (frame or Matrix.Identity(4)) @ evaluated.matrix_world
        base = len(vertices)
        vertices += [matrix @ vertex.co for vertex in mesh.vertices]
        polygons += [[base + index for index in polygon.vertices] for polygon in mesh.polygons]
        evaluated.to_mesh_clear()
    return BVHTree.FromPolygons(vertices, polygons)


def outer_radii(tree):
    """Outermost radius around the spine for each probe, or None where nothing is hit."""
    radii = {}
    for z in PROBE_HEIGHTS:
        for step in range(PROBE_ANGLES):
            angle = math.tau * step / PROBE_ANGLES
            outward = Vector((math.cos(angle), math.sin(angle), 0))
            origin = outward * PROBE_RADIUS_M + Vector((0, 0, z))
            hit = tree.ray_cast(origin, -outward, PROBE_RADIUS_M)
            radii[z, step] = None if hit[0] is None else PROBE_RADIUS_M - hit[3]
    return radii


def check_landmarks(rig, parts):
    failures = []
    hands = [obj for obj in parts if obj.name.startswith(('Hand', 'Foot'))]
    if not rig.animation_data:
        rig.animation_data_create()
    for clip in CLIPS:
        rig.animation_data.action = bpy.data.actions[clip]
        start, end = (int(frame) for frame in rig.animation_data.action.frame_range)
        worst = dict.fromkeys(builds.BUILDS, 0.0)
        first, swing = None, 0.0
        for frame in range(start, end + 1):
            bpy.context.scene.frame_set(frame)
            select_build(parts, None)
            held = posed_vertices(hands)
            first = first or held
            swing = max(swing, max((a - b).length for a, b in zip(first, held)))
            floor = min(point.z for point in posed_vertices(parts))
            for name in builds.BUILDS:
                select_build(parts, name)
                moved = max((a - b).length for a, b in zip(held, posed_vertices(hands)))
                sunk = abs(min(point.z for point in posed_vertices(parts)) - floor)
                worst[name] = max(worst[name], moved, sunk)
        if swing < LANDMARK_TOLERANCE_M:
            failures.append(f'{clip} did not pose the hands or feet')
        for name, distance in worst.items():
            print(f'landmarks {clip:16} {name:6} max shift {distance:.6f} m')
            if distance > LANDMARK_TOLERANCE_M:
                failures.append(f'{name} moves a hand, foot, or the ground contact in {clip}')
    select_build(parts, None)
    rig.animation_data.action = None
    for bone in rig.pose.bones:
        bone.matrix_basis = Matrix.Identity(4)
    bpy.context.view_layer.update()
    return failures


def check_armor(rig, parts):
    failures = []
    torso = [obj for obj in parts if obj.name in ('Torso', 'Mantle')]
    spine = Matrix.Translation(rig.data.bones['spine'].head_local)
    bodies = {}
    for name in (None, *builds.BUILDS):
        select_build(parts, name)
        bodies[name] = outer_radii(surface(torso))
    select_build(parts, None)
    for armor in TORSO_ARMOR:
        with bpy.data.libraries.load(str(ROOT / 'art' / f'{armor}.blend')) as (source, target):
            target.objects = source.objects
        gear = [obj for obj in target.objects if obj is not None]
        for obj in gear:
            bpy.context.scene.collection.objects.link(obj)
        bpy.context.view_layer.update()
        shell = outer_radii(surface([obj for obj in gear if obj.type == 'MESH'], spine))
        for name in builds.BUILDS:
            proud, probes, where = 0.0, 0, None
            for probe, limit in shell.items():
                neutral, body = bodies[None][probe], bodies[name][probe]
                if limit is None or body is None:
                    continue
                # Only what this build adds beyond both the shell and the neutral body.
                excess = body - max(limit, neutral or 0.0)
                probes += excess > FIT_TOLERANCE_M
                if excess > proud:
                    proud, where = excess, probe
            at = f' at z={where[0]:.2f} angle={360 * where[1] / PROBE_ANGLES:.0f}' if where else ''
            print(f'fit {armor:17} {name:6} adds {proud:.4f} m, {probes} exposed probes{at}')
            if probes:
                failures.append(f'{name} pushes the body {proud:.4f} m through {armor}')
        for obj in gear:
            bpy.data.objects.remove(obj)
    return failures


def main():
    bpy.ops.wm.open_mainfile(filepath=str(ROOT / 'art/plutonian.blend'))
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == 'ARMATURE')
    parts = [obj for obj in bpy.context.scene.objects if obj.type == 'MESH']
    failures = check_landmarks(rig, parts) + check_armor(rig, parts)
    for failure in failures:
        print(f'FAIL {failure}')
    if failures:
        raise SystemExit(1)
    print('Every build keeps its landmarks and fits the shipped body armour')


main()
