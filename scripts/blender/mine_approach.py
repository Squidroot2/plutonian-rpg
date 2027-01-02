"""Build the outer shelf beyond Clara Abbey and the two ways into the Methane Mine.

Local coordinates are Clara Abbey's own; `clara_abbey.py` joins this shelf to its terrain.
The trek leaves the Fellow's trail north of the Clan hunting camp and runs east:

  1. Open shelf (x = 66..210), wide enough to lose the way; the sled ruts come and go.
  2. The mine bowl (around x = 300, z = 214, y = 2) under work lamps, with the main adit.
  3. A gully south of the bowl (x = 246..314, z = 256..268), behind a spur of ice,
     which climbs to the old side shaft.
"""

import math
import random
from itertools import pairwise

from high_ice import Batch, fixture, nearest_on, smoothstep
from methane_mine import canister, crate, gear_batch, ore_cart, rails, seam, work_lamp

SOLID_PREFIX = 'Abbey solid '
TRIM_PREFIX = 'Abbey trim '

MINE_TRAIL = [
    (60, 210, 7.7),
    (78, 210, 7.4),
    (100, 200, 6.6),
    (124, 180, 6.0),
    (152, 172, 5.4),
    (178, 186, 4.8),
    (196, 212, 4.2),
    (218, 234, 3.6),
    (246, 236, 3.0),
    (272, 222, 2.4),
    (296, 214, 2.0),
    (326, 212, 2.0),
]
GULLY = [
    (240, 240, 3.1),
    (256, 255, 3.9),
    (272, 267, 5.0),
    (290, 272, 6.1),
    (304, 268, 6.5),
    (318, 268, 6.5),
]
ADIT = (324.0, 212.0)
ADIT_Y = 2.0
SHAFT = (314.0, 268.0)
SHAFT_Y = 6.5

# The stretch of the abbey's rim that opens onto this shelf: out along the south side and
# back along the north, between the abbey rim's (66.5, 218) and (69.5, 192.5).
RIM = [
    (82, 222),
    (108, 213),
    (129, 198),
    (150, 192),
    (166, 200),
    (184, 224),
    (207, 250),
    (226, 255),
    (244, 257),
    (256, 267),
    (270, 279),
    (290, 282),
    (306, 279),
    (314, 274),
    (314, 262),
    (306, 259),
    (292, 263),
    (278, 257),
    (268, 248),
    (260, 241),
    (272, 239),
    (287, 238),
    (304, 236),
    (316, 229),
    (324, 220),
    (324, 204),
    (316, 196),
    (302, 191),
    (286, 193),
    (272, 203),
    (256, 212),
    (243, 221),
    (224, 220),
    (207, 201),
    (192, 173),
    (173, 155),
    (152, 152),
    (122, 161),
    (94, 186),
    (78, 195),
]
# Rim corners whose following edge is a worked face behind an entrance.
HEADWALLS = {(314, 274), (324, 220)}
# (x, z, spread, height)
MASSIFS = [
    (346, 212, 22, 27),
    (338, 272, 19, 24),
    (290, 250, 10, 9),
    (300, 162, 25, 22),
    (232, 186, 20, 17),
    (150, 222, 20, 19),
    (102, 238, 17, 14),
    (116, 136, 24, 18),
    (226, 284, 25, 23),
    (292, 312, 24, 22),
]
# Where sleds still show; the gaps are drifted over.
RUT_GAPS = ((34, 48), (82, 104), (138, 152))


def shelf_height(x, z):
    """Walking height of the shelf, bowl and gully."""
    total = weights = 0
    for path in (MINE_TRAIL, GULLY):
        for pair in pairwise(path):
            distance, height = nearest_on(pair, x, z)
            weight = 1 / (distance * distance + 2) ** 2
            total += weight * height
            weights += weight
    return total / weights


def join(x, height, shelf):
    """Blend the abbey's own ground into the shelf across the opening in its rim."""
    return height + (shelf - height) * smoothstep(66, 84, x)


def trail_distance(x, z):
    return nearest_on(MINE_TRAIL, x, z)[0] if x > 72 else math.inf


