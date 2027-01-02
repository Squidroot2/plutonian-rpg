"""Build the Methane Mine interior and the working gear it shares with its approach.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y). The mine lies as it does under
the ridge outside, so both entrances face west and the workings run east (+X):

  1. Main adit and haulage tunnel (x = -1..38, z = 0, y = 0 -> -4).
  2. Extraction cavern (around x = 57, z = 8, y = -4) with a raised ledge on its east side.
  3. Bunkhouse, through a doorway in the cavern's north wall (around x = 55, z = -21).
  4. Flanking passage, south from the cavern and west around a corner (x = 36..58, z = 30..52).
  5. The miners' holding gallery at its far end (around x = 23, z = 51).
  6. Side shaft, climbing west from the gallery (x = 12..-13, z = 54, y = -4 -> 2.5).

One outline holds every room, so the rock has no seams between them. The corner in the
passage keeps the gallery out of sight of the cavern floor.
"""

import math
import random
from itertools import pairwise

import bpy
from asset_helpers import material
from high_ice import Batch, Outline, fixture, sample_rim, smoothstep
from mathutils import Vector
from mathutils.geometry import delaunay_2d_cdt

SOLID_PREFIX = 'Mine solid '
TRIM_PREFIX = 'Mine trim '

DEEP_Y = -4.0
SHAFT_Y = 2.5
LEDGE_RISE = 1.4

HAULAGE = [(-1.5, 0.0), (8.0, -0.2), (18.0, -1.9), (28.0, -0.5), (38.0, 1.4)]
DRIFT = [(-13.0, 54.0), (-2.0, 53.0), (12.0, 51.0)]
# The checkpoint cot, matching `methane_mine_bed` in data/areas/catalog.area.ron.
COT = (59.4, -23.6)

# The rock outline, in order around every room.
RIM = [
    (-1.5, -3.5),
    (8, -3.9),
    (18, -5.7),
    (28, -4.3),
    (36.5, -3.4),
    (40, -8),
    (47, -11.5),
    (53, -12.2),
    (53, -15.6),
    (47.4, -15.8),
    (47.2, -26),
    (62.2, -26),
    (62, -15.8),
    (56.6, -15.6),
    (56.6, -12.4),
    (65, -11.5),
    (72.5, -7),
    (76.5, 2),
    (77, 14),
    (73.5, 23),
    (66.5, 28.5),
    (58, 30.4),
    (58.4, 42),
    (57.8, 51.8),
    (46, 52.4),
    (36, 51.8),
    (34.5, 56.5),
    (28, 59.5),
    (17, 59),
    (12.2, 55),
    (11.6, 53.1),
    (-2, 55),
    (-13, 56),
    (-13, 52),
    (-2, 51),
    (11.4, 49),
    (13, 45),
    (20, 42),
    (30, 42.5),
    (34.5, 45),
    (36, 48),
    (46, 48.6),
    (54, 47.8),
    (54.2, 42),
    (53.8, 30.6),
    (46.5, 29),
    (40, 23.5),
    (37.5, 13),
    (36.5, 5.6),
    (28, 3.5),
    (18, 1.9),
    (8, 3.5),
    (-1.5, 3.5),
]
# Worked faces: doorways, the two mouths, and the bunkhouse walls.
STRAIGHT = {
    (-1.5, 3.5),
    (53, -12.2),
    (53, -15.6),
    (47.4, -15.8),
    (47.2, -26),
    (62.2, -26),
    (62, -15.8),
    (56.6, -15.6),
    (-13, 56),
}
# Headroom by room: ((west, east), (north, south), metres).
HEADROOM = [
    ((-2, 35), (-6, 4), 5.2),
    ((44, 70), (-6, 23), 11.5),
    ((47, 62), (-26, -15), 4.6),
    ((53, 57), (-15, -13), 3.4),
    ((54, 58), (34, 52), 4.0),
    ((38, 54), (48, 52), 4.0),
    ((15, 33), (45, 57), 5.2),
    # Low, but its mouth has to clear the 3 m probe that seats a doorway.
    ((-13, 10), (50, 56), 4.7),
]
PILLARS = [(49.0, -1.5, 1.7), (48.5, 17.0, 1.9), (62.0, 19.5, 1.6), (63.5, -1.0, 1.8)]


