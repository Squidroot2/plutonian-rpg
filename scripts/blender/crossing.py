"""Authored terrain and caravan models for the Listening Flats."""

import math
import random
from itertools import pairwise

import bpy
import perimeter
from asset_helpers import box, cone, ico, material
from mathutils import Vector

MODELS = [
    'listening_flats',
    'listening_flats_collision',
    'nivalis_gate',
    'vellik',
    'crossing_wagon',
]
# Eastward sections (x, north wall, south wall, crown). Offset throats
# screen each colony from the previous room. Floor and vault share the rim.
CAVE_SECTIONS = [
    (-35, 195, 205, 5.6),
    (-27, 195, 205, 5),
    (-21, 189, 211, 9),
    (-11, 188, 210, 10),
    (-6, 190, 203, 8),
    (0, 202, 209, 5),
    (7, 202, 209, 5),
    (13, 193, 215, 7.6),
    (25, 192, 216, 7.2),
    (38, 193, 215, 7.6),
    (44, 194, 207, 6),
    (50, 188, 195, 5),
    (57, 188, 195, 5),
    (63, 187, 211, 11),
    (75, 185, 214, 14),
    (85, 188, 211, 12),
    (90, 194, 206, 8),
]
CAVE_RIM = [(x, north) for x, north, _, _ in CAVE_SECTIONS] + [
    (x, south) for x, _, south, _ in reversed(CAVE_SECTIONS)
]
# A cutting east of the inn's forecourt leads to the Trapper's pass (trapper_ridge.py).
TRAPPER_BRANCH = [
    (-79.2, 473),
    (-66, 474.5),
    (-62, 478),
    (-62, 484),
    (-66, 487.5),
    (-79.5, 489),
]
RIM = [
    (-25, 26.8),
    (-25, 47),
    (-36, 57),
    (-37, 73),
    (-43, 98),
    (-62, 112),
    (-91, 112),
    (-95, 129),
    (-84, 156),
    (-36, 194),
    *CAVE_RIM,
    (-16, 236),
    (-26, 268),
    (-70, 300),
    (-76, 332),
    (-49, 365),
    (-22, 392),
    (-31, 427),
    (-79, 466),
    *TRAPPER_BRANCH,
    (-80, 514),
    (-92, 532),
    (-126, 528),
    (-132, 484),
    (-111, 443),
    (-76, 407),
    (-90, 389),
    (-126, 364),
    (-130, 315),
    (-111, 273),
    (-65, 235),
    (-76, 219),
    (-119, 190),
    (-131, 157),
    (-115, 126),
    (-111, 112),
    (-126, 97),
    (-128, 57),
    (-132, 23),
    (-129, -17),
    (-115, -34),
    (-88, -29),
    (-73, -7),
    (-77, 36),
    (-57, 45),
    (-42, 50),
    (-38, 44),
    (-35, 26.8),
]
FLOOR = -1.46
# Lamps from the overlook turn to the inn (x, z, repair ID). Dead ones carry the
# ID that saves use; it must match REPAIRABLE_WAYSTONES in crossing/waystones.rs.
ROAD_WAYSTONES = [
    (-106.6, 132.5, None),
    (-78.7, 179.3, 'waystone_first_basin'),
    (-46.1, 221.9, None),
    (-60.7, 264.3, 'waystone_past_cave'),
    (-101.0, 299.7, 'waystone_west_bend'),
    (-92.4, 347.5, None),
    (-58.7, 387.2, 'waystone_inn_bend'),
    (-85.1, 444.3, None),
]


def block(box, name, at, size, mat):
    x, y, z = at
    width, height, depth = size
    return box(name, (x, -z, y), (width, depth, height), mat)


def flats():
    ice = material('Worn graphite ice', (0.081, 0.146, 0.211), metal=0.22)
    basalt = material('Crossing basalt', (0.053, 0.068, 0.105))
    frost = material('Crossing frost', (0.145, 0.224, 0.295))
    pale = material('Beacon glass', (0.12, 0.63, 0.72), emission=3.1)
    bronze = material('Old wagon metal', (0.19, 0.15, 0.12), metal=0.40)
    rng = random.Random(583)
    ground = [(x, FLOOR, z) for x, z in RIM]
    face = tuple(reversed(range(len(ground))))
    perimeter.mesh('Flats solid Floor', ground, [face], [ice])

    # Keep a notch low enough to see Charon from the overlook across the shelf.
    def crest_limit(at):
        return 19 if -116 <= at.x <= -98 and at.y < 0 else 31

    # The first jamb and the five samples to (−16, 236) replace the six
    # original cliff profiles. Give the detour its own stream so the rest
    # of the rim and the roadside ice fins keep their authored shapes.
    cave_rng = random.Random(659)
    detour = {tuple(point) for point in perimeter.sample_path(CAVE_RIM)[1:]}
    # The jambs and the wall beyond keep the five profiles the straight run had.
    branch_rng = random.Random(1138)
    branch = {tuple(point) for point in perimeter.sample_path(TRAPPER_BRANCH)[1:-1]}

    def rim_rng(point):
        if tuple(point) in branch:
            return branch_rng
        return cave_rng if tuple(point) in detour else rng

    perimeter.cliff(
        'Listening Flats cliffs',
        RIM,
        (basalt, ice, frost),
        rng,
        depth_scale=lambda _: 0.45,
        crest_limit=crest_limit,
        rng_at=rim_rng,
    )

    # The approach is wide enough for the wagons and leaves the crossing open after arrival.
    road = [
        (-30, 28),
        (-32.5, 42),
        (-36.5, 49.5),
        (-47, 57),
        (-61, 63),
        (-75, 67),
        (-89, 73),
        (-103, 78),
        (-107.5, 89),
        (-99, 97),
        (-82, 96),
        (-76.5, 94),
        (-65, 88),
        (-62, 72),
        (-61, 63),
    ]
    track_ice = material('Compressed crossing ice', (0.105, 0.182, 0.237), metal=0.30)
    road_mesh(road, track_ice, width=5.0)
    road_mesh(
        [(-107.5, 89), (-109, 99), (-112, 102), (-115, 100)],
        track_ice,
        name='Track to the overlook',
    )
    for j, (x, z) in enumerate(road[:-1]):
        if j % 2:
            continue
        normal = road_normal(road, j)
        for side in (-1, 1):
            dx, dz = normal * side * 3.4
            waystone(x + dx, z + dz, basalt, pale)
    for x, z, sx, sz, height in [
        (-69, 50, 5, 4, 3.0),
        (-80, 57, 6, 4, 4.1),
        (-84, 81, 8, 5, 4.6),
        (-71, 85, 5, 4, 3.4),
        (-98, 54, 5, 7, 6.0),
        (-89, 19, 6, 4, 9.4),
        (-63, 98, 6, 4, 4.2),
        (-54, 74, 6, 4, 5.1),
        (-120, 102, 3, 3, 3.2),
        (-97, 103, 4, 4, 3.4),
        (-92, 47, 3, 3, 2.5),
        (-126, 37, 4, 8, 6.0),
        (-99, 2, 5, 7, 4.4),
        (-82, -7, 6, 9, 12),
        (-123, -17, 5, 7, 10),
    ]:
        shard = ico(
            'Flats solid Ice fin',
            (x, -z, FLOOR + 0.1),
            (sx, sz, height),
            rng.choice([ice, frost, basalt]),
            1,
        )
        shard.rotation_euler.y = rng.uniform(-0.2, 0.2)

    road_mesh(
        [
            (-107.5, 89),
            (-104, 103),
            (-103, 114),
            (-104, 126),
            (-104, 150),
            (-94, 171),
            (-70, 189),
            (-48, 210),
            (-39, 233),
            (-50, 253),
            (-74, 271),
            (-95, 291),
            (-104, 315),
            (-102, 339),
            (-87, 359),
            (-63, 375),
            (-51, 395),
            (-57, 415),
            (-77, 433),
            (-98, 453),
            (-109, 474),
            (-109, 500),
        ],
        track_ice,
        name='Track to the crossing inn',
    )
    road_mesh(
        [(-106, 477), (-96, 480.5), (-82, 481.5), (-66, 481)],
        track_ice,
        name='Track to the trapper pass',
        width=2.2,
    )
    # Alternate sides of the inn track. The dead lamps start at the first basin.
    for x, z, repair_id in ROAD_WAYSTONES:
        waystone(x, z, basalt, pale, repair_id, bronze)
    bat_cave(basalt, ice, frost, pale)
    ilo_camp(basalt, ice, frost, bronze)
    inn(basalt, frost, bronze)
    cairn(box, ico, basalt, bronze, pale)
    overlook(basalt, frost, box, bronze, pale)


