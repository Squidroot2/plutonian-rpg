"""Build Clara Abbey, its ridge trail, the Fellow's trail, and the Clan hunting camp.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y). The player walks south
(+Z) from the pass and climbs:

  1. Arrival pass (z = -7..22, y = 0) below two leaning fins.
  2. Ridge trail (z = 22..134, y = 0 -> 15) between cairns and hung chimes.
  3. Clara Abbey on a level terrace (z = 136..188, y = 15).
  4. The Fellow's trail, east and down from the forecourt to the outer shelf.
  5. The Clan hunting camp on that shelf (around x = 50, z = 238, y = 7.5).

`build_pass` makes the separate Surface landmark behind the Crossing Inn, so the
Listening Flats source stays untouched.
"""

import math
import random
from itertools import pairwise

import bmesh
import bpy
from asset_helpers import material
from mathutils import Euler, Matrix, Vector
from mathutils.geometry import delaunay_2d_cdt

SOLID_PREFIX = 'Abbey solid '
TRIM_PREFIX = 'Abbey trim '

TERRACE_Y = 15.0
FLOOR_Y = TERRACE_Y + 0.04
CAMP = (50.0, 238.0)
CAMP_Y = 7.5
CAMP_RADIUS = 17.0

RIDGE_TRAIL = [
    (0, -7, 0),
    (0, 22, 0.4),
    (10, 44, 3.0),
    (6, 70, 6.5),
    (-12, 94, 10.0),
    (-8, 118, 13.2),
    (0, 135, 15.0),
]
FELLOW_TRAIL = [
    (22, 142, 15.0),
    (40, 150, 14.2),
    (58, 168, 11.5),
    (64, 192, 9.0),
    (60, 214, 7.6),
    (50, 236, 7.5),
]
# The walkable edge, in order around the region. Ice rises from it everywhere.
# Between the wing fronts it runs inside the outer walls, so the cliff grows out of the masonry.
RIM = [
    (-3.2, -7),
    (-4.2, 0),
    (-4.8, 10),
    (-4.6, 22),
    (4.2, 46),
    (0.5, 68),
    (-18, 92),
    (-15, 117),
    (-16, 130),
    (-23.7, 137),
    (-23.7, 156),
    (-23.7, 187.7),
    (23.7, 187.7),
    (23.7, 156),
    (24.5, 149),
    (37, 155.5),
    (52.5, 171),
    (58.5, 192),
    (55, 213),
    (41, 222),
    (33, 234),
    (36, 248),
    (48, 254.5),
    (62, 250),
    (68, 237),
    (66.5, 218),
    (69.5, 192.5),
    (63.5, 165),
    (43.5, 144.5),
    (26, 135),
    (16, 131),
    (4, 128),
    (-2, 117),
    (-6.5, 96),
    (12, 72),
    (15.8, 43),
    (4.8, 20),
    (4.8, 10),
    (4.2, 0),
    (3.2, -7),
]
MASONRY = {(-23.7, 156), (-23.7, 187.7), (23.7, 187.7)}
WALL_RUN = 1.2
SOLID_REACH = 7.0
# Broad ice masses behind the rim: (x, z, spread, height).
MASSIFS = [
    (-24, 2, 16, 17),
    (26, 0, 17, 21),
    (48, 88, 26, 24),
    (-34, 214, 24, 21),
    (12, 222, 20, 25),
    (82, 160, 16, 11),
]


class Batch:
    """Collect primitives into one mesh, addressed in local Bevy coordinates."""

    def __init__(self, name, materials):
        self.name = name
        self.materials = materials
        self.mesh = bmesh.new()

    def _paint(self, verts, mat):
        index = self.materials.index(mat)
        for face in {face for vert in verts for face in vert.link_faces}:
            face.material_index = index

    @staticmethod
    def _place(at, size, tilt):
        x, y, z = at
        width, height, depth = size
        turn = Euler(tilt).to_matrix().to_4x4()
        return Matrix.Translation((x, -z, y)) @ turn @ Matrix.Diagonal((width, depth, height, 1))

    def box(self, at, size, mat, tilt=(0, 0, 0)):
        made = bmesh.ops.create_cube(self.mesh, size=1, matrix=self._place(at, size, tilt))
        self._paint(made['verts'], mat)

    def span(self, x, y, z, mat):
        """Fill the box between (low, high) pairs."""
        centre = [(low + high) / 2 for low, high in (x, y, z)]
        self.box(centre, [high - low for low, high in (x, y, z)], mat)

    def taper(self, at, size, top, mat, *, sides=8, tilt=(0, 0, 0)):
        """An upright cone frustum; `size` is (width, height, depth) and `top` its taper."""
        made = bmesh.ops.create_cone(
            self.mesh,
            cap_ends=True,
            segments=sides,
            radius1=0.5,
            radius2=0.5 * top,
            depth=1,
            matrix=self._place(at, size, tilt),
        )
        self._paint(made['verts'], mat)

    def block(self, at, size, top, mat, tilt=(0, 0, 0)):
        """A box whose upper face shrinks to `top` of its (width, depth)."""
        made = bmesh.ops.create_cube(self.mesh, size=1)
        for vert in made['verts']:
            if vert.co.z > 0:
                vert.co.x *= top[0]
                vert.co.y *= top[1]
        bmesh.ops.transform(self.mesh, matrix=self._place(at, size, tilt), verts=made['verts'])
        self._paint(made['verts'], mat)

    def stone(self, at, size, mat, rng, tilt=(0, 0, 0)):
        made = bmesh.ops.create_icosphere(self.mesh, subdivisions=1, radius=0.5)
        for vert in made['verts']:
            vert.co *= rng.uniform(0.88, 1.1)
        bmesh.ops.transform(self.mesh, matrix=self._place(at, size, tilt), verts=made['verts'])
        self._paint(made['verts'], mat)

    def spar(self, start, end, width, mat):
        """A square beam between two points."""
        a, b = (Vector((x, -z, y)) for x, y, z in (start, end))
        run = b - a
        turn = run.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        matrix = (
            Matrix.Translation((a + b) / 2) @ turn @ Matrix.Diagonal((width, width, run.length, 1))
        )
        made = bmesh.ops.create_cube(self.mesh, size=1, matrix=matrix)
        self._paint(made['verts'], mat)

    def finish(self):
        data = bpy.data.meshes.new(self.name)
        self.mesh.to_mesh(data)
        self.mesh.free()
        for mat in self.materials:
            data.materials.append(mat)
        obj = bpy.data.objects.new(self.name, data)
        bpy.context.scene.collection.objects.link(obj)
        return obj