def along(path, step):
    """Evenly spaced (walked, x, z, along x, along z) samples of a path."""
    walked = 0.0
    for (ax, az, _), (bx, bz, _) in pairwise(path):
        length = math.hypot(bx - ax, bz - az)
        ux, uz = (bx - ax) / length, (bz - az) / length
        count = max(round(length / step), 1)
        for index in range(count):
            due = length * index / count
            yield walked + due, ax + ux * due, az + uz * due, ux, uz
        walked += length


def sled_ruts(mats, ground):
    """Twin runner grooves that come and go, and ice dropped off the loads beside them."""
    ruts = Batch(TRIM_PREFIX + 'Mine sled ruts', [mats['shadow ice']])
    samples = [spot for spot in along(MINE_TRAIL, 1.25) if 8 < spot[0] and spot[1] < 300]
    for (walked, ax, az, ux, uz), (_, bx, bz, vx, vz) in pairwise(samples):
        if any(low < walked < high for low, high in RUT_GAPS):
            continue
        for side in (-0.66, 0.66):
            start, end = (ax + uz * side, az - ux * side), (bx + vz * side, bz - vx * side)
            ruts.spar(
                (start[0], ground(*start) - 0.05, start[1]),
                (end[0], ground(*end) - 0.05, end[1]),
                0.17,
                mats['shadow ice'],
            )
    ruts.finish()

    rng = random.Random(212)
    spoil = gear_batch(SOLID_PREFIX + 'Mine tailings', mats)
    chips = gear_batch(TRIM_PREFIX + 'Mine tailings chips', mats)

    def heap(x, z, size, count):
        for index in range(count):
            angle, out = rng.uniform(0, math.tau), size * 0.75 * math.sqrt(index / count)
            px, pz = x + math.sin(angle) * out, z + math.cos(angle) * out
            lump = size * rng.uniform(0.5, 0.8) * (1 - 0.45 * index / count)
            spoil.stone(
                (px, ground(px, pz) + lump * 0.22, pz),
                (lump * 1.2, lump, lump * 1.1),
                rng.choice([mats['seep'], mats['rime'], mats['dark rock']]),
                rng,
                (0, 0, rng.uniform(0, 3)),
            )
        for _ in range(count * 2):
            angle, out = rng.uniform(0, math.tau), size * rng.uniform(0.9, 1.6)
            px, pz = x + math.sin(angle) * out, z + math.cos(angle) * out
            bit = rng.uniform(0.12, 0.30)
            chips.stone(
                (px, ground(px, pz) + bit * 0.2, pz),
                (bit, bit * 0.6, bit),
                mats['methane'] if rng.random() < 0.12 else mats['rime'],
                rng,
            )

    # Spilled loads bridge the drifted gaps, so each one is in sight of the next.
    side = 1
    for walked, x, z, ux, uz in along(MINE_TRAIL, 19.0):
        if 20 < walked < 225:
            heap(x + uz * 3.4 * side, z - ux * 3.4 * side, 1.35, 6)
            side = -side
    for x, z, size, count in (
        (262, 217, 3.0, 12),
        (283, 199, 4.2, 18),
        (292, 197, 3.4, 14),
        (303, 231, 3.6, 15),
        (311, 228, 2.8, 11),
    ):
        heap(x, z, size, count)
    spoil.finish()
    chips.finish()


def sled(solid, trim, at, turn, mats, rng, *, loaded=True):
    """A Clan ice sled, its runners along `turn`."""
    x, y, z = at
    cos, sin = math.cos(turn), math.sin(turn)

    def place(ahead, across, rise):
        return x + ahead * cos + across * sin, y + rise, z - ahead * sin + across * cos

    for across in (-0.66, 0.66):
        solid.spar(place(-1.9, across, 0.10), place(1.6, across, 0.10), 0.15, mats['spar'])
        solid.spar(place(1.6, across, 0.10), place(2.2, across, 0.62), 0.13, mats['spar'])
    solid.box((x, y + 0.46, z), (3.3, 0.14, 1.5), mats['alloy'], (0, 0, turn))
    for ahead in (-1.5, 1.4):
        for across in (-0.68, 0.68):
            solid.spar(place(ahead, across, 0.4), place(ahead, across, 1.15), 0.09, mats['spar'])
    if loaded:
        for ahead in (-1.0, 0.0, 0.95):
            px, py, pz = place(ahead, rng.uniform(-0.1, 0.1), 0.53)
            solid.stone((px, py + 0.38, pz), (0.98, 0.86, 1.15), mats['seep'], rng, (0, 0, ahead))
        trim.box(place(0, 0, 1.28), (2.5, 0.06, 1.0), mats['hide'], (0.05, 0.03, turn))


