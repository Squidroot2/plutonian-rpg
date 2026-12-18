"""Build the Nivalis watch training ground behind the Barracks."""

import math

import bpy
from asset_helpers import box, cone, ico, material
from mathutils import Matrix, Vector

SOLID_PREFIX = 'Training solid '
TRIM_PREFIX = 'Training trim '
LAMP_NAME = f'{TRIM_PREFIX}watch lamp'

SHELF_TILT_X = 0.015

# Blender coordinates (Bevy x, -Bevy z, 1.2) for the ten ice escarpments shifted out of
# the training yard behind the Barracks to frame its south, north, and west shoulders
# without disturbing the caravan road, north trail, or Worm Nest screening.
ESCARPMENT_MOVES = {
    # South shoulder (clear of Family, Workshop, caravan road, and the Z=-9.5 south bypass).
    'Ice escarpment.037': (-24.5, -0.5, 1.20),
    'Ice escarpment.045': (-34.5, -1.0, 1.20),
    'Ice escarpment.059': (-42.0, 1.0, 1.20),
    'Ice escarpment.046': (-41.0, -3.5, 1.20),
    # North shoulder (reinforces the Worm Nest south ridge while leaving the Z=-33.5 bypass open).
    'Ice escarpment.027': (-18.5, 43.5, 1.20),
    'Ice escarpment.055': (-24.0, 43.5, 1.20),
    'Ice escarpment.023': (-38.0, 43.5, 1.20),
    # West rim backing (tucked behind the X=-45.5 perimeter cliff for layered skyline relief).
    'Ice escarpment.013': (-51.0, 10.0, 1.20),
    'Ice escarpment.009': (-50.5, 24.0, 1.20),
    'Ice escarpment.011': (-50.5, 38.0, 1.20),
}

# Named watch lamp pylons in Bevy (X, Z) coordinates plus yaw in radians (0 faces +Y / north).
# All sit on lane flanks so approaches, landings, far-bank route, and bypasses stay clear.
LAMP_PYLONS = (
    ('approach entry', -4.8, -14.6, 0.45),
    ('near bank', -20.8, -12.0, 0.0),
    ('far bank south', -44.1, -13.0, -math.pi / 2),
    ('far bank north', -44.1, -30.5, -math.pi / 2),
    ('return landing', -14.8, -31.1, math.pi),
)

# Flush ceramic/slate runner slabs in Bevy (X, Z) coordinates and (width_x, length_z).
APPROACH_SLABS = (
    (-7.8, -16.5, 2.0, 2.5),
    (-10.8, -16.5, 2.0, 2.5),
    (-13.8, -16.5, 2.0, 2.5),
    (-16.8, -16.5, 2.0, 2.5),
    (-19.8, -16.5, 2.0, 2.5),
)

FAR_BANK_SLABS = (
    (-39.5, -18.5, 2.3, 2.0),
    (-39.5, -21.5, 2.3, 2.0),
    (-39.5, -24.5, 2.3, 2.0),
)

RETURN_SLABS = (
    (-17.8, -26.5, 2.2, 2.5),
    (-14.6, -24.4, 2.1, 2.3),
    (-11.4, -21.2, 2.1, 2.3),
)

# Four ochre-banded threshold markers identifying the reserved crossing edges for #729:
# (label, Bevy x, Bevy z, stripe_offset_x) where stripe_offset_x points toward the reserved span.
THRESHOLD_PADS = (
    ('narrow takeoff', -22.6, -16.5, -0.78),
    ('narrow landing', -29.4, -16.5, 0.78),
    ('wide takeoff', -35.2, -26.5, 0.78),
    ('wide landing', -20.6, -26.5, -0.78),
)

# Low boundary piers framing the outer south and north edges of the drill ground.
SOUTH_BOUNDARY_XS = (-19.0, -26.5, -34.0)
SOUTH_BOUNDARY_Z = -6.3
NORTH_BOUNDARY_XS = (-19.0, -26.5, -34.0)
NORTH_BOUNDARY_Z = -36.8

# Flanking entry bollard on the north side of the Barracks turn (leaves a 5.6 m wide mouth).
NORTH_ENTRY_BOLLARD = (-7.2, -20.2)

# Compact watch gear bench tucked flush against the Barracks rear wall (X=-12.50).
GEAR_BENCH_SITE = (-12.95, -10.15)


def is_training_ground(name):
    return name.startswith((SOLID_PREFIX, TRIM_PREFIX))


def clear():
    for obj in list(bpy.context.scene.objects):
        if is_training_ground(obj.name):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)


def reposition_escarpments():
    for name, location in ESCARPMENT_MOVES.items():
        obj = bpy.data.objects.get(name)
        if obj is not None:
            obj.location = location


def _shelf_height(shelf, inv, down, x, y):
    hit, loc, _, _ = shelf.ray_cast(inv @ Vector((x, y, 20.0)), down)
    if not hit:
        raise RuntimeError(f'Training ground point ({x:.2f}, {y:.2f}) missed Ice shelf')
    return (shelf.matrix_world @ loc).z


