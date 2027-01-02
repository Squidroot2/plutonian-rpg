"""Build Nivalis's outer cliffs and sealed gate in world coordinates."""

import math
import random
from itertools import pairwise

import bpy
from asset_helpers import box, material
from mathutils import Vector

SOLID_PREFIX = 'Perimeter solid '
TRIM_PREFIX = 'Perimeter trim '

# Bevy coordinates. The two profiles also define the start of the South Basin tunnel.
CAVE_MOUTH = (83.95, 14, 3.5, -1.83, 4.7)
CAVE_APPROACH = (89, 14, 3.3, -2.48, 4.6)
TUNNEL_RING = (
    (-1, 0),
    (-0.37, 0),
    (0.29, 0),
    (1, 0),
    (1.04, 0.38),
    (0.81, 0.82),
    (0.18, 1),
    (-0.46, 0.94),
    (-0.91, 0.69),
    (-1.03, 0.31),
)


# The shelf cliffs open here onto the canyon that winds west to the worm nest.
WORM_CANYON_BREACH = ((-63, -70), (-57, -79))
# The northeast shelf cliffs open here onto the sheltered cut-ice spur to the Ice Vault.
ICE_VAULT_BREACH = ((22, -130.75), (34, -130.72))
# The eastern shelf cliffs open here onto the curving northeast mountain trail.
BEACON_TRAIL_BREACH = ((47, -84), (47, -60))
# From the south side of the breach, around the nest cove and back to its north side.
# Two bends keep the cove out of sight until the last leg.
WORM_CANYON_PATH = (
    WORM_CANYON_BREACH[0],
    (-74, -76),
    (-78.5, -89.5),
    (-87, -89),
    (-92, -79),
    (-97, -73),
    (-106, -69.5),
    (-121, -69),
    (-128, -76),
    (-129, -86),
    (-123, -95),
    (-113, -101),
    (-100, -100),
    (-88, -97),
    (-72, -96.5),
    (-67.5, -80),
    WORM_CANYON_BREACH[1],
)


def is_perimeter(name):
    return name.startswith((SOLID_PREFIX, TRIM_PREFIX))


def mesh(name, vertices, faces, materials, indices=None):
    data = bpy.data.meshes.new(name)
    data.from_pydata([(x, -z, y) for x, y, z in vertices], [], faces)
    data.update()
    for mat in materials:
        data.materials.append(mat)
    if indices:
        for face, index in zip(data.polygons, indices):
            face.material_index = index
    obj = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def sample_path(path):
    """Keep the corner vertices and subdivide long runs for the changing crest."""
    points = [Vector(point) for point in path]
    sampled = [points[0]]
    for start, end in pairwise(points):
        count = math.ceil((end - start).length / 8.0)
        sampled.extend(start.lerp(end, step / count) for step in range(1, count + 1))
    return sampled


def outward_edge(a, b):
    direction = (b - a).normalized()
    return Vector((direction.y, -direction.x))