def palette():
    """Shared with the approach outside, which adds its own ice."""
    return {
        'rock': material('Mine basalt', (0.118, 0.120, 0.138), roughness=0.84),
        'dark rock': material('Mine deep basalt', (0.078, 0.082, 0.102), roughness=0.90),
        'seep': material('Mine seep ice', (0.060, 0.098, 0.140), metal=0.12, roughness=0.42),
        'rime': material('Mine rime', (0.180, 0.235, 0.290), roughness=0.86),
        'worn': material('Mine worn floor', (0.150, 0.148, 0.156), roughness=0.72),
        'methane': material('Mine methane seam', (0.30, 0.78, 0.66), emission=0.9, roughness=0.22),
        'alloy': material('Mine alloy', (0.200, 0.215, 0.235), metal=0.60, roughness=0.42),
        'rust': material('Mine worn plate', (0.235, 0.135, 0.090), metal=0.35, roughness=0.66),
        'ceramic': material('Mine fired ceramic', (0.200, 0.160, 0.142), roughness=0.78),
        'canvas': material('Mine canvas', (0.215, 0.195, 0.160), roughness=0.94),
        'quilt': material('Mine quilt', (0.135, 0.175, 0.190), roughness=0.94),
        'hide': material('Clan hide', (0.060, 0.048, 0.060), roughness=0.90),
        'spar': material('Clan spar', (0.090, 0.092, 0.112), metal=0.45, roughness=0.42),
        'amber': material('Mine work amber', (1.0, 0.56, 0.20), emission=3.2),
        'ember': material('Mine stove ember', (1.0, 0.34, 0.12), emission=2.2),
        'daylight': material('Mine mouth glow', (0.16, 0.26, 0.42), emission=0.55),
        'hollow': material('Mine hollow', (0.004, 0.006, 0.011), roughness=1.0),
    }


GEAR = (
    'rock',
    'dark rock',
    'seep',
    'rime',
    'methane',
    'alloy',
    'rust',
    'ceramic',
    'canvas',
    'quilt',
    'hide',
    'spar',
    'amber',
    'ember',
)


def gear_batch(name, mats):
    return Batch(name, [mats[key] for key in GEAR])


def floor(x, z):
    """Walking height of the workings."""
    if z > 40:
        return SHAFT_Y + (DEEP_Y - SHAFT_Y) * smoothstep(-9, 13, x)
    deep = DEEP_Y * smoothstep(5, 35, x)
    ledge = smoothstep(64.5, 69.5, x) * (1 - smoothstep(4, 9, abs(z - 7) - 3))
    return deep + LEDGE_RISE * ledge


def headroom(x, z):
    """Distance from floor to roof away from the walls, blended between rooms."""
    total = weights = 0
    for (west, east), (north, south), height in HEADROOM:
        gap = math.hypot(max(west - x, 0, x - east), max(north - z, 0, z - south))
        weight = 1 / (gap * gap + 0.4) ** 2
        total += weight * height
        weights += weight
    return total / weights


def near(path, x, z):
    """Distance to a flat path."""
    best = math.inf
    for (ax, az), (bx, bz) in pairwise(path):
        dx, dz = bx - ax, bz - az
        t = min(max(((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz), 0), 1)
        best = min(best, math.hypot(x - ax - dx * t, z - az - dz * t))
    return best


def sheet(name, mats, keys, verts, faces, *, upward):
    """Link one triangulated sheet facing into the room."""
    data = bpy.data.meshes.new(name)
    data.from_pydata([(x, -z, y) for x, y, z in verts], [], [face for face, _ in faces])
    for key in keys:
        data.materials.append(mats[key])
    for polygon, (_, key) in zip(data.polygons, faces):
        polygon.material_index = keys.index(key)
    if upward is not None:
        for polygon in data.polygons:
            if (polygon.normal.z > 0) != upward:
                polygon.flip()
    data.update()
    bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, data))


def spread(outline, spacing, margin, rng):
    """Scatter points inside the outline, clear of its edge."""
    xs, zs = ([point[axis] for point in outline.points] for axis in (0, 1))
    left, near_z = min(xs), min(zs)
    for column in range(int((max(xs) - left) / spacing) + 1):
        for row in range(int((max(zs) - near_z) / spacing) + 1):
            x = left + (column + rng.uniform(0.2, 0.8)) * spacing
            z = near_z + (row + rng.uniform(0.2, 0.8)) * spacing
            if outline.contains(x, z) and outline.distance(x, z) > margin:
                yield Vector((x, z))


def fill(outline, points):
    """Triangulate points inside the outline, whose own points come first."""
    count = len(outline.points)
    edges = [(index, (index + 1) % count) for index in range(count)]
    verts, _, faces, origins, _, _ = delaunay_2d_cdt(points, edges, [], 0, 0.0001)
    if not all(origins):
        raise RuntimeError('The mine outline crosses itself')
    for face in faces:
        x, z = (sum(verts[index][axis] for index in face) / 3 for axis in (0, 1))
        if outline.contains(x, z):
            yield [origins[index][0] for index in face], x, z


