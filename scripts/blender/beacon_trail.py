"""Build the curving northeast mountainous trail leading from Nivalis's ice shelf to the blue-crystal cavern.

All authored coordinates are Bevy (x, y, z) where north is -Z and east is +X;
Blender maps Bevy (x, y, z) to (x, -z, y).

The trail leaves Nivalis north along the ice shelf, curves northeast past the
Trail rise into a breach in the eastern shelf cliffs at x=47, climbs through
a rugged mountain gorge with a midway alpine crystal pocket, sweeps north onto
a ridge overlook balcony facing back toward Nivalis, passes between twin
leaning ice crags at the High Cut, and reaches the high summit plateau where
the blue-crystal cavern holds the beacon core.
"""

import math
import random
from itertools import pairwise

import bpy
from asset_helpers import cone, ico, material
from high_ice import Batch, IceField, nearest_on, smoothstep

SOLID_PREFIX = 'Beacon trail solid '
TRIM_PREFIX = 'Beacon trail trim '

# Cavern placement in Bevy coordinates; floor is level across the summit plateau.
CAVERN_FLOOR_Y = 16.5
CAVERN_MOUTH_BEVY = (146.0, CAVERN_FLOOR_Y, -212.0)
CAVERN_PLINTH_BEVY = (146.0, CAVERN_FLOOR_Y, -229.0)
# Shift from the original cavern coordinates (Blender (0, 122, 0.75)) to the summit plateau.
CAVERN_OFFSET_BLENDER = (146.0, 107.0, CAVERN_FLOOR_Y - 0.75)

# Ice shelf plane parameters (matches box('Ice shelf', (-12, 52, -0.95), (120, 160, 1.5)) tilted 0.015 rad).
SHELF_TILT_RAD = 0.015
SHELF_CENTER_Y_BLENDER = 52.0
SHELF_TOP_AT_CENTER = -0.95 + 0.75 * math.cos(SHELF_TILT_RAD)

# Curve across the existing Ice shelf from Nivalis courtyard north exit to the eastern cliff breach.
# Bevy (x, z).
SHELF_ROUTE_BEVY = (
    (0.0, -17.0),
    (-1.0, -32.0),
    (-0.5, -47.0),
    (8.0, -58.0),
    (22.0, -65.0),
    (36.0, -70.0),
    (48.0, -72.0),
)
SHELF_ROUTE_BLENDER = tuple((x, -z) for x, z in SHELF_ROUTE_BEVY)

# Mountainous trail centreline beyond the breach: Bevy (x, z, y).
# Every segment stays between 2.6% and 11.8% grade for comfortable walking and navigation.
MOUNTAIN_TRAIL = (
    (48.0, -72.0, 0.10),
    (66.0, -77.0, 1.80),
    (88.0, -88.0, 4.40),
    (110.0, -104.0, 7.60),
    (124.0, -128.0, 10.80),
    (122.0, -152.0, 13.00),
    (118.0, -172.0, 14.80),
    (132.0, -190.0, 16.00),
    (146.0, -203.0, 16.50),
    (146.0, -214.0, 16.50),
)

# Short side shelf southeast of the first bend holding a renewable frost crystal.
SIDE_POCKET_SPUR = (
    (102.0, -96.0, 6.40),
    (114.0, -93.0, 6.80),
)

# Full waystone centerline in Bevy (x, z), ending at the summit forecourt before the cavern mouth.
WAYSTONE_ROUTE_BEVY = (
    *SHELF_ROUTE_BEVY,
    *(pt[:2] for pt in MOUNTAIN_TRAIL[1:-1]),
)

