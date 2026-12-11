"""Procedural art for the Barracks musket and its shot."""

import math

import bpy
from asset_helpers import box, cone, ico, material
from mathutils import Vector

NAME = 'methane_musket'
SLUG = 'methane_slug'
FLASH = 'methane_muzzle_flash'
GRIP_BONE = 'musket_grip'
GRIP_REST = (-0.34, -0.38, 1.19)
SUPPORT = (0.012, -0.30, 0.095)
BREECH = (0.032, -0.097, 0.257)
MUZZLE = (0, -1.06, 0.165)


def chamfered_plate(name, center, size, mat, bevel=0.022):
    plate = box(name, center, size, mat)
    edges = plate.modifiers.new('Faceted edges', 'BEVEL')
    edges.width = bevel
    edges.segments = 1
    bpy.ops.object.modifier_apply(modifier=edges.name)
    return plate


def stock_strut(name, start, end, width, depth, mat):
    span = Vector(end) - Vector(start)
    center = Vector(start) + span / 2
    beam = chamfered_plate(name, center, (width, span.length, depth), mat, 0.012)
    beam.rotation_euler = span.to_track_quat('Y', 'Z').to_euler()


def model():
    ceramic = material('Nivalis cold enamel', (0.20, 0.29, 0.33), metal=0.22)
    frame = material('Blue graphite frame', (0.065, 0.105, 0.13), metal=0.30)
    edge = material('Frosted rail alloy', (0.31, 0.39, 0.41), metal=0.45)
    wrap = material('Basalt grip wrap', (0.037, 0.051, 0.059))
    amber = material('Guard amber indicator', (0.75, 0.28, 0.045), emission=1.1)
    ochre = material('Barracks ochre enamel', (0.35, 0.17, 0.041))

    # Both hand centers and the shot line are defined in grip space.
    chamfered_plate('Trigger grip', (0, 0, 0), (0.074, 0.14, 0.15), wrap, 0.015)
    chamfered_plate('Receiver', (0, -0.073, 0.153), (0.174, 0.32, 0.175), frame)
    chamfered_plate('Breech lid', (0, -0.097, 0.237), (0.143, 0.172, 0.048), ceramic, 0.014)

    chamfered_plate('Stock spine', (0, 0.211, 0.141), (0.101, 0.315, 0.085), ceramic)
    stock_strut('Stock brace', (0, 0.042, 0.041), (0, 0.339, -0.055), 0.076, 0.048, frame)
    chamfered_plate('Butt pad', (0, 0.349, 0.042), (0.125, 0.066, 0.254), wrap)
    chamfered_plate('Ribbed cheek rest', (0, 0.238, 0.185), (0.102, 0.205, 0.034), wrap, 0.010)

    chamfered_plate('Forward hand wrap', SUPPORT, (0.102, 0.157, 0.084), wrap, 0.013)
    chamfered_plate('Fore-end shroud', (0, -0.359, 0.175), (0.13, 0.33, 0.11), ceramic)
    chamfered_plate('Top rail', (0, -0.371, 0.231), (0.063, 0.295, 0.029), edge, 0.009)
    barrel = cone('Long barrel', (0, -0.735, MUZZLE[2]), 0.041, 0.57, frame, top=0.035)
    barrel.rotation_euler.x = math.pi / 2
    for y in (-0.514, -0.896):
        band = cone('Barrel band', (0, y, MUZZLE[2]), 0.058, 0.08, edge, top=0.056)
        band.rotation_euler.x = math.pi / 2
    # A dark recessed face gives the silhouette a readable muzzle at gameplay distance.
    shroud = cone('Muzzle collar', (0, -1.001, MUZZLE[2]), 0.054, 0.10, ceramic, top=0.068)
    shroud.rotation_euler.x = math.pi / 2
    face = cone('Muzzle recess', (0, -1.052, MUZZLE[2]), 0.043, 0.006, wrap, top=0.043)
    face.rotation_euler.x = math.pi / 2
    chamfered_plate('Front sight', (0, -0.966, 0.219), (0.036, 0.037, 0.057), edge, 0.008)
    chamfered_plate('Rear sight', (0, 0.024, 0.253), (0.091, 0.040, 0.044), frame, 0.008)

    for side in (-1, 1):
        chamfered_plate(
            'Service panel', (side * 0.084, -0.086, 0.156), (0.023, 0.210, 0.100), ceramic, 0.011
        )
        box('Status slit', (side * 0.098, -0.080, 0.174), (0.006, 0.116, 0.024), amber)
        box('Guard stripe', (side * 0.068, -0.413, 0.177), (0.013, 0.080, 0.045), ochre)
        for y in (-0.173, 0.007):
            box('Panel latch', (side * 0.097, y, 0.137), (0.009, 0.023, 0.026), frame)

    muzzle = bpy.data.objects.new('MusketMuzzle', None)
    bpy.context.collection.objects.link(muzzle)
    muzzle.location = MUZZLE