def workings(mats):
    """Floor, walls and roof as three sheets that share the outline's points."""
    rng = random.Random(1112)
    outline = Outline(sample_rim(RIM, STRAIGHT, rng))
    rim = outline.points
    count = len(rim)

    ground = [*rim, *spread(outline, 2.1, 0.8, rng)]
    faces = []
    for face, x, z in fill(outline, ground):
        worn = near(HAULAGE, x, z) < 1.9 or math.hypot(x - 57, z - 8) < 6
        faces.append((face, 'worn' if worn else rng.choice(['rock', 'rock', 'dark rock'])))
    sheet(
        SOLID_PREFIX + 'Rock floor',
        mats,
        ('rock', 'dark rock', 'worn'),
        [(p.x, floor(p.x, p.y), p.y) for p in ground],
        faces,
        upward=True,
    )

    def springing(point):
        return floor(point.x, point.y) + 0.68 * headroom(point.x, point.y)

    roof = [*rim, *spread(outline, 2.9, 1.0, rng)]
    heights = [springing(point) for point in rim]
    for point in roof[count:]:
        arch = 0.68 + 0.32 * smoothstep(0, 4.5, outline.distance(point.x, point.y))
        rough = rng.uniform(-0.05, 0.03)
        heights.append(floor(point.x, point.y) + (arch + rough) * headroom(point.x, point.y))
    sheet(
        SOLID_PREFIX + 'Rock roof',
        mats,
        ('rock', 'dark rock'),
        [(p.x, y, p.y) for p, y in zip(roof, heights)],
        [
            (face, rng.choice(['dark rock', 'dark rock', 'rock']))
            for face, _, _ in fill(outline, roof)
        ],
        upward=False,
    )

    # Walls lean back at chest height, and every quad splits into two facets.
    levels = ((0.0, 0.0), (0.34, 0.45), (0.70, 0.40), (1.0, 0.0))
    verts, outward = [], []
    for index, point in enumerate(rim):
        incoming = (point - rim[index - 1]).normalized()
        outgoing = (rim[(index + 1) % count] - point).normalized()
        normal = Vector((incoming.y + outgoing.y, -incoming.x - outgoing.x)).normalized()
        if outline.contains(*(point + normal * 0.05)):
            normal = -normal
        outward.append(normal)
        low, high = floor(point.x, point.y), springing(point)
        for along, lean in levels:
            fixed = lean == 0
            out = 0 if fixed else lean + rng.uniform(-0.25, 0.25)
            lift = 0 if fixed else rng.uniform(-0.07, 0.07)
            at = point + normal * out
            verts.append((at.x, low + (high - low) * (along + lift), at.y))
    faces = []
    for index in range(count):
        after = (index + 1) % count
        middle = (rim[index] + rim[after]) / 2
        cold = 0.55 if middle.y > 40 and middle.x < 10 else 0.12
        for level in range(len(levels) - 1):
            a, b = index * 4 + level, after * 4 + level
            quad = (a, b, b + 1, a + 1)
            split = ((0, 1, 2), (0, 2, 3)) if (index + level) % 2 else ((0, 1, 3), (1, 2, 3))
            for corners in split:
                face = [quad[corner] for corner in corners]
                p, q, r = (Vector(verts[corner]) for corner in face)
                normal = (q - p).cross(r - p)
                # `sheet` turns the axes without mirroring them, so wind toward the room here.
                if Vector((normal.x, normal.z)).dot(outward[index] + outward[after]) > 0:
                    face.reverse()
                mat = (
                    rng.choice(['seep', 'rime'])
                    if rng.random() < cold
                    else rng.choice(['rock', 'rock', 'dark rock'])
                )
                faces.append((face, mat))
    sheet(
        SOLID_PREFIX + 'Rock walls',
        mats,
        ('rock', 'dark rock', 'seep', 'rime'),
        verts,
        faces,
        upward=None,
    )
    return outline


