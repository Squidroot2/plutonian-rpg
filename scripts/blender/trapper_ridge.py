"""Build the Trapper's Ridge: its approach, the Trapper's camp, and the Clan snare site.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y). The player walks east
(+X) from the pass:

  1. Arrival cutting (x = -7..16, y = 0) below a fallen slab.
  2. Approach ridge (x = 16..84, y = 0 -> 7), open enough to frame the camp ahead.
  3. The Trapper's camp on a level ledge (around x = 98, z = -14, y = 7).
  4. A short spur north-east to the warm mouth of the Tholin Burrow (x = 119, z = -51).
  5. The Clan haul trail, south-east and down (y = 7 -> 1).
  6. The snare basin (around x = 190, z = 46, y = 1), with the rig at its middle.

`build_pass` makes the Nivalis Basin side, at the end of the branch that
`crossing.py` opens in the Listening Flats cliffs.
"""

import math
import random
from itertools import pairwise

import bpy
from asset_helpers import material
from high_ice import Batch, IceField, beside, distant_peaks, fixture, nearest_on, smoothstep
from mathutils import Vector

SOLID_PREFIX = 'Ridge solid '
TRIM_PREFIX = 'Ridge trim '

CAMP = (98.0, -14.0)
CAMP_Y = 7.0
BASIN = (190.0, 46.0)
BASIN_Y = 1.0
BASIN_RADIUS = 27.0
BURROW = (119.0, -50.6)
BURROW_Y = 6.0
LEDGE_RISE = 2.4

APPROACH = [
    (-7, 0, 0),
    (14, 0, 0.2),
    (34, -7, 2.4),
    (56, -10, 4.6),
    (76, -11, 6.3),
    (92, -12, 7.0),
]
SPUR = [(102, -20, 7.0), (111, -31, 6.5), (118, -43, 6.0)]
HAUL = [
    (98, -6, 7.0),
    (107, 9, 6.0),
    (119, 24, 4.2),
    (134, 36, 2.6),
    (150, 43, 1.4),
    (164, 45, 1.0),
]
# Where sleds have worn the ice from the camp's edge to the foot of the rig.
SLED_RUN = [(point[0], point[1]) for point in HAUL] + [(178, 45.5), (184, 46)]
# The walkable edge, in order around the region.
RIM = [
    (-7, -3.2),
    (0, -4.4),
    (10, -5.0),
    (19, -7),
    (32, -16),
    (54, -21),
    (74, -20),
    (84, -25),
    (89, -31),
    (101, -32),
    (106, -41),
    (113, -52),
    (125, -53),
    (124, -42),
    (117, -29),
    (113, -18),
    (113, -4),
    (116, 7),
    (126, 17),
    (139, 28),
    (150, 35),
    (158, 38.5),
    (164, 28),
    (172, 19),
    (186, 16),
    (202, 19),
    (213, 29),
    (217, 45),
    (214, 60),
    (203, 72),
    (187, 76),
    (172, 73),
    (163, 63),
    (158, 51),
    (149, 50.5),
    (135, 46),
    (121, 38),
    (108, 23),
    (98, 9),
    (90, 1),
    (77, 2),
    (60, 1),
    (40, 5),
    (26, 7),
    (16, 5.4),
    (8, 5),
    (0, 4.4),
    (-7, 3.2),
]
# Broad ice masses behind the rim: (x, z, spread, height).
MASSIFS = [
    (-22, -6, 14, 18),
    (10, -30, 18, 20),
    (18, 30, 17, 16),
    (58, -46, 20, 17),
    (58, 26, 22, 20),
    (94, -58, 17, 25),
    (142, -44, 18, 22),
    (150, 2, 22, 21),
    (96, 46, 22, 19),
    (194, -14, 24, 20),
    (246, 40, 20, 27),
    (190, 108, 24, 22),
    (134, 82, 22, 16),
]


def palette():
    return {
        'ice': material('Fractured ice', (0.044, 0.082, 0.112), metal=0.20, roughness=0.42),
        'shadow ice': material('Cleft ice', (0.026, 0.040, 0.066), roughness=0.62),
        'frost': material('Splintered frost', (0.165, 0.215, 0.262), roughness=0.86),
        'trail': material('Sled-worn frost', (0.118, 0.146, 0.176), roughness=0.55),
        'basalt': material('Ridge basalt', (0.050, 0.055, 0.074), roughness=0.84),
        'alloy': material('Salvaged alloy', (0.170, 0.190, 0.200), metal=0.50, roughness=0.45),
        'rust': material('Oxidized alloy', (0.190, 0.105, 0.070), metal=0.30, roughness=0.72),
        'canvas': material('Trapper canvas', (0.190, 0.120, 0.078), roughness=0.94),
        'patch': material('Trapper patch', (0.105, 0.118, 0.110), roughness=0.94),
        'linen': material('Cot linen', (0.420, 0.390, 0.330), roughness=0.95),
        'amber': material('Camp amber', (1.0, 0.50, 0.17), emission=3.0),
        'methane': material('Methane vein', (0.420, 0.780, 0.900), emission=0.42, roughness=0.20),
        'pitch': material('Thawed pitch', (0.030, 0.012, 0.010), roughness=0.22),
        'pitch glow': material('Warm pitch', (0.95, 0.20, 0.05), emission=2.2),
        'hide': material('Clan hide', (0.060, 0.048, 0.060), roughness=0.90),
        'spar': material('Clan spar', (0.090, 0.092, 0.112), metal=0.45, roughness=0.42),
        'char': material('Scorched spar', (0.022, 0.020, 0.022), roughness=0.92),
        'lens': material('Cold lens', (0.210, 0.190, 0.340), metal=0.10, roughness=0.18),
        'shard': material('Focus shard', (0.46, 0.38, 0.92), emission=1.4),
        'core': material('Snare core', (0.60, 0.48, 1.0), emission=3.4),
        'hollow': material('Ridge hollow', (0.004, 0.006, 0.011), roughness=1.0),
    }


