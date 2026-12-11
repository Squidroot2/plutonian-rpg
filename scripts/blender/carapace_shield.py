"""Carapace shield geometry and left-arm blocking poses for the player rig."""

import math

import bpy
from asset_helpers import box, material
from mathutils import Matrix

NAME = 'carapace_shield'
HOLSTER = 'shield_holster'

# Wrist position in character space, then cant around the wrist-to-elbow axis.
LOW = (0.405, -0.285, 0.765, -12)
RAISED = (0.105, -0.515, 1.035, -7)
ACTIONS = (
    ('ShieldRaise', [(0, LOW), (3, (0.265, -0.425, 0.965, -17)), (6, RAISED)]),
    ('ShieldLower', [(0, RAISED), (2, (0.255, -0.475, 0.94, 0)), (5, LOW)]),
    ('ShieldBlockIdle', [(0, RAISED), (12, (0.115, -0.513, 1.047, -8)), (24, RAISED)]),
    (
        'ShieldBlockedHit',
        [
            (0, RAISED),
            (1, (0.137, -0.439, 1.070, 9)),
            (2, (0.160, -0.402, 1.081, 15)),
            (4, (0.118, -0.531, 1.032, -10)),
            (6, RAISED),
        ],
    ),
)


def add_holster(rig, wrist_name):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    holster = bones.get(HOLSTER) or bones.new(HOLSTER)
    holster.parent = bones['spine']
    holster.use_deform = False
    holster.length = 0.12
    # Turn the face out and tuck the tall end under one shoulder.
    turn = Matrix.Rotation(math.pi, 4, 'Z') @ Matrix.Rotation(math.radians(-13), 4, 'Y')
    frame = turn @ bones[wrist_name].matrix
    frame.translation = (0.07, 0.435, 1.04)
    holster.matrix = frame
    bpy.ops.object.mode_set(mode='OBJECT')


def mesh_object(name, vertices, faces, materials):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    for mat in materials:
        mesh.materials.append(mat)
    return obj


def shell(mats):
    # Trace the torn crown clockwise from the fractured edge. The extra depth at
    # the top is the surviving curled lip; cut edges expose the pale inner layers.
    outline = [
        (-0.25, 0.265, -0.135),
        (-0.16, 0.347, -0.159),
        (-0.025, 0.363, -0.164),
        (0.115, 0.400, -0.170),
        (0.273, 0.364, -0.176),
        (0.383, 0.292, -0.150),
        (0.435, 0.135, -0.132),
        (0.411, -0.030, -0.132),
        (0.358, -0.186, -0.141),
        (0.270, -0.315, -0.145),
        (0.112, -0.441, -0.150),
        (0.019, -0.404, -0.154),
        (-0.111, -0.329, -0.140),
        (-0.237, -0.233, -0.128),
        (-0.268, -0.096, -0.129),
        (-0.239, 0.032, -0.125),
        (-0.281, 0.102, -0.120),
    ]
    count = len(outline)
    center_x, center_z = 0.048, 0.126
    vertices = []
    # Broad laminae radiate from the high spot. Uneven offsets pick out three
    # ribs while the flatter sides still read as a single plate.
    ribs = {1: 0.007, 4: 0.021, 9: 0.016, 14: 0.019}
    for radius, dome in [(0.25, 0.107), (0.61, 0.071), (0.90, 0.034), (1, 0)]:
        for index, (x, z, y) in enumerate(outline):
            rib = ribs.get(index, 0) if radius == 0.61 else 0
            depth = -0.158 + (y + 0.158) * radius - dome - rib
            vertices.append(
                (center_x + (x - center_x) * radius, depth, center_z + (z - center_z) * radius)
            )
    vertices.extend(
        (x, y + (0.042 if 1 <= index <= 6 else 0.031), z) for index, (x, z, y) in enumerate(outline)
    )
    cap = len(vertices)
    vertices.extend([(center_x, -0.271, center_z), (center_x, -0.220, center_z)])
    faces, colors = [], []
    for index in range(count):
        following = (index + 1) % count
        faces.append((index, cap, following))
        colors.append(0)
        for ring in range(3):
            inner, outer = ring * count, (ring + 1) * count
            faces.append((outer + index, inner + index, inner + following, outer + following))
            if ring == 2:
                colors.append(2 if index in (0, 1, 4, 5, 15) else 1)
            else:
                bands = (2, 3, 9, 12, 13) if ring == 0 else (1, 2, 3, 4, 10, 11, 13, 14)
                colors.append(1 if index in bands else 0)
        outer, back = 3 * count, 4 * count
        faces.extend(
            [
                (outer + index, outer + following, back + following, back + index),
                (back + index, back + following, cap + 1),
            ]
        )
        colors.extend([2, 3])
    plate = mesh_object('Hushcap crown offcut', vertices, faces, mats)
    for face, mat_index in zip(plate.data.polygons, colors):
        face.material_index = mat_index


def forearm_strap(mat):
    # A broad fabric loop crosses the forearm from the two through-fastened ends.
    section = [
        (-0.173, -0.142),
        (-0.137, -0.125),
        (-0.103, -0.069),
        (-0.099, 0.061),
        (-0.061, 0.105),
        (0.028, 0.117),
        (0.089, 0.073),
        (0.113, -0.055),
        (0.157, -0.123),
    ]
    vertices = [
        (x + 0.12 * z, y + thickness, z)
        for z, y in section
        for thickness in (0, 0.014)
        for x in (0.176, 0.258)
    ]
    faces = [(0, 2, 3, 1)]
    for index in range(0, len(vertices) - 4, 4):
        a, b, c, d = range(index, index + 4)
        faces.extend(
            [(a, b, b + 4, a + 4), (d, c, c + 4, d + 4), (c, a, a + 4, c + 4), (b, d, d + 4, b + 4)]
        )
    end = len(vertices) - 4
    faces.append((end, end + 1, end + 3, end + 2))
    mesh_object('Woven forearm loop', vertices, faces, [mat])


def model():
    rind = material('Hushcap charcoal rind', (0.087, 0.125, 0.144))
    lamina = material('Hushcap blue slate laminae', (0.14, 0.215, 0.243))
    cut = material('Exposed shell layers', (0.30, 0.395, 0.403))
    lining = material('Dried inner chitin', (0.081, 0.136, 0.145))
    fabric = material('Basalt weave bindings', (0.054, 0.060, 0.078))
    metal = material('Salvaged dark fasteners', (0.14, 0.18, 0.21), metal=0.35)
    shell([rind, lamina, cut, lining])
    forearm_strap(fabric)
    for height in (-0.142, 0.145):
        box('Grip riser', (0, -0.104, height), (0.066, 0.217, 0.054), metal)
    box('Wrapped hand grip', (0, -0.009, 0), (0.062, 0.059, 0.296), fabric)
    for height in (-0.151, 0.142):
        box(
            'Burred strap anchor',
            (0.216 + 0.12 * height, -0.139, height),
            (0.107, 0.045, 0.058),
            metal,
        )