def fixture(name, at, size, mat):
    """A glowing part with its origin at its centre, where the game binds a light."""
    x, y, z = at
    width, height, depth = size
    mesh = bmesh.new()
    bmesh.ops.create_icosphere(
        mesh,
        subdivisions=1,
        radius=0.5,
        matrix=Matrix.Diagonal((width, depth, height, 1)),
    )
    data = bpy.data.meshes.new(name)
    mesh.to_mesh(data)
    mesh.free()
    data.materials.append(mat)
    obj = bpy.data.objects.new(name, data)
    obj.location = (x, -z, y)
    bpy.context.scene.collection.objects.link(obj)


def palette():
    return {
        'ice': material('High ice', (0.050, 0.078, 0.118), metal=0.18, roughness=0.48),
        'shadow ice': material('Old shadow ice', (0.030, 0.043, 0.072), roughness=0.62),
        'frost': material('High frost', (0.170, 0.225, 0.290), roughness=0.86),
        'trail': material('Trodden frost', (0.112, 0.150, 0.198), roughness=0.55),
        'stone': material('Fired stone', (0.180, 0.142, 0.126), roughness=0.84),
        'glaze': material('Fired glaze', (0.225, 0.146, 0.108), roughness=0.45),
        'slate': material('Abbey slate', (0.120, 0.122, 0.138), roughness=0.70),
        'cloth': material('Order cloth', (0.115, 0.170, 0.175), roughness=0.92),
        'linen': material('Order linen', (0.400, 0.390, 0.350), roughness=0.95),
        'ember': material('Order ember', (0.98, 0.50, 0.18), emission=2.6),
        'pane': material('Abbey amber pane', (0.76, 0.37, 0.12), emission=1.5),
        'chime': material('Chime crystal', (0.46, 0.80, 0.78), emission=0.55, roughness=0.25),
        'chip': material('Field chip', (0.34, 0.78, 0.80), emission=1.3),
        'hide': material('Clan hide', (0.060, 0.048, 0.060), roughness=0.90),
        'spar': material('Clan spar', (0.090, 0.092, 0.112), metal=0.45, roughness=0.42),
        'lens': material('Cold lens', (0.210, 0.190, 0.340), metal=0.10, roughness=0.18),
        'shard': material('Focus shard', (0.46, 0.38, 0.92), emission=1.2),
        'hollow': material('Pass hollow', (0.004, 0.006, 0.011), roughness=1.0),
    }


def smoothstep(low, high, value):
    t = min(max((value - low) / (high - low), 0), 1)
    return t * t * (3 - 2 * t)