def seam(solid, veins, at, toward, mats, rng, *, width=3.0, height=2.6, count=8):
    """Broken rock under leaning methane crystal, growing out of a wall along `toward`."""
    x, y, z = at
    length = math.hypot(*toward)
    dx, dz = toward[0] / length, toward[1] / length
    for index in range(4):
        along = (index / 3 - 0.5) * width
        size = rng.uniform(1.0, 1.6)
        solid.stone(
            (x - dz * along, y + size * 0.25, z + dx * along),
            (size * 1.1, size, size * 1.1),
            rng.choice([mats['dark rock'], mats['rock'], mats['seep']]),
            rng,
            (0, 0, rng.uniform(0, 3)),
        )
    for index in range(count):
        along = ((index + rng.uniform(0.2, 0.8)) / count - 0.5) * width
        foot = (x - dz * along, y + rng.uniform(0.2, 0.9), z + dx * along)
        rise, reach = height * rng.uniform(0.45, 1.0), rng.uniform(0.3, 1.1)
        side = rng.uniform(-0.5, 0.5)
        veins.shard(
            foot,
            (foot[0] + dx * reach - dz * side, foot[1] + rise, foot[2] + dz * reach + dx * side),
            rng.uniform(0.28, 0.52),
            0.12,
            mats['methane'],
        )
    fixture(
        'Mine seam glow',
        (x + dx * 1.2, y + height * 0.55, z + dz * 1.2),
        (0.16, 0.34, 0.16),
        mats['methane'],
    )


def work_lamp(batch, at, mats, *, size=0.34):
    """A caged amber lamp hung under `at`."""
    x, y, z = at
    batch.box((x, y + size * 0.72, z), (size * 1.3, 0.07, size * 1.3), mats['alloy'])
    for side in (-1, 1):
        batch.box((x + side * size * 0.6, y, z), (0.04, size * 1.5, 0.04), mats['alloy'])
    fixture('Mine work lamp', (x, y, z), (size, size * 1.15, size), mats['amber'])


def crate(batch, at, size, mats, turn=0.0):
    x, y, z = at
    batch.box((x, y + size / 2, z), (size * 1.2, size, size), mats['ceramic'], (0, 0, turn))
    for rise in (0.18, 0.82):
        batch.box(
            (x, y + size * rise, z),
            (size * 1.24, size * 0.09, size * 1.04),
            mats['alloy'],
            (0, 0, turn),
        )


def canister(batch, at, height, mats):
    """A banded methane cell."""
    x, y, z = at
    batch.taper((x, y + height / 2, z), (height * 0.5, height, height * 0.5), 0.9, mats['rust'])
    for rise in (0.22, 0.74):
        batch.taper(
            (x, y + height * rise, z),
            (height * 0.55, height * 0.08, height * 0.55),
            1,
            mats['alloy'],
        )
    batch.taper((x, y + height * 1.05, z), (height * 0.18, 0.14, height * 0.18), 1, mats['alloy'])


def ore_cart(solid, trim, at, turn, mats, rng, *, loaded=True):
    """A hauling cart as long as its `turn` direction points."""
    x, y, z = at
    cos, sin = math.cos(turn), math.sin(turn)

    def place(along, across):
        return x + along * cos + across * sin, z - along * sin + across * cos

    solid.box((x, y + 0.46, z), (2.1, 0.16, 1.1), mats['alloy'], (0, 0, turn))
    # A tapered body needs its wider face upward, so it is built upside down.
    solid.block((x, y + 0.98, z), (1.7, 0.96, 0.95), (1.18, 1.25), mats['rust'], (0, 0, turn))
    for along in (-0.7, 0.7):
        for across in (-0.56, 0.56):
            px, pz = place(along, across)
            trim.taper(
                (px, y + 0.25, pz),
                (0.5, 0.14, 0.5),
                1,
                mats['spar'],
                sides=10,
                tilt=(math.pi / 2, 0, turn),
            )
    if loaded:
        for _ in range(7):
            px, pz = place(rng.uniform(-0.7, 0.7), rng.uniform(-0.35, 0.35))
            size = rng.uniform(0.35, 0.6)
            trim.stone(
                (px, y + 1.5, pz),
                (size, size * 0.8, size),
                mats['methane'] if rng.random() < 0.3 else rng.choice([mats['seep'], mats['rime']]),
                rng,
            )


def rails(trim, path, height, mats):
    """Twin rails on cross ties, laid just proud of the floor."""
    for (ax, az), (bx, bz) in pairwise(path):
        length = math.hypot(bx - ax, bz - az)
        ux, uz = (bx - ax) / length, (bz - az) / length
        count = max(round(length / 1.3), 1)
        spots = [
            (ax + ux * length * i / count, az + uz * length * i / count) for i in range(count + 1)
        ]
        for side in (-0.55, 0.55):
            line = [(px + uz * side, pz - ux * side) for px, pz in spots]
            for (px, pz), (qx, qz) in pairwise(line):
                trim.spar(
                    (px, height(px, pz) + 0.07, pz),
                    (qx, height(qx, qz) + 0.07, qz),
                    0.08,
                    mats['alloy'],
                )
        for px, pz in spots[:-1]:
            trim.box(
                (px, height(px, pz) + 0.02, pz),
                (0.22, 0.05, 1.6),
                mats['dark rock'],
                (0, 0, math.atan2(-uz, ux)),
            )