def flatten(height, level, distance, blend):
    """Ease walking height to `level` where `distance` reaches zero."""
    return height + (level - height) * (1 - smoothstep(0, blend, distance))


def ground(x, z):
    """Walking height, defined everywhere so the cliffs can rise from it."""
    total = weights = 0
    for path in (APPROACH, SPUR, HAUL):
        for pair in pairwise(path):
            distance, height = nearest_on(pair, x, z)
            weight = 1 / (distance * distance + 2) ** 2
            total += weight * height
            weights += weight
    height = total / weights
    height = flatten(height, 0, max(x - 9, 0), 9)
    height = flatten(height, CAMP_Y, max(math.hypot(x - CAMP[0], z - CAMP[1]) - 13.5, 0), 8)
    height = flatten(height, BURROW_Y, max(math.hypot(x - BURROW[0], z - BURROW[1]) - 4, 0), 7)
    basin = max(math.hypot(x - BASIN[0], z - BASIN[1]) - BASIN_RADIUS, 0)
    return flatten(height, BASIN_Y, basin, 12)


def trail_distance(x, z):
    return min(nearest_on(path, x, z)[0] for path in (APPROACH, SPUR, HAUL))


def wall(x, z):
    """The snare basin's walls stand out of reach of its flanking ledges."""
    distance = math.hypot(x - BASIN[0], z - BASIN[1]) - BASIN_RADIUS
    return 3.6 + 4.6 * (1 - smoothstep(4, 16, distance))


def terrain(mats):
    IceField(
        solid_name=SOLID_PREFIX + 'Fractured ice',
        far_name='Ridge far ice',
        rim=RIM,
        straight=(),
        massifs=MASSIFS,
        bounds=(-80, 292, -126, 152),
        seed=1138,
        ground=ground,
        trail_distance=trail_distance,
        wall=wall,
    ).build(mats)


def ice_cover(mats):
    """Leaning fins that flank the approach and stand behind the camp.

    They leave the middle of the ridge open, so the camp's glow reads from the far end,
    and give anything above the camp something to slip behind.
    """
    rng = random.Random(1139)
    fins = Batch(SOLID_PREFIX + 'Ice fins', [mats['ice'], mats['shadow ice'], mats['frost']])
    for x, z, width, height, depth, lean in (
        (28, 4.4, 2.2, 3.6, 1.6, 0.16),
        (39, -15.6, 3.0, 5.2, 1.8, -0.14),
        (45, 1.6, 2.6, 3.2, 1.7, 0.12),
        (53, -18.2, 3.6, 6.4, 2.0, -0.10),
        (63, -1.8, 2.8, 4.2, 1.8, 0.15),
        (68, -18.0, 2.6, 4.6, 1.6, -0.17),
        (80, -1.4, 3.2, 5.0, 1.8, 0.10),
        (81.5, -23.5, 3.2, 9.0, 2.6, -0.08),
        (104.5, -30.5, 3.0, 10.5, 2.4, -0.10),
        (112.5, -11.0, 2.4, 9.6, 3.4, 0.08),
        (117, 20, 2.2, 3.4, 1.8, 0.14),
        (125, 37.6, 2.6, 3.8, 1.8, -0.12),
        (141, 32.6, 2.4, 3.6, 1.8, 0.12),
    ):
        y = ground(x, z)
        turn = rng.uniform(-0.35, 0.35)
        fins.block(
            (x, y + height / 2 - 0.5, z),
            (width, height, depth),
            (0.30, 0.45),
            mats[rng.choice(['ice', 'shadow ice'])],
            (lean, 0, turn),
        )
        side = 1 if lean > 0 else -1
        fins.block(
            (x + width * 0.62, y + height * 0.24 - 0.4, z + side * 0.3),
            (width * 0.6, height * 0.55, depth * 0.9),
            (0.4, 0.5),
            mats[rng.choice(['frost', 'ice'])],
            (lean * 1.4, 0.10, turn),
        )
    fins.finish()


def lamp_mast(solid, trim, at, height, mats, *, arm=(1.0, 0.0), name='Trapper camp lamp'):
    """A salvaged pole with a hung amber lantern and a strip of canvas below its crossbar."""
    x, y, z = at
    dx, dz = arm
    solid.spar((x, y - 0.4, z), (x, y + height, z), 0.17, mats['alloy'])
    trim.spar(
        (x - dx * 0.4, y + height - 0.25, z - dz * 0.4),
        (x + dx * 1.2, y + height - 0.05, z + dz * 1.2),
        0.10,
        mats['rust'],
    )
    hung = (x + dx * 1.05, y + height - 0.75, z + dz * 1.05)
    trim.spar(hung, (hung[0], y + height - 0.1, hung[2]), 0.04, mats['alloy'])
    trim.taper((hung[0], hung[1] + 0.27, hung[2]), (0.40, 0.14, 0.40), 0.4, mats['rust'], sides=6)
    turn = math.atan2(dz, dx)
    trim.box(
        (x + dx * 0.45, y + height - 0.95, z + dz * 0.45),
        (0.55, 1.3, 0.03),
        mats['canvas'],
        (0.06, 0, -turn),
    )
    fixture(name, hung, (0.36, 0.44, 0.36), mats['amber'])