def nearest_on(path, x, z):
    """Closest point on a path as (distance, height)."""
    best = (math.inf, 0)
    for (ax, az, ah), (bx, bz, bh) in pairwise(path):
        dx, dz = bx - ax, bz - az
        t = min(max(((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz), 0), 1)
        best = min(best, (math.hypot(x - ax - dx * t, z - az - dz * t), ah + (bh - ah) * t))
    return best


def trail_distance(x, z):
    return min(nearest_on(RIDGE_TRAIL, x, z)[0], nearest_on(FELLOW_TRAIL, x, z)[0])


def ground(x, z):
    """Walking height, defined everywhere so the cliffs can rise from it."""
    total = weights = 0
    for path in (RIDGE_TRAIL, FELLOW_TRAIL):
        for pair in pairwise(path):
            distance, height = nearest_on(pair, x, z)
            weight = 1 / (distance * distance + 2) ** 2
            total += weight * height
            weights += weight
    height = total / weights
    terrace = math.hypot(max(abs(x) - 24, 0), max(135 - z, z - 190, 0))
    height += (TERRACE_Y - height) * (1 - smoothstep(0, 9, terrace))
    landing = math.hypot(max(abs(x) - 5, 0), max(z - 8, 0))
    height -= height * (1 - smoothstep(0, 9, landing))
    camp = max(math.hypot(x - CAMP[0], z - CAMP[1]) - CAMP_RADIUS, 0)
    return height + (CAMP_Y - height) * (1 - smoothstep(0, 9, camp))


def sample_rim(rng):
    """Subdivide the rim; natural edges wander while masonry edges stay straight."""
    points = []
    for start, end in zip(RIM, [*RIM[1:], RIM[0]]):
        run = Vector(end) - Vector(start)
        count = math.ceil(run.length / 3.2)
        straight = start in MASONRY or start == RIM[-1]
        side = Vector((run.y, -run.x)).normalized()
        for step in range(count):
            wander = 0 if straight or step == 0 else rng.uniform(-0.4, 0.4)
            points.append(Vector(start) + run * step / count + side * wander)
    return points


class Outline:
    def __init__(self, points):
        self.points = points
        self.edges = list(zip(points, [*points[1:], points[0]]))

    def distance(self, x, z):
        best = math.inf
        for a, b in self.edges:
            dx, dz = b.x - a.x, b.y - a.y
            t = min(max(((x - a.x) * dx + (z - a.y) * dz) / (dx * dx + dz * dz), 0), 1)
            best = min(best, (x - a.x - dx * t) ** 2 + (z - a.y - dz * t) ** 2)
        return math.sqrt(best)

    def contains(self, x, z):
        inside = False
        for a, b in self.edges:
            if (a.y > z) != (b.y > z) and x < (b.x - a.x) * (z - a.y) / (b.y - a.y) + a.x:
                inside = not inside
        return inside


def cliff(x, z, distance, rng):
    """Height of the ice at a distance outside the rim."""
    wall = 3.4 + 0.7 * math.sin(x * 0.31 + z * 0.17) + 0.5 * math.sin(z * 0.43)
    rise = wall * min(distance / WALL_RUN, 1)
    if distance > WALL_RUN + 0.2:
        rise += rng.uniform(-0.3, 0.9) * min(distance / 5, 2.2)
    for cx, cz, spread, height in MASSIFS:
        gap = math.hypot(x - cx, z - cz) / spread
        rise += height * math.exp(-gap * gap) * smoothstep(WALL_RUN, 13, distance)
    return ground(x, z) + rise - 30 * smoothstep(9, 48, distance)


def terrain(mats):
    """One triangulated sheet: level walking ice inside the rim and cliffs outside it."""
    rng = random.Random(1087)
    outline = Outline(sample_rim(rng))
    rim_count = len(outline.points)
    points = list(outline.points)
    heights = [ground(p.x, p.y) for p in points]
    offsets = [0.0] * rim_count
    left, right, near, far = -90, 130, -75, 325

    def scatter(spacing, keep):
        for column in range(int((right - left) / spacing)):
            for row in range(int((far - near) / spacing)):
                x = left + (column + rng.uniform(0.2, 0.8)) * spacing
                z = near + (row + rng.uniform(0.2, 0.8)) * spacing
                distance = outline.distance(x, z)
                if keep(outline.contains(x, z), distance):
                    yield x, z, distance

    for x, z, _ in scatter(2.0, lambda inside, d: inside and d > 0.9):
        points.append(Vector((x, z)))
        heights.append(ground(x, z))
        offsets.append(0.0)
    # The first ring fixes the slope of the wall; its height follows the true distance,
    # so tight corners stay as steep as straight runs.
    for ring in (WALL_RUN, 3.2):
        for index, point in enumerate(outline.points):
            incoming = (point - outline.points[index - 1]).normalized()
            outgoing = (outline.points[(index + 1) % rim_count] - point).normalized()
            normal = Vector((incoming.y + outgoing.y, -incoming.x - outgoing.x)).normalized()
            for side in (-1, 1):
                at = point + normal * side * ring
                distance = outline.distance(at.x, at.y)
                if outline.contains(at.x, at.y) or distance < ring * 0.6:
                    continue
                points.append(at)
                heights.append(cliff(at.x, at.y, distance, rng))
                offsets.append(distance)
    for spacing, low, high in ((3.4, 4.6, 14), (9, 14, 62)):
        for x, z, distance in scatter(
            spacing, lambda inside, d, low=low, high=high: not inside and low < d <= high
        ):
            points.append(Vector((x, z)))
            heights.append(cliff(x, z, distance, rng))
            offsets.append(distance)

    edges = [(index, (index + 1) % rim_count) for index in range(rim_count)]
    verts, _, faces, origins, _, _ = delaunay_2d_cdt(points, edges, [], 0, 0.0001)
    placed = []
    for vert, origin in zip(verts, origins):
        if not origin:
            raise RuntimeError(f'Rim crosses itself at {vert}')
        placed.append((vert.x, heights[origin[0]], vert.y, offsets[origin[0]]))

    solid, distant = [], []
    for face in faces:
        corners = [placed[index] for index in face]
        x, z = (sum(corner[axis] for corner in corners) / 3 for axis in (0, 2))
        longest = max(math.dist(a[::2], b[::2]) for a, b in pairwise([*corners, corners[0]]))
        inside = outline.contains(x, z)
        if not inside and longest > 30:
            continue
        a, b, c = (Vector((px, -pz, py)) for px, py, pz, _ in corners)
        steepness = (b - a).cross(c - a).normalized().z
        if inside:
            mat = 'trail' if trail_distance(x, z) < 1.7 else rng.choice(['ice', 'ice', 'frost'])
            if abs(x) < 24 and z > 147:
                mat = 'shadow ice'
        elif abs(steepness) > 0.78:
            mat = 'frost'
        else:
            mat = rng.choice(['shadow ice', 'shadow ice', 'ice'])
        reach = min(corner[3] for corner in corners)
        if not inside and reach < 0.5 and abs(steepness) > 0.6:
            raise RuntimeError(f'Climbable wall at ({x:.1f}, {z:.1f}): {steepness:.2f}')
        (solid if inside or reach < SOLID_REACH else distant).append((face, mat))
    names = ['ice', 'shadow ice', 'frost', 'trail']
    for name, chosen in ((SOLID_PREFIX + 'High ice', solid), ('Abbey far ice', distant)):
        used = sorted({index for face, _ in chosen for index in face})
        remap = {index: new for new, index in enumerate(used)}
        data = bpy.data.meshes.new(name)
        data.from_pydata(
            [(placed[i][0], -placed[i][2], placed[i][1]) for i in used],
            [],
            [[remap[index] for index in face] for face, _ in chosen],
        )
        for mat in names:
            data.materials.append(mats[mat])
        for polygon, (_, mat) in zip(data.polygons, chosen):
            polygon.material_index = names.index(mat)
        surface = bmesh.new()
        surface.from_mesh(data)
        for face in surface.faces:
            face.normal_update()
            if face.normal.z < 0:
                face.normal_flip()
        surface.to_mesh(data)
        surface.free()
        bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, data))


def distant_peaks(mats):
    rng = random.Random(81)
    peaks = Batch('Abbey far peaks', [mats['shadow ice'], mats['ice']])
    for index in range(16):
        angle = math.tau * index / 16 + rng.uniform(-0.12, 0.12)
        reach = rng.uniform(190, 250)
        height = rng.uniform(55, 105)
        at = (20 + reach * math.cos(angle), height / 2 - 34, 120 + reach * math.sin(angle))
        size = (rng.uniform(50, 85), height, rng.uniform(45, 75))
        peaks.taper(
            at,
            size,
            rng.uniform(0.05, 0.25),
            rng.choice(peaks.materials),
            sides=6,
            tilt=(rng.uniform(-0.12, 0.12), rng.uniform(-0.12, 0.12), rng.uniform(0, 3)),
        )
    peaks.finish()


def beside(path, spacing, offset, start=0.0):
    """Alternate sides of a path, yielding (x, z, side) at even spacing."""
    side, due = 1, start
    walked = 0
    for (ax, az, _), (bx, bz, _) in pairwise(path):
        length = math.hypot(bx - ax, bz - az)
        while due <= walked + length:
            t = (due - walked) / length
            nx, nz = (bz - az) / length, -(bx - ax) / length
            yield (
                ax + (bx - ax) * t + nx * offset * side,
                az + (bz - az) * t + nz * offset * side,
                side,
            )
            side, due = -side, due + spacing
        walked += length