def waystone(x, z, basalt, pale, repair_id=None, cell=None):
    block(box, 'Flats solid Crossing waystone', (x, FLOOR + 0.58, z), (0.56, 1.2, 0.56), basalt)
    # Dead lamps keep the working glass. The game darkens it until they are
    # repaired, so a relit lamp matches its neighbours.
    glass = f'Dead waystone glass {repair_id}' if repair_id else 'Crossing waystone glass'
    block(box, glass, (x, FLOOR + 1.2, z), (0.28, 0.24, 0.28), pale)
    if repair_id:
        spent = cone(f'Spent cell {repair_id}', (x, -z, FLOOR + 1.37), 0.085, 0.2, cell, 0.07)
        spent.rotation_euler.y = 0.18


def bat_cave(basalt, ice, frost, pale):
    # Closed rock vault. Each cross section overlaps both cliff faces, including
    # the setback above the vertical wall. The shelf floor runs under it intact.
    vertices, faces, indices = [], [], []
    for x, north, south, crown in CAVE_SECTIONS:
        middle = (north + south) / 2
        profile = [
            (north - 2, 1.1),
            (north + 1, crown - 1.8),
            (middle, crown),
            (south - 1, crown - 1.3),
            (south + 2, 1.4),
            (south + 2, 15),
            (middle + 1, crown + 11),
            (north - 2, 14),
        ]
        start = len(vertices)
        width = len(profile)
        vertices.extend((x, y, z) for z, y in profile)
        if start:
            for i, shade in enumerate((0, 1, 0, 2, 0, 1, 2, 0)):
                a, b = start + i, start + (i + 1) % width
                faces.extend([(a - width, a, b), (a - width, b, b - width)])
                indices.extend((shade, (shade + 1) % 3))
    faces.extend([tuple(range(width)), tuple(reversed(range(start, start + width)))])
    indices.extend([0, 0])
    perimeter.mesh('Flats solid Bat cave vault', vertices, faces, [basalt, ice, frost], indices)

    # Flat undersides give the hooked feet a stable contact plane.
    for hold, anchors in [
        (6, [(-19, 196)]),
        (5.4, [(17, 201), (26, 207), (35, 201)]),
        (9, [(67, 197), (75, 193), (76, 206), (83, 200)]),
    ]:
        for x, z in anchors:
            cone('Flats solid Roost', (x, -z, hold + 2.75), 1.05, 5.5, basalt, top=2.8)

    for x, z in [(21, 209), (31, 199)]:
        cone('Flats solid Gallery column', (x, -z, 3), 1.65, 10, basalt, top=1.1)
        cone('Flats solid Column fan', (x, -z, 6), 1.1, 3, ice, top=3.1)

    skin = material('Cast wing skin', (0.37, 0.21, 0.18))
    rng = random.Random(1070)
    for _ in range(54):
        x, z = rng.uniform(65, 84), rng.uniform(192, 207)
        wing = perimeter.mesh(
            'Shed membrane',
            [
                (0, 0, 0),
                (0.23, 0.065, 0.12),
                (0.78, 0, 0.09),
                (0.46, 0.02, -0.08),
                (0.31, 0, -0.28),
            ],
            [(0, 1, 3), (1, 2, 3), (0, 3, 4)],
            [skin],
        )
        wing.location = (x, -z, FLOOR + 0.018)
        wing.rotation_euler.z = rng.uniform(0, math.tau)

    dim = material('Gallery mineral', (0.08, 0.28, 0.4), emission=0.65)
    for x, z, glow, glass in [
        (-32, 204, 'Cave spar glow', pale),
        (-20, 209, 'Cave spar glow', pale),
        (26, 214, 'Gallery spar glow', dim),
    ]:
        for offset, height in [(-0.45, 1.3), (0, 2.6), (0.51, 1.8)]:
            shard = cone(
                'Flats solid Cave spar',
                (x + offset, -z, FLOOR + height / 2),
                0.46,
                height + 0.25,
                frost,
                top=0.15,
            )
            shard.rotation_euler.y = offset * 0.65
        ico(glow, (x, -z, FLOOR + 2.75), (0.18, 0.2, 0.49), glass, 1)


def road_normal(road, index):
    a, b = road[max(0, index - 1)], road[min(len(road) - 1, index + 1)]
    return Vector((b[1] - a[1], a[0] - b[0])).normalized()


def road_mesh(road, material, name='Polished wagon track', *, width=3.0):
    vertices, faces = [], []
    for i, (x, z) in enumerate(road):
        offset = road_normal(road, i) * (width / 2)
        vertices.extend(
            (
                (x - offset.x, FLOOR + 0.013, z - offset.y),
                (x + offset.x, FLOOR + 0.013, z + offset.y),
            )
        )
        if i:
            k = 2 * i
            faces.append((k - 2, k, k + 1, k - 1))
    perimeter.mesh(name, vertices, faces, [material])


