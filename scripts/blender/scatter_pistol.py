"""Procedural art for the scatter pistol and its crystal shard."""
import math

import bpy
from mathutils import Matrix, Vector

from asset_helpers import cone, material
from musket import chamfered_plate


NAME = 'scatter_pistol'
SHARD = 'scatter_shard'
MUZZLE = (0, -.438, .145)
HOLSTERS = {-1: 'pistol_holster_right', 1: 'pistol_holster_left'}


def crystal_materials():
    return (
        material('Deep fracture', (.026, .27, .37), emission=.75),
        material('Lit cleavage', (.086, .76, .87), emission=2.2),
        material('Frosted crystal flank', (.048, .45, .59), emission=1.1),
    )


def sliver(name, center, size, materials):
    """An uneven hexagonal cleavage with a chipped heel and an offset tip along -Y."""
    ring = [(0, .6), (.48, .26), (.4, -.33), (-.12, -.55), (-.42, -.26), (-.5, .22)]
    vertices = [(0, .48, -.15)]
    vertices += [(x * .65, .26, z * .68) for x, z in ring]
    vertices += [(x, -.10, z) for x, z in ring]
    vertices += [(0, -.52, .16)]
    vertices = [tuple(unit * meters for unit, meters in zip(point, size))
                for point in vertices]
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
    for face, index in zip(mesh.polygons, (0, 1, 1, 0, 2, 2, 0, 0, 2,
                                          0, 0, 0, 0, 2, 2, 0, 1, 1)):
        face.material_index = index
    return crystal


def model():
    # The narrow wrist wrap indexes in either hand or directly in the rack jaws.
    wrap = material('Basalt grip wrap', (.028, .041, .054))
    frame = material('Graphite chassis', (.078, .112, .147), metal=.28)
    plate = material('Glacier-blue enamel', (.19, .30, .37), metal=.14)
    edge = material('Frosted rim alloy', (.31, .41, .47), metal=.38)
    amber = material('Charge index ochre', (.46, .22, .065))
    crystals = crystal_materials()

    heel = chamfered_plate('Pistol grip', (0, 0, 0), (.072, .133, .167), wrap, .014)
    heel.rotation_euler.x = -.23
    chamfered_plate('Heel cap', (0, .025, -.082), (.075, .123, .036), frame, .011)
    chamfered_plate('Frame throat', (0, -.027, .076), (.075, .172, .077), frame, .012)
    chamfered_plate('Receiver', (0, -.136, .142), (.156, .371, .119), frame, .025)
    chamfered_plate('Cutback heel plate', (0, .034, .144), (.13, .073, .113), edge, .020)

    # The two jaws leave a channel of luminous shards visible from above and either side.
    for side in (-1, 1):
        cheek = chamfered_plate('Enamel jaw', (side * .077, -.229, .159),
                                (.044, .277, .111), plate, .019)
        cheek.rotation_euler.z = side * -.047
        chamfered_plate('Crystal channel rail', (side * .061, -.18, .204),
                         (.030, .234, .033), edge, .010)
        chamfered_plate('Charge latch', (side * .079, -.022, .166),
                         (.019, .059, .051), amber, .008)
    for index, (y, z, size) in enumerate([
        (-.086, .205, (.088, .078, .061)),
        (-.172, .212, (.102, .094, .073)),
        (-.267, .211, (.090, .096, .061)),
    ], 1):
        sliver(f'Chamber sliver {index}', (0, y, z), size, crystals)

    collar = cone('Flared octagonal collar', (0, -.38, MUZZLE[2]), .068, .113, plate, top=.092)
    collar.rotation_euler.x = math.pi / 2
    rim = cone('Muzzle rim', (0, -.432, MUZZLE[2]), .091, .012, edge, top=.091)
    rim.rotation_euler.x = math.pi / 2
    face = cone('Dark bore face', (0, -.437, MUZZLE[2]), .065, .004, wrap, top=.065)
    face.rotation_euler.x = math.pi / 2

    muzzle = bpy.data.objects.new('PistolMuzzle', None)
    bpy.context.collection.objects.link(muzzle)
    muzzle.location = MUZZLE