def cairn(stones, at, mats, rng, *, scale=1.0, ember='Abbey cairn ember', glow='ember'):
    """Stack fired stones under a small light."""
    x, y, z = at
    top = y - 0.06
    for level in range(5):
        width = (1.45 - level * 0.24) * scale
        height = 0.40 * scale
        stones.stone(
            (x + rng.uniform(-0.05, 0.05), top + height * 0.42, z + rng.uniform(-0.05, 0.05)),
            (width, height, width * rng.uniform(0.85, 1.05)),
            mats['glaze'] if level % 2 else mats['stone'],
            rng,
            (0, 0, rng.uniform(0, 3)),
        )
        top += height * 0.80
    fixture(ember, (x, top + 0.16 * scale, z), [0.27 * scale] * 3, mats[glow])


def chime_pole(stones, chimes, at, lean, mats, rng):
    """A bent fired-stone pole with crystals hung over the trail side."""
    x, y, z = at
    knee = (x + lean * 0.15, y + 2.7, z)
    tip = (x + lean * 1.35, y + 3.45, z)
    stones.spar((x, y - 0.2, z), knee, 0.20, mats['stone'])
    stones.spar(knee, tip, 0.16, mats['glaze'])
    for index in range(4):
        along = 0.25 + index * 0.24
        hung = [a + (b - a) * along for a, b in zip(knee, tip)]
        length = rng.uniform(0.42, 0.85)
        drop = rng.uniform(0.10, 0.22)
        chimes.taper(
            (hung[0], hung[1] - drop - length / 2, hung[2]),
            (0.13, length, 0.13),
            0.45,
            mats['chime'],
            sides=5,
        )


def trail_markers(mats):
    rng = random.Random(312)
    stones = Batch(SOLID_PREFIX + 'Order cairns', [mats['stone'], mats['glaze']])
    chimes = Batch('Abbey trim Trail chimes', [mats['chime']])
    for index, (x, z, side) in enumerate(beside(RIDGE_TRAIL, 13.0, 3.1, start=13.0)):
        y = ground(x, z)
        cairn(stones, (x, y, z), mats, rng)
        if index % 2 == 0:
            chime_pole(stones, chimes, (x + side * 0.4, y, z + 1.4), -side, mats, rng)
    # A pair at the forecourt's east side turns the eye down the Fellow's trail.
    for x, z in ((22.6, 137.8), (22.6, 146.4)):
        cairn(stones, (x, ground(x, z), z), mats, rng, scale=0.8)
    stones.finish()
    chimes.finish()


def fellow_trail(mats):
    """Small cairns with cold chips, calm note spots, and the signs of a struggle."""
    rng = random.Random(94)
    stones = Batch(SOLID_PREFIX + 'Fellow cairns', [mats['stone'], mats['glaze']])
    notes = Batch(SOLID_PREFIX + 'Field note stands', [mats['stone'], mats['glaze']])
    loose = Batch(
        'Abbey trim Fellow traces',
        [mats['linen'], mats['cloth'], mats['stone'], mats['shadow ice'], mats['slate']],
    )
    for x, z, _ in beside(FELLOW_TRAIL, 11.5, 2.7, start=12.0):
        if math.hypot(x - CAMP[0], z - CAMP[1]) > CAMP_RADIUS + 6:
            cairn(
                stones,
                (x, ground(x, z), z),
                mats,
                rng,
                scale=0.6,
                ember='Fellow cairn chip',
                glow='chip',
            )
    for x, z, turn in ((36.5, 151.8, 0.5), (60.6, 180.0, 1.4), (66.0, 201.5, -1.3)):
        y = ground(x, z)
        notes.block((x, y + 0.42, z), (0.7, 0.92, 0.5), (0.6, 0.6), mats['stone'], (0, 0, turn))
        notes.box((x, y + 0.92, z), (0.86, 0.07, 0.62), mats['glaze'], (0.28, 0, turn))
        loose.box((x, y + 0.98, z), (0.58, 0.03, 0.40), mats['linen'], (0.28, 0, turn))
        seat = (x + math.cos(turn) * 1.1, y + 0.14, z + math.sin(turn) * 1.1)
        notes.stone(seat, (0.8, 0.44, 0.7), mats['stone'], rng)
    x, z = 59.2, 213.0
    y = ground(x, z)
    for _ in range(9):
        dx, dz = rng.uniform(-2.2, 2.2), rng.uniform(-2.0, 2.0)
        size = rng.uniform(0.22, 0.48)
        loose.stone((x + dx, y + size * 0.2, z + dz), (size, size * 0.5, size), mats['stone'], rng)
    for index in range(5):
        loose.box(
            (x + rng.uniform(-1.6, 1.6), y + 0.03, z + rng.uniform(-1.6, 1.6)),
            (0.36, 0.02, 0.26),
            mats['linen'] if index % 2 else mats['slate'],
            (0, 0, rng.uniform(0, 3)),
        )
    loose.box((x + 1.1, y + 0.05, z - 0.6), (1.2, 0.05, 0.45), mats['cloth'], (0.05, 0.08, 0.7))
    # Two heels dragged toward the camp.
    for shift in (-0.22, 0.22):
        for step in range(5):
            gx, gz = x - 0.9 - step * 1.0 + shift, z + 2.6 + step * 1.9
            loose.box(
                (gx, ground(gx, gz) + 0.015, gz),
                (0.10, 0.03, 1.7),
                mats['shadow ice'],
                (0, 0, -0.48),
            )
    for batch in (stones, notes, loose):
        batch.finish()


def wall(walls, axis, at, run, height, mat, openings=(), base=TERRACE_Y - 0.4):
    """A 0.6 m wall along `axis`, split around (start, end, head height) openings."""
    across = (at - 0.3, at + 0.3)

    def piece(low, high, bottom, top):
        if high - low < 0.01:
            return
        spans = ((low, high), (bottom, top), across)
        walls.span(*(spans if axis == 'x' else spans[::-1]), mat)

    top = TERRACE_Y + height
    cursor = run[0]
    for start, end, head in sorted(openings):
        piece(cursor, start, base, top)
        piece(start, end, FLOOR_Y + head, top)
        cursor = end
    piece(cursor, run[1], base, top)


