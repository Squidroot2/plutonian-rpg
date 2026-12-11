"""Procedural art for the scatter pistol and its crystal shard."""

import math

import bpy
from asset_helpers import cone, material
from mathutils import Matrix, Vector
from musket import chamfered_plate

NAME = 'scatter_pistol'
SHARD = 'scatter_shard'
MUZZLE = (0, -0.438, 0.145)
HOLSTERS = {-1: 'pistol_holster_right', 1: 'pistol_holster_left'}


def crystal_materials():
    return (
        material('Deep fracture', (0.026, 0.27, 0.37), emission=0.75),
        material('Lit cleavage', (0.086, 0.76, 0.87), emission=2.2),
        material('Frosted crystal flank', (0.048, 0.45, 0.59), emission=1.1),
    )


def sliver(name, center, size, materials):
    """An uneven hexagonal cleavage with a chipped heel and an offset tip along -Y."""
    ring = [(0, 0.6), (0.48, 0.26), (0.4, -0.33), (-0.12, -0.55), (-0.42, -0.26), (-0.5, 0.22)]
    vertices = [(0, 0.48, -0.15)]
    vertices += [(x * 0.65, 0.26, z * 0.68) for x, z in ring]
    vertices += [(x, -0.10, z) for x, z in ring]
    vertices += [(0, -0.52, 0.16)]
    vertices = [tuple(unit * meters for unit, meters in zip(point, size)) for point in vertices]
    faces = []
    for i in range(len(ring)):
        a, b = 1 + i, 1 + (i + 1) % len(ring)
        faces.extend([(0, a, b), (b, a, a + 6, b + 6), (b + 6, a + 6, 13)])
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    crystal = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(crystal)
    crystal.location = center
    for mat in materials:
        mesh.materials.append(mat)
    for face, index in zip(mesh.polygons, (0, 1, 1, 0, 2, 2, 0, 0, 2, 0, 0, 0, 0, 2, 2, 0, 1, 1)):
        face.material_index = index
    return crystal


def model():
    # The narrow wrist wrap indexes in either hand or directly in the rack jaws.
    wrap = material('Basalt grip wrap', (0.028, 0.041, 0.054))
    frame = material('Graphite chassis', (0.078, 0.112, 0.147), metal=0.28)
    plate = material('Glacier-blue enamel', (0.19, 0.30, 0.37), metal=0.14)
    edge = material('Frosted rim alloy', (0.31, 0.41, 0.47), metal=0.38)
    amber = material('Charge index ochre', (0.46, 0.22, 0.065))
    crystals = crystal_materials()

    heel = chamfered_plate('Pistol grip', (0, 0, 0), (0.072, 0.133, 0.167), wrap, 0.014)
    heel.rotation_euler.x = -0.23
    chamfered_plate('Heel cap', (0, 0.025, -0.082), (0.075, 0.123, 0.036), frame, 0.011)
    chamfered_plate('Frame throat', (0, -0.027, 0.076), (0.075, 0.172, 0.077), frame, 0.012)
    chamfered_plate('Receiver', (0, -0.136, 0.142), (0.156, 0.371, 0.119), frame, 0.025)
    chamfered_plate('Cutback heel plate', (0, 0.034, 0.144), (0.13, 0.073, 0.113), edge, 0.020)

    # The two jaws leave a channel of luminous shards visible from above and either side.
    for side in (-1, 1):
        cheek = chamfered_plate(
            'Enamel jaw', (side * 0.077, -0.229, 0.159), (0.044, 0.277, 0.111), plate, 0.019
        )
        cheek.rotation_euler.z = side * -0.047
        chamfered_plate(
            'Crystal channel rail', (side * 0.061, -0.18, 0.204), (0.030, 0.234, 0.033), edge, 0.010
        )
        chamfered_plate(
            'Charge latch', (side * 0.079, -0.022, 0.166), (0.019, 0.059, 0.051), amber, 0.008
        )
    for index, (y, z, size) in enumerate(
        [
            (-0.086, 0.205, (0.088, 0.078, 0.061)),
            (-0.172, 0.212, (0.102, 0.094, 0.073)),
            (-0.267, 0.211, (0.090, 0.096, 0.061)),
        ],
        1,
    ):
        sliver(f'Chamber sliver {index}', (0, y, z), size, crystals)

    collar = cone('Flared octagonal collar', (0, -0.38, MUZZLE[2]), 0.068, 0.113, plate, top=0.092)
    collar.rotation_euler.x = math.pi / 2
    rim = cone('Muzzle rim', (0, -0.432, MUZZLE[2]), 0.091, 0.012, edge, top=0.091)
    rim.rotation_euler.x = math.pi / 2
    face = cone('Dark bore face', (0, -0.437, MUZZLE[2]), 0.065, 0.004, wrap, top=0.065)
    face.rotation_euler.x = math.pi / 2

    muzzle = bpy.data.objects.new('PistolMuzzle', None)
    bpy.context.collection.objects.link(muzzle)
    muzzle.location = MUZZLE


