"""Carapace shield geometry and left-arm blocking poses for the player rig."""

import math

import bpy
from mathutils import Matrix, Vector

from asset_helpers import box, material

NAME = 'carapace_shield'
HOLSTER = 'shield_holster'

# Wrist position in character space, then cant around the wrist-to-elbow axis.
LOW = (.405, -.285, .765, -12)
RAISED = (.105, -.515, 1.035, -7)
ACTIONS = (
    ('ShieldRaise', [(0, LOW), (3, (.265, -.425, .965, -17)), (6, RAISED)]),
    ('ShieldLower', [(0, RAISED), (2, (.255, -.475, .94, 0)), (5, LOW)]),
    ('ShieldBlockIdle', [(0, RAISED), (12, (.115, -.513, 1.047, -8)),
                         (24, RAISED)]),
    ('ShieldBlockedHit', [(0, RAISED), (1, (.137, -.439, 1.070, 9)),
                          (2, (.160, -.402, 1.081, 15)),
                          (4, (.118, -.531, 1.032, -10)), (6, RAISED)]),
)


def add_holster(rig, wrist_name):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    holster = bones.get(HOLSTER) or bones.new(HOLSTER)
    holster.parent = bones['spine']
    holster.use_deform = False
    holster.length = .12
    # Turn the face out and tuck the tall end under one shoulder.
    turn = Matrix.Rotation(math.pi, 4, 'Z') @ Matrix.Rotation(math.radians(-13), 4, 'Y')
    frame = turn @ bones[wrist_name].matrix
    frame.translation = (.07, .435, 1.04)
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
        (-.25, .265, -.135), (-.16, .347, -.159), (-.025, .363, -.164),
        (.115, .400, -.170), (.273, .364, -.176), (.383, .292, -.150),
        (.435, .135, -.132), (.411, -.030, -.132), (.358, -.186, -.141),
        (.270, -.315, -.145), (.112, -.441, -.150), (.019, -.404, -.154),
        (-.111, -.329, -.140), (-.237, -.233, -.128), (-.268, -.096, -.129),
        (-.239, .032, -.125), (-.281, .102, -.120),
    ]
    count = len(outline)
    center_x, center_z = .048, .126
    vertices = []
    # Broad laminae radiate from the high spot. Uneven offsets pick out three
    # ribs while the flatter sides still read as a single plate.
    ribs = {1: .007, 4: .021, 9: .016, 14: .019}
    for radius, dome in [(.25, .107), (.61, .071), (.90, .034), (1, 0)]:
        for index, (x, z, y) in enumerate(outline):
            rib = ribs.get(index, 0) if radius == .61 else 0
            depth = -.158 + (y + .158) * radius - dome - rib
            vertices.append((center_x + (x - center_x) * radius, depth,
                             center_z + (z - center_z) * radius))
    vertices.extend((x, y + (.042 if 1 <= index <= 6 else .031), z)
                    for index, (x, z, y) in enumerate(outline))
    cap = len(vertices)
    vertices.extend([(center_x, -.271, center_z), (center_x, -.220, center_z)])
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
        faces.extend([(outer + index, outer + following, back + following, back + index),
                      (back + index, back + following, cap + 1)])
        colors.extend([2, 3])
    plate = mesh_object('Hushcap crown offcut', vertices, faces, mats)
    for face, mat_index in zip(plate.data.polygons, colors):
        face.material_index = mat_index


def forearm_strap(mat):
    # A broad fabric loop crosses the forearm from the two through-fastened ends.
    section = [(-.173, -.142), (-.137, -.125), (-.103, -.069), (-.099, .061),
               (-.061, .105), (.028, .117), (.089, .073), (.113, -.055), (.157, -.123)]
    vertices = [(x + .12 * z, y + thickness, z)
                for z, y in section for thickness in (0, .014) for x in (.176, .258)]
    faces = [(0, 2, 3, 1)]
    for index in range(0, len(vertices) - 4, 4):
        a, b, c, d = range(index, index + 4)
        faces.extend([(a, b, b + 4, a + 4), (d, c, c + 4, d + 4),
                      (c, a, a + 4, c + 4), (b, d, d + 4, b + 4)])
    end = len(vertices) - 4
    faces.append((end, end + 1, end + 3, end + 2))
    mesh_object('Woven forearm loop', vertices, faces, [mat])


def model():
    rind = material('Hushcap charcoal rind', (.087, .125, .144))
    lamina = material('Hushcap blue slate laminae', (.14, .215, .243))
    cut = material('Exposed shell layers', (.30, .395, .403))
    lining = material('Dried inner chitin', (.081, .136, .145))
    fabric = material('Basalt weave bindings', (.054, .060, .078))
    metal = material('Salvaged dark fasteners', (.14, .18, .21), metal=.35)
    shell([rind, lamina, cut, lining])
    forearm_strap(fabric)
    for height in (-.142, .145):
        box('Grip riser', (0, -.104, height), (.066, .217, .054), metal)
    box('Wrapped hand grip', (0, -.009, 0), (.062, .059, .296), fabric)
    for height in (-.151, .142):
        box('Burred strap anchor', (.216 + .12 * height, -.139, height),
            (.107, .045, .058), metal)