def mast(solid, trim, at, height, toward, mats):
    """A tall work lamp that reads from far down the shelf."""
    x, y, z = at
    solid.taper((x, y + 0.2, z), (1.1, 0.6, 1.1), 0.6, mats['dark rock'], sides=6)
    solid.spar((x, y - 0.3, z), (x, y + height, z), 0.20, mats['spar'])
    tip = (x + toward[0], y + height - 0.1, z + toward[1])
    trim.spar((x, y + height - 0.1, z), tip, 0.11, mats['spar'])
    work_lamp(trim, (tip[0], tip[1] - 0.55, tip[2]), mats, size=0.5)


def entrance(solid, at, half, height, mats, *, lean=0.0):
    """A framed opening in a headwall, facing west, with darkness behind it."""
    x, y, z = at
    for side in (-1, 1):
        solid.block(
            (x - 0.3, y + height / 2 - 0.2, z + side * (half + 0.7)),
            (2.6, height + 0.6, 1.5),
            (0.72, 0.72),
            mats['ceramic'],
            (0, 0, side * lean),
        )
    solid.box(
        (x - 0.2, y + height + 0.35, z), (2.5, 1.0, half * 2 + 3.4), mats['alloy'], (lean, 0, 0)
    )
    solid.box((x + 1.0, y + height / 2, z), (0.5, height + 1.2, half * 2 + 2.4), mats['dark rock'])
    hollow = Batch(f'{TRIM_PREFIX}Mine entrance hollow', [mats['hollow']])
    hollow.box(
        (x + 0.70, y + height / 2 - 0.3, z),
        (0.08, height + 0.6, half * 2 + 0.1),
        mats['hollow'],
    )
    hollow.finish()


def main_adit(mats, ground):
    rng = random.Random(324)
    solid = gear_batch(SOLID_PREFIX + 'Mine adit', mats)
    trim = gear_batch(TRIM_PREFIX + 'Mine adit', mats)
    x, z = ADIT
    entrance(solid, (x - 0.6, ADIT_Y, z), 2.7, 4.5, mats)
    # A gantry over the opening carries the lamps seen from across the shelf.
    for side in (-1, 1):
        foot = (x - 3.0, ADIT_Y - 0.3, z + side * 6.6)
        head = (x - 2.0, ADIT_Y + 15.0, z + side * 3.2)
        solid.spar(foot, head, 0.42, mats['spar'])
        solid.spar(
            (x - 2.55, ADIT_Y + 7.2, z - 4.95),
            (x - 2.55, ADIT_Y + 7.2, z + 4.95),
            0.24,
            mats['spar'],
        )
        fixture(
            'Mine work lamp',
            (x - 2.6, ADIT_Y + 14.2, z + side * 2.6),
            (0.8, 0.9, 0.8),
            mats['amber'],
        )
    solid.spar(
        (x - 2.0, ADIT_Y + 15.0, z - 4.2), (x - 2.0, ADIT_Y + 15.0, z + 4.2), 0.40, mats['spar']
    )
    for side in (-1, 1):
        trim.box((x - 2.3, ADIT_Y + 5.3, z + side * 1.5), (0.5, 0.08, 0.08), mats['alloy'])
        work_lamp(trim, (x - 2.5, ADIT_Y + 4.75, z + side * 1.5), mats, size=0.42)

    dock = [(303.0, 210.0), (312.0, 211.6), (x - 0.4, z)]
    rails(trim, dock, ground, mats)
    ore_cart(solid, trim, (305.4, ground(305.4, 210.4), 210.4), -0.18, mats, rng)
    sled(solid, trim, (297.6, ground(297.6, 206.6), 206.6), 0.25, mats, rng)
    sled(solid, trim, (304.2, ground(304.2, 203.0), 203.0), 0.1, mats, rng, loaded=False)
    for cx, cz, size, turn in (
        (318.6, 202.6, 1.2, 0.2),
        (317.0, 201.8, 1.0, 0.6),
        (318.2, 222.0, 1.2, -0.3),
        (288.4, 229.6, 1.1, 0.5),
    ):
        crate(solid, (cx, ground(cx, cz), cz), size, mats, turn)
    for cx, cz in ((319.6, 204.2), (320.0, 219.8), (319.2, 220.6)):
        canister(solid, (cx, ground(cx, cz), cz), 1.35, mats)
    for mx, mz, height, toward in (
        (275.0, 231.5, 6.2, (-0.9, -0.3)),
        (289.0, 205.0, 5.4, (0.7, 0.6)),
        (313.0, 221.5, 5.4, (-0.4, -0.9)),
    ):
        mast(solid, trim, (mx, ground(mx, mz), mz), height, toward, mats)

    # The watchpost: hides on spars, looking west down the haul road.
    wx, wz = 285.0, 227.0
    for part in (-1, 0, 1):
        pz = wz + part * 1.6
        solid.box(
            (wx + 1.5, ground(wx, pz) + 1.2, pz),
            (0.16, 2.7, 1.66),
            mats['hide'],
            (0, 0.22, part * 0.1),
        )
    for part in (-1.5, 1.5):
        pz = wz + part * 1.6
        solid.spar(
            (wx + 1.9, ground(wx, pz) - 0.2, pz),
            (wx + 1.0, ground(wx, pz) + 3.3, pz),
            0.14,
            mats['spar'],
        )
    solid.taper(
        (wx - 1.4, ground(wx - 1.4, wz) + 0.35, wz), (0.95, 0.7, 0.95), 1.25, mats['ceramic']
    )
    trim.taper((wx - 1.4, ground(wx - 1.4, wz) + 0.72, wz), (0.9, 0.08, 0.9), 0.9, mats['ember'])
    solid.finish()
    trim.finish()


