"""Finish broad forms after placement, keeping attachment frames and collision bounds."""

import math
import random

import bmesh
import bpy
from asset_helpers import ico, material
from mathutils import Vector


def profile(name, center, rings, materials, segments=16):
    """Turn a sequence of (height, radius, finish index) sections around Z."""
    vertices, faces, indices = [], [], []
    for z, r, index in rings:
        for i in range(segments):
            a = math.tau * i / segments
            vertices.append((r * math.cos(a), r * math.sin(a), z))
            if len(vertices) > segments:
                k = len(vertices) - 1
                n = k + 1 if i + 1 < segments else k + 1 - segments
                faces.append((k - segments, n - segments, n, k))
                indices.append(index)
    faces.extend(
        [tuple(reversed(range(segments))), tuple(range(len(vertices) - segments, len(vertices)))]
    )
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    for mat in materials:
        mesh.materials.append(mat)
    for face, index in zip(mesh.polygons, indices):
        face.material_index = index
    obj = bpy.data.objects.new(name, mesh)
    obj.location = center
    bpy.context.collection.objects.link(obj)
    return obj


def refine(obj, radii):
    """Split the original triangular plates once, rounding their shared edges."""
    mesh = bmesh.new()
    mesh.from_mesh(obj.data)
    bmesh.ops.subdivide_edges(mesh, edges=list(mesh.edges), cuts=1, use_grid_fill=True)
    for vertex in mesh.verts:
        direction = Vector(c / r for c, r in zip(vertex.co, radii)).normalized()
        vertex.co = Vector(c * r for c, r in zip(direction, radii))
    mesh.to_mesh(obj.data)
    mesh.free()


def character(attach, skin, glow, hide):
    """Add nacre markings and layered cuffs to the shared rig in its rest pose."""
    trim = material('Burnished clasp', (0.45, 0.26, 0.12), metal=0.58, roughness=0.32)
    nacre = material('Nacre ridge', (0.16, 0.35, 0.33), 0.12, metal=0.26, roughness=0.48)
    attach(
        profile(
            'Mantle',
            (0, 0, 0),
            [
                (0.65, 0.35, 0),
                (0.67, 0.37, 1),
                (0.70, 0.37, 0),
                (0.715, 0.364, 1),
                (1.11, 0.26, 0),
                (1.16, 0.29, 0),
                (1.185, 0.29, 1),
                (1.23, 0.24, 0),
                (1.25, 0.21, 0),
            ],
            [hide, trim],
        ),
        'spine',
    )
    for side in (-1, 1):
        attach(
            profile(
                'Sensory horn',
                (side * 0.28, 0.015, 1.93),
                [
                    (-0.20, 0.087, 0),
                    (-0.12, 0.086, 0),
                    (-0.10, 0.09, 1),
                    (-0.075, 0.078, 1),
                    (0.045, 0.047, 0),
                    (0.055, 0.049, 1),
                    (0.14, 0.027, 0),
                    (0.18, 0.019, 1),
                ],
                [skin, nacre],
                10,
            ),
            'head',
        )
        attach(
            profile(
                'Wrist binding',
                (side * 0.416, 0, 0.78),
                [(-0.056, 0.093, 0), (-0.035, 0.102, 1), (0.055, 0.105, 0), (0.07, 0.101, 1)],
                [hide, trim],
            ),
            f'arm{side}',
        )
        attach(
            profile(
                'Gaiter',
                (side * 0.15, 0, 0.21),
                [(-0.08, 0.122, 0), (0.04, 0.132, 0), (0.06, 0.135, 1), (0.08, 0.13, 0)],
                [hide, trim],
            ),
            f'leg{side}',
        )
        for i in range(3):
            x = 0.098 + i * 0.067
            z = 0.035 + i * 0.054
            y = 0.26 * math.sqrt(1 - (x / 0.38) ** 2 - (z / 0.4) ** 2)
            plate = ico(
                'Crown scale', (side * x, y, 1.55 + z), (0.031, 0.019, 0.078 - i * 0.01), nacre, 2
            )
            plate.rotation_euler.y = side * 0.55
            attach(plate, 'head')
    attach(ico('Crown pearl', (0, 0.257, 1.55), (0.023, 0.014, 0.037), glow, 2), 'head')


def fracture(obj, rng, *, cuts=2, inset=0.93, triangulate=False):
    """Preserve original corners while breaking flat faces into irregular facets."""
    mesh = bmesh.new()
    mesh.from_mesh(obj.data)
    old = {tuple(vertex.co) for vertex in mesh.verts}
    bmesh.ops.subdivide_edges(mesh, edges=list(mesh.edges), cuts=cuts, use_grid_fill=True)
    for vertex in mesh.verts:
        if tuple(vertex.co) not in old:
            vertex.co *= rng.uniform(inset, 1.0)
    if triangulate:
        bmesh.ops.triangulate(mesh, faces=list(mesh.faces))
    mesh.to_mesh(obj.data)
    mesh.free()


