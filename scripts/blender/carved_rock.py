"""Shared helpers for interiors carved out of solid rock.

Local Bevy coordinates (x, y, z) map to Blender (x, -z, y).
"""

import math
import random
from collections.abc import Callable, Collection, Sequence
from dataclasses import dataclass
from itertools import pairwise

import bpy
from high_ice import Outline, fixture, sample_rim, smoothstep
from mathutils import Vector
from mathutils.geometry import delaunay_2d_cdt


def blend_headroom(rooms, x, z):
    """Distance from floor to roof away from the walls, blended between rooms.

    Each room is ((west, east), (north, south), metres).
    """
    total = weights = 0
    for (west, east), (north, south), height in rooms:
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
        raise RuntimeError('The rock outline crosses itself')
    for face in faces:
        x, z = (sum(verts[index][axis] for index in face) / 3 for axis in (0, 1))
        if outline.contains(x, z):
            yield [origins[index][0] for index in face], x, z


@dataclass(frozen=True)
class CarvedRock:
    """Floor, walls and roof of every room inside one outline, so no seams part them.

    `mats` needs 'rock' and 'dark rock' everywhere, 'worn' for the floor,
    and 'seep' and 'rime' for stained walls.
    """

    solid_prefix: str
    # The rock outline, in order around every room.
    rim: Sequence[tuple[float, float]]
    # Rim corners whose following edge stays straight instead of wandering.
    straight: Collection[tuple[float, float]]
    seed: int
    # Walking height at (x, z).
    floor: Callable[[float, float], float]
    # Distance from floor to roof at (x, z), away from the walls.
    headroom: Callable[[float, float], float]
    # Whether the floor at (x, z) shows wear.
    worn: Callable[[float, float], bool]
    # Share of wall facets at (x, z) that are seep or rime instead of rock.
    stained: Callable[[float, float], float]

    def build(self, mats):
        """Link the three sheets, which share the outline's points, and return that outline."""
        rng = random.Random(self.seed)
        floor, headroom = self.floor, self.headroom
        outline = Outline(sample_rim(self.rim, self.straight, rng))
        rim = outline.points
        count = len(rim)

        ground = [*rim, *spread(outline, 2.1, 0.8, rng)]
        faces = []
        for face, x, z in fill(outline, ground):
            faces.append(
                (face, 'worn' if self.worn(x, z) else rng.choice(['rock', 'rock', 'dark rock']))
            )
        sheet(
            self.solid_prefix + 'Rock floor',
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
            self.solid_prefix + 'Rock roof',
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
            stained = self.stained(middle.x, middle.y)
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
                        if rng.random() < stained
                        else rng.choice(['rock', 'rock', 'dark rock'])
                    )
                    faces.append((face, mat))
        sheet(
            self.solid_prefix + 'Rock walls',
            mats,
            ('rock', 'dark rock', 'seep', 'rime'),
            verts,
            faces,
            upward=None,
        )
        return outline


def seam(
    solid,
    veins,
    at,
    toward,
    mats,
    rng,
    *,
    crystal='methane',
    glow='Mine seam glow',
    width=3.0,
    height=2.6,
    count=8,
):
    """Broken rock under leaning `crystal`, growing out of a wall along `toward`.

    `glow` names the fixture the game binds a light to.
    """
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
            mats[crystal],
        )
    fixture(
        glow,
        (x + dx * 1.2, y + height * 0.55, z + dz * 1.2),
        (0.16, 0.34, 0.16),
        mats[crystal],
    )