def slug():
    metal = material('Glacier alloy slug', (0.36, 0.48, 0.51), metal=0.42)
    trace = material('Cooling slug wake', (0.13, 0.56, 0.60), emission=1.4)
    core = cone('Slug', (0, 0, 0), 0.036, 0.13, metal, top=0.018)
    core.rotation_euler.x = math.pi / 2
    wake = cone('Tapered wake', (0, 0.207, 0), 0.003, 0.31, trace, top=0.025)
    wake.rotation_euler.x = math.pi / 2


def effect_group(action, name):
    group = bpy.data.objects.new(name, None)
    bpy.context.collection.objects.link(group)
    group.animation_data_create()
    group.animation_data.action = action
    group.animation_data.action_slot = action.slots.new(id_type='OBJECT', name=name)
    return group


def key_effect(group, poses):
    for frame, forward, rise, scale in poses:
        group.location = (0, -forward, rise)
        group.scale = (scale,) * 3
        for channel in ('location', 'scale'):
            group.keyframe_insert(channel, frame=frame)


def muzzle_flash():
    blue = material('Methane blue-teal flame', (0.028, 0.43, 0.66), emission=4.8)
    white = material('Ignition core', (0.54, 0.94, 0.95), emission=6)
    smoke = material('Cold exhaust', (0.18, 0.235, 0.26))
    smoke.surface_render_method = 'BLENDED'
    smoke.node_tree.nodes.get('Principled BSDF').inputs['Alpha'].default_value = 0.36
    action = bpy.data.actions.new('MethaneMuzzleFlash')
    ignition = effect_group(action, 'Ignition')
    puff = effect_group(action, 'Smoke')

    jet = cone('Teal flame', (0, -0.186, 0), 0.104, 0.37, blue, top=0.007)
    jet.rotation_euler.x = math.pi / 2
    jet.parent = ignition
    ico('Hot core', (0, -0.070, 0), (0.064, 0.123, 0.064), white).parent = ignition
    for x, y, z in [(-0.079, -0.096, 0.053), (0.059, -0.125, -0.047), (0.036, -0.068, 0.083)]:
        spark = ico('Flame facet', (x, y, z), (0.029, 0.088, 0.021), blue)
        spark.rotation_euler.z = math.atan2(x, -y)
        spark.parent = ignition
    for center, size in [
        ((0, -0.089, 0.021), (0.10, 0.11, 0.10)),
        ((0.072, -0.174, 0.084), (0.093, 0.112, 0.091)),
        ((-0.065, -0.151, 0.062), (0.086, 0.103, 0.093)),
    ]:
        ico('Faceted exhaust', center, size, smoke).parent = puff

    key_effect(
        ignition, [(0, 0, 0, 0.78), (1, 0.023, 0, 1), (2, 0.09, 0.01, 0), (10, 0.09, 0.01, 0)]
    )
    key_effect(
        puff,
        [
            (0, 0, 0, 0.16),
            (2, 0.095, 0.015, 0.64),
            (5, 0.21, 0.072, 1.15),
            (7, 0.32, 0.15, 1.31),
            (10, 0.39, 0.205, 0),
        ],
    )
    bpy.context.scene.frame_set(0)