def ilo_camp(basalt, ice, frost, bronze):
    """Build Ilo's small patched tent, cot, count book, and methane ice seam."""
    cx, cz = -111.5, 165.0

    def tinted_cloth(name, base, glow, strength, roughness=0.90):
        mat = material(name, base, roughness=roughness)
        bsdf = mat.node_tree.nodes.get('Principled BSDF')
        bsdf.inputs['Emission Color'].default_value = (*glow, 1.0)
        bsdf.inputs['Emission Strength'].default_value = strength
        return mat

    # Basalt-fibre cloth matching the caravan wagons, lit warm amber from within.
    lit_cloth = tinted_cloth(
        'Ilo tent lit cloth', (0.115, 0.148, 0.214), (0.92, 0.36, 0.06), 0.24, 0.88
    )
    patch_cloth = tinted_cloth(
        'Ilo tent patch cloth', (0.145, 0.185, 0.245), (0.85, 0.32, 0.05), 0.04, 0.92
    )
    patch_dark = material('Ilo tent dark patch', (0.075, 0.095, 0.135), roughness=0.92)
    seams = material('Ilo tent binding', (0.181, 0.235, 0.30), roughness=0.85)
    alloy = material('Ilo tent alloy', (0.105, 0.183, 0.222), metal=0.55)
    amber = material('Ilo tent amber glass', (1.0, 0.50, 0.14), emission=4.5)
    linen = material('Ilo cot linen', (0.47, 0.48, 0.42))
    quilt = material('Ilo cot quilt', (0.28, 0.17, 0.13), roughness=0.90)
    leather = material('Ilo ledger cover', (0.18, 0.13, 0.10), roughness=0.80)
    groundsheet = material('Ilo groundsheet', (0.075, 0.092, 0.125), roughness=0.94)

    def part(name, x, y, z, width, height, depth, mat):
        return block(box, name, (cx + x, FLOOR + y, cz + z), (width, height, depth), mat)

    def solid(name, *args):
        return part('Flats solid Ilo ' + name, *args)

    def sloped_panel(name, x0, y0, x1, y1, z0, z1, thickness, mat):
        """Extrude a sloped roof panel in Bevy local camp coordinates."""
        dx, dy = x1 - x0, y1 - y0
        length = math.hypot(dx, dy)
        nx, ny = -dy / length * thickness, dx / length * thickness
        if ny < 0:
            nx, ny = -nx, -ny
        profile = [
            (cx + x0, FLOOR + y0),
            (cx + x1, FLOOR + y1),
            (cx + x1 + nx, FLOOR + y1 + ny),
            (cx + x0 + nx, FLOOR + y0 + ny),
        ]
        vertices = [(x, y, cz + z) for z in (z0, z1) for x, y in profile]
        faces = [
            (0, 1, 2, 3),
            (7, 6, 5, 4),
            (0, 4, 5, 1),
            (1, 5, 6, 2),
            (2, 6, 7, 3),
            (3, 7, 4, 0),
        ]
        return perimeter.mesh(name, vertices, faces, [mat])

    # Groundsheet inside the tent footprint.
    part('Ilo tent groundsheet', 0.0, 0.012, 0.0, 4.5, 0.024, 4.7, groundsheet)

    # Tent walls (width 4.8 m, depth 5.0 m, eave 2.02 m tucked into roof slab, ridge 3.08 m).
    # North (-Z) face holds a 2.1 m x 2.22 m doorway facing the basin entrance, closed up to the roof.
    solid('tent west wall', -2.35, 1.01, 0.0, 0.14, 2.02, 5.0, lit_cloth)
    solid('tent east wall', 2.35, 1.01, 0.0, 0.14, 2.02, 5.0, lit_cloth)
    solid('tent south wall', 0.0, 1.01, 2.45, 4.84, 2.02, 0.14, lit_cloth)

    def wall_slab(name, profile, z0, z1):
        """Extrude a closed 2D (x, y) polygon along camp-local Z from z0 to z1."""
        count = len(profile)
        verts = [(cx + x, FLOOR + y, cz + z) for z in (z0, z1) for x, y in profile]
        faces = [
            tuple(range(count)),
            tuple(reversed(range(count, 2 * count))),
            *((i, i + count, (i + 1) % count + count, (i + 1) % count) for i in range(count)),
        ]
        return perimeter.mesh(name, verts, faces, [lit_cloth])

    # North wall jambs extend continuously up to the pitched roof underside (zero gap above eaves).
    wall_slab(
        'Flats solid Ilo tent north west jamb',
        [(-2.42, 0.0), (-1.05, 0.0), (-1.05, 2.60), (-2.42, 1.98)],
        -2.52,
        -2.38,
    )
    wall_slab(
        'Flats solid Ilo tent north east jamb',
        [(1.05, 0.0), (2.42, 0.0), (2.42, 1.98), (1.05, 2.60)],
        -2.52,
        -2.38,
    )
    wall_slab(
        'Flats solid Ilo tent north gable',
        [(-1.05, 2.22), (1.05, 2.22), (1.05, 2.60), (0.0, 3.08), (-1.05, 2.60)],
        -2.52,
        -2.38,
    )
    wall_slab(
        'Flats solid Ilo tent south gable',
        [(-2.42, 1.95), (2.42, 1.95), (0.0, 3.08)],
        2.38,
        2.52,
    )
    for side, label in [(-1, 'west'), (1, 'east')]:
        # Tied-back doorway flap framing the entrance.
        flap = part(
            f'Ilo tent flap {label}', side * 1.08, 1.08, -2.62, 0.34, 2.05, 0.08, patch_cloth
        )
        flap.rotation_euler.z = side * 0.42

    # Two pitched roof slopes with slight overhang past the north doorway.
    sloped_panel(
        'Flats solid Ilo tent west roof', -2.52, 1.88, 0.0, 3.06, -2.72, 2.65, 0.11, lit_cloth
    )
    sloped_panel(
        'Flats solid Ilo tent east roof', 0.0, 3.06, 2.52, 1.88, -2.72, 2.65, 0.11, lit_cloth
    )

    # Folded alloy ridge pole, eaves, and frame ribs.
    part('Ilo tent ridge pole', 0.0, 3.13, -0.04, 0.12, 0.12, 5.45, alloy)
    for side in (-1, 1):
        part('Ilo tent eave rail', side * 2.46, 1.94, -0.04, 0.08, 0.09, 5.40, alloy)
        part('Ilo tent door post', side * 1.05, 1.11, -2.48, 0.09, 2.22, 0.09, alloy)
        for z in (-2.45, -0.82, 0.82, 2.45):
            part(
                'Ilo tent wall rib',
                side * 2.42,
                0.975,
                z,
                0.06,
                1.96,
                0.07,
                alloy if abs(z) > 2 else seams,
            )
            start = Vector((cx + side * 2.48, -(cz + z), FLOOR + 1.95))
            end = Vector((cx, -(cz + z), FLOOR + 3.12))
            delta = end - start
            rib = box(
                'Ilo tent roof rib',
                (start + end) * 0.5,
                (0.06, 0.07, delta.length + 0.02),
                alloy if abs(z) > 2 else seams,
            )
            rib.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()
        # Guy lines and ground stakes along the sides.
        for z in (-1.65, 1.65):
            anchor = Vector((cx + side * 2.46, -(cz + z), FLOOR + 1.92))
            peg = Vector((cx + side * 3.18, -(cz + z), FLOOR + 0.08))
            delta = peg - anchor
            cord = box(
                'Ilo tent guy line', (anchor + peg) * 0.5, (0.025, 0.025, delta.length), seams
            )
            cord.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()
            cone('Ilo tent stake', (peg.x, peg.y, FLOOR + 0.10), 0.055, 0.22, bronze, top=0.03)

    # Stitched patches over the lit cloth so the tent reads as small and mended.
    wall_patches = [
        # (x, y, z, w, h, d, mat)
        (2.435, 1.25, -1.35, 0.035, 0.72, 0.86, patch_cloth),
        (2.435, 0.65, 1.10, 0.035, 0.64, 0.92, patch_dark),
        (-2.435, 1.15, -0.40, 0.035, 0.78, 0.96, patch_dark),
        (-2.435, 0.55, 1.55, 0.035, 0.58, 0.74, patch_cloth),
        (-1.72, 1.18, -2.535, 0.74, 0.66, 0.035, patch_cloth),
        (1.68, 0.72, -2.535, 0.68, 0.58, 0.035, patch_dark),
        (-0.85, 1.20, 2.535, 0.92, 0.72, 0.035, patch_cloth),
        (0.95, 0.68, 2.535, 0.84, 0.62, 0.035, patch_dark),
    ]
    for x, y, z, w, h, d, mat in wall_patches:
        part('Ilo tent patch', x, y, z, w, h, d, mat)
        # Binding strip along the upper edge of each patch.
        part('Ilo tent patch seam', x, y + h * 0.5, z, w + 0.015, 0.04, d + 0.015, seams)

    # Sloped roof patches on both pitches.
    sloped_panel(
        'Ilo tent roof patch east', 0.55, 2.90, 1.75, 2.34, -1.45, -0.35, 0.035, patch_dark
    )
    sloped_panel(
        'Ilo tent roof patch east low', 1.15, 2.62, 2.20, 2.13, 0.55, 1.65, 0.035, patch_cloth
    )
    sloped_panel(
        'Ilo tent roof patch west', -1.85, 2.29, -0.65, 2.85, -0.45, 0.95, 0.035, patch_cloth
    )

    # Interior hanging amber lamp (node name binds a PointLight in world.rs).
    part('Ilo tent lamp hanger', 0.0, 2.78, 0.0, 0.05, 0.56, 0.05, alloy)
    cone('Ilo tent lamp hood', (cx, -cz, FLOOR + 2.54), 0.24, 0.14, bronze, top=0.07)
    part('Ilo tent lamp', 0.0, 2.34, 0.0, 0.26, 0.34, 0.26, amber)
    cone('Ilo tent lamp base', (cx, -cz, FLOOR + 2.14), 0.12, 0.08, bronze, top=0.16)

    # Travelers' cot along the west interior wall (world center x = -112.9, z = 165.4).
    solid('cot frame', -1.40, 0.20, 0.40, 1.20, 0.40, 2.25, bronze)
    solid('cot headboard', -1.40, 0.48, 1.50, 1.26, 0.96, 0.14, alloy)
    part('Ilo cot mattress', -1.40, 0.46, 0.40, 1.14, 0.14, 2.18, linen)
    part('Ilo cot pillow', -1.40, 0.60, 1.16, 0.92, 0.15, 0.42, linen)
    part('Ilo cot quilt', -1.40, 0.55, 0.12, 1.18, 0.11, 1.62, quilt)
    part('Ilo cot fold', -1.40, 0.61, -0.52, 1.18, 0.03, 0.16, seams)

    # Count book on a low ledger stand along the east interior wall (world x = -109.85, z = 165.4).
    solid('ledger stand', 1.65, 0.39, 0.40, 0.74, 0.78, 0.86, bronze)
    part('Ilo ledger top', 1.65, 0.80, 0.40, 0.80, 0.06, 0.92, frost)
    part('Ilo count book cover', 1.65, 0.85, 0.40, 0.42, 0.04, 0.56, leather)
    part('Ilo count book pages', 1.65, 0.88, 0.40, 0.38, 0.035, 0.52, linen)
    part('Ilo count book spine', 1.46, 0.865, 0.40, 0.05, 0.06, 0.57, bronze)
    stylus = part('Ilo tally stylus', 1.68, 0.85, 0.76, 0.22, 0.025, 0.025, alloy)
    stylus.rotation_euler.z = 0.28

    # Methane ice seam outcrop behind the camp (south/southwest of the tent).
    methane_crystal = material(
        'Methane seam crystal', (0.50, 0.82, 0.92), emission=0.36, metal=0.10, roughness=0.22
    )
    methane_frost = material(
        'Methane seam frost', (0.76, 0.92, 0.97), emission=0.45, roughness=0.18
    )
    for idx, (ox, oz, sx, sz, h, mat) in enumerate(
        [
            (-116.4, 172.2, 1.6, 1.2, 1.7, basalt),
            (-114.4, 172.8, 2.2, 1.4, 2.3, basalt),
            (-112.4, 172.3, 1.5, 1.1, 1.5, frost),
            (-115.3, 172.1, 1.1, 0.9, 1.2, ice),
        ]
    ):
        bank = ico(
            f'Flats solid Methane seam bank {idx}',
            (ox, -oz, FLOOR + h * 0.45),
            (sx, sz, h * 0.65),
            mat,
            1,
        )
        bank.rotation_euler.z = idx * 0.6
    # Exposed crystalline methane-ice veins along the north face of the seam.
    veins = [
        (-115.9, 171.2, 0.55, 0.22, 0.95, 0.06, (0.35, -0.25, 0.4), methane_crystal),
        (-115.0, 171.6, 0.85, 0.26, 1.25, 0.07, (0.28, 0.18, -0.3), methane_frost),
        (-114.1, 171.5, 0.72, 0.24, 1.10, 0.06, (0.42, -0.15, 0.8), methane_crystal),
        (-113.3, 171.4, 0.52, 0.20, 0.85, 0.05, (0.32, 0.30, -0.5), methane_frost),
        (-114.6, 172.0, 1.35, 0.22, 1.05, 0.05, (0.18, -0.22, 0.2), methane_crystal),
    ]
    for idx, (vx, vz, vy, rad, depth, top, rot, mat) in enumerate(veins):
        bpy.ops.mesh.primitive_cone_add(
            vertices=6, radius1=rad, radius2=top, depth=depth, location=(vx, -vz, FLOOR + vy)
        )
        prism = bpy.context.object
        prism.name = f'Methane seam vein {idx}'
        prism.data.materials.append(mat)
        prism.rotation_euler = rot