# Walkable rim of the mountain trail in Bevy (x, z), ordered counter-clockwise.
# The closing edge (47.6, -64.0) -> (47.6, -80.0) stays open onto the Ice shelf.
OPEN_SEAM_X = 47.6
RIM = (
    (OPEN_SEAM_X, -80.0),
    (64.0, -86.0),
    (84.0, -98.0),
    (103.0, -112.0),
    (114.0, -131.0),
    (110.0, -145.0),
    (109.0, -158.0),
    (109.0, -176.0),
    (122.0, -196.0),
    (134.0, -206.0),
    (134.0, -237.0),
    (158.0, -237.0),
    (158.0, -202.0),
    (142.0, -184.0),
    (129.0, -169.0),
    (132.0, -150.0),
    (134.0, -125.0),
    (121.0, -102.0),
    (123.0, -92.0),
    (113.0, -85.0),
    (95.0, -79.0),
    (70.0, -68.0),
    (OPEN_SEAM_X, -64.0),
)
OPEN_EDGES = {(OPEN_SEAM_X, -64.0)}

# Broad ice massifs behind the mountain rim: (Bevy x, Bevy z, spread, height).
# Kept clear of the southwest sightline from the Ridge Overlook Balcony ((116, -150) -> (0, 5))
# so the player can look back across the dark basin toward Nivalis.
MASSIFS = (
    (68.0, -112.0, 17.0, 20.0),
    (94.0, -56.0, 19.0, 19.0),
    (148.0, -94.0, 22.0, 24.0),
    (158.0, -144.0, 24.0, 28.0),
    (88.0, -192.0, 20.0, 22.0),
    (176.0, -198.0, 22.0, 26.0),
    (146.0, -264.0, 28.0, 30.0),
    (112.0, -238.0, 22.0, 24.0),
)

# Blender (x, y, z) relocations for shelf escarpments that previously blocked the NE pass approach.
ESCARPMENT_MOVES = {
    'Ice escarpment.061': (31.0, 52.0, 1.20),
    'Ice escarpment.047': (16.5, 83.0, 1.20),
    'Ice escarpment.053': (19.0, 46.5, 1.20),
    'Ice escarpment.062': (26.0, 89.5, 1.20),
    'Ice escarpment.043': (38.5, 53.5, 1.20),
    'Ice escarpment.040': (36.5, 90.0, 1.20),
    'Ice escarpment.050': (31.5, 87.0, 1.20),
}


def is_beacon_trail(name):
    return name.startswith((SOLID_PREFIX, TRIM_PREFIX))


def clear():
    for obj in list(bpy.context.scene.objects):
        if is_beacon_trail(obj.name):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data is not None and data.users == 0:
                bpy.data.meshes.remove(data)


def reposition_escarpments():
    for name, location in ESCARPMENT_MOVES.items():
        obj = bpy.data.objects.get(name)
        if obj is not None:
            obj.location = location


def shelf_y(z_bevy):
    """Top height of the inclined Ice shelf at Bevy z."""
    return SHELF_TOP_AT_CENTER + (-z_bevy - SHELF_CENTER_Y_BLENDER) * math.sin(SHELF_TILT_RAD)


def trail_distance(x, z):
    return min(nearest_on(MOUNTAIN_TRAIL, x, z)[0], nearest_on(SIDE_POCKET_SPUR, x, z)[0])


def ground(x, z):
    """Walking height along the northeast mountain trail and summit cavern plateau."""
    total = weights = 0.0
    for path in (MOUNTAIN_TRAIL, SIDE_POCKET_SPUR):
        for pair in pairwise(path):
            distance, height = nearest_on(pair, x, z)
            weight = 1.0 / (distance * distance + 4.0) ** 2
            total += weight * height
            weights += weight
    height = total / weights

    # Level summit plateau around the forecourt and blue-crystal cavern.
    plateau = math.hypot(max(abs(x - 146.0) - 12.0, 0.0), max(-238.0 - z, z - (-202.0), 0.0))
    height += (CAVERN_FLOOR_Y - height) * (1.0 - smoothstep(0.0, 10.0, plateau))

    # Match the inclined Ice shelf seamlessly across the breach mouth, tucked 8 mm under
    # the shelf's 0.4 m overlap edge to prevent z-fighting while leaving zero step at x=48.
    join = smoothstep(OPEN_SEAM_X, 54.0, x)
    under = 0.008 * (1.0 - smoothstep(OPEN_SEAM_X, 48.1, x))
    base = shelf_y(z) - under
    return base + (height - base) * join