def abbey_shell(mats):
    stone, glaze, slate, frost = (mats[name] for name in ('stone', 'glaze', 'slate', 'frost'))
    walls = Batch(SOLID_PREFIX + 'House walls', [stone, glaze])
    floors = Batch(SOLID_PREFIX + 'House floors', [slate, glaze])
    roofs = Batch(SOLID_PREFIX + 'House roofs', [stone, frost, glaze])
    door = (160.0, 162.8, 2.9)
    rear_door = (179.0, 181.8, 2.9)
    wall(walls, 'x', 148, (-11.3, -2.2), 3.4, stone)
    wall(walls, 'x', 148, (2.2, 11.3), 3.4, stone)
    wall(walls, 'x', 166, (-10.7, 10.7), 6.6, stone, [(-1.9, 1.9, 3.8)])
    wall(walls, 'x', 187.7, (-24, 24), 4.2, stone)
    wall(walls, 'x', 187.7, (-11.3, 11.3), 6.6, stone, base=TERRACE_Y + 4.2)
    for side in (-1, 1):
        inner = (-23.4, -11.3) if side < 0 else (11.3, 23.4)
        wall(walls, 'z', side * 11, (148.3, 156), 3.4, stone)
        wall(walls, 'z', side * 11, (156, 165.7), 4.2, stone, [door])
        wall(walls, 'z', side * 11, (165.7, 187.4), 6.6, stone, [rear_door])
        wall(walls, 'z', side * 23.7, (155.7, 187.4), 4.2, stone)
        wall(walls, 'x', 156, inner, 4.2, stone)
        wall(walls, 'x', 174, inner, 4.2, stone)
        # Battered piers give the low front a heavier foot than a plain wall.
        for x, z, height in ((side * 11, 147.5, 4.3), (side * 24, 155.5, 4.9)):
            walls.block(
                (x, TERRACE_Y - 0.3 + height / 2, z), (1.7, height, 1.5), (0.55, 0.6), glaze
            )
        # Two leaning gate fins carry the entrance chimes.
        walls.block(
            (side * 2.75, TERRACE_Y + 3.0, 148),
            (1.2, 6.8, 1.6),
            (0.5, 0.55),
            glaze,
            (0, side * -0.06, 0),
        )
        walls.block((side * 2.45, TERRACE_Y + 1.9, 165.6), (0.9, 4.4, 0.9), (0.7, 0.7), glaze)
        roofs.span(
            (11.3, 24.4) if side > 0 else (-24.4, -11.3),
            (TERRACE_Y + 4.0, TERRACE_Y + 4.4),
            (155.3, 188.2),
            stone,
        )
        roofs.block((side * 17.8, TERRACE_Y + 4.95, 171.8), (12.4, 1.1, 32), (0.55, 0.86), frost)
    walls.box((0, TERRACE_Y + 5.5, 148), (5.4, 0.34, 0.5), glaze)
    roofs.span((-11.7, 11.7), (TERRACE_Y + 6.4, TERRACE_Y + 6.9), (165.2, 188.3), stone)
    roofs.block((0, TERRACE_Y + 8.4, 176.8), (21, 3.0, 21), (0.42, 0.42), frost)
    # The chime spire is the landmark for the whole ridge: two fins with a lit gap.
    for side in (-1, 1):
        roofs.block(
            (side * 1.75, TERRACE_Y + 15.2, 176.8),
            (1.6, 12.6, 3.4),
            (0.4, 0.3),
            glaze if side < 0 else stone,
            (0, side * -0.09, 0),
        )
    roofs.box((0, TERRACE_Y + 19.6, 176.8), (2.6, 0.4, 0.8), glaze)
    fixture('Abbey spire lamp', (0, TERRACE_Y + 12.0, 176.8), (0.9, 1.5, 0.9), mats['ember'])
    chimes = Batch('Abbey trim House chimes', [mats['chime']])
    for x, length in ((-0.62, 3.2), (-0.2, 4.6), (0.24, 3.8), (0.64, 2.6)):
        chimes.taper(
            (x, TERRACE_Y + 19.3 - length / 2, 176.8),
            (0.30, length, 0.30),
            0.4,
            mats['chime'],
            sides=5,
        )
    for index in range(7):
        length = 0.6 + 0.35 * (index % 3)
        chimes.taper(
            (-1.5 + index * 0.5, TERRACE_Y + 5.3 - length / 2, 148),
            (0.15, length, 0.15),
            0.45,
            mats['chime'],
            sides=5,
        )
    chimes.finish()
    floors.span((-10.7, 10.7), (TERRACE_Y - 0.3, FLOOR_Y), (147.7, 187.4), slate)
    for side in (-1, 1):
        floors.span(
            (10.7, 23.4) if side > 0 else (-23.4, -10.7),
            (TERRACE_Y - 0.3, FLOOR_Y),
            (156.3, 187.4),
            slate,
        )
    for batch in (walls, floors, roofs):
        batch.finish()
    panes = Batch('Abbey trim Panes', [mats['pane']])
    for side in (-1, 1):
        for x in (14.2, 17.4, 20.6):
            panes.span(
                sorted((side * (x - 0.28), side * (x + 0.28))),
                (TERRACE_Y + 1.7, TERRACE_Y + 3.1),
                (155.62, 155.68),
                mats['pane'],
            )
        for x in (4.6, 7.4):
            panes.span(
                sorted((side * (x - 0.25), side * (x + 0.25))),
                (TERRACE_Y + 3.2, TERRACE_Y + 5.4),
                (165.62, 165.68),
                mats['pane'],
            )
    panes.finish()


def lamps(mats):
    """Hung bowls: the hall, each room, the hall door, and the gate."""
    chains = Batch('Abbey trim Lamp chains', [mats['glaze']])
    ceiling = {'hall': TERRACE_Y + 6.4, 'room': TERRACE_Y + 4.0}
    for room, x, z in (
        ('hall', -5.2, 176.5),
        ('hall', 5.2, 176.5),
        ('hall', 0, 184),
        ('hall', 0, 169.5),
        ('room', -17.4, 160.5),
        ('room', -17.4, 169.5),
        ('room', -17.4, 180.8),
        ('room', 17.4, 160.5),
        ('room', 17.4, 170),
        ('room', 17.4, 180.8),
    ):
        y = TERRACE_Y + (3.9 if room == 'hall' else 3.15)
        chains.span((x - 0.03, x + 0.03), (y, ceiling[room]), (z - 0.03, z + 0.03), mats['glaze'])
        chains.taper((x, y - 0.16, z), (0.34, 0.16, 0.34), 1.7, mats['glaze'])
        fixture('Abbey lamp', (x, y, z), (0.44, 0.26, 0.44), mats['ember'])
    for x, y, z in ((3.4, 3.3, 165.1), (3.6, 2.9, 147.0)):
        chains.box((x, TERRACE_Y + y + 0.22, z + 0.25), (0.12, 0.12, 0.7), mats['glaze'])
        fixture('Abbey lamp', (x, TERRACE_Y + y, z), (0.34, 0.40, 0.34), mats['ember'])
    chains.finish()