def inn(basalt, frost, bronze):
    amber = material('Inn amber glass', (0.71, 0.34, 0.10), emission=2.5)
    fabric = material('Inn quilt', (0.22, 0.15, 0.14))

    # Local coordinates start at the threshold, with a clear central aisle.
    def part(name, x, y, z, width, height, depth, mat):
        block(
            box,
            name,
            (-109 + x, FLOOR + y, 500 + z),
            (width, height, depth),
            mat,
        )

    def solid(name, *args):
        part('Flats solid Inn ' + name, *args)

    for side in (-1, 1):
        if side == -1:
            solid('side wall', -10.5, 2, 8.5, 0.5, 4, 17, basalt)
        else:
            solid('side wall', 10.5, 2.0, 0.625, 0.5, 4.0, 0.75, basalt)
            solid('side wall', 10.5, 2.0, 10.475, 0.5, 4.0, 12.55, basalt)
            solid('storeroom jamb', 10.5, 1.6, 1.1, 0.70, 3.2, 0.2, bronze)
            solid('storeroom jamb', 10.5, 1.6, 4.1, 0.70, 3.2, 0.2, bronze)
            solid('storeroom lintel', 10.5, 3.6, 2.6, 0.70, 0.8, 3.2, bronze)
            part('Storeroom valance', 10.12, 3.6, 2.6, 0.08, 0.65, 2.8, basalt)
            part('Storeroom light strip', 10.05, 3.28, 2.6, 0.06, 0.09, 1.75, amber)
            part('Storeroom threshold', 10.5, 0.012, 2.6, 0.72, 0.024, 2.8, bronze)
        solid('front pier', side * 6.25, 2, 0, 9, 4, 0.5, basalt)
        solid('hatch jamb', side * 1.75, 1.6, 0, 0.4, 3.2, 0.9, bronze)
        solid('porch column', side * 3, 1.6, -2.8, 0.55, 3.2, 0.55, bronze)
        solid('roof shoulder', side * 7, 4.25, 8.5, 8, 0.5, 18, frost)
        for z in (0, 8, 17):
            solid('buttress', side * 10.5, 2, z, 1.2, 4, 0.9, bronze)
        for y in (1.5, 1.85):
            part('Inn amber pane', side * 6.5, y, -0.28, 4, 0.23, 0.1, amber)
        for x in (4.35, 6.5, 8.65):
            part('Inn sash', side * x, 1.67, -0.35, 0.18, 1.12, 0.23, bronze)
        part('Inn hall lamp', side * 6, 3.86, 4, 1.6, 0.28, 0.6, amber)
        solid('partition', side * 3.5, 2, 13.5, 0.3, 4, 7, basalt)

    solid('back wall', 0, 2, 17, 21.5, 4, 0.5, basalt)
    solid('door lintel', 0, 3.5, 0, 4, 1, 0.5, bronze)
    solid('canopy', 0, 3.3, -1.6, 7.4, 0.35, 3.8, frost)
    solid('roof', 0, 4.6, 8.5, 6.2, 1.2, 18.6, basalt)
    solid('ridge cap', 0, 5.3, 8.5, 6.8, 0.3, 19, frost)
    part('Inn door lamp', 0, 2.95, -0.38, 1.8, 0.22, 0.2, amber)

    jade = material('Sea felt', (0.07, 0.24, 0.21))
    plum = material('Heather felt', (0.24, 0.15, 0.28))
    linen = material('Mineral linen', (0.47, 0.48, 0.42))
    # The central opening takes a runtime sliding door in spawn_inn_fixtures.
    for room, x, quilt in [('Guest', -7, jade), ('Survey', 0, plum), ('Keeper', 7, fabric)]:
        for side in (-1, 1):
            solid('room wall', x + side * 2.35, 2, 10, 2.3, 4, 0.4, basalt)
            solid('room jamb', x + side * 1.3, 1.45, 10, 0.2, 2.9, 0.6, bronze)
        solid('room lintel', x, 3.45, 10, 2.8, 1.1, 0.6, bronze)
        part(room + ' valance', x, 3.45, 9.66, 2.6, 0.83, 0.1, quilt)
        part(room + ' light strip', x, 3.15, 9.59, 1.65, 0.09, 0.06, amber)
        part('Inn hall lamp', x, 3.86, 13.5, 1.2, 0.28, 0.6, amber)
        part(room + ' mat', x, 0.015, 12, 1.9, 0.03, 3.8, quilt)
        bed = x - 2
        solid('bed frame', bed, 0.22, 14, 1.45, 0.44, 2.65, bronze)
        solid('headboard', bed, 0.56, 15.35, 1.55, 1.12, 0.2, frost)
        part(room + ' mattress', bed, 0.52, 14, 1.4, 0.16, 2.6, linen)
        part(room + ' pillow', bed, 0.69, 14.85, 1.12, 0.18, 0.51, linen)
        part(room + ' quilt', bed, 0.63, 13.66, 1.44, 0.13, 1.95, quilt)
        for z in (13, 13.18):
            part(room + ' binding', bed, 0.7, z, 1.44, 0.02, 0.07, linen)

    solid('luggage trunk', -4.65, 0.36, 15.9, 1.65, 0.72, 0.85, frost)
    for x in (-5.15, -4.15):
        part('Trunk strap', x, 0.37, 15.9, 0.16, 0.75, 0.88, bronze)
    solid('survey desk', 1.55, 0.48, 16, 2.8, 0.96, 1.1, frost)
    part('Survey chart', 1.2, 0.97, 16, 1.52, 0.02, 0.83, linen)
    for i in range(3):
        part(
            'Survey ledger', 2.55, 1.02 + i * 0.12, 16, 0.52, 0.12, 0.72, plum if i % 2 else bronze
        )
    solid('linen press', 9.4, 1.15, 15, 1.1, 2.3, 2.7, bronze)
    for y in (0.4, 1.1, 1.8):
        part('Folded bedding', 8.82, y, 15, 0.23, 0.52, 2.3, linen)

    # Leave a cross aisle behind the benches and the keeper.
    solid('counter', 7.45, 0.55, 5.55, 4.6, 1.1, 1, bronze)
    solid('counter slab', 7.45, 1.15, 5.55, 4.8, 0.12, 1.15, frost)
    for x in (6, 7.45, 8.9):
        part('Counter inset', x, 0.58, 5.03, 1.28, 0.74, 0.06, jade)
    solid('table', -6, 0.44, 4, 3.9, 0.88, 1.3, bronze)
    part('Stone table top', -6, 0.91, 4, 4.1, 0.1, 1.45, frost)
    part('Table runner', -6, 0.975, 4, 3.8, 0.03, 0.52, fabric)
    for z in (2.6, 5.4):
        solid('bench', -6, 0.24, z, 3.6, 0.48, 0.6, bronze)
        part('Bench pad', -6, 0.51, z, 3.5, 0.08, 0.59, jade)
    for x, z in [(-7, 3.53), (-5.2, 4.47), (-6.7, 4.47)]:
        cone('Supper bowl', (-109 + x, -500 - z, FLOOR + 1.05), 0.12, 0.18, linen, 0.23)
    for x in (-6, 8, 8.6):
        z, base = (4, 0.99) if x < 0 else (5.55, 1.21)
        cone('Tea urn', (x - 109, -500 - z, FLOOR + base + 0.24), 0.24, 0.48, bronze, 0.16)
        cone('Urn lid', (x - 109, -500 - z, FLOOR + base + 0.52), 0.18, 0.08, amber, 0.1)

    travel_setting(jade, linen, fabric, bronze)
    inn_storeroom(part, solid, basalt, frost, bronze, amber)