def wall(x, z):
    """Dip the southwest rim along the Ridge Overlook Balcony so Nivalis is visible below."""
    # Balcony SW parapet sits around x in [104, 117], z in [-162, -136].
    balcony = math.hypot(max(x - 115.0, 104.0 - x, 0.0), max(-160.0 - z, z - (-138.0), 0.0))
    open_view = 1.0 - smoothstep(0.0, 10.0, balcony)
    # Keeps every wall triangle unclimbable even at the negative trough of IceField's wall wave
    # while still keeping the SW rim lower than the surrounding mountain walls.
    return 4.0 - 0.9 * open_view


def allow_outside(x, z):
    """Keep the breach throat open and prevent mountain cliffs from poking onto the Ice shelf."""
    if x < OPEN_SEAM_X and -80.2 < z < -63.8:
        return False
    return not (x < 46.2 and z > -131.5)


def palette():
    return {
        'ice': material('Trail high ice', (0.062, 0.104, 0.152), metal=0.22, roughness=0.44),
        'shadow ice': material('Trail shadow ice', (0.036, 0.052, 0.082), roughness=0.66),
        'frost': material('Trail rime frost', (0.140, 0.196, 0.252), metal=0.14, roughness=0.84),
        'trail': material('Trail trodden ice', (0.116, 0.175, 0.228), metal=0.28, roughness=0.46),
        'basalt': material('Trail ridge basalt', (0.042, 0.056, 0.082), roughness=0.84),
        'crystal': material('Trail preview crystal', (0.03, 0.20, 0.48), emission=0.55, metal=0.05),
    }


def _route_samples(route, spacing, start=0.0):
    """Sample (x, z, nx, nz) along a Bevy (x, z) polyline at even arc-length spacing."""
    walked = 0.0
    due = start
    for (ax, az), (bx, bz) in pairwise(route):
        dx, dz = bx - ax, bz - az
        length = math.hypot(dx, dz)
        if length < 1e-6:
            continue
        nx, nz = dz / length, -dx / length
        while due <= walked + length:
            t = (due - walked) / length
            yield ax + dx * t, az + dz * t, nx, nz
            due += spacing
        walked += length


def waystone_pair_positions():
    """Return Bevy (x, z) pairs flanking the full route from Nivalis to the cavern forecourt."""
    pairs = []
    # Lower shelf pairs: keep the first three close to the original north approach, then curve NE.
    for x, z, nx, nz in _route_samples(SHELF_ROUTE_BEVY, spacing=16.5, start=0.0):
        pairs.append(((x - nx * 4.0, z - nz * 4.0), (x + nx * 4.0, z + nz * 4.0)))
    # Mountain climb pairs: slightly tighter spacing along the winding ridge so the next
    # glowing blue pair is always readable around each bend.
    mountain_xz = tuple(pt[:2] for pt in MOUNTAIN_TRAIL[:-1])
    for x, z, nx, nz in _route_samples(mountain_xz, spacing=21.5, start=15.0):
        pairs.append(((x - nx * 3.5, z - nz * 3.5), (x + nx * 3.5, z + nz * 3.5)))
    return pairs


def build_waystones(stone, teal):
    """Build paired blue waystones and lamps along the curving shelf and northeast climb."""
    for left, right in waystone_pair_positions():
        for bx, bz in (left, right):
            # Initial z is a rough hint; ground_outpost snaps every waystone to the exact floor.
            hint_z = ground(bx, bz) if bx >= OPEN_SEAM_X else shelf_y(bz)
            cone('Waystone', (bx, -bz, hint_z + 1.36), 0.45, 2.8, stone, 0.25)
            ico('Waystone lamp', (bx, -bz, hint_z + 2.81), (0.22, 0.22, 0.3), teal)