def shelf(solid, trim, x, z, width, depth, mats, rng):
    """An open rack of bound slates against a wall, long side along z when deeper than wide."""
    solid.box((x, FLOOR_Y + 1.1, z), (width, 2.2, depth), mats['stone'])
    along_z = depth > width
    length = max(width, depth)
    face = min(width, depth) / 2 + 0.02
    toward = -1 if (x > 0 if along_z else z > 172) else 1
    for level in range(3):
        cursor = -length / 2 + 0.15
        while cursor < length / 2 - 0.25:
            thick = rng.uniform(0.09, 0.2)
            tall = rng.uniform(0.34, 0.50)
            y = FLOOR_Y + 0.30 + level * 0.64 + tall / 2
            mat = rng.choice([mats['cloth'], mats['linen'], mats['glaze'], mats['slate']])
            if along_z:
                trim.box((x + toward * face, y, z + cursor), (0.10, tall, thick), mat)
            else:
                trim.box((x + cursor, y, z + toward * face), (thick, tall, 0.10), mat)
            cursor += thick + rng.uniform(0.03, 0.10)


def bed(solid, trim, name, x, z, mats, *, quilt):
    """A stone cot whose head lies toward the back (+Z) wall."""
    frame = Batch(SOLID_PREFIX + name, [mats['stone'], mats['glaze']]) if name else solid
    frame.box((x, FLOOR_Y + 0.22, z), (1.35, 0.44, 2.5), mats['glaze'])
    frame.box((x, FLOOR_Y + 0.50, z + 1.32), (1.45, 1.0, 0.18), mats['stone'])
    if name:
        frame.finish()
    trim.box((x, FLOOR_Y + 0.51, z), (1.25, 0.14, 2.36), mats['linen'])
    trim.box((x, FLOOR_Y + 0.63, z + 0.88), (0.95, 0.15, 0.42), mats['linen'])
    trim.box((x, FLOOR_Y + 0.60, z - 0.36), (1.32, 0.08, 1.55), mats[quilt])


def furnishings(mats):
    rng = random.Random(1225)
    names = ['stone', 'glaze', 'slate', 'cloth', 'linen', 'ember', 'chime', 'frost']
    pieces = [mats[name] for name in names]
    solid = Batch(SOLID_PREFIX + 'Furnishings', pieces)
    trim = Batch(TRIM_PREFIX + 'Furnishings', pieces)
    stone, glaze, slate, cloth, linen, ember, chime, _ = pieces

    # Courtyard: a cairn older than the house, with room to walk either side.
    cairn(solid, (0, FLOOR_Y, 157), mats, rng, scale=1.5)
    for side in (-1, 1):
        solid.box((side * 7.6, FLOOR_Y + 0.22, 152.6), (3.0, 0.44, 0.6), stone)
        solid.box((side * 9.9, FLOOR_Y + 0.22, 153.6), (0.6, 0.44, 2.6), stone)

    # Central hall: pillars, a hearth, gathering benches, and the Master's dais.
    for x in (-6.4, 6.4):
        for z in (171, 182.6):
            solid.block((x, FLOOR_Y + 3.2, z), (1.1, 6.5, 1.1), (0.72, 0.72), glaze)
        for z in (174.0, 176.6):
            solid.box((x * 0.62, FLOOR_Y + 0.21, z), (2.4, 0.42, 0.55), stone)
            trim.box((x * 0.62, FLOOR_Y + 0.45, z), (2.3, 0.07, 0.50), cloth)
    solid.taper((0, FLOOR_Y + 0.25, 173.4), (1.5, 0.5, 1.5), 1.25, glaze)
    fixture('Abbey lamp', (0, FLOOR_Y + 0.56, 173.4), (1.3, 0.16, 1.3), ember)
    solid.box((0, FLOOR_Y + 0.09, 185.2), (8.4, 0.18, 4.2), stone)
    solid.box((0, FLOOR_Y + 0.42, 186.5), (2.4, 0.5, 0.8), glaze)
    solid.box((0, FLOOR_Y + 1.15, 187.0), (2.6, 1.6, 0.25), stone)
    trim.box((0, FLOOR_Y + 0.70, 186.45), (2.2, 0.07, 0.7), cloth)
    # The Order's sign: one source, and everything that receives light from it.
    trim.taper((0, FLOOR_Y + 3.9, 187.3), (0.7, 0.10, 0.7), 1, ember, tilt=(math.pi / 2, 0, 0))
    for ray in range(12):
        angle = math.tau * ray / 12
        reach = 1.35 if ray % 2 else 1.05
        trim.box(
            (math.sin(angle) * reach, FLOOR_Y + 3.9 + math.cos(angle) * reach, 187.33),
            (0.09, 0.8, 0.06),
            chime if ray % 2 else glaze,
            (0, angle, 0),
        )
    for x in (-3.6, 3.6):
        trim.box((x, FLOOR_Y + 3.4, 187.33), (1.3, 3.6, 0.05), cloth)
        trim.box((x, FLOOR_Y + 1.75, 187.30), (1.3, 0.16, 0.06), linen)

    # Scriptorium: writing desks facing the shelves.
    for z in (166.8, 170.2):
        shelf(solid, trim, -23.05, z, 0.6, 2.9, mats, rng)
    shelf(solid, trim, -17.2, 173.35, 5.0, 0.6, mats, rng)
    for x, z in ((-20.6, 159.6), (-20.6, 163.4), (-15.4, 168.0)):
        solid.box((x, FLOOR_Y + 0.40, z), (2.1, 0.80, 1.0), stone)
        solid.box((x, FLOOR_Y + 0.20, z + 1.05), (1.0, 0.40, 0.5), glaze)
        trim.box((x - 0.2, FLOOR_Y + 0.85, z), (0.9, 0.05, 0.62), linen, (0.14, 0, 0))
        trim.box((x + 0.65, FLOOR_Y + 0.88, z - 0.1), (0.32, 0.14, 0.42), cloth)
        trim.taper((x + 0.72, FLOOR_Y + 0.90, z + 0.32), (0.14, 0.18, 0.14), 0.7, ember)

    # Quiet study: a ring of cushions about a shallow bowl.
    solid.taper((-17.4, FLOOR_Y + 0.14, 182.6), (0.9, 0.28, 0.9), 1.2, glaze)
    trim.taper((-17.4, FLOOR_Y + 0.29, 182.6), (0.8, 0.05, 0.8), 0.9, ember)
    for seat in range(6):
        angle = math.tau * (seat + 0.5) / 6
        trim.taper(
            (-17.4 + 2.2 * math.sin(angle), FLOOR_Y + 0.08, 182.6 + 2.2 * math.cos(angle)),
            (0.85, 0.16, 0.85),
            0.85,
            cloth if seat % 2 else linen,
        )
    shelf(solid, trim, -23.05, 177.4, 0.6, 4.0, mats, rng)
    shelf(solid, trim, -23.05, 184.6, 0.6, 3.6, mats, rng)

    # Resident quarters at the front, stores behind a half partition.
    for x in (16.4, 19.2, 22.0):
        bed(solid, trim, None, x, 163.6, mats, quilt='cloth')
    solid.box((19.6, FLOOR_Y + 1.95, 165.4), (7.6, 3.9, 0.3), stone)
    solid.box((16.6, FLOOR_Y + 0.45, 157.0), (3.4, 0.90, 0.8), glaze)
    for index in range(3):
        trim.box((15.4 + index * 0.9, FLOOR_Y + 0.98, 157.0), (0.5, 0.16, 0.5), linen)
    for x, z, size in (
        (22.4, 167.0, 1.25),
        (22.4, 168.6, 1.1),
        (22.5, 170.2, 1.25),
        (20.9, 167.0, 1.0),
        (22.5, 172.8, 1.1),
        (21.1, 172.9, 0.9),
    ):
        solid.taper((x, FLOOR_Y + size * 0.55, z), (size, size * 1.1, size), 0.72, glaze)
        trim.taper((x, FLOOR_Y + size * 1.12, z), (size * 0.6, 0.10, size * 0.6), 0.8, slate)
    solid.box((14.6, FLOOR_Y + 0.42, 172.9), (3.6, 0.84, 0.9), stone)
    for index in range(4):
        trim.stone((13.4 + index * 0.8, FLOOR_Y + 0.97, 172.9), (0.42, 0.30, 0.36), linen, rng)

    # Travelers' guest room: the open bed, a spare cot, and somewhere to set a pack down.
    bed(solid, trim, 'Guest bed', 20.8, 185.8, mats, quilt='cloth')
    bed(solid, trim, None, 14.0, 185.8, mats, quilt='linen')
    trim.box((17.4, FLOOR_Y + 0.012, 182.0), (3.0, 0.024, 4.2), cloth)
    trim.box((17.4, FLOOR_Y + 0.020, 182.0), (2.3, 0.024, 3.4), linen)
    solid.box((22.7, FLOOR_Y + 0.38, 180.6), (1.1, 0.76, 1.8), stone)
    trim.taper((22.7, FLOOR_Y + 0.86, 180.2), (0.46, 0.20, 0.46), 1.35, glaze)
    trim.taper((22.7, FLOOR_Y + 0.90, 181.0), (0.22, 0.28, 0.22), 0.7, ember)
    solid.box((19.4, FLOOR_Y + 0.22, 174.9), (4.4, 0.44, 0.7), glaze)
    for x in (18.2, 19.6, 21.0):
        trim.box((x, FLOOR_Y + 1.7, 174.42), (0.10, 0.10, 0.22), glaze)
    trim.box((19.6, FLOOR_Y + 1.25, 174.55), (0.55, 0.8, 0.32), cloth)
    solid.finish()
    trim.finish()