def travel_setting(jade, linen, fabric, bronze):
    # A strapped travel roll left across the near bench under the hall lamp.
    def roll(name, x, radius, length, mat):
        obj = cone(name, (x - 109, -502.6, FLOOR + 0.79), radius, length, mat, radius)
        obj.rotation_euler.y = math.pi / 2

    roll('Travel quilt', -6.86, 0.24, 1.29, jade)
    for x in (-7.27, -6.45):
        roll('Quilt binding', x, 0.25, 0.10, fabric)
        box('Binding buckle', (x - 109, -502.42, FLOOR + 0.96), (0.14, 0.07, 0.10), bronze)
    for x in (-7.51, -6.21):
        roll('Quilt lining', x, 0.17, 0.02, linen)
        roll('Rolled fold', x, 0.095, 0.03, jade)

    # A half-finished drink and a stack of cleared dishes on the runner.
    for i in range(3):
        cone('Stacked dish', (-113.58, -504, FLOOR + 1.04 + i * 0.055), 0.15, 0.10, linen, 0.24)
    cone('Tea beaker', (-114.24, -504, FLOOR + 1.15), 0.11, 0.32, jade, 0.15)
    cone('Tea surface', (-114.24, -504, FLOOR + 1.31), 0.12, 0.006, bronze, 0.12)


def inn_storeroom(part, solid, basalt, frost, bronze, amber):
    ceramic = material('Storeroom basalt ceramic', (0.145, 0.202, 0.248), metal=0.12)
    enamel = material('Storeroom seal glaze', (0.235, 0.330, 0.365), metal=0.14)
    hollow = material('Storeroom breach hollow', (0.022, 0.028, 0.042))

    # Attached east wing: local x = 10.75..21.75, z = 0.75..14.75, ceiling y = 4.0.
    solid('storeroom north wall', 16.225, 2.0, 0.5, 11.05, 4.0, 0.5, basalt)
    solid('storeroom south wall', 16.225, 2.0, 15.0, 11.05, 4.0, 0.5, basalt)
    solid('storeroom east wall', 22.0, 2.0, 7.75, 0.5, 4.0, 15.0, basalt)

    # High amber clerestory slit matches the main inn panes while keeping floor sightlines clear.
    part('Storeroom amber pane', 16.25, 2.7, 0.21, 3.6, 0.22, 0.08, amber)
    for x in (14.45, 16.25, 18.05):
        part('Storeroom sash', x, 2.7, 0.15, 0.16, 0.56, 0.20, bronze)
    for y in (2.48, 2.92):
        part('Storeroom window trim', 16.25, y, 0.17, 3.76, 0.10, 0.16, bronze)

    for z in (0.5, 7.75, 15.0):
        solid('storeroom buttress', 22.0, 2.0, z, 1.0, 4.0, 0.85, bronze)
    for x in (13.8, 18.65):
        for z in (0.5, 15.0):
            solid('storeroom buttress', x, 2.0, z, 0.85, 4.0, 0.90, bronze)

    solid('storeroom roof', 16.75, 4.25, 7.75, 11.5, 0.5, 15.5, frost)
    solid('storeroom ridge', 16.5, 4.70, 7.75, 4.4, 0.5, 15.0, basalt)
    solid('storeroom ridge cap', 16.5, 5.05, 7.75, 4.8, 0.22, 15.4, frost)

    for x, z, width, depth in [
        (14.2, 3.0, 1.4, 0.55),
        (16.5, 7.5, 1.5, 0.60),
        (16.5, 11.0, 1.5, 0.55),
    ]:
        part('Inn hall lamp', x, 3.86, z, width, 0.28, depth, amber)

    pod_mats = (ceramic, enamel, hollow, bronze, amber)
    # Keep the central fight floor (x = 12.6..20.1, z = 2.4..10.5) unobstructed.
    for x, z, facing, breach_cap in [
        (17.5, 1.45, (0, 1), None),
        (19.8, 1.45, (0, 1), (18.70, 1.75, 0.32)),
        (20.95, 4.8, (-1, 0), None),
        (20.95, 6.7, (-1, 0), None),
        (20.95, 8.8, (-1, 0), (20.55, 7.80, -0.45)),
        (20.95, 13.6, (-1, 0), None),
        (11.75, 5.6, (1, 0), (11.85, 6.65, 0.40)),
        (11.75, 9.8, (1, 0), None),
        (11.75, 11.6, (1, 0), None),
        (11.75, 13.6, (1, 0), None),
    ]:
        storage_pod(part, solid, x, z, facing, breach_cap, pod_mats)

    cellar_hatch(part, solid, basalt, frost, bronze, amber)