def pass_mouth(mats, prefix, at, facing, seed):
    """A slab fallen across a sled cutting; `facing` is the x direction out of it.

    Clara's pass is a pair of leaning fins hung with chimes. This one is low, lopsided
    and roped open with salvage, so the two never read as the same road.
    """
    x, y, z = at
    rng = random.Random(seed)
    slabs = Batch(
        prefix + 'Pass slabs',
        [mats['ice'], mats['shadow ice'], mats['frost'], mats['basalt'], mats['alloy']],
    )
    for side, depth, height, width in (
        (-1, 0.0, 6.4, 2.6),
        (-1, 2.4, 3.6, 1.7),
        (1, 0.2, 3.8, 3.0),
        (1, 2.6, 2.4, 1.8),
    ):
        slabs.block(
            (x + facing * depth, y + height / 2 - 0.5, z + side * (3.3 + depth * 0.22)),
            (2.4, height, width),
            (0.6, 0.5),
            mats['basalt'] if side > 0 else mats['shadow ice'],
            (side * 0.10, facing * -0.05, rng.uniform(-0.15, 0.15)),
        )
    # The fallen slab rests on both shoulders, high on one side.
    slabs.box((x, y + 4.7, z), (2.8, 1.5, 9.6), mats['ice'], (0.24, 0, 0.05))
    slabs.box((x - facing * 0.3, y + 5.7, z - 0.8), (2.2, 0.8, 7.0), mats['frost'], (0.27, 0, 0.12))
    slabs.box((x - facing * 0.75, y + 2.4, z), (0.3, 5.6, 6.0), mats['shadow ice'])
    trim = Batch(
        prefix.replace('solid', 'trim') + 'Pass rigging',
        [mats[name] for name in ('alloy', 'rust', 'canvas', 'hollow')],
    )
    trim.block((x - facing * 0.52, y + 1.9, z), (0.08, 4.0, 4.6), (1, 0.7), mats['hollow'])
    # Salvaged props under the slab.
    for side in (-1, 1):
        slabs.spar(
            (x + facing * 1.1, y - 0.2, z + side * 2.05),
            (x + facing * 0.9, y + 4.2 - side * 0.35, z + side * 1.75),
            0.24,
            mats['alloy'],
        )
    lamp_mast(slabs, trim, (x + facing * 5.4, y, z - 4.0), 4.6, mats, arm=(0.0, 1.0))
    slabs.finish()
    trim.finish()


def surface_probe(name):
    """Look up the finished terrain's own height, so thin trim lies on its facets."""
    from mathutils.bvhtree import BVHTree

    data = bpy.data.objects[name].data
    tree = BVHTree.FromPolygons(
        [vertex.co for vertex in data.vertices], [tuple(face.vertices) for face in data.polygons]
    )

    def height(x, z):
        hit = tree.ray_cast(Vector((x, -z, 60)), Vector((0, 0, -1)))[0]
        return hit.z if hit else ground(x, z)

    return height


def sled_tracks(mats, height):
    """Twin runner grooves from the camp to the rig."""
    tracks = Batch('Ridge trim Sled tracks', [mats['shadow ice']])
    step = 1.2
    for (ax, az), (bx, bz) in pairwise(SLED_RUN):
        length = math.hypot(bx - ax, bz - az)
        nx, nz = (bz - az) / length, -(bx - ax) / length
        count = math.ceil(length / step)
        for side in (-0.62, 0.62):
            points = []
            for index in range(count + 1):
                x = ax + (bx - ax) * index / count + nx * side
                z = az + (bz - az) * index / count + nz * side
                points.append((x, height(x, z) + 0.012, z))
            for start, end in pairwise(points):
                tracks.spar(start, end, 0.11, mats['shadow ice'])
    tracks.finish()


def pylon(spars, trim, x, z, height, mats, *, lean=0.0, lit=True):
    """A hooked Clan spar that points traffic on toward the snare."""
    y = ground(x, z)
    knee = (x + lean * 0.2, y + height * 0.72, z)
    tip = (x + lean, y + height, z + lean * 0.3)
    spars.spar((x, y - 0.4, z), knee, 0.26, mats['spar'])
    spars.spar(knee, tip, 0.18, mats['spar'])
    spars.taper((x, y + 0.2, z), (0.9, 0.7, 0.9), 0.6, mats['basalt'], sides=6)
    trim.spar(knee, (knee[0] + lean * 0.55, knee[1] - 0.9, knee[2]), 0.05, mats['hide'])
    if lit:
        fixture(
            'Clan focus shard', (tip[0], tip[1] - 0.35, tip[2]), (0.26, 0.46, 0.26), mats['shard']
        )