def snare(spars, trim, x, z, height, mats, rng):
    """Hooked spars around an empty cradle, still waiting for a light to pass between them."""
    y = CAMP_Y
    turn = rng.uniform(0, 1)
    reach = height * 0.42
    crown = []
    for arm in range(3):
        angle = turn + math.tau * arm / 3
        dx, dz = math.sin(angle), math.cos(angle)
        foot = (x + dx * reach, y - 0.2, z + dz * reach)
        knee = (x + dx * reach * 1.12, y + height * 0.62, z + dz * reach * 1.12)
        tip = (x + dx * reach * 0.34, y + height, z + dz * reach * 0.34)
        spars.spar(foot, knee, 0.24, mats['spar'])
        spars.spar(knee, tip, 0.17, mats['spar'])
        crown.append((knee, tip))
    ring = 9
    for index in range(ring):
        a, b = (math.tau * step / ring for step in (index, index + 1))
        trim.spar(
            (x + math.sin(a) * reach * 0.5, y + height * 0.86, z + math.cos(a) * reach * 0.5),
            (x + math.sin(b) * reach * 0.5, y + height * 0.86, z + math.cos(b) * reach * 0.5),
            0.07,
            mats['spar'],
        )
        # Slack strands, several of them parted.
        length = height * rng.uniform(0.14, 0.42)
        trim.spar(
            (x + math.sin(a) * reach * 0.5, y + height * 0.86, z + math.cos(a) * reach * 0.5),
            (
                x + math.sin(a) * reach * 0.3,
                y + height * 0.86 - length,
                z + math.cos(a) * reach * 0.3,
            ),
            0.035,
            mats['hide'],
        )
    spars.taper((x, y + 0.20, z), (0.9, 0.44, 0.9), 0.7, mats['spar'], sides=6)
    trim.taper((x, y + 0.43, z), (0.52, 0.04, 0.52), 1, mats['hollow'], sides=6)


def focus_rig(spars, trim, x, z, target, lit, mats):
    """A tripod holding a crystal lens trained on the snare."""
    y = CAMP_Y
    head = (x, y + 1.9, z)
    for leg in range(3):
        angle = math.tau * leg / 3 + 0.4
        foot = (x + math.sin(angle) * 0.85, y - 0.1, z + math.cos(angle) * 0.85)
        spars.spar(foot, head, 0.11, mats['spar'])
    turn = math.atan2(target[0] - x, target[1] - z)
    trim.taper(
        (x, y + 2.15, z),
        (0.95, 0.20, 0.95),
        0.6,
        mats['lens'],
        sides=6,
        tilt=(math.pi / 2, 0, turn),
    )
    if lit:
        fixture('Clan focus shard', (x, y + 2.15, z), (0.24, 0.24, 0.24), mats['shard'])