def escarpment(obj, rng):
    # Preserve the original corners. Break up the long faces with inset fractures.
    fracture(obj, rng, cuts=3, inset=0.93)
    colors = obj.data.color_attributes.new(name='Rime', type='BYTE_COLOR', domain='POINT')
    for vertex, color in zip(obj.data.vertices, colors.data):
        t = min(1, max(0, vertex.co.z / 9 + 0.24 + rng.uniform(-0.13, 0.13)))
        color.color = (0.057 + 0.16 * t, 0.051 + 0.19 * t, 0.072 + 0.19 * t, 1)


def bevel_trim(prefixes):
    """Chamfer box trim once, after its final dimensions are available."""
    bpy.context.view_layer.update()
    for obj in bpy.context.scene.objects:
        if obj.name.startswith(prefixes) and len(obj.data.vertices) == 8:
            mesh = bmesh.new()
            mesh.from_mesh(obj.data)
            bmesh.ops.bevel(
                mesh,
                geom=list(mesh.edges),
                offset=min(0.028, min(obj.dimensions) * 0.18),
                segments=2,
                affect='EDGES',
            )
            mesh.to_mesh(obj.data)
            mesh.free()


def power_cavern(rng=None):
    rng = random.Random(882) if rng is None else rng
    large_rocks = (
        'Cavern approach rock',
        'Cavern shoulder',
        'Cavern outer rock',
        'Cavern corner',
    )
    small_rocks = (
        'Cavern apron',
        'Cavern brow tooth',
        'Cavern rubble',
        'Cavern cluster base',
    )
    cavern_slabs = (
        'Cavern wall',
        'Cavern back',
        'Cavern brow west',
        'Cavern brow east',
        'Cavern ceiling',
    )
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith(large_rocks):
            fracture(obj, rng, cuts=2, inset=0.92)
        elif obj.name.startswith(small_rocks):
            fracture(obj, rng, cuts=1, inset=0.92)
        elif obj.name.startswith(cavern_slabs) and not obj.name.startswith('Cavern ceiling tooth'):
            fracture(obj, rng, cuts=2, inset=0.94, triangulate=True)


def waystones():
    alloy = bpy.data.materials.get('Beacon nickel') or material(
        'Beacon nickel', (0.25, 0.24, 0.23), metal=0.57, roughness=0.32
    )
    copper = bpy.data.materials.get('Beacon brass') or material(
        'Beacon brass', (0.47, 0.23, 0.09), metal=0.45, roughness=0.35
    )
    phosphor = bpy.data.materials['Trail phosphor']
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith('Waystone lamp'):
            refine(obj, (0.22, 0.22, 0.30))
            profile(
                'Trail ferrule',
                obj.location,
                [
                    (-0.45, 0.288, 0),
                    (-0.39, 0.31, 0),
                    (-0.35, 0.31, 1),
                    (-0.31, 0.29, 0),
                    (-0.19, 0.285, 0),
                    (-0.17, 0.295, 2),
                    (-0.08, 0.30, 0),
                    (-0.025, 0.265, 1),
                    (0.02, 0.218, 0),
                ],
                [alloy, phosphor, copper],
            )


def outpost():
    rng = random.Random(882)
    alloy = material('Beacon nickel', (0.25, 0.24, 0.23), metal=0.57, roughness=0.32)
    copper = material('Beacon brass', (0.47, 0.23, 0.09), metal=0.45, roughness=0.35)
    rime = material('Mineral frost', (1, 1, 1), metal=0.12, roughness=0.78)
    tree = rime.node_tree
    attr = tree.nodes.new('ShaderNodeVertexColor')
    attr.layer_name = 'Rime'
    tree.links.new(attr.outputs['Color'], tree.nodes['Principled BSDF'].inputs['Base Color'])
    dark = bpy.data.materials['Basalt']
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith('Ice escarpment'):
            obj.data.materials[0] = rime
            escarpment(obj, rng)
    power_cavern(rng)
    waystones()
    bevel_trim(('Starting tent solid supply crate', 'Starting tent hatch frame'))
    spindle = bpy.data.objects['Beacon spindle']
    for i in range(4):
        r = 0.67 - 0.059 * i
        profile(
            'Beacon induction sleeve',
            spindle.location + Vector((0, 0, -2.1 + i * 1.3)),
            [
                (-0.24, r, 0),
                (-0.18, r + 0.10, 1),
                (-0.10, r + 0.10, 0),
                (-0.06, r + 0.04, 1),
                (0.10, r + 0.04, 2),
                (0.14, r + 0.08, 1),
                (0.20, r + 0.08, 0),
                (0.26, r, 0),
            ],
            [alloy, copper, dark],
            24,
        )
    worm_nest()


def worm_nest():
    rng = random.Random(891)
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith('Worm nest solid central rock'):
            fracture(obj, rng, cuts=1, inset=0.92)


def listening_flats():
    rng = random.Random(914)
    for obj in list(bpy.context.scene.objects):
        if obj.name.startswith(('Flats solid Ice fin', 'Flats solid Basalt spur')):
            fracture(obj, rng, cuts=2, inset=0.92)