def _palette():
    return {
        'shell': bpy.data.materials['Ceramic shell'],
        'basalt': bpy.data.materials['Basalt'],
        'amber': bpy.data.materials['Amber habitation'],
        'deck': bpy.data.materials.get('Village deck')
        or material('Village deck', (0.074, 0.086, 0.093), metal=0.16),
        'frame': bpy.data.materials.get('Village frame')
        or material('Village frame', (0.054, 0.067, 0.082), metal=0.56),
        'lining': bpy.data.materials.get('Village lining')
        or material('Village lining', (0.125, 0.153, 0.17), metal=0.28),
        'ochre': bpy.data.materials.get('Village ochre')
        or material('Village ochre', (0.33, 0.245, 0.111), metal=0.10),
    }


def _lamp_pylon(label, bx, bz, yaw, shelf, inv, down, pal):
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    # Single solid tapered ceramic shaft embedded cleanly below the sloped ice.
    shaft = cone(
        f'{SOLID_PREFIX}{label} pylon',
        (cx, cy, gz + 0.78),
        0.24,
        1.86,
        pal['shell'],
        0.16,
    )
    shaft.rotation_euler.z = yaw
    # Grounding basalt collar, watch ochre band, and alloy lantern cage as visual trim.
    plinth = cone(
        f'{TRIM_PREFIX}{label} plinth',
        (cx, cy, gz + 0.09),
        0.34,
        0.34,
        pal['basalt'],
        0.25,
    )
    plinth.rotation_euler.z = yaw
    band = cone(
        f'{TRIM_PREFIX}{label} band',
        (cx, cy, gz + 1.18),
        0.215,
        0.14,
        pal['ochre'],
        0.205,
    )
    band.rotation_euler.z = yaw
    cap_base = cone(
        f'{TRIM_PREFIX}{label} lamp tray',
        (cx, cy, gz + 1.72),
        0.21,
        0.08,
        pal['frame'],
        0.23,
    )
    cap_base.rotation_euler.z = yaw
    # Glowing amber fixture crystal uses LAMP_NAME so Bevy binds a restrained amber PointLight.
    lamp = ico(LAMP_NAME, (cx, cy, gz + 1.88), (0.105, 0.105, 0.16), pal['amber'], 1)
    lamp.rotation_euler.z = yaw
    hood = cone(
        f'{TRIM_PREFIX}{label} lamp hood',
        (cx, cy, gz + 2.09),
        0.25,
        0.11,
        pal['frame'],
        0.14,
    )
    hood.rotation_euler.z = yaw
    for side in (-1, 1):
        ox = math.cos(yaw) * side * 0.165
        oy = math.sin(yaw) * side * 0.165
        strut = box(
            f'{TRIM_PREFIX}{label} cage strut {side}',
            (cx + ox, cy + oy, gz + 1.90),
            (0.045, 0.055, 0.34),
            pal['frame'],
        )
        strut.rotation_euler.z = yaw


def _flush_slab(name, bx, bz, wx, lz, shelf, inv, down, pal, yaw=0.0, stripe_offset_x=None):
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    tilt = (Matrix.Rotation(SHELF_TILT_X, 3, 'X') @ Matrix.Rotation(yaw, 3, 'Z')).to_euler('XYZ')
    # Thin visual deck plate aligned to the shelf slope so movement stays snag-free.
    plate = box(f'{TRIM_PREFIX}{name}', (cx, cy, gz - 0.008), (wx, lz, 0.052), pal['deck'])
    plate.rotation_euler = tilt
    border = box(
        f'{TRIM_PREFIX}{name} rim',
        (cx, cy, gz - 0.014),
        (wx + 0.14, lz + 0.14, 0.046),
        pal['frame'],
    )
    border.rotation_euler = tilt
    if stripe_offset_x is not None:
        sx = cx + stripe_offset_x
        sz = _shelf_height(shelf, inv, down, sx, cy)
        stripe = box(
            f'{TRIM_PREFIX}{name} stripe',
            (sx, cy, sz + 0.004),
            (0.24, lz - 0.36, 0.042),
            pal['ochre'],
        )
        stripe.rotation_euler = tilt


def _boundary_run(label, xs, bz, shelf, inv, down, pal):
    anchors = []
    for idx, bx in enumerate(xs, start=1):
        cx, cy = bx, -bz
        gz = _shelf_height(shelf, inv, down, cx, cy)
        cone(
            f'{SOLID_PREFIX}{label} pier {idx}',
            (cx, cy, gz + 0.38),
            0.28,
            0.96,
            pal['basalt'],
            0.21,
        )
        cone(
            f'{TRIM_PREFIX}{label} pier cap {idx}',
            (cx, cy, gz + 0.88),
            0.23,
            0.12,
            pal['shell'],
            0.18,
        )
        cone(
            f'{TRIM_PREFIX}{label} pier band {idx}',
            (cx, cy, gz + 0.62),
            0.255,
            0.09,
            pal['ochre'],
            0.245,
        )
        anchors.append(Vector((cx, cy, gz + 0.64)))

    for idx in range(len(anchors) - 1):
        start, end = anchors[idx], anchors[idx + 1]
        span = end - start
        rail = box(
            f'{TRIM_PREFIX}{label} rail {idx + 1}',
            (start + end) / 2,
            (span.length - 0.36, 0.09, 0.08),
            pal['frame'],
        )
        rail.rotation_euler.z = math.atan2(span.y, span.x)