def hunting_camp(mats):
    rng = random.Random(666)
    spars = Batch(
        SOLID_PREFIX + 'Clan rigs', [mats['spar'], mats['hide'], mats['slate'], mats['stone']]
    )
    trim = Batch(
        TRIM_PREFIX + 'Clan rigs', [mats['spar'], mats['hide'], mats['lens'], mats['hollow']]
    )
    cx, cz = CAMP
    snare(spars, trim, cx, cz, 6.4, mats, rng)
    snare(spars, trim, cx + 11.0, cz - 9.5, 4.4, mats, rng)
    snare(spars, trim, cx - 10.0, cz - 5.5, 4.0, mats, rng)
    for x, z, lit in (
        (cx - 5.5, cz + 5.0, True),
        (cx + 6.0, cz + 4.6, False),
        (cx + 1.2, cz - 7.6, True),
    ):
        focus_rig(spars, trim, x, z, (cx, cz), lit, mats)
    # Windbreaks open toward the snares, their backs to the shelf edge.
    for x, z in ((37.5, 243.5), (49.0, 251.0), (62.4, 243.5)):
        turn = math.atan2(cx - x, cz - z)
        sx, sz = math.cos(turn), -math.sin(turn)
        for part in (-1, 0, 1):
            px, pz = x + sx * part * 1.5, z + sz * part * 1.5
            spars.box(
                (px, CAMP_Y + 1.15, pz), (1.62, 2.7, 0.16), mats['hide'], (0.42, part * 0.08, turn)
            )
        for part in (-2, 2):
            px, pz = x + sx * part * 1.15, z + sz * part * 1.15
            fx, fz = px + math.sin(turn) * 0.9, pz + math.cos(turn) * 0.9
            spars.spar((px, CAMP_Y - 0.2, pz), (fx, CAMP_Y + 3.3, fz), 0.13, mats['spar'])
        trim.box(
            (x + math.sin(turn) * 1.5, CAMP_Y + 0.04, z + math.cos(turn) * 1.5),
            (2.6, 0.07, 1.2),
            mats['hide'],
            (0, 0, turn),
        )
    # A dead fire, crates, and lenses that cracked in the trying.
    for stone in range(8):
        angle = math.tau * stone / 8
        spars.stone(
            (43.4 + math.sin(angle) * 0.8, CAMP_Y + 0.10, 246.4 + math.cos(angle) * 0.8),
            (0.5, 0.36, 0.44),
            mats['stone'],
            rng,
        )
    trim.taper((43.4, CAMP_Y + 0.03, 246.4), (1.3, 0.06, 1.3), 0.8, mats['hollow'])
    for x, z, size in ((58.0, 249.0, 1.0), (59.2, 248.2, 0.8), (36.6, 238.0, 0.9)):
        spars.box(
            (x, CAMP_Y + size / 2 - 0.04, z), (size * 1.2, size, size), mats['slate'], (0, 0, x)
        )
    for _ in range(12):
        angle, reach = rng.uniform(0, math.tau), rng.uniform(1.6, 4.4)
        size = rng.uniform(0.14, 0.32)
        trim.taper(
            (cx + math.sin(angle) * reach, CAMP_Y + 0.05, cz + math.cos(angle) * reach),
            (size, 0.10, size * 1.4),
            0.4,
            mats['lens'],
            sides=5,
            tilt=(rng.uniform(-0.3, 0.3), 0.2, angle),
        )
    spars.finish()
    trim.finish()


def pass_mouth(mats, prefix, at, facing, extra_cairns=()):
    """Two leaning fins around a dark cleft; `facing` is the z direction out of it."""
    x, y, z = at
    rng = random.Random(27)
    fins = Batch(
        prefix + 'Pass fins', [mats['ice'], mats['shadow ice'], mats['stone'], mats['glaze']]
    )
    for side in (-1, 1):
        for depth, height, width in ((0.0, 8.2, 2.6), (1.9, 5.6, 1.9), (3.4, 3.4, 1.4)):
            fins.block(
                (x + side * (3.1 + depth * 0.25), y + height / 2 - 0.5, z + facing * depth),
                (width, height, 2.2),
                (0.45, 0.6),
                mats['ice'] if depth == 1.9 else mats['shadow ice'],
                (facing * 0.05, side * -0.14, side * rng.uniform(0.05, 0.2)),
            )
    fins.block((x, y + 5.9, z - facing * 0.2), (5.6, 2.6, 2.4), (0.7, 0.6), mats['shadow ice'])
    fins.box((x, y + 2.4, z - facing * 0.55), (5.0, 5.4, 0.3), mats['shadow ice'])
    for side in (-1, 1):
        cairn(fins, (x + side * 4.6, y, z + facing * 5.4), mats, rng)
    for cx, cz in extra_cairns:
        cairn(fins, (cx, y, cz), mats, rng)
    chimes = Batch(prefix.replace('solid', 'trim') + 'Pass chimes', [mats['chime']])
    chime_pole(fins, chimes, (x + 4.7, y, z + facing * 6.8), -1, mats, rng)
    fins.finish()
    chimes.finish()
    hollow = Batch(prefix.replace('solid', 'trim') + 'Pass hollow', [mats['hollow']])
    hollow.block((x, y + 2.2, z - facing * 0.36), (4.4, 4.6, 0.08), (0.55, 1), mats['hollow'])
    hollow.finish()


def solids():
    return {obj.name for obj in bpy.context.scene.objects if ' solid ' in obj.name}


def build():
    """Build the Area and return the names its collision companion keeps."""
    mats = palette()
    terrain(mats)
    distant_peaks(mats)
    pass_mouth(mats, SOLID_PREFIX, (0, 0, -6.0), 1)
    trail_markers(mats)
    abbey_shell(mats)
    lamps(mats)
    furnishings(mats)
    fellow_trail(mats)
    hunting_camp(mats)
    return solids()


# Matches PASS_MOUTH in crates/plutonian-game/src/clara_abbey.rs.
SURFACE_PASS = (-110.0, -1.46, 529.2)


def build_pass():
    """Build the Surface side of the pass in world coordinates."""
    mats = palette()
    pass_mouth(
        mats, 'Pass solid ', SURFACE_PASS, -1, [(-123.4, 499.0), (-123.8, 511.0), (-120.6, 521.5)]
    )
    return solids()