def frame(solid, at, across, half, height, mats, *, lean=0.0):
    """Two fired-ceramic legs and an alloy header standing across a tunnel."""
    x, y, z = at
    ax, az = across
    feet = [(x + ax * half * side, z + az * half * side) for side in (-1, 1)]
    tops = [
        (px - ax * side * 0.22 + lean, pz - az * side * 0.22)
        for side, (px, pz) in zip((-1, 1), feet)
    ]
    for (px, pz), (qx, qz) in zip(feet, tops):
        solid.spar((px, y - 0.3, pz), (qx, y + height, qz), 0.36, mats['ceramic'])
    solid.spar(
        (tops[0][0] - ax * 0.4, y + height, tops[0][1] - az * 0.4),
        (tops[1][0] + ax * 0.4, y + height, tops[1][1] + az * 0.4),
        0.34,
        mats['alloy'],
    )


def reach(outline, x, z, dx, dz):
    """Distance from a point inside the outline to its wall."""
    distance = 0.0
    while outline.contains(x + dx * distance, z + dz * distance):
        distance += 0.05
    return distance


def framed_tunnel(outline, solid, trim, path, spacing, height, mats, rng, *, lit, lean=0.0):
    """Stand frames across a tunnel, with a lamp under every `lit`-th header."""
    walked, due, index = 0.0, spacing * 0.5, 0
    for (ax, az), (bx, bz) in pairwise(path):
        length = math.hypot(bx - ax, bz - az)
        ux, uz = (bx - ax) / length, (bz - az) / length
        while due <= walked + length:
            x, z = ax + ux * (due - walked), az + uz * (due - walked)
            left, right = reach(outline, x, z, uz, -ux), reach(outline, x, z, -uz, ux)
            shift = (right - left) / 2
            cx, cz = x - uz * shift, z + ux * shift
            y = floor(cx, cz)
            frame(
                solid,
                (cx, y, cz),
                (-uz, ux),
                (left + right) / 2 - 0.12,
                height,
                mats,
                lean=rng.uniform(-lean, lean),
            )
            if lit and index % lit == 0:
                hang = 0.9 if index % (2 * lit) else -0.9
                trim.box(
                    (cx - uz * hang, y + height - 0.24, cz + ux * hang),
                    (0.05, 0.34, 0.05),
                    mats['alloy'],
                )
                work_lamp(trim, (cx - uz * hang, y + height - 0.66, cz + ux * hang), mats)
            due += spacing
            index += 1
        walked += length


def mouth(name, x, z, half, height, mats):
    """Cold light at an entrance, behind a heavy frame on the west wall."""
    y = floor(x, z)
    solid = gear_batch(SOLID_PREFIX + name, mats)
    for side in (-1, 1):
        solid.box(
            (x + 0.3, y + height / 2, z + side * (half + 0.3)), (0.8, height, 0.7), mats['ceramic']
        )
    solid.box((x + 0.3, y + height + 0.25, z), (0.9, 0.6, half * 2 + 1.6), mats['alloy'])
    solid.finish()
    glow = Batch(f'{TRIM_PREFIX}{name} glow', [mats['daylight']])
    glow.box((x + 0.12, y + height / 2, z), (0.06, height, half * 2), mats['daylight'])
    glow.finish()


def haulage(outline, mats):
    rng = random.Random(41)
    solid = gear_batch(SOLID_PREFIX + 'Haulage frames', mats)
    trim = gear_batch(TRIM_PREFIX + 'Haulage', mats)
    framed_tunnel(outline, solid, trim, HAULAGE, 6.4, 4.1, mats, rng, lit=1)
    rails(trim, [(-0.6, 0), *HAULAGE[1:], (44, 4.5), (52, 8), (60, 9)], floor, mats)
    for x, z, size, turn in ((12, 1.7, 0.9, 0.2), (13.3, 1.6, 0.7, 0.5), (26.5, 2.3, 0.9, -0.2)):
        crate(solid, (x, floor(x, z), z), size, mats, turn)
    for x, z in ((23.2, -4.2), (24.1, -4.3)):
        canister(solid, (x, floor(x, z), z), 1.15, mats)
    solid.finish()
    trim.finish()
    mouth('Adit mouth', -1.5, 0, 2.5, 4.0, mats)