def shard():
    sliver('Crystal shard', (0, 0, 0), (.054, .178, .056), crystal_materials())


def add_holsters(rig):
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode='EDIT')
    bones = rig.data.edit_bones
    for side, name in HOLSTERS.items():
        holster = bones.get(name) or bones.new(name)
        holster.parent = bones['spine']
        holster.head = (side * .215, .33, .98)
        holster.tail = holster.head + Vector((0, 0, .12))
        holster.roll = 0
        holster.use_deform = False
        direction = Vector((side * .08, .16, -.98)).normalized()
        down = Vector((0, -1, 0)).rotation_difference(direction).to_matrix().to_4x4()
        # Tuck the receiver and crystals behind the rear cloak, clear of the arm swing.
        inward = Matrix.Rotation(math.radians(-side * 145), 4, 'Y')
        frame = down @ inward @ holster.matrix
        frame.translation = holster.head
        holster.matrix = frame
    bpy.ops.object.mode_set(mode='OBJECT')


# Grip target in character meters (width, depth, height), then pitch, yaw and roll in degrees.
READY = (.48, -.30, .86, 24, 9, 8)
AIM = (.19, -.56, 1.24, 0, 0, 0)
RELOAD_LIFT = (.49, -.31, 1.01, -38, 18, 22)
RELOAD_HIP = (.53, .025, .87, -57, 19, 27)
SUPPORT_OFFSET = (.065, -.145, -.025)
SUPPORT_SHOULDER_OFFSET = (.11, -.18, -.02)
RELOAD_SUPPORT = [
    (0, (.15, -.48, 1.15, 6, -12, -6)),
    (7, (.24, -.38, 1.03, 12, -10, -4)),
    (15, (.30, -.34, .95, 16, -8, -4)),
    (20, (.32, -.32, .93, 18, -8, -4)),
    (24, (.24, -.40, 1.03, 12, -10, -4)),
    (29, (.17, -.46, 1.12, 8, -12, -5)),
    (36, (.15, -.48, 1.15, 6, -12, -6)),
]


def wrist_pose(side, pose):
    width, depth, height, pitch, yaw, roll = pose
    rotation = (Matrix.Rotation(math.radians(side * yaw), 3, 'Z')
                @ Matrix.Rotation(math.radians(pitch), 3, 'X')
                @ Matrix.Rotation(math.radians(side * roll), 3, 'Y'))
    return Vector((side * width, depth, height)), rotation


def support_pose(side, firing_target, firing_rotation):
    sx, sy, sz = SUPPORT_OFFSET
    target = firing_target + firing_rotation @ Vector((-side * sx, sy, sz))
    rotation = firing_rotation @ Matrix.Rotation(math.radians(-side * 12), 3, 'Z')
    shoulder_offset = Vector((
        side * SUPPORT_SHOULDER_OFFSET[0],
        SUPPORT_SHOULDER_OFFSET[1],
        SUPPORT_SHOULDER_OFFSET[2],
    ))
    return target, rotation, shoulder_offset


# Aim and Fire brace the support wrist directly against the pistol; Reload keeps a
# deliberate mirrored support-arm motion across the full 36-frame clip.
# Runtime masks isolate the support arm for two-handed aiming while leaving hip
# fire, unaimed reloads, and dual wields one-handed.
ACTIONS = (
    ('Aim', [(0, AIM), (12, (.19, -.56, 1.25, 0, 0, 0)), (24, AIM)], 'brace'),
    ('Fire', [(0, AIM), (1, AIM),
              (3, (.21, -.46, 1.28, -19, 4, 6)),
              (6, (.20, -.50, 1.26, -7, 2, 3)),
              (9, (.19, -.57, 1.23, 2, 0, 0)), (12, AIM)], 'brace'),
    ('Reload', [(0, READY), (7, RELOAD_LIFT), (15, RELOAD_HIP),
                (20, (.52, .10, .83, -51, 16, 19)),
                (24, (.54, -.035, .90, -48, 14, -8)),
                (29, (.49, -.27, .94, -8, 10, 3)), (36, READY)], RELOAD_SUPPORT),
)
IDLE = [(0, READY), (24, (.48, -.30, .875, 22, 9, 8)), (48, READY)]