def camp(mats):
    names = ('alloy', 'rust', 'canvas', 'patch', 'linen', 'basalt', 'amber', 'hollow', 'frost')
    parts = [mats[name] for name in names]
    solid = Batch(SOLID_PREFIX + 'Trapper camp', parts)
    trim = Batch(TRIM_PREFIX + 'Trapper camp', parts)
    alloy, rust, canvas, patch, linen, basalt, amber, hollow, _ = parts
    y = CAMP_Y

    # Lean-to: closed to the north and west, open toward the fire.
    west, east, north, south = 86.4, 93.2, -28.2, -22.4
    solid.box((west, y + 1.3, (north + south) / 2), (0.14, 3.0, south - north), canvas)
    solid.box(((west + east) / 2, y + 1.2, north), (east - west, 2.8, 0.14), canvas)
    pitch = math.atan2(0.9, south - north)
    solid.box(
        ((west + east) / 2, y + 3.10, (north + south) / 2),
        (east - west + 0.7, 0.14, (south - north) / math.cos(pitch) + 0.8),
        canvas,
        (pitch, 0, 0),
    )
    for x, dy in ((87.9, 0.10), (91.4, 0.09)):
        trim.box((x, y + 3.12 + dy, -24.6 - x % 1), (1.5, 0.05, 1.7), patch, (pitch, 0, 0.12))
    for x in (west, (west + east) / 2, east):
        solid.spar((x, y - 0.3, south), (x, y + 3.55, south), 0.16, alloy)
        trim.spar((x, y + 2.60, north - 0.1), (x, y + 3.66, south + 0.3), 0.10, rust)
    trim.box(((west + east) / 2, y + 3.42, south + 0.05), (east - west + 0.3, 0.10, 0.10), alloy)
    trim.box((89.9, y + 0.012, -25.2), (6.2, 0.024, 5.0), patch)

    # The open cot, its head toward the back wall.
    cot = Batch(SOLID_PREFIX + 'Trapper cot', [alloy, rust])
    cot.box((88.4, y + 0.22, -26.2), (1.30, 0.44, 2.5), alloy)
    cot.box((88.4, y + 0.48, -27.5), (1.40, 0.96, 0.16), rust)
    cot.finish()
    trim.box((88.4, y + 0.50, -26.2), (1.20, 0.14, 2.36), linen)
    trim.box((88.4, y + 0.62, -27.05), (0.92, 0.15, 0.42), linen)
    trim.box((88.4, y + 0.59, -25.85), (1.28, 0.08, 1.55), canvas)
    solid.box((91.8, y + 0.35, -27.5), (1.5, 0.70, 0.8), rust)
    trim.box((91.8, y + 0.72, -27.5), (1.3, 0.05, 0.6), linen)
    # Hung snares and hides along the back wall.
    for x, drop in ((89.9, 0.9), (90.6, 0.6), (91.3, 1.0), (92.2, 0.7)):
        trim.box((x, y + 2.35 - drop / 2, north + 0.16), (0.38, drop, 0.04), patch, (0, 0, 0.05))

    # The fire bowl is the warm middle of the camp.
    solid.taper((96.4, y + 0.22, -17.0), (1.5, 0.5, 1.5), 1.25, basalt, sides=9)
    fixture('Trapper camp lamp', (96.4, y + 0.55, -17.0), (1.2, 0.20, 1.2), amber)
    for x, z, turn in ((94.2, -15.2, 0.7), (98.7, -18.4, 2.4), (95.4, -19.4, -0.4)):
        solid.box((x, y + 0.20, z), (1.7, 0.40, 0.55), rust, (0, 0, turn))
        trim.box((x, y + 0.42, z), (1.6, 0.06, 0.50), canvas, (0, 0, turn))
    fixture('Trapper camp lamp', (89.8, y + 2.72, -23.6), (0.34, 0.42, 0.34), amber)
    trim.spar((89.8, y + 2.9, -23.6), (89.8, y + 3.4, -23.6), 0.04, alloy)

    # Shop counter with standing room and crate space behind it.
    solid.box((105.0, y + 0.52, -19.4), (0.85, 1.04, 3.6), rust)
    solid.box((105.0, y + 1.09, -19.4), (1.05, 0.12, 3.9), alloy)
    for z in (-20.6, -19.4, -18.2):
        trim.box((104.55, y + 0.55, z), (0.05, 0.70, 0.95), patch)
    for z in (-21.6, -17.2):
        solid.spar((105.0, y - 0.3, z), (105.0, y + 3.2, z), 0.14, alloy)
        solid.spar((109.2, y - 0.3, z), (109.2, y + 2.7, z), 0.14, alloy)
    solid.box((107.1, y + 3.02, -19.4), (5.0, 0.12, 5.0), canvas, (0, 0.12, 0))
    fixture('Trapper camp lamp', (105.6, y + 2.55, -19.4), (0.30, 0.38, 0.30), amber)
    trim.spar((105.6, y + 2.7, -19.4), (105.6, y + 3.1, -19.4), 0.04, alloy)
    for x, z, size, lift in (
        (109.3, -20.6, 1.0, 0),
        (109.4, -19.3, 1.1, 0),
        (109.3, -18.0, 0.9, 0),
        (109.4, -19.9, 0.8, 1.05),
    ):
        solid.box((x, y + lift + size / 2 - 0.03, z), (size, size, size), rust, (0, 0, z * 0.05))
        trim.box((x, y + lift + size * 0.55, z), (size * 1.04, 0.10, size * 1.04), alloy)

    # Tall masts carry the glow down the ridge.
    lamp_mast(solid, trim, (94.6, y, -21.2), 5.6, mats, arm=(-0.94, 0.34))
    lamp_mast(solid, trim, (101.4, y, -9.4), 4.8, mats, arm=(-0.8, -0.6))
    trim.taper((96.4, y + 0.40, -17.0), (1.35, 0.10, 1.35), 1, hollow, sides=9)
    solid.finish()
    trim.finish()