def cavern(mats):
    rng = random.Random(77)
    stone = gear_batch(SOLID_PREFIX + 'Cavern pillars', mats)
    for x, z, radius in PILLARS:
        y = floor(x, z)
        turn = rng.uniform(0, 1)
        for bottom, height, width, top, mat in (
            (-0.4, 4.6, 2.3, 0.74, 'rock'),
            (4.0, 3.6, 1.7, 1.06, 'dark rock'),
            (7.4, 4.8, 1.8, 1.55, 'rock'),
        ):
            stone.taper(
                (x, y + bottom + height / 2, z),
                (radius * width, height, radius * width),
                top,
                mats[mat],
                sides=7,
                tilt=(0, 0, turn),
            )
    stone.finish()

    seams = gear_batch(SOLID_PREFIX + 'Methane seams', mats)
    veins = gear_batch(TRIM_PREFIX + 'Methane veins', mats)
    for x, z, toward, width, height in (
        (67.5, -9.6, (-0.4, 1), 4.6, 3.2),
        (75.9, 15.5, (-1, 0), 5.0, 3.6),
        (70.5, 25.0, (-0.7, -1), 4.4, 3.0),
        (41.5, 24.0, (1, -0.8), 3.4, 2.6),
        (42.0, -8.8, (0.6, 1), 3.2, 2.4),
        (62.0, 21.4, (0.2, 1), 2.0, 2.0),
    ):
        seam(seams, veins, (x, floor(x, z), z), toward, mats, rng, width=width, height=height)
    seams.finish()
    veins.finish()

    cover = gear_batch(SOLID_PREFIX + 'Cavern cover', mats)
    trim = gear_batch(TRIM_PREFIX + 'Cavern gear', mats)
    for x, z, turn, loaded in (
        (53.5, 8.5, -0.22, True),
        (60.5, 9.2, 0.0, True),
        (57.0, 21.5, 0.9, False),
    ):
        ore_cart(cover, trim, (x, floor(x, z), z), turn, mats, rng, loaded=loaded)
    for x, z, size, turn in (
        (55.2, -6.4, 1.15, 0.1),
        (56.8, -6.1, 1.15, -0.1),
        (56.0, -7.7, 0.9, 0.5),
        (44.5, 12.2, 1.1, 0.7),
        (45.2, 13.7, 0.9, 0.3),
        (66.8, 15.8, 1.15, 1.2),
        (51.0, 25.0, 1.1, 0.2),
        (52.5, 25.4, 1.0, 0.0),
        (72.6, 2.6, 1.0, 0.3),
    ):
        crate(cover, (x, floor(x, z), z), size, mats, turn)
    for x, z in ((73.8, 4.0), (74.2, 5.0), (43.6, 14.6), (59.8, -8.6), (60.8, -8.8)):
        canister(cover, (x, floor(x, z), z), 1.3, mats)

    # The drill on the ledge, trained on the richest seam.
    x, z = 72.4, 12.6
    y = floor(x, z)
    for dx, dz in ((-1.1, -0.9), (-1.1, 0.9), (0.9, -0.9), (0.9, 0.9)):
        cover.spar(
            (x + dx, y - 0.2, z + dz), (x + dx * 0.3, y + 2.5, z + dz * 0.3), 0.17, mats['alloy']
        )
    cover.box((x, y + 2.5, z), (1.3, 0.7, 1.0), mats['rust'])
    trim.shard((x + 0.5, y + 2.4, z + 0.3), (x + 2.9, y + 1.6, z + 2.0), 0.42, 0.15, mats['alloy'])
    for index in range(6):
        a, b = (math.pi * step / 6 for step in (index, index + 1))
        trim.spar(
            (x - 0.5 - a * 0.9, y + 2.4 - 2.2 * math.sin(a / 2), z + math.sin(a) * 0.5),
            (x - 0.5 - b * 0.9, y + 2.4 - 2.2 * math.sin(b / 2), z + math.sin(b) * 0.5),
            0.09,
            mats['hide'],
        )

    # Tall work masts leave the corners dark and the middle plain to read.
    for x, z in ((46.0, 6.8), (58.5, 1.5), (55.0, 14.5), (69.5, 19.0), (68.4, 3.0)):
        y = floor(x, z)
        cover.taper((x, y + 0.15, z), (0.8, 0.36, 0.8), 0.6, mats['dark rock'], sides=6)
        cover.spar((x, y, z), (x, y + 3.9, z), 0.14, mats['alloy'])
        trim.box((x + 0.35, y + 3.9, z), (0.9, 0.09, 0.09), mats['alloy'])
        work_lamp(trim, (x + 0.7, y + 3.5, z), mats, size=0.4)
    # Clan hides claim the ledge above the floor.
    for z in (3.2, 10.4):
        y = floor(75.4, z)
        trim.spar((75.2, y, z), (74.9, y + 3.4, z), 0.13, mats['spar'])
        trim.box((75.0, y + 2.2, z + 0.7), (0.06, 1.9, 1.2), mats['hide'], (0, 0.08, 0))
    cover.finish()
    trim.finish()


