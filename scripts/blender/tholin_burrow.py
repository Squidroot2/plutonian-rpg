"""Build the Tholin Burrow: short passages thawed through the Ridge around warm pitch vents.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y). The mouth faces the
Trapper's camp as it does outside, so the player walks north (-Z) and down:

  1. Entry passage (x = 0, z = 1.5 -> -13), with an alcove round its west corner.
  2. Vent chamber (around x = 9, z = -20), its roof held by a pitch-veined column.
  3. Crystal pocket, a dead end west of the chamber (around x = -10, z = -26).
  4. Bent passage north-east, with an alcove on the outside of the bend (x = 24, z = -31).
  5. Deep vents (around x = 13, z = -43), at the bottom.

Every alcove lies round a corner, so a Centiworm waiting in one is not seen from the way in.
"""

import math
import random
from functools import partial

import bpy
from asset_helpers import material
from carved_rock import CarvedRock, blend_headroom, near, seam
from high_ice import Batch, fixture, smoothstep

SOLID_PREFIX = 'Burrow solid '
TRIM_PREFIX = 'Burrow trim '

MOUTH_Z = 1.5
CHAMBER_Y = -1.6
DEEP_Y = -3.4

RIM = [
    # Entry passage and the alcove on its west side.
    (-2.1, MOUTH_Z),
    (-2.2, -4.0),
    (-2.0, -8.0),
    (-5.6, -8.4),
    (-7.6, -11.0),
    (-5.8, -13.8),
    (-1.6, -13.2),
    (1.6, -16.0),
    # Out west to the crystal pocket and back.
    (1.8, -19.4),
    (-3.5, -20.8),
    (-6.0, -20.6),
    (-11.0, -20.0),
    (-14.8, -24.0),
    (-14.4, -29.0),
    (-10.0, -32.0),
    (-5.2, -31.0),
    (-4.2, -26.2),
    (-3.0, -24.8),
    (2.0, -23.8),
    (3.4, -26.4),
    (6.6, -28.2),
    (11.4, -27.8),
    # The inside of the bend, and the spur that shuts off the deep vents.
    (16.0, -29.2),
    (17.4, -31.6),
    (16.4, -34.6),
    (13.4, -37.4),
    (9.0, -35.8),
    (5.2, -37.2),
    (3.8, -42.0),
    (6.0, -47.4),
    (11.5, -50.0),
    (17.6, -48.6),
    (21.0, -43.0),
    (21.2, -38.0),
    # The outside of the bend, with its alcove.
    (21.4, -34.8),
    (25.0, -34.8),
    (27.6, -31.4),
    (26.2, -27.2),
    (21.4, -29.0),
    (18.4, -25.4),
    (15.8, -21.6),
    (15.2, -17.2),
    (12.0, -14.2),
    (8.0, -13.4),
    (5.2, -11.8),
    (3.2, -8.6),
    (2.2, -4.2),
    (2.1, MOUTH_Z),
]
# The mouth's own edge, which runs from the last corner back to the first.
STRAIGHT = {RIM[-1]}
# Headroom by room: ((west, east), (north, south), metres).
HEADROOM = [
    # Low, but its mouth has to clear the 3 m probe that seats a doorway.
    ((-2, 3), (-11, 2), 4.8),
    ((-7, -4), (-13, -9), 3.5),
    ((4, 14), (-26, -16), 6.4),
    ((-4, 1), (-24, -21), 3.7),
    ((-13, -6), (-30, -22), 5.0),
    ((16, 20), (-35, -26), 3.9),
    ((23, 27), (-34, -28), 3.4),
    ((6, 20), (-48, -39), 6.6),
]
ROUTE = [(0.0, 1.0), (0.3, -7.0), (5.0, -15.5), (13.0, -24.0), (19.4, -30.4), (17.5, -38.0)]

COLUMN = (9.4, -20.6)
# Warm vents: (x, z, width), each against rock beside the outcrops players gather.
VENTS = [
    (12.6, -17.4, 1.5),
    (4.6, -25.8, 1.3),
    (7.0, -45.6, 1.7),
    (14.6, -47.8, 1.6),
    (18.9, -40.6, 1.2),
]
# Frost crystal growing from the walls: (x, z, toward, width, height).
CRYSTALS = [
    (-13.8, -26.6, (1, 0.1), 3.4, 2.5),
    (-9.6, -30.9, (0.1, 1), 2.8, 2.0),
    (19.2, -45.2, (-1, 0.7), 2.4, 2.1),
]