def storage_pod(part, solid, x, z, facing, breach_cap, mats):
    ceramic, enamel, hollow, bronze, amber = mats
    dx, dz = facing
    solid('storage cradle', x, 0.14, z, 1.30, 0.28, 1.30, bronze)
    height = 1.24 if breach_cap is not None else 1.56
    cone(
        'Flats solid Inn storage pod',
        (-109 + x, -500 - z, FLOOR + 0.26 + height / 2),
        0.56,
        height,
        ceramic,
        top=0.48,
    )
    rib_heights = (0.60, 1.02) if breach_cap is not None else (0.60, 1.02, 1.44)
    for idx, y in enumerate(rib_heights):
        radius = 0.59 - idx * 0.025
        cone(
            'Storage pod rib',
            (-109 + x, -500 - z, FLOOR + y),
            radius,
            0.09,
            enamel if idx == 1 else bronze,
            top=radius,
        )

    if breach_cap is None:
        cone(
            'Storage pod seal',
            (-109 + x, -500 - z, FLOOR + 1.90),
            0.50,
            0.16,
            enamel,
            top=0.38,
        )
        part('Storage pod clamp', x, 2.00, z, 0.84, 0.08, 0.14, bronze)
        part('Storage pod indicator', x + dx * 0.44, 1.88, z + dz * 0.44, 0.14, 0.06, 0.14, amber)
        return

    cone(
        'Storage breach hollow',
        (-109 + x, -500 - z, FLOOR + 1.48),
        0.41,
        0.10,
        hollow,
        top=0.41,
    )
    # Jagged ceramic rim shards leave the inward breach open while reading as split from the door.
    perp_x, perp_z = -dz, dx
    for side in (-1, 1):
        shard = box(
            'Storage pod shard',
            (-109 + x + perp_x * side * 0.36, -500 - (z + perp_z * side * 0.36), FLOOR + 1.56),
            (0.18, 0.24, 0.22),
            ceramic,
        )
        shard.rotation_euler.y = side * 0.25
    back_shard = box(
        'Storage pod shard',
        (-109 + x - dx * 0.36, -500 - (z - dz * 0.36), FLOOR + 1.59),
        (0.26, 0.26, 0.28),
        enamel,
    )
    back_shard.rotation_euler.x = dz * 0.22
    back_shard.rotation_euler.y = -dx * 0.22

    # Popped seal cap and split strap sit non-solid beside the cradle outside the clear fight floor.
    cap_x, cap_z, tilt = breach_cap
    cap = cone(
        'Storage pod breached seal',
        (-109 + cap_x, -500 - cap_z, FLOOR + 0.07),
        0.40,
        0.12,
        enamel,
        top=0.33,
    )
    cap.rotation_euler = (0.14, tilt * 0.35, tilt)
    strap = box(
        'Storage breached strap',
        (-109 + cap_x + dx * 0.18, -500 - (cap_z + dz * 0.18), FLOOR + 0.04),
        (0.46, 0.10, 0.06),
        bronze,
    )
    strap.rotation_euler.z = tilt * 0.7


def cellar_hatch(part, solid, basalt, frost, bronze, amber):
    hx, hz = 16.5, 12.2
    for side in (-1, 1):
        px = hx + side * 2.8
        solid('cellar arch pier', px, 2.0, hz, 0.55, 4.0, 0.70, basalt)
        part('Cellar arch rib', px, 2.0, hz - 0.37, 0.18, 3.3, 0.08, bronze)
        part('Cellar arch marker', px - side * 0.29, 1.85, hz, 0.06, 1.3, 0.14, amber)
    solid('cellar arch lintel', hx, 3.65, hz, 6.15, 0.70, 0.70, bronze)
    part('Cellar bulkhead panel', hx, 2.0, 14.69, 4.6, 3.4, 0.10, bronze)
    for x in (hx - 1.5, hx, hx + 1.5):
        part('Cellar bulkhead rib', x, 2.0, 14.62, 0.16, 3.2, 0.08, frost)
    part('Cellar bulkhead stripe', hx, 2.75, 14.61, 3.2, 0.10, 0.06, amber)

    part('Cellar hatch apron', hx, 0.012, hz, 3.1, 0.024, 3.1, basalt)
    cone(
        'Flats solid Inn cellar hatch',
        (-109 + hx, -500 - hz, FLOOR + 0.14),
        1.32,
        0.28,
        basalt,
        top=1.18,
    )
    cone(
        'Cellar hatch seal ring',
        (-109 + hx, -500 - hz, FLOOR + 0.285),
        1.14,
        0.04,
        amber,
        top=1.12,
    )
    cone(
        'Cellar hatch lid',
        (-109 + hx, -500 - hz, FLOOR + 0.30),
        1.03,
        0.07,
        bronze,
        top=0.98,
    )
    part('Cellar hatch crossbar', hx, 0.36, hz, 1.84, 0.07, 0.20, frost)
    part('Cellar hatch crossbar', hx, 0.36, hz, 0.20, 0.07, 1.84, frost)
    cone('Cellar hatch hub', (-109 + hx, -500 - hz, FLOOR + 0.38), 0.26, 0.09, bronze, top=0.21)
    part('Cellar hatch lock housing', hx, 0.37, hz - 0.85, 0.36, 0.12, 0.28, bronze)
    part('Cellar hatch keyhole', hx, 0.435, hz - 0.85, 0.14, 0.03, 0.10, amber)
    for sx in (-1, 1):
        for sz in (-1, 1):
            part(
                'Cellar hatch clamp', hx + sx * 0.86, 0.24, hz + sz * 0.86, 0.18, 0.22, 0.18, bronze
            )


def cairn(box, ico, basalt, bronze, pale):
    for i in range(5):
        radius = 2.05 - i * 0.27
        ico(
            'Flats solid Bell cairn',
            (-101, -86, FLOOR + 0.22 + i * 0.40),
            (radius, radius * 0.85, 0.44),
            basalt,
            1,
        )
    for x in (-102.2, -99.8):
        block(
            box, 'Flats solid Bell frame post', (x, FLOOR + 1.65, 85.3), (0.26, 3.3, 0.26), bronze
        )
    block(box, 'Flats solid Bell frame bar', (-101, FLOOR + 3.3, 85.3), (2.7, 0.21, 0.25), bronze)
    for i, x in enumerate((-101.78, -101.25, -100.70, -100.15)):
        block(box, 'Wagon bell tether', (x, FLOOR + 3.03, 85.3), (0.045, 0.55, 0.045), bronze)
        ico(
            'Hanging wagon bell',
            (x, -85.3, FLOOR + 2.73 - (i % 2) * 0.16),
            (0.18, 0.17, 0.22),
            bronze,
            1,
        )
    block(box, 'Cairn lamp', (-101, FLOOR + 2.10, 86.6), (0.28, 0.27, 0.28), pale)