def material_sources(mats):
    """A methane seam in the camp's back wall and a broken sled of salvage at its east side."""
    rng = random.Random(1313)
    names = ('basalt', 'ice', 'frost', 'methane', 'alloy', 'rust', 'spar', 'hide')
    parts = [mats[name] for name in names]
    basalt, ice, frost, methane, alloy, rust, spar, hide = parts
    y = CAMP_Y
    seam = Batch(SOLID_PREFIX + 'Methane seam', parts)
    veins = Batch(TRIM_PREFIX + 'Methane seam veins', parts)
    for x, z, size, mat in (
        (95.8, -31.0, (2.6, 3.0, 2.0), basalt),
        (98.0, -31.4, (3.0, 4.2, 2.2), ice),
        (100.2, -31.0, (2.4, 2.8, 2.0), basalt),
        (97.0, -30.1, (1.5, 1.4, 1.2), frost),
    ):
        seam.stone((x, y + size[1] * 0.32, z), size, mat, rng, (0, 0, rng.uniform(0, 3)))
    for x, rise, length in (
        (95.4, 0.7, 1.5),
        (96.2, 1.1, 2.0),
        (97.1, 0.9, 1.7),
        (97.9, 1.4, 2.6),
        (98.8, 1.0, 2.0),
        (99.7, 0.8, 1.6),
    ):
        veins.taper(
            (x, y + rise, -29.9 - rise * 0.10),
            (0.42, length, 0.42),
            0.12,
            methane,
            sides=6,
            tilt=(rng.uniform(0.15, 0.4), rng.uniform(-0.3, 0.3), rng.uniform(0, 1)),
        )

    # The sled lies on its side, its plates spilled toward the fire.
    wreck = Batch(SOLID_PREFIX + 'Salvage sled', parts)
    loose = Batch(TRIM_PREFIX + 'Salvage plates', parts)
    wreck.box((110.3, y + 0.75, -6.6), (0.22, 1.7, 4.2), rust, (0, 0.28, 0.10))
    for z in (-8.3, -6.6, -4.9):
        wreck.spar((109.6, y - 0.1, z), (111.0, y + 1.9, z + 0.1), 0.18, alloy)
    wreck.spar((111.2, y + 1.7, -9.3), (110.9, y + 1.8, -3.9), 0.14, spar)
    wreck.stone((109.2, y + 0.25, -8.9), (1.5, 0.9, 1.3), rust, rng)
    loose.box((110.0, y + 1.0, -6.6), (0.05, 0.9, 2.6), hide, (0, 0.28, 0.10))
    for _ in range(14):
        size = rng.uniform(0.25, 0.60)
        loose.box(
            (109.0 + rng.uniform(-1.5, 0.6), y + 0.05, -6.6 + rng.uniform(-2.6, 2.6)),
            (size, 0.05, size * rng.uniform(0.4, 0.9)),
            rng.choice([alloy, rust, spar]),
            (rng.uniform(-0.12, 0.12), rng.uniform(-0.12, 0.12), rng.uniform(0, 3)),
        )
    for batch in (seam, veins, wreck, loose):
        batch.finish()


def burrow_mouth(mats):
    """The Tholin Burrow from outside: thawed pitch sweating out of a low dark arch.

    Matches the `tholin_burrow_entrance` mouth anchor in data/areas/catalog.area.ron,
    which carries the player into `tholin_burrow.py`; the arch itself is backed with rock.
    """
    rng = random.Random(1150)
    parts = [mats[name] for name in ('basalt', 'shadow ice', 'pitch', 'pitch glow', 'hollow')]
    basalt, cleft, pitch, glow, hollow = parts
    rock = Batch(SOLID_PREFIX + 'Burrow mouth', parts)
    seep = Batch(TRIM_PREFIX + 'Burrow pitch', parts)
    x, z = BURROW
    y = BURROW_Y
    # Out of the arch, back down the spur toward the camp.
    out = Vector((-0.25, 0.968))
    side = Vector((-out.y, out.x))
    turn = -math.atan2(side.y, side.x)

    def at(across, depth):
        return x + side.x * across + out.x * depth, z + side.y * across + out.y * depth

    for step in range(7):
        angle = math.pi * step / 6
        across, rise = math.cos(angle) * 2.5, math.sin(angle) * 2.7
        px, pz = at(across, 0.1)
        size = rng.uniform(1.7, 2.2)
        rock.stone(
            (px, y + rise + 0.1, pz),
            (size, size * 1.05, 1.9),
            basalt if step % 2 else cleft,
            rng,
            (0, 0, rng.uniform(0, 3)),
        )
    px, pz = at(0, -0.75)
    rock.box((px, y + 1.1, pz), (5.0, 3.4, 0.4), cleft, (0, 0, turn))
    px, pz = at(0, -0.50)
    seep.taper(
        (px, y + 1.05, pz), (3.9, 0.08, 4.2), 1, hollow, sides=10, tilt=(math.pi / 2, 0, turn)
    )
    for across, rise, length in (
        (-1.5, 1.7, 1.6),
        (-0.7, 2.4, 0.9),
        (0.6, 2.3, 1.2),
        (1.5, 1.6, 1.8),
    ):
        px, pz = at(across, -0.34)
        seep.taper((px, y + rise - length / 2, pz), (0.26, length, 0.16), 1.7, glow, sides=5)
    # Pitch runs out over the threshold and stiffens on the ice.
    for across, depth, width, long in (
        (0.0, 1.0, 2.6, 2.6),
        (-0.8, 2.8, 1.3, 1.9),
        (0.9, 2.4, 1.0, 1.5),
        (-0.3, 4.2, 0.8, 1.2),
    ):
        px, pz = at(across, depth)
        seep.taper((px, y + 0.03, pz), (width, 0.07, long), 0.8, pitch, sides=9, tilt=(0, 0, turn))
        seep.taper(
            (px, y + 0.07, pz),
            (width * 0.35, 0.05, long * 0.5),
            0.6,
            glow,
            sides=7,
            tilt=(0, 0, turn),
        )
    for across in (-0.9, 0.9):
        px, pz = at(across, 0.55)
        fixture('Burrow pitch glow', (px, y + 0.42, pz), (0.50, 0.70, 0.50), glow)
    rock.finish()
    seep.finish()