def cliff(name, path, materials, rng, depth_scale=None, crest_limit=None, rng_at=None, breaches=()):
    """Use one welded, steep inside face and an irregular mountain profile behind it.

    Each breach in ``breaches`` names two path corners whose connecting run is left open
    and capped. The profiles inside it still draw from rng, so the remaining cliffs keep
    their shape.
    """
    vertices, faces, indices = [], [], []
    points = sample_path(path)
    for index, point in enumerate(points):
        incoming = outward_edge(points[index - 1], point) if index else None
        outgoing = outward_edge(point, points[index + 1]) if index + 1 < len(points) else None
        if incoming is None or outgoing is None:
            outward = outgoing if incoming is None else incoming
        else:
            # Offset in the bisector so the profiles meet without a wedge at bends.
            outward = (incoming + outgoing) / (1 + incoming.dot(outgoing))
        source = rng_at(point) if rng_at else rng
        peak = source.uniform(18, 31)
        if crest_limit is not None:
            peak = min(peak, crest_limit(point))
        profile = [
            (0, -8),
            (0, source.uniform(4, 9)),
            (1.1, peak * 0.69),
            (source.uniform(2.2, 4.4), peak),
            (source.uniform(7, 11), peak * source.uniform(0.72, 0.96)),
            (source.uniform(14, 19), source.uniform(1, 6)),
            (17, -8),
        ]
        scale = depth_scale(point) if depth_scale is not None else 1.0
        for setback, height in profile:
            x, z = point + outward * setback * scale
            vertices.append((x, height, z))

    width = len(profile)
    faces.append(tuple(range(width - 1, -1, -1)))
    indices.append(0)
    opening = set()
    for breach in breaches:
        first, last = (points.index(Vector(corner)) for corner in breach)
        opening.update(range(first, last))
        faces.append(tuple(range(first * width, (first + 1) * width)))
        faces.append(tuple(range((last + 1) * width - 1, last * width - 1, -1)))
        indices.extend([0, 0])
    for start in range(0, len(vertices) - width, width):
        source = rng_at(points[start // width + 1]) if rng_at else rng
        for j in range(width):
            a, b = start + j, start + (j + 1) % width
            choices = (0, 0, 1, 1, 2) if 1 <= j <= 4 else (0, 0, 1)
            finish = source.choices(choices, k=2)
            if start // width in opening:
                continue
            faces.extend([(a, b, a + width), (b, b + width, a + width)])
            indices.extend(finish)
    faces.append(tuple(range(len(vertices) - width, len(vertices))))
    indices.append(0)
    return mesh(SOLID_PREFIX + name, vertices, [face[::-1] for face in faces], materials, indices)


def cave_collar(materials):
    """Collide around the authored cave opening, overlapping the tunnel shell."""
    outer = [
        (7.6, -8),
        (12, -8),
        (16, -8),
        (20.4, -8),
        (20.4, -0.6),
        (20.4, 16),
        (16, 23),
        (11.5, 20),
        (7.6, 15),
        (7.6, 0),
    ]
    vertices = []
    # Keep the headwall front proud of the adjoining cliff faces (z=83.85) so the two never share a plane.
    for depth in (83.65, 85.15):
        t = (depth - CAVE_MOUTH[0]) / (CAVE_APPROACH[0] - CAVE_MOUTH[0])
        center, width, floor, height = [
            a + (b - a) * t for a, b in zip(CAVE_MOUTH[1:], CAVE_APPROACH[1:])
        ]
        vertices.extend((x, y, depth) for x, y in outer)
        vertices.extend(
            (center + dx * (width - 0.055), floor + v * (height - 0.055) - 0.025, depth)
            for dx, v in TUNNEL_RING
        )

    count = len(outer)
    faces, indices = [], []
    for i in range(count):
        j = (i + 1) % count
        front = (i, j, j + count, i + count)
        back = tuple(k + 2 * count for k in front)
        for strip, mat_index in [
            (front, [0, 1, 0, 1, 2][i % 5]),
            (back[::-1], 0),
            ((front[0], back[0], back[1], front[1]), 0),
            ((front[2], back[2], back[3], front[3]), 1),
        ]:
            a, b, c, d = strip
            faces.extend([(a, b, c), (a, c, d)])
            indices.extend([mat_index] * 2)
    return mesh(
        SOLID_PREFIX + 'Cavern headwall',
        vertices,
        [face[::-1] for face in faces],
        materials,
        indices,
    )


def gate(materials):
    ceramic, alloy, amber = materials

    def part(name, at, size, material, solid=True):
        x, y, z = at
        width, height, depth = size
        return box(
            (SOLID_PREFIX if solid else TRIM_PREFIX) + name,
            (x, -z, y),
            (width, depth, height),
            material,
        )

    center = -30
    for side, label in [(-1, 'west'), (1, 'east')]:
        x = center + side * 6.55
        part(f'Gate {label} buttress', (x, 3.1, 27.65), (4.3, 12.4, 5.1), ceramic)
        part(f'Gate {label} infill', (center + side * 7.35, 5.4, 28.2), (4.1, 18.4, 3.4), ceramic)
        # Keep the jamb face proud of the buttress face (z=25.1) so the two never share a plane.
        part(f'Gate {label} jamb', (center + side * 5.12, 2.45, 26.0), (0.75, 9.9, 2.2), alloy)
        part('Gate lamp housing', (x, 3.6, 25.03), (0.8, 3.5, 0.32), alloy, False)
        part('Gate amber lamp', (x, 3.6, 24.85), (0.19, 2.3, 0.10), amber, False)
    part('Gate header', (center, 8.45, 27.0), (13.4, 4.2, 4.0), ceramic)
    part('Gate header trim', (center, 7.06, 24.91), (11.0, 0.28, 0.22), alloy, False)
    for offset in (-1.0, 0, 1.0):
        part('Gate lintel lamp', (center + offset, 8.85, 24.95), (0.24, 0.34, 0.12), amber, False)

    part('Gate lift housing', (center, 12.9, 27.0), (11.5, 5.0, 3.4), ceramic)
    for side in (-1, 1):
        part('Gate lift rail', (center + side * 4.85, 12.7, 25.22), (0.26, 4.6, 0.2), alloy, False)


def gate_leaf(materials):
    ceramic, alloy, enamel = materials
    leaf = box('Nivalis gate leaf', (0, 0, 0), (10.05, 1.10, 8.7), alloy)
    for offset in (-4.0, -2.0, 0, 2.0, 4.0):
        panel = box('Gate leaf panel', (offset, 0.59, 0.05), (1.68, 0.12, 7.35), enamel)
        panel.parent = leaf
    for height in (-1.3, 2.0):
        band = box('Gate leaf band', (0, 0.67, height), (9.7, 0.14, 0.20), ceramic)
        band.parent = leaf


def clear():
    for obj in list(bpy.context.scene.objects):
        if is_perimeter(obj.name):
            data = obj.data
            bpy.data.objects.remove(obj, do_unlink=True)
            if data.users == 0:
                bpy.data.meshes.remove(data)
    for mat in list(bpy.data.materials):
        if mat.name.startswith('Rim ') and mat.users == 0:
            bpy.data.materials.remove(mat)


def build():
    clear()
    rock = material('Rim basalt', (0.045, 0.060, 0.088), roughness=0.82)
    ice = material('Rim blue ice', (0.079, 0.137, 0.197), metal=0.25, roughness=0.4)
    frost = material('Rim frost seams', (0.115, 0.185, 0.237), metal=0.2, roughness=0.78)
    rng = random.Random(137)

    # Follow the playable shelf on the inside and build the ridges outward from it.
    # The southwestern wall and the cavern collar connect the ends of the cliffs.
    shelf = [
        (-37.3, 27),
        (-46, 27),
        (-46.5, 8),
        (-45.5, -18),
        (-47, -48),
        (-55, -53),
        (-62, -60),
        (-63, -70),
        (-57, -79),
        (-47, -85),
        (-46, -94),
        (-47, -108),
        (-46, -125),
        (-40, -130.7),
        (-13, -130.8),
        (13, -130.8),
        (22, -130.75),
        (34, -130.72),
        (40, -130.7),
        (46, -125),
        (47, -104),
        (47, -84),
        (47, -60),
        (47, -44),
        (46, -22),
        (47, 9),
        (46, 27),
        (19.3, 27),
    ]
    east = [
        (19.3, 27),
        (20.2, 30),
        (26.3, 41),
        (30.2, 51),
        (30.2, 62),
        (29.2, 74),
        (27.2, 83.85),
        (19.7, 83.85),
    ]
    west = [
        (8.3, 83.85),
        (-15.3, 83.85),
        (-23.2, 74),
        (-26.2, 62),
        (-28.2, 51),
        (-25.2, 41),
        (-20.2, 30),
        (-19.3, 27),
        (-22.7, 27),
    ]
    materials = (rock, ice, frost)
    cliff(
        'Shelf cliffs',
        shelf + east[1:],
        materials,
        rng,
        breaches=(WORM_CANYON_BREACH, ICE_VAULT_BREACH, BEACON_TRAIL_BREACH),
    )
    # The canyon doubles back on itself, so its walls stay thin until the cove opens out.
    cliff(
        'Worm canyon cliffs',
        WORM_CANYON_PATH,
        materials,
        random.Random(1290),
        depth_scale=lambda point: 0.25 + 0.75 * max(0, min(1, (-94 - point.x) / 12)),
    )
    # Leave a clear crossing road behind the basin rim, before the road bends west.
    cliff(
        'Basin west cliffs',
        west,
        materials,
        rng,
        depth_scale=lambda point: 0.18 + 0.82 * max(0, min(1, (point.y - 50) / 19)),
    )
    cave_collar(materials)
    gate(
        (
            material('Rim ceramic', (0.096, 0.122, 0.153), metal=0.25, roughness=0.48),
            material('Rim aged alloy', (0.169, 0.237, 0.268), metal=0.46),
            material('Rim amber signal', (0.95, 0.36, 0.10), emission=3.0),
        )
    )