def ice_ridge(name, sections, basalt, frost):
    """Sweep a solid ridge westward, with a broken frost cap above steep basalt faces."""
    vertices, faces, materials = [], [], []
    for x, z, half_width, height, tilt in sections:
        base = FLOOR - 0.5
        crest = FLOOR + height
        shoulder = half_width * 0.55
        vertices.extend(
            [
                (x, base, z - half_width),
                (x, crest - tilt, z - shoulder),
                (x, crest + tilt, z + shoulder),
                (x, base, z + half_width),
            ]
        )
    for start in range(0, len(vertices) - 4, 4):
        for side in range(4):
            a, b = start + side, start + (side + 1) % 4
            faces.extend([(a, a + 4, b), (b, a + 4, b + 4)])
            materials.extend([1 if side == 1 else 0] * 2)
    end = len(vertices) - 1
    faces.extend([(0, 1, 2, 3), (end, end - 1, end - 2, end - 3)])
    perimeter.mesh(name, vertices, faces, [basalt, frost], materials + [0, 0])


def overlook(basalt, frost, box, bronze, pale):
    # Tie the roadside ridge into the rim so there is no lane behind the first ice fins.
    ice_ridge(
        'Flats solid Roadside ridge',
        [
            (-58, 42, 3.5, 8, 1),
            (-62, 49, 4, 7, -1.4),
            (-67, 52, 3, 5, 0.8),
            (-73, 56, 4, 8, -0.7),
            (-79, 57, 4, 6, 1.2),
            (-87, 61, 4, 7, -1),
            (-94, 64, 3, 9, 1.5),
            (-100, 68, 3.5, 5, -0.6),
            (-104, 70, 3, 7, 1),
            (-106.5, 71, 2, 5, -0.8),
        ],
        basalt,
        frost,
    )
    # Overlap the ridge from the opposite bank. The return walk turns between the two ends.
    ice_ridge(
        'Flats solid Overlook spur',
        [
            (-104, 61, 1.6, 5, 0.7),
            (-107, 61.5, 2, 8, -1),
            (-110, 63, 2.5, 7, 1),
            (-114, 66, 3, 10, -1),
        ],
        basalt,
        frost,
    )

    # A taller trail light picks out the turn onto the grade beyond the low road lamps.
    x, z = -112, 98
    cone('Flats solid Overlook waystone', (x, -z, FLOOR + 1.3), 0.56, 2.8, basalt, 0.30)
    for height in (2.48, 3.36):
        cone('Trail lamp band', (x, -z, FLOOR + height), 0.39, 0.14, bronze, 0.36)
    ico('Waystone lamp', (x, -z, FLOOR + 2.92), (0.32, 0.32, 0.48), pale, 2)

    # Leave a continuous path beneath the east face from the valley to the grade.
    sections = [
        (-115, 100, FLOOR - 0.05, 3),
        (-118, 76, 15, 6),
        (-118, 67, 15, 8),
    ]
    vertices, faces = [], []
    for x, z, y, half in sections:
        vertices.extend(
            (
                (x - half, y, z),
                (x + half, y, z),
                (x - half - 1, FLOOR - 0.4, z),
                (x + half + 1, FLOOR - 0.4, z),
            )
        )
    for i in range(0, len(vertices) - 4, 4):
        faces.extend(
            ((i + 1, i + 5, i + 4, i), (i + 4, i + 6, i + 2, i), (i + 3, i + 7, i + 5, i + 1))
        )
    n = len(vertices)
    faces.append((n - 3, n - 1, n - 2, n - 4))
    perimeter.mesh(
        'Flats solid Charon overlook',
        vertices,
        faces,
        [frost, basalt],
        [0, 1, 1] * (len(sections) - 1) + [1],
    )
    # Fractured buttresses break up the sheer front below the ice cap.
    for x, width, height in [(-124, 3, 15), (-120, 2, 11), (-116, 3, 13), (-112, 2, 9)]:
        ico('Flats solid Basalt spur', (x, -67, FLOOR), (width, width, height), basalt, 1)
    for x in (-122, -112):
        block(box, 'Flats solid Overlook pillars', (x, 16, 67.5), (0.64, 2.0, 0.7), basalt)
        for height in (15.2, 16.67, 16.92):
            block(box, 'Overlook collar', (x, height, 67.5), (0.69, 0.095, 0.75), bronze)
        block(box, 'Overlook marker', (x, 16.79, 67.5), (0.65, 0.054, 0.71), pale)
        block(box, 'Overlook inlay', (x, 16.25, 67.86), (0.055, 0.64, 0.03), bronze)


def local_parent(name, at, parent=None):
    obj = bpy.data.objects.new(name, None)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = parent
    obj.location = at
    return obj


def vellik():
    slate = material('Vellik slate shell', (0.115, 0.199, 0.276), metal=0.22)
    frost = material('Vellik raised shell', (0.199, 0.285, 0.316), metal=0.17)
    hide = material('Vellik dark hide', (0.072, 0.085, 0.117))
    horn = material('Vellik etched crown', (0.218, 0.285, 0.284), metal=0.11)
    amber = material('Vellik amber slit', (0.83, 0.40, 0.12), emission=1.75)
    harness = material('Vellik ochre harness', (0.31, 0.17, 0.105))

    ico('Barrel torso', (0, 0.22, 1.28), (0.73, 1.03, 0.51), hide, 2)
    for y, z, sx, sy, sz, mat in [
        (-0.38, 1.56, 0.74, 0.57, 0.59, slate),
        (0.23, 1.67, 0.83, 0.65, 0.58, frost),
        (0.88, 1.53, 0.66, 0.56, 0.49, slate),
    ]:
        plate = ico('Overlapping shell plate', (0, y, z), (sx, sy, sz), mat, 1)
        plate.rotation_euler.y = 0.12 if y > 0 else -0.10
    ico('Lowered shield head', (0, -1.07, 1.33), (0.51, 0.54, 0.34), slate, 1)
    box('Amber sensory slit', (0, -1.53, 1.40), (0.63, 0.085, 0.075), amber)
    crown = local_parent('Vellik Crown', (0, -1.00, 1.48))
    for side in (-1, 1):
        tine = ico('Swept crown tine', (side * 0.36, -0.09, 0.33), (0.19, 0.23, 0.54), horn, 1)
        tine.parent = crown
        tine.rotation_euler.y = side * 0.50
        prong = ico('Crown split tip', (side * 0.22, -0.22, 0.57), (0.11, 0.14, 0.26), frost, 1)
        prong.parent = crown
        prong.rotation_euler.y = side * 0.30
    for i, y in enumerate((-0.62, 0.11, 0.83)):
        for side, label in [(-1, 'L'), (1, 'R')]:
            leg = local_parent(f'Vellik Leg {label}{i}', (side * 0.51, y, 1.29))
            joint = ico(
                'Vellik angled thigh', (side * 0.21, 0.04, -0.27), (0.20, 0.19, 0.46), slate, 1
            )
            joint.rotation_euler.y = -side * 0.44
            joint.parent = leg
            lower = ico(
                'Vellik slender shin', (side * 0.33, 0.07, -0.83), (0.13, 0.149, 0.46), hide, 1
            )
            lower.parent = leg
            pad = ico(
                'Vellik crescent foot', (side * 0.33, -0.015, -1.20), (0.25, 0.37, 0.11), frost, 1
            )
            pad.parent = leg
    box('Harness saddle', (0, 0.78, 1.95), (1.16, 0.32, 0.23), harness)
    for x in (-0.60, 0.60):
        strap = box('Harness draught strap', (x, 1.06, 1.13), (0.13, 1.14, 0.14), harness)
        strap.rotation_euler.x = 0.23