def haul_trail(mats):
    spars = Batch(SOLID_PREFIX + 'Haul pylons', [mats['spar'], mats['basalt']])
    trim = Batch(TRIM_PREFIX + 'Haul pylons', [mats['hide']])
    for x, z, side in beside(HAUL, 12.5, 3.7, start=16.0):
        if x < 156:
            pylon(spars, trim, x, z, 5.4, mats, lean=-side * 0.9)
    spars.finish()
    trim.finish()


def ledge(batch, west, east, north, south, run, mats):
    """A flanking shelf along the basin wall with a walkable ramp at each end."""
    base, top = BASIN_Y - 0.6, BASIN_Y + LEDGE_RISE
    outline = [
        (west - run, BASIN_Y - 0.05),
        (west, top),
        (east, top),
        (east + run, BASIN_Y - 0.05),
        (east + run, base),
        (west - run, base),
    ]
    verts = [batch.mesh.verts.new((x, -z, y)) for z in (north, south) for x, y in outline]
    count = len(outline)
    near, far = verts[:count], verts[count:]
    faces = [near, far[::-1]]
    faces += [(near[(i + 1) % count], near[i], far[i], far[(i + 1) % count]) for i in range(count)]
    for index, corners in enumerate(faces):
        face = batch.mesh.faces.new(corners)
        face.normal_update()
        treads = index in (2, 3, 4)
        face.material_index = batch.materials.index(mats['frost'] if treads else mats['ice'])
    batch.mesh.normal_update()


def fortifications(mats):
    rng = random.Random(1140)
    names = ('basalt', 'ice', 'shadow ice', 'frost', 'spar', 'hide')
    parts = [mats[name] for name in names]
    basalt, ice, shadow, _, spar, hide = parts
    y = BASIN_Y
    shelves = Batch(SOLID_PREFIX + 'Flanking ledges', parts)
    ledge(shelves, 178, 199, 13.5, 25.5, 7.0, mats)
    ledge(shelves, 178, 199, 65.5, 78.5, 7.0, mats)
    top = y + LEDGE_RISE
    # Broken parapets: cover from the floor, with gaps to throw through.
    for z in (25.0, 66.0):
        for x, width in ((180.4, 3.0), (188.5, 3.6), (196.4, 3.0)):
            shelves.box(
                (x, top + 0.45, z), (width, 1.1, 0.7), basalt, (0, 0, rng.uniform(-0.05, 0.05))
            )
    shelves.finish()

    cover = Batch(SOLID_PREFIX + 'Basin cover', parts)
    trim = Batch(TRIM_PREFIX + 'Basin cover', parts)
    # The gate: two barricades squeeze the trail to the width of a sled.
    for z0, z1 in ((36.5, 42.4), (47.6, 53.0)):
        z, length = (z0 + z1) / 2, z1 - z0
        cover.block((159.5, y + 1.3, z), (1.6, 3.4, length), (0.6, 0.95), basalt)
        for step in range(4):
            foot = z0 + length * (step + 0.5) / 4
            trim.spar((158.4, y + 0.3, foot), (157.3, y + 3.1, foot), 0.16, spar)
        trim.box((158.5, y + 1.9, z), (0.06, 1.5, length * 0.86), hide, (0, 0.22, 0))
    # Two layers of low walls, offset so no lane runs straight to the rig.
    for x, z, length, turn in (
        (168.5, 38.0, 3.6, 0.25),
        (168.5, 53.5, 3.6, -0.25),
        (173.5, 45.0, 3.0, 0.0),
        (177.5, 33.0, 3.4, 0.6),
        (177.5, 59.0, 3.4, -0.6),
        (203.0, 36.5, 3.4, -0.6),
        (203.0, 55.5, 3.4, 0.6),
        (207.5, 46.0, 3.6, 0.0),
    ):
        cover.block((x, y + 0.55, z), (0.9, 1.4, length), (0.7, 0.92), basalt, (0, 0, turn))
        cover.box((x, y + 1.24, z), (0.75, 0.16, length * 0.94), spar, (0, 0, turn))
    for x, z, height in (
        (183.0, 32.0, 5.4),
        (183.5, 60.5, 4.8),
        (198.5, 30.5, 4.6),
        (197.5, 62.0, 5.6),
        (211.0, 38.0, 6.2),
        (210.5, 55.0, 5.8),
    ):
        cover.block(
            (x, y + height / 2 - 0.4, z),
            (2.3, height, 2.1),
            (0.42, 0.5),
            rng.choice([ice, shadow]),
            (rng.uniform(-0.08, 0.08), rng.uniform(-0.08, 0.08), rng.uniform(0, 1.5)),
        )
    # A windbreak and stacked methane drums where the haul ends.
    for z in (43.0, 46.0, 49.0):
        cover.box((213.6, y + 1.3, z), (0.16, 3.0, 2.9), hide, (0, -0.32, 0))
    for x, z in ((205.5, 63.5), (206.8, 62.6), (205.2, 62.0), (206.5, 29.5), (207.7, 30.6)):
        cover.taper((x, y + 0.75, z), (1.0, 1.6, 1.0), 0.92, spar)
        trim.taper((x, y + 0.95, z), (1.08, 0.14, 1.08), 1, hide)
    pylons = Batch(SOLID_PREFIX + 'Basin pylons', [mats['spar'], mats['basalt']])
    for x, z, height, lean in (
        (164.5, 36.5, 9.5, 1.6),
        (164.5, 54.5, 9.5, 1.6),
        (174.0, 27.5, 8.5, 1.4),
        (174.0, 64.0, 8.5, 1.4),
        (208.5, 32.5, 9.0, -1.5),
        (208.5, 59.5, 9.0, -1.5),
    ):
        pylon(pylons, trim, x, z, height, mats, lean=lean)
    for batch in (cover, trim, pylons):
        batch.finish()