def palette():
    return {
        'rock': material('Burrow basalt', (0.112, 0.098, 0.108), roughness=0.84),
        'dark rock': material('Burrow deep basalt', (0.066, 0.060, 0.076), roughness=0.90),
        'worn': material('Pitch-stained floor', (0.078, 0.048, 0.042), roughness=0.50),
        'seep': material('Burrow set pitch', (0.050, 0.022, 0.018), roughness=0.26),
        'rime': material(
            'Burrow thawed rim ice', (0.130, 0.185, 0.235), metal=0.10, roughness=0.38
        ),
        'pitch': material('Burrow thawed pitch', (0.034, 0.013, 0.010), roughness=0.20),
        'pitch glow': material('Burrow warm pitch', (0.95, 0.24, 0.05), emission=2.0),
        'crystal': material(
            'Burrow frost crystal', (0.34, 0.66, 0.90), emission=0.8, roughness=0.2
        ),
        'daylight': material('Burrow mouth glow', (0.14, 0.22, 0.34), emission=0.3),
    }


PARTS = ('rock', 'dark rock', 'seep', 'rime', 'pitch', 'pitch glow', 'crystal')


def batch(name, mats):
    return Batch(name, [mats[key] for key in PARTS])


def floor(x, z):
    """Walking height: down to the chamber, then down again round the bend."""
    down = CHAMBER_Y * smoothstep(4, 15, -z)
    return down + (DEEP_Y - CHAMBER_Y) * smoothstep(27, 38, -z) * smoothstep(-3, 4, x)


ROCK = CarvedRock(
    solid_prefix=SOLID_PREFIX,
    rim=RIM,
    straight=STRAIGHT,
    seed=1150,
    floor=floor,
    headroom=partial(blend_headroom, HEADROOM),
    worn=lambda x, z: near(ROUTE, x, z) < 1.5 or vent_distance(x, z) < 2.4,
    stained=lambda x, z: 0.55 if vent_distance(x, z) < 5 else 0.16,
)


def vent_distance(x, z):
    return min(math.hypot(x - vx, z - vz) for vx, vz, _ in VENTS)


def mouth(mats):
    """Cold light behind a ring of fallen rock, where the passage opens on the Ridge."""
    rng = random.Random(1151)
    stones = batch(SOLID_PREFIX + 'Mouth stones', mats)
    for step in range(7):
        angle = math.pi * step / 6
        size = rng.uniform(1.3, 1.7)
        stones.stone(
            (math.cos(angle) * 2.3, 0.2 + math.sin(angle) * 3.3, MOUTH_Z - 0.1),
            (size, size, 1.1),
            mats[rng.choice(['rock', 'dark rock', 'rime'])],
            rng,
            (0, 0, rng.uniform(0, 3)),
        )
    stones.finish()
    glow = Batch(TRIM_PREFIX + 'Mouth glow', [mats['daylight']])
    glow.box((0, 1.6, MOUTH_Z - 0.05), (4.0, 3.2, 0.06), mats['daylight'])
    glow.finish()


def column(mats):
    """Rock left standing in the chamber, with pitch sweating down its cracks."""
    rng = random.Random(1152)
    stone = batch(SOLID_PREFIX + 'Chamber column', mats)
    veins = batch(TRIM_PREFIX + 'Column pitch', mats)
    x, z = COLUMN
    y = floor(x, z)
    for bottom, height, width, top, mat in (
        (-0.4, 2.6, 3.4, 0.62, 'dark rock'),
        (1.8, 2.4, 2.1, 1.10, 'rock'),
        (3.8, 3.4, 2.3, 1.70, 'dark rock'),
    ):
        stone.taper(
            (x, y + bottom + height / 2, z),
            (width, height, width),
            top,
            mats[mat],
            sides=7,
            tilt=(0, 0, rng.uniform(0, 1)),
        )
    for index in range(7):
        angle = math.tau * index / 7 + rng.uniform(-0.2, 0.2)
        dx, dz = math.cos(angle), math.sin(angle)
        head = rng.uniform(2.2, 3.6)
        veins.shard(
            (x + dx * 1.10, y + head, z + dz * 1.10),
            (x + dx * 1.42, y + head - rng.uniform(1.2, 2.0), z + dz * 1.42),
            rng.uniform(0.20, 0.34),
            0.5,
            mats['pitch glow'],
            sides=5,
        )
    stone.finish()
    veins.finish()


