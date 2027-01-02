"""Shared high-ice terrain and batching helpers for the outdoor Areas beyond Nivalis Basin.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y).
"""

import math
import random
from collections.abc import Callable, Collection, Sequence
from dataclasses import dataclass
from itertools import pairwise

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector
from mathutils.geometry import delaunay_2d_cdt

WALL_RUN = 1.2
SOLID_REACH = 7.0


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

    def shard(self, start, end, width, top, mat, *, sides=6):
        """A faceted cone from `start` to `end`, narrowing to `top` of its width."""
        a, b = (Vector((x, -z, y)) for x, y, z in (start, end))
        run = b - a
        turn = run.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        made = bmesh.ops.create_cone(
            self.mesh,
            cap_ends=True,
            segments=sides,
            radius1=width / 2,
            radius2=width / 2 * top,
            depth=run.length,
            matrix=Matrix.Translation((a + b) / 2) @ turn,
        )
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


def sample_rim(rim, straight, rng):
    """Subdivide the rim; natural edges wander while masonry edges stay straight."""
    points = []
    for start, end in zip(rim, [*rim[1:], rim[0]]):
        run = Vector(end) - Vector(start)
        count = math.ceil(run.length / 3.2)
        keep = start in straight or start == rim[-1]
        side = Vector((run.y, -run.x)).normalized()
        for step in range(count):
            wander = 0 if keep or step == 0 else rng.uniform(-0.4, 0.4)
            points.append(Vector(start) + run * step / count + side * wander)
    return points


class Outline:
    def __init__(self, points):
        self.points = points
        # Plain floats: these loops run for every scattered point, and vector access is slow.
        self.edges = [
            (a.x, a.y, b.x - a.x, b.y - a.y) for a, b in zip(points, [*points[1:], points[0]])
        ]

    def distance(self, x, z):
        best = math.inf
        for ax, az, dx, dz in self.edges:
            px, pz = x - ax, z - az
            t = (px * dx + pz * dz) / (dx * dx + dz * dz)
            t = 0 if t < 0 else min(t, 1)
            gap = (px - dx * t) ** 2 + (pz - dz * t) ** 2
            best = min(best, gap)
        return math.sqrt(best)

    def contains(self, x, z):
        inside = False
        for ax, az, dx, dz in self.edges:
            if (az > z) != (az + dz > z) and x < dx * (z - az) / dz + ax:
                inside = not inside
        return inside