def cot(frames, trim, x, z, mats, *, quilt='quilt'):
    """An alloy cot with its head to the north wall."""
    y = floor(x, z)
    frames.box((x, y + 0.24, z), (1.25, 0.48, 2.4), mats['alloy'])
    frames.box((x, y + 0.55, z - 1.24), (1.35, 1.1, 0.14), mats['ceramic'])
    trim.box((x, y + 0.55, z), (1.14, 0.15, 2.26), mats['canvas'])
    trim.box((x, y + 0.68, z - 0.82), (0.86, 0.15, 0.42), mats['canvas'])
    trim.box((x, y + 0.64, z + 0.36), (1.20, 0.08, 1.45), mats[quilt])


def bunkhouse(mats):
    rng = random.Random(9)
    y = DEEP_Y
    solid = gear_batch(SOLID_PREFIX + 'Bunkhouse', mats)
    trim = gear_batch(TRIM_PREFIX + 'Bunkhouse', mats)
    own = gear_batch(SOLID_PREFIX + 'Bunkhouse cot', mats)
    cot(own, trim, *COT, mats)
    own.finish()
    for x, quilt in ((49.2, 'canvas'), (52.3, 'quilt'), (55.4, 'hide')):
        cot(solid, trim, x, -23.6, mats, quilt=quilt)
    frame(solid, (54.8, y, -14.0), (1, 0), 1.62, 2.85, mats)

    # A squat stove, with its flue let into the roof.
    solid.taper((50.0, y + 0.55, -18.0), (1.2, 1.1, 1.2), 0.82, mats['ceramic'])
    solid.taper((50.0, y + 2.7, -18.0), (0.34, 3.4, 0.34), 1, mats['alloy'])
    trim.box((50.62, y + 0.5, -18.0), (0.06, 0.42, 0.5), mats['ember'])
    solid.box((58.6, y + 0.42, -18.2), (2.4, 0.84, 1.1), mats['ceramic'])
    for x in (57.9, 59.3):
        solid.taper((x, y + 0.24, -19.5), (0.55, 0.48, 0.55), 0.85, mats['alloy'])
    for x, z in ((58.0, -18.0), (58.7, -18.5), (59.3, -18.0)):
        trim.taper((x, y + 0.93, z), (0.17, 0.19, 0.17), 1.15, mats['rust'])
    for z in (-20.0, -20.85, -21.7):
        solid.box((47.9, y + 1.0, z), (0.6, 2.0, 0.78), mats['alloy'])
    for index in range(4):
        trim.box((61.6, y + 1.75, -20.6 + index * 0.75), (0.22, 0.09, 0.09), mats['alloy'])
        if index % 2:
            trim.box((61.5, y + 1.2, -20.6 + index * 0.75), (0.22, 1.0, 0.5), mats['canvas'])
    for x, z in ((54.2, -18.4), (59.0, -21.4)):
        trim.box((x, y + 3.75, z), (0.05, 1.0, 0.05), mats['alloy'])
        work_lamp(trim, (x, y + 3.05, z), mats, size=0.3)
    for _ in range(3):
        trim.stone(
            (60.9 + rng.uniform(-0.2, 0.3), y + 0.16, -17.0 + rng.uniform(-0.5, 0.5)),
            (0.5, 0.36, 0.44),
            mats['canvas'],
            rng,
        )
    solid.finish()
    trim.finish()