def vents(outline, mats):
    """Low crusted craters with pitch glowing inside, and set pitch run out around them."""
    rng = random.Random(1153)
    crust = batch(SOLID_PREFIX + 'Vent craters', mats)
    pitch = batch(TRIM_PREFIX + 'Vent pitch', mats)
    for x, z, width in VENTS:
        y = floor(x, z)
        crust.taper(
            (x, y + 0.14, z), (width * 1.7, 0.6, width * 1.7), 0.62, mats['dark rock'], sides=9
        )
        for index in range(6):
            angle = math.tau * index / 6 + rng.uniform(-0.3, 0.3)
            size = width * rng.uniform(0.34, 0.52)
            crust.stone(
                (x + math.cos(angle) * width * 0.62, y + 0.36, z + math.sin(angle) * width * 0.62),
                (size, size * rng.uniform(0.8, 1.3), size),
                mats[rng.choice(['rock', 'dark rock', 'seep'])],
                rng,
                (0, 0, rng.uniform(0, 3)),
            )
        pitch.taper((x, y + 0.46, z), (width * 0.95, 0.07, width * 0.95), 1, mats['pitch glow'])
        for _ in range(4):
            angle, gap = rng.uniform(0, math.tau), width * rng.uniform(0.9, 1.5)
            px, pz = x + math.cos(angle) * gap, z + math.sin(angle) * gap
            if not outline.contains(px, pz):
                continue
            pool = rng.uniform(0.7, 1.3)
            pitch.taper(
                (px, floor(px, pz) + 0.03, pz),
                (pool, 0.07, pool * 0.8),
                0.8,
                mats['pitch'],
                sides=9,
            )
        fixture(
            'Burrow pitch glow',
            (x, y + 0.52, z),
            (width * 0.5, 0.26, width * 0.5),
            mats['pitch glow'],
        )
    crust.finish()
    pitch.finish()


def drips(outline, mats):
    """Pitch hanging from the roof and ice left along it where the heat does not reach."""
    rng = random.Random(1154)
    hanging = batch(TRIM_PREFIX + 'Roof drips', mats)
    points = [point for point in outline.points if point.y < -5]
    for point in points:
        toward = min(VENTS, key=lambda vent: math.hypot(vent[0] - point.x, vent[1] - point.y))
        dx, dz = toward[0] - point.x, toward[1] - point.y
        length = math.hypot(dx, dz)
        gap = rng.uniform(0.3, 0.7)
        x, z = point.x + dx / length * gap, point.y + dz / length * gap
        if length < gap or not outline.contains(x, z):
            continue
        warm = length < 5.5
        top = floor(x, z) + 0.72 * ROCK.headroom(x, z)
        hanging.shard(
            (x, top + 0.4, z),
            (x, top - rng.uniform(0.4, 1.3), z),
            rng.uniform(0.18, 0.34),
            0.12,
            mats[rng.choice(['pitch glow', 'pitch', 'seep']) if warm else 'rime'],
            sides=5,
        )
    hanging.finish()


def crystals(mats):
    rng = random.Random(1155)
    footing = batch(SOLID_PREFIX + 'Crystal footings', mats)
    growth = batch(TRIM_PREFIX + 'Frost crystals', mats)
    for x, z, toward, width, height in CRYSTALS:
        seam(
            footing,
            growth,
            (x, floor(x, z), z),
            toward,
            mats,
            rng,
            crystal='crystal',
            glow='Burrow crystal glow',
            width=width,
            height=height,
        )
    footing.finish()
    growth.finish()


def build():
    """Build the Area and return the names its collision companion keeps."""
    mats = palette()
    outline = ROCK.build(mats)
    mouth(mats)
    column(mats)
    vents(outline, mats)
    drips(outline, mats)
    crystals(mats)
    return {obj.name for obj in bpy.context.scene.objects if ' solid ' in obj.name}