@dataclass(frozen=True)
class IceField:
    """One triangulated sheet: walking ice inside `rim`, and cliffs climbing away outside it."""

    solid_name: str
    far_name: str
    # The walkable edge, in order around the region. Ice rises from it everywhere.
    rim: Sequence[tuple[float, float]]
    # Rim corners whose following edge stays straight instead of wandering.
    straight: Collection[tuple[float, float]]
    # Broad ice masses behind the rim: (x, z, spread, height).
    massifs: Sequence[tuple[float, float, float, float]]
    # (left, right, near, far) limits of the scattered points.
    bounds: tuple[float, float, float, float]
    seed: int
    # Walking height at (x, z), defined everywhere so the cliffs can rise from it.
    ground: Callable[[float, float], float]
    trail_distance: Callable[[float, float], float]
    # Repaint a walkable face at (x, z) from the material already picked for it.
    surface: Callable[[float, float, str], str] = lambda _x, _z, mat: mat
    # Mean height of the first steep face above the rim.
    wall: Callable[[float, float], float] = lambda _x, _z: 3.4
    # Rim corners whose following edge opens onto adjoining terrain instead of a cliff.
    open_edges: Collection[tuple[float, float]] = ()
    # Optional predicate excluding outside cliff points (for joining onto existing terrain).
    allow_outside: Callable[[float, float], bool] = lambda _x, _z: True

    def cliff(self, x, z, distance, rng):
        """Height of the ice at a distance outside the rim."""
        wall = self.wall(x, z) + 0.7 * math.sin(x * 0.31 + z * 0.17) + 0.5 * math.sin(z * 0.43)
        rise = wall * min(distance / WALL_RUN, 1)
        if distance > WALL_RUN + 0.2:
            rise += rng.uniform(-0.3, 0.9) * min(distance / 5, 2.2)
        for cx, cz, spread, height in self.massifs:
            gap = math.hypot(x - cx, z - cz) / spread
            rise += height * math.exp(-gap * gap) * smoothstep(WALL_RUN, 13, distance)
        return self.ground(x, z) + rise - 30 * smoothstep(9, 48, distance)

    def build(self, mats):
        """One triangulated sheet: level walking ice inside the rim and cliffs outside it."""
        rng = random.Random(self.seed)
        straight = set(self.straight) | set(self.open_edges)
        outline = Outline(sample_rim(self.rim, straight, rng))
        rim_count = len(outline.points)
        points = list(outline.points)
        heights = [self.ground(p.x, p.y) for p in points]
        offsets = [0.0] * rim_count
        left, right, near, far = self.bounds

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
            heights.append(self.ground(x, z))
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
                    if (
                        outline.contains(at.x, at.y)
                        or distance < ring * 0.6
                        or not self.allow_outside(at.x, at.y)
                    ):
                        continue
                    points.append(at)
                    heights.append(self.cliff(at.x, at.y, distance, rng))
                    offsets.append(distance)
        for spacing, low, high in ((3.4, 4.6, 14), (9, 14, 62)):
            for x, z, distance in scatter(
                spacing, lambda inside, d, low=low, high=high: not inside and low < d <= high
            ):
                if not self.allow_outside(x, z):
                    continue
                points.append(Vector((x, z)))
                heights.append(self.cliff(x, z, distance, rng))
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
            if not inside and (longest > 30 or not self.allow_outside(x, z)):
                continue
            a, b, c = (Vector((px, -pz, py)) for px, py, pz, _ in corners)
            steepness = (b - a).cross(c - a).normalized().z
            if inside:
                mat = (
                    'trail'
                    if self.trail_distance(x, z) < 1.7
                    else rng.choice(['ice', 'ice', 'frost'])
                )
                mat = self.surface(x, z, mat)
            elif abs(steepness) > 0.78:
                mat = 'frost'
            else:
                mat = rng.choice(['shadow ice', 'shadow ice', 'ice'])
            reach = min(corner[3] for corner in corners)
            if not inside and reach < 0.5 and abs(steepness) > 0.6:
                raise RuntimeError(f'Climbable wall at ({x:.1f}, {z:.1f}): {steepness:.2f}')
            (solid if inside or reach < SOLID_REACH else distant).append((face, mat))
        names = ['ice', 'shadow ice', 'frost', 'trail']
        for name, chosen in ((self.solid_name, solid), (self.far_name, distant)):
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


def distant_peaks(mats, name, seed, centre, reaches, keep=lambda _x, _z: True):
    """Ring a field with far mountains; `reaches` is their (nearest, farthest) distance.

    `keep` drops peaks by (x, z) without disturbing the rest, so rings can join.
    """
    rng = random.Random(seed)
    peaks = Batch(name, [mats['shadow ice'], mats['ice']])
    for index in range(16):
        angle = math.tau * index / 16 + rng.uniform(-0.12, 0.12)
        reach = rng.uniform(*reaches)
        height = rng.uniform(55, 105)
        at = (
            centre[0] + reach * math.cos(angle),
            height / 2 - 34,
            centre[1] + reach * math.sin(angle),
        )
        size = (rng.uniform(50, 85), height, rng.uniform(45, 75))
        top, mat = rng.uniform(0.05, 0.25), rng.choice(peaks.materials)
        tilt = (rng.uniform(-0.12, 0.12), rng.uniform(-0.12, 0.12), rng.uniform(0, 3))
        if keep(at[0], at[2]):
            peaks.taper(at, size, top, mat, sides=6, tilt=tilt)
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