RIG_ARMS = 4
RIG_REACH = 4.4
# Both states share footings broken off at this height, so their collision is the same.
RIG_STUB = 2.6


def rig_arm(arm):
    angle = math.tau * (arm + 0.5) / RIG_ARMS
    return math.sin(angle), math.cos(angle)


def rig_state(name, batch):
    """Finish one rig state with its origin at the shared anchor on the basin floor."""
    obj = batch.finish()
    x, z = BASIN
    anchor = Vector((x, -z, BASIN_Y))
    for vertex in obj.data.vertices:
        vertex.co -= anchor
    obj.location = anchor
    obj.name = name
    return obj


def rig_glow(parent, name, at, size, mat):
    """A light source that shows and hides with the rig state it belongs to."""
    fixture(name, at, size, mat)
    glow = bpy.data.objects[name]
    glow.location -= parent.location
    glow.parent = parent


def snare_rig(mats):
    """The methane-fed light snare, whole and shattered, on one shared footing."""
    rng = random.Random(1138)
    parts = [
        mats[name] for name in ('spar', 'basalt', 'hide', 'lens', 'shard', 'char', 'hollow', 'rust')
    ]
    spar, basalt, hide, lens, shard, char, hollow, rust = parts
    x, z = BASIN
    y = BASIN_Y
    base = Batch(SOLID_PREFIX + 'Snare rig base', parts)
    # Low enough to step onto: a bomb can be set down right against the core housing.
    base.taper((x, y + 0.04, z), (6.4, 0.24, 6.4), 0.94, basalt, sides=12)
    base.taper((x, y + 0.55, z), (1.7, 1.0, 1.7), 0.78, spar, sides=8)
    for arm in range(RIG_ARMS):
        dx, dz = rig_arm(arm)
        foot = (x + dx * RIG_REACH, y - 0.4, z + dz * RIG_REACH)
        stub = (x + dx * RIG_REACH * 1.05, y + RIG_STUB, z + dz * RIG_REACH * 1.05)
        base.spar(foot, stub, 0.62, spar)
        base.taper((foot[0], y + 0.25, foot[2]), (1.5, 0.9, 1.5), 0.6, basalt, sides=7)
    # Methane tanks on the haul side, piped in to the core.
    for dz in (-2.1, 0, 2.1):
        base.taper((x + 7.6, y + 1.1, z + dz), (1.5, 2.4, 1.5), 0.9, spar, sides=10)
    base.finish()

    whole = Batch('Snare rig intact', parts)
    crown = y + 15.5
    tips = []
    for arm in range(RIG_ARMS):
        dx, dz = rig_arm(arm)

        def point(reach, height, dx=dx, dz=dz):
            return (x + dx * RIG_REACH * reach, y + height, z + dz * RIG_REACH * reach)

        chain = [
            point(1.05, RIG_STUB - 0.2),
            point(1.22, 7.4),
            point(0.92, 12.2),
            point(0.34, 15.5),
        ]
        for width, (start, end) in zip((0.52, 0.42, 0.30), pairwise(chain)):
            whole.spar(start, end, width, spar)
        tips.append(chain[-1])
        # A lens on each arm throws the light back onto the core.
        lx, ly, lz = point(0.80, 6.2)
        whole.spar(point(1.18, 6.2), (lx, ly, lz), 0.16, spar)
        whole.taper(
            (lx, ly, lz),
            (1.7, 0.26, 1.7),
            0.6,
            lens,
            sides=6,
            tilt=(math.pi / 2 - 0.35, 0, math.atan2(-dx, dz)),
        )
        whole.spar(point(0.72, 6.0), (x, y + 2.6, z), 0.05, shard)
    for reach, height, width in ((1.13, 5.0, 0.18), (1.10, 9.4, 0.16), (0.62, 13.8, 0.14)):
        ring = 16
        for index in range(ring):
            a, b = (math.tau * step / ring for step in (index, index + 1))
            r = RIG_REACH * reach
            whole.spar(
                (x + math.sin(a) * r, y + height, z + math.cos(a) * r),
                (x + math.sin(b) * r, y + height, z + math.cos(b) * r),
                width,
                spar,
            )
            if index % 2 == 0:
                # Strands of the net hang in toward the cradle.
                whole.spar(
                    (x + math.sin(a) * r, y + height, z + math.cos(a) * r),
                    (x + math.sin(a) * r * 0.5, y + height - 2.4, z + math.cos(a) * r * 0.5),
                    0.045,
                    hide,
                )
    for start, end in zip(tips, [*tips[1:], tips[0]]):
        whole.spar(start, end, 0.22, spar)
    whole.taper((x, crown + 0.9, z), (0.8, 2.2, 0.8), 0.1, shard, sides=5)
    # The core stands clear above its housing, inside a cage a player can see through.
    for arm in range(6):
        angle = math.tau * arm / 6
        dx, dz = math.sin(angle) * 0.78, math.cos(angle) * 0.78
        whole.spar((x + dx, y + 1.0, z + dz), (x + dx * 0.5, y + 3.6, z + dz * 0.5), 0.07, spar)
    whole.taper((x, y + 1.45, z), (0.5, 0.8, 0.5), 0.5, shard, sides=6)
    for dz in (-2.1, 0, 2.1):
        whole.spar((x + 7.0, y + 2.1, z + dz), (x + 4.6, y + 2.7, z + dz * 0.5), 0.16, hide)
        whole.spar((x + 4.6, y + 2.7, z + dz * 0.5), (x + 0.6, y + 0.9, z + dz * 0.1), 0.16, hide)
    intact = rig_state('Snare rig intact', whole)
    rig_glow(intact, 'Snare rig core', (x, y + 2.45, z), (0.95, 1.7, 0.95), mats['core'])

    ruin = Batch('Snare rig shattered', parts)
    for arm in range(RIG_ARMS):
        dx, dz = rig_arm(arm)
        start = (x + dx * RIG_REACH * 1.05, y + RIG_STUB - 0.2, z + dz * RIG_REACH * 1.05)
        # Each arm tore off at a different height.
        rise = (3.8, 1.3, 6.2, 2.0)[arm]
        end = (start[0] + dx * rise * 0.42, start[1] + rise, start[2] + dz * rise * 0.42)
        ruin.spar(start, end, 0.50, char)
        for _ in range(3):
            ruin.spar(
                end,
                [value + rng.uniform(-0.6, 0.6) for value in end],
                0.10,
                rust,
            )
    # Half a ring still hangs from the tallest arm.
    for index in range(6):
        a, b = (2.2 + 0.34 * step for step in (index, index + 1))
        r = RIG_REACH * 1.13
        ruin.spar(
            (x + math.sin(a) * r, y + 6.4 - index * 0.5, z + math.cos(a) * r),
            (x + math.sin(b) * r, y + 5.9 - index * 0.5, z + math.cos(b) * r),
            0.18,
            char,
        )
    # The core is gone. Its housing is split and scorched, and its crystal is everywhere.
    for index in range(6):
        angle = math.tau * index / 6 + 0.2
        dx, dz = math.sin(angle), math.cos(angle)
        reach = rng.uniform(0.9, 1.7)
        ruin.spar(
            (x + dx * 0.6, y + 1.0, z + dz * 0.6),
            (x + dx * reach, y + rng.uniform(1.4, 2.2), z + dz * reach),
            0.09,
            char,
        )
    ruin.taper((x, y + 1.07, z), (1.25, 0.10, 1.25), 0.9, hollow, sides=8)
    ruin.taper((x, y + 0.175, z), (6.6, 0.03, 6.6), 0.9, char, sides=14)
    for _ in range(46):
        angle, reach = rng.uniform(0, math.tau), rng.uniform(1.6, 11.0)
        size = rng.uniform(0.18, 0.55)
        height = y + (0.22 if reach < 3.2 else 0.05)
        ruin.taper(
            (x + math.sin(angle) * reach, height + size * 0.15, z + math.cos(angle) * reach),
            (size, size * 0.8, size),
            0.2,
            rng.choice([lens, lens, shard, char]),
            sides=5,
            tilt=(rng.uniform(-1.2, 1.2), rng.uniform(-1.2, 1.2), angle),
        )
    for _ in range(9):
        angle, reach = rng.uniform(0, math.tau), rng.uniform(5.5, 9.5)
        length = rng.uniform(0.8, 1.9)
        cx, cz = x + math.sin(angle) * reach, z + math.cos(angle) * reach
        turn = rng.uniform(0, math.tau)
        ruin.spar(
            (cx, y + 0.08, cz),
            (cx + math.sin(turn) * length, y + 0.16, cz + math.cos(turn) * length),
            0.20,
            char,
        )
    # Split tanks burned from the inside.
    for dz in (-2.1, 0, 2.1):
        ruin.taper((x + 7.6, y + 2.33, z + dz), (1.30, 0.08, 1.30), 0.8, hollow, sides=9)
        for index in range(5):
            angle = math.tau * index / 5 + dz
            dx, dy = math.sin(angle) * 0.62, math.cos(angle) * 0.62
            ruin.spar(
                (x + 7.6 + dx, y + 2.2, z + dz + dy),
                (x + 7.6 + dx * 1.7, y + 2.2 + rng.uniform(0.3, 0.9), z + dz + dy * 1.7),
                0.16,
                char,
            )
    shattered = rig_state('Snare rig shattered', ruin)
    rig_glow(
        shattered, 'Snare rig embers', (x, y + 1.15, z), (0.85, 0.24, 0.85), mats['pitch glow']
    )