def holding_gallery(outline, mats):
    """Where the miners are kept between shifts: mats, a cask, and tools under lock."""
    rng = random.Random(58)
    y = DEEP_Y
    solid = gear_batch(SOLID_PREFIX + 'Holding gallery', mats)
    trim = gear_batch(TRIM_PREFIX + 'Holding gallery', mats)
    for index, (x, z, turn) in enumerate(
        (
            (17.0, 56.6, 0.1),
            (20.2, 57.2, -0.1),
            (23.6, 57.2, 0.05),
            (18.4, 44.6, 0.2),
            (21.8, 44.2, 0.0),
        )
    ):
        base = floor(x, z)
        trim.box((x, base + 0.05, z), (1.1, 0.1, 2.1), mats['canvas'], (0, 0, turn))
        trim.box(
            (x, base + 0.13, z + 0.3),
            (1.14, 0.07, 1.2),
            mats['quilt' if index % 2 else 'hide'],
            (0, 0, turn + 0.06),
        )
    solid.box((27.6, y + 0.22, 45.2), (3.2, 0.44, 0.6), mats['ceramic'])
    solid.taper((31.6, y + 0.6, 45.4), (1.0, 1.2, 1.0), 0.86, mats['ceramic'])
    # Picks locked behind a Clan spar.
    solid.box((27.6, y + 0.9, 57.9), (2.8, 1.8, 0.3), mats['alloy'])
    for index in range(5):
        x = 26.5 + index * 0.55
        trim.spar((x, y + 0.1, 57.5), (x + 0.1, y + 1.75, 57.66), 0.07, mats['spar'])
        trim.spar((x - 0.24, y + 1.62, 57.6), (x + 0.42, y + 1.74, 57.6), 0.09, mats['rust'])
    trim.spar((25.9, y + 1.1, 57.42), (29.3, y + 1.1, 57.42), 0.12, mats['spar'])
    for x, z, size in ((32.4, 54.6, 1.0), (31.2, 55.4, 0.8)):
        crate(solid, (x, y, z), size, mats, x)
    # A barred gate stands open at the head of the passage.
    for z in (48.3, 51.5):
        solid.spar((36.4, y - 0.2, z), (36.4, y + 2.9, z), 0.28, mats['spar'])
    solid.spar((36.4, y + 2.9, 48.0), (36.4, y + 2.9, 51.8), 0.24, mats['spar'])
    for index in range(5):
        x = 36.8 + index * 0.42
        trim.spar((x, y + 0.15, 48.95), (x, y + 2.5, 48.95), 0.07, mats['spar'])
    for rise in (0.5, 2.2):
        trim.spar((36.5, y + rise, 48.95), (38.6, y + rise, 48.95), 0.09, mats['spar'])
    trim.box((24.0, y + 4.3, 50.8), (0.05, 1.4, 0.05), mats['alloy'])
    work_lamp(trim, (24.0, y + 3.3, 50.8), mats)
    seam(solid, trim, (13.6, floor(13.6, 46.2), 46.2), (1, 0.5), mats, rng, width=2.2, height=1.8)

    framed_tunnel(
        outline, solid, trim, [(38, 50.2), (53, 50)], 5.5, 3.0, mats, rng, lit=2, lean=0.1
    )
    framed_tunnel(
        outline, solid, trim, [(56.2, 46), (56, 31.5)], 6.5, 3.0, mats, rng, lit=0, lean=0.1
    )
    solid.finish()
    trim.finish()


def side_shaft(outline, mats):
    """An older drift: leaning frames, fallen rock against one wall, and hoarfrost."""
    rng = random.Random(13)
    solid = gear_batch(SOLID_PREFIX + 'Side shaft', mats)
    trim = gear_batch(TRIM_PREFIX + 'Side shaft', mats)
    framed_tunnel(outline, solid, trim, DRIFT, 5.6, 2.75, mats, rng, lit=0, lean=0.2)
    for x, z, size in ((-7.5, 55.0, 0.8), (-6.6, 55.2, 0.55), (4.6, 53.6, 0.7), (1.0, 51.3, 0.55)):
        solid.stone(
            (x, floor(x, z) + size * 0.2, z),
            (size, size * 0.8, size),
            mats['rock'],
            rng,
            (0, 0, rng.uniform(0, 3)),
        )
    for _ in range(22):
        x = rng.uniform(-11, 9)
        z = 54 - (x + 13) * 0.12 + rng.uniform(-1.3, 1.3)
        top = floor(x, z) + 3.1
        trim.shard(
            (x, top + 0.5, z), (x, top - rng.uniform(0.1, 0.7), z), 0.15, 0.1, mats['rime'], sides=5
        )
    solid.finish()
    trim.finish()
    mouth('Shaft mouth', -13, 54, 1.25, 2.7, mats)


def build():
    """Build the Area and return the names its collision companion keeps."""
    mats = palette()
    outline = workings(mats)
    haulage(outline, mats)
    cavern(mats)
    bunkhouse(mats)
    holding_gallery(outline, mats)
    side_shaft(outline, mats)
    return {obj.name for obj in bpy.context.scene.objects if ' solid ' in obj.name}