def _landmarks(mats):
    """Build alpine rock shoulders, leaning ice crags, overlook marker, and preview crystals."""
    rng = random.Random(1409)
    solids = Batch(
        f'{SOLID_PREFIX}crags',
        [mats['basalt'], mats['ice'], mats['frost'], mats['shadow ice']],
    )
    trim = Batch(f'{TRIM_PREFIX}crystals', [mats['basalt'], mats['crystal']])

    def fin(at, size, tilt, mat_name):
        x, z = at
        y = ground(x, z) if x >= OPEN_SEAM_X else shelf_y(z)
        solids.block((x, y + size[1] * 0.42 - 0.6, z), size, (0.34, 0.42), mats[mat_name], tilt)

    # Flanking basalt/ice shoulders plugging the breach cheeks cleanly into Shelf cliffs.
    fin((47.5, -83.5), (6.5, 11.0, 5.5), (0.14, 0.08, 0.25), 'basalt')
    fin((47.5, -60.5), (6.5, 10.5, 5.5), (-0.12, -0.06, -0.22), 'basalt')

    # Leaning alpine fins along the lower climb and first sweeping bend.
    fin((72.0, -68.0), (5.2, 11.5, 4.4), (-0.22, 0.12, 0.35), 'shadow ice')
    fin((76.0, -93.0), (5.8, 13.0, 4.8), (0.20, -0.10, -0.25), 'ice')
    fin((100.0, -110.0), (5.5, 12.5, 4.6), (0.18, 0.14, 0.50), 'shadow ice')
    fin((121.0, -104.0), (5.4, 11.0, 4.4), (-0.16, -0.14, -0.40), 'basalt')

    # Low stone marker cairn on the Ridge Overlook Balcony edge (west of the trail).
    bx, bz = 113.5, -148.0
    by = ground(bx, bz)
    for level in range(4):
        width = 1.15 - level * 0.20
        solids.stone(
            (
                bx + rng.uniform(-0.04, 0.04),
                by + 0.15 + level * 0.30,
                bz + rng.uniform(-0.04, 0.04),
            ),
            (width, 0.34, width * 0.92),
            mats['basalt'] if level % 2 == 0 else mats['frost'],
            rng,
            (0.0, 0.0, rng.uniform(0.0, 3.0)),
        )

    # High Cut twin leaning crags framing the final turn onto the summit forecourt.
    fin((122.0, -193.0), (6.2, 15.0, 5.2), (0.24, -0.18, 0.65), 'ice')
    fin((141.0, -183.0), (6.4, 14.5, 5.2), (-0.22, 0.18, -0.55), 'shadow ice')

    # A couple of small blue crystal preview clusters flanking the forecourt mouth.
    for cx, cz in ((137.0, -203.0), (154.5, -204.5)):
        cy = ground(cx, cz)
        trim.stone((cx, cy + 0.12, cz), (1.3, 0.55, 1.2), mats['basalt'], rng)
        for index in range(3):
            height = rng.uniform(0.85, 1.55) if index == 0 else rng.uniform(0.50, 0.95)
            ox, oz = rng.uniform(-0.35, 0.35), rng.uniform(-0.35, 0.35)
            trim.taper(
                (cx + ox, cy + height * 0.45, cz + oz),
                (height * 0.30, height, height * 0.30),
                0.15,
                mats['crystal'],
                sides=5,
                tilt=(rng.uniform(-0.22, 0.22), rng.uniform(-0.22, 0.22), rng.uniform(0.0, 3.0)),
            )

    solids.finish()
    trim.finish()


def build():
    clear()
    mats = palette()
    IceField(
        solid_name=f'{SOLID_PREFIX}High ice',
        far_name=f'{TRIM_PREFIX}Far ice',
        rim=RIM,
        straight=(),
        massifs=MASSIFS,
        bounds=(40.0, 215.0, -295.0, -25.0),
        seed=1401,
        ground=ground,
        trail_distance=trail_distance,
        wall=wall,
        open_edges=OPEN_EDGES,
        allow_outside=allow_outside,
    ).build(mats)
    _landmarks(mats)