def _entry_bollard(shelf, inv, down, pal):
    bx, bz = NORTH_ENTRY_BOLLARD
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    cone(f'{SOLID_PREFIX}entry north bollard', (cx, cy, gz + 0.50), 0.27, 1.24, pal['shell'], 0.19)
    cone(
        f'{TRIM_PREFIX}entry north bollard base',
        (cx, cy, gz + 0.08),
        0.34,
        0.30,
        pal['basalt'],
        0.27,
    )
    cone(
        f'{TRIM_PREFIX}entry north bollard band',
        (cx, cy, gz + 0.82),
        0.23,
        0.12,
        pal['ochre'],
        0.22,
    )
    cone(
        f'{TRIM_PREFIX}entry north bollard cap', (cx, cy, gz + 1.15), 0.21, 0.09, pal['frame'], 0.15
    )


def _barracks_gear_bench(shelf, inv, down, pal):
    """Anchor the yard to the Barracks rear wall with a compact watch kit bench."""
    bx, bz = GEAR_BENCH_SITE
    cx, cy = bx, -bz
    gz = _shelf_height(shelf, inv, down, cx, cy)
    box(f'{SOLID_PREFIX}gear bench', (cx, cy, gz + 0.34), (0.82, 2.70, 0.78), pal['lining'])
    box(f'{TRIM_PREFIX}gear bench deck', (cx, cy, gz + 0.75), (0.90, 2.82, 0.09), pal['frame'])
    box(
        f'{TRIM_PREFIX}gear bench stripe',
        (cx - 0.43, cy, gz + 0.60),
        (0.04, 2.46, 0.10),
        pal['ochre'],
    )
    # Spare ceramic drill kit case and practice stave frame resting on the bench.
    box(
        f'{TRIM_PREFIX}gear kit case',
        (cx - 0.04, cy + 0.72, gz + 0.96),
        (0.54, 0.76, 0.32),
        pal['shell'],
    )
    box(
        f'{TRIM_PREFIX}gear kit clasp',
        (cx - 0.32, cy + 0.72, gz + 0.96),
        (0.05, 0.16, 0.14),
        pal['ochre'],
    )
    for idx, dy in enumerate((-0.82, -0.44, -0.06), start=1):
        stave = cone(
            f'{TRIM_PREFIX}spare marker stave {idx}',
            (cx + 0.24, cy + dy, gz + 1.32),
            0.055,
            1.15,
            pal['frame'],
            0.045,
        )
        stave.rotation_euler.y = 0.16


def build():
    clear()
    bpy.context.view_layer.update()
    shelf = bpy.data.objects['Ice shelf']
    inv = shelf.matrix_world.inverted()
    down = inv.to_3x3() @ Vector((0, 0, -1))
    pal = _palette()

    for label, bx, bz, yaw in LAMP_PYLONS:
        _lamp_pylon(label, bx, bz, yaw, shelf, inv, down, pal)

    for idx, (bx, bz, wx, lz) in enumerate(APPROACH_SLABS, start=1):
        _flush_slab(f'approach slab {idx}', bx, bz, wx, lz, shelf, inv, down, pal)

    for idx, (bx, bz, wx, lz) in enumerate(FAR_BANK_SLABS, start=1):
        _flush_slab(f'far bank slab {idx}', bx, bz, wx, lz, shelf, inv, down, pal)

    for idx, (bx, bz, wx, lz) in enumerate(RETURN_SLABS, start=1):
        yaw = 0.0 if idx == 1 else -0.62
        _flush_slab(f'return slab {idx}', bx, bz, wx, lz, shelf, inv, down, pal, yaw=yaw)

    for label, bx, bz, stripe_offset_x in THRESHOLD_PADS:
        _flush_slab(
            f'{label} threshold',
            bx,
            bz,
            2.1,
            3.6,
            shelf,
            inv,
            down,
            pal,
            stripe_offset_x=stripe_offset_x,
        )

    _boundary_run('south boundary', SOUTH_BOUNDARY_XS, SOUTH_BOUNDARY_Z, shelf, inv, down, pal)
    _boundary_run('north boundary', NORTH_BOUNDARY_XS, NORTH_BOUNDARY_Z, shelf, inv, down, pal)
    _entry_bollard(shelf, inv, down, pal)
    _barracks_gear_bench(shelf, inv, down, pal)