def wagon():
    alloy = material('Salvaged Relay alloy', (0.105, 0.183, 0.222), metal=0.55)
    tread = material('Cleated graphite alloy', (0.062, 0.09, 0.119), metal=0.34)
    shell = material('Fired basalt ceramic', (0.182, 0.262, 0.309), metal=0.10)
    enamel = material('Frost-glazed ceramic', (0.255, 0.374, 0.405), metal=0.12)
    cloth = material('Woven basalt shelter cloth', (0.115, 0.148, 0.214))
    seams = material('Woven basalt binding', (0.181, 0.235, 0.30))
    marker = material('Crossing marker glass', (0.12, 0.68, 0.72), emission=1.25)
    amber = material('Wagon lantern glass', (1.0, 0.49, 0.15), emission=3.4)

    wagon_chassis(box, alloy, shell, enamel, marker, amber)
    wagon_canopy(box, alloy, cloth, seams)
    for i, y in enumerate((-1.19, 1.19)):
        box('Reinforced wagon axle', (0, y, 0.63), (2.94, 0.20, 0.19), alloy)
        for side, label in [(-1, 'L'), (1, 'R')]:
            wheel = local_parent(f'Wagon Wheel {label}{i}', (side * 1.47, y, 0.63))
            wagon_wheel(box, wheel, side, alloy, tread, enamel)

    for x in (-0.52, 0.52):
        box('Alloy draught rail', (x, -2.61, 1.09), (0.14, 2.26, 0.115), alloy)
        box('Draught rail coupling', (x, -3.69, 1.09), (0.19, 0.24, 0.16), enamel)
    box('Harness crossbar', (0, -3.57, 1.09), (1.18, 0.10, 0.085), alloy)
    pack = ico('Basalt-cloth bedroll', (0.47, 1.25, 1.40), (0.34, 0.44, 0.27), cloth, 1)
    pack.rotation_euler.z = -0.18


def wagon_chassis(box, alloy, shell, enamel, marker, amber):
    box('Pressed alloy underframe', (0, 0, 1.01), (2.20, 3.63, 0.24), alloy)
    box('Fired ceramic cargo deck', (0, 0, 1.16), (2.25, 3.63, 0.105), shell)

    # The sheared shoulders and exposed seams give the ceramic panels their shape.
    profile = ((1.09, 1.08), (1.26, 1.37), (1.24, 1.77), (1.10, 1.91))
    for side in (-1, 1):
        for start, end in ((-1.77, -0.62), (-0.58, 0.58), (0.62, 1.77)):
            corners = [(side * x, height, -y) for y in (start, end) for x, height in profile]
            faces = [(i, i + 1, i + 5, i + 4) for i in range(3)]
            if side > 0:
                faces = [face[::-1] for face in faces]
            perimeter.mesh(
                'Bevelled ceramic cargo panel', corners, faces, (shell, enamel), [0, 0, 1]
            )
        box('Alloy sill strip', (side * 1.11, 0, 1.14), (0.12, 3.62, 0.12), alloy)
        box('Ceramic cap rail', (side * 1.09, 0, 1.89), (0.19, 3.62, 0.078), enamel)
        for y in (-1.67, 1.67):
            box('Alloy corner stanchion', (side * 1.11, y, 1.52), (0.28, 0.22, 0.81), alloy)

    for y, outward in [(-1.80, -1), (1.80, 1)]:
        box('Pressed alloy end frame', (0, y, 1.44), (2.23, 0.16, 0.63), alloy)
        for x in (-0.33, 0.33):
            box(
                'Fired ceramic end plate',
                (x, y + outward * 0.093, 1.43),
                (0.61, 0.058, 0.46),
                shell,
            )
        box('Cast pull handle', (0, y + outward * 0.14, 1.55), (0.23, 0.10, 0.07), enamel)
        for x in (-0.85, 0.85):
            box(
                'Recessed lantern bracket',
                (x, y + outward * 0.098, 1.86),
                (0.29, 0.21, 0.42),
                alloy,
            )
            box(
                'Lantern slit',
                (x, y + outward * 0.21, 1.86),
                (0.15, 0.035, 0.22),
                amber if outward > 0 else marker,
            )


def wagon_canopy(box, alloy, cloth, seam):
    # Tension the same basalt fibre as the Plutonian cloaks over a folded alloy frame.
    profile = [
        (-1.17, 1.88),
        (-1.13, 2.45),
        (-0.66, 2.87),
        (0.66, 2.87),
        (1.13, 2.45),
        (1.17, 1.88),
    ]
    stations = (-1.65, -0.53, 0.53, 1.65)
    vertices = [(x, height, -y) for y in stations for x, height in profile]
    count = len(profile)
    faces = [
        (i + j, i + j + count, i + j + count + 1, i + j + 1)
        for i in range(0, len(vertices) - count, count)
        for j in range(count - 1)
    ]
    perimeter.mesh('Basalt fibre canopy', vertices, [face[::-1] for face in faces], [cloth])

    for y in stations:
        for a, b in pairwise(profile):
            start, end = Vector((a[0], y, a[1])), Vector((b[0], y, b[1]))
            delta = end - start
            rib = box(
                'Folded canopy rib',
                (start + end) * 0.5,
                (0.048, 0.060, delta.length + 0.022),
                alloy if abs(y) > 1 else seam,
            )
            rib.rotation_euler = delta.to_track_quat('Z', 'Y').to_euler()


def wagon_wheel(box, wheel, side, alloy, tread, enamel):
    # Wheel geometry stays local to its original pivot so Bevy can still roll it.
    for name, x, radius, depth, sides, mat in [
        ('Forged wheel disc', 0, 0.53, 0.16, 12, alloy),
        ('Frost-glazed hub collar', side * 0.096, 0.32, 0.035, 8, enamel),
        ('Hex axle cap', side * 0.121, 0.13, 0.038, 6, alloy),
    ]:
        bpy.ops.mesh.primitive_cylinder_add(
            vertices=sides,
            radius=radius,
            depth=depth,
            location=(x, 0, 0),
            rotation=(0, math.pi / 2, 0),
        )
        part = bpy.context.object
        part.name = name
        part.parent = wheel
        part.data.materials.append(mat)

    # The darker tread wraps the wheel edge and leaves the inset disc exposed.
    stations = 12
    cross_section = [(-0.099, 0.505), (-0.099, 0.56), (0.099, 0.56), (0.099, 0.505)]
    vertices = [
        (x, radius * math.cos(angle), radius * math.sin(angle))
        for angle in (math.tau * i / stations for i in range(stations))
        for x, radius in cross_section
    ]
    faces = []
    for i in range(stations):
        a, b = i * 4, ((i + 1) % stations) * 4
        for j in range(4):
            k = (j + 1) % 4
            faces.append((a + j, b + j, b + k, a + k))
    perimeter.mesh('Faceted tread band', vertices, faces, [tread]).parent = wheel

    for i in range(12):
        angle = math.tau * i / 12
        cleat = box(
            'Cast ice cleat',
            (0, -0.586 * math.sin(angle), 0.586 * math.cos(angle)),
            (0.234, 0.162, 0.075),
            alloy,
        )
        cleat.rotation_euler.x = angle
        cleat.parent = wheel