def side_shaft(mats, ground):
    """The older way in: no ruts, no lamps, only weathered spoil and a pale seam."""
    rng = random.Random(266)
    solid = gear_batch(SOLID_PREFIX + 'Mine side shaft', mats)
    trim = gear_batch(TRIM_PREFIX + 'Mine side shaft', mats)
    x, z = SHAFT
    entrance(solid, (x - 0.5, SHAFT_Y, z), 1.35, 2.9, mats, lean=0.07)
    for sx, sz, size in (
        (311.6, 272.4, 1.9),
        (310.2, 273.8, 1.2),
        (312.0, 263.9, 1.5),
        (308.6, 262.6, 0.9),
    ):
        solid.stone(
            (sx, ground(sx, sz) + size * 0.25, sz),
            (size * 1.2, size, size),
            rng.choice([mats['rime'], mats['seep']]),
            rng,
            (0, 0, rng.uniform(0, 3)),
        )
    seam(
        solid,
        trim,
        (301.0, ground(301.0, 278.4), 278.4),
        (0.3, -1),
        mats,
        rng,
        width=2.6,
        height=1.9,
    )
    # A dead lamp on a leaning post where the gully begins to climb.
    for px, pz, lean in ((272.0, 273.5, 0.6), (293.5, 266.5, -0.5)):
        y = ground(px, pz)
        solid.spar((px, y - 0.3, pz), (px + lean, y + 2.5, pz), 0.17, mats['ceramic'])
        trim.box((px + lean, y + 2.3, pz - 0.3), (0.24, 0.34, 0.24), mats['dark rock'])
    # Ice slabs screen the mouth of the gully from the haul road.
    for sx, sz, height, turn in (
        (254.5, 248.0, 5.2, 0.3),
        (257.6, 244.6, 4.2, 0.9),
        (251.0, 250.6, 3.6, -0.2),
    ):
        solid.block(
            (sx, ground(sx, sz) + height / 2 - 0.5, sz),
            (3.2, height, 2.0),
            (0.45, 0.55),
            mats['seep'],
            (rng.uniform(-0.1, 0.1), 0.12, turn),
        )
    solid.finish()
    trim.finish()


def build(mats, ground):
    sled_ruts(mats, ground)
    main_adit(mats, ground)
    side_shaft(mats, ground)