def solids():
    return {obj.name for obj in bpy.context.scene.objects if ' solid ' in obj.name}


def build():
    """Build the Area and return the names its collision companion keeps."""
    mats = palette()
    terrain(mats)
    distant_peaks(mats, 'Ridge far peaks', 1134, (100, 15), (240, 300))
    pass_mouth(mats, SOLID_PREFIX, (-6.0, 0, 0), 1, 38)
    ice_cover(mats)
    camp(mats)
    material_sources(mats)
    burrow_mouth(mats)
    haul_trail(mats)
    sled_tracks(mats, surface_probe(SOLID_PREFIX + 'Fractured ice'))
    fortifications(mats)
    snare_rig(mats)
    return solids()


# Matches the `trapper_pass_entrance` mouth anchor in data/areas/catalog.area.ron.
SURFACE_PASS = (-64.4, -1.46, 481.0)


def build_pass():
    """Build the Nivalis Basin side of the pass in world coordinates."""
    mats = palette()
    pass_mouth(mats, 'Trapper pass solid ', SURFACE_PASS, -1, 11)
    # Seen from the inn's forecourt, one tall mast marks where the sleds turn off.
    solid = Batch('Trapper pass solid Turnoff mast', [mats['alloy'], mats['basalt']])
    trim = Batch('Trapper pass trim Turnoff mast', [mats[n] for n in ('alloy', 'rust', 'canvas')])
    lamp_mast(solid, trim, (-82.4, SURFACE_PASS[1], 475.2), 6.4, mats, arm=(-0.6, 0.8))
    solid.taper(
        (-82.4, SURFACE_PASS[1] + 0.2, 475.2), (1.3, 0.8, 1.3), 0.5, mats['basalt'], sides=7
    )
    solid.finish()
    trim.finish()
    return solids()