def shard():
    sliver('Crystal shard', (0, 0, 0), (0.054, 0.178, 0.056), crystal_materials())


def add_holsters(rig):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    for side, name in HOLSTERS.items():
        holster = bones.get(name) or bones.new(name)
        holster.parent = bones['spine']
        holster.head = (side * 0.215, 0.33, 0.98)
        holster.tail = holster.head + Vector((0, 0, 0.12))
        holster.roll = 0
        holster.use_deform = False
        direction = Vector((side * 0.08, 0.16, -0.98)).normalized()
        down = Vector((0, -1, 0)).rotation_difference(direction).to_matrix().to_4x4()
        # Tuck the receiver and crystals behind the rear cloak, clear of the arm swing.
        inward = Matrix.Rotation(math.radians(-side * 145), 4, 'Y')
        frame = down @ inward @ holster.matrix
        frame.translation = holster.head
        holster.matrix = frame
    bpy.ops.object.mode_set(mode='OBJECT')


# Grip target in character meters (width, depth, height), then pitch, yaw and roll in degrees.
READY = (0.48, -0.30, 0.86, 24, 9, 8)
AIM = (0.19, -0.56, 1.24, 0, 0, 0)
RELOAD_LIFT = (0.49, -0.31, 1.01, -38, 18, 22)
RELOAD_HIP = (0.53, 0.025, 0.87, -57, 19, 27)
SUPPORT_OFFSET = (0.065, -0.145, -0.025)
SUPPORT_SHOULDER_OFFSET = (0.11, -0.18, -0.02)
RELOAD_SUPPORT = [
    (0, (0.15, -0.48, 1.15, 6, -12, -6)),
    (7, (0.24, -0.38, 1.03, 12, -10, -4)),
    (15, (0.30, -0.34, 0.95, 16, -8, -4)),
    (20, (0.32, -0.32, 0.93, 18, -8, -4)),
    (24, (0.24, -0.40, 1.03, 12, -10, -4)),
    (29, (0.17, -0.46, 1.12, 8, -12, -5)),
    (36, (0.15, -0.48, 1.15, 6, -12, -6)),
]


def wrist_pose(side, pose):
    width, depth, height, pitch, yaw, roll = pose
    rotation = (
        Matrix.Rotation(math.radians(side * yaw), 3, 'Z')
        @ Matrix.Rotation(math.radians(pitch), 3, 'X')
        @ Matrix.Rotation(math.radians(side * roll), 3, 'Y')
    )
    return Vector((side * width, depth, height)), rotation


def support_pose(side, firing_target, firing_rotation):
    sx, sy, sz = SUPPORT_OFFSET
    target = firing_target + firing_rotation @ Vector((-side * sx, sy, sz))
    rotation = firing_rotation @ Matrix.Rotation(math.radians(-side * 12), 3, 'Z')
    shoulder_offset = Vector(
        (
            side * SUPPORT_SHOULDER_OFFSET[0],
            SUPPORT_SHOULDER_OFFSET[1],
            SUPPORT_SHOULDER_OFFSET[2],
        )
    )
    return target, rotation, shoulder_offset


# Aim and Fire brace the support wrist directly against the pistol; Reload keeps a
# deliberate mirrored support-arm motion across the full 36-frame clip.
# Runtime masks isolate the support arm for two-handed aiming while leaving hip
# fire, unaimed reloads, and dual wields one-handed.
ACTIONS = (
    ('Aim', [(0, AIM), (12, (0.19, -0.56, 1.25, 0, 0, 0)), (24, AIM)], 'brace'),
    (
        'Fire',
        [
            (0, AIM),
            (1, AIM),
            (3, (0.21, -0.46, 1.28, -19, 4, 6)),
            (6, (0.20, -0.50, 1.26, -7, 2, 3)),
            (9, (0.19, -0.57, 1.23, 2, 0, 0)),
            (12, AIM),
        ],
        'brace',
    ),
    (
        'Reload',
        [
            (0, READY),
            (7, RELOAD_LIFT),
            (15, RELOAD_HIP),
            (20, (0.52, 0.10, 0.83, -51, 16, 19)),
            (24, (0.54, -0.035, 0.90, -48, 14, -8)),
            (29, (0.49, -0.27, 0.94, -8, 10, 3)),
            (36, READY),
        ],
        RELOAD_SUPPORT,
    ),
)
IDLE = [(0, READY), (24, (0.48, -0.30, 0.875, 22, 9, 8)), (48, READY)]
